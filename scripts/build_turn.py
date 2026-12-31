"""One build at a time on this computer, sized to its free memory and disk.

A whole test suite keeps the turn too. Chosen tests run outside it.
"""

import os
import shutil
import re
import subprocess
import sys
from contextlib import contextmanager
from pathlib import Path
from threading import Timer
from time import monotonic, sleep, time

QUEUE = Path(os.environ.get("HOME") or Path.home()) / ".cache/ibis-build"
TURN_WAIT = 60 * 60
QUIET_WAIT = 15
SUITE_LIMIT = 45 * 60
GIB = 1 << 30
# People work on this computer too: free disk to start with, and to stop at.
DISK_START = 20 * GIB
DISK_STOP = 15 * GIB


def gnome(args):
    """Share the host's queue with the container, which gives up the turn between builds."""
    docker = ["docker", "run", "-e", "CI"]
    if "CI" not in os.environ:
        QUEUE.mkdir(parents=True, exist_ok=True)
        docker += ["-e", "IBIS_BUILD_TURN", "-v", f"{QUEUE}:/root/.cache/ibis-build"]
    os.execvp("docker", [*docker, *args])


def available():
    """Physical memory free or available from caches, in bytes."""
    if os.name == "nt":
        import ctypes

        # MEMORYSTATUSEX starts with size and load (two DWORDs), then seven DWORDLONGs.
        status = (ctypes.c_uint64 * 8)()
        status[0] = ctypes.sizeof(status)
        if not ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status)):
            raise ctypes.WinError()
        return status[2]  # ullAvailPhys
    if sys.platform == "darwin":
        stats = subprocess.check_output(["vm_stat"], text=True, timeout=5)
        size = int(re.search(r"page size of (\d+)", stats)[1])
        return size * sum(int(n) for n in re.findall(r"Pages (?:free|inactive|speculative):\s+(\d+)", stats))
    return int(re.search(r"MemAvailable:\s+(\d+)", Path("/proc/meminfo").read_text())[1]) * 1024


def disk():
    """Free disk where the build writes, in bytes."""
    return shutil.disk_usage(os.getcwd()).free


def quiet():
    """Whether there is memory for a build, and no more work than cores."""
    # Windows has no load to ask for.
    load = os.getloadavg()[0] if hasattr(os, "getloadavg") else 0
    return available() >= 5 * GIB and load <= (os.cpu_count() or 1)


def take(lock):
    try:
        if os.name == "nt":
            import msvcrt
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return True
    except (BlockingIOError, PermissionError):
        return False


def wait_until(ready, limit, waiting):
    """Whether READY came true within LIMIT seconds. Says once what it waits for."""
    deadline = monotonic() + limit
    said = False
    while not ready():
        if monotonic() >= deadline:
            return False
        if not said:
            print(waiting, file=sys.stderr, flush=True)
            said = True
        sleep(.25)
    return True


def sweep():
    """Free disk after a build, where someone turned it on with `git config ibis.sweep true`."""
    def git(*words):
        return subprocess.run(["git", *words], capture_output=True, text=True).stdout.strip()

    # The GNOME container has no Git, so nobody turned it on there.
    if not shutil.which("git") or git("config", "--type=bool", "ibis.sweep") != "true":
        return
    swept = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir")) / "ibis-swept"
    if not swept.exists() or time() - swept.stat().st_mtime > 3 * 60 * 60:
        with (QUEUE.parent / "ibis-sweep.log").open("w") as log:
            subprocess.Popen(["bash", Path(__file__).with_name("sweep.sh")], stdin=subprocess.DEVNULL,
                             stdout=log, stderr=log, start_new_session=True)


@contextmanager
def turn(limit=None):
    """The environment for a build that has its turn. The lock ends with this process, even after a crash,
    and after LIMIT seconds, so that hung tests keep nobody waiting."""
    if "CI" in os.environ or "IBIS_BUILD_TURN" in os.environ:
        yield dict(os.environ)
        return
    QUEUE.mkdir(parents=True, exist_ok=True)
    # Before taking the turn, so that nobody else is held up by it.
    # A sustained load should reduce parallelism rather than stall every short rebuild.
    rested = wait_until(quiet, QUIET_WAIT, f"This computer is busy. Waiting up to {QUIET_WAIT} seconds.")
    with (QUEUE / "turn.lock").open("a") as lock:
        if not wait_until(lambda: take(lock), TURN_WAIT, "Waiting for another build to finish."):
            sys.exit("Build stopped after waiting 60 minutes for a turn.")
        free = available()
        if free < 2 * GIB:
            sys.exit("Build stopped. Less than 2 GiB of memory is available.")
        if disk() < DISK_START:
            sys.exit("Build stopped. Less than 20 GiB of disk is free. Remove your own finished builds first.")
        env = dict(os.environ, IBIS_BUILD_TURN="1")
        jobs = min(4, free // (2 * GIB)) if rested else 1
        env.setdefault("CARGO_BUILD_JOBS", str(jobs))
        letting_go = Timer(limit, lock.close) if limit else None
        if letting_go:
            letting_go.daemon = True
            letting_go.start()
        try:
            yield env
        finally:
            if letting_go:
                letting_go.cancel()


def suite(command):
    """Whether a test command names no test, so that it runs a whole suite."""
    if build_only(command) is None or command[0] != "cargo":
        return False
    words = iter(command[command.index("run") + 1 if command[1] == "nextest" else 2:])
    for word in words:
        if word == "--":
            ours = list(words)
            return "--exact" not in ours and (not ours or ours[0].startswith("-"))
        if word.startswith(("-E", "--filterset", "--filter-expr")) or not word.startswith("-"):
            return False
        if word in WITH_VALUE:
            next(words, None)
    return True


RUNNING = ("--max-fail", "--status-level", "--final-status-level", "--show-progress", "--no-tests")
WITH_VALUE = (*RUNNING, "-p", "--package", "--test", "--bin", "--manifest-path", "--features", "--target", "--profile",
              "-j", "--jobs", "--test-threads", "--partition", "--run-ignored", "--exclude", "--retries")


def build_only(command):
    """The part of a test command that compiles, or None when all of it does."""
    if len(command) == 4 and command[:3] == ["dotnet", "run", "--project"]:
        return ["dotnet", "build", command[3]]
    if command[:2] != ["cargo", "test"] and command[:3] != ["cargo", "nextest", "run"] or "--no-run" in command:
        return None
    # Nextest refuses options about running beside --no-run.
    build, words = [], iter(command)
    for word in words:
        if word == "--":
            break
        if word.partition("=")[0] in RUNNING:
            if "=" not in word:
                next(words, None)
        elif word not in ("--no-fail-fast", "--fail-fast"):
            build.append(word)
    return [*build, "--no-run"]


def run(command, finish, **options):
    """Compilation holds the turn, and so does a whole test suite, for a limited time. Chosen tests leave it free."""
    if "CI" in os.environ or "IBIS_BUILD_TURN" in os.environ:
        return finish(command, **options)
    build, whole = build_only(command), suite(command)
    with turn(SUITE_LIMIT if whole else None) as env:
        code = finish(build or command, env=env, **options)
        if whole and code == 0:
            code = finish(command, env=env, **options)
    sweep()
    if not build or whole or code:
        return code
    # Run the contracts against the build made under the lock.
    if build[0] == "dotnet":
        command = [*command, "--no-build"]
    return finish(command, **options)


def execute(command, **options):
    flags = 0
    if os.name == "nt":
        flags = subprocess.BELOW_NORMAL_PRIORITY_CLASS
    else:
        command = ["nice", "-n", "10", *command]
    process = subprocess.Popen(command, creationflags=flags, **options)
    while True:
        try:
            code = process.wait(10)
            break
        except subprocess.TimeoutExpired:
            if "CI" not in os.environ and disk() < DISK_STOP:
                print("Stopped. Less than 15 GiB of disk is free.", file=sys.stderr, flush=True)
                process.terminate()
                code = process.wait() or 1
                break
    return code if code >= 0 else 128 - code


if __name__ == "__main__":
    if sys.argv[1] == "--gnome":
        gnome(sys.argv[2:])
    sys.exit(run(sys.argv[1:], execute))

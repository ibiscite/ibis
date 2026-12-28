"""One build at a time across checkouts. Only the parent holds the lock."""

import os
import re
import subprocess
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path
from time import monotonic, sleep

QUEUE = Path(os.environ.get("HOME") or Path.home()) / ".cache/ibis-build"
TURN_WAIT = 60 * 60
MEMORY_WAIT = 10 * 60
GIB = 1 << 30

# Local to this verification process. Never inherited by another checkout.
_one_worker_until = 0


def local():
    return "CI" not in os.environ


def gnome(args):
    """Share the host's lock and memory. The container gives up the turn between builds."""
    docker = ["docker", "run", "-e", "CI"]
    if local():
        QUEUE.mkdir(parents=True, exist_ok=True)
        (QUEUE / "turn.lock").touch()
        docker += ["-e", "IBIS_BUILD_TURN", "-e", f"IBIS_HOST_TARGET={Path.cwd()}/target/gnome50",
                   "-v", f"{QUEUE}:/root/.cache/ibis-build", "-v", "/proc/meminfo:/run/ibis-meminfo:ro"]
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
    memory = Path("/run/ibis-meminfo" if "IBIS_HOST_TARGET" in os.environ else "/proc/meminfo")
    return int(re.search(r"MemAvailable:\s+(\d+)", memory.read_text())[1]) * 1024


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


def wait(lock):
    deadline = monotonic() + TURN_WAIT
    held = take(lock)
    if not held:
        print("Waiting for another build to finish.", file=sys.stderr, flush=True)
    while not held:
        left = deadline - monotonic()
        if left <= 0:
            sys.exit("Build stopped after waiting 60 minutes for a turn.")
        sleep(min(.25, left))
        held = take(lock)

    # Generation, lint and tests each take a fresh turn. If this process
    # already waited the full interval, let the next steps continue at one
    # worker while memory is still adequate. Never extend the window on reuse.
    global _one_worker_until
    free = available()
    now = monotonic()
    if (now < _one_worker_until and 2 * GIB <= free < 5 * GIB
            and os.environ.get("CARGO_BUILD_JOBS", "1") == "1"):
        return 1
    _one_worker_until = 0
    deadline = now + MEMORY_WAIT
    if free < 5 * GIB:
        print("Waiting for 5 GiB of available memory.", file=sys.stderr, flush=True)
    while free < 5 * GIB:
        left = deadline - monotonic()
        if left <= 0:
            if free < 2 * GIB:
                sys.exit("Build stopped. After 10 minutes, less than 2 GiB is available.")
            _one_worker_until = monotonic() + MEMORY_WAIT
            jobs = "keeping CARGO_BUILD_JOBS" if "CARGO_BUILD_JOBS" in os.environ else "using one worker"
            print(f"Still below 5 GiB after 10 minutes, {jobs}.", file=sys.stderr, flush=True)
            return 1
        sleep(min(5, left))
        free = available()
    return min(4, free // (3 * GIB))


def target_dir(cwd):
    return (cwd / os.environ.get("CARGO_TARGET_DIR", os.environ.get("CARGO_BUILD_TARGET_DIR", "target"))).resolve()


def private_target(cwd):
    return target_dir(cwd) == cwd.resolve() / "target" and not (cwd / "target").is_symlink()


@contextmanager
def workspace_wrapper(cwd):
    """Cargo hashes this path into workspace artifacts only. Keep it for both halves of a test."""
    if (not local() or os.name == "nt" or "RUSTC_WORKSPACE_WRAPPER" in os.environ
            or "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER" in os.environ or private_target(cwd)):
        yield
        return
    os.environ["RUSTC_WORKSPACE_WRAPPER"] = str(Path(__file__).resolve().with_name("workspace-rustc.sh"))
    try:
        yield
    finally:
        del os.environ["RUSTC_WORKSPACE_WRAPPER"]


@contextmanager
def keep_target(cwd=Path(".")):
    """Sweep must spare the binaries until the last test has finished."""
    if not local() or os.environ.get("IBIS_BUILD_TURN"):
        yield
        return
    QUEUE.mkdir(parents=True, exist_ok=True)
    target = target_dir(cwd)
    with tempfile.NamedTemporaryFile("w", dir=QUEUE, prefix="target-", encoding="utf-8", newline="\n") as note:
        if "IBIS_HOST_TARGET" in os.environ:
            # The container runs as root. The host's sweep reads the note.
            target = Path(os.environ["IBIS_HOST_TARGET"])
            os.fchown(note.fileno(), QUEUE.stat().st_uid, -1)
        # Windows removes the note on close, even after a crash. Elsewhere sweep checks its lock.
        if os.name != "nt":
            import fcntl
            fcntl.flock(note, fcntl.LOCK_EX)
        note.write(target.as_posix() + "\n")
        note.flush()
        yield


@contextmanager
def turn():
    if not local():
        yield None
        return
    if os.environ.get("IBIS_BUILD_TURN"):
        yield os.environ
        return
    QUEUE.mkdir(parents=True, exist_ok=True)
    with (QUEUE / "turn.lock").open("a") as lock:
        jobs = wait(lock)
        env = dict(os.environ, IBIS_BUILD_TURN="1")
        env.setdefault("CARGO_BUILD_JOBS", str(jobs))
        yield env


def test_build(args):
    """Keep Cargo options and filters. Nextest rejects failure options with --no-run."""
    build = []
    words = iter(args)
    for word in words:
        if word == "--":
            break
        if word == "--no-run":
            return None
        if word in ("--no-fail-fast", "--fail-fast"):
            continue
        if word.partition("=")[0] in ("--max-fail", "--status-level", "--final-status-level",
                                      "--show-progress", "--no-tests"):
            if "=" not in word:
                next(words, None)
            continue
        build.append(word)
    return [*build, "--no-run"]


def nextest_selection(command, cwd):
    """Split the local check and verify commands. Leave custom invocations alone."""
    if command[:3] != ["cargo", "nextest", "run"] or "--locked" not in command:
        return None
    # Another checkout can replace a shared target's executables between phases.
    if not private_target(cwd):
        return None
    # Custom target triples and separate build directories need nextest's own discovery.
    if "CARGO_BUILD_TARGET" in os.environ or "CARGO_BUILD_BUILD_DIR" in os.environ:
        return None
    build, run = [], []
    args = iter(command[3:])
    for arg in args:
        if arg in ("--locked", "--workspace", "--lib", "--cargo-quiet"):
            build.append(arg)
        elif arg in ("--no-fail-fast", "--fail-fast"):
            run.append(arg)
        elif arg in ("-p", "--package", "--test", "-E", "--filterset", "--max-fail",
                     "--test-threads", "--status-level", "--final-status-level", "--show-progress", "--no-tests"):
            value = next(args, None)
            if value is None:
                return None
            if arg in ("-p", "--package", "--test", "-E", "--filterset"):
                build.extend((arg, value))
            if arg not in ("-p", "--package", "--test"):
                run.extend((arg, value))
        else:
            return None
    return build, run


def run_nextest(selection, finish, **options):
    """Compile once under the lock. Nextest can then run the exact listed binaries."""
    build, run = selection
    with tempfile.TemporaryDirectory() as folder:
        metadata = ["--cargo-metadata", str(Path(folder) / "cargo.json")]
        binaries = ["--binaries-metadata", str(Path(folder) / "binaries.json")]
        with turn() as env:
            for command, path in (
                (["cargo", "metadata", "--locked", "--format-version", "1", "--all-features",
                  "--filter-platform", "host-tuple"], metadata[1]),
                (["cargo", "nextest", "list", "--list-type", "binaries-only", "--message-format", "json",
                  *metadata, *build], binaries[1]),
            ):
                # Verify normally combines stderr and stdout. Keep diagnostics out of JSON.
                capture = dict(options)
                if capture.get("stderr") == subprocess.STDOUT:
                    capture["stderr"] = capture.get("stdout")
                with open(path, "wb") as output:
                    capture["stdout"] = output
                    code = finish(command, env=env, **capture)
                if code != 0:
                    return code
        return finish(["cargo", "nextest", "run", *metadata, *binaries, *run], **options)


def run(command, finish, **options):
    """Only compilation holds the turn. Even a hung test leaves other builds free."""
    cwd = Path(options.get("cwd", "."))
    with keep_target(cwd), workspace_wrapper(cwd):
        if local() and not os.environ.get("IBIS_BUILD_TURN") and (selection := nextest_selection(command, cwd)):
            return run_nextest(selection, finish, **options)
        return run_protected(command, finish, **options)


def run_protected(command, finish, **options):
    with turn() as env:
        if env is None:
            return finish(command, **options)
        build = None
        if command[:2] == ["cargo", "test"] or command[:3] == ["cargo", "nextest", "run"]:
            build = test_build(command)
        elif command[:3] == ["dotnet", "run", "--project"]:
            build = ["dotnet", "build", command[3]]
            command = [*command, "--no-build"]
        if build is None:
            return finish(command, env=env, **options)
        code = finish(build, env=env, **options)
    return finish(command, **options) if code == 0 else code


def execute(command, env=None, **options):
    flags = 0
    if env is not None:
        if os.name == "nt":
            flags = subprocess.BELOW_NORMAL_PRIORITY_CLASS
        else:
            command = ["nice", "-n", "10", *command]
    code = subprocess.run(command, env=env, creationflags=flags, **options).returncode
    return code if code >= 0 else 128 - code


if __name__ == "__main__":
    if sys.argv[1] == "--gnome":
        gnome(sys.argv[2:])
    sys.exit(run(sys.argv[1:], execute))

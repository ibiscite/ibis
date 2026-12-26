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
        sleep(min(5, left))
        held = take(lock)

    deadline = monotonic() + MEMORY_WAIT
    free = available()
    if free < 5 * GIB:
        print("Waiting for 5 GiB of available memory.", file=sys.stderr, flush=True)
    while free < 5 * GIB:
        left = deadline - monotonic()
        if left <= 0:
            if free < 2 * GIB:
                sys.exit("Build stopped. After 10 minutes, less than 2 GiB is available.")
            jobs = "keeping CARGO_BUILD_JOBS" if "CARGO_BUILD_JOBS" in os.environ else "using one worker"
            print(f"Still below 5 GiB after 10 minutes, {jobs}.", file=sys.stderr, flush=True)
            return 1
        sleep(min(5, left))
        free = available()
    return min(4, free // (3 * GIB))


@contextmanager
def turn(cwd=Path(".")):
    if os.environ.get("IBIS_BUILD_TURN"):
        yield os.environ
        return
    QUEUE.mkdir(parents=True, exist_ok=True)
    target = (cwd / os.environ.get("CARGO_TARGET_DIR", "target")).resolve()
    with tempfile.NamedTemporaryFile("w", dir=QUEUE, prefix="target-", encoding="utf-8", newline="\n") as note:
        # Windows removes the note on close, even after a crash. Elsewhere sweep checks its lock.
        if os.name != "nt":
            import fcntl
            fcntl.flock(note, fcntl.LOCK_EX)
        note.write(target.as_posix() + "\n")
        note.flush()
        with (QUEUE / "turn.lock").open("a") as lock:
            jobs = wait(lock)
            env = dict(os.environ, IBIS_BUILD_TURN="1")
            env.setdefault("CARGO_BUILD_JOBS", str(jobs))
            yield env


if __name__ == "__main__":
    with turn() as env:
        if os.name != "nt":
            os.nice(10)
        flags = subprocess.BELOW_NORMAL_PRIORITY_CLASS if os.name == "nt" else 0
        sys.exit(subprocess.run(sys.argv[1:], env=env, creationflags=flags).returncode)

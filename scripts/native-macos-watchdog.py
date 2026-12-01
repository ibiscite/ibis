"""Run the native Swift tests and capture stacks if their output stops."""
import errno
import os
import pty
import re
import select
import signal
import subprocess
import sys
import time
import tty
import uuid
from concurrent.futures import ThreadPoolExecutor
from contextlib import suppress
from pathlib import Path

RUN_MARKER = "IBIS_NATIVE_TEST_RUN"
TEST_START = re.compile(rb"Test Case '(.+)' started")


def ibis_from_run(pid, marker):
    # Rust detaches the daemon, so it can already have been reparented.
    details = subprocess.run(
        ["/bin/ps", "eww", "-p", str(pid), "-o", "command="],
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
    ).stdout
    return marker in details.split()


def test_processes(root, marker):
    rows = subprocess.check_output(["/bin/ps", "-axo", "pid=,ppid=,comm="], text=True)
    processes = {}
    for row in rows.splitlines():
        pid, parent, command = row.strip().split(maxsplit=2)
        processes[int(pid)] = int(parent), Path(command).name

    def descends_from_runner(parent):
        while parent > 1 and parent in processes:
            if parent == root:
                return True
            parent = processes[parent][0]
        return False

    return {
        pid: name
        for pid, (parent, name) in processes.items()
        if (name == "xctest" and descends_from_runner(parent))
        or (name == "ibis" and ibis_from_run(pid, marker))
    }


def sample_process(item):
    pid, name = item
    header = f"\n--- {name} (PID {pid}) ---\n".encode()
    try:
        result = subprocess.run(
            ["/usr/bin/sample", str(pid), "5", "1", "-file", "/dev/stdout"],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=15,
        )
        return header + result.stdout
    except subprocess.TimeoutExpired as error:
        return header + (error.stdout or b"") + b"sample exceeded 15 seconds\n"


def write_output(data):
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()


def report_hang(log, runner, processes, seconds, last_test):
    log.parent.mkdir(parents=True, exist_ok=True)
    message = f"Native Mac tests produced no output for {seconds:g} seconds. Last started test: {last_test}.\n"
    with log.open("wb") as artifact:
        artifact.write(message.encode())
        write_output(message.encode())
        # Sample concurrently so all stacks describe the same stall.
        targets = {runner: "Swift test runner", **processes}
        with ThreadPoolExecutor() as workers:
            for report in workers.map(sample_process, targets.items()):
                artifact.write(report)
                write_output(report)


def stop_runner(process):
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    except PermissionError:
        with suppress(ProcessLookupError, PermissionError):
            process.kill()
    # A failed signal must not turn a hang report into another unbounded wait.
    with suppress(subprocess.TimeoutExpired):
        process.wait(timeout=5)


def watch(command, log, seconds):
    run_id = uuid.uuid4().hex
    marker = f"{RUN_MARKER}={run_id}".encode()
    master, slave = pty.openpty()
    try:
        # XCTest gets a terminal for line-buffered output even in hosted CI.
        tty.setraw(slave)
        process = subprocess.Popen(
            command, stdin=subprocess.DEVNULL, stdout=slave, stderr=slave,
            start_new_session=True, env={**os.environ, RUN_MARKER: run_id},
        )
    except BaseException:
        os.close(master)
        raise
    finally:
        os.close(slave)
    deadline = time.monotonic() + seconds
    last_test = "none"
    partial = b""
    timed_out = False
    try:
        while (remaining := deadline - time.monotonic()) > 0:
            if not select.select([master], [], [], min(remaining, 1))[0]:
                if process.poll() is not None:
                    return process.returncode
                continue
            try:
                chunk = os.read(master, 65536)
            except OSError as error:
                if error.errno != errno.EIO:
                    raise
                chunk = b""
            if not chunk:
                try:
                    return process.wait(timeout=max(0, deadline - time.monotonic()))
                except subprocess.TimeoutExpired:
                    break
            deadline = time.monotonic() + seconds
            write_output(chunk)
            *lines, partial = (partial + chunk).split(b"\n")
            for line in lines:
                if match := TEST_START.search(line):
                    last_test = match[1].decode(errors="replace")

        timed_out = True
        try:
            report_hang(log, process.pid, test_processes(process.pid, marker), seconds, last_test)
        finally:
            # XCTest and ibis may leave the Swift runner's process group.
            for pid in test_processes(process.pid, marker):
                with suppress(ProcessLookupError, PermissionError):
                    os.kill(pid, signal.SIGKILL)
        return 124
    finally:
        os.close(master)
        if timed_out or process.poll() is None:
            stop_runner(process)


if __name__ == "__main__":
    log, *command = sys.argv[1:]
    timeout = int(os.environ.get("IBIS_NATIVE_TEST_IDLE_SECONDS", "240"))
    if timeout < 1:
        raise SystemExit("IBIS_NATIVE_TEST_IDLE_SECONDS must be positive.")
    status = watch(command, Path(log), timeout)
    sys.exit(status if status >= 0 else 128 - status)

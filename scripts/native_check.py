"""Shared evidence and private child environments for real desktop journeys."""
from contextlib import contextmanager
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from time import monotonic, sleep

ROOT = Path(__file__).resolve().parents[1]
STEPS = ("welcome", "shortcut", "search", "cite", "undo", "home", "settings", "quit")


class Unavailable(Exception):
    """An occupied or inaccessible desktop."""


def profile_environment(root, *, shots=False):
    root = Path(root)
    if not root.is_absolute() or not root.is_dir() or root.resolve() != root or any(root.iterdir()):
        raise ValueError("Expected an empty, absolute, unlinked test directory")
    env = {k: v for k, v in os.environ.items() if not k.startswith("IBIS_")}
    env.update(IBIS_TEST_ROOT=str(root), IBIS_TEST_PROFILE="shots" if shots else "1")
    for directory, names in (
        ("home", "HOME USERPROFILE"), ("config", "IBIS_CONFIG_DIR APPDATA XDG_CONFIG_HOME"),
        ("data", "XDG_DATA_HOME"), ("cache", "XDG_CACHE_HOME LOCALAPPDATA"),
        ("run", "XDG_RUNTIME_DIR"), ("tmp", "TMPDIR TMP TEMP"),
    ):
        path = root / directory
        path.mkdir(mode=0o700)
        env.update(dict.fromkeys(names.split(), str(path)))
    if os.name == "nt":
        env.update(HOMEDRIVE=root.drive, HOMEPATH=env["HOME"][len(root.drive):])
    return env


class TestProfile(tempfile.TemporaryDirectory):
    def cleanup(self):
        # Windows may still be releasing the detached engine's file handles.
        deadline = monotonic() + 5
        while True:
            try:
                return super().cleanup()
            except PermissionError as error:
                if getattr(error, "winerror", None) != 32 or monotonic() >= deadline:
                    raise
                sleep(.1)


@contextmanager
def profile(*, shots=False):
    with TestProfile(prefix="ib-") as directory:
        yield profile_environment(Path(directory).resolve(), shots=shots)


@contextmanager
def desktop_lock():
    if os.name == "nt":
        import ctypes
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel.CreateMutexW.restype = ctypes.c_void_p
        handle = kernel.CreateMutexW(None, False, r"Local\IbisDesktopCheck")
        if not handle:
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            if ctypes.get_last_error() == 183:  # ERROR_ALREADY_EXISTS
                raise Unavailable()
            yield
        finally:
            kernel.CloseHandle(ctypes.c_void_p(handle))
    else:
        import fcntl
        with (Path(tempfile.gettempdir()) / f"ibis-try-{os.getuid()}.lock").open("a") as lock:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                raise Unavailable() from None
            yield


def passed(report):
    return (report.get("result") == "pass" and
            [(s.get("id"), s.get("result")) for s in report.get("steps", [])] ==
            [(name, "pass") for name in STEPS])


def run(system, backend, artifacts, journey, *, output=None, build=None):
    """The last pass is invalidated before build, even on an uncatchable interruption."""
    output = output or ROOT / ".local" / "try" / f"{system}.json"
    output.parent.mkdir(parents=True, exist_ok=True)
    start = monotonic()
    steps = []
    report = dict(system=system, backend=backend, steps=steps, shots=None, result="fail",
                  reason="interrupted", date=datetime.now(timezone.utc).isoformat())

    def save():
        report["seconds"] = round(monotonic() - start, 3)
        with tempfile.NamedTemporaryFile("w", dir=output.parent, delete=False) as file:
            json.dump(report, file, indent=2)
        os.replace(file.name, output)

    @contextmanager
    def step(name):
        if len(steps) >= len(STEPS) or name != STEPS[len(steps)]:
            raise ValueError("Missing or out-of-order step")
        row = dict(id=name, result="fail", reason="interrupted")
        steps.append(row)
        save()
        then = monotonic()
        try:
            yield
            row.update(result="pass")
            del row["reason"]
        finally:
            row["seconds"] = round(monotonic() - then, 3)

    try:
        with desktop_lock():
            save()
            try:
                report["revision"] = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
                report["dirty"] = bool(subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT))
                if not artifacts:
                    raise FileNotFoundError()
                if build:
                    subprocess.run(build, cwd=ROOT, check=True)
                digest = hashlib.sha256()
                for artifact in artifacts:
                    with artifact.open("rb") as stream:
                        digest.update(hashlib.file_digest(stream, "sha256").digest())
                report["build"] = digest.hexdigest()
                with profile() as env:
                    journey(env, step)
                report["result"] = "pass"
                if not passed(report):
                    raise ValueError("Incomplete journey")
                del report["reason"]
            except (Exception, KeyboardInterrupt) as error:
                status = "unavailable" if isinstance(error, Unavailable) else "fail"
                reason = ("desktop" if status == "unavailable" else
                          "missing-tool" if isinstance(error, FileNotFoundError) else
                          "interrupted" if isinstance(error, KeyboardInterrupt) else "check-failed")
                report.update(result=status, reason=reason)
                if steps and steps[-1]["result"] != "pass":
                    steps[-1].update(result=status, reason=reason)
                print(f"{system} {steps[-1]['id'] if steps else 'setup'}: {reason}", file=sys.stderr)
            save()
            if passed(report):
                print(f"{system} {backend} passed in {report['seconds']}s")
            return {"pass": 0, "fail": 1, "unavailable": 2}[report["result"]]
    except Unavailable:
        print("Desktop in use", file=sys.stderr)
        return 2

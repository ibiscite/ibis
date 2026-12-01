"""Exercise the watchdog timeout and process-group cleanup in a real PTY."""
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest


WATCHDOG = Path(__file__).with_name("native-macos-watchdog.py")
TEST_NAME = "-[InventedTests testStall]"
STALL = f"import time; print(\"Test Case '{TEST_NAME}' started.\", flush=True); time.sleep(5)"
PROBE = """
import os
import runpy
import subprocess
import sys
from unittest.mock import patch

deny_group = sys.argv.pop(1) == "deny"
run = subprocess.run
killpg = os.killpg
group_signals = 0

def sample_quickly(command, *args, **kwargs):
    if command[0] == "/usr/bin/sample":
        return subprocess.CompletedProcess(command, 0, stdout=b"invented stack sample")
    return run(command, *args, **kwargs)

def signal_group(pid, sig):
    global group_signals
    group_signals += 1
    if group_signals != 1:
        raise AssertionError("sent another signal to the runner's process group")
    if deny_group:
        raise PermissionError("invented process group denial")
    killpg(pid, sig)

sys.argv = sys.argv[1:]
with patch("subprocess.run", sample_quickly), patch("os.killpg", signal_group):
    runpy.run_path(sys.argv[0], run_name="__main__")
"""


@unittest.skipUnless(sys.platform == "darwin", "requires the Mac watchdog")
class WatchdogTests(unittest.TestCase):
    def test_repeated_stalls_report_exit_124(self):
        with TemporaryDirectory() as temporary:
            for attempt, permission in enumerate(("allow", "deny", "allow", "deny")):
                with self.subTest(attempt=attempt, permission=permission):
                    report = Path(temporary) / f"hang-{attempt}.txt"
                    result = subprocess.run(
                        [sys.executable, "-c", PROBE, permission, str(WATCHDOG), str(report),
                         sys.executable, "-c", STALL],
                        env={**os.environ, "IBIS_NATIVE_TEST_IDLE_SECONDS": "1"},
                        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=12,
                    )
                    self.assertEqual(result.returncode, 124, result.stdout)
                    self.assertNotIn("Traceback", result.stdout)
                    self.assertIn(f"Last started test: {TEST_NAME}", result.stdout)
                    self.assertIn("invented stack sample", report.read_text())


if __name__ == "__main__":
    unittest.main()

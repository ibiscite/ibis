"""One build at a time on a computer, and whole test suites too, but not chosen tests."""

import contextlib
import io
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import build_turn

HERE = Path(__file__).resolve().parent


class Builds(unittest.TestCase):
    def setUp(self):
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        for patch in (mock.patch.dict(os.environ, HOME=home.name),
                      mock.patch.multiple(build_turn, QUEUE=Path(home.name) / ".cache/ibis-build",
                                          available=lambda: 8 * build_turn.GIB,
                                          quiet=lambda: True, disk=lambda: 99 * build_turn.GIB)):
            patch.start()
            self.addCleanup(patch.stop)
        for name in ("CI", "IBIS_BUILD_TURN", "CARGO_BUILD_JOBS"):
            os.environ.pop(name, None)

    def test_another_process_has_to_wait_and_a_crash_frees_the_turn(self):
        crash = """import os, build_turn
build_turn.available = lambda: 8 * build_turn.GIB
build_turn.quiet = lambda: True
build_turn.disk = lambda: 99 * build_turn.GIB
build_turn.TURN_WAIT = 0
with build_turn.turn():
    os._exit(17)
"""
        def attempt():
            return subprocess.run([sys.executable, "-B", "-c", crash], cwd=HERE, timeout=10, capture_output=True, text=True)

        with build_turn.turn():
            blocked = attempt()
        self.assertEqual(blocked.returncode, 1)
        self.assertIn("60 minutes for a turn", blocked.stderr)
        self.assertEqual([attempt().returncode, attempt().returncode], [17, 17])

    def test_the_build_and_a_whole_suite_hold_the_turn_and_the_test_exit_code_survives(self):
        nextest = ["cargo", "nextest", "run", "--locked"]
        gtk = ["cargo", "test", "--locked", "--bin", "ibis-gtk"]
        contracts = ["dotnet", "run", "--project", "native/windows/ContractTests"]
        for command, build, whole in (
            (nextest + ["--no-fail-fast", "--max-fail", "5", "-E", "test(one)"], nextest + ["-E", "test(one)", "--no-run"], False),
            (nextest + ["one"], nextest + ["one", "--no-run"], False),
            (nextest + ["--max-fail", "5", "--workspace"], nextest + ["--workspace", "--no-run"], True),
            (gtk + ["--", "--skip", "one"], gtk + ["--no-run"], True),
            (gtk + ["one", "--", "--exact"], gtk + ["one", "--no-run"], False),
            (contracts, ["dotnet", "build", contracts[-1]], False),
        ):
            with self.subTest(command=command):
                calls = []

                def finish(words, env=None):
                    calls.append((words, env is not None and "IBIS_BUILD_TURN" in env))
                    return 0 if words == build else 13

                self.assertEqual(build_turn.run(command, finish), 13)
                run = [*contracts, "--no-build"] if command == contracts else command
                self.assertEqual(calls, [(build, True), (run, whole)])
                calls.clear()
                with mock.patch.dict(os.environ, CI="true"):
                    self.assertEqual(build_turn.run(command, finish), 13)
                self.assertEqual(calls, [(command, False)])

    def test_a_hung_suite_lets_go_of_the_turn(self):
        def free():
            with (build_turn.QUEUE / "turn.lock").open("a") as lock:
                return build_turn.take(lock)

        with build_turn.turn(limit=.2):
            self.assertFalse(free())
            self.assertTrue(build_turn.wait_until(free, 5, "Waiting"))

    def test_a_busy_machine_starts_with_one_job_after_a_short_wait(self):
        with mock.patch.multiple(build_turn, quiet=lambda: False, QUIET_WAIT=0), build_turn.turn() as env:
            self.assertEqual(env["CARGO_BUILD_JOBS"], "1")

    def test_too_little_memory_stops_the_build(self):
        with mock.patch.multiple(build_turn, available=lambda: build_turn.GIB), \
                contextlib.redirect_stderr(io.StringIO()), self.assertRaisesRegex(SystemExit, "2 GiB"), build_turn.turn():
            self.fail("started without enough memory")

    def test_too_little_disk_starts_no_build_and_ends_one(self):
        with mock.patch.object(build_turn, "disk", lambda: 19 * build_turn.GIB), \
                self.assertRaisesRegex(SystemExit, "20 GiB of disk"), build_turn.turn():
            self.fail("started without enough disk")
        wait = subprocess.Popen.wait
        with mock.patch.object(build_turn, "disk", lambda: 14 * build_turn.GIB), \
                mock.patch.object(subprocess.Popen, "wait", lambda self, limit=None: wait(self, limit and .1)), \
                contextlib.redirect_stderr(io.StringIO()) as said:
            code = build_turn.execute([sys.executable, "-c", "import time; time.sleep(30)"])
        self.assertNotEqual(code, 0)
        self.assertIn("15 GiB", said.getvalue())


if __name__ == "__main__":
    unittest.main()

"""One build at a time on a computer, and never while its tests run."""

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
                                          available=lambda: 8 * build_turn.GIB)):
            patch.start()
            self.addCleanup(patch.stop)
        for name in ("CI", "IBIS_BUILD_TURN", "CARGO_BUILD_JOBS"):
            os.environ.pop(name, None)

    def test_another_process_has_to_wait_and_a_crash_frees_the_turn(self):
        crash = """import os, build_turn
build_turn.available = lambda: 8 * build_turn.GIB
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

    def test_only_the_build_holds_the_turn_and_the_test_exit_code_survives(self):
        nextest = ["cargo", "nextest", "run", "--locked"]
        gtk = ["cargo", "test", "--locked", "--bin", "ibis-gtk"]
        contracts = ["dotnet", "run", "--project", "native/windows/ContractTests"]
        for command, build in (
            (nextest + ["--no-fail-fast", "--max-fail", "5", "-E", "test(one)"], nextest + ["-E", "test(one)", "--no-run"]),
            (gtk + ["--", "--skip", "one"], gtk + ["--no-run"]),
            (contracts, ["dotnet", "build", contracts[-1]]),
        ):
            with self.subTest(command=command):
                calls = []

                def finish(words, env=None):
                    calls.append((words, env is not None and "IBIS_BUILD_TURN" in env))
                    return 0 if env else 13

                self.assertEqual(build_turn.run(command, finish), 13)
                self.assertEqual(calls, [(build, True), (command, False)])
                calls.clear()
                with mock.patch.dict(os.environ, CI="true"):
                    self.assertEqual(build_turn.run(command, finish), 13)
                self.assertEqual(calls, [(command, False)])

    def test_too_little_memory_stops_the_build(self):
        with mock.patch.multiple(build_turn, available=lambda: build_turn.GIB, MEMORY_WAIT=0), \
                contextlib.redirect_stderr(io.StringIO()), self.assertRaisesRegex(SystemExit, "2 GiB"), build_turn.turn():
            self.fail("started without enough memory")


if __name__ == "__main__":
    unittest.main()

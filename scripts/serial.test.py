"""Builds wait for each other and for memory. Tests run outside the turn."""

import contextlib
import io
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import build_turn
import verify

HERE = Path(__file__).resolve().parent


class Builds(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.home = Path(directory.name)
        self.target = self.home / "build folder"
        self.target.mkdir()
        env = mock.patch.dict(os.environ, HOME=str(self.home), CARGO_TARGET_DIR=str(self.target))
        env.start()
        self.addCleanup(env.stop)
        for name in ("CI", "IBIS_BUILD_TURN", "CARGO_BUILD_JOBS"):
            os.environ.pop(name, None)
        queue = mock.patch.multiple(build_turn, QUEUE=self.home / ".cache/ibis-build",
                                    available=lambda: 8 * build_turn.GIB)
        queue.start()
        self.addCleanup(queue.stop)

    def test_wait_once_then_size_the_build_from_what_is_free_now(self):
        memory = [n * build_turn.GIB for n in (3, 4, 6)]
        with mock.patch.object(build_turn, "available", side_effect=memory), \
                mock.patch.object(build_turn, "sleep"), \
                contextlib.redirect_stderr(io.StringIO()) as said, build_turn.turn() as env:
            self.assertEqual(env["CARGO_BUILD_JOBS"], "2")
            self.assertEqual(len(said.getvalue().splitlines()), 1)
            self.assertIn("5 GiB", said.getvalue())
        self.assertNotIn("CARGO_BUILD_JOBS", os.environ)

    def test_a_long_queue_still_leaves_ten_minutes_for_memory(self):
        now = 0

        def sleep(seconds):
            nonlocal now
            now += seconds

        def memory():
            self.assertGreaterEqual(now, 40 * 60)
            return 2 * build_turn.GIB

        with mock.patch.multiple(build_turn, monotonic=lambda: now, sleep=sleep, available=memory,
                                 take=lambda lock: now >= 40 * 60), \
                contextlib.redirect_stderr(io.StringIO()) as said, build_turn.turn() as env:
            self.assertEqual(now, 50 * 60)
            self.assertEqual(env["CARGO_BUILD_JOBS"], "1")
            self.assertEqual(said.getvalue().count("one worker"), 1)
            self.assertEqual(len(said.getvalue().splitlines()), 3)

    def test_sweep_spares_the_target_while_waiting_for_memory(self):
        def low_memory():
            self.assertTrue(self.needed(self.target))
            self.assertTrue(self.needed(self.home))
            self.assertFalse(self.needed(HERE))
            return 2 * build_turn.GIB - 1

        with mock.patch.multiple(build_turn, available=low_memory, MEMORY_WAIT=0), contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaisesRegex(SystemExit, "less than 2 GiB"), build_turn.turn():
                self.fail("started without enough memory")
        self.assertFalse(self.needed(self.target))

    def test_nested_command_keeps_the_turn_and_the_chosen_jobs(self):
        os.environ["CARGO_BUILD_JOBS"] = "7"
        with build_turn.turn() as env:
            result = subprocess.run([shutil.which("bash"), HERE / "serial.sh", sys.executable, "-c",
                                     "import os, sys; sys.exit(int(os.environ['CARGO_BUILD_JOBS']))"],
                                    env=dict(env, PYTHON=sys.executable), timeout=15)
        self.assertEqual(result.returncode, 7)

    def needed(self, folder):
        # Ask the same question as both passes of sweep, without touching any checkout.
        sweep = (HERE / "sweep.sh").read_text(encoding="utf-8")
        probe = sweep[sweep.index("building()"):sweep.index("freed=0")]
        system = "windows" if os.name == "nt" else "unix"
        result = subprocess.run([shutil.which("bash"), "-c", probe + 'os=$1; building "$2"', "bash",
                                 system, folder], timeout=10)
        self.assertIn(result.returncode, (0, 1))
        return result.returncode == 0

    def test_another_process_has_to_wait_and_a_crash_frees_the_turn(self):
        crash = """import os, build_turn
build_turn.available = lambda: 8 * build_turn.GIB
build_turn.TURN_WAIT = 0
with build_turn.turn():
    os._exit(17)
"""
        def attempt():
            return subprocess.run([sys.executable, "-B", "-c", crash], cwd=HERE, timeout=10,
                                  capture_output=True, text=True)

        with build_turn.turn():
            blocked = attempt()
            self.assertEqual(blocked.returncode, 1)
            self.assertIn("60 minutes for a turn", blocked.stderr)
        crashed = attempt()
        self.assertEqual(crashed.returncode, 17, crashed.stderr)
        self.assertFalse(self.needed(self.target))
        with build_turn.turn():
            self.assertTrue(self.needed(self.target))

    def test_only_local_compilation_takes_the_turn(self):
        fixes, steps, _ = verify.plan(["Cargo.lock", "scripts/gen.mjs"], "linux", quick=True)
        generate = dict(fixes)["generated files"]
        lint, tests = dict(steps)["lint"], dict(steps)["tests"]
        calls = []

        def finish(command, **options):
            held = any(build_turn.QUEUE.glob("target-*"))
            self.assertEqual(held, "IBIS_BUILD_TURN" in options.get("env", {}))
            calls.append((command, held))
            return 0

        with mock.patch.object(verify, "finish", finish):
            verify.check(generate)
            verify.check(lint)
            verify.check(tests)
            os.environ["CI"] = "true"
            verify.check(generate)
            verify.check(lint)
            verify.check(tests)
        self.assertEqual(calls, [(generate, True), (lint, True), ([*verify.NEXTEST, "--no-run", "-E", tests[-1]], True),
                                 (tests, False), (generate, False), (lint, False), (tests, False)])
        del os.environ["CI"]
        with mock.patch.object(verify, "finish", return_value=9) as failed:
            self.assertEqual(verify.check(tests), 9)
            failed.assert_called_once()


if __name__ == "__main__":
    unittest.main()

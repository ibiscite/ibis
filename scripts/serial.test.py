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
        for name in ("CI", "IBIS_BUILD_TURN", "CARGO_BUILD_JOBS", "CARGO_BUILD_TARGET", "CARGO_BUILD_BUILD_DIR",
                     "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER"):
            os.environ.pop(name, None)
        queue = mock.patch.multiple(build_turn, QUEUE=self.home / ".cache/ibis-build",
                                    available=lambda: 8 * build_turn.GIB, _one_worker_until=0)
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

    def test_next_build_notices_a_free_turn_within_a_quarter_second(self):
        with mock.patch.object(build_turn, "take", side_effect=[False, True]), \
                mock.patch.object(build_turn, "sleep") as pause, contextlib.redirect_stderr(io.StringIO()):
            build_turn.wait(None)
        pause.assert_called_once()
        self.assertLessEqual(pause.call_args.args[0], .25)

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

    def test_one_verification_waits_once_for_memory_but_takes_each_build_turn(self):
        now = 0

        def sleep(seconds):
            nonlocal now
            now += seconds

        with mock.patch.multiple(build_turn, monotonic=lambda: now, sleep=sleep,
                                 available=lambda: 3 * build_turn.GIB), \
                mock.patch.object(build_turn, "take", wraps=build_turn.take) as take, \
                contextlib.redirect_stderr(io.StringIO()):
            for step in range(3):
                with build_turn.turn() as env:
                    self.assertEqual(env["CARGO_BUILD_JOBS"], "1")
                self.assertEqual(now, build_turn.MEMORY_WAIT + step)
                now += 1
            self.assertEqual(take.call_count, 3)
            # A later command must not renew the first fallback indefinitely.
            now = 2 * build_turn.MEMORY_WAIT
            with build_turn.turn():
                self.assertEqual(now, 3 * build_turn.MEMORY_WAIT)

    def test_recent_wait_never_skips_low_memory_or_allows_extra_workers(self):
        for free, jobs in [(2 * build_turn.GIB - 1, "1"), (3 * build_turn.GIB, "2")]:
            with self.subTest(free=free, jobs=jobs), \
                    mock.patch.dict(os.environ, CARGO_BUILD_JOBS=jobs), \
                    mock.patch.multiple(build_turn, monotonic=lambda: 10, _one_worker_until=100), \
                    mock.patch.object(build_turn, "available", side_effect=[free, 6 * build_turn.GIB]), \
                    mock.patch.object(build_turn, "sleep") as pause, \
                    contextlib.redirect_stderr(io.StringIO()), build_turn.turn() as env:
                pause.assert_called_once()
                self.assertEqual(env["CARGO_BUILD_JOBS"], jobs)
                self.assertEqual(build_turn._one_worker_until, 0)

    def test_sweep_spares_the_target_while_waiting_for_memory(self):
        def low_memory():
            self.assertTrue(self.needed(self.target))
            self.assertTrue(self.needed(self.home))
            self.assertFalse(self.needed(HERE))
            return 2 * build_turn.GIB - 1

        with mock.patch.multiple(build_turn, available=low_memory, MEMORY_WAIT=0), contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaisesRegex(SystemExit, "less than 2 GiB"), build_turn.keep_target(), build_turn.turn():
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
with build_turn.keep_target(), build_turn.turn():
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
        with build_turn.keep_target(), build_turn.turn():
            self.assertTrue(self.needed(self.target))

    def test_sweep_spares_running_tests_while_the_next_build_can_start(self):
        def finish(command, env=None):
            if env is None:
                with (build_turn.QUEUE / "turn.lock").open("a") as lock:
                    self.assertTrue(build_turn.take(lock))
                self.assertTrue(self.needed(self.target))
                raise TimeoutError
            return 0

        with self.assertRaises(TimeoutError):
            build_turn.run(["cargo", "nextest", "run"], finish)
        self.assertFalse(self.needed(self.target))

    @unittest.skipIf(os.name == "nt", "The workspace wrapper is a POSIX executable")
    def test_shared_target_keeps_the_checkout_wrapper_after_releasing_the_turn(self):
        calls = []

        def finish(command, env=None):
            env = os.environ if env is None else env
            calls.append((env.get("RUSTC_WORKSPACE_WRAPPER"), "IBIS_BUILD_TURN" in env))
            return 0

        wrapper = str(HERE / "workspace-rustc.sh")
        for command in (["cargo", "test"], ["cargo", "nextest", "run", "--locked"]):
            calls.clear()
            build_turn.run(command, finish)
            self.assertEqual(calls, [(wrapper, True), (wrapper, False)])
            self.assertNotIn("RUSTC_WORKSPACE_WRAPPER", os.environ)
        self.assertEqual(subprocess.check_output([wrapper, sys.executable, "-c",
                                                  "import sys; print(sys.argv[1])", "two words"]), b"two words\n")

    def test_leave_private_targets_ci_and_custom_wrappers_alone(self):
        for settings in ({"CARGO_TARGET_DIR": str(Path.cwd() / "target")}, {"CI": "1"},
                         {"RUSTC_WORKSPACE_WRAPPER": "custom"}, {"CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER": "custom"}):
            with self.subTest(settings=settings), mock.patch.dict(os.environ, settings):
                def finish(command, env=None):
                    self.assertEqual((env or os.environ).get("RUSTC_WORKSPACE_WRAPPER"),
                                     settings.get("RUSTC_WORKSPACE_WRAPPER"))
                    return 0

                build_turn.run(["cargo", "build"], finish)

    def test_nextest_runs_the_built_selection_without_a_second_cargo_build(self):
        calls = []
        with mock.patch.dict(os.environ, CARGO_TARGET_DIR=str(Path.cwd() / "target")):
            def finish(command, env=None, **options):
                calls.append(command)
                if env is None:
                    self.assertIn("--binaries-metadata", command)
                    self.assertIn("--cargo-metadata", command)
                    self.assertNotIn("--lib", command)
                    self.assertIn("test(one)", command)
                    for flag in ("--cargo-metadata", "--binaries-metadata"):
                        path = Path(command[command.index(flag) + 1])
                        self.assertTrue(path.read_bytes())
                    return 13
                options["stdout"].write(b"{}")
                return 0

            args = ["cargo", "nextest", "run", "--locked", "-p", "ibis", "--lib",
                    "-E", "test(one)", "--test-threads", "2", "--no-fail-fast"]
            self.assertEqual(build_turn.run(args, finish), 13)
            self.assertEqual(len(calls), 3)
            self.assertEqual(calls[0][:2], ["cargo", "metadata"])
            self.assertEqual(calls[0][-2:], ["--filter-platform", "host-tuple"])
            self.assertEqual(calls[1][:3], ["cargo", "nextest", "list"])
            self.assertIn("ibis", calls[1])
            self.assertNotIn("--test-threads", calls[1])
            self.assertIn("--test-threads", calls[2])
            self.assertFalse(Path(calls[2][calls[2].index("--binaries-metadata") + 1]).exists())

    def test_nextest_build_failure_leaves_no_metadata_and_preserves_diagnostics(self):
        with mock.patch.dict(os.environ, CARGO_TARGET_DIR=str(Path.cwd() / "target")):
            log = io.BytesIO()
            paths = []

            def finish(command, env=None, stdout=None, stderr=None):
                self.assertIs(stderr, log)
                self.assertIn("IBIS_BUILD_TURN", env)
                paths.append(Path(stdout.name))
                if command[1] == "metadata":
                    return 0
                stderr.write(b"error from compiler")
                return 42

            command = ["cargo", "nextest", "run", "--locked", "--workspace"]
            self.assertEqual(build_turn.run(command, finish, stdout=log, stderr=subprocess.STDOUT), 42)
            self.assertEqual(log.getvalue(), b"error from compiler")
            self.assertEqual(len(paths), 2)
            self.assertFalse(any(path.exists() for path in paths))

    def test_nextest_leaves_other_modes_alone(self):
        args = ["cargo", "nextest", "run", "--locked"]
        self.assertIsNone(build_turn.nextest_selection(args, Path.cwd()))  # Shared target
        with mock.patch.dict(os.environ, CARGO_TARGET_DIR=str(Path.cwd() / "target")):
            for custom in (["--no-run"], ["--profile", "quick"], ["--", "--skip", "slow"], ["-E"]):
                self.assertIsNone(build_turn.nextest_selection(args + custom, Path.cwd()))

    def test_custom_targets_and_linked_build_folders_are_not_private(self):
        command = ["cargo", "nextest", "run", "--locked"]
        with mock.patch.dict(os.environ, CARGO_BUILD_TARGET_DIR=str(self.target)):
            del os.environ["CARGO_TARGET_DIR"]
            self.assertIsNone(build_turn.nextest_selection(command, self.home))
            with build_turn.keep_target(self.home):
                self.assertTrue(self.needed(self.target))
        with mock.patch.dict(os.environ, CARGO_TARGET_DIR=str(self.home / "target")):
            for name in ("CARGO_BUILD_TARGET", "CARGO_BUILD_BUILD_DIR"):
                with mock.patch.dict(os.environ, {name: "custom"}):
                    self.assertIsNone(build_turn.nextest_selection(command, self.home))
            if os.name != "nt":
                (self.home / "target").symlink_to(self.target, target_is_directory=True)
                self.assertIsNone(build_turn.nextest_selection(command, self.home))

    def test_only_local_compilation_takes_the_turn(self):
        fixes, steps, _ = verify.plan(["Cargo.lock", "scripts/gen.mjs"], "linux", quick=True)
        generate = dict(fixes)["generated files"]
        lint, tests = dict(steps)["lint"], dict(steps)["tests"]
        calls = []

        def finish(command, **options):
            held = "IBIS_BUILD_TURN" in options.get("env", {})
            self.assertEqual(any(build_turn.QUEUE.glob("target-*")), build_turn.local())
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
        build = [*verify.NEXTEST, "--lib", "--test", "engine", "-E", tests[-1], "--no-run"]
        self.assertEqual(calls, [(generate, True), (lint, True), (build, True),
                                 (tests, False), (generate, False), (lint, False), (tests, False)])
        del os.environ["CI"]
        with mock.patch.object(verify, "finish", return_value=9) as failed:
            self.assertEqual(verify.check(tests), 9)
            failed.assert_called_once()

    def test_only_the_build_holds_the_turn_and_the_test_exit_code_survives(self):
        nextest = ["cargo", "nextest", "run", "--locked"]
        selected = ["-E", "test(one) + test(two)"]
        gtk = ["cargo", "test", "--locked", "--manifest-path", "native/linux/Cargo.toml", "--bin", "ibis-gtk"]
        contracts = ["dotnet", "run", "--project", "native/windows/ContractTests"]
        for command, build, run in (
            (nextest + ["--no-fail-fast"] + selected, nextest + selected + ["--no-run"], None),
            (gtk + ["--", "--include-ignored", "--skip", "one"], gtk + ["--no-run"], None),
            (contracts, ["dotnet", "build", contracts[-1]], contracts + ["--no-build"]),
        ):
            with self.subTest(command=command):
                calls = []

                def finish(words, env=None):
                    held = env is not None and "IBIS_BUILD_TURN" in env
                    calls.append((words, held))
                    return 0 if held else 13

                self.assertEqual(build_turn.run(command, finish), 13)
                self.assertEqual(calls, [(build, True), (run or command, False)])
                calls.clear()
                with mock.patch.dict(os.environ, CI="true"):
                    self.assertEqual(build_turn.run(command, finish), 13)
                    self.assertEqual(calls, [(command, False)])

    def test_a_build_that_prints_json_runs_once_and_keeps_stdout(self):
        command = ["cargo", "test", "--no-run", "--message-format=json-render-diagnostics"]
        with mock.patch.object(build_turn, "available", side_effect=[0, 6 * build_turn.GIB]), \
                mock.patch.object(build_turn, "sleep"), contextlib.redirect_stderr(io.StringIO()) as err, \
                contextlib.redirect_stdout(io.StringIO()) as out:
            def finish(words, env):
                self.assertEqual(words, command)
                self.assertIn("IBIS_BUILD_TURN", env)
                print('{"executable":"target/debug/example"}')
                return 0

            self.assertEqual(build_turn.run(command, finish), 0)
        self.assertEqual(out.getvalue(), '{"executable":"target/debug/example"}\n')
        self.assertIn("Waiting", err.getvalue())

    def test_gnome_shares_the_host_queue_and_memory_only_for_local_builds(self):
        with mock.patch.object(os, "execvp") as launch:
            build_turn.gnome(["--rm", "image"])
            _, args = launch.call_args.args
            self.assertIn(f"{build_turn.QUEUE}:/root/.cache/ibis-build", args)
            self.assertIn("/proc/meminfo:/run/ibis-meminfo:ro", args)
            self.assertIn(f"IBIS_HOST_TARGET={Path.cwd()}/target/gnome50", args)
            self.assertTrue((build_turn.QUEUE / "turn.lock").is_file())
            with mock.patch.dict(os.environ, CI="true"):
                build_turn.gnome(["--rm", "image"])
                launch.assert_called_with("docker", ["docker", "run", "-e", "CI", "--rm", "image"])


if __name__ == "__main__":
    unittest.main()

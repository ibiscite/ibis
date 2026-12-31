"""A change runs the tests it can break, and leaves the slow ones it cannot to GitHub."""

import contextlib
import io
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import verify


def ran(filter, test):
    """Whether TEST is chosen: named before the tests left out, and not among them."""
    chosen, _, left = filter.partition(") - (")
    return test in chosen and test not in left


class Selection(unittest.TestCase):
    @unittest.skipIf(os.name == "nt", "Linux shell tool selection")
    def test_new_gtk_alone_cannot_run_the_linux_app(self):
        with tempfile.TemporaryDirectory() as folder:
            for name, body in {
                "uname": "echo Linux",
                "pkg-config": 'case "$*" in *libadwaita-1*) exit 1 ;; esac',
                "docker": "exit 1",
                "cargo": "exit 1",
            }.items():
                tool = Path(folder) / name
                tool.write_text("#!/bin/sh\n" + body + "\n", encoding="utf-8")
                tool.chmod(0o755)
            env = dict(os.environ, CI="1", PATH=folder + os.pathsep + os.environ["PATH"])
            result = subprocess.run(["bash", "scripts/dev.sh", "run"], cwd=verify.ROOT,
                                    env=env, capture_output=True, text=True)
            self.assertIn("No display in the container", result.stderr)

    @unittest.skipIf(os.name == "nt", "The release checks run in Bash on Linux")
    def test_release_jobs_together_run_the_local_checks_once(self):
        with tempfile.TemporaryDirectory() as folder:
            python = Path(folder) / "show-command"
            python.write_text('#!/bin/sh\necho "$@"\n', encoding="utf-8")
            python.chmod(0o755)
            env = dict(os.environ, CI="1", IBIS_PDFIUM="unused", PYTHON=str(python))

            def check(*args):
                return subprocess.check_output(["bash", "scripts/dev.sh", "check", *args], cwd=verify.ROOT,
                                               env=env, text=True).splitlines()

            parts = ("zotero", "quick-copy", "lookups")
            commands = [line for part in parts for line in check("release", part)]
            self.assertEqual(check("release"), ["scripts/tried.py", *commands])
            self.assertEqual(len(commands), 4)
            self.assertIn("what_the_zotero_app_answers", commands[0])
            self.assertIn("zotero_quick_copy -- --ignored", commands[1])
            self.assertIn("cargo build", commands[2])
            self.assertIn("scripts/lookups.py", commands[3])
            self.assertEqual(check("real"), ["scripts/tried.py", commands[0], *commands[2:]])

    @unittest.skipIf(os.name == "nt", "Quick check uses a POSIX cargo stand-in")
    def test_quick_check_runs_each_rust_test_once(self):
        with tempfile.TemporaryDirectory() as folder:
            cargo = Path(folder) / "cargo"
            cargo.write_text('#!/bin/sh\necho "$@"\n', encoding="utf-8")
            cargo.chmod(0o755)
            env = dict(os.environ, CI="1", IBIS_PDFIUM="unused", PATH=folder + os.pathsep + os.environ["PATH"])

            def check(*args):
                return subprocess.check_output(["bash", "scripts/dev.sh", "check", *args], cwd=verify.ROOT,
                                               env=env, text=True).splitlines()

            fmt = "fmt --all --check"
            lint = "clippy --all-targets --locked -- -D warnings"
            tests = "nextest run --locked --no-fail-fast"
            replies = "(binary_id(=ibis::daemon) and test(=shell_replies_are_captured_for_the_shells))"
            self.assertEqual(check("replies"), [fmt, f"nextest run --locked --test daemon --fail-fast -E {replies}"])
            self.assertEqual(check("after-replies", "--profile", "quick"),
                             [lint, f"{tests} -E !{replies} --profile quick"])
            for part, target, selection in (
                ("rust", "", "not ((binary_id(=ibis::all) or binary_id(=ibis::writer)) or binary_id(=ibis::daemon))"),
                ("rust-cli", "--test all --test writer ", "(binary_id(=ibis::all) or binary_id(=ibis::writer))"),
                ("rust-daemon", "--test daemon ", "binary_id(=ibis::daemon)"),
            ):
                env["IBIS_TEST_PART"] = part
                self.assertEqual(check("after-replies", "--profile", "quick"),
                                 ([lint] if part == "rust" else []) +
                                 [f"{tests} {target}-E !{replies} and ({selection}) --profile quick"])
            self.assertEqual(check(), [fmt, lint, tests])

    def test_slow_tests_run_only_for_their_area(self):
        writer = verify.tests(["crates/ibis-engine/src/write/bib.rs"], quick=False)
        self.assertIn("rdeps(=ibis-engine)", writer)
        self.assertFalse(ran(writer, "plugins::word"))
        pane = verify.tests(["plugins/word/session.mjs"], quick=False)
        self.assertTrue(ran(pane, "plugins::word"))
        self.assertTrue(ran(pane, "plugins::google_docs"))
        self.assertFalse(ran(pane, "plugins::libreoffice"))
        self.assertNotIn(") - (", verify.tests(["Cargo.lock"], quick=False))

    def test_plugin_checks_follow_the_code_loaded_by_each_editor(self):
        for quick in (False, True):
            for path, expected in (
                ("plugins/word/taskpane.mjs", ("plugins::word_revisions", "test(/^word::/")),
                ("plugins/word/scene.mjs", ("plugins::word_revisions", "plugins::google_docs")),
                ("plugins/google-docs/sidebar.html", ("plugins::google_docs", "test(/^word::gdocs::/")),
                ("crates/ibis-cli/src/word/gdocs/bridge.js", ("plugins::google_docs", "test(/^word::gdocs::/")),
                ("plugins/pandoc/_extensions/ibis/ibis.lua", ("fidelity::pandoc_filter_renders_what_the_bib_renders",)),
                ("plugins/test-profile.mjs", ("plugins::word_revisions", "plugins::libreoffice", "plugins::obsidian")),
            ):
                with self.subTest(path=path, quick=quick):
                    chosen = verify.tests([path], quick)
                    for name in expected:
                        self.assertTrue(ran(chosen, name), name)
            for file in ("client.mjs", "deadlines.generated.mjs", "action-errors.generated.mjs"):
                chosen = verify.tests(["plugins/word/" + file], quick)
                for name in ("plugins::word_revisions", "plugins::google_docs", "plugins::libreoffice"):
                    self.assertTrue(ran(chosen, name), (file, name))
                self.assertFalse(ran(chosen, "plugins::writer_leaves_what_a_person_wrote_alone"))

    def test_live_writer_groups_follow_the_addon_and_its_harness(self):
        names = ["plugins::writer_leaves_what_a_person_wrote_alone",
                 "plugins::writer_leaves_what_a_person_wrote_alone_second_group",
                 "plugins::writer_leaves_what_a_person_wrote_alone_third_group",
                 "plugins::writer_leaves_what_a_person_wrote_alone_fourth_group",
                 "plugins::writer_leaves_what_a_person_wrote_alone_fifth_group"]

        def groups(part):
            patterns = re.findall(r"test\(/([^/]+)/\)", part)
            return [name for name in names if any(re.search(pattern, name) for pattern in patterns)]

        for path in ("plugins/libreoffice/writer_live.test.mjs", "plugins/libreoffice/writer_live_test.py",
                     "plugins/libreoffice/extension/python/ibis.py", "crates/ibis-cli/tests/writer.rs",
                     "crates/ibis-cli/src/libreoffice.rs", "crates/ibis-engine/src/word/steps.rs",
                     "crates/ibis-engine/src/libreoffice.rs", "crates/ibis-engine/src/service/document/fields.rs",
                     "crates/ibis-engine/src/protocol.rs", "crates/ibis-csl/src/lib.rs",
                     "crates/ibis-core/src/citable.rs", "crates/ibis-core/src/citable/text.rs",
                     "crates/ibis-os/src/paths.rs", "crates/ibis-cli/Cargo.toml"):
            for quick in (False, True):
                with self.subTest(path=path, quick=quick):
                    chosen, _, left = verify.tests([path], quick).partition(") - (")
                    self.assertEqual(groups(chosen), names)
                    self.assertEqual(groups(left), [])
        for path in ("crates/ibis-engine/src/write/bib.rs", "crates/ibis-cli/tests/records.rs"):
            with self.subTest(path=path):
                chosen, _, left = verify.tests([path], quick=False).partition(") - (")
                self.assertIn("rdeps(", chosen)
                self.assertEqual(groups(chosen), [])
                self.assertEqual(groups(left), names)

    def test_quick_runs_the_tests_beside_the_change(self):
        quick = verify.tests(["crates/ibis-engine/src/write/bib.rs", "crates/ibis-cli/tests/records.rs"], quick=True)
        self.assertIn("(package(=ibis-engine) & test(/^write(::|_tests::)/))", quick)
        self.assertIn("(package(=ibis) & test(/^records(::|_tests::)/))", quick)
        self.assertNotIn("rdeps", quick)
        self.assertEqual(verify.near("crates/ibis-cli/tests/daemon.rs"), "binary_id(=ibis::daemon)")

    def test_native_harness_edits_keep_the_same_checks_without_generating_bindings(self):
        for system, harness, source in (
            ("linux", "native/linux/check-picker.py", "native/linux/src/main.rs"),
            ("linux", "native/linux/search/check.sh", "native/linux/src/tokens.css"),
            ("macos", "native/macos/Tests/IbisNativeTests/Fixture.swift", "native/macos/Info.plist"),
            ("windows", "native/windows/package/register.ps1", "native/windows/IbisPicker/DesignTokens.g.xaml"),
            ("windows", "native/windows/qualification/check-home.py", "native/windows/IbisPicker/EngineContract.g.cs"),
            ("windows", "native/windows/ContractTests/Program.cs", "native/windows/IbisPalette/Program.cs"),
        ):
            for quick in (False, True):
                with self.subTest(harness=harness, quick=quick):
                    fixes, steps, devices = verify.plan([harness], system, quick)
                    mixed, checks, needed = verify.plan([harness, source], system, quick)
                    self.assertEqual(fixes, [])
                    self.assertEqual(dict(mixed)["generated files"], verify.GENERATE_NATIVE)
                    self.assertEqual((steps, devices), (checks, needed))

    def test_shell_only_edits_use_the_native_generator_under_the_build_lock(self):
        for path in ("native/linux/src/settings/welcome.rs", "native/windows/IbisPicker/App.xaml.cs",
                     "native/macos/Sources/IbisNative/App.swift"):
            for quick in (False, True):
                with self.subTest(path=path, quick=quick):
                    fixes, _, _ = verify.plan([path], "linux", quick)
                    command = dict(fixes)["generated files"]
                    self.assertEqual(command, ["node", "scripts/gen.mjs", "--native"])
                    with mock.patch.object(verify.build_turn, "run", return_value=0) as run:
                        self.assertEqual(verify.check(command), 0)
                        run.assert_called_once_with(command, verify.finish)

    def test_only_a_contract_change_or_mac_only_code_needs_the_mac_build(self):
        for path in ("crates/ibis-core/src/contract/settings.rs", "crates/ibis-engine/src/settings/declaration.rs",
                     "scripts/gen-swift.mjs", "native/macos/Package.swift",
                     "crates/ibis-os/src/secrets.rs", "crates/ibis-os/Cargo.toml",
                     "crates/ibis-native/src/paste/macos/focus.rs"):  # The last three hold Mac-only code.
            self.assertTrue(verify.swift_needs([path], "HEAD"), path)
        self.assertFalse(verify.swift_needs(["crates/ibis-engine/src/kept.rs"], "HEAD"))
        for before, needed in (("app-title = Ibis\ngone-word = Gone\n", True), ("app-title = Other words\n", False)):
            with mock.patch.object(verify, "git", return_value=before), \
                    mock.patch.object(verify.Path, "read_text", return_value="app-title = Ibis\nnew = New\n"):
                self.assertEqual(verify.swift_needs(["locales/en-US.ftl"], "HEAD"), needed)

    def test_mixed_changes_still_generate_every_output(self):
        for path in ("crates/ibis-core/src/lib.rs", "crates/ibis-engine/src/kept.rs",
                     "locales/en-US.ftl", "scripts/gen.mjs", "docs/cli.md"):
            fixes, _, _ = verify.plan(["native/linux/src/main.rs", path], "linux", quick=True)
            self.assertEqual(dict(fixes)["generated files"], ["node", "scripts/gen.mjs"], path)

    def test_an_app_change_checks_the_lists_every_app_must_match(self):
        self.assertIn(verify.LISTS, verify.tests(["native/macos/Sources/IbisNative/App.swift"], quick=True))
        self.assertIsNone(verify.tests(["GUIDE.md"], quick=False))

    def test_only_pages_nothing_reads_go_in_without_tests(self):
        for path in ("docs/patterns.md", "docs/design/macos.md", "AGENTS.md", ".agents/skills/one-change/SKILL.md"):
            self.assertFalse(verify.tests_needed([path]), path)
            self.assertTrue(verify.tests_needed([path, "crates/ibis-core/src/lib.rs"]), path)
            self.assertIsNone(verify.tests([path], quick=False), path)
        for path in ("docs/cli.md", "docs/connect-assistants.md", "NOTICE.md", "docs/dmg.swift", "brand/README.md",
                     "plugins/word/README.md", "crates/ibis-engine/src/abilities/upload/help.md", "scripts/verify.py",
                     ".github/workflows/ci.yml", "Cargo.toml", "fixtures/paper/text.md", "website/README.md"):
            self.assertTrue(verify.tests_needed([path]), path)
        self.assertTrue(verify.tests_needed([]))

    def test_lists_alone_build_libraries_and_the_engine_integration_tests(self):
        for path, quick in (("native/linux/src/main.rs", False), ("docs/cli.md", True),
                            ("fixtures/changes.json", True), ("Cargo.lock", True)):
            with self.subTest(path=path, quick=quick):
                _, steps, _ = verify.plan([path], "linux", quick)
                command = dict(steps)["tests"]
                self.assertIn("--workspace", command)
                self.assertIn("--lib", command)
                self.assertEqual(command[command.index("--test") + 1], "engine")
                self.assertEqual(command[-2:], ["-E", verify.LISTS])

    def test_lists_with_other_tests_keep_all_workspace_targets(self):
        for path, quick in (("plugins/word/session.mjs", True), ("crates/ibis-cli/tests/daemon.rs", True),
                            ("fixtures/changes.json", False), ("locales/en-US.ftl", False)):
            with self.subTest(path=path, quick=quick):
                _, steps, _ = verify.plan([path], "linux", quick)
                command = dict(steps)["tests"]
                self.assertIn("--workspace", command)
                self.assertNotIn("--lib", command)
                self.assertNotIn("--test", command)

    def test_every_area_still_exists(self):
        """A renamed folder would leave its slow tests out for good."""
        for name, (_, places) in verify.AREAS.items():
            for place in places:
                with self.subTest(name=name, place=place):
                    self.assertTrue([*verify.ROOT.glob(f"{place.rstrip('/')}*")])

    def test_a_core_change_runs_the_tests_of_every_app_built_from_it(self):
        for system in ("macos", "windows", "linux"):
            _, steps, devices = verify.plan(["crates/ibis-sources/src/pdf.rs"], system)
            self.assertIn(f"{system} app tests", dict(steps))
            self.assertEqual(sum("app: run scripts/dev.sh verify there" in line for line in devices), 2)
        _, steps, devices = verify.plan(["crates/ibis-sources/tests/file_sources.rs"], "macos")
        self.assertEqual(([name for name, _ in steps], devices), (["lint", "tests"], []))

    def test_windows_tries_the_bundle_that_passed_the_native_checks(self):
        for path in ("native/windows/IbisPicker/App.xaml.cs", "crates/ibis-engine/src/home/card.rs"):
            _, steps, _ = verify.plan([path], "windows")
            self.assertEqual(steps[-2:], [
                ("windows app tests", ["bash", "scripts/dev.sh", "check", "native"]),
                ("windows app", ["bash", "scripts/dev.sh", "try", "--built"]),
            ])
        _, steps, _ = verify.plan(["native/macos/Package.swift"], "macos")
        self.assertEqual(steps[-1][1], ["bash", "scripts/dev.sh", "try"])

    def test_every_system_has_the_app_commands_verify_runs(self):
        script = (verify.ROOT / "scripts" / "dev.sh").read_text(encoding="utf-8")
        for system, name in (("macos", "mac"), ("windows", "windows"), ("linux", "linux")):
            _, steps, _ = verify.plan(["scripts/dev.sh"], system)
            for command in (command[2] for step, command in steps if "app" in step):
                self.assertRegex(script, rf"(?m)^  (?:[\w:|]+\|)?{name}:{command}[|)]")

    def test_integration_tests_do_not_change_the_libraries_they_test(self):
        parity = "crates/ibis-engine/tests/parity.rs"
        for crate, filename in (("ibis-engine", "parity"), ("ibis-core", "engine_contract"),
                                ("ibis-sources", "file_sources")):
            chosen = verify.tests([f"crates/{crate}/tests/{filename}.rs"], quick=False)
            self.assertIn(f"(package(={crate}) & kind(test))", chosen)
            self.assertIn(verify.LISTS, chosen)
            self.assertNotIn("rdeps(", chosen)

        for other in ("crates/ibis-engine/src/lib.rs", "crates/ibis-engine/Cargo.toml",
                      "crates/ibis-engine/tests/support/zotero.rs", "locales/en-US.ftl"):
            self.assertIn("rdeps(=ibis-engine)", verify.tests([parity, other], quick=False))
        self.assertIn("all()", verify.tests([parity, "Cargo.lock"], quick=False))
        self.assertNotIn("kind(test)", verify.tests([parity], quick=True))

    def test_script_checks_follow_their_imports_and_fall_back_to_the_full_suite(self):
        def checks(*names):
            _, steps, _ = verify.plan(["scripts/" + name for name in names], "macos")
            return [command[-1] for _, command in steps]

        self.assertEqual(checks("verify.py", "verify.test.py"), ["scripts/serial.test.py", "scripts/verify.test.py"])
        self.assertEqual(checks("build_turn.py", "serial.sh"), ["scripts/serial.test.py", "scripts/verify.test.py"])
        self.assertEqual(checks("why.py", "native_check.test.py"), ["scripts/native_check.test.py", "scripts/why.test.py"])
        for other in ("package.sh", "new.py", "missing.test.py", "gen.mjs"):
            self.assertEqual(checks("verify.py", other), ["--no-gen"])

    def test_broader_base_runs_its_checks(self):
        with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stdout(io.StringIO()):
            def git(command, *args):
                return args[-2] if command == "merge-base" else str(Path(folder) / "passes")

            def between(start, end):
                if start == end:
                    return []
                return ["GUIDE.md"] if start == "near" else ["plugins/word/session.mjs"]

            with mock.patch.multiple(verify, git=git, tree=lambda: "same", between=between), \
                    mock.patch.object(verify, "run", return_value=True) as run:
                verify.main(["near"])
                run.reset_mock()
                verify.main(["far"])
                run.assert_called()

    def test_pushing_and_quick_checks_do_not_discard_a_full_pass(self):
        with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stdout(io.StringIO()) as said:
            def git(command, *args):
                return "base" if command == "merge-base" else str(Path(folder) / args[-1])

            with mock.patch.multiple(verify, git=git, tree=lambda: "same",
                                     between=lambda start, end: [] if start == end else ["website/site.js"]), \
                    mock.patch.object(verify, "run", return_value=True) as run:
                self.assertEqual(verify.main([]), 0)
                run.assert_called()
                run.reset_mock()
                self.assertEqual(verify.main(["--push"]), 0)
                run.assert_not_called()
                self.assertEqual(verify.main(["--quick"]), 0)
                run.reset_mock()
                self.assertEqual(verify.main([]), 0)
                run.assert_not_called()
        self.assertNotIn("docs or text only", said.getvalue())
        self.assertIn("Already passed", said.getvalue())

    def test_a_tree_that_passed_still_says_what_needs_a_device(self):
        with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stdout(io.StringIO()) as said:
            passes = Path(folder) / "passes"

            with mock.patch.multiple(verify, git=lambda *args: str(passes), tree=lambda: "same",
                                     between=lambda *trees: ["plugins/word/session.mjs"]), \
                    mock.patch.object(verify, "run", return_value=True):
                self.assertEqual(verify.main([]), 0)
                self.assertEqual(verify.main([]), 0)
        self.assertIn("Already passed", said.getvalue())
        self.assertIn("Still needs a device: Word pane", said.getvalue())

    @unittest.skipIf(os.name == "nt", "Windows ends the tree by itself")
    def test_a_check_that_hangs_ends_with_what_it_started_and_is_named(self):
        with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stdout(io.StringIO()) as said:
            child = Path(folder) / "child"
            self.assertIsNone(verify.finish(["bash", "-c", f"sleep 987 & echo $! > {child}; wait"], limit=1))
            self.assertIn("sleep 987", said.getvalue())
            left = subprocess.run(["ps", "-o", "stat=", "-p", child.read_text().strip()], capture_output=True, text=True).stdout
        self.assertIn(left.strip()[:1], ("", "Z"))

    def test_planning_and_pushing_do_not_fetch_test_tools(self):
        with tempfile.TemporaryDirectory() as folder:
            scripts = Path(folder) / "scripts"
            scripts.mkdir()
            (scripts / "dev.sh").write_bytes((verify.ROOT / "scripts/dev.sh").read_bytes())
            (scripts / "verify.py").write_text("", encoding="utf-8")
            (scripts / "pdfium.json").write_text('{"build": "123"}', encoding="utf-8")
            (scripts / "pdfium.py").write_text("open('fetched', 'w').close()", encoding="utf-8")
            env = dict(os.environ, CI="1", IBIS_PDFIUM="", CARGO_TARGET_DIR="target", PYTHON=sys.executable)

            def run(*args):
                subprocess.run(["bash", "scripts/dev.sh", "verify", *args], cwd=folder, env=env, check=True)
                return (Path(folder) / "fetched").exists()

            for option in ("--dry-run", "--needs-macos", "--push"):
                self.assertFalse(run("HEAD", option), option)
            self.assertTrue(run("--quick"))

    def test_long_values_are_shown_where_they_differ(self):
        same = "a" * 900
        left, right = verify.apart([f"  left: {same}kept", f" right: {same}lost"])
        self.assertTrue(left.endswith("akept") and right.endswith("alost") and len(left) < 320)
        self.assertEqual(verify.apart(["b" * 400, "left: 1", "right: 2"]), ["b" * 300, "left: 1", "right: 2"])


class Push(unittest.TestCase):
    def test_a_private_address_never_reaches_the_public_repository(self):
        project, fork = "https://github.com/ibiscite/ibis.git", "git@github.com:someone/ibis.git"
        with tempfile.TemporaryDirectory() as folder:
            def git(*words, mail="someone@users.noreply.github.com"):
                who = ["-c", "user.name=Someone", "-c", f"user.email={mail}"]
                return subprocess.run(["git", *who, *words], cwd=folder, env=clean, check=True,
                                      capture_output=True, text=True).stdout.strip()

            def push(remote, commit):
                return subprocess.run(["bash", verify.ROOT / "scripts/hooks/pre-push", "origin", remote], cwd=folder,
                                      env=clean, input=f"refs/heads/a {commit} refs/heads/a {'0' * 40}\n",
                                      capture_output=True, text=True)

            clean = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
            git("init", "-q")
            (Path(folder) / "scripts").mkdir()
            (Path(folder) / "scripts/dev.sh").write_text("exit 0\n", encoding="utf-8")
            git("commit", "-q", "--allow-empty", "-m", "first")
            self.assertEqual(push(project, git("rev-parse", "HEAD")).returncode, 0)
            git("commit", "-q", "--allow-empty", "-m", "second", mail="someone@example.com")
            private = git("rev-parse", "HEAD")
            git("commit", "-q", "--allow-empty", "-m", "third", mail="noreply@anthropic.com")
            last = git("rev-parse", "HEAD")
            refused = push(project, last)
            self.assertEqual(refused.returncode, 1)
            self.assertIn(private[:7], refused.stderr)
            self.assertNotIn("example.com", refused.stderr)
            self.assertEqual(push(fork, last).returncode, 0)
            self.assertEqual(push(project, "0" * 40).returncode, 0)
            # What is public already is not refused again.
            git("update-ref", "refs/remotes/origin/a", private)
            self.assertEqual(push(project, last).returncode, 0)

            def check_credit(message, mail="someone@users.noreply.github.com"):
                git("commit", "-q", "--allow-empty", "-m", message, mail=mail)
                result = push(project, git("rev-parse", "HEAD"))
                git("update-ref", "refs/remotes/origin/a", "HEAD")
                return result

            credit = "Adapt a patch\n\nBased-on-patch-by: River <123+river@users.noreply.github.com>"
            self.assertEqual(check_credit(credit).returncode, 0)
            self.assertEqual(check_credit("Report\n\nReported-by: River <river@users.noreply.github.com>").returncode, 0)
            self.assertEqual(check_credit("Help\n\nAssisted-by: Example tool").returncode, 0)
            for trailer in ("Co-Authored-By", "Based-on-patch-by", "Reported-by", "Signed-off-by"):
                refused = check_credit(f"Work\n\n{trailer}: River <river@example.com>")
                self.assertEqual(refused.returncode, 1, trailer)
                self.assertNotIn("example.com", refused.stderr)
            self.assertEqual(check_credit("Work\n\nCo-authored-by: Codex <noreply@openai.com>").returncode, 0)
            wrong = "123+diyanko@users.noreply.github.com"
            self.assertEqual(check_credit("Work", mail=wrong).returncode, 1)
            self.assertEqual(check_credit(f"Work\n\nCo-authored-by: Example <{wrong}>").returncode, 1)
            self.assertEqual(check_credit("Work", mail="24795436+diyanko@users.noreply.github.com").returncode, 0)


if __name__ == "__main__":
    unittest.main()

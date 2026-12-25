"""A failed check on GitHub says what broke. The lines are what each tool really prints."""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import why

PICKER = "crates/ibis-engine/src/picker/connection.rs"


class Why(unittest.TestCase):
    def broke(self, text):
        return why.faults(text.splitlines())

    def test_a_rust_test_and_its_two_sides(self):
        self.assertEqual(self.broke(f"""\
        FAIL [   1.695s] ( 406/2365) ibis::daemon stopped::an_undo
    thread 'stopped::an_undo' (74014) panicked at {PICKER}:94:9:
    assertion `left == right` failed
      left: 1
     right: 2
    note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
error: test run failed"""), [(PICKER, "94", "stopped::an_undo: assertion `left == right` failed left: 1 right: 2")])

    def test_a_list_that_follows_is_said_too(self):
        self.assertEqual(self.broke(f"""\
    thread 'parity::words' (12) panicked at {PICKER}:5:5:
    Nothing shows these messages:
    home-gone
    note: run with `RUST_BACKTRACE=1`"""), [(PICKER, "5", "parity::words: Nothing shows these messages: home-gone")])

    def test_a_plugin_run_by_a_rust_test_gives_its_own_reason(self):
        self.assertEqual(self.broke(f"""\
    thread 'plugins::writer' (12) panicked at {PICKER}:122:5:
    TAP version 13
    not ok 1 - citations stay live
      error: |-
        Expected values to be equal:
        + true
      code: 'ERR_ASSERTION'"""), [(PICKER, "122", "plugins::writer: Expected values to be equal: + true")])

    def test_what_does_not_compile_in_each_app(self):
        self.assertEqual(self.broke("""\
error[E0432]: unresolved import `ibis_core::Gone`
  --> src/main.rs:38:5
error: could not compile `ibis-gtk` (bin "ibis-gtk") due to 1 previous error"""),
                         [("native/linux/src/main.rs", "38", "unresolved import `ibis_core::Gone`")])
        app = f"{why.ROOT}\\native\\windows\\IbisPicker\\App.xaml.cs(36,29): error CS0103: No 'Gone' [{why.ROOT}\\a.csproj]"
        self.assertEqual(self.broke(f"{app}\n{app}"),
                         [("native/windows/IbisPicker/App.xaml.cs", "36", "CS0103: No 'Gone'")])

    def test_formatting(self):
        self.assertEqual(self.broke(f"Diff in {why.ROOT}/{PICKER}:7:\n-a\nDiff in {why.ROOT}/{PICKER}:9:"),
                         [(PICKER, "7", "not formatted, run cargo fmt")])

    def test_the_mac_and_the_real_app_checks(self):
        self.assertEqual(self.broke("""\
<unknown>:0: error: -[IbisNativeTests.HomeWindowTests testWindow] : The window needs another pass
linux library-left: AssertionError: Search did not take the typed text
FAIL: test_quick (__main__.Selection.test_quick)
✖ no dead links (12.5ms)"""), [
            (None, "0", "IbisNativeTests.HomeWindowTests testWindow: The window needs another pass"),
            (None, None, "linux library-left: AssertionError: Search did not take the typed text"),
            (None, None, "test_quick"),
            (None, None, "no dead links")])

    def test_the_run_keeps_its_output_and_its_code_and_fills_the_summary(self):
        with tempfile.TemporaryDirectory() as folder:
            summary = Path(folder) / "summary.md"
            for script, said, noted in (
                    ("print('ok', flush=True); raise ValueError('no <b> here')", "ValueError: no &lt;b> here", "::error::ValueError: no <b> here"),
                    ("print('ok'); print('It stopped'); exit(3)", "    It stopped", "It stopped")):
                run = subprocess.run([sys.executable, why.__file__, sys.executable, "-c", script], capture_output=True,
                                     text=True, encoding="utf-8", env={**os.environ, "GITHUB_STEP_SUMMARY": str(summary)})
                self.assertTrue(run.returncode in (1, 3) and run.stdout.startswith("ok"))
                self.assertIn(noted, run.stdout)
                self.assertIn(said, summary.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()

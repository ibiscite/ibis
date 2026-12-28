"""Offline checks for the shared real-desktop runner."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path
import importlib.util
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch

import native_check as check


class NativeCheck(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.result = self.root / "test.json"
        quiet = patch("sys.stderr", io.StringIO())  # The faults these tests invent would read as real ones.
        quiet.start()
        self.addCleanup(quiet.stop)

    def test_wrong_citation_keeps_clipboard_private(self):
        app = MagicMock()
        app.listed.return_value = ["A quartz census", "Quartzite atlas"]
        app.cited.return_value = "invented clipboard"
        with self.assertRaises(AssertionError) as failure:
            check.matches(app, None)
        self.assertNotIn(app.cited.return_value, str(failure.exception))
        app.cited.return_value = "(Taylor, 2026)"
        with self.assertRaisesRegex(AssertionError, r"cited \(Taylor, 2026\), not \(Vale, 2020\)"):
            check.matches(app, None)

    def test_repeat_only_the_expired_round_once(self):
        app = MagicMock()
        app.listed.return_value = ["A quartz census", "Quartzite atlas"]
        first, page = "(Vale, 2020)", "(Taylor, 2026, p. 23)"
        expired = check.PasteExpired("Paste=PasteExpired")
        app.cited.side_effect = [first, first, page, page, page, expired, expired]
        with patch("sys.stdout", io.StringIO()) as output, self.assertRaises(check.PasteExpired):
            check.matches(app, MagicMock())
        self.assertEqual(output.getvalue().count("PasteExpired"), 1)
        self.assertEqual(app.picker.call_count, 7)
        self.assertEqual(app.press_down.call_count, 5)
        self.assertEqual([call.args[0] for call in app.typed.call_args_list[-4:]], ["quart", "z p. 23"] * 2)

    def test_no_repeat_without_a_proven_expiry(self):
        for outcome in (None, "(Taylor, 2026)", AssertionError("Paste=TargetChanged")):
            app = MagicMock()
            app.listed.return_value = ["A quartz census", "Quartzite atlas"]
            app.cited.side_effect = [outcome]
            with self.assertRaises(AssertionError):
                check.matches(app, None)
            app.press_return.assert_called_once()
            self.assertEqual(app.matches_round, "first_row-1")

    def test_paste_guard_reports_only_fixed_labels(self):
        guard = self.root / "matches-handoff.guard"
        self.assertEqual(check.paste_guard(None), "")
        self.assertEqual(check.paste_guard(guard), "")
        guard.write_bytes(b"readiness.timeout clipboard-busy")
        self.assertEqual(check.paste_guard(guard), ", stage=readiness.timeout, guard=clipboard-busy")
        guard.write_bytes(b"post.queue focus")
        self.assertEqual(check.paste_guard(guard), ", stage=post.queue, guard=focus")
        for invalid in (b"post.queue invented", b"unknown window", b"prepare picker extra", b"\xff", b""):
            guard.write_bytes(invalid)
            self.assertEqual(check.paste_guard(guard), "")

    def test_parallel_children(self):
        keys = "HOME USERPROFILE IBIS_CONFIG_DIR APPDATA LOCALAPPDATA XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_RUNTIME_DIR TMPDIR TEMP TMP".split()
        home = self.root / "real"
        home.mkdir()
        for key in keys:
            (home / key).write_text("untouched")

        def child(mode):
            with check.profile(shots=mode == "shots") as env:
                root = Path(env["IBIS_TEST_ROOT"])
                self.assertEqual(env["IBIS_TEST_PROFILE"], mode)
                self.assertEqual((Path(env["IBIS_CONFIG_DIR"]) / ".ibis-test-profile").read_bytes(), b"")
                self.assertTrue(all(Path(env[k]).resolve().is_relative_to(root) for k in keys))
                subprocess.run([sys.executable, "-c", """
import os, sys, tempfile
from pathlib import Path
assert Path(tempfile.gettempdir()) == Path(os.environ['TEMP'])
for key in sys.argv[1:]:
    (Path(os.environ[key]) / key).write_text('invented')
""", *keys], check=True, env=env)
                return root

        with patch.dict(os.environ, dict.fromkeys(keys, str(home))), ThreadPoolExecutor(2) as pool:
            roots = list(pool.map(child, ["1", "shots"]))
        self.assertNotEqual(*roots)
        self.assertFalse(any(root.exists() for root in roots))
        self.assertEqual({p.name: p.read_text() for p in home.iterdir()}, dict.fromkeys(keys, "untouched"))

    def test_manual_profile(self):
        with patch.dict(os.environ, dict.fromkeys(("TMPDIR", "TEMP", "TMP"), str(self.root))):
            command = [sys.executable, "-B", check.__file__, "profile"]
            folder = Path(subprocess.check_output(command, text=True).strip())
        self.assertEqual(folder.parent, self.root)
        self.assertEqual([p.name for p in folder.iterdir()], [".ibis-test-profile"])
        self.assertEqual((folder / ".ibis-test-profile").read_bytes(), b"")

    def test_root(self):
        link = self.root / "link"
        target = self.root / "target"
        target.mkdir()
        if os.name == "nt":
            subprocess.run(["cmd", "/c", "mklink", "/J", link, target], check=True, stdout=subprocess.DEVNULL)
        else:
            link.symlink_to(target)
        for bad in (Path("."), self.root / "missing", link, link / ".." / "target"):
            with self.assertRaises(ValueError):
                check.profile_environment(bad)
        self.assertFalse(list(target.iterdir()))

    def hands(self):
        """A tester who does everything asked, on a shelf that keeps what is saved and undone."""
        shelf = self.root / "Invented empty shelf.bib"
        states = iter(["Invented lamp survey", "Invented lamp survey, Invented tide tables"])

        def save(_button):
            shelf.write_text(next(states, "Invented lamp survey"), encoding="utf-8")

        return MagicMock(folder=self.root, **{
            "offered.side_effect": [True, True, False, True], "save.side_effect": save,
            "undo.side_effect": lambda _button: shelf.write_text("Invented lamp survey", encoding="utf-8")})

    def test_library(self):
        ran = []

        @contextmanager
        def step(name, alone=False):
            yield lambda take: ran.append(name)

        with patch.object(check, "matches", lambda app, look: look(app.picture)), \
                patch.object(check, "refused_undo", lambda app, look, _: look(app.picture)), \
                patch.object(check, "left_library", lambda app, look, _: look(app.picture)), \
                patch.object(check, "dropped", lambda app, look, _: look(app.picture)), \
                patch.object(check, "sleep"):
            check.library(self.hands(), step)
        self.assertEqual(tuple(ran), check.LIBRARY)

    def test_exclusive(self):
        with check.desktop_lock(), self.assertRaises(check.Unavailable), check.desktop_lock():
            self.fail("desktop shared")

    def test_evidence(self):
        def run(ids, error=None):
            def journey(env, step):
                for name in ids:
                    with step(name):
                        if error:
                            self.assertNotIn('"result": "pass"', self.result.read_text())
                            raise error
                self.assertFalse(check.passed(json.loads(self.result.read_text())))
            code = check.run("test", "test", [Path(__file__)], journey, output=self.result)
            self.assertNotIn("private", self.result.read_text())
            self.assertEqual(check.passed(json.loads(self.result.read_text())), code == 0)
            return code

        self.assertEqual(run(check.STEPS), 0)
        self.assertEqual(run(check.STEPS, KeyboardInterrupt("private")), 1)
        self.assertEqual(run(check.STEPS, FileNotFoundError("private")), 1)
        self.assertEqual(run(check.STEPS, check.Unavailable("private")), 2)

        def goes_on(env, step):
            for name in check.STEPS:
                with step(name, alone=True):
                    assert name != "library-many", "Took references nobody saw"

        self.assertEqual(check.run("test", "test", [Path(__file__)], goes_on, output=self.result), 1)
        report = json.loads(self.result.read_text())
        self.assertFalse(check.passed(report))
        self.assertEqual([row["id"] for row in report["steps"] if row["result"] != "pass"], ["library-many"])
        for ids in ([], check.STEPS[:-1], check.STEPS[1:], check.STEPS + ("quit",)):
            self.assertEqual(run(ids), 1)

    def test_windows_page_text_picture_follows_the_reader(self):
        folder = check.ROOT / "native/windows/qualification"
        spec = importlib.util.spec_from_file_location("check_home", folder / "check-home.py")
        home = importlib.util.module_from_spec(spec)
        with patch.object(sys, "path", [str(folder), *sys.path]), patch.dict(sys.modules):
            spec.loader.exec_module(home)
        driver = MagicMock()
        driver.windows.return_value = [1, 2]
        process = MagicMock(pid=42)
        process.poll.return_value = None
        page = home.LibraryPage(self.root, driver, process, MagicMock(), 1, None)
        page.reader = 2
        with patch.object(home, "capture_window") as capture:
            page.picture(self.root / "reader-text.png")
            capture.assert_called_once_with(2, 42, self.root / "reader-text.png")
            driver.windows.return_value = [1]
            page.keys = MagicMock()
            page.page_words = lambda: {}
            page.leave_reader()
            page.picture(self.root / "library.png")
            capture.assert_called_with(1, 42, self.root / "library.png")

    def test_windows_keys_stay_in_our_windows(self):
        """No key leaves the helper while a window the check did not open is in front, or while Return would cite into one."""
        spec = importlib.util.spec_from_file_location("win32", check.ROOT / "native/windows/qualification/win32.py")
        win32 = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(win32)
        driver = win32.Windows.__new__(win32.Windows)  # No real window or key.
        titles = {1: "Ibis Picker", 2: "IbisOrchard.txt - Notepad", 3: "A person's page"}
        driver.user32 = MagicMock()
        driver.user32.SendInput.side_effect = lambda count, *_: count
        driver.title, driver.ours = titles.get, lambda window: window in (1, 2)
        ret = [(0x0D, False), (0x0D, True)]
        for front, behind, runs, sent in ((1, 2, False, True), (2, 3, False, True), (1, None, False, True), (1, 3, True, True),
                                          (1, 3, False, False), (3, None, False, False), (0, None, True, False)):
            driver.user32.SendInput.reset_mock()
            driver.foreground, driver.behind = lambda front=front: front, lambda _, behind=behind: behind
            with self.subTest(front=front, behind=behind, runs=runs):
                if sent:
                    driver.send(ret, runs=runs)
                else:
                    self.assertRaises(win32.Stopped, driver.send, ret, runs=runs)
                self.assertEqual(driver.user32.SendInput.called, sent)
        self.assertRaises(win32.Stopped, driver.text, "invented")
        self.assertFalse(issubclass(win32.Stopped, Exception), "A step must not swallow it")


if __name__ == "__main__":
    unittest.main()

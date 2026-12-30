"""Offline checks for the shared real-desktop runner."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import importlib.util
import io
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

    def test_windows_keys_stay_in_our_windows(self):
        """No key leaves the helper while a window the check did not open is in front, or while Return would cite into one."""
        spec = importlib.util.spec_from_file_location("win32", check.ROOT / "native/windows/qualification/win32.py")
        win32 = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(win32)
        driver = win32.Windows.__new__(win32.Windows)  # No real window or key.
        titles = {1: "Ibis Picker", 2: "IbisOrchard.txt - Ibis check", 3: "A person's page"}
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

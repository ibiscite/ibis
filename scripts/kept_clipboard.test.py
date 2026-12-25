#!/usr/bin/env python3
"""What the person copied comes back, whatever happens to the check. Only the test's own pasteboard is used."""
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
import unittest

sys.path.insert(0, str(Path(__file__).parent))
from kept_clipboard import MAC, kept_clipboard

HOLDER = """import sys
print("kept", flush=True)
sys.stdin.read()
open(sys.argv[1], "w").write("back")
print("given back", flush=True)"""


class KeptClipboard(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.given = Path(folder.name) / "given"
        self.holder = [sys.executable, "-c", HOLDER, str(self.given)]

    def test_a_failed_check_gives_it_back(self):
        with self.assertRaises(AssertionError), kept_clipboard(command=self.holder):
            self.assertFalse(self.given.exists())
            raise AssertionError
        self.assertEqual(self.given.read_text(), "back")

    def test_what_cannot_be_kept_stops_the_check_before_it_starts(self):
        waits = [sys.executable, "-c", "import time; print('waiting', flush=True); time.sleep(30)"]
        with self.assertRaises(TimeoutError), kept_clipboard(wait=1, command=waits):
            self.fail("the check started")

    @unittest.skipIf(sys.platform == "win32", "needs POSIX signals")
    def test_a_killed_check_gives_it_back(self):
        check = subprocess.Popen([sys.executable, "-c", f"""import sys, time
sys.path.insert(0, {str(Path(__file__).parent)!r})
from kept_clipboard import kept_clipboard
with kept_clipboard(command={self.holder!r}):
    print("started", flush=True); time.sleep(30)"""], stdout=subprocess.PIPE, text=True)
        self.assertEqual(check.stdout.readline(), "started\n")
        os.kill(check.pid, signal.SIGKILL)
        check.communicate()
        for _ in range(100):
            if self.given.exists() and self.given.read_text():
                break
            time.sleep(0.05)
        self.assertEqual(self.given.read_text(), "back")

    @unittest.skipUnless(sys.platform == "darwin", "needs a Mac pasteboard")
    def test_a_mac_pasteboard_keeps_every_kind(self):
        name = f"org.ibiscite.test.{os.getpid()}"

        def board(script):
            return subprocess.check_output(["osascript", "-l", "JavaScript", "-e",
                                            f"ObjC.import('AppKit'); const b = $.NSPasteboard.pasteboardWithName('{name}'); {script}"],
                                           text=True).strip()
        put = "const i = $.NSPasteboardItem.alloc.init; {} b.clearContents; b.writeObjects($([i]))"
        shown = "['public.utf8-plain-text', 'public.html', 'x.y'].map(t => ObjC.unwrap(b.stringForType(t)) || '-').join('|')"
        board(put.format("i.setStringForType('one', 'public.utf8-plain-text'); i.setStringForType('<b>one</b>', 'public.html');"))
        holder = ["osascript", "-l", "JavaScript", "-e", MAC, name]
        with kept_clipboard(command=holder):
            board(put.format("i.setStringForType('two', 'public.utf8-plain-text'); i.setStringForType('z', 'x.y');"))
            self.assertEqual(board(shown), "two|-|z")
        self.assertEqual(board(shown), "one|<b>one</b>|-")
        for kind in ("com.apple.pasteboard.promised-file-url", "org.nspasteboard.ConcealedType"):
            board(put.format(f"i.setStringForType('held', '{kind}');"))
            with self.assertRaises(TimeoutError), kept_clipboard(wait=2, command=holder):
                self.fail("the check started")
        board("b.releaseGlobally")


if __name__ == "__main__":
    unittest.main()

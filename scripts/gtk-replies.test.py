"""The two Linux phases together must do the same work as a local check."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


@unittest.skipIf(os.name == "nt", "Linux uses POSIX shell scripts")
class GtkReplies(unittest.TestCase):
    def test_replay_skips_only_a_successful_capture(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "scripts").mkdir()
            shutil.copy(ROOT / "scripts/dev.sh", root / "scripts")
            (root / "native/linux/search").mkdir(parents=True)
            (root / "native/linux/search/check.sh").write_text("echo provider >> calls\n")
            (root / "scripts/serial.sh").write_text('exec "$@"\n')
            for name, body in {
                "uname": "echo Linux",
                "pkg-config": "exit 0",
                "cargo": """echo "$*" >> calls
if [[ "$*" == *--message-format* ]]; then
    echo '{"executable":"ibis-gtk","target":{"name":"ibis-gtk"}}'
fi""",
                "xvfb-run": 'echo "$*" >> calls',
            }.items():
                program = root / name
                program.write_text("#!/usr/bin/env bash\n" + body + "\n")
                program.chmod(0o755)
            env = dict(os.environ, CI="1", IBIS_PDFIUM="unused", XDG_RUNTIME_DIR=tmp,
                       PATH=tmp + os.pathsep + os.environ["PATH"], PYTHON="python3")

            def check(*args, downloaded=""):
                (root / "calls").write_text("")
                subprocess.run(["bash", "scripts/dev.sh", "check", "native", *args], cwd=root, check=True,
                               env=dict(env, IBIS_GTK_REPLIES=downloaded))
                return (root / "calls").read_text().splitlines()

            replay = "--replay-shell-replies"
            local = check()
            capture, = [line for line in local if "--test daemon" in line]
            first = check("--skip-shell-replies")
            self.assertNotIn(capture, first)
            self.assertIn("provider", first)
            self.assertTrue(any("check-picker.py" in line for line in first))
            self.assertCountEqual(first + check(replay, downloaded="success"), local)  # missing file
            folder = root / "target/shell-replies"
            folder.mkdir(parents=True)
            (folder / "settings-read.json").write_text("{}")
            self.assertCountEqual(first + check(replay, downloaded="failure"), local)
            self.assertCountEqual(first + check(replay, downloaded="success") + [capture], local)
            self.assertEqual(check(downloaded="success"), local)


if __name__ == "__main__":
    unittest.main()

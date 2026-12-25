#!/usr/bin/env python3
"""When the paper test last passed in each real app, and what changed since: python3 scripts/tried.py

GitHub has no Word, and a test build must not go out as if it had been tried there. A whole paper test that passes
moves the app's mark, a git ref under refs/tried/, to the commit it ran on. `scripts/dev.sh check real` and every
release list the marks, so whoever starts one sees what to try first."""
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]  # The checkout under test, whatever folder it was started from.
FOLDER = "refs/tried/"
APPS = {  # The app, and the code only it runs. The core counts for all.
    "word-mac": ("Word on the Mac", ["plugins/word", "native/macos"]),
    "word-windows": ("Word on Windows", ["plugins/word", "native/windows"]),
    "writer": ("LibreOffice Writer", ["plugins/libreoffice", "native/linux"]),
    "latex": ("LaTeX", ["native/linux", "native/macos"]),
}


def git(*command, **options):
    return subprocess.run(["git", *command], cwd=ROOT, capture_output=True, text=True,
                          encoding="utf-8", **options)


def passed(app):
    """Marks the commit of this checkout as tried in `app`. The test has passed either way."""
    if git("status", "--porcelain").stdout.strip():
        print("Not marked as tried: this checkout has changes of its own.", flush=True)
        return
    moved = git("push", "--quiet", "origin", f"+HEAD:{FOLDER}{app}")
    if moved.returncode:
        print(f"Not marked as tried: {moved.stderr.strip()}\nRun: git push origin +HEAD:{FOLDER}{app}", flush=True)


def rows():
    git("fetch", "--quiet", "origin", f"+{FOLDER}*:{FOLDER}*")
    for app, (name, own) in APPS.items():
        when = git("log", "-1", "--format=%cs %h", FOLDER + app, "--")
        if when.returncode:
            yield name, "never", "", ""
            continue
        since = [git("rev-list", "--count", f"{FOLDER}{app}..HEAD", "--", *paths, check=True).stdout.strip()
                 for paths in ([*own, "crates"], own)]
        yield name, when.stdout.strip(), *since


if __name__ == "__main__":
    print("| The paper test in | last passed | changes since | in its own code |\n| --- | --- | --- | --- |")
    for row in rows():
        print("|", " | ".join(row), "|")

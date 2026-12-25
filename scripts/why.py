#!/usr/bin/env python3
"""Run a command on GitHub and, when it fails, say in a line each what broke.

    scripts/why.py scripts/dev.sh check rust

The lines stand on the run's summary page and beside the code in the pull
request, so nobody has to open the log: scripts/why.py is how CI starts every
long check. Everything the command prints still goes to the log.
"""

import itertools
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
AT = r"(?P<file>[^\s:()][^:()]*?)"

# Each finds a fault on one line; "says" is empty when the next line says it.
FAULTS = [re.compile(pattern) for pattern in (
    rf"\s*thread '(?P<name>[^']+)'.* panicked at {AT}:(?P<line>\d+):\d+:(?P<says>)$",
    r"\s+(?:TIMEOUT|SIG\w+) \[.*\] .*\S+ (?P<name>\S+)$",
    rf"(?:.*: )?-?{AT}:(?P<line>\d+): error: -\[(?P<name>[^\]]+)\] : (?P<says>.+)$",  # Xcode, a test
    rf"{AT}:(?P<line>\d+):\d+: error: (?P<says>.+)$",  # Swift
    r"(?P<file>(?:[A-Za-z]:)?[^:()]+)\((?P<line>\d+),\d+\): error (?P<says>.+?)(?: \[[^\]]+\])?$",  # C#
    r"(?P<says>Diff) in (?P<file>.+?):(?P<line>\d+):$",  # cargo fmt
    r"error(?:\[E\d+\])?: (?P<says>.+)$",  # Rust; the next line has the place
    r"(?:(?P<name>[\w -]+): )?(?P<says>(?:\w+\.)*[A-Z]\w*(?:Error|Exception|Expired)\b.*)$",  # Python and Node
    r"(?:FAIL|ERROR): (?P<name>test_\w+)",  # Python's unittest
    r"✖ (?P<name>(?!failing tests).+?) \([\d.]+ms\)$",  # Node's tests
)]
# What only repeats that something failed.
AFTER = re.compile(r"could not compile|test run failed|test failed, to rerun|\d+ targets? failed|aborting due to|"
                   r"Process '|process didn't exit|Recipe |build failed")


def faults(lines):
    """What broke, once each: (file, line, what a person reads)."""
    found = {}
    for at, line in enumerate(lines):
        match = next((match for pattern in FAULTS if (match := pattern.match(line))), None)
        if not match or AFTER.search(line):
            continue
        part = {"file": None, "line": None, "name": None, "says": None, **match.groupdict()}
        after = [text.strip() for text in lines[at + 1:at + 8]]
        if part["says"] == "Diff":
            part["says"] = "not formatted, run cargo fmt"
        if part["says"] == "":
            sides = [text for text in after[1:3] if text.startswith(("left: ", "right: "))]
            part["says"] = " ".join(after[:1] + sides)
            if part["says"].endswith((":", "[", "{")):  # A list follows.
                part["says"] = " ".join([part["says"], *itertools.takewhile(lambda text: text and not text.startswith("note: "), after[1:])])
            if part["says"].startswith("TAP "):  # A plugin's own test run tells its reason further down.
                inner = re.search(r"^error: (?:\|-)?(.+?)^(?:code|name|stack): ", "\n".join(map(str.strip, lines[at:at + 80])), re.M | re.S)
                part["says"] = " ".join(inner[1].split()) if inner else "its own test run failed"
        if not part["file"] and (place := next(filter(None, (re.match(r"--> (.+):(\d+):\d+$", text) for text in after)), None)):
            part["file"], part["line"] = place.groups()
        file = part["file"] and part["file"].replace("\\", "/")
        if file:
            file = file.removeprefix(f"{ROOT.as_posix()}/")
            if not (ROOT / file).is_file():  # Cargo names the GNOME app's files from its own folder.
                file = f"native/linux/{file}" if (ROOT / "native/linux" / file).is_file() else None
        text = ": ".join(filter(None, (part["name"], part["says"])))
        text = text if len(text) <= 300 else f"{text[:297]}..."
        found.setdefault((file, text), (file, part["line"], text))
    return list(found.values())


def told(step, broke, last):
    """The summary page's part, and the notes beside the code."""
    page = [f"### {step}"]
    notes = []
    for file, line, text in broke[:20]:
        page.append(f"- {f'`{file}:{line}` ' if file else ''}{text.replace('<', '&lt;')}")
        place = f" file={file},line={line}" if file else ""
        notes.append(f"::error{place}::{text.replace('%', '%25')}")
    if len(broke) > 20:
        page.append(f"- and {len(broke) - 20} more in the log")
    if not broke:
        page += ["Nothing in the log names the fault. It ended with:", "", *(f"    {line}" for line in last)]
        notes.append(f"::error::{step}: {last[-1] if last else 'no output'}")
    # GitHub shows ten notes for each step.
    return "\n".join(page) + "\n", notes[:10]


def main(command):
    program = [shutil.which("bash") or "bash", *command] if command[0].endswith(".sh") else command
    lines = []
    with subprocess.Popen(program, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as run:
        for line in run.stdout:
            sys.stdout.buffer.write(line)
            sys.stdout.buffer.flush()
            lines.append(re.sub(r"\x1b\[[0-9;]*m", "", line.decode("utf-8", "replace")).rstrip())
    if run.returncode:
        page, notes = told(" ".join(command), faults(lines), [line for line in lines if line.strip()][-5:])
        sys.stdout.buffer.write(("\n".join(["", *notes]) + "\n").encode())
        if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
            with open(summary, "a", encoding="utf-8") as file:
                file.write(page)
    return run.returncode if run.returncode >= 0 else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

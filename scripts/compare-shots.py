#!/usr/bin/env python3
"""Put what each system did and shows side by side, one HTML page.

    scripts/dev.sh compare [OUT] [SHOTS_ROOT]

SHOTS_ROOT (default .local/shots) holds mac/, windows/ and linux/, each as
`scripts/dev.sh shots` wrote it: {light,dark}-ID.png on Mac and
{light,dark}/ID.png on Windows and Linux. A system with no shot for a screen
gets an empty cell, so gaps show. The page links the images where they are;
copy the folder with it to share.

Beside SHOTS_ROOT, try/ holds what `scripts/dev.sh try` left on each system:
SYSTEM.json with a result for each step, and SYSTEM/STEP.png; `scripts/dev.sh
try ROW pass` adds a check done by hand. The same table is printed for notes. Copy the
folder from the other machines first: scp -r HOST:ibis/.local/try/. .local/try/
"""
import contextlib
import html
import json
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SYSTEMS = ("mac", "windows", "linux")
LOOKS = ("light", "dark")


def tries(folder, page):
    """One row for each check, one column for each system: pass, part, fail or untried, and the code it was tried on.

    Steps of `scripts/dev.sh try` count for the row they are about. Together they are only part of it, unless
    they do all of it. Returns the table for the page and the same one in Markdown, for notes."""
    from native_check import ROWS, STEPS, WHOLE
    seconds, revisions = {}, set()
    answers = {}  # (row, system): what a person recorded, or what its steps came to
    pictures = {}
    for system in SYSTEMS:
        steps = {}
        with contextlib.suppress(FileNotFoundError):
            report = json.loads((folder / f"{system}.json").read_text(encoding="utf-8"))
            seconds[system] = f"{report['result']} in {report['seconds']:.0f} s"
            for step in report["steps"]:
                # A busy desktop says nothing about Ibis.
                if step["result"] != "unavailable":
                    steps.setdefault(ROWS.get(step["id"], step["id"]), []).append(step)
        for row, ran in steps.items():
            failed = [f"{step['id']} {step.get('reason', '')}" for step in ran if step["result"] != "pass"]
            all_ran = {step["id"] for step in ran} >= {step for step in STEPS if ROWS.get(step) == row}
            answers[row, system] = dict(revision=report.get("revision", "unknown code"), date=report["date"],
                                        result="fail" if failed else "pass" if row in WHOLE and all_ran else "part",
                                        reason=", ".join(failed or [step["id"] for step in ran]))
            pictures[row, system] = [folder / system / f"{step['id']}.png" for step in ran]
        with contextlib.suppress(FileNotFoundError):
            for row, answer in json.loads((folder / f"{system}-by-hand.json").read_text(encoding="utf-8")).items():
                ran = answers.get((row, system))
                # A person's answer stands until a later try fails.
                if not ran or ran["result"] != "fail" or ran["date"] < answer["date"]:
                    answers[row, system] = answer
    if not answers:
        return "", ""
    rows = []
    notes = [f"| Check | {' | '.join(SYSTEMS)} |", "|---" * (len(SYSTEMS) + 1) + "|"]
    for row in sorted({row for row, _ in answers}, key=lambda row: [part.zfill(4) for part in re.split(r"(\d+)", row)]):
        cells, words = [], []
        for system in SYSTEMS:
            answer = answers.get((row, system))
            if not answer:
                cells.append("<td class=gap>untried</td>")
                words.append("untried")
                continue
            revisions.add(answer["revision"])
            about = answer["revision"] + (f": {answer['reason']}" if answer.get("reason") else "")
            words.append(f"{answer['result']} {about}".replace("|", "/"))
            images = "".join(f'<br><img src="{html.escape(os.path.relpath(picture, page.parent))}" alt="{system} {html.escape(picture.stem)}">'
                             for picture in pictures.get((row, system), []) if picture.is_file())
            cells.append(f"<td><b class={'pass' if answer['result'] == 'pass' else 'gap'}>{answer['result']}</b> "
                         f"{html.escape(about)}{images}</td>")
        rows.append(f"<tr><th>{html.escape(row)}</th>{''.join(cells)}</tr>")
        notes.append(f"| {row.replace('|', '/')} | {' | '.join(words)} |")
    heads = "".join(f"<th>{system}<br><small>{seconds.get(system, 'no try here')}</small></th>" for system in SYSTEMS)
    warning = "" if len(revisions) < 2 else "<p class=gap>Not every check ran on the same code.</p>"
    return (f"<h1>What each app did</h1>{warning}<table><tr><th>Check</th>{heads}</tr>{''.join(rows)}</table><h1>Screens</h1>",
            "\n".join(notes))


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else ".local/shots/compare.html").resolve()
    shots = Path(sys.argv[2] if len(sys.argv) > 2 else ".local/shots").resolve()
    scenarios = json.loads((ROOT / "fixtures/review-scenarios.json").read_text(encoding="utf-8"))["scenarios"]
    ids = [scenario["id"] for scenario in scenarios]
    images = {}
    # Screens a system captures beyond the shared list still get a row.
    for system in SYSTEMS:
        folder = shots / system
        for look in sorted(LOOKS):
            paths = sorted((folder / look).glob("*.png"))
            if system == "mac":
                paths.extend(sorted(folder.glob(f"{look}-*.png")))
            for image in paths:
                if not image.is_file():
                    continue
                screen = image.stem.removeprefix(f"{look}-") if image.parent == folder else image.stem
                images[system, look, screen] = image
                if screen not in ids:
                    ids.append(screen)
    rows = []
    for screen in ids:
        for look in LOOKS:
            cells = []
            for system in SYSTEMS:
                image = images.get((system, look, screen))
                cells.append(
                    f'<td><img src="{html.escape(os.path.relpath(image, out.parent))}" '
                    f'alt="{system} {html.escape(screen)} {look}"></td>'
                    if image is not None else "<td class=gap>none</td>"
                )
            rows.append(f"<tr><th>{html.escape(screen)}<br><small>{look}</small></th>{''.join(cells)}</tr>")
    table, notes = tries(shots.parent / "try", out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(
        "<!DOCTYPE html><meta charset=utf-8><title>Ibis screens side by side</title>"
        "<style>body{font:14px system-ui;margin:16px}table{border-collapse:collapse}"
        "th,td{border:1px solid #ccc;padding:6px;vertical-align:top}img{max-width:520px}"
        "h1{font-size:18px}.gap{color:#a00}td.gap{text-align:center}.pass{color:#060}</style>"
        f"{table}"
        f"<table><tr><th>Screen</th>{''.join(f'<th>{s}</th>' for s in SYSTEMS)}</tr>{''.join(rows)}</table>",
        encoding="utf-8",
    )
    print(*filter(None, (notes, out)), sep="\n\n")


if __name__ == "__main__":
    main()

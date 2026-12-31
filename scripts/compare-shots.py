#!/usr/bin/env python3
"""Put what each system did and shows side by side, one HTML page.

    scripts/dev.sh compare [OUT] [SHOTS_ROOT]

SHOTS_ROOT (default .local/shots) holds mac/, windows/ and linux/, each as
`scripts/dev.sh shots` wrote it: {light,dark}-ID.png on Mac and
{light,dark}/ID.png on Windows and Linux. A system with no shot for a screen
gets a missing marker. The page links the images where they are;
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
from urllib.parse import quote

ROOT = Path(__file__).resolve().parent.parent
SYSTEMS = ("mac", "windows", "linux")
LOOKS = ("light", "dark")


def image_link(image, page, label):
    path = quote(Path(os.path.relpath(image, page.parent)).as_posix())
    return (f'<a href="{path}"><img loading="lazy" src="{path}" '
            f'alt="Open full-size {html.escape(label)}"></a>')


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
                cells.append(f"<td data-system={system} class=gap>untried</td>")
                words.append("untried")
                continue
            revisions.add(answer["revision"])
            about = answer["revision"] + (f": {answer['reason']}" if answer.get("reason") else "")
            words.append(f"{answer['result']} {about}".replace("|", "/"))
            images = "".join(image_link(picture, page, f"{system} {picture.stem}")
                             for picture in pictures.get((row, system), []) if picture.is_file())
            cells.append(f"<td data-system={system}><b class={'pass' if answer['result'] == 'pass' else 'gap'}>"
                         f"{html.escape(answer['result'])}</b> "
                         f"{html.escape(about)}{images}</td>")
        rows.append(f"<tr><th scope=row>{html.escape(row)}</th>{''.join(cells)}</tr>")
        notes.append(f"| {row.replace('|', '/')} | {' | '.join(words)} |")
    heads = "".join(f"<th scope=col>{system}<br><small>{html.escape(seconds.get(system, 'no try here'))}</small></th>"
                    for system in SYSTEMS)
    warning = "" if len(revisions) < 2 else "<p class=gap>Not every check ran on the same code.</p>"
    return (f'<a href="#screens">Jump to screens</a><h1>What each app did</h1>{warning}'
            f"<table><thead><tr><th scope=col>Check</th>{heads}</tr></thead>{''.join(rows)}</table>",
            "\n".join(notes))


STYLE = """
<style>
:root{color-scheme:light dark;font:15px/1.5 system-ui;--line:#8886}
body{margin:clamp(10px,2vw,32px)} h1{font-size:1.4rem}
table{width:100%;table-layout:fixed;border-spacing:0;overflow-wrap:anywhere}
th,td{text-align:left;vertical-align:top;padding:10px;border-bottom:1px solid var(--line)}
thead th{position:sticky;top:0;background:Canvas;text-transform:capitalize;box-shadow:0 1px var(--line)}
thead th:first-child{width:14%} small{display:block;font-weight:400;text-transform:none}
img{display:block;max-width:100%;margin:auto} td a{display:block;margin-top:4px}
.gap{color:light-dark(#973b14,#ffbe92)} .pass{color:light-dark(#17682e,#97e7ab)}
div{display:flex;align-items:center;gap:12px;flex-wrap:wrap} input,select{font:inherit}
@media(max-width:760px){
  table,tbody,tr:not([hidden]),th,td{display:block}
  thead{position:absolute;clip-path:inset(50%);width:1px;height:1px;overflow:hidden}
  tbody th{position:sticky;top:0;background:Canvas} small{display:inline;margin-left:1em}
  td:before{content:attr(data-system) " ";font-weight:600;text-transform:capitalize;color:CanvasText}
}
</style>"""

FILTER = """
<script>
const filters = document.querySelector('#filters'), summary = document.querySelector('#summary');
function filter() {
  const query = filters.querySelector('input').value.trim().toLowerCase().replaceAll(' ', '-');
  const theme = filters.querySelector('select').value;
  const gaps = filters.querySelector('[type=checkbox]').checked;
  let shown = 0, missing = 0;
  for (const row of document.querySelectorAll('#views tr')) {
    const count = row.querySelectorAll('.gap').length;
    row.hidden = !row.cells[0].firstChild.textContent.toLowerCase().includes(query)
      || (theme && row.dataset.theme !== theme) || (gaps && !count);
    if (!row.hidden) { shown++; missing += count; }
  }
  summary.textContent = shown ? `Views shown: ${shown} · Missing screenshots: ${missing}` : 'No matching screens.';
}
filters.addEventListener('input', filter);
filter();
</script>"""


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
                cells.append(f'<td data-system={system}>{image_link(image, out, f"{system} {screen} {look}")}</td>'
                             if image else f"<td data-system={system} class=gap>Missing</td>")
            rows.append(f"<tr data-theme={look}><th scope=row>{html.escape(screen)}<small>{look}</small></th>"
                        f"{''.join(cells)}</tr>")
    table, notes = tries(shots.parent / "try", out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(
        '<!DOCTYPE html><html lang=en><meta charset=utf-8><meta name=viewport content="width=device-width, initial-scale=1">'
        f"<title>Ibis screens side by side</title>{STYLE}{table}<h1 id=screens>Screens</h1>"
        '<div id=filters><label>Screen <input type=search placeholder="Filter by name"></label>'
        '<label>Theme <select><option value="">Both</option><option value=light>Light</option>'
        '<option value=dark>Dark</option></select></label><label><input type=checkbox> Missing only</label></div>'
        f'<p id=summary role=status>Missing screenshots: {len(rows) * len(SYSTEMS) - len(images)}</p>'
        f"<table><thead><tr><th scope=col>Screen</th>{''.join(f'<th scope=col>{s}</th>' for s in SYSTEMS)}</tr></thead>"
        f"<tbody id=views>{''.join(rows)}</tbody></table>{FILTER}</html>",
        encoding="utf-8",
    )
    print(*filter(None, (notes, out)), sep="\n\n")


if __name__ == "__main__":
    main()

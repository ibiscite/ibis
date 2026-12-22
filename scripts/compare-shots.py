#!/usr/bin/env python3
"""Put the same review screens from each system side by side, one HTML page.

    scripts/dev.sh compare [OUT] [SHOTS_ROOT]

SHOTS_ROOT (default .local/shots) holds mac/, windows/ and linux/, each as
`scripts/dev.sh shots` wrote it: {light,dark}-ID.png on Mac and
{light,dark}/ID.png on Windows and Linux. A system with no shot for a screen
gets an empty cell, so gaps show. The page links the images where they are;
copy the folder with it to share.
"""
import html
import json
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SYSTEMS = ("mac", "windows", "linux")
LOOKS = ("light", "dark")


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
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(
        "<!DOCTYPE html><meta charset=utf-8><title>Ibis screens side by side</title>"
        "<style>body{font:14px system-ui;margin:16px}table{border-collapse:collapse}"
        "th,td{border:1px solid #ccc;padding:6px;vertical-align:top}img{max-width:520px}"
        ".gap{color:#a00;text-align:center}</style>"
        f"<table><tr><th>Screen</th>{''.join(f'<th>{s}</th>' for s in SYSTEMS)}</tr>{''.join(rows)}</table>",
        encoding="utf-8",
    )
    print(out)


if __name__ == "__main__":
    main()

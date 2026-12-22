"""Refresh the inline sprite from npm pack @fluentui/svg-icons@1.1.347."""
import base64
import hashlib
from pathlib import Path
import re
import sys
import tarfile

archive = Path(sys.argv[1])
integrity = "PnSrUSMa46PUIYtGoKLRrsWvfe5NtDRb4plCoAdggVGyimT36rqOiNWSa3tsAtWY2rS+Z2XD43sjqAZYgMREJg=="
if hashlib.sha512(archive.read_bytes()).digest() != base64.b64decode(integrity):
    sys.exit("Expected @fluentui/svg-icons 1.1.347")

pane = Path(__file__).parents[1] / "taskpane.html"
names = """search dismiss refresh chevron-down chevron-up chevron-right warning error info
           text-font language link arrow-left document-search checkmark more-horizontal add copy document-pdf""".split()
aliases = {"refresh": "arrow_clockwise", "error": "error_circle", "language": "translate"}
symbols = []
with tarfile.open(archive) as icons:
    for name in names:
        source = aliases.get(name, name.replace("-", "_"))
        svg = icons.extractfile(f"package/icons/{source}_16_regular.svg").read().decode()
        body = svg.split(">", 1)[1].split("</svg>")[0]
        symbols.append(f'    <symbol id="icon-{name}" viewBox="0 0 16 16">{body}</symbol>')
pane.write_text(re.sub(r'(?m)(?:^ +<symbol id="icon-.*</symbol>\n)+', "\n".join(symbols) + "\n", pane.read_text()))

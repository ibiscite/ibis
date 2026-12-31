"""Refresh the shared picker's icons from npm pack @fluentui/svg-icons@1.1.347."""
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

scene = Path(__file__).parents[1] / "scene.mjs"
names = """search dismiss refresh chevron-down chevron-up chevron-right warning error info
           text-font language link arrow-left document-search checkmark more-horizontal edit add copy document-pdf""".split()
aliases = {"refresh": "arrow_clockwise", "error": "error_circle", "language": "translate"}
paths = []
with tarfile.open(archive) as icons:
    for name in names:
        source = aliases.get(name, name.replace("-", "_"))
        svg = icons.extractfile(f"package/icons/{source}_16_regular.svg").read().decode()
        path = re.fullmatch(r'.*<path d="([^"]+)"/></svg>', svg.strip())[1]
        paths.append(f'  "{name}": "{path}",')
text = scene.read_text(encoding="utf-8")
start = text.index("const paths = {\n") + len("const paths = {\n")
scene.write_text(text[:start] + "\n".join(paths) + text[text.index("\n};", start):], encoding="utf-8", newline="\n")

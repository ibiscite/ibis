# SPDX-License-Identifier: MIT
"""Make one portable citation file using the existing Ibis Word formatter."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile
from xml.etree import ElementTree as ET
from zipfile import ZipFile

WORD = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
REL = "http://schemas.openxmlformats.org/package/2006/relationships"
TYPES = "http://schemas.openxmlformats.org/package/2006/content-types"
DOCUMENT_REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
MAIN = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"
ET.register_namespace("w", WORD)


def write_seed(path):
    with ZipFile(path, "w") as docx:
        docx.writestr("[Content_Types].xml",
                      f'<Types xmlns="{TYPES}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                      f'<Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="{MAIN}"/></Types>')
        docx.writestr("_rels/.rels", f'<Relationships xmlns="{REL}">'
                      f'<Relationship Id="rId1" Type="{DOCUMENT_REL}/officeDocument" Target="word/document.xml"/></Relationships>')
        citation = ('<w:sdt><w:sdtPr><w:id w:val="1"/><w:tag w:val="ibis:cite:first"/></w:sdtPr>'
                    '<w:sdtContent><w:r><w:t>Citation</w:t></w:r></w:sdtContent></w:sdt>')
        bibliography = ('<w:sdt><w:sdtPr><w:id w:val="2"/><w:tag w:val="ibis:bibliography"/></w:sdtPr>'
                        '<w:sdtContent><w:p/></w:sdtContent></w:sdt>')
        docx.writestr("word/document.xml", f'<w:document xmlns:w="{WORD}"><w:body>'
                      f'<w:p>{citation}</w:p>{bibliography}<w:sectPr/></w:body></w:document>')


def make_transfer(args):
    item = {"by": "key", "value": args.key} if args.key is not None else {"by": "id", "value": args.item_id}
    locator = None if args.page is None else {"term": "page", "value": args.page}
    edit = {"action": "start", "style": "apa", "citations": {"first": {"item": item, "locator": locator}}}
    if args.file:
        source = ["--file", str(args.file.resolve())]
    elif args.zotero_port is not None:
        source = ["--zotero-port", str(args.zotero_port)]
    else:
        source = ["--zotero"]
    with tempfile.TemporaryDirectory(prefix="ibis-word-prepare-") as directory:
        root = Path(directory).resolve()
        seed, formatted = root / "seed.docx", root / "formatted.docx"
        write_seed(seed)
        subprocess.run([args.ibis, "__word", str(seed), str(formatted), json.dumps(edit), *source],
                       stdout=subprocess.DEVNULL, check=True, timeout=60)
        with ZipFile(formatted) as document:
            body = ET.fromstring(document.read("word/document.xml")).find(f"{{{WORD}}}body")
            body.remove(body.find(f"{{{WORD}}}sectPr"))
            return {
                "version": 1,
                "body": ET.tostring(body, encoding="unicode"),
                "data": document.read("customXml/ibis-word.xml").decode(),
            }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ibis", default="ibis")
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--file", type=Path)
    source.add_argument("--zotero", action="store_true")
    source.add_argument("--zotero-port", type=int, help=argparse.SUPPRESS)
    item = parser.add_mutually_exclusive_group(required=True)
    item.add_argument("--key")
    item.add_argument("--item-id", type=json.loads, metavar="ID_JSON")
    parser.add_argument("--page")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        transfer = json.dumps(make_transfer(args), ensure_ascii=False)
        with args.output.open("x", encoding="utf-8") as output:
            output.write(transfer + "\n")
    except (OSError, subprocess.SubprocessError, ValueError) as error:
        parser.exit(1, f"Could not prepare the citation file: {error}\n")


if __name__ == "__main__":
    main()

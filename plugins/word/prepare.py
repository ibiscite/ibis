# SPDX-License-Identifier: MIT
"""Write an invented Word Zotero-field fixture like fixtures/zotero/word/*.json."""

import argparse
import json
from pathlib import Path
import subprocess

CITATION = " ADDIN ZOTERO_ITEM CSL_CITATION {} "
BIBLIOGRAPHY = ' ADDIN ZOTERO_BIBL {"uncited":[],"omitted":[],"custom":[]} CSL_BIBLIOGRAPHY '


def make_fixture(args):
    item = {"by": "key", "value": args.key} if args.key is not None else {"by": "id", "value": args.item_id}
    locator = None if args.page is None else {"term": "page", "value": args.page}
    fields = [
        {"id": "b1", "code": CITATION, "set": {"citation": [{"item": item, "locator": locator}]}},
        {"id": "b2", "code": BIBLIOGRAPHY, "set": "bibliography"},
    ]
    params = {"app": "word", "style": "apa", "fields": fields}
    source = ["--file", str(args.file.resolve())] if args.file else ["--zotero"]
    reply = subprocess.run(
        [args.ibis, "call", "fields", "--stdin", "--json", *source],
        input=json.dumps(params), capture_output=True, text=True, check=True, timeout=60,
    )
    result = json.loads(reply.stdout)["data"]
    return {
        "prefs": result["prefs"],
        "fields": [
            {"id": edit["id"], "code": edit["code"], "text": edit["text"].replace("\n", "\r"), "note": 0}
            for edit in result["edits"]
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ibis", default="ibis")
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--file", type=Path)
    source.add_argument("--zotero", action="store_true")
    item = parser.add_mutually_exclusive_group(required=True)
    item.add_argument("--key")
    item.add_argument("--item-id", type=json.loads, metavar="ID_JSON")
    parser.add_argument("--page")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        fixture = json.dumps(make_fixture(args), ensure_ascii=False, indent=2)
        with args.output.open("x", encoding="utf-8") as output:
            output.write(fixture + "\n")
    except (OSError, subprocess.SubprocessError, ValueError, KeyError):
        parser.exit(1, "Could not prepare the Word field fixture. Check the library, reference and output path.\n")


if __name__ == "__main__":
    main()

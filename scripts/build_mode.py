#!/usr/bin/env python3
"""Check who may use the programs of a package: build_mode.py PATH...

Every program that opens an Ibis library says how it was built
(crates/ibis-os/src/own.rs). An official one opens the person's own library; a
test build refuses it. All programs in a package must agree: official, or test
builds when IBIS_TEST_PACKAGE=1 asks for a package that is only tried out.
"""
import os
from pathlib import Path
import re
import sys

MARK = re.compile(rb"ibis-build:(official|test)")
# These open the library, so each must carry the mark.
PROGRAMS = {"ibis", "ibis.exe", "ibis-gtk", "ibis_native_ffi.dll", "IbisNative"}


def expected():
    return "test" if os.environ.get("IBIS_TEST_PACKAGE") == "1" else "official"


def problems(paths):
    want, seen = expected(), 0
    for path in map(Path, paths):
        for file in sorted(path.rglob("*")) if path.is_dir() else [path]:
            if file.is_symlink() or not file.is_file():
                continue
            marks = {mark.decode() for mark in MARK.findall(file.read_bytes())}
            seen += bool(marks)
            if marks - {want} or file.name in PROGRAMS and not marks:
                yield f"{file}: expected {want}, found {', '.join(sorted(marks)) or 'no mark'}"
    if not seen:
        yield "No program here says how it was built."


def check(*paths):
    if found := list(problems(paths)):
        help = ("" if expected() == "test" else "\nAn official build needs IBIS_RELEASE_RUN=1 (the release workflow) or "
                "IBIS_PACKAGER=NAME (a distributor) when it is compiled. For a package that is only tried out, set IBIS_TEST_PACKAGE=1.")
        raise SystemExit("The programs of this package don't agree on who may use them:\n" + "\n".join(found) + help)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        raise SystemExit("Usage: build_mode.py PATH...")
    check(*sys.argv[1:])

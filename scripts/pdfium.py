"""Provision the V8/XFA-free PDFium library. Never called at runtime or by tests."""

import argparse
import hashlib
import json
import platform
import shutil
import tarfile
import tempfile
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
PIN = json.loads((HERE / "pdfium.json").read_text())
LIBRARIES = {"linux": "lib/libpdfium.so", "mac": "lib/libpdfium.dylib", "win": "bin/pdfium.dll"}


def host():
    system = {"Darwin": "mac", "Windows": "win", "Linux": "linux"}.get(platform.system())
    machine = platform.machine().lower()
    arch = {"amd64": "x64", "x86_64": "x64", "aarch64": "arm64"}.get(machine, machine)
    if system == "linux" and platform.libc_ver()[0] == "musl":
        system = "linux-musl"
    return f"{system}-{arch}"


def provision(target, folder):
    build = PIN["build"]
    url = f"https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F{build}/pdfium-{target}.tgz"
    library = LIBRARIES[target.split("-")[0]]
    with tempfile.TemporaryDirectory(dir=folder.parent) as work:
        archive = Path(work) / "pdfium.tgz"
        with urllib.request.urlopen(url, timeout=60) as source, archive.open("wb") as out:
            shutil.copyfileobj(source, out)
        if hashlib.sha256(archive.read_bytes()).hexdigest() != PIN["sha256"][target]:
            raise SystemExit("PDFium archive checksum mismatch")
        stage = Path(work) / "stage"
        with tarfile.open(archive) as files:
            for entry in files:
                if not entry.isfile() or ".." in Path(entry.name).parts:
                    continue
                if entry.name == library:
                    dest = stage / Path(library).name
                elif entry.name in ("LICENSE", "VERSION", "args.gn") or entry.name.startswith("licenses/"):
                    dest = stage / entry.name
                else:
                    continue
                dest.parent.mkdir(parents=True, exist_ok=True)
                with files.extractfile(entry) as source, dest.open("wb") as out:
                    shutil.copyfileobj(source, out)
        version = dict(line.split("=", 1) for line in (stage / "VERSION").read_text().splitlines())
        if version.get("BUILD") != build:
            raise SystemExit("Unexpected PDFium build")
        flags = (stage / "args.gn").read_text()
        if not all(f"pdf_enable_{name} = false" in flags for name in ("v8", "xfa")):
            raise SystemExit("Expected a PDFium build without V8 or XFA")
        for required in [Path(library).name, "LICENSE", "licenses/pdfium.txt"]:
            if not (stage / required).is_file():
                raise SystemExit(f"Missing {required}")
        # Only replace our own verified staging directory.
        marker = ".ibis-pdfium"
        (stage / marker).write_text(target)
        previous = Path(work) / "previous"
        if folder.exists():
            if not (folder / marker).is_file() and any(folder.iterdir()):
                raise SystemExit(f"Unrecognized PDFium directory at {folder}")
            folder.rename(previous)
        try:
            stage.rename(folder)
        except OSError:
            if previous.exists():
                previous.rename(folder)
            raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", nargs="?", choices=PIN["sha256"], default=host())
    parser.add_argument("--output", type=Path, default=HERE.parent / ".local" / "pdfium")
    args = parser.parse_args()
    if args.target not in PIN["sha256"]:
        parser.error(f"No PDFium archive for {args.target}")
    destination = args.output.resolve()
    destination.parent.mkdir(parents=True, exist_ok=True)
    provision(args.target, destination)
    print(destination)

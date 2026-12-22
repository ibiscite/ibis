"""Install the pinned PDFium library and its notices into a package."""

import argparse
import hashlib
import json
import platform
import runpy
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


def download(target):
    build = PIN["build"]
    cache = HERE.parent / ".local" / "pdfium-archives"
    archive = cache / f"{build}-{target}-{PIN['sha256'][target]}.tgz"
    if not archive.is_file():
        url = f"https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F{build}/pdfium-{target}.tgz"
        cache.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=cache) as work:
            pending = Path(work) / archive.name
            with urllib.request.urlopen(url, timeout=60) as source, pending.open("wb") as out:
                shutil.copyfileobj(source, out)
            with pending.open("rb") as stream:
                verify_archive(stream, target)
            pending.replace(archive)
    return archive


def verify_archive(stream, target):
    if hashlib.file_digest(stream, "sha256").hexdigest() != PIN["sha256"][target]:
        raise SystemExit(f"PDFium archive checksum mismatch: {stream.name}")
    stream.seek(0)


def install(target, archive, output, notices):
    library = LIBRARIES[target.split("-")[0]]
    name = Path(library).name
    output.mkdir(parents=True, exist_ok=True)
    with archive.open("rb") as stream, tempfile.TemporaryDirectory(dir=output) as work:
        verify_archive(stream, target)
        stage = Path(work)
        with tarfile.open(fileobj=stream) as files:
            for entry in files:
                if not entry.isfile() or ".." in Path(entry.name).parts:
                    continue
                if entry.name == library:
                    dest = stage / name
                elif entry.name in ("LICENSE", "VERSION", "args.gn") or entry.name.startswith("licenses/"):
                    dest = stage / entry.name
                else:
                    continue
                dest.parent.mkdir(parents=True, exist_ok=True)
                with files.extractfile(entry) as source, dest.open("wb") as out:
                    shutil.copyfileobj(source, out)
        version = dict(line.split("=", 1) for line in (stage / "VERSION").read_text().splitlines())
        if version.get("BUILD") != PIN["build"]:
            raise SystemExit("Unexpected PDFium build")
        flags = (stage / "args.gn").read_text()
        if not all(f"pdf_enable_{name} = false" in flags for name in ("v8", "xfa")):
            raise SystemExit("Expected a PDFium build without V8 or XFA")
        for required in [name, "LICENSE", "licenses/pdfium.txt"]:
            if not (stage / required).is_file():
                raise SystemExit(f"Missing {required}")
        install_notices(notices, stage)
        (stage / name).chmod(0o755)
        (stage / name).replace(output / name)


def install_notices(folder, source):
    target = folder / "pdfium"
    if target.exists():
        shutil.rmtree(target)
    target.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source / "LICENSE", target / "LICENSE")
    shutil.copytree(source / "licenses", target / "licenses")
    # Settings reads up to eight files per component. Keep originals alongside
    # a complete UTF-8 copy for its viewer.
    with (target / "combined.txt").open("w", encoding="utf-8") as out:
        for path in [source / "LICENSE", *sorted((source / "licenses").rglob("*"))]:
            if path.is_file():
                try:
                    text = path.read_text(encoding="utf-8")
                except UnicodeDecodeError:
                    text = path.read_text(encoding="latin-1")
                print(path.relative_to(source).as_posix(), text, sep="\n\n", file=out)
    inventory = folder / "native-licences.json"
    entries = json.loads(inventory.read_text(encoding="utf-8")) if inventory.exists() else []
    write = runpy.run_path(str(HERE / "native-licences.py"))["write"]
    write(folder, [entry for entry in entries if entry["id"] != "pdfium"] + [{
        "id": "pdfium", "name": "PDFium", "version": PIN["build"], "expression": "",
        "files": ["pdfium/combined.txt"],
    }])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", nargs="?", choices=PIN["sha256"], default=host())
    parser.add_argument("--output", type=Path, required=True, help="directory for the library")
    parser.add_argument("--notices", type=Path, help="notice directory (defaults to OUTPUT/notices)")
    parser.add_argument("--archive", type=Path, help="use a local copy of the pinned archive")
    args = parser.parse_args()
    if args.target not in PIN["sha256"]:
        parser.error(f"No PDFium archive for {args.target}")
    install(args.target, args.archive or download(args.target), args.output, args.notices or args.output / "notices")

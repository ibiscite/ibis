"""Index the licence files available beside the native engine."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess


def write(folder, components):
    """The engine only opens paths relative to this package's notices."""
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "native-licences.json").write_text(
        json.dumps(sorted(components, key=lambda component: component["id"]), ensure_ascii=False) + "\n",
        encoding="utf-8",
    )


def pdfium(folder, source):
    """Append after the platform inventory, including the standalone CLI case."""
    version = dict(line.split("=", 1) for line in (source / "VERSION").read_text().splitlines())
    build = json.loads(Path(__file__).with_name("pdfium.json").read_text())["build"]
    if version["BUILD"] != build or not (source / "licenses/pdfium.txt").is_file():
        raise ValueError("Expected the pinned PDFium distribution")
    target = folder / "pdfium"
    target.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source / "LICENSE", target / "LICENSE")
    shutil.copytree(source / "licenses", target / "licenses", dirs_exist_ok=True)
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
    return [entry for entry in entries if entry["id"] != "pdfium"] + [{
        "id": "pdfium", "name": "PDFium", "version": build, "expression": "",
        "files": ["pdfium/combined.txt"],
    }]


def gtk_runtime(folder):
    components = []
    for package, name in (("libgtk-4-1", "GTK"), ("libadwaita-1-0", "libadwaita")):
        version = subprocess.check_output(
            ["dpkg-query", "-W", "-f=${Version}", package], text=True,
        ).strip()
        target = Path("gtk") / package / "copyright"
        (folder / target).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(Path("/usr/share/doc") / package / "copyright", folder / target)
        components.append({
            "id": package, "name": name, "version": version, "expression": "", "files": [target.as_posix()],
        })
    return components


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    formats = parser.add_subparsers(dest="kind", required=True)
    gtk = formats.add_parser("gtk")
    gtk.add_argument("folder", type=Path)
    sparkle = formats.add_parser("sparkle")
    sparkle.add_argument("folder", type=Path)
    sparkle.add_argument("version")
    renderer = formats.add_parser("pdfium")
    renderer.add_argument("folder", type=Path)
    renderer.add_argument("source", type=Path)
    args = parser.parse_args()
    if args.kind == "pdfium":
        components = pdfium(args.folder, args.source)
    elif args.kind == "gtk":
        components = gtk_runtime(args.folder)
    else:
        notice = "Sparkle-LICENSE"
        if not (args.folder / notice).is_file():
            parser.error("the Sparkle licence must be beside the inventory")
        components = [{
            "id": "sparkle", "name": "Sparkle", "version": args.version, "expression": "", "files": [notice],
        }]
    write(args.folder, components)


if __name__ == "__main__":
    main()

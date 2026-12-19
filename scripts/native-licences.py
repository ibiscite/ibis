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
    args = parser.parse_args()
    if args.kind == "gtk":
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

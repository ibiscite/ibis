#!/usr/bin/env python3
"""Write the notices folder every Ibis package ships (#1271).

    python3 scripts/third-party-notices.py OUT_DIR

OUT_DIR receives LICENSE, NOTICE.md and THIRD-PARTY-NOTICES.txt. Preview
generates them and includes them in the app and CLI archives. The offline
cargo-about report uses the licence list from deny.toml. The script includes
each dependency's licence and attribution files alongside the standard
text for its declared licence, plus the Word pane's Fluent UI notices.
"""

import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# The targets covered by the app and CLI notices.
TARGETS = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
    "x86_64-unknown-linux-musl",
]
# The crates whose binaries ship; ibis-fuzz and test helpers never do.
SHIPPED = [
    "crates/ibis-cli/Cargo.toml",
    "crates/ibis-native-ffi/Cargo.toml",
]
LICENCE_FILE_PREFIXES = ("license", "licence", "copying", "notice", "unlicense")
# Attribution a package passes on for code it includes: THIRDPARTYNOTICES,
# third_party_licenses.md, ThirdPartyNotices.txt and the like. A third-party
# name alone is not enough (third_party.css is code); it must also name
# notices, licences or attribution.
THIRD_PARTY_MARKERS = ("thirdparty", "third-party", "third_party")
ATTRIBUTION_WORDS = ("notice", "licen", "copying", "attribution", "credits")
LICENCE_FOLDERS = ("license", "licenses", "licence", "licences")
# Code, data, assets and scripts are never licence texts, whatever their name.
CODE_SUFFIXES = (".rs", ".js", ".jsx", ".mjs", ".cjs", ".ts", ".tsx", ".mts", ".cts", ".vue", ".svelte", ".c",
                 ".h", ".cc", ".cpp", ".hpp", ".m", ".mm", ".swift", ".kt", ".java", ".cs", ".go", ".py", ".rb",
                 ".pl", ".php", ".lua", ".sh", ".bash", ".zsh", ".ps1", ".bat", ".cmd", ".json", ".toml", ".yml",
                 ".yaml", ".xml", ".map", ".lock", ".css", ".scss", ".less", ".wasm", ".png", ".svg", ".jpg",
                 ".jpeg", ".gif", ".webp", ".ico", ".woff", ".woff2", ".ttf", ".otf", ".node", ".dll", ".so",
                 ".dylib", ".a", ".o", ".exe", ".bin", ".gz", ".zip")
# Folders a package carries but does not ship in what it builds.
NOT_SHIPPED = {"node_modules", ".git", "target", "tests", "test", "benches", "examples", "fixtures", "testdata"}


def is_licence_file(relative):
    """Whether a package-relative path names a licence, NOTICE or attribution
    text: a licence-named file, anything in a licence folder at any depth
    (licenses/vendor/BSD.txt, licenses/Apache-2.0), or a third-party
    attribution name. Code, data, assets and scripts never are."""
    path = Path(relative)
    lower = path.name.lower()
    if path.suffix.lower() in CODE_SUFFIXES:
        return False
    if lower.startswith(LICENCE_FILE_PREFIXES):
        return True
    if any(part.lower() in LICENCE_FOLDERS for part in path.parent.parts):
        return True
    return any(marker in lower for marker in THIRD_PARTY_MARKERS) and any(word in lower for word in ATTRIBUTION_WORDS)


def licence_files(directory):
    """Every licence, NOTICE and third-party attribution file in a package,
    nested ones included (a crate may bundle C code with its own licence)."""
    found = []
    for folder, folders, names in os.walk(directory):
        folders[:] = sorted(f for f in folders if f.lower() not in NOT_SHIPPED)
        for name in sorted(names):
            path = Path(folder, name)
            if not path.is_symlink() and is_licence_file(path.relative_to(directory)):
                found.append(path)
    return found


HEADER = "Third-party notices for Ibis"


def fail(message):
    print(f"third-party-notices: {message}", file=sys.stderr)
    sys.exit(1)


def about_config(directory):
    """deny.toml's allowed licences, as cargo-about's accepted list."""
    deny = tomllib.loads((ROOT / "deny.toml").read_text(encoding="utf-8"))
    accepted = deny["licenses"]["allow"]
    path = Path(directory) / "about.toml"
    path.write_text(
        f"accepted = {json.dumps(accepted)}\n"
        f"targets = {json.dumps(TARGETS)}\n"
        "ignore-dev-dependencies = true\n"
        "private = { ignore = true }\n",
        encoding="utf-8",
    )
    return path


def rust_crates(tool, directory):
    """{(name, version): {"licence", "authors", "texts": [(id, name, text)], "dir"}}."""
    config = about_config(directory)
    crates = {}
    for manifest in SHIPPED:
        out = Path(directory) / "about.json"
        command = [tool, "generate", "--format", "json", "--frozen", "--fail", "-c", str(config), "-m", str(ROOT / manifest), "-o", str(out)]
        try:
            subprocess.run(command, check=True, cwd=ROOT)
        except FileNotFoundError:
            fail(f"{tool} not found; install cargo-about (see Preview's notices job)")
        except subprocess.CalledProcessError as error:
            fail(f"cargo about failed for {manifest} (exit {error.returncode})")
        report = json.loads(out.read_text(encoding="utf-8"))
        for crate in report["crates"]:
            package = crate["package"]
            crates.setdefault((package["name"], package["version"]), {
                "licence": package.get("license") or "",
                "authors": package.get("authors") or [],
                "texts": set(),
                "dir": Path(package["manifest_path"]).parent,
            })
        for licence in report["licenses"]:
            for use in licence["used_by"]:
                key = (use["crate"]["name"], use["crate"]["version"])
                if key not in crates:
                    fail(f"cargo about names a licence for {key[0]} {key[1]} but not the crate")
                crates[key]["texts"].add((licence["id"], licence["name"], licence["text"]))
    if not crates:
        fail("cargo about found no crates")
    standard_only = []
    for (name, version), crate in crates.items():
        if not any(text.strip() for _, _, text in crate["texts"]):
            fail(f"no licence text for the Rust crate {name} {version}")
        # cargo about may match a crate's own licence file to the standard text
        # and drop its copyright line; pass on every licence and NOTICE file
        # the crate ships as well (Apache-2.0 section 4(d) for NOTICE).
        shipped = licence_files(crate["dir"])
        for path in shipped:
            label = f"{name} {path.relative_to(crate['dir']).as_posix()}"
            crate["texts"].add(("file", label, path.read_text(encoding="utf-8", errors="replace")))
        if not shipped:
            standard_only.append(f"{name} {version}")
    if standard_only:
        print(f"{len(standard_only)} crates ship no licence file; their declared licence's standard text is used: "
              + ", ".join(sorted(standard_only)))
    return crates


def render(crates):
    groups = {}
    for (name, version), item in crates.items():
        for licence_id, licence_name, text in item["texts"]:
            # A standard text for a package that ships none names no holder.
            text = text.replace("<year> <copyright holders>", "the authors named for each package listed above")
            digest = hashlib.sha256(text.strip().encode()).hexdigest()
            group = groups.setdefault(digest, {"id": licence_id, "name": licence_name, "text": text.strip(), "users": set()})
            group["users"].add(f"{name} {version}")

    def listing(items):
        lines = []
        for (name, version), item in sorted(items.items()):
            authors = "; ".join(item["authors"])
            lines.append(f"  {name} {version}: {item['licence']}" + (f" ({authors})" if authors else ""))
        return lines

    out = [
        HEADER,
        "",
        "Ibis is free software under the GNU Affero General Public License, version 3",
        "or later (LICENSE). NOTICE.md names the data files Ibis embeds.",
        "",
        "Rust crates compiled into Ibis, from Cargo.lock",
        *listing(crates),
        "",
        "Licence texts",
    ]
    for group in sorted(groups.values(), key=lambda g: (g["id"], sorted(g["users"])[0])):
        out += ["", "=" * 78, f"{group['name']} ({group['id']})", "Used by: " + ", ".join(sorted(group["users"])), "-" * 78, group["text"]]
    out += ["", "Fluent UI assets embedded in the Word task pane"]
    for path in licence_files(ROOT / "plugins/word/vendor"):
        out += ["", "=" * 78, path.name, "-" * 78, path.read_text(encoding="utf-8").strip()]
    return "\n".join(out) + "\n"


def main():
    if len(sys.argv) != 2:
        print(__doc__.strip(), file=sys.stderr)
        sys.exit(2)
    target = Path(sys.argv[1])
    target.mkdir(parents=True, exist_ok=True)
    tool = os.environ.get("CARGO_ABOUT", "cargo-about")
    with tempfile.TemporaryDirectory() as directory:
        crates = rust_crates(tool, directory)
    (target / "THIRD-PARTY-NOTICES.txt").write_text(render(crates), encoding="utf-8")
    for name in ("LICENSE", "NOTICE.md"):
        shutil.copyfile(ROOT / name, target / name)
    print(f"Wrote notices for {len(crates)} Rust crates to {target}")


if __name__ == "__main__":
    main()

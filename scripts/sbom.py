#!/usr/bin/env python3
"""Write the CycloneDX SBOMs for one target's packages (#50).

    python3 scripts/sbom.py OUT TARGET VERSION
    python3 scripts/sbom.py --check VERSION FILE...

The Mac app and its standalone command line each have a CycloneDX SBOM.
The build uses Cargo's normal and build dependency graph for TARGET, plus
the vendored citation resources. The Nightly app also includes Sparkle.
The Windows zip and Linux deb carry their command line, so each has one SBOM:
the Windows one adds the restored NuGet packages and .NET runtime packs, the
Linux one the GTK shell's crates from native/linux/Cargo.lock.
The workflow attests the final package bytes with their SBOMs.
"""

import base64

import json
import subprocess
import sys
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# app target: download name
PLATFORMS = {
    "aarch64-apple-darwin": "macOS-Apple-silicon",
    "x86_64-apple-darwin": "macOS-Intel",
    "x86_64-pc-windows-msvc": "Windows-x64",
    "x86_64-unknown-linux-gnu": "Linux-x64",
}
GTK = ROOT / "native/linux/Cargo.toml"
NUGET_ASSETS = ROOT / "native/windows/IbisPicker/obj/project.assets.json"
# A fixed namespace, so the same inputs always give the same serial number.
NAMESPACE = uuid.UUID("5f1b9c3e-7a51-4d1e-9a39-6b0b3c2f8e10")


def fail(message):
    print(f"sbom: {message}", file=sys.stderr)
    sys.exit(1)


def lock_checksums(lock):
    checksums, name, version = {}, None, None
    for line in lock.read_text(encoding="utf-8").splitlines():
        if line == "[[package]]":
            name = version = None
        elif line.startswith("name = "):
            name = json.loads(line[7:])
        elif line.startswith("version = "):
            version = json.loads(line[10:])
        elif line.startswith("checksum = "):
            checksums[(name, version)] = json.loads(line[11:])
    return checksums


def workspace_crates():
    manifest = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked", "--offline"],
                              cwd=ROOT, check=True, capture_output=True, text=True).stdout
    return {package["name"] for package in json.loads(manifest)["packages"]}


WORKSPACE = set()

def crates(root_name, target, manifest=ROOT / "Cargo.toml"):
    """Third-party crates `root_name` links for `target` with the features a
    release build activates, as CycloneDX components (cargo tree, offline)."""
    command = ["cargo", "tree", "--locked", "--offline", "--manifest-path", str(manifest), "-p", root_name,
               "--target", target, "-e", "normal,build", "--prefix", "none", "--format", "{p}|{l}"]
    if manifest == GTK:
        command += ["--features", "nightly"]
    try:
        out = subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True).stdout
    except (OSError, subprocess.CalledProcessError) as error:
        fail(f"cargo tree failed for {root_name} on {target}: {error}")
    checksums = lock_checksums(manifest.with_name("Cargo.lock"))
    components = {}
    for line in out.splitlines():
        package, _, licence = line.removesuffix(" (*)").partition("|")
        words = package.split(" ", 2)
        if len(words) < 2 or not words[1].startswith("v"):
            continue
        name, version = words[0], words[1][1:]
        if name in WORKSPACE:
            continue  # Ibis's own crates: the SBOM's subject, not a dependency.
        component = {"type": "library", "name": name, "version": version, "purl": f"pkg:cargo/{name}@{version}"}
        if licence.strip():
            component["licenses"] = [{"expression": licence.strip()}]
        checksum = checksums.get((name, version))
        if checksum:
            component["hashes"] = [{"alg": "SHA-256", "content": checksum}]
        components[component["purl"]] = component
    if not components:
        fail(f"no crates found for {root_name} on {target}")
    return list(components.values())


# Third-party code and data Ibis embeds from source, with the manifests that
# pin their upstream revisions and hashes; both the app and the command line
# carry them (NOTICE.md).
VENDORED = {
    "crates/ibis-csl/vendor/manifest.json": {"zotero": "CPAL-1.0 OR AGPL-3.0-or-later", "styles": "CC-BY-SA-3.0",
                                              "locales": "CC-BY-SA-3.0"},
    "crates/ibis-sources/vendor/zotero/manifest.json": {"utilities": "AGPL-3.0-or-later", "zotero": "AGPL-3.0-or-later"},
}


def vendored():
    components = []
    for manifest, licences in VENDORED.items():
        data = json.loads((ROOT / manifest).read_text(encoding="utf-8"))
        files = {}
        for file in data.get("files", []):
            files.setdefault(file["source"], []).append(file)
        for source, origin in data["sources"].items():
            repo, commit = origin["repo"], origin["commit"]
            component = {
                "type": "library" if files.get(source) else "data",
                "name": repo,
                "version": origin.get("tag", commit),
                "purl": f"pkg:github/{repo}@{commit}",
                "externalReferences": [{"type": "vcs", "url": f"https://github.com/{repo}"}],
            }
            if licences.get(source):
                component["licenses"] = [{"expression": licences[source]}]
            if files.get(source):
                component["components"] = [
                    {"type": "file", "name": file["path"], "hashes": [{"alg": "SHA-256", "content": file["sha256"]}]}
                    for file in files[source]
                ]
            components.append(component)
    return components


def nuget():
    """The NuGet packages and .NET runtime packs the restored picker publishes."""
    assets = json.loads(NUGET_ASSETS.read_text(encoding="utf-8-sig"))
    components = []
    for key, library in assets["libraries"].items():
        if library["type"] == "package":
            name, version = key.split("/")
            digest = base64.b64decode(library["sha512"]).hex()
            components.append({"type": "library", "name": name, "version": version,
                               "purl": f"pkg:nuget/{name}@{version}", "hashes": [{"alg": "SHA-512", "content": digest}]})
    for framework in assets["project"]["frameworks"].values():
        packs = {item["name"]: item["version"].strip("[]").split(",")[0] for item in framework["downloadDependencies"]}
        for reference in framework["frameworkReferences"]:
            pack = f"{reference}.Runtime.win-x64"
            if pack in packs:
                components.append({"type": "library", "name": pack, "version": packs[pack],
                                   "purl": f"pkg:nuget/{pack}@{packs[pack]}"})
    if not any(c["name"] == "Microsoft.WindowsAppSDK" for c in components):
        fail(f"{NUGET_ASSETS} lists no Windows App SDK; restore the picker first")
    return components


def bom(name, version, description, components):
    unique = {component["purl"]: component for component in components}
    ordered = [unique[purl] | {"bom-ref": purl} for purl in sorted(unique)]
    serial = uuid.uuid5(NAMESPACE, json.dumps([name, version, sorted(unique)]))
    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "serialNumber": f"urn:uuid:{serial}",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": name,
                "version": version,
                "description": description,
                "licenses": [{"expression": "AGPL-3.0-or-later"}],
                "externalReferences": [{"type": "vcs", "url": "https://github.com/ibiscite/ibis"}],
            },
            "tools": {"components": [{"type": "application", "name": "scripts/sbom.py"}]},
        },
        "components": ordered,
    }


def check(version, paths):
    """Each file is one of these SBOMs, for VERSION, listing its components."""
    for path in paths:
        try:
            document = json.loads(Path(path).read_text(encoding="utf-8"))
        except (OSError, ValueError) as error:
            fail(f"{path} is not readable JSON: {error}")
        subject = document.get("metadata", {}).get("component", {})
        components = document.get("components") or []
        if document.get("bomFormat") != "CycloneDX" or document.get("specVersion") != "1.6":
            fail(f"{path} is not a CycloneDX 1.6 SBOM")
        if subject.get("version") != version or subject.get("name") not in ("Ibis", "ibis"):
            fail(f"{path} describes {subject.get('name')} {subject.get('version')}, not Ibis {version}")
        if len(components) < 50 or not all(c.get("purl") and c.get("version") for c in components):
            fail(f"{path} lists {len(components)} components, or one without a package URL")
        print(f"ok   {path}: {len(components)} components")


def main():
    args = sys.argv[1:]
    if len(args) >= 2 and args[0] == "--check":
        check(args[1], args[2:])
        return
    if len(args) != 3:
        print(__doc__.strip(), file=sys.stderr)
        sys.exit(2)
    out, target, version = Path(args[0]), *args[1:]
    platform = PLATFORMS.get(target) or fail(f"no packages are known for {target}")
    WORKSPACE.update(workspace_crates() | {"ibis-gtk"})
    out.mkdir(parents=True, exist_ok=True)
    cli = crates("ibis", target) + vendored()
    # Every app bundles the same command line.
    if target == "x86_64-pc-windows-msvc":
        app = cli + nuget()
    elif target == "x86_64-unknown-linux-gnu":
        app = cli + crates("ibis-gtk", target, GTK)
    else:
        app = crates("ibis-native-ffi", target) + cli
        if "-nightly." in version:
            app.append({"type": "library", "name": "Sparkle", "version": "2.10.1",
                        "purl": "pkg:github/sparkle-project/sparkle@2.10.1",
                        "licenses": [{"license": {"id": "MIT"}}]})
    files = {f"Ibis-{platform}.cdx.json": bom("Ibis", version, f"The Ibis app for {platform}", app)}
    if "-apple-" in target:
        files[f"ibis-{platform}-cli.cdx.json"] = bom("ibis", version, f"The ibis command line for {platform}", cli)
    for name, document in files.items():
        (out / name).write_text(json.dumps(document, indent=1) + "\n", encoding="utf-8")
        print(f"{name}: {len(document['components'])} components")


if __name__ == "__main__":
    main()

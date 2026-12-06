#!/usr/bin/env python3
"""Write the CycloneDX SBOMs for one target's packages (#50).

    python3 scripts/sbom.py OUT TARGET VERSION [EXTRACTED_WINDOWS_PACKAGE]
    python3 scripts/sbom.py --check VERSION FILE...

Each app and standalone CLI archive has a CycloneDX SBOM. It records Cargo's
normal and build dependency graph and the vendored citation resources.
The Windows zip also lists the packaged NuGet dependencies and runtimes.
The Linux deb adds the GTK shell's crates from its own lockfile. The Mac
Nightly includes Sparkle. Preview attests the final packages with their SBOMs.
"""

import json
import subprocess
import sys
import uuid
from pathlib import Path
from xml.etree import ElementTree

ROOT = Path(__file__).resolve().parent.parent
# app target: download platform
PLATFORMS = {
    "aarch64-apple-darwin": "macOS-Apple-silicon",
    "x86_64-apple-darwin": "macOS-Intel",
    "x86_64-pc-windows-msvc": "Windows-x64",
    "x86_64-unknown-linux-gnu": "Linux-x64",
}
GTK_MANIFEST = ROOT / "native/linux/Cargo.toml"
# A fixed namespace, so the same inputs always give the same serial number.
NAMESPACE = uuid.UUID("5f1b9c3e-7a51-4d1e-9a39-6b0b3c2f8e10")


def fail(message):
    print(f"sbom: {message}", file=sys.stderr)
    sys.exit(1)


def lock_checksums(lockfile):
    checksums, name, version = {}, None, None
    for line in lockfile.read_text(encoding="utf-8").splitlines():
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
    command = ["cargo", "tree", "--locked", "--offline", "--manifest-path", str(manifest),
               "-p", root_name, "--target", target, "-e", "normal,build", "--prefix", "none", "--format", "{p}|{l}"]
    if manifest == GTK_MANIFEST:
        command += ["--features", "nightly"]
    try:
        out = subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True).stdout
    except subprocess.CalledProcessError as error:
        fail(f"cargo tree failed for {root_name} on {target}: {error.stderr.strip()}")
    except OSError as error:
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


def nuget(package):
    """Read the restored package manifests and runtimes shipped in the zip."""
    components = {}
    for manifest in sorted((package / "notices/nuget").glob("*/*/*.nuspec")):
        spec = ElementTree.parse(manifest).getroot()
        name = spec.findtext("{*}metadata/{*}id")
        version = spec.findtext("{*}metadata/{*}version")
        if not name or not version:
            fail(f"missing NuGet package identity in {manifest}")
        component = {"type": "library", "name": name, "version": version, "purl": f"pkg:nuget/{name}@{version}"}
        expression = spec.findtext("{*}metadata/{*}license[@type='expression']")
        if expression:
            component["licenses"] = [{"expression": expression.strip()}]
        components[(name.lower(), version)] = component
    if not any(name == "microsoft.windowsappsdk" for name, _ in components):
        fail(f"{package} has no packaged Windows App SDK manifest")

    runtime = json.loads((package / "IbisPicker.runtimeconfig.json").read_text(encoding="utf-8-sig"))
    # SDK-supplied runtime packs can lack a NuGet manifest in the notices.
    for framework in runtime["runtimeOptions"]["includedFrameworks"]:
        name, version = framework["name"] + ".Runtime.win-x64", framework["version"]
        components.setdefault((name.lower(), version), {
            "type": "library", "name": name, "version": version, "purl": f"pkg:nuget/{name}@{version}",
        })
    return list(components.values())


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
    if len(args) not in (3, 4):
        print(__doc__.strip(), file=sys.stderr)
        sys.exit(2)
    out, target, version = Path(args[0]), *args[1:3]
    platform = PLATFORMS.get(target) or fail(f"no packages are known for {target}")
    windows_package = Path(args[3]) if len(args) == 4 else None
    if (platform == "Windows-x64") != (windows_package is not None):
        fail("pass the extracted Windows package directory for the Windows target only")
    WORKSPACE.update(workspace_crates() | {"ibis-gtk"})
    out.mkdir(parents=True, exist_ok=True)
    cli = crates("ibis", target) + vendored()
    # The app bundles the same command line.
    if platform == "Linux-x64":
        app = crates("ibis-gtk", target, GTK_MANIFEST) + cli
    else:
        app = crates("ibis-native-ffi", target) + cli
    if windows_package is not None:
        app += nuget(windows_package)
    macos = platform.startswith("macOS-")
    if macos and "-nightly." in version:
        app.append({"type": "library", "name": "Sparkle", "version": "2.10.1",
                    "purl": "pkg:github/sparkle-project/sparkle@2.10.1",
                    "licenses": [{"license": {"id": "MIT"}}]})
    files = {f"Ibis-{platform}.cdx.json": bom("Ibis", version, f"The Ibis app for {platform}", app)}
    if macos:
        files[f"ibis-{platform}-cli.cdx.json"] = bom("ibis", version, f"The ibis command line for {platform}", cli)
    for name, document in files.items():
        (out / name).write_text(json.dumps(document, indent=1) + "\n", encoding="utf-8")
        print(f"{name}: {len(document['components'])} components")


if __name__ == "__main__":
    main()

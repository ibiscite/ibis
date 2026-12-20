"""Build or verify the self-contained Windows x64 picker zip."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import struct
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile


ROOT = Path(__file__).resolve().parents[3]
PROJECT = ROOT / "native/windows/IbisPicker"
PALETTE = PROJECT.parent / "IbisPalette"
NOTICE_FILES = ("LICENSE", "NOTICE.md", "THIRD-PARTY-NOTICES.txt")
NATIVE_FILES = ("IbisPicker.exe", "IbisPalette.exe", "ibis.exe", "IbisOCR.exe", "pdfium.dll", "ibis_native_ffi.dll", "coreclr.dll", "hostfxr.dll", "hostpolicy.dll", "Microsoft.UI.Xaml.dll")


def check(folder):
    for name in NATIVE_FILES:
        with (folder / name).open("rb") as stream:
            if stream.read(2) != b"MZ":
                raise ValueError(f"Expected a Windows x64 binary: {name}")
            stream.seek(60)
            offset, = struct.unpack("<I", stream.read(4))
            stream.seek(offset)
            if stream.read(6) != b"PE\0\0\x64\x86":
                raise ValueError(f"Expected a Windows x64 binary: {name}")
    with zipfile.ZipFile(folder / "IbisPalette.msix") as bundle:
        if bundle.read("AppxManifest.xml") != palette_manifest():
            raise ValueError("Unexpected Command Palette registration")
    # Unpackaged WinUI uses the project-named MRT index. SDK controls also
    # ship PRI files, so looking for any *.pri would accept the wrong index.
    with (folder / "IbisPicker.pri").open("rb") as stream:
        if stream.read(8) not in (b"mrm_pri2", b"mrm_pri3"):
            raise ValueError("Invalid Windows resource index: IbisPicker.pri")
    for name in ("IbisPicker.dll", "System.Private.CoreLib.dll", "IbisPicker.deps.json", *NOTICE_FILES):
        if not (folder / name).stat().st_size:
            raise ValueError(f"Empty packaged file: {name}")
    if (folder / "sample.bib").read_bytes() != (ROOT / "fixtures/website/sample.bib").read_bytes():
        raise ValueError("The bundled library differs from the invented sample")
    runtime = json.loads((folder / "IbisPicker.runtimeconfig.json").read_text(encoding="utf-8-sig"))["runtimeOptions"]
    if not list((folder / "notices/nuget/microsoft.windowsappsdk").glob("*/*.nuspec")):
        raise ValueError("Missing Windows App SDK package notices")
    if not (folder / "notices/pdfium/combined.txt").is_file():
        raise ValueError("Missing PDFium notices")
    if not (folder / "notices/native-licences.json").is_file():
        raise ValueError("Missing native licence inventory")
    if not any(f["name"] == "Microsoft.NETCore.App" for f in runtime.get("includedFrameworks", [])):
        raise ValueError("The published picker needs an external .NET runtime")


def verify(archive, folder, version):
    """Extract the zip and check its CLI, runtimes, notices and sample library.

    The picker itself is checked in the installed app (qualification/check-picker.py)."""
    folder = folder.resolve()
    folder.mkdir(parents=True)
    with zipfile.ZipFile(archive) as bundle:
        bundle.extractall(folder)
    check(folder)
    engine = folder / "ibis.exe"
    with tempfile.TemporaryDirectory(prefix="ibis-winui-verify-", ignore_cleanup_errors=True) as profile:
        environment = dict(os.environ, IBIS_CONFIG_DIR=profile, IBIS_TEST_PROFILE=os.environ.get("IBIS_TEST_PROFILE", "1"))

        def run(*args):
            return subprocess.check_output([engine, *args], cwd=folder, env=environment,
                                           encoding="utf-8", timeout=30).strip()

        reported = run("--version")
        if reported != f"ibis {version}":
            raise ValueError(f"The packaged ibis.exe reports {reported!r}, expected 'ibis {version}'")
        citation = run("cite", "vale2024lanterns", "--file", "sample.bib", "--style", "apa")
        if citation != "(Vale, 2024)":
            raise ValueError(f"The packaged ibis.exe cited {citation!r} from the invented sample")
    print(f"Verified {archive.name}: CLI {version}, runtimes, notices and sample library.")


def msix_identity(package):
    with zipfile.ZipFile(package) as bundle:
        manifest = ET.fromstring(bundle.read("AppxManifest.xml"))
    identity = manifest.find("{http://schemas.microsoft.com/appx/manifest/foundation/windows10}Identity")
    if identity is None:
        raise ValueError(f"Missing MSIX identity in {package}")
    version = identity.get("Version", "")
    if not re.fullmatch(r"[0-9]{1,5}(?:\.[0-9]{1,5}){3}", version):
        raise ValueError(f"Invalid MSIX identity version in {package}: {version!r}")
    parts = tuple(map(int, version.split(".")))
    if any(part > 65535 for part in parts):
        raise ValueError(f"Invalid MSIX identity version in {package}: {version!r}")
    fields = (identity.attrib["Name"], identity.attrib["Publisher"],
              identity.attrib["ProcessorArchitecture"], identity.get("ResourceId", ""))
    return fields, parts


def verify_msix_upgrade(previous, candidate):
    previous_identity, previous_version = msix_identity(previous)
    candidate_identity, candidate_version = msix_identity(candidate)
    if previous_identity != candidate_identity:
        raise ValueError(f"The MSIX package identity changed: {previous_identity!r} to {candidate_identity!r}")
    before = ".".join(map(str, previous_version))
    after = ".".join(map(str, candidate_version))
    if candidate_version <= previous_version:
        raise ValueError(f"The candidate MSIX version {after} must be higher than {before}")
    print(f"Verified MSIX upgrade identity and version order: {candidate_identity[0]} {before} -> {after}")


def copy_nuget_notices(stage):
    # NuGet lists ordinary packages in project.assets.json. Self-contained .NET
    # runtime packs can instead come from the SDK's packs directory.
    roots, packages = [], {}
    for project in (PROJECT, PALETTE):
        assets = json.loads((project / "obj/project.assets.json").read_text(encoding="utf-8-sig"))
        roots.extend(Path(folder) for folder in assets["packageFolders"])
        packages.update({Path(p["path"]): p["files"] for p in assets["libraries"].values() if p["type"] == "package"})
    sdk = Path(shutil.which("dotnet")).resolve().parent / "packs"
    is_notice = runpy.run_path(str(ROOT / "scripts/third-party-notices.py"))["is_licence_file"]
    runtime = json.loads((stage / "IbisPicker.runtimeconfig.json").read_text(encoding="utf-8-sig"))
    for framework in runtime["runtimeOptions"].get("includedFrameworks", []):
        pack = framework["name"] + ".Runtime.win-x64"
        packages.setdefault(Path(pack.lower()) / framework["version"], None)
    components = []
    for relative, files in packages.items():
        package_dir = next((root / relative for root in [*roots, sdk] if (root / relative).is_dir()), None)
        if package_dir is None:
            raise ValueError(f"Missing restored NuGet package {relative}")
        if files is None:
            files = [file.relative_to(package_dir) for file in package_dir.iterdir() if file.is_file()]
        component = {
            "id": "nuget/" + relative.as_posix(), "name": relative.parent.name, "version": relative.name,
            "expression": "", "files": [],
        }
        for item in map(Path, files):
            if is_notice(item) or item.suffix.lower() == ".nuspec":
                saved = Path("nuget") / relative / item
                output = stage / "notices" / saved
                output.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(package_dir / item, output)
                if item.suffix.lower() == ".nuspec":
                    metadata = ET.parse(output).getroot().find("{*}metadata")
                    if metadata is not None:
                        component["name"] = metadata.findtext("{*}id") or component["name"]
                        license = metadata.find("{*}license")
                        if license is not None and license.get("type") == "expression":
                            component["expression"] = (license.text or "").strip()
                else:
                    component["files"].append(saved.as_posix())
        component["files"].sort()
        components.append(component)
    runpy.run_path(str(ROOT / "scripts/native-licences.py"))["write"](stage / "notices", components)


def palette_manifest():
    """The ZIP identity registers only the same provider as the full MSIX."""
    source = PROJECT.parent / "package/msix/AppxManifest.xml"
    for _, (prefix, uri) in ET.iterparse(source, events=["start-ns"]):
        ET.register_namespace(prefix, uri)
    uap = "{http://schemas.microsoft.com/appx/manifest/uap/windows10/10}"
    package = ET.fromstring(source.read_text(encoding="utf-8").replace("{{product}}", "Ibis"))
    identity = ET.parse(PALETTE / "app.manifest").find("{*}msix")
    package.find("{*}Identity").attrib.update(Name=identity.attrib["packageName"],
                                             Publisher=identity.attrib["publisher"], Version="1.0.0.0")
    package.find("{*}Dependencies/{*}TargetDeviceFamily").set("MinVersion", "10.0.19041.0")
    props = package.find("{*}Properties")
    props.find("{*}PublisherDisplayName").text = "Ibiscite"
    props.find("{*}Logo").text = r"Assets\PickerMark.png"
    props.remove(props.find("{*}Description"))
    props.remove(props.find("{*}FileSystemWriteVirtualization"))
    ET.SubElement(props, uap + "AllowExternalContent").text = "true"
    package.set("IgnorableNamespaces", "uap uap3 com uap10 rescap")
    apps = package.find("{*}Applications")
    app = apps.find(f"{{*}}Application[@Id='{identity.attrib['applicationId']}']")
    apps[:] = [app]
    del app.attrib["EntryPoint"]
    app.set(uap + "RuntimeBehavior", "win32App")
    app.set(uap + "TrustLevel", "mediumIL")
    for size in ("Square150x150Logo", "Square44x44Logo"):
        app.find("{*}VisualElements").set(size, r"Assets\PickerMark.png")
    caps = package.find("{*}Capabilities")
    caps.remove(caps.find("{*}Capability[@Name='unvirtualizedResources']"))
    return ET.tostring(package, encoding="utf-8", xml_declaration=True)


def build_palette_identity(scratch, stage):
    sdk = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
    makeappx = max(sdk.glob("10.*/x64/makeappx.exe"), key=lambda p: tuple(map(int, p.parents[1].name.split("."))))
    identity = scratch / "identity"
    identity.mkdir()
    (identity / "AppxManifest.xml").write_bytes(palette_manifest())
    # Sparse packages reference external files, so MakeAppx cannot validate their presence.
    subprocess.run([makeappx, "pack", "/d", identity, "/p", stage / "IbisPalette.msix", "/nv"], check=True)


def build(engine, notices, output):
    if output.suffix.lower() != ".zip":
        raise ValueError("The output file must have a .zip extension")
    if not all(path.is_file() for path in (engine, engine.with_name("ibis_native_ffi.dll"), engine.with_name("IbisOCR.exe"))):
        raise ValueError("Pass a Windows x64 ibis.exe built from this checkout, with ibis_native_ffi.dll and IbisOCR.exe beside it")
    output = output.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="ibis-winui-", dir=output.parent) as scratch:
        scratch = Path(scratch)
        stage = scratch / "publish"
        output_dir = scratch / "build"
        subprocess.run(["dotnet", "publish", str(PROJECT / "IbisPicker.csproj"), "-c", "Release", "-r", "win-x64",
                        "--self-contained", "true", "-p:Platform=x64", "-p:DebugType=None", "-p:DebugSymbols=false",
                        f"-p:OutDir={output_dir.as_posix()}/", "-o", str(stage)], check=True)
        # Bundle managed dependencies separately, sharing the picker's adjacent x64 .NET runtime.
        palette = scratch / "palette"
        subprocess.run(["dotnet", "publish", str(PALETTE), "-c", "Release", "-r", "win-x64",
                        "--self-contained", "true", "-p:PublishSingleFile=true", "-o", str(palette)], check=True)
        shutil.copyfile(palette / "IbisPalette.exe", stage / "IbisPalette.exe")
        build_palette_identity(scratch, stage)
        # The unpackaged MRT target generates this in TargetDir. It does not
        # always add the app index to dotnet publish's file list.
        shutil.copyfile(output_dir / "IbisPicker.pri", stage / "IbisPicker.pri")
        shutil.copyfile(engine, stage / "ibis.exe")
        # The picker's paste library, built by the same cargo build as the engine.
        shutil.copyfile(engine.with_name("ibis_native_ffi.dll"), stage / "ibis_native_ffi.dll")
        # The page helper beside ibis.exe draws PDF pages and reads scans.
        shutil.copyfile(engine.with_name("IbisOCR.exe"), stage / "IbisOCR.exe")
        for name in NOTICE_FILES:
            shutil.copyfile(notices / name, stage / name)
        copy_nuget_notices(stage)
        pdfium = scratch / "pdfium"
        subprocess.run([sys.executable, str(ROOT / "scripts/pdfium.py"), "win-x64",
                        "--output", str(pdfium)], check=True)
        shutil.copyfile(pdfium / "pdfium.dll", stage / "pdfium.dll")
        subprocess.run([sys.executable, str(ROOT / "scripts/native-licences.py"), "pdfium",
                        str(stage / "notices"), str(pdfium)], check=True)
        check(stage)
        archive = scratch / "picker.zip"
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=6, strict_timestamps=False) as bundle:
            for file in sorted(stage.rglob("*")):
                if file.is_file() and file.suffix.lower() != ".pdb":
                    bundle.write(file, file.relative_to(stage))
        archive.replace(output)
    with output.open("rb") as stream:
        print(f"{hashlib.file_digest(stream, 'sha256').hexdigest()}  {output.name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    pack = commands.add_parser("build", help="publish WinUI and write the zip")
    pack.add_argument("engine", type=Path, help="ibis.exe built from this checkout for Windows x64, beside ibis_native_ffi.dll")
    pack.add_argument("notices", type=Path, help="notices generated for this checkout")
    pack.add_argument("output", type=Path, help="destination zip file")
    commands.add_parser("check", help="check an extracted package").add_argument("folder", type=Path)
    unpack = commands.add_parser("verify", help="extract the zip and check its CLI and picker engine connection")
    unpack.add_argument("archive", type=Path)
    unpack.add_argument("folder", type=Path, help="new directory for the extracted package")
    unpack.add_argument("version", help="expected ibis.exe version, including the Nightly commit")
    upgrade = commands.add_parser("verify-msix-upgrade", help="compare the identities and versions of two MSIX packages")
    upgrade.add_argument("previous", type=Path, help="previous .msix package")
    upgrade.add_argument("candidate", type=Path, help="candidate .msix package")
    args = parser.parse_args()
    if args.command == "build":
        build(args.engine, args.notices, args.output)
    elif args.command == "verify":
        verify(args.archive, args.folder, args.version)
    elif args.command == "verify-msix-upgrade":
        verify_msix_upgrade(args.previous, args.candidate)
    else:
        check(args.folder)
        print("Verified the Windows x64 picker, engine, runtimes, notices and sample library.")


if __name__ == "__main__":
    main()

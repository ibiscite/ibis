"""Build, sign or verify the self-contained Windows x64 picker zip.

For releases, build --stage into a new directory, sign it, then verify --signed
on the final zip. Set IBIS_WINDOWS_PUBLISHER to the full certificate subject
as shown by Get-AuthenticodeSignature. Only sign needs the Azure credentials.
"""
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
IBIS_NATIVE = ("IbisPicker.exe", "IbisPalette.exe", "ibis.exe", "IbisOCR.exe", "ibis_native_ffi.dll")
SIGN_FILES = (*IBIS_NATIVE, "IbisPicker.dll")
NATIVE_FILES = (*IBIS_NATIVE, "pdfium.dll", "coreclr.dll", "hostfxr.dll", "hostpolicy.dll", "Microsoft.UI.Xaml.dll")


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
    runpy.run_path(str(ROOT / "scripts/build_mode.py"))["check"](folder)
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
    for name in ("LICENSE", "licenses/pdfium.txt", "combined.txt"):
        if not (folder / "notices/pdfium" / name).is_file():
            raise ValueError(f"Missing PDFium notice: {name}")
    if not (folder / "notices/native-licences.json").is_file():
        raise ValueError("Missing native licence inventory")
    if not any(f["name"] == "Microsoft.NETCore.App" for f in runtime.get("includedFrameworks", [])):
        raise ValueError("The published picker needs an external .NET runtime")


def required(name):
    value = os.environ.get(name, "").strip()
    if not value:
        raise ValueError(f"Windows signing requires {name}")
    return value


def without_azure_credentials():
    # A local shell may still have the signing credentials when building or
    # running a package. Only the signing invocation needs them.
    return {key: value for key, value in os.environ.items() if not key.upper().startswith("AZURE_")}


def signtool():
    sdk = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
    tools = sdk.glob("10.*/x64/signtool.exe")
    tool = max(tools, key=lambda p: tuple(map(int, p.parents[1].name.split("."))), default=None)
    if not tool:
        raise FileNotFoundError("Install the Windows SDK with x64 SignTool")
    return tool


def verify_signatures(folder, names=SIGN_FILES):
    # Artifact Signing rotates short-lived leaves. Check the full subject of
    # the embedded signer, in addition to Windows trust and timestamp policy.
    publisher = required("IBIS_WINDOWS_PUBLISHER")
    files = [folder.resolve() / name for name in names]
    env = without_azure_credentials()
    subprocess.run([signtool(), "verify", "/pa", "/all", "/tw", *files], check=True, env=env)
    script = """
        $ErrorActionPreference = 'Stop'
        foreach ($file in ($env:IBIS_SIGN_FILES | ConvertFrom-Json)) {
            $s = Get-AuthenticodeSignature -LiteralPath $file
            if ($s.Status -ne 'Valid' -or $s.SignatureType -ne 'Authenticode' -or
                !$s.TimeStamperCertificate -or $s.SignerCertificate.Subject -cne $env:IBIS_WINDOWS_PUBLISHER) {
                throw "Expected a timestamped signature from the configured Windows publisher on $file"
            }
        }
    """
    env.update(IBIS_SIGN_FILES=json.dumps(list(map(str, files))), IBIS_WINDOWS_PUBLISHER=publisher)
    subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script], check=True, env=env)


def sign(folder, output, dlib, installer=None):
    """Sign a fresh build stage without executing its contents."""
    if output.suffix.lower() != ".zip" or output.resolve().is_relative_to(folder.resolve()):
        raise ValueError("Choose an output zip outside the signing directory")
    for name in ("AZURE_TENANT_ID", "AZURE_CLIENT_ID", "AZURE_CLIENT_SECRET", "IBIS_WINDOWS_PUBLISHER"):
        required(name)
    metadata = {
        "Endpoint": required("IBIS_WINDOWS_SIGNING_ENDPOINT"),
        "CodeSigningAccountName": required("IBIS_WINDOWS_SIGNING_ACCOUNT"),
        "CertificateProfileName": required("IBIS_WINDOWS_SIGNING_PROFILE"),
        # Only EnvironmentCredential. Never fall back to a developer's login.
        "ExcludeCredentials": [
            "ManagedIdentityCredential", "WorkloadIdentityCredential", "SharedTokenCacheCredential",
            "VisualStudioCredential", "VisualStudioCodeCredential", "AzureCliCredential",
            "AzurePowerShellCredential", "AzureDeveloperCliCredential", "InteractiveBrowserCredential",
        ],
    }
    if not re.fullmatch(r"https://[a-z0-9]+\.codesigning\.azure\.net/?", metadata["Endpoint"]):
        raise ValueError("Expected a regional Microsoft Artifact Signing endpoint")
    if not dlib.is_file():
        raise FileNotFoundError("Pass the x64 Azure.CodeSigning.Dlib.dll from Microsoft.ArtifactSigning.Client")
    check(folder)
    with tempfile.TemporaryDirectory(prefix="ibis-sign-") as scratch:
        config = Path(scratch) / "metadata.json"
        config.write_text(json.dumps(metadata), encoding="utf-8")
        def sign_files(directory, names):
            subprocess.run([signtool(), "sign", "/fd", "SHA256", "/tr", "http://timestamp.acs.microsoft.com",
                            "/td", "SHA256", "/dlib", dlib.resolve(), "/dmdf", config,
                            *(directory.resolve() / name for name in names)], check=True, capture_output=True)
            verify_signatures(directory, names)

        sign_files(folder, SIGN_FILES)
        write_zip(folder, output)
        if installer:
            setup = output.with_suffix(".exe")
            runpy.run_path(str(ROOT / "scripts/installer.py"))["build"](installer, output, setup)
            sign_files(setup.parent, [setup.name])


def verify(archive, folder, version, signed):
    """Extract the zip and check its CLI, runtimes, notices and sample library.

    The picker itself is checked in the installed app (qualification/check-picker.py)."""
    folder = folder.resolve()
    folder.mkdir(parents=True)
    with zipfile.ZipFile(archive) as bundle:
        bundle.extractall(folder)
    check(folder)
    if signed:
        verify_signatures(folder)
    engine = folder / "ibis.exe"
    with tempfile.TemporaryDirectory(prefix="ibis-winui-verify-", ignore_cleanup_errors=True) as profile:
        (Path(profile) / ".ibis-test-profile").touch(exist_ok=False)
        environment = dict(without_azure_credentials(), IBIS_CONFIG_DIR=profile, USERPROFILE=profile,
                           HOME=profile, LOCALAPPDATA=profile, APPDATA=profile,
                           IBIS_TEST_PROFILE=os.environ.get("IBIS_TEST_PROFILE", "1"))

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


def copy_nuget_notices(stage, palette_runtime):
    # NuGet lists ordinary packages in project.assets.json. Self-contained .NET
    # runtime packs can instead come from the SDK's packs directory.
    roots, packages = [], {}
    for project in (PROJECT, PALETTE):
        assets = json.loads((project / "obj/project.assets.json").read_text(encoding="utf-8-sig"))
        roots.extend(Path(folder) for folder in assets["packageFolders"])
        packages.update({Path(p["path"]): p["files"] for p in assets["libraries"].values() if p["type"] == "package"})
    sdk = Path(shutil.which("dotnet")).resolve().parent / "packs"
    is_notice = runpy.run_path(str(ROOT / "scripts/third-party-notices.py"))["is_licence_file"]
    for config in (stage / "IbisPicker.runtimeconfig.json", palette_runtime):
        runtime = json.loads(config.read_text(encoding="utf-8-sig"))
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
    subprocess.run([makeappx, "pack", "/d", identity, "/p", stage / "IbisPalette.msix", "/nv"],
                   check=True, env=without_azure_credentials())


def build(engine, notices, output, stage_only):
    if not stage_only and output.suffix.lower() != ".zip":
        raise ValueError("The output file must have a .zip extension")
    if not all(path.is_file() for path in (engine, engine.with_name("ibis_native_ffi.dll"), engine.with_name("IbisOCR.exe"))):
        raise ValueError("Pass a Windows x64 ibis.exe built from this checkout, with ibis_native_ffi.dll and IbisOCR.exe beside it")
    output = output.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="ibis-winui-", dir=output.parent) as scratch:
        scratch = Path(scratch)
        stage = scratch / "publish"
        output_dir = scratch / "build"
        # ReadyToRun compiles the app before it ships. Without it, .NET compiles it at every start, which took 0.8 s.
        subprocess.run(["dotnet", "publish", str(PROJECT / "IbisPicker.csproj"), "-c", "Release", "-r", "win-x64",
                        "--self-contained", "true", "-p:Platform=x64", "-p:PublishReadyToRun=true",
                        "-p:DebugType=None", "-p:DebugSymbols=false",
                        f"-p:OutDir={output_dir.as_posix()}/", "-o", str(stage)],
                       check=True, env=without_azure_credentials())
        # Command Palette uses its own .NET runtime alongside the WinUI picker.
        palette = scratch / "palette"
        palette_build = scratch / "palette-build"
        subprocess.run(["dotnet", "publish", str(PALETTE), "-c", "Release", "-r", "win-x64",
                        "--self-contained", "true", "-p:PublishSingleFile=true",
                        "-p:IncludeNativeLibrariesForSelfExtract=true",
                        f"-p:OutDir={palette_build.as_posix()}/", "-o", str(palette)],
                       check=True, env=without_azure_credentials())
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
        copy_nuget_notices(stage, palette_build / "IbisPalette.runtimeconfig.json")
        subprocess.run([sys.executable, str(ROOT / "scripts/pdfium.py"), "win-x64",
                        "--output", str(stage)], check=True)
        check(stage)
        if stage_only:
            stage.rename(output)
        else:
            write_zip(stage, output)


def write_zip(stage, output):
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="ibis-zip-", dir=output.parent) as scratch:
        archive = Path(scratch) / "picker.zip"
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
    pack = commands.add_parser("build", help="publish WinUI for signing or write an unsigned development zip")
    pack.add_argument("engine", type=Path, help="ibis.exe built from this checkout for Windows x64, beside ibis_native_ffi.dll")
    pack.add_argument("notices", type=Path, help="notices generated for this checkout")
    pack.add_argument("output", type=Path, help="destination zip file or new staging directory")
    pack.add_argument("--stage", action="store_true", help="leave a directory for the sign command")
    signing = commands.add_parser("sign", help="sign and verify the staged Ibis binaries before writing a release zip",
                                  description="Set AZURE_TENANT_ID, AZURE_CLIENT_ID, AZURE_CLIENT_SECRET, "
                                  "IBIS_WINDOWS_SIGNING_ENDPOINT, IBIS_WINDOWS_SIGNING_ACCOUNT, "
                                  "IBIS_WINDOWS_SIGNING_PROFILE and IBIS_WINDOWS_PUBLISHER.")
    signing.add_argument("--installer", type=Path, help="append the signed ZIP to this setup executable and sign it")
    signing.add_argument("folder", type=Path)
    signing.add_argument("output", type=Path)
    signing.add_argument("dlib", type=Path, help="x64 Azure.CodeSigning.Dlib.dll")
    commands.add_parser("check", help="check an extracted package").add_argument("folder", type=Path)
    unpack = commands.add_parser("verify", help="extract the zip and check its CLI and picker engine connection")
    unpack.add_argument("archive", type=Path)
    unpack.add_argument("folder", type=Path, help="new directory for the extracted package")
    unpack.add_argument("version", help="expected ibis.exe version, including the Nightly commit")
    unpack.add_argument("--signed", action="store_true", help="require trusted signatures from IBIS_WINDOWS_PUBLISHER")
    upgrade = commands.add_parser("verify-msix-upgrade", help="compare the identities and versions of two MSIX packages")
    upgrade.add_argument("previous", type=Path, help="previous .msix package")
    upgrade.add_argument("candidate", type=Path, help="candidate .msix package")
    args = parser.parse_args()
    if args.command == "build":
        build(args.engine, args.notices, args.output, args.stage)
    elif args.command == "sign":
        sign(args.folder, args.output, args.dlib, args.installer)
    elif args.command == "verify":
        verify(args.archive, args.folder, args.version, args.signed)
    elif args.command == "verify-msix-upgrade":
        verify_msix_upgrade(args.previous, args.candidate)
    else:
        check(args.folder)
        print("Verified the Windows x64 picker, engine, runtimes, notices and sample library.")


if __name__ == "__main__":
    main()

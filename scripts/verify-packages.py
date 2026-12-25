#!/usr/bin/env python3
"""Open every package Preview built for one target and check what it holds.

    python3 scripts/verify-packages.py DIST TARGET NOTICES --version V
        --product NAME [--build V+SHA] [--identifier ID] [--signing-leaf SHA1]
        [--self-test] [--native-updater [--previous-build NUMBER]]

DIST holds the Mac disk image, app archive and standalone CLI archive.
Checksums, generated notices, build version, architecture and app signing
are verified before installation or publication. With --self-test, planted
damaged copies must fail verification.
"""

import argparse
import hashlib
import io
import json
import os
import platform
import plistlib
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import unicodedata
import zipfile
from pathlib import Path, PurePosixPath

from pdfium import LIBRARIES, PIN

NOTICE_FILES = ("LICENSE", "NOTICE.md", "THIRD-PARTY-NOTICES.txt")
# A notices folder that is the generator's output, not a stand-in.
MARKERS = {
    "LICENSE": b"GNU AFFERO GENERAL PUBLIC LICENSE",
    "NOTICE.md": b"# Notices",
    "THIRD-PARTY-NOTICES.txt": b"Third-party notices for Ibis",
}
# target: (download name, processor and executable format it is built for)
PLATFORMS = {
    "aarch64-apple-darwin": ("macOS-Apple-silicon", "arm64", "Mach-O"),
    "x86_64-apple-darwin": ("macOS-Intel", "x86_64", "Mach-O"),
    "x86_64-pc-windows-msvc": ("Windows", "x86_64", "PE"),
    "x86_64-unknown-linux-gnu": ("Linux", "x86_64", "ELF"),
}
CLI_NAMES = ("ibis", "ibis.exe")
NATIVE_IDENTIFIER = "com.ibiscite.ibis.native"
SPARKLE_NOTICE_SHA256 = "389a4e4e9a32f059775b13a06e25a591445ba229d2838d26dd3e7c0c45127cfe"
OPEN_ERRORS = (OSError, ValueError, EOFError, tarfile.TarError, zipfile.BadZipFile, subprocess.SubprocessError, struct.error, IndexError, UnicodeDecodeError, plistlib.InvalidFileException)


class Failure(Exception):
    pass


def expected_packages(target, names, version):
    if target not in PLATFORMS or not target.endswith("-apple-darwin"):
        raise Failure(f"no packages are known for {target}")
    name = PLATFORMS[target][0]
    required = [f"Ibis-{name}.dmg", f"Ibis-{name}.app.tar.gz", f"ibis-{name}.tar.gz"]
    if "-nightly." not in version:
        required.append("ibis-mcp-macOS.mcpb")
    sums = f"SHA256SUMS-{target}.txt"
    missing = [n for n in required + [sums] if n not in names]
    if missing:
        raise Failure("missing packages: " + ", ".join(missing))
    unexpected = sorted(set(names) - set(required) - {sums})
    if unexpected:
        raise Failure("unexpected files: " + ", ".join(unexpected))
    return required


# --- Unpacking -------------------------------------------------------------


def inside(name):
    name = name.replace("\\", "/")
    return not name.startswith("/") and ".." not in name.split("/")


def write_member(into, name, data):
    """Write one archive file inside INTO: never a link, never outside, never twice."""
    name = name.replace("\\", "/")
    while name.startswith("./"):
        name = name[2:]
    if not inside(name):
        raise Failure(f"an archive entry leaves its folder: {name}")
    target = Path(into, name)
    if target.exists():
        raise Failure(f"the archive holds {name} twice")
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(data)


def untar(data, into):
    """Regular files and folders only: a link or device is refused, never
    created (a hard link could point outside INTO)."""
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        for member in archive:
            if member.isfile():
                write_member(into, member.name, archive.extractfile(member).read())
            elif not member.isdir():
                # Ibis packages hold no links; one could make a checked file
                # differ from what people unpack.
                raise Failure(f"the archive holds a link or special file: {member.name}")
            elif not inside(member.name.replace("\\", "/")):
                raise Failure(f"an archive entry leaves its folder: {member.name}")


def untar_macos_updater(path, into, product):
    """Only the dormant native app archive may carry framework symlinks."""
    app = f"{product}.app"
    framework = f"{app}/Contents/Frameworks/Sparkle.framework/"
    with tarfile.open(path) as archive:
        entries = {}
        for member in archive.getmembers():
            member_path = PurePosixPath(member.name)
            name = member_path.as_posix()
            if (not inside(member.name) or "\\" in member.name or
                    (name != app and not name.startswith(app + "/"))):
                raise Failure(f"an updater archive entry leaves {app}: {member.name}")
            # APFS can treat composed and decomposed names as the same path.
            key = tuple(unicodedata.normalize("NFD", part).casefold() for part in member_path.parts)
            if key in entries:
                raise Failure(f"the updater archive holds {name} twice")
            if member.issym():
                link = member.linkname
                # The pinned framework uses links that descend from their parent.
                # Colons also allow Windows drive-relative paths and stream names.
                if not name.startswith(framework) or ":" in link or "\\" in link or not inside(link):
                    raise Failure(f"the updater archive holds a link outside the Sparkle framework: {name}")
            elif not (member.isfile() or member.isdir()):
                raise Failure(f"the updater archive holds a hard link or special file: {name}")
            entries[key] = member
        links = {key for key, member in entries.items() if member.issym()}
        for key, member in entries.items():
            if any(key[:depth] in links for depth in range(1, len(key))):
                raise Failure(f"the updater archive writes through a link: {member.name}")

        def updater_filter(member, destination):
            # Also check the paths as the destination filesystem resolves them.
            name = PurePosixPath(member.name)
            if any(Path(destination, *candidate.parts).is_symlink() for candidate in (name, *name.parents)):
                raise Failure(f"the updater archive writes through a link: {member.name}")
            # Older tarfile versions pass relative targets verbatim to os.symlink.
            # Windows needs native separators inside the stored link target.
            if member.issym() and os.sep != "/":
                member = member.replace(linkname=member.linkname.replace("/", os.sep))
            return tarfile.data_filter(member, destination)

        archive.extractall(into, filter=updater_filter)


def bundle_files(app):
    """Content, owner execute bits and link destinations sealed into the app."""
    result = {}
    for path in app.rglob("*"):
        name = path.relative_to(app).as_posix()
        if path.is_symlink():
            result[name] = ("link", os.readlink(path))
        elif path.is_dir():
            result[name] = ("directory",)
        elif path.is_file():
            with path.open("rb") as stream:
                result[name] = ("file", bool(path.stat().st_mode & 0o100), hashlib.file_digest(stream, "sha256").hexdigest())
        else:
            raise Failure(f"the app holds a special file: {name}")
    return result


def updater_build(version, previous):
    match = re.fullmatch(r"\d+\.\d+\.\d+-nightly\.([1-9][0-9]{13})", version)
    if not match:
        raise Failure("the native updater needs a Nightly version with its numeric build timestamp")
    build = match[1]
    if previous is not None:
        if not re.fullmatch(r"[1-9][0-9]{0,13}", previous):
            raise Failure("the previous Mac build must be a numeric bundle version")
        if int(build) <= int(previous):
            raise Failure(f"native updater build {build} is not newer than {previous}")
    return build


def unpack(path, into, mounts, updater_product=None):
    """Unpack PATH into the empty folder INTO; returns (root folder, metadata)."""
    name = path.name
    if name.endswith(".tar.gz"):
        if updater_product and name.endswith(".app.tar.gz"):
            untar_macos_updater(path, into, updater_product)
        else:
            untar(path.read_bytes(), into)
        return into, {}
    if name.endswith((".zip", ".mcpb")):
        with zipfile.ZipFile(path) as archive:
            for member in archive.infolist():
                if not member.is_dir():
                    write_member(into, member.filename, archive.read(member))
        return into, {}
    if name.endswith(".dmg"):
        if shutil.which("hdiutil") is None:
            raise Failure("hdiutil is needed to open a disk image (macOS only)")
        subprocess.run(["hdiutil", "attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint", str(into), str(path)],
                       check=True, capture_output=True)
        mounts.append(into)
        return into, {}
    raise Failure(f"no way to open {name}")


# --- What a package holds ----------------------------------------------------


def files(root):
    for dirpath, _, names in os.walk(root):
        for name in names:
            full = Path(dirpath, name)
            if full.is_file() and not full.is_symlink():
                yield full.relative_to(root).as_posix(), full


def architecture(data):
    """The processor an executable is built for, from its header."""
    try:
        return header_architecture(data)
    except struct.error:
        return "unknown"


def header_architecture(data):
    if data[:4] == b"\x7fELF":
        return {62: "x86_64", 183: "arm64"}.get(struct.unpack("<H", data[18:20])[0], "other")
    if data[:2] == b"MZ" and len(data) > 64:
        pe = struct.unpack("<I", data[60:64])[0]
        if data[pe:pe + 4] == b"PE\0\0":
            return {0x8664: "x86_64", 0xAA64: "arm64"}.get(struct.unpack("<H", data[pe + 4:pe + 6])[0], "other")
    if data[:4] == b"\xcf\xfa\xed\xfe":
        return {0x01000007: "x86_64", 0x0100000C: "arm64"}.get(struct.unpack("<I", data[4:8])[0], "other")
    return "unknown"


def executable_format(data):
    if data[:4] == b"\x7fELF":
        return "ELF"
    if data[:4] in (b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe"):
        return "Mach-O"
    if data[:2] == b"MZ":
        return "PE"
    return "unknown"


def embeds(data, build):
    """The program was built as BUILD: it holds the delimited field
    `\\nIbis-Build: BUILD\\n` that ibis_core::VERSION is read from, so a
    longer build (0.4.10, or 10.4.1-nightly.N+abc1234) never passes for a
    shorter one, wherever the linker puts it."""
    return f"\nIbis-Build: {build}\n".encode() in data


def runs_here(data):
    """Whether this computer can start an executable with this header."""
    machine = platform.machine().lower()
    host = {"amd64": "x86_64", "aarch64": "arm64"}.get(machine, machine)
    system = {b"\x7fELF": "linux", b"\xcf\xfa\xed\xfe": "darwin"}.get(data[:4], "win32" if data[:2] == b"MZ" else "")
    return architecture(data) == host and sys.platform == system


class Check:
    """One package's problems, collected so a report names them all."""

    def __init__(self, notices, options, target):
        self.notices, self.options = notices, options
        _, self.arch, self.format = PLATFORMS[target]
        self.problems = []
        self.app_files = None


    def require(self, condition, problem):
        if not condition:
            self.problems.append(problem)

    def notice_files(self, tree, kind):
        """Each notice once, byte for byte, where this package keeps it: at a
        command-line archive's top, or in the resource folder of the one app
        installed where that kind of package installs it."""
        if kind is None:
            root, where = "", "at the archive's top"
        else:
            anchor = "ibis-menu-bar.png"
            expected = f"{self.options.product}.app/Contents/Resources/"
            roots = [rel[:-len(anchor)] for rel, _ in tree if rel == expected + anchor]
            if len(roots) != 1:
                self.problems.append(f"{len(roots)} {kind}s with resources where {self.options.product} installs them, not one")
                return
            root, where = roots[0] + "notices/", "in the app's resource folder"
        placed = {rel: full for rel, full in tree}
        for name, digest in self.notices.items():
            copy = placed.get(root + name)
            if copy is None:
                self.problems.append(f"0 copies of {name} {where}")
            elif hashlib.sha256(copy.read_bytes()).hexdigest() != digest:
                self.problems.append(f"{name} differs from the generated notice")

    def executable(self, candidates, what):
        if len(candidates) != 1:
            self.problems.append(f"{len(candidates)} {what} programs, not one")
            return None
        data = candidates[0].read_bytes()
        found = architecture(data)
        kind = executable_format(data)
        self.require(kind == self.format, f"the {what} is a {kind} program, not {self.format}")
        self.require(found == self.arch, f"the {what} is built for {found}, not {self.arch}")
        self.require(embeds(data, self.options.build), f"the {what} does not embed version {self.options.build}")
        return candidates[0]

    def reports_version(self, binary, what):
        """Start a command line this computer can run and require its version."""
        if not runs_here(binary.read_bytes()):
            return  # Cross-built (Intel on Apple silicon): checked from its header only.
        # A disk image mounts read-only; its programs already carry the bit.
        if not os.access(binary, os.X_OK):
            binary.chmod(0o755)
        try:
            out = subprocess.run([str(binary), "--version"], capture_output=True, text=True, timeout=30)
        except (OSError, subprocess.SubprocessError) as error:
            self.problems.append(f"the {what} did not start: {error}")
            return
        self.require(out.returncode == 0 and self.options.build in out.stdout.split(),
                     f"the {what} did not report {self.options.build} (exit {out.returncode}: {(out.stdout + out.stderr).strip()[:120]!r})")

    def bundled_command_line(self, root, where):
        binary = self.executable([full for rel, full in files(root) if rel == where], "bundled command-line")
        if binary is not None:
            self.reports_version(binary, "bundled command line")

    def pdfium(self, libraries, notices):
        system = {"ELF": "linux", "Mach-O": "mac", "PE": "win"}[self.format]
        renderer = libraries / Path(LIBRARIES[system]).name
        if renderer.is_file():
            data = renderer.read_bytes()
            self.require(executable_format(data) == self.format and architecture(data) == self.arch,
                         f"PDFium must be a {self.arch} {self.format} library")
        else:
            self.problems.append(f"missing PDFium library: {renderer.name}")
        for name in ("LICENSE", "licenses/pdfium.txt", "combined.txt"):
            notice = notices / "pdfium" / name
            self.require(notice.is_file() and notice.stat().st_size, f"missing PDFium notice: {name}")
        inventory = notices / "native-licences.json"
        entries = json.loads(inventory.read_text(encoding="utf-8")) if inventory.is_file() else []
        pdfium = [entry for entry in entries if entry.get("id") == "pdfium"]
        self.require(len(pdfium) == 1 and pdfium[0].get("version") == PIN["build"] and
                     pdfium[0].get("files") == ["pdfium/combined.txt"], "missing pinned PDFium licence inventory")

    def command_line(self, root):
        tree = list(files(root))
        self.notice_files(tree, None)
        self.pdfium(root, root / "notices")
        binary = self.executable([full for rel, full in tree if rel in CLI_NAMES], "command-line")
        if binary is not None:
            self.reports_version(binary, "command line")

    def mac_app(self, root):
        apps = [p for p in Path(root).rglob("*.app") if (p / "Contents/Info.plist").is_file()]
        apps = [p for p in apps if not any(parent.suffix == ".app" for parent in p.relative_to(root).parents)]
        if len(apps) != 1:
            self.problems.append(f"{len(apps)} apps in the package, not one")
            return
        app, options = apps[0], self.options
        self.pdfium(app / "Contents/Frameworks", app / "Contents/Resources/notices")
        info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
        self.require(info.get("CFBundleShortVersionString") == options.version,
                     f"Info.plist says version {info.get('CFBundleShortVersionString')!r}, not {options.version}")
        if options.identifier:
            self.require(info.get("CFBundleIdentifier") == options.identifier,
                         f"Info.plist names {info.get('CFBundleIdentifier')!r}, not {options.identifier}")
        executable = info.get("CFBundleExecutable", "?")
        self.require(executable == "IbisNative", f"Info.plist names the executable {executable!r}, not 'IbisNative'")
        binary = app / "Contents/MacOS" / str(executable)
        self.executable([binary], "app")
        # Beside the app's executable, where Settings installs it from.
        self.bundled_command_line(root, (app / "Contents/MacOS/ibis").relative_to(root).as_posix())
        if shutil.which("codesign") is None:
            self.problems.append("codesign is needed to check a macOS app")
            return
        signed = subprocess.run(["codesign", "--verify", "--deep", "--strict", str(app)], capture_output=True, text=True)
        self.require(signed.returncode == 0, f"the app's signature is not valid: {signed.stderr.strip()[:200]}")
        if options.signing_leaf:
            with tempfile.TemporaryDirectory() as work:
                prefix = Path(work, "certificate")
                subprocess.run(["codesign", "-d", f"--extract-certificates={prefix}", str(app)], capture_output=True)
                leaf = Path(f"{prefix}0")
                digest = hashlib.sha1(leaf.read_bytes()).hexdigest() if leaf.is_file() else "nothing"
            self.require(digest.lower() == options.signing_leaf.lower(), f"the app is signed by {digest}, not the pinned certificate")
        if options.native_updater:
            self.native_updater(app, info, binary)

    def native_updater(self, app, info, binary):
        expected = updater_build(self.options.version, self.options.previous_build)
        found = info.get("CFBundleVersion")
        self.require(found == expected, f"Info.plist says Mac build {found!r}, not {expected}")
        if self.options.sparkle_config:
            config = plistlib.loads(Path(self.options.sparkle_config).read_bytes())
            config["SUFeedURL"] = config["SUFeedURL"].replace("arm64.xml", f"{self.arch}.xml")
            for key, value in config.items():
                self.require(info.get(key) == value, f"the app has an unexpected {key}")
            # About Ibis displays exactly two single-line notes from the signed bundle.
            notes = info.get("IbisReleaseNotes")
            self.require(isinstance(notes, list) and len(notes) == 2 and
                         all(isinstance(note, str) and note.strip() and note.splitlines() == [note] for note in notes),
                         "the app must include two non-empty single-line release notes")
        else:
            self.require("SUFeedURL" not in info and "SUPublicEDKey" not in info,
                         "the disposable native updater package must have no feed or update key")
        framework = app / "Contents/Frameworks/Sparkle.framework"
        manifest = framework / "Resources/Info.plist"
        pinned = subprocess.run(["bash", str(Path(__file__).with_name("sparkle.sh")), "version"], check=True, capture_output=True, text=True).stdout.strip()
        self.require(manifest.is_file() and plistlib.loads(manifest.read_bytes()).get("CFBundleShortVersionString") == pinned,
                     f"the app does not embed Sparkle {pinned}")
        self.require((framework / "Sparkle").is_symlink() and (framework / "Versions/Current").is_symlink(),
                     "the Sparkle framework layout lost its symlinks")
        notice = app / "Contents/Resources/notices/Sparkle-LICENSE"
        self.require(notice.is_file() and hashlib.sha256(notice.read_bytes()).hexdigest() == SPARKLE_NOTICE_SHA256,
                     "the app lacks the pinned Sparkle license notice")
        libraries = subprocess.run(["otool", "-L", str(binary)], check=True, capture_output=True, text=True).stdout
        self.require(any(line.strip().startswith("@rpath/Sparkle.framework/Versions/") for line in libraries.splitlines()),
                     "the app does not load the embedded Sparkle framework")
        commands = subprocess.run(["otool", "-l", str(binary)], check=True, capture_output=True, text=True).stdout
        self.require(any(line.strip().startswith("path @executable_path/../Frameworks (offset ")
                         for line in commands.splitlines()), "the app cannot locate its embedded frameworks")
        for relative, path in files(framework):
            with path.open("rb") as stream:
                magic = stream.read(4)
            if executable_format(magic) == "Mach-O":
                arches = subprocess.run(["lipo", "-archs", str(path)], check=True, capture_output=True, text=True).stdout.split()
                self.require(self.arch in arches, f"Sparkle {relative} has no {self.arch} slice")
        self.app_files = bundle_files(app)


def check_package(path, notices, options, target):
    check = Check(notices, options, target)
    mounts = []
    with tempfile.TemporaryDirectory() as work:
        try:
            try:
                root, _ = unpack(path, Path(work), mounts, options.product if options.native_updater else None)
            except OPEN_ERRORS as error:
                raise Failure(f"{path.name} could not be opened: {error}") from error
            name = path.name
            if name.startswith("ibis-"):
                if name.endswith(".mcpb"):
                    manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
                    server = manifest.get("server") if isinstance(manifest, dict) else None
                    check.require(isinstance(server, dict) and server.get("entry_point") == "ibis"
                                  and manifest.get("version") == options.version, "wrong MCP bundle manifest")
                check.command_line(root)
            else:
                check.notice_files(list(files(root)), "macOS app")
                check.mac_app(root)
        except OPEN_ERRORS as error:
            raise Failure(f"{path.name} could not be read: {error}") from error
        finally:
            for mount in mounts:
                subprocess.run(["hdiutil", "detach", str(mount), "-force"], capture_output=True)
    if check.problems:
        raise Failure(f"{path.name}: " + "; ".join(check.problems))
    return check.app_files


def load_notices(folder):
    notices = {}
    for name in NOTICE_FILES:
        file = Path(folder, name)
        if not file.is_file():
            raise Failure(f"the notices folder has no {name}")
        data = file.read_bytes()
        if MARKERS[name] not in data[:4096]:
            raise Failure(f"{name} in the notices folder is not the generated notice")
        notices[name] = hashlib.sha256(data).hexdigest()
    return notices


def check_sums(dist, target, packages):
    listed = {}
    for line in Path(dist, f"SHA256SUMS-{target}.txt").read_text(encoding="utf-8").splitlines():
        if line.strip():
            digest, name = line.split(maxsplit=1)
            listed[name.lstrip("*")] = digest.lower()
    if sorted(listed) != sorted(packages):
        raise Failure(f"SHA256SUMS-{target}.txt lists {sorted(listed)}, not {sorted(packages)}")
    for name in packages:
        if hashlib.sha256(Path(dist, name).read_bytes()).hexdigest() != listed[name]:
            raise Failure(f"{name} does not match its checksum")


def verify(dist, target, notices_folder, options):
    dist = Path(dist)
    notices = load_notices(notices_folder)
    packages = expected_packages(target, sorted(p.name for p in dist.iterdir()), options.version)
    check_sums(dist, target, packages)
    failures = []
    app_files = []
    for name in packages:
        try:
            bundle = check_package(dist / name, notices, options, target)
            if bundle is not None:
                app_files.append(bundle)
            print(f"ok   {name}")
        except Failure as failure:
            failures.append(str(failure))
            print(f"FAIL {failure}")
    if failures:
        raise Failure(f"{len(failures)} of {len(packages)} packages failed")
    if options.native_updater:
        if len(app_files) != 2 or app_files[0] != app_files[1]:
            raise Failure("the disk image and native update archive do not hold the same signed app")
        print(f"ok   matching Sparkle packages, Mac build {updater_build(options.version, options.previous_build)}")



def repack_without_notice(source, planted):
    """The command-line archive SOURCE again, without THIRD-PARTY-NOTICES.txt."""
    with tempfile.TemporaryDirectory() as work:
        root, _ = unpack(source, Path(work), [])
        Path(root, "THIRD-PARTY-NOTICES.txt").unlink()
        if planted.name.endswith((".zip", ".mcpb")):
            with zipfile.ZipFile(planted, "w") as archive:
                for rel, full in files(root):
                    archive.write(full, rel)
        else:
            with tarfile.open(planted, "w:gz") as archive:
                for rel, full in files(root):
                    archive.add(full, rel)


def self_test(dist, target, notices_folder, options):
    """Planted bad copies of the real packages must each be refused."""
    dist = Path(dist)
    notices = load_notices(notices_folder)
    packages = expected_packages(target, sorted(p.name for p in dist.iterdir()), options.version)
    wrong = argparse.Namespace(**{**vars(options), "version": options.version + ".9", "build": options.build + ".9"})
    passed_open = []
    with tempfile.TemporaryDirectory() as work:
        for name in packages:
            planted = Path(work, name)
            data = Path(dist, name).read_bytes()
            planted.write_bytes(data[: len(data) // 2])
            for label, path, opts in [("cut in half", planted, options), ("with a wrong version", Path(dist, name), wrong)]:
                try:
                    check_package(path, notices, opts, target)
                    passed_open.append(f"{name} {label}")
                except Failure:
                    pass
            if name.startswith("ibis-"):
                repack_without_notice(Path(dist, name), planted)
                try:
                    check_package(planted, notices, options, target)
                    passed_open.append(f"{name} without its notices")
                except Failure:
                    pass
            planted.unlink()
    if passed_open:
        raise Failure("planted bad packages passed: " + ", ".join(passed_open))
    print(f"ok   every planted bad copy of the {len(packages)} packages was refused")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("dist")
    parser.add_argument("target")
    parser.add_argument("notices")
    parser.add_argument("--version", required=True)
    parser.add_argument("--build")
    parser.add_argument("--identifier")
    parser.add_argument("--product", required=True, help='the app\'s name, "Ibis"')
    parser.add_argument("--signing-leaf")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--native-updater", action="store_true", help="verify disposable Sparkle packages without a feed")
    parser.add_argument("--sparkle-config", help="require the specified published Sparkle configuration")
    parser.add_argument("--previous-build", help="require a Mac build greater than this numeric version")
    options = parser.parse_args()
    options.build = options.build or options.version
    if (options.previous_build is not None or options.sparkle_config) and not options.native_updater:
        parser.error("--previous-build and --sparkle-config require --native-updater")
    try:
        if options.native_updater:
            if (options.target not in ("aarch64-apple-darwin", "x86_64-apple-darwin") or
                    options.product != "Ibis" or options.identifier != NATIVE_IDENTIFIER):
                raise Failure("--native-updater requires the native Mac Nightly identity and target")
            updater_build(options.version, options.previous_build)
        if options.self_test:
            self_test(options.dist, options.target, options.notices, options)
        verify(options.dist, options.target, options.notices, options)
    except Failure as failure:
        print(f"::error::verify-packages: {failure}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())

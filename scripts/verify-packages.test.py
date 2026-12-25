"""verify-packages.py against invented packages, good and planted bad ones."""

import argparse
import hashlib
import importlib.util
import io
import json
import os
import plistlib
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest import mock
import zipfile
from pathlib import Path

spec = importlib.util.spec_from_file_location("verify", Path(__file__).with_name("verify-packages.py"))
verify = importlib.util.module_from_spec(spec)
spec.loader.exec_module(verify)

NOTICES = {
    "LICENSE": b"GNU AFFERO GENERAL PUBLIC LICENSE\nsynthetic\n",
    "NOTICE.md": b"# Notices\nsynthetic\n",
    "THIRD-PARTY-NOTICES.txt": b"Third-party notices for Ibis\nRust crates (1)\n  example 1.0.0: MIT\n",
}
VERSION = "0.4.1-nightly.20261125000000"
BUILD = VERSION + "+abc1234"
PDFIUM_NOTICES = {
    "pdfium/LICENSE": b"invented distribution licence",
    "pdfium/licenses/pdfium.txt": b"invented PDFium licence",
    "pdfium/combined.txt": b"invented combined notices",
    "native-licences.json": json.dumps([{
        "id": "pdfium", "version": verify.PIN["build"], "files": ["pdfium/combined.txt"],
    }]).encode(),
}
OPTIONS = argparse.Namespace(version=VERSION, build=BUILD, identifier=None, signing_leaf=None,
                             product="Ibis", native_updater=False, sparkle_config=None, previous_build=None)


def options(**changes):
    return argparse.Namespace(**{**vars(OPTIONS), **changes})


def field(build):
    """The delimited build field ibis_core::VERSION is read from."""
    return f"\nIbis-Build: {build}\n".encode()


def elf(build=BUILD, machine=62):
    return b"\x7fELF" + b"\0" * 14 + struct.pack("<H", machine) + b"\0" * 44 + field(build)


def pe(build=BUILD, machine=0x8664):
    head = b"MZ" + b"\0" * 58 + struct.pack("<I", 64)
    return head + b"PE\0\0" + struct.pack("<H", machine) + b"\0" * 18 + field(build)


def tar_bytes(files):
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            info.mode = 0o755
            archive.addfile(info, io.BytesIO(data))
    return buffer.getvalue()


def cli_tar(build=BUILD, notices=NOTICES):
    return tar_bytes({**notices, **renderer("libpdfium.so", elf()), "ibis": elf(build)})


def renderer(name, data):
    return {name: data, **{f"notices/{file}": text for file, text in PDFIUM_NOTICES.items()}}


class Packages(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp(prefix="ibis-verify-"))
        self.addCleanup(shutil.rmtree, self.dir, True)
        self.notices = self.dir / "notices"
        self.notices.mkdir()
        for name, data in NOTICES.items():
            (self.notices / name).write_bytes(data)
        self.digests = verify.load_notices(self.notices)
        # Invented programs never start; the real ones do in Preview.
        original = self.native_runs_here = verify.runs_here
        verify.runs_here = lambda data: False
        self.addCleanup(setattr, verify, "runs_here", original)

    def write(self, name, data):
        path = self.dir / name
        path.write_bytes(data)
        return path

    def check(self, path, target="x86_64-unknown-linux-gnu", opts=OPTIONS):
        verify.check_package(path, self.digests, opts, target)

    def assertFails(self, path, pattern, target="x86_64-unknown-linux-gnu", opts=OPTIONS):
        with self.assertRaisesRegex(verify.Failure, pattern):
            self.check(path, target, opts)

    def test_command_line_archives_carry_notices_and_the_built_program(self):
        self.check(self.write("ibis-Linux.tar.gz", cli_tar()))
        buffer = io.BytesIO()
        with zipfile.ZipFile(buffer, "w") as archive:
            for name, data in {**NOTICES, **renderer("pdfium.dll", pe()), "ibis.exe": pe()}.items():
                archive.writestr(name, data)
        self.check(self.write("ibis-Windows.zip", buffer.getvalue()), "x86_64-pc-windows-msvc")
        nested = tar_bytes({f"cli/{n}": d for n, d in NOTICES.items()} | {"ibis": elf()})
        self.assertFails(self.write("ibis-Linux.tar.gz", nested), "0 copies of LICENSE")
        self.assertFails(self.write("ibis-Linux.tar.gz", cli_tar(build="0.4.0")), "does not embed version")
        self.assertFails(self.write("ibis-Linux.tar.gz", tar_bytes({**NOTICES, "ibis": elf(machine=183)})), "built for arm64, not x86_64")

    def test_cli_requires_the_pinned_renderer_and_its_notices(self):
        files = {**NOTICES, **renderer("libpdfium.so", elf()), "ibis": elf()}
        for name, problem in [("libpdfium.so", "missing PDFium library"),
                              ("notices/pdfium/licenses/pdfium.txt", "missing PDFium notice"),
                              ("notices/native-licences.json", "missing pinned PDFium licence inventory")]:
            with self.subTest(name=name):
                self.assertFails(self.write("ibis-Linux.tar.gz", tar_bytes({k: v for k, v in files.items() if k != name})), problem)
        files["libpdfium.so"] = elf(machine=183)
        self.assertFails(self.write("ibis-Linux.tar.gz", tar_bytes(files)), "PDFium must be a x86_64 ELF library")

    def test_notices_outside_their_place_do_not_count(self):
        # The command line's belong at the archive's top, not in a folder.
        self.assertFails(self.write("ibis-Linux.tar.gz", tar_bytes({f"notices/{n}": d for n, d in NOTICES.items()} | {"ibis": elf()})),
                         "0 copies of LICENSE at the archive's top")
        prefix = "Ibis.app/Contents/Resources/"
        notice = {f"{prefix}elsewhere/{name}": data for name, data in NOTICES.items()}
        archive = self.write("Ibis-macOS-Apple-silicon.app.tar.gz",
                             tar_bytes({prefix + "ibis-menu-bar.png": b"fixture", **notice}))
        self.assertFails(archive, "0 copies of LICENSE in the app's resource folder", "aarch64-apple-darwin")

    def test_a_missing_changed_or_doubled_notice_fails(self):
        missing = {k: v for k, v in NOTICES.items() if k != "THIRD-PARTY-NOTICES.txt"}
        self.assertFails(self.write("ibis-Linux.tar.gz", cli_tar(notices=missing)), "0 copies of THIRD-PARTY-NOTICES.txt")
        changed = {**NOTICES, "THIRD-PARTY-NOTICES.txt": b"Third-party notices for Ibis\nstale\n"}
        self.assertFails(self.write("ibis-Linux.tar.gz", cli_tar(notices=changed)), "THIRD-PARTY-NOTICES.txt differs")
        # A stale copy written first cannot hide behind a good one.
        buffer = io.BytesIO()
        with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
            for name, data in [("LICENSE", b"stale licence"), *NOTICES.items(), ("ibis", elf())]:
                info = tarfile.TarInfo(name)
                info.size = len(data)
                archive.addfile(info, io.BytesIO(data))
        self.assertFails(self.write("ibis-Linux.tar.gz", buffer.getvalue()), "holds LICENSE twice")

    def test_links_are_never_created_and_nothing_is_written_outside(self):
        outside = self.dir / "outside.txt"
        outside.write_bytes(b"untouched")
        buffer = io.BytesIO()
        with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
            link = tarfile.TarInfo("alias")
            link.type, link.linkname = tarfile.LNKTYPE, str(outside)
            archive.addfile(link)
            for name, data in [("alias", b"BAD"), *NOTICES.items(), ("ibis", elf())]:
                info = tarfile.TarInfo(name)
                info.size = len(data)
                archive.addfile(info, io.BytesIO(data))
        self.assertFails(self.write("ibis-Linux.tar.gz", buffer.getvalue()), "holds a link")
        self.assertEqual(outside.read_bytes(), b"untouched")
        # A link after the checked program would replace it for whoever unpacks the archive.
        buffer = io.BytesIO()
        with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
            for name, data in [*NOTICES.items(), ("ibis", elf())]:
                info = tarfile.TarInfo(name)
                info.size = len(data)
                archive.addfile(info, io.BytesIO(data))
            link = tarfile.TarInfo("ibis")
            link.type, link.linkname = tarfile.SYMTYPE, "NOTICE.md"
            archive.addfile(link)
        self.assertFails(self.write("ibis-Linux.tar.gz", buffer.getvalue()), "holds a link")

    def test_a_program_of_another_system_or_a_longer_version_fails(self):
        # A Linux program as the Intel macOS command line.
        self.assertFails(self.write("ibis-macOS-Intel.tar.gz", cli_tar()), "is a ELF program, not Mach-O", "x86_64-apple-darwin")
        # The build is read from its one delimited field, wherever it sits.
        self.assertTrue(verify.embeds(b"fe200f1b2394\nIbis-Build: 0.4.1\nZotero", "0.4.1"))
        self.assertFalse(verify.embeds(b"\nIbis-Build: 0.4.10\n and 0.4.1 elsewhere", "0.4.1"))
        self.assertTrue(verify.embeds(b"1b2394\nIbis-Build: 0.4.1-nightly.1+abc1234\n", "0.4.1-nightly.1+abc1234"))
        self.assertFalse(verify.embeds(b"\nIbis-Build: 0.4.1-nightly.1+abc9999\n", "0.4.1-nightly.1+abc1234"))
        self.assertFalse(verify.embeds(b"\nIbis-Build: 10.4.1-nightly.1+abc1234\n", "0.4.1-nightly.1+abc1234"))
        self.assertFalse(verify.embeds(b"x0.4.1-nightly.1+abc1234", "0.4.1-nightly.1+abc1234"))

    def test_a_damaged_escaping_or_unknown_package_fails(self):
        self.assertFails(self.write("ibis-Linux.tar.gz", b"\x1f\x8b broken"), "could not be opened")
        self.assertFails(self.write("ibis-Linux.tar.gz", tar_bytes({"../escape": b"x"})), "leaves its folder")
        self.assertFails(self.write("Ibis-Linux.snap", b""), "no way to open")

    def test_the_generated_notices_folder_is_required(self):
        (self.notices / "LICENSE").write_bytes(b"placeholder")
        with self.assertRaisesRegex(verify.Failure, "LICENSE in the notices folder is not the generated notice"):
            verify.load_notices(self.notices)
        (self.notices / "LICENSE").unlink()
        with self.assertRaisesRegex(verify.Failure, "has no LICENSE"):
            verify.load_notices(self.notices)

    def test_each_target_needs_its_packages_and_nothing_else(self):
        target = "aarch64-apple-darwin"
        packages = ["Ibis-macOS-Apple-silicon.dmg", "Ibis-macOS-Apple-silicon.app.tar.gz", "ibis-macOS-Apple-silicon.tar.gz"]
        names = packages + [f"SHA256SUMS-{target}.txt"]
        self.assertEqual(verify.expected_packages(target, names, VERSION), packages)
        with self.assertRaisesRegex(verify.Failure, "missing packages: Ibis-macOS-Apple-silicon.dmg"):
            verify.expected_packages(target, names[1:], VERSION)
        with self.assertRaisesRegex(verify.Failure, "unexpected files: extra.zip"):
            verify.expected_packages(target, names + ["extra.zip"], VERSION)

    def test_stable_mac_bundle_is_checked_with_the_archives(self):
        target = "aarch64-apple-darwin"
        name = "ibis-mcp-macOS.mcpb"
        names = ["Ibis-macOS-Apple-silicon.dmg", "Ibis-macOS-Apple-silicon.app.tar.gz",
                 "ibis-macOS-Apple-silicon.tar.gz", f"SHA256SUMS-{target}.txt", name]
        self.assertIn(name, verify.expected_packages(target, names, "1.2.3"))
        opts = options(version="1.2.3", build="1.2.3")
        binary = b"\xcf\xfa\xed\xfe" + struct.pack("<I", 0x0100000C) + field(opts.build)
        path = self.dir / name
        for version in (opts.version, "1.2.2"):
            manifest = {"version": version, "server": {"entry_point": "ibis"}}
            with zipfile.ZipFile(path, "w") as archive:
                for file, data in {**NOTICES, **renderer("libpdfium.dylib", binary), "ibis": binary,
                                   "manifest.json": json.dumps(manifest)}.items():
                    archive.writestr(file, data)
            if version == opts.version:
                self.check(path, target, opts)
            else:
                self.assertFails(path, "manifest", target, opts)

    def test_checksums_must_list_exactly_the_packages(self):
        dist = self.dir / "dist"
        dist.mkdir()
        (dist / "ibis-Linux.tar.gz").write_bytes(cli_tar())
        digest = hashlib.sha256((dist / "ibis-Linux.tar.gz").read_bytes()).hexdigest()
        sums = dist / "SHA256SUMS-x86_64-unknown-linux-gnu.txt"
        sums.write_text(f"{digest}  ibis-Linux.tar.gz\n")
        verify.check_sums(dist, "x86_64-unknown-linux-gnu", ["ibis-Linux.tar.gz"])
        sums.write_text(f"{'0' * 64}  ibis-Linux.tar.gz\n")
        with self.assertRaisesRegex(verify.Failure, "does not match its checksum"):
            verify.check_sums(dist, "x86_64-unknown-linux-gnu", ["ibis-Linux.tar.gz"])
        sums.write_text(f"{digest}  ibis-Linux.tar.gz\n{digest}  extra.bin\n")
        with self.assertRaisesRegex(verify.Failure, "lists"):
            verify.check_sums(dist, "x86_64-unknown-linux-gnu", ["ibis-Linux.tar.gz"])

    @unittest.skipUnless(sys.platform != "win32" and shutil.which("shasum"), "needs the package collection tools")
    def test_collected_mac_packages_have_exact_checksums(self):
        target = "aarch64-apple-darwin"
        bundle = self.dir / "target" / target / "release/bundle"
        (bundle / "dmg").mkdir(parents=True)
        (bundle / "dmg/Ibis.dmg").write_bytes(b"invented disk image")
        (bundle / "macos/Ibis.app").mkdir(parents=True)
        cli = self.dir / "target" / target / "release/ibis"
        cli.write_bytes(b"invented CLI")
        scripts = self.dir / "scripts"
        scripts.mkdir()
        for name in ("dev.sh", "package.sh", "pdfium.py", "native-licences.py", "build_mode.py"):
            shutil.copyfile(Path(__file__).with_name(name), scripts / name)
        upstream = tar_bytes({
            "VERSION": b"BUILD=1234\n", "args.gn": b"pdf_enable_v8 = false\npdf_enable_xfa = false\n",
            "lib/libpdfium.dylib": b"invented library", "LICENSE": b"invented distribution licence",
            "licenses/pdfium.txt": b"invented PDFium licence", "licenses/other.txt": b"other invented licence \xe9",
        })
        digest = hashlib.sha256(upstream).hexdigest()
        (scripts / "pdfium.json").write_text(json.dumps({"build": "1234", "sha256": {"mac-arm64": digest}}), encoding="utf-8")
        cache = self.dir / ".local/pdfium-archives"
        cache.mkdir(parents=True)
        (cache / f"1234-mac-arm64-{digest}.tgz").write_bytes(upstream)
        codesign = self.dir / "codesign"
        codesign.write_text('#!/bin/sh\ntest -s "$4"\n', encoding="utf-8")
        codesign.chmod(0o755)
        (scripts / "native-macos.sh").write_text('test "$1" = package && test "$2" = aarch64-apple-darwin\n')
        for name, command in {"uname": "echo Darwin", "cargo": "exit 0"}.items():
            tool = self.dir / name
            tool.write_text(f"#!/bin/sh\n{command}\n")
            tool.chmod(0o755)
        env = {**os.environ, "IBIS_RELEASE_VERSION": VERSION, "IBIS_RELEASE_CHANNEL": "nightly",
               "IBIS_BUILD_COMMIT": "abc1234", "IBIS_MACOS_TARGET": target, "PYTHON": sys.executable,
               "PATH": str(self.dir) + os.pathsep + os.environ["PATH"]}
        named = ("IBIS_BUNDLE_VERSION", "IBIS_RELEASE_RUN", "IBIS_PACKAGER", "IBIS_TEST_PACKAGE")
        env = {name: value for name, value in env.items() if name not in named}
        official, test = (b"invented CLI ibis-build:" + mode for mode in (b"official", b"test"))

        def package(program, **who):
            cli.write_bytes(program)
            return subprocess.run(["bash", "scripts/dev.sh", "package", str(self.notices), "dist"], cwd=self.dir,
                                  env={**env, **who}, capture_output=True, text=True)

        # Nobody ships a build that refuses the person's own library, or tries out one that opens it.
        self.assertIn("Say who this package is for", package(official).stderr)
        self.assertIn("Say who this package is for", package(official, IBIS_BUNDLE_VERSION="20991231000001").stderr)
        self.assertIn("14-digit stamp", package(official, IBIS_BUNDLE_VERSION="nightly").stderr)
        for program, who in ((test, {"IBIS_RELEASE_RUN": "1"}), (test, {"IBIS_PACKAGER": "pacman"}),
                             (official, {"IBIS_TEST_PACKAGE": "1"}), (b"invented CLI", {"IBIS_PACKAGER": "pacman"})):
            self.assertIn("don't agree on who may use them", package(program, **who).stderr)
        made = package(official, IBIS_BUNDLE_VERSION="20261211120000", IBIS_RELEASE_RUN="1")
        self.assertEqual(made.returncode, 0, made.stderr)
        dist = self.dir / "dist"
        packages = verify.expected_packages(target, [p.name for p in dist.iterdir()], VERSION)
        verify.check_sums(dist, target, packages)
        with tarfile.open(dist / "ibis-macOS-Apple-silicon.tar.gz") as output:
            self.assertEqual(output.extractfile("libpdfium.dylib").read(), b"invented library")
            self.assertIn("other invented licence é", output.extractfile("notices/pdfium/combined.txt").read().decode())
            self.assertEqual(output.extractfile("notices/pdfium/licenses/other.txt").read(), b"other invented licence \xe9")

    @unittest.skipIf(sys.platform == "win32", "only the Mac installs an app this way")
    def test_a_mac_build_that_is_tried_out_leaves_the_persons_own_ibis(self):
        program = self.dir / "Applications/Ibis.app/Contents/MacOS/IbisNative"
        program.parent.mkdir(parents=True)
        root = Path(__file__).resolve().parents[1]
        env = {name: value for name, value in os.environ.items() if name != "IBIS_OWN_LIBRARY"}

        def shell(command, **asked):
            return subprocess.run(["bash", "-euc", f"source scripts/macos-install.sh; app=/nowhere; {command}"], cwd=root,
                                  env={**env, "IBIS_INSTALLED_APP": str(self.dir / "Applications/Ibis.app"), **asked},
                                  capture_output=True, text=True)

        # A release, and an older Ibis that says nothing about itself, are the person's own.
        for own in (b"ibis-build:official", b"older Ibis"):
            program.write_bytes(own)
            self.assertEqual(shell("keeps_own_app").returncode, 0)
            refused = shell("install_app")
            self.assertEqual(refused.returncode, 1)
            self.assertIn("does not replace it", refused.stderr)
            self.assertEqual([p.name for p in (self.dir / "Applications").iterdir()], ["Ibis.app"])
            self.assertEqual(program.read_bytes(), own)
            self.assertNotEqual(shell("keeps_own_app", IBIS_OWN_LIBRARY="1").returncode, 0)
        program.write_bytes(b"ibis-build:test")
        self.assertNotEqual(shell("keeps_own_app").returncode, 0)

    def test_executable_headers_name_their_processor(self):
        self.assertEqual(verify.architecture(elf()), "x86_64")
        self.assertEqual(verify.architecture(pe(machine=0xAA64)), "arm64")
        self.assertEqual(verify.architecture(b"\xcf\xfa\xed\xfe" + struct.pack("<I", 0x0100000C)), "arm64")
        self.assertEqual(verify.architecture(b"\x7fELF"), "unknown")

    @unittest.skipUnless(sys.platform == "darwin" and shutil.which("cc"), "disk images and signatures need macOS")
    def test_a_disk_image_holds_a_signed_app_of_this_version(self):
        source = self.dir / "image"
        app = source / "Ibis.app/Contents"
        (app / "MacOS").mkdir(parents=True)
        (app / "Resources/notices").mkdir(parents=True)
        (app / "Resources/ibis-menu-bar.png").touch()
        for name, data in NOTICES.items():
            (app / "Resources/notices" / name).write_bytes(data)
        for name, data in PDFIUM_NOTICES.items():
            notice = app / "Resources/notices" / name
            notice.parent.mkdir(parents=True, exist_ok=True)
            notice.write_bytes(data)
        (app / "Frameworks").mkdir()
        program = self.dir / "main.c"
        program.write_text(f'#include <stdio.h>\nconst char *version = "\\nIbis-Build: {BUILD}\\n";\n'
                           f'int main(void) {{ puts("ibis {BUILD}"); return version[0] == 0; }}\n')
        subprocess.run(["cc", "-arch", "arm64", "-o", str(app / "MacOS/IbisNative"), str(program)], check=True)
        subprocess.run(["cc", "-arch", "arm64", "-dynamiclib", "-o", str(app / "Frameworks/libpdfium.dylib"), str(program)], check=True)
        shutil.copy(app / "MacOS/IbisNative", app / "MacOS/ibis")
        info = {"CFBundleShortVersionString": VERSION, "CFBundleIdentifier": "com.example.invented",
                "CFBundleExecutable": "IbisNative", "CFBundlePackageType": "APPL"}
        (app / "Info.plist").write_bytes(plistlib.dumps(info))
        subprocess.run(["codesign", "-s", "-", str(app.parent)], check=True, capture_output=True)
        image = self.dir / "Ibis-macOS-Apple-silicon.dmg"
        subprocess.run(["hdiutil", "create", "-quiet", "-fs", "HFS+", "-srcfolder", str(source), "-format", "UDZO", str(image)], check=True)
        # One image (each takes seconds), checked three ways. The command line
        # runs from the read-only mount, as on the Apple silicon runner.
        target = "aarch64-apple-darwin"
        verify.runs_here = self.native_runs_here
        self.check(image, target, options(identifier="com.example.invented"))
        self.assertFails(image, "names 'com.example.invented', not com.example.other", target, options(identifier="com.example.other"))
        self.assertFails(image, "signed by .*, not the pinned certificate", target, options(signing_leaf="0" * 40))
        # A stale command line beside a current app fails the whole package.
        program.write_text('const char *version = "\\nIbis-Build: 0.4.0\\n";\nint main(void) { return version[0] == 0; }\n')
        subprocess.run(["cc", "-arch", "arm64", "-o", str(app / "MacOS/ibis"), str(program)], check=True)
        subprocess.run(["codesign", "-f", "-s", "-", str(app.parent)], check=True, capture_output=True)
        stale = self.dir / "stale" / image.name
        stale.parent.mkdir()
        subprocess.run(["hdiutil", "create", "-quiet", "-fs", "HFS+", "-srcfolder", str(source), "-format", "UDZO", str(stale)], check=True)
        self.assertFails(stale, "bundled command-line does not embed", target, options(identifier="com.example.invented"))


class NativeUpdaterTest(unittest.TestCase):
    app = "Ibis.app"
    framework = app + "/Contents/Frameworks/Sparkle.framework"

    def require_symlinks(self, root):
        with tempfile.TemporaryDirectory(dir=root) as work:
            probe = Path(work)
            (probe / "file").touch()
            (probe / "directory").mkdir()
            file_link = probe / "file-link"
            directory_link = probe / "directory-link"
            try:
                file_link.symlink_to("file")
                directory_link.symlink_to("directory", target_is_directory=True)
            except (OSError, NotImplementedError) as error:
                # ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED, ERROR_PRIVILEGE_NOT_HELD.
                if sys.platform == "win32" and (
                    isinstance(error, (PermissionError, NotImplementedError))
                    or getattr(error, "winerror", None) in (1, 50, 1314)
                ):
                    self.skipTest("Windows symlink creation is unavailable on this temporary volume")
                raise
            finally:
                directory_link.unlink(missing_ok=True)
                file_link.unlink(missing_ok=True)

    def archive(self, root, target, link="Versions/Current/Sparkle", extra=None, current="Current"):
        with tarfile.open(target, "w:gz") as archive:
            payload = root / "Sparkle"
            payload.write_bytes(b"fixture")
            archive.add(payload, arcname=self.framework + "/Versions/B/Sparkle")
            for name, dest in [(self.framework + "/Sparkle", link),
                               (f"{self.framework}/Versions/{current}", "B")]:
                info = tarfile.TarInfo(name)
                info.type = tarfile.SYMTYPE
                info.linkname = dest
                archive.addfile(info)
            if extra is not None:
                archive.add(payload, arcname=extra)

    def test_normal_archive_refuses_framework_links(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            archive = root / "Ibis-macOS-Apple-silicon.app.tar.gz"
            self.archive(root, archive)
            normal = root / "normal"
            normal.mkdir()
            with self.assertRaisesRegex(verify.Failure, "link or special file"):
                verify.unpack(archive, normal, [])

    def test_opt_in_native_archive_preserves_framework_links(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            self.require_symlinks(root)
            archive = root / "Ibis-macOS-Apple-silicon.app.tar.gz"
            self.archive(root, archive)
            opt_in = root / "opt-in"
            opt_in.mkdir()
            verify.unpack(archive, opt_in, [], "Ibis")
            embedded = opt_in / self.framework
            self.assertTrue((embedded / "Sparkle").is_symlink())
            self.assertEqual((embedded / "Sparkle").read_bytes(), b"fixture")

    def test_native_archive_refuses_escaping_links_and_writes_through_links(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            archive = root / "Ibis-macOS-Apple-silicon.app.tar.gz"
            for link in ("../../../../elsewhere", "Versions/Current/../B/Sparkle"):
                with self.subTest(link=link):
                    self.archive(root, archive, link)
                    with self.assertRaisesRegex(verify.Failure, "outside the Sparkle framework"):
                        verify.untar_macos_updater(archive, root, "Ibis")
            self.archive(root, archive, extra=self.framework + "/Versions/Current/extra")
            with self.assertRaisesRegex(verify.Failure, "writes through a link"):
                verify.untar_macos_updater(archive, root, "Ibis")

    def test_native_archive_refuses_drive_qualified_link_targets(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            archive = root / "Ibis-macOS-Apple-silicon.app.tar.gz"
            for link in ("C:Versions/Current/Sparkle", "C:/Versions/Current/Sparkle",
                         "Versions/B/Sparkle:stream"):
                with self.subTest(link=link), mock.patch.object(tarfile.TarFile, "extractall") as extract:
                    self.archive(root, archive, link)
                    with self.assertRaisesRegex(verify.Failure, "outside the Sparkle framework"):
                        verify.untar_macos_updater(archive, root, "Ibis")
                    extract.assert_not_called()

    def test_native_archive_refuses_canonically_equivalent_link_paths(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            archive = root / "Ibis-macOS-Apple-silicon.app.tar.gz"
            alias = self.framework + "/Versions/\u00e9"
            for extra, error in [(alias + "/extra", "writes through a link"), (alias, "holds .* twice")]:
                with self.subTest(extra=extra), mock.patch.object(tarfile.TarFile, "extractall") as extract:
                    self.archive(root, archive, extra=extra, current="e\u0301")
                    with self.assertRaisesRegex(verify.Failure, error):
                        verify.untar_macos_updater(archive, root, "Ibis")
                    extract.assert_not_called()

    def test_native_archive_refuses_a_symlink_parent_on_disk(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            self.require_symlinks(root)
            archive = root / "Ibis-macOS-Apple-silicon.app.tar.gz"
            destination = root / "unpacked"
            real_directory = destination / self.app / "Real"
            real_directory.mkdir(parents=True)
            (real_directory.parent / "Alias").symlink_to("Real", target_is_directory=True)
            self.archive(root, archive, extra=f"{self.app}/Alias/extra")
            with self.assertRaisesRegex(verify.Failure, "writes through a link"):
                verify.untar_macos_updater(archive, destination, "Ibis")
            self.assertFalse((real_directory / "extra").exists())

    def test_build_timestamp_rejects_equal_and_backward_versions(self):
        self.assertEqual(verify.updater_build(VERSION, "20261124235959"), "20261125000000")
        for previous in ["20261125000000", "20261125000001"]:
            with self.subTest(previous=previous), self.assertRaisesRegex(verify.Failure, "is not newer"):
                verify.updater_build(VERSION, previous)

    def test_published_updater_requires_two_single_line_release_notes(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            config = {"SUFeedURL": "https://example.test/appcast-arm64.xml"}
            path = root / "Sparkle.plist"
            path.write_bytes(plistlib.dumps(config))
            opts = options(native_updater=True, sparkle_config=path)
            info = {**config, "CFBundleVersion": verify.updater_build(VERSION, None)}
            notes = ["The picker restores a saved shortcut.", "Library access is easier to find."]
            error = "the app must include two non-empty single-line release notes"
            invalid = ({}, {"IbisReleaseNotes": notes[0]}, {"IbisReleaseNotes": notes[:1]},
                       {"IbisReleaseNotes": [notes[0], ""]}, {"IbisReleaseNotes": [notes[0], " \t"]},
                       {"IbisReleaseNotes": [notes[0], "one\ntwo"]}, {"IbisReleaseNotes": notes + ["A third note."]})
            with mock.patch.object(verify.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, stdout="")):
                for fields in invalid:
                    with self.subTest(fields=fields):
                        check = verify.Check({}, opts, "aarch64-apple-darwin")
                        check.native_updater(root / self.app, {**info, **fields}, root / "IbisNative")
                        self.assertIn(error, check.problems)
                check = verify.Check({}, opts, "aarch64-apple-darwin")
                check.native_updater(root / self.app, {**info, "IbisReleaseNotes": notes}, root / "IbisNative")
                self.assertNotIn(error, check.problems)

    def test_signed_bundles_must_match_after_individual_package_checks(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            target = "aarch64-apple-darwin"
            names = ["Ibis-macOS-Apple-silicon.dmg", "Ibis-macOS-Apple-silicon.app.tar.gz",
                     "ibis-macOS-Apple-silicon.tar.gz"]
            digests = []
            for name in names:
                (root / name).write_text(name, encoding="utf-8")
                digests.append(f"{hashlib.sha256(name.encode()).hexdigest()}  {name}\n")
            (root / f"SHA256SUMS-{target}.txt").write_text("".join(digests), encoding="utf-8")
            left = {"Contents/Info.plist": ("file", False, "one")}
            right = {"Contents/Info.plist": ("file", False, "two")}
            with (mock.patch.object(verify, "load_notices", return_value={}),
                  mock.patch.object(verify, "check_package", side_effect=[left, right, None])):
                with self.assertRaisesRegex(verify.Failure, "do not hold the same signed app"):
                    verify.verify(root, target, root, options(native_updater=True))


if __name__ == "__main__":
    unittest.main()

"""The Windows zip checker accepts a complete x64 package and refuses the rest.

The real build and launch run on Windows (native/windows/package/README.md);
these cases cover the checks with an invented package on any system.
"""

import importlib.util
import json
import shutil
import struct
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("windows_package", ROOT / "native/windows/package/package.py")
package = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package)

VERSION = "0.3.14-nightly.20261203230728+0d50ba8"


def portable_executable(machine=b"\x64\x86"):
    return b"MZ" + bytes(58) + struct.pack("<I", 64) + b"PE\0\0" + machine


def invented_package(folder):
    for name in package.NATIVE_FILES:
        (folder / name).write_bytes(portable_executable())
    (folder / "IbisPicker.pri").write_bytes(b"mrm_pri3")
    for name in ("IbisPicker.dll", "System.Private.CoreLib.dll", "IbisPicker.deps.json", *package.NOTICE_FILES):
        (folder / name).write_text("invented", encoding="utf-8")
    shutil.copyfile(ROOT / "fixtures/website/sample.bib", folder / "sample.bib")
    runtime = {"runtimeOptions": {"includedFrameworks": [{"name": "Microsoft.NETCore.App", "version": "8.0.0"}]}}
    (folder / "IbisPicker.runtimeconfig.json").write_text(json.dumps(runtime), encoding="utf-8")
    nuspec = folder / "notices/nuget/microsoft.windowsappsdk/1.8.0/microsoft.windowsappsdk.nuspec"
    nuspec.parent.mkdir(parents=True)
    nuspec.write_text("<package/>", encoding="utf-8")


class WindowsPackageTest(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.folder)
        invented_package(self.folder)

    def test_a_complete_package_passes(self):
        package.check(self.folder)

    def test_an_arm64_engine_is_refused(self):
        (self.folder / "ibis.exe").write_bytes(portable_executable(b"\x64\xaa"))
        with self.assertRaisesRegex(ValueError, "ibis.exe"):
            package.check(self.folder)

    def test_another_library_is_refused(self):
        (self.folder / "sample.bib").write_text("@book{other, title={Other}}", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "invented sample"):
            package.check(self.folder)

    def zip_and_verify(self, version_line, citation="(Vale, 2024)\n"):
        archive = self.folder.with_suffix(".zip")
        self.addCleanup(archive.unlink, missing_ok=True)
        with zipfile.ZipFile(archive, "w") as bundle:
            for file in self.folder.rglob("*"):
                if file.is_file():
                    bundle.write(file, file.relative_to(self.folder))

        def run(command, **_):
            output = version_line if command[1] == "--version" else citation
            return subprocess.CompletedProcess(command, 0, stdout=output)

        with mock.patch.object(package.subprocess, "run", side_effect=run):
            package.verify(archive, VERSION)

    def test_verify_runs_the_matching_engine(self):
        self.zip_and_verify(f"ibis {VERSION}\n")

    def test_verify_refuses_another_build(self):
        with self.assertRaisesRegex(ValueError, "expected"):
            self.zip_and_verify("ibis 0.3.13\n")

    def test_verify_refuses_a_wrong_citation(self):
        with self.assertRaisesRegex(ValueError, "cited"):
            self.zip_and_verify(f"ibis {VERSION}\n", citation="(Fen, 2023)\n")


if __name__ == "__main__":
    unittest.main()

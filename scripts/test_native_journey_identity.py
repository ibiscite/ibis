"""The installed journey owns the chord it presses and names the package it tested."""
import importlib.util
import json
from pathlib import Path
import plistlib
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
spec = importlib.util.spec_from_file_location("smoke_native", HERE / "smoke-native.py")
smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(smoke)
import native_evidence  # noqa: E402


class InstalledIdentity(unittest.TestCase):
    def bundle(self, folder, version):
        contents = Path(folder) / "Ibis Nightly.app/Contents"
        (contents / "MacOS").mkdir(parents=True)
        with (contents / "Info.plist").open("wb") as info:
            plistlib.dump({"CFBundleExecutable": "IbisNative", "CFBundleShortVersionString": version}, info)
        executable = contents / "MacOS/IbisNative"
        executable.write_bytes(b"invented executable")
        return executable

    def test_an_installed_package_names_its_attested_commit_and_its_own_version(self):
        revision = "0123456789abcdef0123456789abcdef01234567"
        with tempfile.TemporaryDirectory() as folder:
            app = self.bundle(folder, "0.3.14-nightly.20261130103610")
            build = native_evidence.collect_metadata(app, {}, revision)["build"]
        self.assertEqual(build["revision"], revision)
        self.assertIsNone(build["dirty_patch_sha256"])
        self.assertEqual(build["app_version"], "0.3.14-nightly.20261130103610")

    def test_an_unreadable_bundle_version_is_absent_not_the_checkouts(self):
        with tempfile.TemporaryDirectory() as folder:
            app = self.bundle(folder, "not a version")
            build = native_evidence.collect_metadata(app, {}, "f" * 40)["build"]
        self.assertIsNone(build["app_version"])

if __name__ == "__main__":
    unittest.main()

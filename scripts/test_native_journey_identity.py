"""The installed journey owns the chord it presses and names the package it tested."""
import importlib.util
import json
from pathlib import Path
import plistlib
import sys
import tempfile
import types
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
spec = importlib.util.spec_from_file_location("smoke_native", HERE / "smoke-native.py")
smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(smoke)
import native_evidence  # noqa: E402


class JourneySettings(unittest.TestCase):
    def test_the_native_mac_app_is_told_the_chord_the_journey_presses(self):
        for chord in ("super+shift+y", "alt+shift+super+y"):
            settings = json.loads(smoke.journey_settings(chord))
            self.assertEqual(settings["shortcut"], {"macos": chord})
            self.assertIs(settings["paste"], True)


class ShownText(unittest.TestCase):
    def test_a_name_set_apart_by_isolation_marks_still_reads_as_the_offer(self):
        mac = smoke.MacOS.__new__(smoke.MacOS)
        mac.app = types.SimpleNamespace(pid=1)
        mac.helper = lambda *arguments: {"strings": ["(Example, 2026)", "Paste into \u2068TextEdit\u2069"]}
        self.assertEqual(mac.textedit_paste_offer(), "paste")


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

    def test_the_evidence_schema_accepts_a_nightly_version(self):
        options = {"identifier": smoke.NATIVE_MAC_IDENTIFIER, "shortcut": "super+shift+y", "skip_performance": False}
        fixtures = {"journey": b"", "initial-document": b"", "initial-settings": b""}
        with tempfile.TemporaryDirectory() as folder:
            app = self.bundle(folder, "0.3.14-nightly.20261130103610")
            metadata = native_evidence.collect_metadata(app, fixtures, "f" * 40)
        bundle = native_evidence.Evidence("native-journey", options, metadata).finish(2)
        self.assertEqual(bundle["build"]["app_version"], "0.3.14-nightly.20261130103610")


if __name__ == "__main__":
    unittest.main()

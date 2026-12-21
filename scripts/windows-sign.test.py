"""Windows release signing with an invented stage and no Azure access."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "native/windows/package"))
import package


CONFIG = {
    "AZURE_TENANT_ID": "invented-tenant",
    "AZURE_CLIENT_ID": "invented-client",
    "AZURE_CLIENT_SECRET": "invented-secret",
    "IBIS_WINDOWS_SIGNING_ENDPOINT": "https://eus.codesigning.azure.net",
    "IBIS_WINDOWS_SIGNING_ACCOUNT": "invented-account",
    "IBIS_WINDOWS_SIGNING_PROFILE": "invented-profile",
    "IBIS_WINDOWS_PUBLISHER": "CN=Invented Publisher",
}
BINARIES = {"IbisPicker.exe", "IbisPicker.dll", "IbisPalette.exe", "ibis.exe", "IbisOCR.exe", "ibis_native_ffi.dll"}


class Signing(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.stage = root / "WinUI stage"
        self.stage.mkdir()
        for name in BINARIES | {"coreclr.dll"}:
            (self.stage / name).write_bytes(b"fixture")
        self.output = root / "picker.zip"
        self.dlib = root / "Azure.CodeSigning.Dlib.dll"
        self.dlib.touch()
        self.enterContext(patch.dict(os.environ, CONFIG))
        self.enterContext(patch.object(package, "check"))
        self.enterContext(patch.object(package, "signtool", return_value="signtool.exe"))
        self.run_tool = self.enterContext(patch.object(subprocess, "run"))

    def test_missing_settings_and_untrusted_endpoint_never_invoke_tools(self):
        for key in CONFIG:
            with self.subTest(key=key), patch.dict(os.environ, {key: " "}), self.assertRaisesRegex(ValueError, key):
                package.sign(self.stage, self.output, self.dlib)
        with patch.dict(os.environ, IBIS_WINDOWS_SIGNING_ENDPOINT="https://eus.codesigning.azure.net.example.org"):
            with self.assertRaisesRegex(ValueError, "endpoint"):
                package.sign(self.stage, self.output, self.dlib)
        self.run_tool.assert_not_called()
        self.assertFalse(self.output.exists())

    def test_signed_bytes_are_archived_only_after_verification(self):
        files = {self.stage / name for name in BINARIES}

        def tool(args, **options):
            self.assertTrue(options["check"])
            self.assertFalse(self.output.exists())
            self.assertNotIn(CONFIG["AZURE_CLIENT_SECRET"], str(args))
            if args[1] != "sign":
                self.assertNotIn("AZURE_CLIENT_SECRET", options["env"])
            if args[1] == "sign":
                self.assertTrue(options["capture_output"])
                self.assertEqual(args[2:8], ["/fd", "SHA256", "/tr", "http://timestamp.acs.microsoft.com",
                                             "/td", "SHA256"])
                self.assertEqual(args[8:11], ["/dlib", self.dlib, "/dmdf"])
                self.config = args[11]
                metadata = json.loads(self.config.read_text(encoding="utf-8"))
                self.assertEqual(metadata["CodeSigningAccountName"], "invented-account")
                self.assertEqual(metadata["CertificateProfileName"], "invented-profile")
                self.assertIn("AzureCliCredential", metadata["ExcludeCredentials"])
                self.assertNotIn(CONFIG["AZURE_CLIENT_SECRET"], str(metadata))
                self.assertEqual(set(args[12:]), files)
                for path in files:
                    path.write_bytes(b"signed")
            elif args[1] == "verify":
                self.assertEqual(args[2:5], ["/pa", "/all", "/tw"])
                self.assertEqual(set(args[5:]), files)
            else:
                self.assertEqual(set(json.loads(options["env"]["IBIS_SIGN_FILES"])), set(map(str, files)))
                self.assertEqual(options["env"]["IBIS_WINDOWS_PUBLISHER"], CONFIG["IBIS_WINDOWS_PUBLISHER"])

        self.run_tool.side_effect = tool
        package.sign(self.stage, self.output, self.dlib)
        self.assertEqual(self.run_tool.call_count, 3)
        self.assertFalse(self.config.exists())
        with zipfile.ZipFile(self.output) as archive:
            self.assertEqual(set(archive.namelist()), BINARIES | {"coreclr.dll"})
            for name in BINARIES:
                self.assertEqual(archive.read(name), b"signed")
            self.assertEqual(archive.read("coreclr.dll"), b"fixture")

    def test_signing_error_timestamp_warning_or_wrong_publisher_stops_packaging(self):
        for step, code in enumerate([1, 2, 1]):
            self.run_tool.side_effect = [None] * step + [subprocess.CalledProcessError(code, "tool")]
            with self.subTest(step=step), self.assertRaises(subprocess.CalledProcessError):
                package.sign(self.stage, self.output, self.dlib)
            self.assertFalse(self.output.exists())

    def test_rejected_archive_never_starts_the_cli(self):
        package.write_zip(self.stage, self.output)
        self.run_tool.side_effect = subprocess.CalledProcessError(1, "verify")
        with patch.object(subprocess, "check_output") as cli, self.assertRaises(subprocess.CalledProcessError):
            package.verify(self.output, self.output.parent / "extracted", "1.0.0", signed=True)
        cli.assert_not_called()


@unittest.skipUnless(sys.platform == "win32", "requires the Windows SDK")
class WindowsTrust(unittest.TestCase):
    def test_embedded_signature_publisher_and_tampering(self):
        # The SDK tool itself is timestamped. No test key or trust store changes.
        tool = package.signtool()
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, IBIS_WINDOWS_PUBLISHER=(
                "CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US")):
            folder = Path(tmp)
            for name in BINARIES:
                shutil.copyfile(tool, folder / name)
            package.verify_signatures(folder)
            with patch.dict(os.environ, IBIS_WINDOWS_PUBLISHER="CN=Microsoft Corporation"):
                with self.assertRaises(subprocess.CalledProcessError):
                    package.verify_signatures(folder)
            with (folder / "IbisPicker.dll").open("r+b") as binary:
                binary.seek(64)  # Change the DOS stub, keeping the PE header and signature intact.
                binary.write(b"changed")
            with self.assertRaises(subprocess.CalledProcessError):
                package.verify_signatures(folder)


if __name__ == "__main__":
    unittest.main()

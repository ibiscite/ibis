"""The brand drift check reports stale, missing and unexpected generated files."""
from pathlib import Path
import html
import json
import os
import runpy
import tempfile
import unittest
from unittest.mock import patch

BUILD = runpy.run_path(str(Path(__file__).resolve().parents[1] / "brand/build.py"))


class BrandDrift(unittest.TestCase):
    def test_interface_drawings_are_generated_and_included_in_drift_checks(self):
        root = Path(__file__).resolve().parents[1]
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            BUILD["ui_icons"](output)
            name = Path("website/shared/icon-art.ts")
            self.assertEqual((output / name).read_text(), (root / name).read_text())
            self.assertIn(name, BUILD["generated_files"](output))
            for source in (root / "brand/icons").glob("*.svg"):
                svg = source.read_text()
                body = svg[svg.index(">") + 1:svg.rindex("</svg>")].strip()
                self.assertIn(json.dumps(body), (output / name).read_text())

    def test_website_tokens_are_generated_without_changing_app_roles(self):
        root = Path(__file__).resolve().parents[1]
        original = (root / "website/shared/tokens.css").read_text()
        prefix = original.split(BUILD["PALETTE_START"])[0].rstrip()
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            BUILD["website_tokens"](output)
            target = output / "website/shared/tokens.css"
            result = target.read_text()
            self.assertEqual(result.split(BUILD["PALETTE_START"])[0].rstrip(), prefix)
            self.assertEqual(result.count(BUILD["PALETTE_START"]), 1)
            self.assertIn("--website-bg: light-dark(#FFFFFF, #111111)", result)
            self.assertIn("@media (forced-colors: none)", result)
            self.assertIn(Path("website/shared/tokens.css"), BUILD["generated_files"](output))
            BUILD["website_tokens"](output)
            self.assertEqual(target.read_text(), result)

    @unittest.skipIf(os.name == "nt", "symlinks require developer-mode privileges")
    def test_publishing_refuses_symlink_outputs(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source, generated = root / "source", root / "generated"
            name = Path("brand/exports/logo.svg")
            for tree in (source, generated):
                (tree / name).parent.mkdir(parents=True)
            outside = root / "untouched.txt"
            outside.write_text("synthetic unrelated file")
            (source / name).symlink_to(outside)
            (generated / name).write_text("new artwork")
            self.assertEqual(BUILD["drift"](source, generated), [name.as_posix()])
            with self.assertRaisesRegex(SystemExit, "symlink"):
                BUILD["publish"](generated, source)
            self.assertEqual(outside.read_text(), "synthetic unrelated file")
            extra = source / "brand/exports/retired.svg"
            extra.symlink_to(root / "missing.svg")
            self.assertIn(extra.relative_to(source).as_posix(), BUILD["drift"](source, generated))
            (source / name).unlink()
            BUILD["publish"](generated, source)
            self.assertFalse(extra.is_symlink())

    def test_names_every_changed_missing_or_extra_asset_without_touching_inputs(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source, generated = root / "source", root / "generated"
            files = ["brand/exports/logo.svg", "brand/exports/png/logo.png",
                     "native/windows/package/msix/Assets/StoreLogo.scale-100.png",
                     "native/macos/icon.icns", "website/shared/icon-art.ts"]
            for tree in (source, generated):
                for name in files:
                    path = tree / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(b"synthetic artwork")
            code = source / "brand/desktop_icons.py"
            code.parent.mkdir(parents=True, exist_ok=True)
            code.write_text("synthetic input, not a generated file")
            compare = BUILD["drift"]
            self.assertEqual(compare(source, generated), [])
            (source / files[0]).write_text("changed by hand")
            (source / files[1]).unlink()
            (source / files[2]).write_text("stale Store logo")
            extra = source / "native/windows/package/msix/Assets/retired.png"
            extra.write_text("retired artwork")
            self.assertEqual(compare(source, generated), sorted(files[:3] + [extra.relative_to(source).as_posix()]))
            self.assertEqual(code.read_text(), "synthetic input, not a generated file")
            self.assertEqual((generated / files[0]).read_bytes(), b"synthetic artwork")
            BUILD["publish"](generated, source)
            self.assertEqual(compare(source, generated), [])
            self.assertFalse(extra.exists())
            self.assertEqual((source / files[2]).read_bytes(), b"synthetic artwork")
            self.assertEqual(code.read_text(), "synthetic input, not a generated file")


if __name__ == "__main__":
    unittest.main()

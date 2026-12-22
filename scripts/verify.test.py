"""The diff gate selects the CLI plugin tests once."""

import unittest
from unittest.mock import patch

import verify


@patch.object(verify, "crates", return_value={"ibis": ("crates/ibis-cli", set())})
class PluginChecks(unittest.TestCase):
    def test_plugin_changes_use_one_filtered_cli_run(self, _crates):
        steps, _ = verify.plan(["plugins/word/session.mjs", "plugins/obsidian/main.js"], "linux")
        self.assertEqual(steps[0][1][-1], "design_scale")
        self.assertEqual(steps[1:], [("plugin tests", [
            "cargo", "test", "--locked", "-p", "ibis", "--test", "all", "--", "--exact",
            "plugins::word", "plugins::obsidian", "plugins::google_docs",
        ])])

    def test_every_system_has_the_app_command_verify_runs(self, _crates):
        script = (verify.ROOT / "scripts" / "dev.sh").read_text(encoding="utf-8")
        for system, name in (("macos", "mac"), ("windows", "windows"), ("linux", "linux")):
            steps, _ = verify.plan(["scripts/dev.sh"], system)
            command = dict(steps)[f"{system} app"][2]
            self.assertRegex(script, rf"(?m)^  (?:[\w:|]+\|)?{name}:{command}[|)]")

    def test_sidebar_changes_run_only_google_docs(self, _crates):
        steps, devices = verify.plan(["plugins/google-docs/sidebar.mjs"], "linux")
        self.assertEqual([name for name, _ in steps], ["plugin tests"])
        self.assertEqual(steps[-1][1][-1], "plugins::google_docs")
        self.assertTrue(any("Google Docs" in device for device in devices))

    def test_full_cli_run_already_covers_plugins(self, _crates):
        steps, _ = verify.plan(["crates/ibis-cli/Cargo.toml", "plugins/word/session.mjs"], "linux")
        self.assertIn(("Rust tests", ["bash", "scripts/dev.sh", "check", "tests", "-p", "ibis"]), steps)
        self.assertNotIn("plugin tests", [name for name, _ in steps])


if __name__ == "__main__":
    unittest.main()

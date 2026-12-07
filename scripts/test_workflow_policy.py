"""Workflow rules that only the workflow's structure can show, read with a YAML
parser, never with regular expressions.

"CI result" gates the merge queue and Nightly publication uses that proof.
Pull requests select checks by changed paths. Daily/manual runs add fuzzing.
Preview checks packages before publication. Nightly qualification checks the
download served to users and reports its source commit.
"""

import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

try:
    import yaml
except ImportError:  # Linux runners and the Linux container always have it.
    yaml = None


FORK_GUARD = "github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository"


def result_job(workflow):
    jobs = workflow["jobs"]
    named = [key for key, job in jobs.items() if job.get("name") == "CI result"]
    if len(named) != 1:
        raise AssertionError(f"expected one job named 'CI result', found {named}")
    return named[0], jobs


class CiResultTest(unittest.TestCase):
    def setUp(self):
        if yaml is None:
            if sys.platform.startswith("linux"):
                self.fail("PyYAML is required on Linux to check the workflow")
            self.skipTest("PyYAML is not installed on this system")
        text = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        self.workflow = yaml.safe_load(text)

    def test_runs_whatever_its_needs_did(self):
        key, jobs = result_job(self.workflow)
        self.assertEqual(jobs[key]["if"], "always()")

    def test_needs_every_other_job(self):
        key, jobs = result_job(self.workflow)
        needs = jobs[key].get("needs", [])
        needs = [needs] if isinstance(needs, str) else list(needs)
        self.assertEqual(sorted(needs), sorted(name for name in jobs if name not in {key, "daily-report"}))

    @unittest.skipUnless(sys.platform.startswith("linux"), "contract report runs on Linux")
    def test_contract_report_failure_only_writes_an_advisory_notice(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/contract-report.yml").read_text(encoding="utf-8"))
        self.assertEqual(workflow["permissions"], {"contents": "read"})
        steps = workflow["jobs"]["report"]["steps"]
        self.assertIs(steps[0]["with"]["persist-credentials"], False)
        for job in self.workflow["jobs"].values():
            self.assertFalse(any("contract-compat.mjs" in step.get("run", "") for step in job.get("steps", [])))
        # The reporter is unavailable in the temporary checkout.
        with tempfile.TemporaryDirectory() as directory:
            summary = Path(directory) / "summary.md"
            result = subprocess.run(
                ["bash", "-e", "-c", steps[-1]["run"]], cwd=directory,
                env={**os.environ, "GITHUB_STEP_SUMMARY": str(summary)},
                capture_output=True, text=True, timeout=5, check=True,
            )
            self.assertIn("::notice::Contract report skipped.", result.stdout)
            self.assertIn("Contract report skipped.", summary.read_text(encoding="utf-8"))

    def test_conventions_check_revalidates_edits_for_every_author(self):
        text = (ROOT / ".github/workflows/conventions.yml").read_text(encoding="utf-8")
        workflow = yaml.safe_load(text)
        events = workflow.get("on", workflow.get(True))
        self.assertEqual(set(events["pull_request"]["types"]), {"opened", "edited", "synchronize", "reopened"})
        self.assertEqual(workflow["permissions"], {"contents": "read"})
        job = workflow["jobs"]["conventions"]
        self.assertEqual(job["name"], "Pull request conventions")
        self.assertNotIn("if", job)
        checkout = next(step for step in job["steps"] if "actions/checkout@" in step.get("uses", ""))
        self.assertFalse(checkout["with"]["persist-credentials"])
        lint = next(step for step in job["steps"] if "pr-lint.mjs" in step.get("run", ""))
        self.assertEqual(lint["run"], "node scripts/pr-lint.mjs")
        self.assertEqual(lint["if"], "github.event_name == 'pull_request'")
        self.assertEqual(events["merge_group"]["types"], ["checks_requested"])
        self.assertEqual(job["steps"][0]["if"], "github.event_name == 'merge_group'")
        ci_events = self.workflow.get("on", self.workflow.get(True))
        self.assertEqual(ci_events["merge_group"]["types"], ["checks_requested"])
        self.assertFalse(any("pr-lint.mjs" in step.get("run", "") for step in self.workflow["jobs"]["plan"]["steps"]))


    def test_no_workflow_uses_pull_request_target(self):
        for path in (ROOT / ".github/workflows").glob("*.yml"):
            workflow = yaml.safe_load(path.read_text(encoding="utf-8"))
            events = workflow.get("on", workflow.get(True))
            names = events if isinstance(events, (dict, list)) else [events]
            self.assertNotIn("pull_request_target", names, path.name)

    def test_dependency_rules_and_identities_remain_in_confirmation(self):
        jobs = self.workflow["jobs"]
        self.assertEqual(jobs["dependencies"]["name"], "Dependency policy and commit identities")
        self.assertEqual(jobs["dependencies"].get("permissions", self.workflow["permissions"]), {"contents": "read"})
        events = self.workflow.get("on", self.workflow.get(True))
        self.assertIn({"cron": "43 5 * * 1"}, events["schedule"])
        steps = jobs["dependencies"]["steps"]
        policy = [step for step in steps if step.get("with", {}).get("command") == "check licenses bans sources"]
        self.assertCountEqual([step["with"].get("manifest-path", "Cargo.toml") for step in policy],
                              ["Cargo.toml", "native/linux/Cargo.toml"])
        for step in policy:
            self.assertFalse(step.get("continue-on-error", False))
            self.assertEqual(step["if"], "needs.plan.outputs.policy == 'true'")
        advisories = [step for step in steps if step.get("with", {}).get("command") == "check advisories"]
        self.assertEqual({step["id"]: step["with"].get("manifest-path", "Cargo.toml") for step in advisories},
                         {"advisories": "Cargo.toml", "linux_advisories": "native/linux/Cargo.toml"})
        for step in advisories:
            self.assertIs(step["continue-on-error"], True)
        self.assertLess(sum(step["timeout-minutes"] for step in advisories), jobs["dependencies"]["timeout-minutes"])
        decision = next(step for step in steps if step.get("id") == "advisory_policy")
        self.assertEqual(decision["env"]["SCHEDULE"], "${{ github.event.schedule }}")
        reporter = next(step for step in steps if step.get("run") == "bash scripts/ci-advisories.sh report")
        self.assertEqual(reporter["if"], "${{ !cancelled() && (steps.advisories.outcome == 'failure' || steps.linux_advisories.outcome == 'failure') }}")
        self.assertEqual(reporter["env"]["BLOCKING"], "${{ steps.advisory_policy.outputs.blocking }}")
        self.assertNotIn("GH_TOKEN", reporter["env"])
        self.assertFalse(reporter.get("continue-on-error", False))
        identity = next(step for step in steps if step.get("name") == "Public commit identities")
        self.assertEqual(identity["run"], "bash scripts/check.sh identities")
        # The queue checks the commits main will hold, as a push to main does.
        self.assertNotIn("if", identity)

    def test_only_lost_runners_on_main_are_retried(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/retry-lost-runners.yml").read_text(encoding="utf-8"))
        events = workflow.get("on", workflow.get(True))
        self.assertEqual(events, {"workflow_run": {"workflows": ["CI", "Nightly qualification", "Preview builds"], "types": ["completed"], "branches": ["main"]}})
        self.assertEqual(workflow["permissions"], {})
        job = workflow["jobs"]["retry"]
        self.assertIn("github.event.workflow_run.run_attempt == 1", job["if"])
        self.assertIn("github.event.workflow_run.head_repository.full_name == github.repository", job["if"])
        run = job["steps"][-1]["run"]
        self.assertIn("bash scripts/ci-lost-runner.sh", run)
        # Lost jobs conclude cancelled; rerun them by id rather than as "failed".
        self.assertIn('gh run rerun --job "${lost[0]}"', run)
        self.assertNotIn("--failed", run)

    def test_release_advisories_gate_publication(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        jobs = workflow["jobs"]
        self.assertIn("release-checks", jobs["publish"]["needs"])
        steps = jobs["release-checks"]["steps"]
        advisory = next(step for step in steps if step.get("with", {}).get("command") == "check advisories")
        self.assertEqual(advisory["if"], "startsWith(github.ref, 'refs/tags/')")
        self.assertFalse(advisory.get("continue-on-error", False))

    def test_publishing_and_installation_require_verified_mac_packages(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        jobs = workflow["jobs"]
        check = jobs["check"]
        self.assertTrue(any("--self-test" in step.get("run", "") for step in check["steps"]))
        self.assertTrue(any("install-and-start.sh" in step.get("run", "") for step in check["steps"]))
        self.assertNotIn("continue-on-error", str(check))
        for name in ("publish", "nightly"):
            # No if expression may relax GitHub's default: every need succeeded.
            self.assertNotIn("always()", jobs[name]["if"])
            self.assertNotIn("cancelled()", jobs[name]["if"])
            for need in ("sign", "check", "sbom", "attest-mcpb"):
                self.assertIn(need, jobs[name]["needs"])
            self.assertTrue(any("bash scripts/verify-sboms.sh" in step.get("run", "") for step in jobs[name]["steps"]))
        self.assertEqual(jobs["publish"]["environment"], "updates")

    def test_main_nightly_requires_queue_proof_and_the_installed_journey(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        jobs = workflow["jobs"]
        self.assertEqual(jobs["build"]["needs"], "notices")
        self.assertEqual(jobs["notices"]["permissions"]["actions"], "read")
        proof = next(step for step in jobs["notices"]["steps"] if "scripts/ci-main.mjs" in step.get("run", ""))
        self.assertEqual(proof["if"], "github.ref == 'refs/heads/main'")
        self.assertEqual(proof["env"]["PUSH_BASE"], "${{ github.event.before }}")
        self.assertFalse(proof.get("continue-on-error", False))
        installed = next(step for step in jobs["check"]["steps"] if "install-and-start.sh" in step.get("run", ""))
        self.assertIn("github.ref == 'refs/heads/main'", installed["env"]["IBIS_INSTALLED_JOURNEY"])
        self.assertEqual(installed["env"]["ARTIFACT_REVISION"], "${{ github.sha }}")
        self.assertFalse(installed.get("continue-on-error", False))

    def test_signing_never_overwrites_its_attested_input(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        steps = workflow["jobs"]["sign"]["steps"]
        downloads = [step["with"]["name"] for step in steps if "download-artifact" in step.get("uses", "")]
        uploads = [step["with"]["name"] for step in steps if "upload-artifact" in step.get("uses", "")]
        self.assertEqual(downloads, ["unsigned"])
        self.assertNotIn("unsigned", uploads)
        self.assertNotIn("overwrite", str(workflow))
        verify = next(step for step in steps if step.get("name") == "Verify source-bound package provenance")
        sign = next(step for step in steps if "secrets.MACOS_SIGNING_P12" in str(step))
        self.assertLess(steps.index(verify), steps.index(sign))

    def test_only_jobs_that_build_nothing_can_ask_for_an_oidc_identity(self):
        # The MCP Registry trusts any token from this organization, so no job
        # that builds, tests or runs third-party packages may mint one.
        holders = {}
        for path in sorted((ROOT / ".github/workflows").glob("*.yml")):
            workflow = yaml.safe_load(path.read_text(encoding="utf-8"))
            self.assertNotIn("id-token", str(workflow.get("permissions", {})), path.name)
            for name, job in workflow["jobs"].items():
                if (job.get("permissions") or {}).get("id-token") == "write":
                    holders[f"{path.name}:{name}"] = job
        self.assertEqual(
            set(holders),
            {"preview.yml:attest-builds", "preview.yml:sbom", "preview.yml:attest-mcpb", "preview.yml:registry"},
        )
        for name, job in holders.items():
            for step in job["steps"]:
                run = step.get("run", "")
                for tool in ("cargo", "npm", "pnpm", "pip", "scripts/native", "scripts/mcpb.mjs bundle"):
                    self.assertNotIn(tool, run, f"{name}: {step.get('name')}")
        registry = holders["preview.yml:registry"]
        self.assertEqual(registry["environment"], "registry")
        self.assertIn("needs.publish.result == 'success'", registry["if"])

    def test_signed_appcasts_are_checked_before_upload(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        steps = workflow["jobs"]["nightly"]["steps"]
        signing = next(step for step in steps if step.get("id") == "sparkle")
        publish = steps[-1]
        self.assertEqual([step for step in steps if "secrets.SPARKLE_EDDSA_PRIVATE_KEY" in str(step)], [signing])
        self.assertEqual(publish["env"]["SPARKLE_APPCAST_CHECKSUMS"], "${{ steps.sparkle.outputs.appcast-checksums }}")
        self.assertLess(publish["run"].index("shasum -a 256 feed/appcast-*.xml"),
                        publish["run"].index("scripts/publish-nightly.sh"))

    def test_the_optional_mac_runner_never_touches_cargo_home(self):
        # rust-cache prunes CARGO_HOME/bin; on the maintainer's Mac that is a local toolchain.
        steps = self.workflow["jobs"]["rust"]["steps"]
        cache = next(step for step in steps if "Swatinem/rust-cache" in step.get("uses", ""))
        self.assertEqual(cache.get("if"), "runner.environment == 'github-hosted'")

    def test_only_exact_main_push_schedule_and_dispatch_get_the_mac_override(self):
        jobs = self.workflow["jobs"]
        route = jobs["plan"]["steps"][0]
        self.assertEqual(route["id"], "runner")
        self.assertEqual(route["env"]["RUNNERS"], "${{ vars.RUNNERS || '{}' }}")
        self.assertEqual(
            jobs["rust"]["runs-on"],
            "${{ matrix.os == needs.plan.outputs.macos_image && github.event_name != 'pull_request' "
            "&& fromJSON(needs.plan.outputs.macos_runner) || matrix.os }}",
        )
        main, hosted = "refs/heads/main", route["env"]["MACOS"]
        plan_env = next(step["env"] for step in jobs["plan"]["steps"] if step.get("id") == "plan")
        images = [plan_env[system] for system in ("LINUX", "MACOS", "WINDOWS")]
        self.assertEqual(images, [jobs["plan"]["runs-on"], "xcode-27", "windows-2025"])
        local = ["self-hosted", "ibis-mac"]
        configured = json.dumps({"macos": local})
        cases = [
            ("push", main, configured, local),
            ("schedule", main, configured, local),
            ("workflow_dispatch", main, configured, local),
            ("workflow_dispatch", "refs/heads/Main", configured, hosted),
            ("workflow_dispatch", "refs/heads/feature", configured, hosted),
            ("pull_request", "refs/pull/1/merge", configured, hosted),
            ("pull_request_target", main, configured, hosted),
            ("push", main, "{}", hosted),
        ]
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "runner-output"
            for event, ref, runners, expected in cases:
                with self.subTest(event=event, ref=ref, runners=runners):
                    output.write_text("", encoding="utf-8")
                    subprocess.run(
                        ["bash", "-e", "-c", route["run"]], check=True,
                        env={**os.environ, **route["env"], "GITHUB_EVENT_NAME": event, "GITHUB_REF": ref,
                             "RUNNERS": runners, "GITHUB_OUTPUT": str(output)},
                    )
                    outputs = dict(line.split("=", 1) for line in output.read_text(encoding="utf-8").splitlines())
                    self.assertEqual(json.loads(outputs["macos_runner"]), expected)
                    self.assertEqual(outputs["macos_image"], hosted)

    def test_actions_are_pinned_to_immutable_revisions(self):
        for path in (ROOT / ".github/workflows").glob("*.yml"):
            workflow = yaml.safe_load(path.read_text(encoding="utf-8"))
            for job in workflow["jobs"].values():
                for step in [job, *job.get("steps", [])]:
                    if "uses" not in step:
                        continue
                    use = str(step["uses"])
                    _, sep, revision = use.rpartition("@")
                    digest = revision.removeprefix("sha256:") if use.startswith("docker://") else revision
                    self.assertEqual(sep, "@", use)
                    self.assertEqual(len(digest), 64 if use.startswith("docker://") else 40, use)
                    self.assertTrue(all(char in "0123456789abcdef" for char in digest), use)


if __name__ == "__main__":
    unittest.main()

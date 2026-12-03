"""Workflow rules that only the workflow's structure can show, read with a YAML
parser, never with regular expressions.

"CI result" is the required merge check and confirms main before publication.
Main and daily/manual runs test every platform. Pull requests select checks by
changed paths. Daily/manual runs add the source's WebKit and fuzzing checks.
Installed packages are qualified apart, by Nightly qualification, whose result
names the Nightly it installed. Reporters are outside the results.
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
PREVIEW_TARGETS = {
    "linux": "x86_64-unknown-linux-gnu",
    "windows": "x86_64-pc-windows-msvc",
    "macos-intel": "x86_64-apple-darwin",
    "apple-silicon": "aarch64-apple-darwin",
}
PREVIEW_BUILDS = [f"build-{target}" for target in PREVIEW_TARGETS]
PREVIEW_VERIFIERS = [f"verify-{target}" for target in PREVIEW_TARGETS]
PREVIEW_SIGNERS = ["sign-macos-intel", "sign-apple-silicon"]
# The Tauri apps, which the Nightly builds only while NIGHTLY_TAURI is true.
PREVIEW_TAURI = ["linux", "windows"]
PREVIEW_MAC = [target for target in PREVIEW_TARGETS if target not in PREVIEW_TAURI]
TAURI_GATE = "needs.tauri.outputs.build == 'true'"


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

    def test_rust_uses_planned_platforms(self):
        events = self.workflow.get("on", self.workflow.get(True))
        self.assertEqual(set(events), {"push", "pull_request", "merge_group", "schedule", "workflow_dispatch"})
        self.assertEqual(events["push"], {"branches": ["main"]})
        self.assertEqual(events["pull_request"], {"branches": ["main"], "types": ["opened", "synchronize", "reopened"]})
        jobs = self.workflow["jobs"]
        for name in ["plan", "web", "dependencies"]:
            self.assertEqual(jobs[name]["if"], FORK_GUARD)
        # Planned jobs need the plan, which a fork's run skips, so they skip too.
        for condition in [
            "needs.plan.result == 'success'",
            "(needs.plan.outputs.rust == 'true' || needs.plan.outputs.macos == 'true')",
            "(needs.plan.outputs.desktop == 'true' && needs.interface.result == 'success')",
            "(needs.plan.outputs.desktop == 'false' && needs.interface.result == 'skipped')",
        ]:
            self.assertIn(condition, jobs["rust"]["if"])
        self.assertEqual(jobs["interface"]["if"], "needs.plan.outputs.desktop == 'true'")
        self.assertEqual(jobs["interface"]["needs"], "plan")
        self.assertEqual(jobs["web"]["needs"], "plan")
        self.assertEqual(jobs["pictures"]["if"], "needs.plan.outputs.pictures == 'true'")
        self.assertEqual(jobs["conformance"]["if"], "needs.plan.outputs.csl == 'true'")
        self.assertEqual(
            jobs["rust"]["strategy"]["matrix"]["os"],
            "${{ fromJSON(needs.plan.outputs.images) }}",
        )
        native_checkout = next(step for step in jobs["rust"]["steps"] if "actions/checkout@" in step.get("uses", ""))
        self.assertNotIn("path", native_checkout["with"])  # The path guard uses the hosted workspace roots.
        self.assertEqual(jobs["rust"]["needs"], ["plan", "interface"])
        self.assertEqual(jobs["pictures"]["needs"], "plan")
        self.assertEqual(jobs["conformance"]["needs"], "plan")
        self.assertEqual(jobs["release-checks"]["needs"], "plan")
        self.assertEqual(jobs["release-checks"]["if"], "needs.plan.outputs.release == 'true'")

    def test_build_concurrency_replaces_superseded_pull_request_runs(self):
        concurrency = self.workflow["concurrency"]
        self.assertEqual(
            concurrency["group"],
            "ci-${{ github.event_name }}-${{ github.event_name == 'push' && github.sha || github.ref }}",
        )
        self.assertEqual(concurrency["cancel-in-progress"], "${{ github.event_name == 'pull_request' }}")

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
        self.assertEqual(checkout["with"]["fetch-depth"], 2)
        self.assertFalse(checkout["with"]["persist-credentials"])
        lint = next(step for step in job["steps"] if "pr-lint.mjs" in step.get("run", ""))
        self.assertEqual(lint["run"], "node scripts/pr-lint.mjs --base HEAD^1")
        self.assertEqual(lint["if"], "github.event_name == 'pull_request'")
        self.assertEqual(events["merge_group"]["types"], ["checks_requested"])
        self.assertEqual(job["steps"][0]["if"], "github.event_name == 'merge_group'")
        ci_events = self.workflow.get("on", self.workflow.get(True))
        self.assertEqual(ci_events["merge_group"]["types"], ["checks_requested"])
        self.assertFalse(any("pr-lint.mjs" in step.get("run", "") for step in self.workflow["jobs"]["plan"]["steps"]))


    def test_the_review_gate_runs_only_mains_code(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/review-gate.yml").read_text(encoding="utf-8"))
        events = workflow.get("on", workflow.get(True))
        self.assertEqual(set(events), {"pull_request_target", "merge_group"})
        self.assertEqual(set(events["pull_request_target"]["types"]), {"opened", "synchronize", "reopened", "edited"})
        self.assertEqual(events["merge_group"]["types"], ["checks_requested"])
        self.assertEqual(workflow["permissions"], {"contents": "read", "issues": "read", "pull-requests": "read"})
        self.assertEqual(list(workflow["jobs"]), ["review"])
        job = workflow["jobs"]["review"]
        self.assertEqual(job["name"], "Review gate")
        self.assertNotIn("if", job)
        self.assertNotIn("secrets.", json.dumps(workflow))
        # A merge group passes without checking anything out; every other step
        # runs only for pull_request_target, which runs main's code.
        group, *steps = job["steps"]
        self.assertEqual(group["if"], "github.event_name == 'merge_group'")
        self.assertEqual(set(group), {"name", "if", "run"})
        for step in steps:
            self.assertEqual(step["if"], "github.event_name == 'pull_request_target'", step["name"])
        checkout = [step for step in job["steps"] if "actions/checkout@" in step.get("uses", "")]
        self.assertEqual(len(checkout), 1)
        # The default ref is main's commit; naming another could check out the pull request.
        self.assertEqual(set(checkout[0]["with"]) - {"persist-credentials", "fetch-depth", "filter"}, set())
        self.assertFalse(checkout[0]["with"]["persist-credentials"])
        runs = [step["run"] for step in job["steps"] if "run" in step]
        self.assertEqual(runs[-1], "node scripts/review-check.mjs")
        for run in runs:
            self.assertNotIn("${{", run)
            for word in ("checkout", "switch", "worktree", "reset", "pnpm", "npm", "cargo", "bash scripts"):
                self.assertNotIn(word, run)
        fetch = next(run for run in runs if "git fetch" in run)
        self.assertIn('"+refs/pull/$PR/head:refs/remotes/pull/head"', fetch)

    def test_only_the_review_gate_uses_pull_request_target(self):
        for path in (ROOT / ".github/workflows").glob("*.yml"):
            workflow = yaml.safe_load(path.read_text(encoding="utf-8"))
            events = workflow.get("on", workflow.get(True))
            names = events if isinstance(events, (dict, list)) else [events]
            if path.name != "review-gate.yml":
                self.assertNotIn("pull_request_target", names, path.name)

    def test_a_review_marker_reruns_the_review_gate_without_pull_request_code(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/review-rerun.yml").read_text(encoding="utf-8"))
        events = workflow.get("on", workflow.get(True))
        self.assertEqual(set(events), {"issue_comment"})
        self.assertEqual(set(events["issue_comment"]["types"]), {"created", "edited", "deleted"})
        self.assertEqual(workflow["permissions"], {"actions": "write", "pull-requests": "read"})
        job = workflow["jobs"]["rerun"]
        self.assertIn("github.event.comment.user.login == 'diyanko'", job["if"])
        self.assertIn("github.event.issue.pull_request", job["if"])
        for step in job["steps"]:
            self.assertNotIn("uses", step)
            self.assertNotIn("github.event.comment.body", step.get("run", ""))
        self.assertIn("gh run rerun", job["steps"][-1]["run"])
        self.assertIn("review-gate.yml", job["steps"][-1]["run"])
        # Editing a marker out reruns the gate too, so it turns red.
        self.assertIn("contains(github.event.changes.body.from, 'Independent review: no P1 or P2 at ')", job["if"])

    def test_the_plan_selects_jobs_and_ci_result_checks_each_selection(self):
        jobs = self.workflow["jobs"]
        plan = jobs["plan"]
        self.assertEqual(plan["outputs"], {
            **{name: f"${{{{ steps.plan.outputs.{name} }}}}" for name in ["rust", "workspace", "pictures", "csl", "gtk", "macos", "winui", "desktop"]},
            "macos_runner": "${{ steps.runner.outputs.macos_runner }}",
            "macos_image": "${{ steps.runner.outputs.macos_image }}",
            **{name: f"${{{{ steps.plan.outputs.{name} }}}}" for name in ["images", "release", "broad", "policy"]},
        })
        checkout = next(step for step in plan["steps"] if "actions/checkout@" in step.get("uses", ""))
        self.assertEqual(checkout["with"]["fetch-depth"], "${{ github.event_name == 'pull_request' && 2 || 0 }}")
        self.assertNotIn("ref", checkout["with"])
        choose = next(step for step in plan["steps"] if step.get("id") == "plan")
        self.assertEqual(choose["run"], "node scripts/ci-plan.mjs")
        self.assertEqual(choose["env"]["EVENT"], "${{ github.event_name }}")
        self.assertEqual(choose["env"]["LABELS"], "${{ toJSON(github.event.pull_request.labels.*.name) }}")
        self.assertEqual(choose["env"]["SELECTION"], "${{ vars.CI_SELECTION }}")
        self.assertFalse(choose.get("continue-on-error", False))
        result = next(step for step in jobs["result"]["steps"] if step.get("run") == "scripts/ci-result.sh")
        self.assertEqual(result["env"]["SELECTED"], "rust:${{ fromJSON(needs.plan.outputs.rust) || fromJSON(needs.plan.outputs.macos) }}:${{ needs.rust.result }} pictures:${{ needs.plan.outputs.pictures }}:${{ needs.pictures.result }} csl:${{ needs.plan.outputs.csl }}:${{ needs.conformance.result }} release:${{ needs.plan.outputs.release }}:${{ needs.release-checks.result }} interface:${{ needs.plan.outputs.desktop }}:${{ needs.interface.result }}")
        self.assertEqual(result["env"]["WORKSPACE"], "${{ needs.plan.outputs.workspace }}")
        self.assertEqual(result["env"]["RESULTS"], " ".join(f"${{{{ needs.{name}.result }}}}" for name in ["plan", "web", "dependencies"]))
        # Every job the result needs is either always required, planned or qualification.
        planned = {"rust", "interface", "pictures", "conformance", "release-checks"}
        qualification = {"webkit", "fuzz"}
        self.assertEqual(set(jobs["result"]["needs"]), {"plan", "web", "dependencies"} | planned | qualification)
        for name, job in jobs.items():
            if "needs.plan.outputs" in str(job.get("if", "")):
                self.assertIn(name, planned)

    def test_only_workspace_steps_follow_the_workspace_selection(self):
        steps = self.workflow["jobs"]["rust"]["steps"]
        conditional = {step["name"] for step in steps if "needs.plan.outputs.workspace" in str(step.get("if", ""))}
        self.assertEqual(conditional, {"Lint the workspace", "Test", "Install Pandoc", "Compare rendering from BibTeX and from CSL export"})
        by_name = {step.get("name"): step for step in steps}
        for name in ["Check generated files (Linux)", "Format"]:
            self.assertNotIn("needs.plan", str(by_name[name].get("if", "")), name)
        for name, system, flag in [
            ("Install GTK picker libraries (Linux)", "Linux", "gtk"),
            ("Check the GTK picker (Linux)", "Linux", "gtk"),
            ("Build and test the native Mac picker", "macOS", "macos"),
            ("Build the WinUI picker (Windows)", "Windows", "winui"),
        ]:
            self.assertEqual(by_name[name]["if"], f"runner.os == '{system}' && needs.plan.outputs.{flag} == 'true'")
            self.assertFalse(by_name[name].get("continue-on-error", False))

        self.assertEqual(by_name["Build and test the native Mac picker"]["run"], "bash scripts/check.sh macos")

    def test_prose_keeps_script_checks_without_installing_the_desktop(self):
        jobs = self.workflow["jobs"]
        steps = {step["name"]: step for step in jobs["web"]["steps"]}
        for name in ["Set up pnpm", "Install web dependencies", "Type check and test the interface"]:
            self.assertEqual(steps[name]["if"], "needs.plan.outputs.desktop == 'true'")
        self.assertNotIn("if", steps["Script tests"])
        self.assertIn("bash scripts/check.sh scripts", steps["Script tests"]["run"])
        self.assertEqual(steps["Type check and test the interface"]["run"], "bash scripts/check.sh web")
        bundle = next(step for step in jobs["interface"]["steps"] if "bash scripts/check.sh" in step.get("run", ""))
        self.assertEqual(bundle["run"], "bash scripts/check.sh desktop-deps interface")

    def test_rust_uses_the_tauri_bundle_and_checks_only_when_selected(self):
        steps = {step["name"]: step for step in self.workflow["jobs"]["rust"]["steps"]}
        for name in ["Download the web interface", "Lint the app", "Test and build the app"]:
            self.assertEqual(steps[name]["if"], "needs.plan.outputs.desktop == 'true'")
        self.assertEqual(steps["Paste into Notepad (Windows)"]["if"], "runner.os == 'Windows' && needs.plan.outputs.desktop == 'true'")
        self.assertIn("'generated' || 'generated-headless'", steps["Check generated files (Linux)"]["run"])

    def test_selected_conformance_job_runs_the_suite(self):
        steps = self.workflow["jobs"]["conformance"]["steps"]
        step = next(step for step in steps if step.get("run") == "bash scripts/check.sh csl")
        self.assertNotIn("if", step)
        self.assertFalse(step.get("continue-on-error", False))

    def test_dependency_rules_and_identities_remain_in_confirmation(self):
        jobs = self.workflow["jobs"]
        self.assertEqual(jobs["dependencies"]["name"], "Dependency policy and commit identities")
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
        reporter = next(step for step in steps if step.get("run") == "bash scripts/ci-advisories.sh report")
        self.assertEqual(reporter["if"], "${{ !cancelled() && (steps.advisories.outcome == 'failure' || steps.linux_advisories.outcome == 'failure') }}")
        self.assertEqual(reporter["env"]["BLOCKING"], "${{ steps.advisory_policy.outputs.blocking }}")
        self.assertFalse(reporter.get("continue-on-error", False))
        identity = next(step for step in steps if step.get("name") == "Public commit identities")
        self.assertEqual(identity["run"], "bash scripts/check.sh identities")
        self.assertEqual(identity["if"], "github.event_name != 'merge_group'")

    def test_weekly_advisory_run_reuses_the_dependency_job(self):
        events = self.workflow.get("on", self.workflow.get(True))
        self.assertIn({"cron": "43 5 * * 1"}, events["schedule"])
        jobs = self.workflow["jobs"]
        self.assertIn("dependencies", jobs["result"]["needs"])
        self.assertEqual(jobs["dependencies"]["permissions"], {"contents": "read", "issues": "write"})
        reporter = next(step for step in jobs["dependencies"]["steps"] if step.get("name") == "Report advisory failure")
        self.assertEqual(reporter["env"]["SCHEDULE"], "${{ github.event.schedule }}")

    def test_daily_source_checks_and_failure_reporting_remain_required(self):
        jobs = self.workflow["jobs"]
        self.assertIn("release-checks", jobs["result"]["needs"])
        for name in ["webkit", "fuzz"]:
            self.assertEqual(jobs[name]["if"], "github.event_name == 'schedule' || github.event_name == 'workflow_dispatch'")
            self.assertIn(name, jobs["result"]["needs"])
        self.assertEqual(jobs["daily-report"]["needs"], "result")
        # No CI job installs a published package: that is Nightly qualification.
        self.assertFalse(any("install-and-start.sh" in step.get("run", "")
                             for job in jobs.values() for step in job.get("steps", [])))

    def test_nightly_qualification_names_the_nightly_and_reports_apart(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/nightly.yml").read_text(encoding="utf-8"))
        jobs = workflow["jobs"]
        for name in ("installed", "installed-windows-linux"):
            self.assertIn("needs.nightly.outputs.short", jobs[name]["name"])
            self.assertEqual(jobs[name]["needs"], "nightly")
            self.assertEqual(jobs[name]["steps"], jobs["installed"]["steps"])
        for step in jobs["installed"]["steps"]:
            if "run" in step:
                self.assertNotIn("git/ref/tags/nightly", step["run"])  # one tag read for every system
        install = next(step for step in jobs["installed"]["steps"] if step.get("id") == "install")
        self.assertEqual(install["env"]["ARTIFACT_REVISION"], "${{ needs.nightly.outputs.sha }}")
        # Windows and Linux are qualified only when that Nightly's run published them.
        self.assertNotIn("if", jobs["installed"])
        self.assertEqual(jobs["installed-windows-linux"]["if"], "needs.nightly.outputs.tauri == 'true'")
        tag = next(step for step in jobs["nightly"]["steps"] if step.get("id") == "tag")["run"]
        self.assertIn("contents/.github/workflows/preview.yml?ref=$sha", tag)
        self.assertIn('get("NIGHTLY_TAURI", True)', tag)
        self.assertEqual(jobs["result"]["name"], "Nightly qualification result")
        self.assertEqual(jobs["result"]["needs"], ["nightly", "installed", "installed-windows-linux"])
        self.assertIn("expected='success success skipped'", jobs["result"]["steps"][0]["run"])
        self.assertEqual(jobs["report"]["needs"], ["nightly", "installed", "result"])
        self.assertEqual(jobs["report"]["permissions"]["issues"], "write")

    def test_only_lost_runners_on_main_are_retried(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/retry-lost-runners.yml").read_text(encoding="utf-8"))
        events = workflow.get("on", workflow.get(True))
        self.assertEqual(events, {"workflow_run": {"workflows": ["CI", "Nightly qualification"], "types": ["completed"], "branches": ["main"]}})
        self.assertEqual(workflow["permissions"], {})
        job = workflow["jobs"]["retry"]
        self.assertIn("github.event.workflow_run.run_attempt == 1", job["if"])
        self.assertIn("github.event.workflow_run.head_repository.full_name == github.repository", job["if"])
        run = job["steps"][-1]["run"]
        self.assertIn("bash scripts/ci-lost-runner.sh", run)
        # Lost jobs conclude cancelled; rerun them by id rather than as "failed".
        self.assertIn('gh run rerun --job "${lost[0]}"', run)
        self.assertNotIn("--failed", run)

    def test_qualification_workflows_use_the_ci_runner_images(self):
        # YAML anchors cannot cross files, so the images CI chooses are the one
        # source the other workflows that qualify its systems are held to.
        route = next(step["env"] for step in self.workflow["jobs"]["plan"]["steps"] if step.get("id") == "plan")
        linux, macos, windows = (route[system] for system in ("LINUX", "MACOS", "WINDOWS"))
        load = lambda name: yaml.safe_load((ROOT / ".github/workflows" / name).read_text(encoding="utf-8"))["jobs"]
        nightly = load("nightly.yml")
        self.assertEqual([entry["os"] for entry in nightly["installed"]["strategy"]["matrix"]["include"]], [macos])
        self.assertEqual([entry["os"] for entry in nightly["installed-windows-linux"]["strategy"]["matrix"]["include"]], [linux, windows])
        for name in ("nightly", "result", "report"):
            self.assertEqual(nightly[name]["runs-on"], linux, name)
        self.assertEqual(load("retry-lost-runners.yml")["retry"]["runs-on"], linux)

    def test_release_advisories_gate_publication(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        jobs = workflow["jobs"]
        self.assertIn("release-checks", jobs["publish"]["needs"])
        steps = jobs["release-checks"]["steps"]
        advisory = next(step for step in steps if step.get("with", {}).get("command") == "check advisories")
        self.assertEqual(advisory["if"], "startsWith(github.ref, 'refs/tags/')")
        self.assertFalse(advisory.get("continue-on-error", False))

    def test_scheduled_nightlies_build_only_a_green_head(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        events = workflow.get("on", workflow.get(True))
        self.assertEqual(events["push"], {"tags": ["v*"]})
        # Every cron but the update test chooses a nightly; retries skip real Zotero.
        update_test, retries = "37 4 * * *", "7 8,14,20 * * *"
        self.assertEqual([entry["cron"] for entry in events["schedule"]], ["7 2 * * *", retries, update_test])
        jobs = workflow["jobs"]
        self.assertEqual(jobs["nightly-commit"]["if"], f"github.event_name == 'schedule' && github.event.schedule != '{update_test}'")
        self.assertIn(f"github.event.schedule == '{update_test}'", workflow["concurrency"]["group"])
        self.assertEqual(jobs["zotero"]["if"], f"${{{{ !inputs.update_test && github.event.schedule != '{retries}' }}}}")
        choose = next(step for step in jobs["nightly-commit"]["steps"] if step.get("id") == "choose")
        self.assertEqual(choose["env"]["SHA"], "${{ github.sha }}")
        self.assertLess(choose["run"].index("node scripts/ci-main.mjs"), choose["run"].index("node scripts/publication-guard.mjs nightly"))
        gate = "${{ !cancelled() && !inputs.update_test && (github.event_name != 'schedule' || needs.nightly-commit.outputs.build == 'true') }}"
        self.assertEqual(jobs["notices"]["needs"], "nightly-commit")
        self.assertEqual(jobs["notices"]["if"], gate)
        self.assertEqual(jobs["windows-paste"]["needs"], ["nightly-commit", "tauri"])
        self.assertEqual(jobs["windows-paste"]["if"], gate.replace(" }}", f" && {TAURI_GATE} }}}}"))
        # Reject conflicting Preview options before building. Every package
        # carries the notices folder (#1271), so build also needs its success.
        build_gate = gate.replace("!inputs.update_test", "needs.inputs.result == 'skipped' && !inputs.update_test")
        build_gate = build_gate.replace(" }}", " && needs.notices.result == 'success' }}")
        for target in PREVIEW_MAC:
            self.assertEqual(jobs[f"build-{target}"]["needs"], ["inputs", "nightly-commit", "notices"])
            self.assertEqual(jobs[f"build-{target}"]["if"], build_gate)
        for target in PREVIEW_TAURI:
            self.assertEqual(jobs[f"build-{target}"]["needs"], ["inputs", "nightly-commit", "notices", "tauri"])
            self.assertEqual(jobs[f"build-{target}"]["if"], build_gate.replace(" }}", f" && {TAURI_GATE} }}}}"))
        mac_checks = [f"build-{t}" for t in PREVIEW_MAC] + [f"verify-{t}" for t in PREVIEW_MAC] + ["sbom", "install"]
        tauri_checks = ([f"build-{t}" for t in PREVIEW_TAURI] + [f"verify-{t}" for t in PREVIEW_TAURI]
                        + ["sbom-windows-linux", "install-windows-linux"])
        bridge_checks = ["notices", "verify-tauri-pointer", "sbom-tauri-pointer"]
        self.assertEqual(jobs["nightly"]["needs"], mac_checks + ["tauri"] + tauri_checks + bridge_checks)
        # While paused, a Windows or Linux build must not run at all: its packages
        # would be published under the frozen tauri-nightly.json.
        self.assertEqual(jobs["nightly"]["if"],
                         "${{ !cancelled() && github.ref == 'refs/heads/main' "
                         "&& (github.event_name == 'schedule' || inputs.publish) && "
                         + " && ".join(f"needs.{name}.result == 'success'" for name in mac_checks)
                         + f" && (({TAURI_GATE} && "
                         + " && ".join(f"needs.{name}.result == 'success'" for name in tauri_checks)
                         + ") || (needs.tauri.outputs.build == 'false' && needs.build-linux.result == 'skipped'"
                         + " && needs.build-windows.result == 'skipped'))"
                         + " && ((needs.notices.outputs.tauri_pointer == 'true' && needs.verify-tauri-pointer.result == 'success'"
                         + " && needs.sbom-tauri-pointer.result == 'success') || (needs.notices.outputs.tauri_pointer == 'false'"
                         + " && needs.verify-tauri-pointer.result == 'skipped' && needs.sbom-tauri-pointer.result == 'skipped')) }}")
        self.assertEqual(jobs["verify-tauri-pointer"]["steps"], jobs["verify-linux"]["steps"])
        self.assertEqual(jobs["sbom-tauri-pointer"]["steps"], jobs["sbom"]["steps"])
        # build needs the nightly choice, which a tag skips; anything after build that
        # relied on the implicit success() check would be skipped with it.
        for name in PREVIEW_SIGNERS + PREVIEW_VERIFIERS + ["sbom", "sbom-windows-linux", "install", "install-windows-linux",
                                                           "publish", "stable-feed", "nightly"]:
            self.assertTrue(jobs[name]["if"].startswith("${{ !cancelled() && "), name)
        self.assertEqual(jobs["update-e2e"]["needs"], "tauri")
        self.assertEqual(jobs["update-e2e"]["if"],
                         f"github.ref == 'refs/heads/main' && (github.event.schedule == '37 4 * * *' || inputs.update_test) && {TAURI_GATE}")

    def test_one_switch_pauses_the_tauri_nightly(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        jobs = workflow["jobs"]
        self.assertIn(workflow["env"]["NIGHTLY_TAURI"], (True, False))
        # The switch job runs on every event and forces the Tauri apps on for v tags.
        self.assertNotIn("if", jobs["tauri"])
        self.assertNotIn("needs", jobs["tauri"])
        choose = jobs["tauri"]["steps"][0]["run"]
        self.assertIn('if [[ "$GITHUB_REF" == refs/tags/v* ]]; then build=true; fi', choose)
        # Every Tauri-only job reads the switch, or follows a build that does.
        for name in ["build-linux", "build-windows", "windows-paste", "update-e2e"]:
            self.assertIn(TAURI_GATE, jobs[name]["if"], name)
            self.assertIn("tauri", jobs[name]["needs"], name)
        for name in ["build-macos-intel", "build-apple-silicon"]:
            self.assertNotIn("tauri", jobs[name]["needs"], name)
        # Paused, the pointer decision is a literal false, so the nightly's
        # pointer clause still matches and the pointer jobs are skipped.
        pointer = next(step for step in jobs["notices"]["steps"] if step.get("id") == "tauri-pointer")["run"]
        self.assertIn('if [ "$NIGHTLY_TAURI" != true ]; then\n  needed=false', pointer)
        # Paused, the nightly signs and publishes no Tauri feed and keeps no previous nightly.
        steps = {step["name"]: step for step in jobs["nightly"]["steps"]}
        for name in ["Set up pnpm", "Install the signing tool", "Sign the update packages",
                     "Keep the previous nightly for the update test", "Upload the previous nightly"]:
            self.assertEqual(steps[name]["if"], TAURI_GATE, name)
        self.assertEqual(steps["Replace the nightly pre-release"]["env"]["NIGHTLY_TAURI"], "${{ needs.tauri.outputs.build }}")

    def test_preview_targets_build_sign_and_verify_independently(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        jobs = workflow["jobs"]
        for target, triple in PREVIEW_TARGETS.items():
            with self.subTest(target=target):
                build = f"build-{target}"
                sign = f"sign-{target}"
                verify = f"verify-{target}"
                self.assertEqual(jobs[build]["steps"], jobs["build-linux"]["steps"])
                self.assertEqual(jobs[verify]["steps"], jobs["verify-linux"]["steps"])
                self.assertEqual(jobs[verify]["if"], "${{ !cancelled() && needs." + build + ".result == 'success' }}")
                lane = [build, verify]
                if sign in PREVIEW_SIGNERS:
                    lane.append(sign)
                    self.assertEqual(jobs[sign]["needs"], build)
                    self.assertEqual(jobs[sign]["if"],
                                     "${{ !cancelled() && (github.ref == 'refs/heads/main' || startsWith(github.ref, 'refs/tags/v')) "
                                     "&& vars.MACOS_SIGNING_LEAF != '' && needs." + build + ".result == 'success' }}")
                    self.assertEqual(jobs[sign]["environment"], "macos-signing")
                    self.assertEqual(jobs[sign]["permissions"], jobs["sign-macos-intel"]["permissions"])
                    self.assertEqual(jobs[sign]["steps"], jobs["sign-macos-intel"]["steps"])
                    self.assertEqual(jobs[verify]["needs"], [build, sign])
                    self.assertEqual(jobs[verify]["env"]["SIGNING"], "${{ needs." + sign + ".result }}")
                else:
                    self.assertNotIn(sign, jobs)
                    self.assertEqual(jobs[verify]["needs"], build)
                for name in lane:
                    self.assertEqual([row["target"] for row in jobs[name]["strategy"]["matrix"]["include"]], [triple])

    def test_tagged_native_mac_packages_require_cutover_before_building(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        steps = workflow["jobs"]["build-linux"]["steps"]
        gate_index = next(i for i, step in enumerate(steps) if step.get("name") == "Check native cutover for a tagged release")
        build_index = next(i for i, step in enumerate(steps) if step.get("name") == "Build the native Mac app, bundled CLI and disk image")
        gate = steps[gate_index]
        self.assertLess(gate_index, build_index)
        self.assertEqual(gate["if"], "startsWith(github.ref, 'refs/tags/v') && " + steps[build_index]["if"])
        self.assertEqual(gate["run"], "node scripts/native-parity.mjs --cutover macos")
        self.assertNotIn("continue-on-error", gate)

    def test_nothing_installs_or_publishes_an_unverified_package(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        jobs = workflow["jobs"]
        verify = jobs["verify-linux"]
        run = next(step for step in verify["steps"] if step.get("name") == "Verify every package")["run"]
        self.assertIn("--self-test", run)
        self.assertNotIn("continue-on-error", str(verify))
        # Each consumer names the verification and requires its success explicitly.
        lanes = {"install": PREVIEW_MAC, "install-windows-linux": PREVIEW_TAURI,
                 "publish": list(PREVIEW_TARGETS), "nightly": list(PREVIEW_TARGETS)}
        for name, targets in lanes.items():
            for required in [f"{job}-{target}" for target in targets for job in ("build", "verify")]:
                self.assertIn(required, jobs[name]["needs"], name)
                self.assertIn(f"needs.{required}.result == 'success'", jobs[name]["if"], name)
        self.assertEqual(jobs["install-windows-linux"]["steps"], jobs["install"]["steps"])
        self.assertIn("needs.windows-paste.result == 'success'", jobs["install-windows-linux"]["if"])
        # The verifier holds no secret and writes nothing.
        self.assertNotIn("secrets.", str(verify))
        self.assertNotIn("permissions", verify)
        self.assertEqual(workflow["permissions"], {"contents": "read"})

    def test_sparkle_key_is_used_before_npm_and_verified_appcasts_are_checked_before_upload(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        steps = workflow["jobs"]["nightly"]["steps"]
        positions = {step["name"]: index for index, step in enumerate(steps)}
        signing = positions["Sign and verify the native Mac archives and appcasts"]
        key_steps = [index for index, step in enumerate(steps) if "secrets.SPARKLE_EDDSA_PRIVATE_KEY" in str(step)]
        self.assertEqual(key_steps, [signing])
        for name in ["Set up pnpm", "Install the signing tool", "Sign the update packages"]:
            self.assertLess(signing, positions[name], name)
        publish = steps[positions["Replace the nightly pre-release"]]
        self.assertEqual(publish["env"]["SPARKLE_APPCAST_CHECKSUMS"], "${{ steps.sparkle.outputs.appcast-checksums }}")
        self.assertLess(publish["run"].index("shasum -a 256 feed/appcast-*.xml"),
                        publish["run"].index("scripts/publish-nightly.sh"))

    def test_every_published_package_has_an_attested_sbom(self):
        workflow = yaml.safe_load((ROOT / ".github/workflows/preview.yml").read_text(encoding="utf-8"))
        jobs = workflow["jobs"]
        sbom = jobs["sbom"]
        # Attested on the final bytes, after macOS signing, by a job without secrets.
        self.assertEqual(sbom["needs"], [f"build-{t}" for t in PREVIEW_MAC] + PREVIEW_SIGNERS)
        self.assertEqual(jobs["sbom-windows-linux"]["needs"], [f"build-{t}" for t in PREVIEW_TAURI])
        self.assertEqual(jobs["sbom-windows-linux"]["steps"], sbom["steps"])
        for lane in (sbom, jobs["sbom-windows-linux"]):
            self.assertEqual(lane["permissions"], {"contents": "read", "id-token": "write", "attestations": "write"})
            self.assertNotIn("secrets.", str(lane))
        attests = [step for step in sbom["steps"] if str(step.get("uses", "")).startswith("actions/attest@")]
        self.assertEqual(len(attests), 2)
        self.assertTrue(all("sbom-path" in step["with"] for step in attests))
        targets = [entry["target"] for name in ("sbom", "sbom-windows-linux") for entry in jobs[name]["strategy"]["matrix"]["include"]]
        self.assertEqual(sorted(targets), sorted(PREVIEW_TARGETS.values()))
        for name in ["publish", "nightly"]:
            for lane in ["sbom", "sbom-windows-linux"]:
                self.assertIn(lane, jobs[name]["needs"], name)
                self.assertIn(f"needs.{lane}.result == 'success'", jobs[name]["if"], name)
            runs = "\n".join(step.get("run", "") for step in jobs[name]["steps"])
            self.assertIn("bash scripts/verify-sboms.sh", runs, name)
            # Checked before anything is signed with the update key.
            steps = [step.get("name", "") for step in jobs[name]["steps"]]
            check = next(i for i, step in enumerate(jobs[name]["steps"]) if "verify-sboms" in step.get("run", ""))
            self.assertLess(check, steps.index("Sign the update packages"), name)
        # No new tool or action reaches a job that holds a signing key.
        for name in PREVIEW_SIGNERS + ["publish", "nightly"]:
            uses = {str(step.get("uses", "")).split("@")[0] for step in jobs[name]["steps"] if step.get("uses")}
            self.assertNotIn("actions/attest", uses, name)

    def test_each_ubuntu_installer_restores_its_package_cache_first(self):
        for name, profile in [("rust", "desktop"), ("web", "web")]:
            steps = self.workflow["jobs"][name]["steps"]
            cache_index, cache = next((i, step) for i, step in enumerate(steps) if str(step.get("uses", "")).startswith("actions/cache@"))
            self.assertEqual(cache["with"]["path"], "/var/cache/apt/archives")
            self.assertEqual(cache["with"]["key"], f"apt-${{{{ steps.apt.outputs.os }}}}-{profile}-${{{{ steps.apt.outputs.key }}}}")
            chooser = next(i for i, step in enumerate(steps) if step.get("id") == "apt")
            installer = next(i for i, step in enumerate(steps) if f"bash scripts/ci-ubuntu-deps.sh {profile}" in step.get("run", "").splitlines())
            self.assertLess(chooser, cache_index)
            self.assertLess(cache_index, installer)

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

    def test_workflow_scripts_require_independent_review(self):
        # Read YAML for step boundaries. Within commands, collect literal script
        # paths across shells, including scripts passed as interpreter arguments.
        script = re.compile(
            r"(?<![\w./-])(?:[\w.-]+[/\\])*[\w.-]+\.(?:sh|ps1|py|mjs|cjs|js|swift)(?![\w./-])"
        )
        sources = {}
        for workflow_path in (ROOT / ".github/workflows").glob("*.yml"):
            workflow = yaml.safe_load(workflow_path.read_text(encoding="utf-8"))
            for job in workflow["jobs"].values():
                defaults = job.get("defaults", workflow.get("defaults", {}))
                for step in job.get("steps", []):
                    directory = step.get("working-directory", defaults.get("run", {}).get("working-directory", "."))
                    for name in script.findall(step.get("run", "")):
                        name = name.replace("\\", "/")
                        for base in (ROOT / directory, ROOT):
                            path = (base / name).resolve()
                            if path.is_relative_to(ROOT) and path.is_file():
                                sources.setdefault(path.relative_to(ROOT).as_posix(), set()).add(workflow_path.name)

        # Use the same glob semantics as the gate, including first-match exemptions.
        unguarded = subprocess.run(
            ["node", "--input-type=module", "-e", """
                import { readFileSync } from "node:fs";
                import { isGuarded, parseRules } from "./scripts/review-check.mjs";
                const rules = parseRules(readFileSync(".github/review-paths", "utf8"));
                const paths = JSON.parse(readFileSync(0, "utf8"));
                console.log(JSON.stringify(paths.filter(path => !isGuarded(path, rules))));
            """],
            cwd=ROOT, input=json.dumps(sorted(sources)), text=True, capture_output=True, check=True,
        )
        self.assertEqual(
            {path: sorted(sources[path]) for path in json.loads(unguarded.stdout)}, {},
        )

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

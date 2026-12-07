import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const skip = process.platform === "win32";

// A gh stand-in: records every call, answers issue lists with $ISSUE, job lists
// with $JOBS and annotation reads with $ANNOTATIONS.
function stub(t) {
  const dir = mkdtempSync(join(tmpdir(), "ibis-daily-report-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "gh"), `#!/bin/sh
printf "%s\\n" "$*" >> "$CALLS"
[ "$GH_STATUS" = 0 ] || exit "$GH_STATUS"
case "$*" in
  "issue list"*) echo "$ISSUE";;
  *"/attempts/"*) printf "%b" "$JOBS";;
  *"/annotations"*)
    id=$(printf "%s" "$*" | cut -d / -f 5)
    fixture="$(dirname "$CALLS")/annotations-$id"
    if [ -f "$fixture" ]; then cat "$fixture"; else printf "%b" "$ANNOTATIONS"; fi;;
  *"/compare/"*) echo "$COMPARE";;
esac
while [ "$#" -gt 0 ]; do if [ "$1" = --body-file ]; then cp "$2" "$BODY"; fi; shift; done
`, { mode: 0o755 });
  return dir;
}

function run(dir, script, env = {}) {
  const calls = join(dir, "calls"), summary = join(dir, "summary");
  writeFileSync(calls, "");
  writeFileSync(summary, "");
  const result = spawnSync("bash", [fileURLToPath(new URL(script, import.meta.url))], { encoding: "utf8", env: { ...process.env,
    PATH: `${dir}${delimiter}${process.env.PATH}`, CALLS: calls, BODY: join(dir, "body"), EVENT: "schedule", REF: "refs/heads/main",
    RESULT: "failure", ISSUE: "", GH_STATUS: "0", GITHUB_REPOSITORY: "example/ibis", GITHUB_RUN_ID: "7", GITHUB_RUN_ATTEMPT: "2",
    RUN_URL: "https://example.invalid/runs/7", GITHUB_STEP_SUMMARY: summary, TITLE: "Nightly qualification failing on main",
    SUBJECT: "Nightly 0123456789abcdef0123456789abcdef01234567", JOBS: "", ANNOTATIONS: "", ...env } });
  return { ...result, calls: readFileSync(calls, "utf8"), summary: readFileSync(summary, "utf8"), body: () => readFileSync(join(dir, "body"), "utf8") };
}

test("failed main and daily checks create or update their issue", { skip }, (t) => {
  const dir = stub(t), report = (env) => run(dir, "./ci-daily-report.sh", env);
  const created = report({ MACOS_BUDGET: "" });
  assert.match(created.calls, /issue create .*--title Nightly qualification failing on main/);
  assert.match(created.body(), /^Nightly 0123456789abcdef0123456789abcdef01234567 did not pass on main\..*runs\/7/);
  assert.match(created.body(), /Unavailable.*did not publish a sample/);
  const budget = "255.0 MiB physical footprint across 5 processes (over, 200 MiB budget, footprint). 0.50 idle wake-ups/s.";
  const updated = report({ ISSUE: "42", MACOS_BUDGET: budget });
  assert.match(updated.calls, /issue edit 42/);
  assert.match(updated.calls, /issue reopen 42/);
  assert.doesNotMatch(updated.calls, /issue create|issue comment/);
  assert.ok(updated.body().includes(budget));
  // A check that samples no budget leaves it out of the summary and the issue.
  const source = report({ TITLE: "Daily checks failing on main", SUBJECT: "Commit abc" });
  assert.doesNotMatch(source.body(), /budget/);
  assert.equal(source.summary, "");
  const pushed = report({ EVENT: "push", TITLE: "CI failing on main", SUBJECT: "Commit abc" });
  assert.match(pushed.calls, /issue create .*--title CI failing on main/);
  const passed = report({ RESULT: "success", MACOS_BUDGET: budget });
  assert.equal(passed.calls, "");
  assert.ok(passed.summary.includes(budget));
  assert.equal(report({ GH_STATUS: "17" }).status, 17);
  for (const env of [{ EVENT: "pull_request" }, { EVENT: "merge_group" }, { REF: "refs/heads/feature" }]) {
    const skipped = report({ ...env, MACOS_BUDGET: budget });
    assert.equal(skipped.calls, "");
    assert.equal(skipped.summary, "");
  }
});

test("a passing push closes the push issue only when it contains the failed commit", { skip }, (t) => {
  const dir = stub(t), failed = "a".repeat(40), head = "b".repeat(40);
  const report = (env) => run(dir, "./ci-daily-report.sh", { EVENT: "push", RESULT: "success", TITLE: "CI failing on main",
    SUBJECT: `Commit ${head}`, GITHUB_SHA: head, ISSUE: `42\t${failed}`, ...env });
  for (const COMPARE of ["ahead", "identical"]) {
    const closed = report({ COMPARE });
    assert.equal(closed.status, 0, closed.stderr);
    assert.match(closed.calls, /issue list .*--state open/);
    assert.match(closed.calls, new RegExp(`api repos/example/ibis/compare/${failed}\\.\\.\\.${head}`));
    assert.match(closed.calls, new RegExp(`issue close 42 .*--comment Commit ${head} passed on main`));
  }
  // An older commit that finishes after a newer failure leaves the issue open.
  for (const COMPARE of ["behind", "diverged"]) assert.doesNotMatch(report({ COMPARE }).calls, /issue close/);
  for (const ISSUE of ["", "42\t"]) {
    const none = report({ ISSUE, COMPARE: "ahead" });
    assert.equal(none.status, 0, none.stderr);
    assert.doesNotMatch(none.calls, /compare|issue close/);
  }
  assert.notEqual(report({ GITHUB_SHA: "main", COMPARE: "ahead" }).status, 0);
});

test("a first attempt that only lost a runner leaves the report to its retry", { skip }, (t) => {
  const dir = stub(t), report = (env) => run(dir, "./ci-daily-report.sh", { GITHUB_RUN_ATTEMPT: "1", ...env });
  const lost = report({ JOBS: "11 Installed journey (macos-15)\\n12 Nightly qualification result\\n", ANNOTATIONS: "The job was not acquired by Runner of type hosted even after multiple attempts\\n" });
  assert.equal(lost.status, 0, lost.stderr);
  assert.doesNotMatch(lost.calls, /issue/);
  const failed = report({ JOBS: "11 Installed journey (macos-15)\\n", ANNOTATIONS: "Process completed with exit code 1.\\n" });
  assert.match(failed.calls, /issue create/);
});

test("only a run whose every failure lost its runner is retried, naming the lost jobs", { skip }, (t) => {
  const dir = stub(t), verdict = (env) => {
    const result = run(dir, "./ci-lost-runner.sh", { REPO: "example/ibis", RUN_ID: "7", ATTEMPT: "1", ...env });
    assert.equal(result.status, 0, result.stderr);
    return result.stdout.trim();
  };
  const notAcquired = "The job was not acquired by Runner of type hosted even after multiple attempts\\n";
  // The stand-in gives every job the same annotations, so the result job reads as lost too.
  assert.equal(verdict({ JOBS: "11 Rust and desktop (xcode-27)\\n12 CI result\\n", ANNOTATIONS: notAcquired }), "retry 11 12");
  assert.equal(verdict({ JOBS: "11 Rust and desktop (xcode-27)\\n", ANNOTATIONS: "The self-hosted runner lost communication with the server.\\n" }), "retry 11");
  assert.equal(verdict({ JOBS: "11 Rust and desktop (xcode-27)\\n", ANNOTATIONS: "Process completed with exit code 101.\\n" }), "keep");
  assert.equal(verdict({ JOBS: "12 CI result\\n", ANNOTATIONS: "A CI job did not pass.\\n" }), "keep");
  assert.equal(verdict({ JOBS: "" }), "keep");
  const asked = run(dir, "./ci-lost-runner.sh", { REPO: "example/ibis", RUN_ID: "7", ATTEMPT: "1", JOBS: "11 Fuzz\\n", ANNOTATIONS: notAcquired }).calls;
  assert.match(asked, /repos\/example\/ibis\/actions\/runs\/7\/attempts\/1\/jobs/);
  assert.match(asked, /--paginate repos\/example\/ibis\/check-runs\/11\/annotations\?per_page=100/);
});

test("Nightly runner recovery recognizes an SBOM gate blocked by its own lost signer", { skip }, (t) => {
  const dir = stub(t), intel = "macOS (Intel)", arm = "macOS (Apple silicon)";
  const abandoned = "The job was not acquired by Runner of type hosted even after multiple attempts\n";
  const downstream = "macOS signing ended with abandoned; its packages get no SBOM attestation.\n";
  const stepFailed = "Process completed with exit code 1.\n";
  const annotations = (id, message) => writeFileSync(join(dir, "annotations-" + id), message);
  const verdict = (jobs, env = {}) => {
    const result = run(dir, "./ci-lost-runner.sh", { REPO: "example/ibis", RUN_ID: "7", ATTEMPT: "1",
      WORKFLOW_PATH: ".github/workflows/preview.yml", JOBS: jobs.join("\\n") + "\\n", ...env });
    assert.equal(result.status, 0, result.stderr);
    return result.stdout.trim();
  };
  annotations(11, abandoned);
  annotations(12, abandoned);
  annotations(13, downstream + stepFailed);
  annotations(14, downstream + stepFailed);
  const failures = [`13 Attest SBOMs (${intel})`, `11 Sign (${intel})`, `12 Sign (${arm})`, `14 Attest SBOMs (${arm})`];
  assert.equal(verdict(failures), "retry 11 12");
  assert.equal(verdict(failures, { WORKFLOW_PATH: ".github/workflows/ci.yml" }), "keep");
  assert.equal(verdict(failures.filter(job => !job.startsWith("12 "))), "keep");
  annotations(12, stepFailed);
  assert.equal(verdict(failures), "keep");
  annotations(12, "The self-hosted runner lost communication with the server.\n");
  assert.equal(verdict(failures.filter(job => !job.startsWith("14 "))), "keep");
  annotations(12, abandoned);
  annotations(14, stepFailed);
  assert.equal(verdict(failures), "keep");
});

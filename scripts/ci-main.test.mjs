import assert from "node:assert/strict";
import { test } from "node:test";
import { requireMainCi } from "./ci-main.mjs";
const sha = "a".repeat(40), newer = "b".repeat(40), repo = "example/ibis";
const run = { event: "merge_group", head_branch: `gh-readonly-queue/main/pr-1-${newer}`, head_sha: sha,
  head_repository: { full_name: repo }, status: "completed", conclusion: "success" };
const reader = (result) => (path) => {
  assert.equal(path, `actions/workflows/ci.yml/runs?event=merge_group&head_sha=${sha}&status=success&per_page=20`);
  return result;
};
test("nightly needs the merge queue's successful CI for its own commit", () => {
  requireMainCi(repo, sha, reader({ workflow_runs: [run] }));
  requireMainCi(repo, sha, reader({ workflow_runs: [{ ...run, conclusion: "failure" }, run] }));
  for (const change of [{ head_sha: newer }, { event: "push" }, { event: "pull_request" }, { head_branch: "main" },
    { head_branch: "gh-readonly-queue/other/pr-1" }, { head_branch: null }, { head_repository: { full_name: "fork/ibis" } },
    { head_repository: null }, { status: "in_progress" }, ...["failure", "cancelled", "neutral", null].map((conclusion) => ({ conclusion }))]) {
    assert.throws(() => requireMainCi(repo, sha, reader({ workflow_runs: [{ ...run, ...change }] })), /not passed/);
  }
  for (const invalid of [undefined, null, {}, { workflow_runs: [] }, { workflow_runs: [null] }]) {
    assert.throws(() => requireMainCi(repo, sha, reader(invalid)), /not passed/);
  }
  assert.throws(() => requireMainCi(repo, "main", reader({})), /Invalid/);
  assert.throws(() => requireMainCi(repo, sha, () => { throw Error("API failed"); }), /API failed/);
});

import assert from "node:assert/strict";
import { test } from "node:test";
import { requireMergeQueueCi } from "./ci-main.mjs";

const repo = "example/ibis";
const base = "a".repeat(40);
const head = "b".repeat(40);
const queueRun = {
  id: 1234, event: "merge_group", status: "completed", conclusion: "success",
  path: ".github/workflows/ci.yml", head_sha: head,
  head_branch: `gh-readonly-queue/main/pr-56-${base}`,
  repository: { full_name: repo }, head_repository: { full_name: repo },
};
const response = (run) => ({ total_count: 1, workflow_runs: [run] });

test("the CI workflow qualifies the same repository's exact main queue commit and base", () => {
  assert.equal(requireMergeQueueCi(repo, head, base, (path) => {
    assert.equal(path, `repos/${repo}/actions/workflows/ci.yml/runs?event=merge_group&head_sha=${head}&per_page=1`);
    return response(queueRun);
  }), 1234);
});

test("absent, ambiguous or mismatched queue proof does not qualify", () => {
  const mismatches = [
    { id: "1234" }, { id: 0 }, { event: "push" }, { status: "in_progress" },
    { conclusion: "failure" }, { conclusion: null }, { conclusion: "cancelled" },
    { path: ".github/workflows/other.yml" }, { head_sha: base },
    { head_branch: [queueRun.head_branch] }, { head_branch: `gh-readonly-queue/other/pr-56-${base}` },
    { head_branch: `gh-readonly-queue/main/pr-56-${head}` },
    { repository: { full_name: "another/ibis" } }, { head_repository: null },
  ];
  const invalid = [
    null, {}, { total_count: 0, workflow_runs: [] }, { total_count: 2, workflow_runs: [queueRun] },
    response(null), ...mismatches.map((change) => response({ ...queueRun, ...change })),
  ];
  for (const proof of invalid) {
    assert.throws(() => requireMergeQueueCi(repo, head, base, () => proof), /Merge queue CI has not passed/, JSON.stringify(proof));
  }
});

test("invalid caller inputs and a failed GitHub request cannot qualify a release", () => {
  for (const [repository, sha, expectedBase] of [["elsewhere", head, base], [repo, "main", base], [repo, head, "main"], [repo, head, head]]) {
    assert.throws(() => requireMergeQueueCi(repository, sha, expectedBase, () => response(queueRun)), /Invalid/);
  }
  assert.throws(() => requireMergeQueueCi(repo, head, base, () => { throw new Error("API unavailable"); }), /API unavailable/);
});

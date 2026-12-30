import assert from "node:assert/strict";
import test from "node:test";
import { prepareRelease } from "./prepare-release.mjs";

const sha = "0123456789abcdef0123456789abcdef01234567";
const repo = "repos/example/ibis";
const latest = `${repo}/releases/latest`;
const tags = `${repo}/git/matching-refs/tags/v0.10.0`;
const runs = `${repo}/actions/workflows/ci.yml/runs?branch=main&event=push&head_sha=${sha}&per_page=1`;
const jobs = `${repo}/actions/runs/42/attempts/2/jobs?per_page=100`;
const statuses = `${repo}/commits/${sha}/status`;
const run = { id: 42, run_attempt: 2, head_sha: sha, status: "completed", conclusion: "success" };
const checks = { name: "Checks", status: "completed", conclusion: "success" };
const now = new Date("2026-12-27T12:34:56Z");

function prepare(env = {}, responses = {}, gaps = "# Nothing is missing.\n") {
  const input = { GITHUB_REF: "refs/heads/main", GITHUB_SHA: sha, GITHUB_REPOSITORY: "example/ibis",
    PLATFORMS: "mac,windows,linux", VERSION: "0.10.0", ...env };
  const replies = { [latest]: { tag_name: "v0.9.0" }, [tags]: [], [runs]: { workflow_runs: [run] },
    [jobs]: { jobs: [checks] }, [statuses]: { statuses: [{ context: "Mac", state: "success" }] }, ...responses };
  return prepareRelease(input, endpoint => {
    assert.ok(Object.hasOwn(replies, endpoint), endpoint);
    if (replies[endpoint] instanceof Error) throw replies[endpoint];
    return replies[endpoint];
  }, gaps, now);
}

test("numbered release uses every platform and compares version components as numbers", () => {
  const output = prepare({}, { [tags]: [{ ref: "refs/tags/v0.10.01" }] });
  assert.deepEqual(JSON.parse(output.matrix).include, [
    { platform: "mac", runner: "xcode-27" },
    { platform: "windows", runner: "windows-2025" },
    { platform: "linux", runner: "ubuntu-26.04" },
  ]);
  assert.deepEqual({ ...output, matrix: undefined }, {
    matrix: undefined, version: "0.10.0", build: "0.10.0", stamp: "20261227123456",
    tag: "v0.10.0", channel: "stable", mac: true,
  });
});

test("an explicit partial Nightly only reads the latest numbered release", () => {
  const input = { GITHUB_REF: "refs/heads/main", GITHUB_SHA: sha, GITHUB_REPOSITORY: "example/ibis",
    PLATFORMS: " linux, windows ", VERSION: " " };
  const output = prepareRelease(input, endpoint => {
    assert.equal(endpoint, latest);
    return { tag_name: "v0.9.0" };
  }, "windows lamp\n", now);
  assert.deepEqual(JSON.parse(output.matrix).include.map(({ platform }) => platform), ["linux", "windows"]);
  assert.equal(output.channel, "nightly");
  assert.equal(output.tag, "nightly-20261227123456");
  assert.equal(output.build, "0.9.1-nightly.20261227123456+0123456");
  assert.equal(output.mac, false);
});

test("refuses wrong branches, invalid versions and invalid or incomplete platform lists", () => {
  assert.throws(() => prepare({ GITHUB_REF: "refs/heads/dev" }), /on main/);
  assert.throws(() => prepare({ VERSION: "0.10.0-preview" }), /Version must be X.Y.Z/);
  for (const PLATFORMS of ["", "mac,mac,linux", "mac,windows,other", "mac,windows,linux,"]) {
    assert.throws(() => prepare({ PLATFORMS }), /without repeats/);
  }
  assert.throws(() => prepare({ PLATFORMS: "mac,linux" }), /must include/);
});

test("refuses a numbered release while one system lacks what another has", () => {
  assert.throws(() => prepare({}, {}, "# Gaps\n\nwindows lamp\n"), /still lacks[^]*windows lamp$/);
});

test("refuses equal or lower versions and an existing exact tag", () => {
  for (const VERSION of ["0.9.0", "0.8.99", "0.9.0 "]) {
    assert.throws(() => prepare({ VERSION }), /newer than v0.9.0/);
  }
  assert.throws(() => prepare({}, { [tags]: [{ ref: "refs/tags/v0.10.0" }] }), /already exists/);
});

test("refuses missing, pending, cancelled or differently scoped CI runs", () => {
  for (const workflow_runs of [[], [{ ...run, head_sha: "a".repeat(40) }]]) {
    assert.throws(() => prepare({}, { [runs]: { workflow_runs } }), /has not tested/);
  }
  for (const update of [{ status: "queued", conclusion: null }, { conclusion: "cancelled" }]) {
    assert.throws(() => prepare({}, { [runs]: { workflow_runs: [{ ...run, ...update }] } }), /Wait for it/);
  }
});

test("the Checks result must come from the latest attempt and pass", () => {
  for (const attemptJobs of [[], [{ ...checks, conclusion: "failure" }]]) {
    assert.throws(() => prepare({}, { [jobs]: { jobs: attemptJobs } }), /Complete CI/);
  }
});

test("passing Checks alone cannot admit a numbered release with no passing Mac status", () => {
  for (const results of [[], [{ context: "Mac", state: "pending" }], [{ context: "Mac", state: "failure" }]]) {
    assert.throws(() => prepare({}, { [statuses]: { statuses: results } }), /Mac status.*check main/);
  }
});

test("a GitHub read failure blocks the request", () => {
  assert.throws(() => prepare({}, { [tags]: new Error("API unavailable") }), /API unavailable/);
});

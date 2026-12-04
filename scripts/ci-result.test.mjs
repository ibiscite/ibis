import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./ci-result.sh", import.meta.url));
const jobs = ["rust", "csl", "release"];
const selected = (results = {}) => jobs.map((name) => `${name}:${results[name] ?? "true:success"}`).join(" ");
const check = (env, expected) => {
  const result = spawnSync("bash", [script], { encoding: "utf8", timeout: 5000,
    env: { ...process.env, EVENT: "push", RESULTS: Array(3).fill("success").join(" "), SELECTED: selected(), WORKSPACE: "true", QUALIFICATION: "skipped", ...env } });
  assert.equal(result.status, expected, `${JSON.stringify(env)}: ${result.stdout}${result.stderr}`);
};

test("every job must pass; daily qualification cannot skip or fail", () => {
  for (const EVENT of ["push", "pull_request", "merge_group", "schedule", "workflow_dispatch"]) {
    const daily = ["schedule", "workflow_dispatch"].includes(EVENT);
    const env = { EVENT, QUALIFICATION: !daily ? "skipped" : "success",
      SELECTED: selected(["pull_request", "merge_group"].includes(EVENT) ? { release: "false:skipped" } : {}) };
    check(env, 0);
    for (const state of ["failure", "cancelled", "skipped", "unavailable", ""]) {
      for (let i = 0; i < 3; i++) {
        const results = Array(3).fill("success"); results[i] = state;
        check({ ...env, RESULTS: results.join(" ") }, 1);
      }
      if (daily) check({ ...env, QUALIFICATION: state }, 1);
    }
  }
  check({ EVENT: "issues" }, 1);
  for (const count of [2, 4]) check({ RESULTS: Array(count).fill("success").join(" ") }, 1);
});

test("a planned job passes only as selected-and-succeeded or not-selected-and-skipped", () => {
  for (const rust of ["true:success", "false:skipped"]) {
    check({ EVENT: "pull_request", SELECTED: selected({ rust, csl: "false:skipped", release: "false:skipped" }), WORKSPACE: "false" }, 0);
  }
  for (const bad of ["true:skipped", "true:cancelled", "true:failure", "false:success", "false:failure", ":skipped", ":success", "true:", "maybe:success"]) {
    for (const job of jobs) check({ EVENT: "pull_request", SELECTED: selected({ [job]: bad }) }, 1);
  }
  for (const SELECTED of ["", selected().split(" ").slice(0, 2).join(" "), selected().replace("csl:", "web:"), selected().split(" ").reverse().join(" "), selected().replace("csl:", "rust:")]) {
    check({ EVENT: "pull_request", SELECTED }, 1);
  }
});

test("workspace checks require Rust, and daily events select everything", () => {
  for (const WORKSPACE of ["", "unknown"]) check({ EVENT: "pull_request", WORKSPACE }, 1);
  check({ EVENT: "pull_request", SELECTED: selected({ rust: "false:skipped" }) }, 1);
  for (const EVENT of ["schedule", "workflow_dispatch"]) {
    const env = { EVENT, QUALIFICATION: "success" };
    check({ ...env, WORKSPACE: "false" }, 1);
    for (const job of jobs) check({ ...env, SELECTED: selected({ [job]: "false:skipped" }) }, 1);
  }
});

test("incremental events may skip all planned jobs, and release stays off the merge path", () => {
  const skipAll = selected(Object.fromEntries(jobs.map((job) => [job, "false:skipped"])));
  for (const EVENT of ["pull_request", "merge_group", "push"]) {
    check({ EVENT, SELECTED: skipAll, WORKSPACE: "false" }, 0);
    check({ EVENT, SELECTED: selected({ release: "false:skipped" }) }, EVENT === "push" ? 1 : 0);
    check({ EVENT, SELECTED: selected() }, EVENT === "push" ? 0 : 1);
  }
});

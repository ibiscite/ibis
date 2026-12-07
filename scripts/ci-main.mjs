// The caller supplies the independently known main commit and its expected queue base.
// The workflow listing describes a run's latest attempt. Multiple runs are ambiguous.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const SHA = /^[0-9a-f]{40}$/;
const MAIN_QUEUE = /^gh-readonly-queue\/main\/pr-[1-9][0-9]*-([0-9a-f]{40})$/;

function readQueueRuns(path) {
  const result = spawnSync("gh", ["api", path], { encoding: "utf8", timeout: 10_000, maxBuffer: 1024 * 1024 });
  if (result.status !== 0) throw new Error("Merge queue CI lookup unavailable");
  try { return JSON.parse(result.stdout); }
  catch { throw new Error("Merge queue CI response unreadable"); }
}

export function requireMergeQueueCi(repository, sha, base, read = readQueueRuns) {
  if (typeof repository !== "string" || !/^[\w-]+\/[\w.-]+$/.test(repository)
    || typeof sha !== "string" || !SHA.test(sha) || typeof base !== "string" || !SHA.test(base) || sha === base) {
    throw new Error("Invalid repository, candidate SHA or queue base");
  }
  const { total_count, workflow_runs: runs } = read(
    `repos/${repository}/actions/workflows/ci.yml/runs?event=merge_group&head_sha=${sha}&per_page=1`,
  ) ?? {};
  const run = Array.isArray(runs) && runs.length === 1 ? runs[0] : null;
  if (total_count !== 1 || !run || !Number.isSafeInteger(run.id) || run.id < 1
    || run.path !== ".github/workflows/ci.yml" || run.event !== "merge_group" || run.head_sha !== sha
    || run.status !== "completed" || run.conclusion !== "success"
    || run.repository?.full_name !== repository || run.head_repository?.full_name !== repository
    || typeof run.head_branch !== "string" || MAIN_QUEUE.exec(run.head_branch)?.[1] !== base) {
    throw new Error("Merge queue CI has not passed for this main commit and base");
  }
  return run.id;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    const id = requireMergeQueueCi(process.env.REPO, process.env.SHA, process.env.BASE_SHA);
    console.log(`Merge queue CI run ${id} passed`);
  } catch (error) {
    console.error(`::error::${error.message}`);
    process.exitCode = 1;
  }
}

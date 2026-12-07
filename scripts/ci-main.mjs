// Nightly publication needs the merge queue's successful CI for its own
// commit: the queue tests the exact commit that then lands on main, so main
// runs no CI of its own. A commit that reached main any other way is never
// published. Missing, pending or unreadable evidence never authorizes
// replacing downloads.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

export function requireMainCi(repository, sha, read = (path) => {
  const result = spawnSync("gh", ["api", `repos/${repository}/${path}`], { encoding: "utf8", timeout: 60_000, maxBuffer: 1024 * 1024 });
  if (result.status !== 0) throw new Error("CI lookup unavailable (infrastructure)");
  return JSON.parse(result.stdout);
}) {
  if (!/^[\w.-]+\/[\w.-]+$/.test(repository ?? "") || !/^[a-f0-9]{40}$/.test(sha ?? "")) throw new Error("Invalid repository or candidate SHA");
  const runs = read(`actions/workflows/ci.yml/runs?event=merge_group&head_sha=${sha}&status=success&per_page=20`)?.workflow_runs;
  const qualified = Array.isArray(runs) && runs.some((run) => run?.event === "merge_group" && run.head_sha === sha
    && typeof run.head_branch === "string" && run.head_branch.startsWith("gh-readonly-queue/main/")
    && run.head_repository?.full_name === repository && run.status === "completed" && run.conclusion === "success");
  if (!qualified) throw new Error("The merge queue's CI has not passed for this commit; the preceding nightly stays");
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try { requireMainCi(process.env.REPO, process.env.SHA); console.log("Merge queue CI: passed"); }
  catch (error) { console.error(`::error::${error.message}`); process.exitCode = 1; }
}

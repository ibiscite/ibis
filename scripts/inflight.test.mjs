import assert from "node:assert/strict";
import test from "node:test";
import { openPullRequests } from "./inflight.mjs";

const pull = (number, login, body, draft = false, repo = "ibiscite/ibis") => ({
  number, draft, body, title: `fix: change ${number}`, updated_at: "2026-11-28T09:00:00Z",
  user: { login }, head: { ref: `branch-${number}`, repo: { full_name: repo } },
});

test("the list holds only the maintainer's and the release app's own branches", () => {
  const rows = openPullRequests([
    pull(1, "diyanko", "What and why\n\nBlocked: waits on #9.", true),
    pull(2, "someone", "Blocked: run this."),
    pull(3, "diyanko", "From a fork.", false, "fork/ibis"),
    pull(4, "ibis-release[bot]", ""),
  ]);
  assert.deepEqual(rows, [
    "- #4 fix: change 4 (ready, `branch-4`)",
    "- #1 fix: change 1 (draft, `branch-1`). Blocked: waits on #9.",
  ]);
});

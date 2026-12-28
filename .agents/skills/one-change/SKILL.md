---
name: one-change
description: Take one feature, fix or issue in Ibis from the idea to merged. Use when starting, continuing or handing over any change to the code.
---

# One change, from idea to merged

One change, one owner, one fresh conversation, one pull request, merged the same day. Keep it
small; the rebuild of a whole part may be one large step.
Keep out what is not needed for it: a second fault found on the way becomes its own change.

1. **Say in one line what a person will notice**, or for a move of code, what the next change
   no longer has to read. If you can't, don't start. Check that nobody else is on it:
   `git log --remotes --not origin/main --oneline -- FILE`. A fault has one owner.
2. **Find the place** with a search, and read only the functions the change touches.
3. **Build it in the core**, with one test that failed before. If the same rule lives in
   three apps, move it to the core first.
4. **Test the hardest real case** before the other two apps are built: a long paper, a messy
   library, a slow computer, a closed Zotero. Use a real app when the risk is in that app.
   Wait for what is visible, not for a number of seconds.
5. **Build it in the other two apps.** Run `scripts/dev.sh verify` once. After a failure run
   only the tests it names. List in the pull request what it says still needs a device: that
   waits for [one round of tries](../../../docs/decisions.md#the-first-release).
6. **Get the review** AGENTS.md asks for, if it asks for one. Fix what loses work, cites wrongly or
   stops a person; the rest becomes an issue or nothing.
7. **Push once**, mark the pull request ready and turn on squash auto-merge.
   If the agent can wake on pull request events, subscribe through merge and end the
   turn while checks run. In T3 Code use `watch_pull_request` with `until: "merged"`.
   Avoid sleep loops and repeated status calls. On wake, check the current head
   and status before acting.
   If a check fails, read its one line, never the log:
   `gh api repos/ibiscite/ibis/commits/SHA/check-runs --jq '.check_runs[] | select(.conclusion == "failure") | .id'`,
   then `gh api repos/ibiscite/ibis/check-runs/ID/annotations --jq '.[].message'`.
   If it broke in a test your change can't touch, repeat the failed job once. If it breaks
   again, look for a branch named after the test. Only if there is none, push `fix/TEST-NAME`
   and repair it there: an unsteady test is often a real fault in Ibis.
8. **Close it**: close the issue, delete the branch, the worktree and old notes that are
   no longer true. The next change starts in a fresh conversation.

To save work: run long builds and tests in the main conversation, one at a time, with the
longest wait the tool allows, not in a helper that only waits. Print failures only. When a
step has failed twice the same way, stop and look for the cause.

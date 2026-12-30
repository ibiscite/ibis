---
name: one-change
description: Take one feature, fix or issue in Ibis from the idea to merged. Use when starting, continuing or handing over any change to the code.
---

# One change, from idea to merged

One change, one owner, one pull request, merged the same day. Work that another branch will
land stays a branch without a pull request, or GitHub tests it twice. A second fault found on
the way becomes its own change.

1. **Say in one line what a person will notice**, or for a move of code, what the next change
   no longer has to read. If you can't, don't start. Check that nobody else is on it:
   `git log --remotes --not origin/main --oneline -- FILE`. A fault has one owner.
2. **Find the place** with a search, and read only the functions the change touches.
3. **Build it in the core**, with one test that failed before. If the same rule lives in
   three apps, move it to the core first.
4. **Test the hardest real case** before the other two apps are built: a long paper, a messy
   library, a slow computer, a closed Zotero. Use a real app when the risk is in that app.
   Wait for what is visible, not for a number of seconds.
5. **Build it in the other two apps.** An idea may start hidden on one system. It is on all three
   before it is shown. Run `scripts/dev.sh verify` once. After a failure run
   only the tests it names. List in the pull request what it says still needs a device: that
   waits for [one round of tries](../../../docs/decisions.md#the-first-release).
6. **Get the review** AGENTS.md asks for, if it asks for one. Fix what loses work, cites wrongly or
   stops a person; the rest becomes an issue or nothing.
7. **Check [credit](../../../CONTRIBUTING.md#giving-credit)** against the original work. Keep source links,
   notices and agreed credits in the right place through squash and publication.
   **Push once**, mark the pull request ready and turn on squash auto-merge.
   Let pull request events wake you instead of asking for the status in a loop.
   If a check fails, read its one line first, and the log when that doesn't name the cause:
   `gh api repos/ibiscite/ibis/commits/SHA/check-runs --jq '.check_runs[] | select(.conclusion == "failure") | .id'`,
   then `gh api repos/ibiscite/ibis/check-runs/ID/annotations --jq '.[].message'`.
   Repeat a job only when the cause lies outside Ibis, such as a server that didn't answer.
   An unsteady test is often a real fault in Ibis: repair it on `fix/TEST-NAME`, unless that
   branch exists.
8. **Close it**: close the issue, delete the branch, the worktree and notes that are no
   longer true.

When a step has failed twice the same way, stop and look for the cause.

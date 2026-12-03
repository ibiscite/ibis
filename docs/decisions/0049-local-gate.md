# 0049 Hosted CI gates merges

Decided by the maintainer on 2026-11-14 and last changed on 2026-12-02.

Hosted **CI result**, **Pull request conventions** and **Review gate** are the required checks
on main, with no up-to-date requirement. Development is local first
(2026-11-28): work is proved on the machine in front of the agent with
`scripts/check.sh`, which runs the commands CI's own jobs call, and CI is never
waited on. While main is red, only fixes and reverts land.

A merge queue is approved for after M0
([0073](0073-milestones-and-zotero-documents.md)). After activation, passing PRs
enter the queue and the required checks run on the merge group before GitHub
squash-merges it. Main push and scheduled checks continue. See
[testing › Where checks run](../testing.md#where-checks-run).

# 0049 Hosted CI and the merge queue gate merges

Decided by the maintainer on 2026-11-14 and last changed on 2026-12-03.

Hosted **CI result** and **Pull request conventions**, run on the pull request
and again on the merge group, decide whether a change merges. Agents run
focused checks for what they change, push in batches and arm auto-merge; no
one runs the full suite on the shared Mac or waits on CI. While main is red,
only fixes and reverts land.

See [development](../development.md#the-local-first-loop) for the procedure
and [testing](../testing.md#where-checks-run) for the check selection.

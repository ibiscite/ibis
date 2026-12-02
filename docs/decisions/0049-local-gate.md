# 0049 Hosted CI gates merges

Decided by the maintainer on 2026-11-14 and last changed on 2026-11-30.

Hosted **CI result** and **Pull request conventions** are required on main,
with no merge queue. [0073](0073-milestones-and-zotero-documents.md) approves a
merge queue for after the flaky Mac jobs are fixed; it is not on yet, and this
procedure stands until it is.
Development is local first (2026-11-28): work is built and proved on the
machine in front of the agent, pushed in batches, and CI is never waited on.
`scripts/check.sh` holds the commands of CI's checks; CI's jobs call it, and on
a machine it runs the parts CI would select for the branch. `scripts/land.sh`
runs or reuses the check, pushes the branch and requests squash auto-merge.
A pull request merges once both required checks pass without an up-to-date
requirement. Main's push CI checks the combined commit. Local machines are
for speed and native checks.

- **What a pull request runs.** `scripts/ci-plan.mjs` maps each changed path to
  a crate (and every crate that depends on it, from `cargo metadata`), the
  interface or prose; any other path, anything generated or shared, and anything
  it cannot read selects the full suite. **CI result** passes only if every
  selected job passed and every other planned job was skipped. Release checks
  run on a pull request only when a workspace crate changes. A newer push
  cancels the pull request’s superseded build. The conventions workflow
  revalidates edited titles independently of the build.
- **Every system, every time.** The Rust tests run on macOS, Windows and Linux
  whenever they are selected. Pull request checks use GitHub-hosted runners.
  `RUNNERS` can select the optional macOS runner for pushes, schedules and
  manual dispatches on `main`. See the [runner setup](../testing.md#where-checks-run).
- **Main and schedules run everything**, as do manual runs and the repository
  variable `CI_SELECTION=full`. The next push to a pull request carrying
  `ci:full` runs the full suite. Daily and manual runs add the heavy
  qualification jobs.
- **A red main is repaired first.** While main's latest push CI failed,
  `land.sh` lands only `fix` or `revert` titles. One nightly a day is built from
  main's head once its push CI passed; pushes to main publish nothing, and a red
  main keeps the previous nightly.
- **Guarded paths need an independent review.** `land.sh` will not request the
  merge of a change to workflows, scripts, packaging code, updaters or app
  permissions without a recorded review of its exact head. Package jobs call
  helpers transitively, so new files under `scripts/` inherit the review guard.

# Development

How to work on Ibis day to day: one way to work for every agent and machine,
how agents work in parallel, the local-first loop, one command per job, the machines it runs on, the landing
pitfalls that have cost a round, and how to work with the maintainer. Rules are in [AGENTS.md](../AGENTS.md); what each check proves is
in [testing](testing.md).

## Set up once

Use `rust-toolchain.toml`, Node 26 and the pnpm version in
`apps/desktop/package.json`. The local gate installs the locked desktop
dependencies when the change affects the desktop. For Tauri development, run
`bash scripts/check.sh desktop-deps` in the worktree. System packages per platform
are in [CONTRIBUTING.md](../CONTRIBUTING.md#setup). In a Linux cloud session,
`bash scripts/cloud-setup.sh` installs what the desktop crate needs.

## One way to work, everywhere

The same steps hold in a cloud session, on the maintainer's machines and for
any agent in any app, so several agents can work at once and any of them can
resume where another stopped.

1. **Pick.** The tracking issue's **Backlog** lists ready issues by area, in
   order. Run `git fetch origin --prune` and `node scripts/inflight.mjs` (the
   open pull requests with their handoffs, this checkout's worktrees and local
   branches whose remote branch is gone), then take the first issue in your
   area that no open pull request claims:
   `gh api -X GET search/issues -f q='repo:ibiscite/ibis is:issue is:open -linked:pr label:area:mac-app' --jq '.items[] | "#\(.number) \(.title)"'`
   lists the unclaimed ones. Continue an open pull request on its own branch
   rather than starting a second one. Work no issue describes gets an issue
   first, written as a brief like [#2417](https://github.com/ibiscite/ibis/issues/2417):
   outcome, done when, the paths it touches, the check, what it depends on and
   its design.
2. **Claim.** One issue is one branch from `origin/main`, one worktree and one
   pull request, opened as a draft straight away with `Closes #N` in its body:
   `bash scripts/land.sh start NAME N`, which makes the worktree in
   `.worktrees/NAME` inside the checkout, ignored by Git. That link is the
   claim, and GitHub shows it on the issue. Where the agent's app names the branch (cloud
   sessions use `claude/…`), keep that name and open the draft with `gh api`.
   Titles are Conventional Commits.
3. **Build** in the local-first loop below, inside the paths the issue names.
4. **Hand off on every push or pause.** The pull request keeps the template's
   **Handoff** line current: what is left, the next command, any blocker, or
   "nothing left". The open pull request list is the live view.
   The tracking issue's **Waiting** section records what waits on the maintainer, a
   machine or a review.
5. **Finish.** After the merge, `bash scripts/land.sh end NAME` finds the
   worktree by branch and removes both; GitHub deletes the merged branch and
   closes the issue. Run `bash scripts/land.sh end --merged` to retire clean
   linked worktrees whose exact heads have merged into `main`. Cleanup preserves
   `.local/` data, nested worktrees and ongoing Git operations. Close a
   superseded pull request with a link to its replacement. If work outgrows
   its issue, land the finished part and file a new Backlog issue for the rest.

## Working in parallel

Agents run at the same time on different issues. Two rules keep them out of
each other's way: an issue stays inside its area's paths, and the few files
every area touches follow one rule each.

### Areas

| Area and label | Paths | Read first | Focused check |
| --- | --- | --- | --- |
| Mac app, `area:mac-app` | `native/macos/`, `crates/ibis-native-ffi/` | [native/macos](../native/macos/README.md), [macOS design](design/macos.md) | `bash scripts/native-macos.sh test` (Mac) |
| Engine, `area:core` | `crates/ibis-engine/`, `crates/ibis-core/`, `crates/ibis-os/` | [architecture](architecture.md) | `cargo test -p ibis-engine --locked FILTER` |
| Sources, `area:zotero` | `crates/ibis-sources/` | [source adapters](source-adapters.md) | `cargo test -p ibis-sources --locked FILTER` |
| Formatting, `area:formatting` | `crates/ibis-csl/` | [architecture › Citations](architecture.md#citations) | `cargo test -p ibis-csl --locked FILTER` |
| Command line and agents, `area:cli` | `crates/ibis-cli/`, `plugins/` | [CLI](cli.md), [agents](agents.md) | `cargo test -p ibis --locked FILTER` |
| Tauri app, fixes only, `area:desktop` | `apps/desktop/`, `crates/ibis-native/` | [design](design.md) | `pnpm -C apps/desktop exec vitest run FILE --maxWorkers=1` |
| Website and docs, `type:docs` | `website/`, `docs/` | [design › Brand and website](design.md#brand-and-website) | `node website/build.mjs` |
| Release and CI, `area:infra` | `.github/`, `scripts/`, packaging | [RELEASING](../RELEASING.md), [testing](testing.md) | the script's own test |

A feature that needs the engine and a shell is one issue and one pull request
(AGENTS.md › Working). When the engine half is large, it is its own issue that
the shell issue names under **Depends on**, so two agents can take them in
order.

### Shared files

| Files | Rule |
| --- | --- |
| Generated: every path in `OUTPUTS` in `scripts/generated-paths.mjs` (the generated sections only of `docs/cli.md`) and `docs/native-parity.md` | Never edit or hand-merge. After merging `origin/main`, run `node scripts/gen.mjs`. |
| `Cargo.lock`, `apps/desktop/pnpm-lock.yaml` | On a conflict take main's copy, then let `cargo` or `pnpm install` update it. |
| `locales/*.ftl` | Add messages inside the section your feature belongs to, never at the end of the file. |
| `docs/decisions.md` and `docs/decisions/` | A new decision takes the next free number when it merges; the later of two pull requests renumbers. |
| `PickerView.swift`, `PickerStore.swift`, `SettingsWindow.swift` | Most Mac features meet here. Put the feature in its own file (a view, a store extension, a panel) and keep the edit here to the line that calls it. |
| `CHANGELOG.md`, `version.txt` | Release Please only. |
| The tracking issue | Only **Backlog** and **Waiting** are edited by hand. |

## The local-first loop

Work is built and proved on the machine in front of you; hosted CI confirms it
and is never waited on.

1. **Build locally in batches.** One branch per piece of work. Commit as you
   go; keep related changes together and push when the piece is ready, not
   after every commit.
2. **Run CI's checks here.** `bash scripts/check.sh` runs the parts of CI this
   branch can affect, chosen by the same plan CI uses (`scripts/ci-plan.mjs`)
   and made of the same commands, because CI's jobs call this script. Fix
   everything it finds before you push. `bash scripts/check.sh all` runs every
   part; `bash scripts/check.sh test-app` runs one. CI alone adds the other
   systems, the picture gate, actionlint, `cargo deny` and the release checks.
3. **Push once and move on.** `bash scripts/land.sh` checks, pushes and requests
   auto-merge. Once the queue is enabled, GitHub queues the PR when its required
   checks pass and tests the merge group before landing it. A successful `check.sh` can be reused on the same clean head and
   merge base in this worktree, including after independent review. Handoff
   edits leave the build running. Start the next piece from `origin/main`
   if it is independent, or from your branch's head if it builds on it. Never
   sleep or poll for CI; it reports back.
4. **Fix what CI alone can see.** If CI fails, reproduce the job on that system
   (see below), fix the cause and push once more. A red main is repaired
   first.

## One command per job

| Job | Command |
| --- | --- |
| See what is in flight, here and on GitHub | `node scripts/inflight.mjs` |
| Find unclaimed issues in an area | the search in [Pick](#one-way-to-work-everywhere) |
| Claim an issue (worktree, branch, draft PR that closes it) | `bash scripts/land.sh start NAME [ISSUE]` |
| Run the command line | `cargo run -p ibis -- --help` |
| Run the desktop app | `pnpm -C apps/desktop tauri dev` |
| Regenerate bindings, schemas and CLI options | `node scripts/gen.mjs` |
| Check one crate | `cargo check -p CRATE` |
| Test one engine behaviour | `cargo test -p ibis-engine --locked FILTER` |
| Test the app's Rust side (plain `cargo test` skips it) | `cargo test -p ibis-desktop --locked FILTER` |
| Test one interface file | `pnpm -C apps/desktop exec vitest run FILE --maxWorkers=1` |
| Check a pull request title | `node scripts/pr-lint.mjs --title "fix: explain the change"` |
| Build the website | `node website/build.mjs` |
| Rebuild logos and icons from `brand/` | `python3 brand/build.py` |
| Check the newest native Nightly package on a Mac | `bash scripts/hands-on-macos.sh` |
| Install the native Mac app you build to /Applications | `bash scripts/native-macos.sh install` |
| Install it and open the picker on the review library | `bash scripts/native-macos.sh dev` |
| Run the checks CI would run for this branch | `bash scripts/check.sh` |
| Land: those checks, push, squash auto-merge | `bash scripts/land.sh` |
| Remove the session after its PR merges | `bash scripts/land.sh end NAME` |
| Remove clean, merged sessions together | `bash scripts/land.sh end --merged` |

While working, run one focused check for what you changed. Before pushing,
run `bash scripts/check.sh`. `land.sh` defaults to nonincremental compilation
so a completed gate leaves fewer build artifacts. Set `CARGO_INCREMENTAL=1`
when repeated builds in the same worktree justify the extra disk use.
Development builds keep only line tables (file and line in backtraces) and no
debug information for dependencies; `land.sh end` deletes the worktree with
its `target`.
Four small skills in [`.agents/skills/`](../.agents/skills/) (linked from
`.claude/skills/` for Claude Code) find problems on demand: `verify`, `review`,
`audit` and `diagnose`. Keep them few; a skill that a check or a structure can
replace is deleted. Git for Windows needs `core.symlinks=true` to see the
Claude Code link.
Specialised checks (links, generated files, the contract report, snapshots)
are in [testing](testing.md#local-commands).

## Where work runs

- **Cloud sessions** (Linux containers) build and test the engine, CLI and
  desktop crate. Disk is a fixed allowance: keep one `target` per worktree,
  build with `CARGO_INCREMENTAL=0`, and remove worktrees once pushed. GitHub is
  reached through `gh api`; Actions artifact downloads and downloaded binaries
  (such as Quarto) need a maintainer machine. To lint Windows code from Linux:
  `rustup target add x86_64-pc-windows-gnu`, install `gcc-mingw-w64-x86-64`,
  then `cargo clippy -p ibis-desktop --target x86_64-pc-windows-gnu --all-targets --locked`.
  Cloud containers run as root and ship their own `pandoc`, so a few tests
  fail only there (those needing an unreadable file, a plain `rm`, or the older
  Pandoc on CI's Ubuntu); compare with main's CI before chasing one.
- **The maintainer's machines** (a Mac, a Windows laptop and an Ubuntu box) are
  for platform and real-app checks, in parallel, whenever they are reachable.
  Never wait on them: hosted CI decides merges. A dropped remote session is the
  connection, not a sleeping machine; start a new one or move the job. On the
  Mac, run Python through Miniconda's base environment, never the system
  Python.
- **The Mac's self-hosted runner** runs only the macOS CI job, with its own
  toolchain ([testing](testing.md#where-checks-run)). Nothing CI runs there may
  touch the maintainer's home folder or toolchains; check a new action for that
  before routing a job to it.

## Landing pitfalls

- To bring a branch up to date, merge `origin/main` into it; the squash merge
  hides the merge commit.
- A pull request with a merge conflict gets no CI run. Merge `origin/main` and
  push again.
- Changes to guarded paths need an independent review. `.github/review-paths`
  lists them: paste and delivery, permissions and automation, the updater, the
  engine's local socket and pipe security boundary, repository automation,
  agent instructions, supply-chain inputs, release signing and publishing, and
  every file in `scripts/` except `gen.mjs` and the generators it calls, whose
  output CI regenerates and compares. The required **Review gate** check
  (`.github/workflows/review-gate.yml`) runs main's copy of the workflow and of
  `scripts/review-check.mjs`, reading the pull request's commits only as data.
  It fails until the maintainer's account comments `Independent review: no P1
  or P2 at <sha>` naming the exact head. Any later push, a merge of `main`
  included, needs a new comment, so merge `main` once, right before review.
  Posting or editing out the comment reruns the check. Release pull requests
  that touch guarded files need the same review as any other pull request. In
  a merge queue the check passes for the group, because each pull request in
  it already passed the gate at its head.
- Worktrees in `.worktrees/` sit inside the primary checkout, so tools that
  look upward also read its files. Cargo merges the primary's
  `.cargo/config.toml` into the worktree's (a key a branch removes still
  applies, and arrays add up), and Claude Code loads the primary's
  `CLAUDE.md` as well. Test a change to either from a checkout outside it. A
  tool that scans the repository uses `git ls-files` or honours `.gitignore`,
  never a bare walk from the root.
- Unresolved review threads block the merge. Resolve each once it is addressed.
- History was rewritten on 2026-10-25. Never push a branch from an older
  clone; clone again.

## Working with the maintainer

Ibis has one maintainer, who directs the work through agents and judges
results by using the app.

- **Decide, then say what you did.** Ask only about the items AGENTS.md
  reserves. Ask once, as a short A/B choice with a recommendation. For look and
  feel, show mock-ups or the running app, not a plan. At a real fork in
  direction, ask early rather than build the wrong thing.
- **Second opinions on big direction.** Before recommending a large change in
  direction or architecture, get an independent read from other models (for
  example Codex Sol and Astra on the maintainer's Mac, read-only) and say where
  they disagree.
- **Hands-on checks are one command.** It sets up everything, runs what a
  script can, and asks only yes/no questions for what needs eyes, as
  `scripts/hands-on-macos.sh` does. Never hand over a manual checklist.
- **Updates are short and plain.** Lead with the result or the one question.
- **Smallest version that works.** One light review of the final result; fix
  its P1 and P2 findings without adding guards for cases nobody has met. Few,
  larger pull requests beat many small ones.

# Development

See [AGENTS.md](../AGENTS.md) for authority and privacy and [Testing](testing.md) for check coverage.

## Set up once

Use `rust-toolchain.toml`, Node 26 and the pnpm version in `apps/desktop/package.json`.
Native builds need Xcode Command Line Tools on macOS, or MSVC build tools and WebView2 on Windows. Debian/Ubuntu needs `build-essential pkg-config libwebkit2gtk-4.1-dev librsvg2-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev libayatana-appindicator3-dev patchelf`; other systems: [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). The [native Mac app](../native/macos/README.md) has its own build and tests.
Then run `bash scripts/check.sh desktop-deps` for Tauri or `bash scripts/cloud-setup.sh` in Linux cloud sessions.

## One way to work, everywhere

1. **Pick.** Read the tracking issue's Direction and ordered Backlog. Run `git fetch origin --prune` and `node scripts/inflight.mjs`. Take the first unclaimed issue in your area. Preserve others’ work and resume an open PR on its branch. Start work only from the Backlog or a task the coordinator gives; never open new issues.
2. **Claim.** Use `bash scripts/land.sh start NAME N` for one branch from `origin/main`, one worktree with its own Cargo target and one draft PR with `Closes #N`. Keep an agent-assigned branch name and open its draft directly where needed.
3. **Build** inside the issue's paths. A recoverable red required check, conflict or shared-file blocker in your area comes before opening another dependent draft.
4. **When blocked,** add one `Blocked:` line to the PR body naming the failing check or the wait (the maintainer, a machine or a dependency). Nothing else needs recording on each push.
5. **Finish.** Run `bash scripts/land.sh end NAME` after merge or `bash scripts/land.sh end --merged` for clean merged sessions. Link superseded PRs to their replacements. Put findings and follow-ups as one line each on the running list in #2474.

## Working in parallel

Agents run at the same time on different issues, one writing agent per lane ([0076](decisions/0076-lanes-and-thin-clients.md)). At most two agents touch shared picker, clipboard, IPC or settings code at once. One pull request does one item. A red main stops every lane until it is fixed. Stay inside your area's paths, finish overlapping PRs first and follow the shared-file rules.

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

A feature that needs the engine and a shell is one issue and one pull request. When the engine half is large, it is its own issue that
the shell issue names under **Depends on**, so two agents can take them in
order.

### Shared files

| Files | Rule |
| --- | --- |
| Generated: every path in `OUTPUTS` in `scripts/generated-paths.mjs` (the generated sections only of `docs/cli.md`) and `docs/native-parity.md` | Never edit or hand-merge. After merging `origin/main`, run `node scripts/gen.mjs`. |
| `Cargo.lock`, `apps/desktop/pnpm-lock.yaml` | On a conflict take main's copy, then let `cargo` or `pnpm install` update it. |
| `locales/*.ftl` | Add messages inside the section your feature belongs to, never at the end of the file. |
| `docs/decisions.md` and `docs/decisions/` | Record lasting decisions about licensing, persisted formats, the public contract, network use, security boundaries and platforms. Decide other matters in the pull request. Update the record in place with the date and reason. A new decision takes the next free number when it merges; the later of two pull requests renumbers. |
| `PickerView.swift`, `PickerStore.swift`, `SettingsWindow.swift` | Most Mac features meet here. Put the feature in its own file (a view, a store extension, a panel) and keep the edit here to the line that calls it. |
| `CHANGELOG.md`, `version.txt` | Release Please only. |
| The tracking issue | Only **Backlog** and **Waiting** are edited by hand. |

## The local-first loop

- While working, run [focused checks](testing.md#local-commands) for what you changed. On the shared Mac that means Swift and focused Rust (`cargo check -p CRATE`, one test filter) only; heavy suites run on Ubuntu (`bash scripts/check.sh` runs CI's selection there) or on hosted CI.
- Related changes go in one pull request. Commit and push in batches. `bash scripts/land.sh` runs only cheap checks, pushes and arms auto-merge.
- Hosted CI and the merge queue gate every merge. Nobody waits on CI: start independent work from `origin/main` or dependent work from the branch head. Never sleep or poll for CI.
- Reproduce hosted failures on the affected platform. After three failing rounds, land the verified part and record the remainder in one line on the issue.

## One command per job

| Job | Command |
| --- | --- |
| See what is in flight, here and on GitHub | `node scripts/inflight.mjs` |
| Find unclaimed issues in an area | GitHub issue search with your area label and `is:issue is:open -linked:pr` |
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
| Run CI's selection for this branch (Ubuntu) | `bash scripts/check.sh` |
| Land: cheap checks, push, auto-merge | `bash scripts/land.sh` |
| Remove the session after its PR merges | `bash scripts/land.sh end NAME` |
| Remove clean, merged sessions together | `bash scripts/land.sh end --merged` |

Use the [repo skills](../.agents/skills/) for verification, review, audit and diagnosis. Git for Windows needs `core.symlinks=true` for Claude Code's skill links.

## Where work runs

- Cloud sessions cover engine, CLI and desktop Rust. Use one target per worktree, `CARGO_INCREMENTAL=0` and remove merged worktrees. Compare root and Pandoc-sensitive failures with main's CI. Use a maintainer machine for downloads unavailable in cloud.
- Maintainer machines provide platform and real-app checks. Use Miniconda's base Python on Mac and Xvfb for GUI checks on headless Ubuntu. Reconnect dropped sessions or move the job.
- The Mac runner is reserved for macOS CI, uses separate toolchains, and must keep CI away from personal files and toolchains. See [Testing](testing.md#where-checks-run).

## Landing

[`land.sh`](../scripts/land.sh) takes a clean named branch, checks the title, commit identities and, when Rust files changed, Rust formatting, then pushes, marks the draft ready and arms auto-merge for that exact head. The merge queue sets the merge method. Keep the worktree until merge.
**CI result** and **Pull request conventions** must pass on the PR and again on the merge group, where the queue runs CI on the combined tree.
Restore red main first with the smallest verified fix or revert and record the cause on its issue that day. `land.sh` blocks other titles while main's latest finished push CI is red. Repository rules forbid direct pushes to main and force-pushes, with force-push exceptions for Release Please and Dependabot.

Public text states the result plainly and leaves out the conversation and maintainer quotes. Issue titles describe outcomes, with one `type:` label and a milestone. PR titles use Conventional Commits and become release notes. Use `Closes #N`, sign off and disclose AI assistance in commit trailers.

## Landing pitfalls

- Refresh a branch by merging `origin/main` only to resolve a conflict or fix a real integration failure. The merge queue tests the combined tree.
- Risky changes (signing, publishing, the updater, paste and delivery, permissions, diagnostics privacy) get one independent model review before auto-merge is armed. Fix every P1 and P2. It is a habit, not a CI gate. Sol reviews major work only, with one fix round.
- Cargo and Claude Code read configuration above nested worktrees. Test changes to `.cargo/config.toml` or `CLAUDE.md` in a checkout outside the primary one. Repository scans use `git ls-files` or respect `.gitignore`.

## Working with the maintainer

- Follow [AGENTS.md](../AGENTS.md#trust-and-authority) for decisions reserved for the maintainer. Record approved decisions and answers in the affected file that day and link it from the tracking issue.
- Explain visible changes in the same PR. Update affected user docs and website copy, [compatibility](compatibility.md) for platform, app, setup or limit changes, [website status](../website/content/status.json) for availability, and [design docs](design/) for approved shared conventions. Put implementation details and fixes that restore documented behaviour in code and tests.
- Show the running app or mockups for look and feel. Provide one command that sets up and automates hands-on checks and asks only for observations that need a person. Keep updates short and lead with the result or question.
- Routine review is one pass. Fix its P1 and P2 findings. Model-review findings never enter the Backlog on their own.
- A lesson becomes a type, a check or a one-line rule here or in AGENTS.md, not a decision record. Decision records are only for product or architecture choices that are expensive to reverse.

### Council brief for major direction or architecture

1. Fix known defects first.
2. Give two independent reviewers from different providers the same baseline and question, with different lenses.
3. Reconcile disagreements against code or a small experiment.
4. Record the decision once.

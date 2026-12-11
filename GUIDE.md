# Ibis guide

## Set up

Use Rust from `rust-toolchain.toml`, Node 26, Python 3 and
[`cargo-nextest`](https://nexte.st/docs/installation/pre-built-binaries/).
Mac needs Xcode 26 or later, Windows needs .NET 8 and the Visual Studio C++
tools, and Ubuntu needs `libgtk-4-dev` and `libadwaita-1-dev`.

## Develop

Start a small branch from `origin/main` and open one pull request. A small
fix needs only the PR. Title PRs in [Conventional Commits](https://www.conventionalcommits.org/)
style (`feat:`, `fix:`, `docs:`, `chore:`); release notes are generated from them. Keep planned work in [TODO](TODO.md) and public bug
reports in [GitHub Issues](https://github.com/ibiscite/ibis/issues).
Enable squash auto-merge once **Checks** passes.

- CLI: `cargo run -p ibis -- --help`.
- Mac: `bash scripts/native-macos.sh build` or `bash scripts/native-macos.sh test`.
- Windows: `dotnet build native/windows/IbisPicker/IbisPicker.csproj -p:Platform=x64`.
- Linux: `cargo build --locked --manifest-path native/linux/Cargo.toml`.
- Website: `node website/build.mjs`.

## Test

Run `bash scripts/check.sh` for format, Clippy, nextest and script tests
when the machine is free; Quick check runs them on every PR.
For a focused Rust test, run `cargo nextest run -p CRATE FILTER`.
Regenerate shared bindings with `node scripts/gen.mjs` after a contract change.
Run the changed path with invented data and rerun the smallest failing case. Quick check runs on Linux. A PR that touches a native folder
also builds that app on its own system. **Checks** requires all selected jobs
to pass. Release also runs the longer test suite before publishing.
When GitHub cancels a job that no runner picked up, **Retry** re-runs it.

Shared engine changes run the three desktop jobs alongside Quick check.
The Linux job also checks Welcome, citation paste and copy on X11.
These checks complement the installed first-citation run on each desktop.

### Review native workflows

Start with an outcome in the [parity ledger](docs/native-parity.md). Use the
same invented fixture, starting state, and expected result across platforms.
Compare each app's controls with its [native design guide](docs/design.md).
Exercise the normal keyboard and pointer paths, including focus on return
and recovery when delivery or a library is unavailable.

Record the app revision, OS and desktop session, fixture or
[review scenario](fixtures/review-scenarios.json), and exact observed result
in the PR or platform qualification notes. Compare affected app screens
side by side in light and dark. Label hosted runs and runs on the real
desktops so the evidence can be reused for the right acceptance check.

## Parallel lanes

One agent on the Mac owns `native/macos`, one on the Predator owns
`native/windows`, and one on Ubuntu owns `native/linux`. Each uses its
own branch and checkout, tests locally, and lands small PRs. Any lane can
change the shared engine or contract in its own small PR. Land it first and
have the lanes pull main. GitHub is the only handoff.
The Windows lane starts at [docs/windows.md](docs/windows.md).

### Sharing one machine

Several agents often share one Mac. Each Rust checkout grows to 10–20 GB of
build output, about a third incremental data and a quarter integration-test
binaries, and parallel full builds drive the machine into swap. So on a
shared machine:

- Work in one worktree per task at `.worktrees/TOPIC`. Subagents read or edit
  there; never give them a worktree of their own.
- Iterate with the narrowest test, `cargo nextest run -p CRATE FILTER`
  (seconds, against minutes for a crate's whole suite). Before the PR run
  `cargo fmt --all` and `cargo clippy -p CRATE --all-targets`. Quick check runs
  the full suite.
- Rebase on `origin/main` right before you push, and again when Checks fails
  in code you did not touch.
- Give work that needs no Mac app (engine, CLI, docs, website) to a
  cloud session; it builds as on Ubuntu above and hands off through GitHub.
- Run `bash scripts/sweep.sh --install` once per machine and checkout. Every
  few hours it removes merged, clean and idle worktrees, clears build output
  from checkouts idle for 3 days, keeps each `target/` under 20 GB and drops
  day-old `ibis-*` scratch and 3-day-old screenshots and clips in `.local/`
  (notes stay). It also runs when a Claude session starts here.
  Claude sessions cap Cargo at three build jobs and nextest at four test
  threads (`.claude/settings.json`), so three sessions fit in 16 GB.

Windows and Linux Nightlies can ship after the
[first-citation check](docs/compatibility.md#first-citation-check).
The [parity ledger](docs/native-parity.md) tracks shared workflows and optional
platform features. For each Windows or Linux change, capture the affected
screens on all three systems and show them side by side in the PR. In **Actions →
Native review captures**, choose **Run workflow** and the branch to capture.
The Mac and GTK jobs default to the checked **This Document** view (`home`).
Use the state IDs accepted by `scripts/native-macos.sh shots --only` and
`native/linux/shots.py --only` for other views. Download `mac-review` and
`gtk-review` from the run summary. Run `scripts/native-macos.sh shots` on a Mac
for OCR-based contrast measurements. Before maintainer
review, use an available reviewer such as Claude Haiku or Codex Terra to
review every affected screen and layer. Fix findings and repeat until a
review finds nothing new. Each PR names the root cause, fixes it at its
owner (engine, contract or design tokens where applicable), and adds a test
that would catch it coming back.

## Release

In **Actions → Release**, choose **Run workflow** on `main`. Leave **version**
blank for Nightly or enter a new version such as `0.3.14`. **Platforms**
defaults to `mac`. Enter `mac,windows,linux` to ship all three.
Mac means Apple silicon. The workflow signs the Mac app and must start the
installed copy before publication. Releases are immutable, so each Nightly is
a new prerelease tagged `nightly-` and its time, and the run deletes the
Nightly it replaced: the releases page shows one Nightly beside the numbered
releases. Every Mac release then moves its channel's signed Sparkle feed
(`stable/` or `nightly/`) on the `updates` branch, which ibiscite.org serves to
the Mac app. Its build number is the release time, so it rises across channels.
Numbered releases also publish the MCP bundles and register them.
Numbered releases update the Homebrew formula. Nightly has none.

Download the disk image from the workflow's release link. Compare its
SHA-256 with the accompanying `SHA256SUMS-*.txt`. Run
`gh attestation verify FILE --repo ibiscite/ibis --source-ref refs/heads/main`
to check its provenance. See [first run](docs/first-run.md) for opening and updating.
Obsidian's community directory installs the plugin from
[ibiscite/obsidian-ibis](https://github.com/ibiscite/obsidian-ibis). When the
plugin changes, raise `version` in `plugins/obsidian/manifest.json`, run
`node scripts/obsidian-mirror.mjs FOLDER` into a checkout of that repository,
commit and push, then publish a release tagged with the version alone, such as
`0.3.14`, with `main.js`, `manifest.json` and `styles.css` attached. The
repository's Attest release workflow then attests those files.

Versions follow [SemVer](https://semver.org/). Dependabot sends security
updates only. Keep signing keys private. Ask before changing secrets or removing releases
or tags. Use the **CodeQL** and **Nix** workflows by hand when needed.

## Connect assistants

Official address of this guide: https://ibiscite.org/setup

Install Ibis from https://ibiscite.org or https://github.com/ibiscite/ibis.
Open **Settings → AI Apps**, or run `ibis agents setup` to preview and approve
the local configuration. Restart the assistant after setup.

### Claude

For Claude Desktop, open the [numbered MCP bundle](https://github.com/ibiscite/ibis/releases/latest/download/ibis-mcp-macOS.mcpb).
For Claude Code, run `claude plugin install ibis --marketplace ibiscite/ibis`.

### Codex

Run `codex mcp add ibis -- ibis mcp --app-libraries --settings-client codex`.

### Cursor

Use **Copy Manual Setup** in Ibis to add the local MCP server.

### VS Code

Use **Copy Manual Setup** for the local MCP server.

### ChatGPT desktop

Use the same local setup as Codex.
Test search with a reference the person knows. Ask before changing their
settings, adding an unverified reference or sharing library or document
content outside their computer. Read the [CLI details](docs/cli.md#ai-agents-mcp).

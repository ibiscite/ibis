# Ibis guide

## Set up

Use Rust from `rust-toolchain.toml`, Node 26, Python 3 and
[`cargo-nextest`](https://nexte.st/docs/installation/pre-built-binaries/).
Mac needs Xcode 27 or later, Windows needs .NET 10 and the Visual Studio C++
tools, and Ubuntu needs `libgtk-4-dev` and `libadwaita-1-dev` (or `nix develop`).

## Develop

Work is listed layer by layer in [TODO](TODO.md). Public bug reports go to
[GitHub Issues](https://github.com/ibiscite/ibis/issues).

Commit to a branch, open a pull request titled in
[Conventional Commits](https://www.conventionalcommits.org/) style
(`feat:`, `fix:`, `chore:`), turn on squash auto-merge and keep going.
Release notes come from the titles.

- Any machine: `scripts/dev.sh build`, `scripts/dev.sh run`, and
  `scripts/dev.sh shots OUT [ID...]` for the shared review screens in light and dark;
  `scripts/dev.sh compare` puts each system's shots side by side in one page for review.
- Real apps: `scripts/dev.sh try` cites and uses the Library as a person would, and
  `scripts/dev.sh try ROW pass|fail [NOTE]` records what you checked by hand, with the
  commit. Copy the other machines' `.local/try/` here, and `compare` shows one row for each
  check, with a column for each system: pass, part, fail or untried. A step of `try` passes
  a row only when it does all of it; `scripts/native_check.py` says which. Start any script of
  your own that cites or copies with `python3 scripts/kept_clipboard.py`: it gives back what the
  person had copied, also when the script fails.
- CLI: `cargo run -p ibis -- --help`.
- Mac: `bash scripts/native-macos.sh build` or `bash scripts/native-macos.sh test`.
- Windows: `dotnet build native/windows/IbisPicker/IbisPicker.csproj -p:Platform=x64`.
- Linux: `cargo build --locked --manifest-path native/linux/Cargo.toml`, then
  `xvfb-run -a dbus-run-session -- python3 native/linux/check-picker.py target/debug/ibis-gtk`.
- The paper test writes one invented paper of 30 citations in the real apps and compares every
  citation after each step: `native/linux/paper-test.py BUILD OUT --app writer|latex --source bib|zotero`,
  started like `check-picker.py`,
  `native/windows/qualification/paper-test.py APP OUT --source bib|zotero` in Word with its pane,
  and `python3 native/macos/paper-test.py APP OUT --app word|latex`, which types once nobody has touched the Mac for a while.
  The steps and the comparing are in `scripts/paper.py`.
- Website: `node website/build.mjs`.

## Add or change a feature

1. Declare it once in the engine: a method row in `crates/ibis-engine/src/method.rs`,
   a setting or action in `crates/ibis-engine/src/settings/declaration.rs`, words
   in `locales/en-US.ftl`.
2. `node scripts/gen.mjs` regenerates the Swift, C# and Rust bindings, the CLI
   reference and the settings pages. Or push: when they are stale, the scripts
   check fails and attaches the right ones as `generated-files`.
3. Build each app: the compiler names every place that must handle the new case.
   Keep platform code to what only that system can do ([patterns](docs/patterns.md)).
4. `scripts/dev.sh verify` checks what the change touches and lists what still
   needs a real machine. A change is done when it passes and the listed device
   checks are done or handed to a device lane.

## Test

`scripts/dev.sh verify` puts formatting, lock files and generated files right,
then runs only the tests the change can break. It prints a line for each check
and only the failure when one fails. A push only puts formatting and lock files
right, once any `scripts/dev.sh` command has run in the checkout. GitHub runs
every test.
`scripts/dev.sh check tests -E 'test(NAME)'` runs one test. Don't name a crate
with `-p`: Cargo then builds every outside package again. Use invented data. The `release`
mode runs the Zotero Quick Copy comparison before every release.
For speed and long lists, `scripts/dev.sh library 10000` writes the same invented
10,000 references on every machine. Try 100,000 too.
A new way to save gets a test in `crates/ibis-cli/tests/stopped`, which stops it at
every step by a crash, a full disk and a lost drive.
After a large change, `node scripts/leftovers.mjs` lists core code only
tests reach.

A build that no release run or package manager made refuses the real Ibis folder of
the person at the computer. Tests, `cargo run` and `scripts/dev.sh` use a profile inside the
checkout. For anything else, name one with `IBIS_CONFIG_DIR=/full/path`.
`IBIS_OWN_LIBRARY=1` opens the real one; only the person it belongs to sets that.

CI, the scripts and test fixtures set `IBIS_TEST_PROFILE=1` for offline tests.
Set `0` to try real lookups. `scripts/dev.sh shots` uses the real defaults offline.

Quick check runs the Rust tests on Linux. A pull request also builds Windows and
GNOME, and runs the Mac tests when it changes the Mac app or the core. A draft runs
only Quick check, and its `Checks` stays red until it is marked ready and all has
run. GitHub may have no free Mac: `Checks` then passes with a warning. A cancelled
Mac fails it. The "Mac" status on main's last commit stays yellow until one has
passed it; every merge asks GitHub for one again, or run `scripts/dev.sh check main`
on a Mac. Main checks one merge at a time and then the newest, so a merge in between
is cancelled: not tested, not passed. Fix a red main before anything else. On Mac,
Windows and Ubuntu, open the picker, search, cite in a text editor and Word, and
open Settings. Compare the same screens side by side.

## Sharing one machine

The Mac session reaches the Predator (Windows) and the Ubuntu box over SSH.
Cloud sessions handle engine, CLI and docs work and the Linux app under X11.

Keep one worktree per task at `.worktrees/TOPIC` and run
`bash scripts/sweep.sh --install` once on each computer. Every few hours it
removes finished worktrees and old build output, keeps all builds together under
60 GB and logs what it freed in `~/.cache/ibis-sweep.log`.
On a Mac, `bash scripts/mac-main.sh --install` tests main every hour while nobody
uses the computer, and `--uninstall` stops it.
Use the same absolute `CARGO_TARGET_DIR` outside the worktrees for all editing
worktrees on that machine. For example, add
`export CARGO_TARGET_DIR="$HOME/ibis-target/dev" CARGO_INCREMENTAL=0` to your
shell environment. Only folders named `ibis-target*` in the home folder or beside
the checkout are swept. Incremental data is kept for each branch, so in a shared
folder it only grows.
Before a heavy build, check for 5 GB of free memory and 20 GB of free disk. When
there is less, wait or use another computer.
Run heavy builds through `scripts/serial.sh` so they take turns across
worktrees. For example, use `scripts/serial.sh cargo build --locked -p ibis`.
The wrapper uses Python 3's `flock` on macOS and Linux.

## Release

Build and check a local Nightly with `IBIS_TEST_PACKAGE=1 scripts/dev.sh package` in
Bash. It opens test profiles only. A distributor sets `IBIS_PACKAGER=NAME` instead.
It uses the workspace version, the UTC time and the current commit. Packages
and checksums go in `dist-local/VERSION/`. Install `cargo-about` 0.9.3 for
licence notices, or pass a notices directory from the same checkout with
`scripts/dev.sh package NOTICES [OUT]`. Linux also needs `cargo-about` for GTK
and the [Debian test tools](native/linux/deb/README.md). OUT must be new.
For a numbered build, set `IBIS_RELEASE_CHANNEL=stable` and
`IBIS_RELEASE_VERSION=X.Y.Z`. Packaging never publishes.

In **Actions → Release**, choose **Run workflow** on `main`. Leave **version**
blank for Nightly or enter a new version such as `0.3.14`. **Platforms**
defaults to `mac`. Enter `mac,windows,linux` to ship all three.
Mac means Apple silicon. The workflow must start the installed copy before
publication. With the signing credentials configured, it signs the Mac app
with the pinned certificate and signs the Windows package with Microsoft
Artifact Signing. If those credentials are unavailable, the Mac build uses
ad-hoc signing and the Windows ZIP is unsigned. Releases are immutable, so each
Nightly is a new prerelease tagged `nightly-` and its time, and the run deletes the
Nightly it replaced: the releases page shows one Nightly beside the numbered
releases. A Mac release with both certificate and Sparkle signing configured
then moves its channel's signed Sparkle feed
(`stable/` or `nightly/`) on the `updates` branch, which ibiscite.org serves to
the Mac app. Its build number is the release time, so it rises across channels.
Numbered releases also publish the MCP bundles and register them.
Numbered releases update the Homebrew formula. Nightly has none.

On Windows open `Ibis-Windows-x64.exe` ([per-user setup](native/windows/package/README.md)).
On Linux make `Ibis-Linux-x64.run` executable and run it for a per-user install
under `~/.local/lib/ibis`, with a launcher and `~/.local/bin/ibis`. The .deb remains
system-managed. Keep the ZIP files alongside the installers on the release page
for automatic updates. On Mac download the disk image from the workflow's release link. Compare its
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
or tags. Run the **Nix** workflow by hand after a change to `nix/`, the flake or
the Linux app's dependencies ([Nix and NixOS](docs/nix.md)).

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
settings, adding a reference or sharing library or document
content outside their computer. Read the [CLI details](docs/cli.md#ai-agents-mcp).

# Ibis guide

## Set up

Use Rust from `rust-toolchain.toml`, Node 26, Python 3 and
[`cargo-nextest`](https://nexte.st/docs/installation/pre-built-binaries/).
Mac needs Xcode 26 or later, Windows .NET 8 and the Visual Studio C++ tools,
Ubuntu `libgtk-4-dev` and `libadwaita-1-dev` (or `nix develop`).

## Develop

Work is listed layer by layer in [TODO](TODO.md). Public bug reports go to
[GitHub Issues](https://github.com/ibiscite/ibis/issues).

Commit to a branch, open a pull request titled in
[Conventional Commits](https://www.conventionalcommits.org/) style
(`feat:`, `fix:`, `chore:`), turn on squash auto-merge and keep going.
Release notes come from the titles.

- Any machine: `scripts/dev.sh build`, `run`, `shots OUT [ID...]` (review screens
  in light and dark) and `compare` (each system's shots side by side).
- CLI: `cargo run -p ibis -- --help`.
- Mac: `bash scripts/native-macos.sh build` or `bash scripts/native-macos.sh test`.
- Windows: `dotnet build native/windows/IbisPicker/IbisPicker.csproj -p:Platform=x64`.
- Linux: `cargo build --locked --manifest-path native/linux/Cargo.toml`, then
  `xvfb-run -a dbus-run-session -- python3 native/linux/check-picker.py target/debug/ibis-gtk`.
- Website: `node website/build.mjs`.

## Add or change a feature

1. Declare it once in the engine: a method row in `crates/ibis-engine/src/method.rs`,
   a setting or action in `crates/ibis-engine/src/settings/declaration.rs`, words
   in `locales/en-US.ftl`.
2. `node scripts/gen.mjs` regenerates the Swift, C# and Rust bindings, the CLI
   reference and the settings pages.
3. Build each app: the compiler names every place that must handle the new case.
   Keep platform code to what only that system can do ([patterns](docs/patterns.md)).
4. `scripts/dev.sh verify` runs the checks that cover what changed and lists
   what still needs a real machine. A change is done when those pass and the
   listed device checks are done or handed to a device lane.

## Test

`scripts/dev.sh verify` picks the checks from the diff. `bash scripts/check.sh`
runs format, Clippy and every Rust test; `cargo nextest run -p CRATE FILTER`
runs one. Test the changed path with invented data, never a real library.

`IBIS_TEST_PROFILE=1` (set by CI, the scripts and every test fixture) keeps an
engine offline with update checks off; set `0` to try real lookups.
`scripts/dev.sh shots` uses `shots`: the real defaults, still offline.

On a pull request, Quick check runs the Rust tests and script checks on
Linux; a desktop app builds only when its own `native/` folder changes. Check
engine changes by hand on the real Mac, Windows and Ubuntu desktops.

## Sharing one machine

The Mac session reaches the Predator (Windows) and the Ubuntu box over SSH.
Cloud sessions handle engine, CLI and docs work and the Linux app under X11.
On a shared machine, keep one worktree per task at `.worktrees/TOPIC` and run
`bash scripts/sweep.sh --install` once so old build output is cleared.

## Release

In **Actions → Release**, run the workflow on `main`. Leave **version** blank
for Nightly or enter one such as `0.3.14`; **Platforms** defaults to `mac`
(Apple silicon), or enter `mac,windows,linux`. The workflow signs the Mac app
and starts the installed copy before publishing. Releases are immutable, so
each Nightly is a new `nightly-` prerelease and the run deletes the one it
replaced. Every Mac release moves its channel's signed Sparkle feed (`stable/`
or `nightly/`) on the `updates` branch, which ibiscite.org serves. Numbered
releases also publish and register the MCP bundles and update the Homebrew formula.

Check a download against its `SHA256SUMS-*.txt` and with
`gh attestation verify FILE --repo ibiscite/ibis --source-ref refs/heads/main`.
See [first run](docs/first-run.md) for opening and updating.

Obsidian installs the plugin from
[ibiscite/obsidian-ibis](https://github.com/ibiscite/obsidian-ibis). Raise
`version` in `plugins/obsidian/manifest.json`, run
`node scripts/obsidian-mirror.mjs FOLDER` into a checkout of that repository,
push, and publish a release tagged with the bare version with `main.js`,
`manifest.json` and `styles.css` attached; its Attest workflow attests them.

Versions follow [SemVer](https://semver.org/). Dependabot sends security
updates only. Ask before changing secrets or removing releases or tags. Run
the **Nix** workflow by hand after a change to `nix/`, the flake or the Linux
app's dependencies ([Nix and NixOS](docs/nix.md)).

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

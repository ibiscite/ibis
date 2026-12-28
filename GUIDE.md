# Ibis guide

## Set up

Use Rust from `rust-toolchain.toml`, Node 26, Python 3 and
[`cargo-nextest`](https://nexte.st/docs/installation/pre-built-binaries/).
Mac needs Xcode 27 or later, Windows needs .NET 10 and the Visual Studio C++
tools, and Ubuntu needs `libgtk-4-dev` and `libadwaita-1-dev` (or `nix develop`).

## Develop

Start here: [where Ibis stands](https://github.com/ibiscite/ibis/issues/3373) lists the open
work. What is settled is in [decisions](docs/decisions.md), and what cost others an hour in
[working notes](docs/working-notes.md). Take one issue and follow
[one change, from idea to merged](.agents/skills/one-change/SKILL.md). A fault that puts a
wrong citation in a text, loses work or stops a person goes first. Public bug reports go to
[GitHub Issues](https://github.com/ibiscite/ibis/issues).

Title the pull request in [Conventional Commits](https://www.conventionalcommits.org/)
style (`feat:`, `fix:`, `chore:`), because release notes come from the titles.
`gh run download RUN -n windows-app` fetches the Windows app its checks built.

- App: `scripts/dev.sh build`, `scripts/dev.sh run`, `scripts/dev.sh check native`, and
  `scripts/dev.sh shots OUT [ID...]` for the shared review screens in light and dark;
  `scripts/dev.sh compare` puts each system's shots side by side in one page for review.
- Real apps: `scripts/dev.sh try` cites and uses the Library as a person would.
  `scripts/dev.sh try ROW pass|fail [NOTE]` records what you checked by hand. With the
  other machines' `.local/try/` copied here, `compare` also shows what passed on each
  system. Start a script of your own that cites or copies with
  `python3 scripts/kept_clipboard.py`: it gives back what the person had copied.
- Paper test: `native/linux/paper-test.py`, `native/windows/qualification/paper-test.py` in
  Word, or `native/macos/paper-test.py`, which types once nobody has touched the Mac for a
  while. Each writes an invented paper of 30 citations and compares them all after every
  step, listed in `scripts/paper.py`.
- CLI: `bash scripts/serial.sh cargo run -p ibis -- --help`.
- Website: `node website/build.mjs`.

## Add or change a feature

1. Declare it once in the engine: a method row in `crates/ibis-engine/src/method.rs`,
   a setting or action in `crates/ibis-engine/src/settings/declaration.rs`, words
   in `locales/en-US.ftl`.
2. `bash scripts/serial.sh node scripts/gen.mjs` regenerates the schemas, the CLI reference
   and the small bindings kept in Git. If you push stale ones, Quick check fails and
   attaches the right ones as `generated-files`, even on drafts. The large Swift and C#
   bindings are made by each app's build and ignored by Git.
3. Build each app: the compiler names every place that must handle the new case.
   Keep platform code to what only that system can do ([patterns](docs/patterns.md)).
4. `scripts/dev.sh verify` checks what the change touches and lists what still
   needs a real machine. Put that list in the pull request: those checks wait for
   [one round of tries](docs/decisions.md#the-first-release).

## Test

`scripts/dev.sh verify` puts formatting, lock files and generated files right,
then runs only the tests the change can break. It prints a line for each check
and only the failure when one fails. A push only puts formatting and lock files
right and refuses commits with a private email address, once any `scripts/dev.sh` command
has run in the checkout. GitHub runs
every test.
`scripts/dev.sh check tests -E 'test(NAME)'` runs one test
and stops it if it hangs, which `cargo test` never does. Don't name a crate
with `-p`: Cargo then builds every outside package again. Use invented data.

Tests ask stand-ins, not real apps. A stand-in may say only what the real one has said,
and `scripts/dev.sh check real` asks the real one again: every release runs it, no pull
request does.

| Real thing | In the tests | Asked again by |
| --- | --- | --- |
| Zotero | `fixtures/zotero/app.json`, its recorded answers; a question it never answered fails | `check real`, on Linux in about a minute |
| Lookup services | invented replies | `check real`, one well-known work from each |
| Zotero's Quick Copy | `fixtures/zotero/quick-copy` | `check release` |
| Word, LibreOffice, LaTeX | an object model, real Writer, sample files | the paper test, `native/*/paper-test.py` |

To ask Zotero something new, add it to the journey in
`crates/ibis-engine/src/write/zotero/app.rs` and run `scripts/dev.sh check real --record`.
A whole paper test that passes marks its commit; `python3 scripts/tried.py` lists what
changed since. Run the ones that are behind before a test build.

For speed and long lists, `scripts/dev.sh library 10000` writes the same invented
10,000 references on every machine. Try 100,000 too.
A new way to save gets a test in `crates/ibis-cli/tests/stopped`, which stops it at
every step by a crash, a full disk and a lost drive.
After a large change, `node scripts/leftovers.mjs` lists core code only
tests reach.

Test builds refuse personal profiles, including custom ones. Cargo and CI use the
checkout's marked `.test-profile`. Git ignores everything there except the mark.
Use invented data even for manual runs. `scripts/dev.sh run` keeps a separate profile in
`.local/test-profile`. For a manual check, run `python3 scripts/native_check.py profile`
and set `IBIS_CONFIG_DIR` to the path it prints. Remove the temporary folder when done.

Only test tools create the empty `.ibis-test-profile` file. Never add one to an existing
profile. Even an empty folder needs the mark. Each process checks the folders Ibis
manages for links and files with multiple names when it first uses a profile or
switches profiles. Use a local folder outside cloud sync. Only the owner sets
`IBIS_OWN_LIBRARY=1` to open their own library.

CI, the scripts and test fixtures set `IBIS_TEST_PROFILE=1` for offline tests.
Set `0` to try real lookups. `scripts/dev.sh shots` uses the real defaults offline.

A failed check on GitHub says in a line each what broke, on the run's summary page and
beside the code. Read that, not the log: `gh api repos/ibiscite/ibis/check-runs/JOB/annotations`.

Quick check, Test CLI and Test daemon share the Rust tests on Linux. A pull
request also builds Windows and GNOME, and the Mac app when it changes that or
the core. Main runs the Rust tests on a Mac too; a pull request does only when it
changes `ibis-os`, `ibis-native` or `ibis-native-ffi`. A draft runs the full Rust
suite in Quick check alone. Its `Checks` stays red until it is marked ready and all
has run.

GitHub is often out of Macs. On our own Mac, `scripts/dev.sh check pull NUMBER` builds
and tests a pull request from this repository, joined with main, and marks its commit;
`Checks` then needs no Mac from GitHub. Without that mark a dropped Mac job passes with
a warning, unless the change can stop the Mac app from compiling
(`scripts/verify.py --needs-swift`): then Retry Mac asks twice more, and `Checks` stays
red. A cancelled Mac always fails it. The "Mac" status on main's last commit stays
yellow until one has passed it; every merge asks again, or run `scripts/dev.sh check
main` on a Mac. Main checks one merge at a time and then the newest, so a merge in
between is cancelled: not tested, not passed. Fix a red main before anything else.

## Sharing one machine

Work on the core, the CLI, the docs and the Linux app under X11 needs no computer of
ours: do it in the cloud, and use the Mac, Windows and Ubuntu computers for real apps.

Keep one worktree per task at `.worktrees/TOPIC` and run
`bash scripts/sweep.sh --install` once on each computer. Every few hours it
removes finished worktrees and old build output, keeps all builds together under
60 GB and logs what it freed in `~/.cache/ibis-sweep.log`.
On a Mac, `bash scripts/mac-main.sh --install` tests main every hour while nobody
uses the computer, and `--uninstall` stops it.

On Mac and Linux, builds of the root Rust workspace can share dependencies.
For example, on Mac run
`CARGO_TARGET_DIR="$HOME/ibis-target/dev" CARGO_INCREMENTAL=0 scripts/dev.sh check native`.
Use `scripts/dev.sh` or `bash scripts/serial.sh cargo …` from the checkout root.
Cargo uses the path of each checkout's compiler wrapper to keep its workspace
crates separate. The final binaries in the shared folder can still be replaced
by the next build. Cleanup finds shared folders named `ibis-target*` in the home
folder or beside the checkout.

Keep the default per-checkout `target` on Windows, for GNOME's separate workspace,
for Clippy (including `verify`), or with your own workspace wrapper. If your shell
already sets a shared folder, use `CARGO_TARGET_DIR="$PWD/target" scripts/dev.sh verify`.
Leave the shared folder intact for other builds.

Check for 20 GB of free disk. `scripts/dev.sh` waits for memory and a turn to build,
then runs tests without the turn. Set `CARGO_BUILD_JOBS` to choose the worker count.

Releases: [docs/releasing.md](docs/releasing.md). AI apps:
[docs/connect-assistants.md](docs/connect-assistants.md).

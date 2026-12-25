# Ibis guide

## Set up

Use Rust from `rust-toolchain.toml`, Node 26, Python 3 and
[`cargo-nextest`](https://nexte.st/docs/installation/pre-built-binaries/).
Mac needs Xcode 27 or later, Windows needs .NET 10 and the Visual Studio C++
tools, and Ubuntu needs `libgtk-4-dev` and `libadwaita-1-dev` (or `nix develop`).

## Develop

Work is listed in order in [TODO](TODO.md). Public bug reports go to
[GitHub Issues](https://github.com/ibiscite/ibis/issues).

Push your branch at the first commit, so others see it; a push alone starts no checks.
`git log --remotes --not origin/main --oneline -- FILE` shows who else is changing a
file. When the work is ready, open a pull request titled in
[Conventional Commits](https://www.conventionalcommits.org/) style
(`feat:`, `fix:`, `chore:`), turn on squash auto-merge and keep going.
Release notes come from the titles. Changes that must be tried together share one
branch and one open pull request, a draft until a version is to be tried.
`gh run download RUN -n windows-app` fetches the Windows app its checks built.

- App: `scripts/dev.sh build`, `scripts/dev.sh run`, `scripts/dev.sh check native`, and
  `scripts/dev.sh shots OUT [ID...]` for the shared review screens in light and dark;
  `scripts/dev.sh compare` puts each system's shots side by side in one page for review.
- Real apps: `scripts/dev.sh try` cites and uses the Library as a person would, and
  `scripts/dev.sh try ROW pass|fail [NOTE]` records what you checked by hand, with the
  commit. Copy the other machines' `.local/try/` here, and `compare` shows one row for each
  check, with a column for each system: pass, part, fail or untried. A step of `try` passes
  a row only when it does all of it; `scripts/native_check.py` says which. Start any script of
  your own that cites or copies with `python3 scripts/kept_clipboard.py`: it gives back what the
  person had copied, also when the script fails.
- Paper test: `native/linux/paper-test.py`, `native/windows/qualification/paper-test.py` in
  Word, or `native/macos/paper-test.py`, which types once nobody has touched the Mac for a
  while. Each writes one invented paper of 30 citations and compares them all after every
  step. The steps are in `scripts/paper.py`; a system adds only the hands that type, click
  and save.
- CLI: `cargo run -p ibis -- --help`.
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
`scripts/dev.sh check tests -E 'test(NAME)'` runs one test
and stops it if it hangs, which `cargo test` never does. Don't name a crate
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

A failed check on GitHub says in a line each what broke, on the run's summary page and
beside the code. Read that, not the log: `gh api repos/ibiscite/ibis/check-runs/JOB/annotations`.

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
Set one build folder for all worktrees in your shell environment:
`export CARGO_TARGET_DIR="$HOME/ibis-target/dev" CARGO_INCREMENTAL=0`. The cleanup only
finds folders named `ibis-target*` in the home folder or beside the checkout.
Before a heavy build, check for 5 GB of free memory and 20 GB of free disk. When
there is less, wait or use another computer.
Builds take turns, tests don't: `scripts/serial.sh cargo nextest run --locked --no-run`,
then `scripts/dev.sh check tests`.

Releases: [docs/releasing.md](docs/releasing.md). AI apps:
[docs/connect-assistants.md](docs/connect-assistants.md).

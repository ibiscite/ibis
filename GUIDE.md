# Ibis guide

## Set up

Use Rust from `rust-toolchain.toml`, Node 26, Python 3 and
[`cargo-nextest`](https://nexte.st/docs/installation/pre-built-binaries/).
Mac needs Xcode 27 or later, Windows needs .NET 10 and the Visual Studio C++
tools. The [Linux app](native/linux/README.md#build-and-verify) needs GTK 4.22 and
libadwaita 1.9 or later. On Ubuntu 26.04 install `libgtk-4-dev` and
`libadwaita-1-dev`, or use `nix develop`. With older libraries, `scripts/dev.sh`
uses Docker for builds, checks and screenshots. Run the interactive app on a
desktop with both libraries installed.

## Develop

Start with [how to contribute and who decides](CONTRIBUTING.md).
For integrations, prefer the [documented commands and protocols](docs/cli.md)
over depending on internal Rust crates. Keep the operations other apps rely
on small and give their authors notice and time to adapt to changes.
Design for researchers who switch editors. Preserve readable text, references
and the information needed to reconnect citations. For proposed library edits,
keep review in Ibis, call out uncertain matches and plan how to undo a batch.

[Where Ibis stands](https://github.com/ibiscite/ibis/issues/3373) lists the open
work. What is settled is in [decisions](docs/decisions.md), and what cost others an hour in
[working notes](docs/working-notes.md). [How Ibis is scored](docs/scoring.md) says what has to be proven before a release. Take one issue and follow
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
  It ends with what the command line does to files on this computer: held open by another
  program, killed in the middle, several at once. `scripts/dev.sh try files` runs only those, in a minute.
  On Linux `try settings` turns every switch and searches for every row, in three minutes, and
  `try welcome` goes through Welcome by keyboard, without Zotero or internet. `try menus`
  runs every command of every menu once, in seven minutes. The plain `try` has all three.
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

1. Declare it once in the engine. [Where a change goes](docs/architecture.md#where-a-change-goes)
   names the place for each kind. Something new a person can ask for is
   [an ability](docs/patterns.md#adding-an-ability), one folder with its own words.
2. `bash scripts/serial.sh node scripts/gen.mjs` regenerates the schemas, the CLI reference
   and the small bindings kept in Git. If you push stale ones, Quick check fails and
   attaches the right ones as `generated-files`, even on drafts. The large Swift and C#
   bindings are made by each app's build and ignored by Git.
3. Build each app: the compiler names every place that must handle the new case.
   Keep platform code to what only that system can do ([patterns](docs/patterns.md)).
4. `scripts/dev.sh verify` checks what the change touches and lists what still
   needs a real machine. Put that list in the pull request: those checks wait for
   [one round of tries](docs/decisions.md#the-first-release).

## Switch machines or agents

Keep one writer on the branch. In the same checkout, check `git status --short --branch`
and review the diff before continuing. Leave unrelated changes alone.

To move elsewhere, commit the intended files and push the branch once. A branch
is enough until the change is ready for a pull request. Leave one line in the
task or existing pull request with the branch, commit (`git rev-parse HEAD`),
what passed on which system, and the next step or failure. Keep private data,
`.local/` and build output on the machine that made them.

Resume in an isolated checkout of that branch. Match the commit before editing.
Run `scripts/dev.sh verify --dry-run` to see the plan against `origin/main`.
While editing, use `scripts/dev.sh verify --quick` for nearby tests without
building the apps. Finish with [the full check](#test) once. A change of editor
alone needs no new build.

## Test

`scripts/dev.sh verify` puts formatting, lock files and generated files right,
then runs only the tests the change can break. It prints a line for each check
and only the failure when one fails. A push only puts formatting and lock files
right. Once any `scripts/dev.sh` command has run, the Ibis push hook checks
author, committer and credit addresses, including the maintainer's GitHub
noreply ID. Check other IDs against the source yourself. See [Giving credit](CONTRIBUTING.md#giving-credit). GitHub runs
every test.
`scripts/dev.sh check tests -E 'test(NAME)'` runs one test
and stops it if it hangs, which `cargo test` never does. Don't name a crate
with `-p`: Cargo then builds every outside package again. Use invented data.

Tests ask stand-ins, not real apps. A stand-in may say only what the real one has said,
and `scripts/dev.sh check real` asks the real one again. Every release asks them all with
`check release`, which adds Quick Copy; no pull request does.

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

Two checks to run after a change to reading or saving, both in under a minute with invented files
(set `IBIS_PDFIUM`, and install Pandoc for the first):
`python3 scripts/document_reports.py target/debug/ibis FOLDER` compares the problems Ibis finds in 50
documents with the right answers, and `python3 scripts/bib_rounds.py target/debug/ibis SEED` fixes,
edits and undoes random `.bib` files. Take a new seed each time.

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
the core. One that changes only pages nothing reads, such as this one, runs neither
the tests nor the builds. Main runs the Rust tests on a Mac too; a pull request does
only when it changes `ibis-os`, `ibis-native`, `ibis-native-ffi` or `ci.yml`. A draft runs the full Rust
suite in Quick check alone. Its `Checks` stays red until it is marked ready and all
has run.

GitHub is often out of Macs. On our own Mac, `scripts/dev.sh check pull NUMBER` builds
and tests a pull request from this repository, joined with main, and marks its commit. It
lets other builds in between its steps, and leaves out the core tests when GitHub's "Test
Mac core" has passed them. `Checks` then needs no Mac from GitHub. Without that mark a dropped Mac job passes with
a warning, unless the change can stop the Mac app from compiling, as
one in a Rust file with Mac-only code can (`scripts/verify.py --needs-swift`): then `Checks` stays red. A cancelled Mac always fails
it. The "Mac" status on main's last commit stays yellow until one has passed it; every
merge asks again, or run `scripts/dev.sh check main` on a Mac. Main checks one merge at a
time and then the newest, so a merge in between is cancelled: not tested, not passed. Fix a red main before anything else.

## Helping while the maintainer is away

1. Keep a single [Ibis report](https://github.com/ibiscite/ibis/issues/new/choose).
   Link any related work in another repository. Ask before quoting private
   feedback or naming its sender. Keep [security reports](SECURITY.md) private.
2. Reproduce with invented data. For the apps, use the setup and tests above.
   For the [website](website/README.md), run `node website/build.mjs` and
   `node --test website/tests/*.test.mjs`. For [Obsidian](plugins/obsidian),
   run `scripts/dev.sh check tests -E 'test(=plugins::obsidian)'` and record the installed
   plugin version separately from the Ibis version. For a [tap problem](https://github.com/ibiscite/homebrew-tap),
   record the platform, formula version and source release, then check the
   tap's Tests workflow on the proposed fix.
3. Share a tested workaround on the original report. Say which versions you
   tried, what to back up, how to reverse it and what still fails. Leave
   a patch, test results and outstanding risks for the maintainer. Leave
   publishing, tagging and updates to the designated release maintainer.

## Sharing one machine

Work on the core, the CLI, the docs and the Linux app under X11 needs no computer of
ours: do it in the cloud, and use the Mac, Windows and Ubuntu computers for real apps.

Keep one worktree per task at `.worktrees/TOPIC`, each with its own `target`: two
checkouts that share one can run each other's code. Run `git config ibis.sweep true` once
on each computer. After a build, every three hours at most, `scripts/sweep.sh` then
removes finished worktrees and builds nobody used for three days, and keeps the rest under
60 GB. It says what it did in `~/.cache/ibis-sweep.log`.

`scripts/dev.sh` waits for its turn to build, starts nothing under 20 GB of free disk and
ends a build under 15. A whole test suite keeps the turn; tests chosen by name don't. Set `CARGO_BUILD_JOBS` to choose the worker count.

Releases: [docs/releasing.md](docs/releasing.md). AI apps:
[docs/connect-assistants.md](docs/connect-assistants.md).

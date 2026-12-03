# Testing

This page lists checks in this checkout and what they establish. A test
definition does not certify a passing run. Plans live in
[ROADMAP.md](../ROADMAP.md); performance checks and limits are in
[architecture](architecture.md#performance-checks).

## What a test must earn

- Assert a distinct supported outcome or regression a person or client sees;
  it must fail without the change. Prefer an existing fixture over a second
  assertion of the same outcome.
- Protect citation fidelity, parser bounds, public contracts, failed saves,
  cancellation, stale replies, delivery ownership and privacy. Keep native
  tests where the operating system decides the outcome.
- Use invented data, deferred promises and fake clocks; native waits need
  deadlines. A Mac picker focus wait names its transition with `waitForFocus`,
  which reports the key window, first responder and picker state when it
  expires. The picker store decides which controls can hold focus, so tests
  of that rule need no window. Delete tests for withdrawn behaviour, call order and raw source
  or stylesheet text. Rules checked over parsed stylesheets
  (`apps/desktop/src/design.test.ts` and `ui/ownership.test.ts`) stay: they hold the
  design system's rules ([design](design.md#how-the-design-changes)). Review
  snapshot changes as code.

## Local commands

Everyday commands (setup, focused tests, landing) are in
[development](development.md#one-command-per-job). These are the specialised ones:

```sh
node --test scripts/doc-links.test.mjs
node scripts/gen.mjs --check
node scripts/contract-compat.mjs --base refs/tags/vX.Y.Z
```

Plain `cargo test` skips desktop Rust tests; `cargo test --workspace --locked`
includes them. `gen.mjs --check` checks generated files without replacing them;
For an offline contract report, pass the tag of a published release already
available locally. The separate `Contract report` workflow selects the latest
published release through GitHub. It lists additions, removals and changes
in its job summary ([decision 0028](decisions/0028-engine-first.md)).
To update a reviewed Rust snapshot, use `INSTA_UPDATE=always cargo test -p CRATE`
and inspect the `.snap` diff.

## Python stdio client

The [Python client](../crates/ibis-cli/tests/stdio_client.py) uses only the Python 3
standard library and starts `ibis serve --stdio` with a temporary configuration
directory. It sends the invented record from [case 05](../fixtures/cases/05-unicode-key.json)
as CSL-JSON with no library flags and compares the returned Pandoc citation to
the fixture’s exact text.
After stdin closes, the process drains both complete requests and exits 0.
An unknown method returns JSON-RPC `-32601` (`usage`) with the request ID.
EOF one byte short of a frame returns `-32700` (`bad-input`) with a null ID
and exits 3. A search limit of zero returns `-32602` (`bad-input`) with the
request ID. A limit of one still succeeds in the same session.

The CLI server test runs the client with Cargo’s built executable and requires
Python 3 on `PATH` (`python` on Windows). To use an installed build, pass its path.

```sh
cargo test -p ibis --locked --test server python_client_proves_stdio
python3 crates/ibis-cli/tests/stdio_client.py /path/to/ibis
```

## What exists

| Layer | What it checks | Limit |
| --- | --- | --- |
| Rust unit, integration and proptest | Parsers, search, citations, settings, source lifecycle and delivery guards. | Simulated decisions do not prove native focus, permissions or insertion. |
| Engine boundary | `engine_boundary.rs` compares Cargo's dependency graph with allowed layers. | A crate boundary check, not a behaviour test. |
| CLI/MCP fixtures | [Canonical cases](../fixtures/cases/README.md), [formatted fixtures](../fixtures/formatted/README.md), schemas and error transcripts. | Covers only the requests each front end can express. |
| Zotero evidence | [Zotero's own Quick Copy output](../fixtures/zotero/quick-copy/README.md) for 297 invented items in each curated style, compared with Ibis reading them from Zotero and from an exported CSL-JSON file; every difference is listed per style. | Quick Copy text, HTML and bibliography layout only: Word fields and compiled documents are separate evidence. |
| LaTeX evidence | [Ibis's BibTeX for every invented item](../fixtures/latex/README.md), from Zotero and from CSL-JSON, compiled with biblatex and Biber under pdfLaTeX in two styles; every finding is listed per style. | Runs only where TeX Live is installed, not yet on hosted CI. |
| Reference set | [An invented set](../fixtures/reference-set/README.md) in the [layout the spec describes](reference-set.md), read as a library and written again byte for byte; `ibis check` against a set and its quotation check, through the real executable. | Quotations are checked in invented PDFs' text only. |
| Interface tests | Picker, Settings, keyboard, composition, delayed replies and accessibility structure with shared IPC/delivery fakes; the canvas checks portalled citation details and Reader. | jsdom and synthetic events do not exercise native clipboard/input APIs, a real input method or screen reader. |
| Native WebKit canvas | System WebKit colours and measured layout rules on macOS. | Startup pictures are not reviewed visual-state comparisons. |
| Picture gate | Every canvas PNG matches the committed visual spec in `apps/desktop/gallery/baselines/`, using pinned Linux WebKit and fonts. | Does not replace visual review or native platform checks. |
| Script tests | Workflow helpers, packages, publication, update feeds, budgets and Markdown links. | Native helpers have separate platform requirements. |

The daemon integration tests exercise every generated JSON-RPC method against
the in-process engine and stdio, race CLI and MCP startup, and check build
replacement, crash recovery and settings writes. Source-adapter tests kill a
daemon with a parser and a descendant running. The existing Windows Rust CI
job runs these tests and the named pipe's SID and first-instance tests. Unix
unit tests exercise directory permissions and peer UID comparisons.

Committed pictures are the visual spec: CI rejects missing/extra pictures, dimension changes, or more than 0.01% differing pixels (pixelmatch threshold 0.1); failures attach actuals and diffs.
To accept a visual change, run `bash scripts/update-picture-baselines.sh RUN_ID` on the failed run, review the PNGs and commit them with the change.
Baselines come only from that pinned CI image, never from a local render; an empty baseline folder fails until seeded this way.

The weekly [style workflow](../.github/workflows/styles.yml) renders invented
records against pinned and newest upstream styles, locales and citeproc-js.
Known exceptions are explicit. Preview compares a numbered release with its
predecessor and attaches changed style IDs to the release notes.

## Native journeys and installed updates

Real-app journeys and the installed-update qualification are specified in the
headers of `scripts/smoke-native.py`, `scripts/update-e2e.py` and
`scripts/mac-update-e2e.sh`; hosted runner
coverage is in [compatibility](compatibility.md#platforms-tested-and-targeted),
and paste permission survival in [signing](code-signing.md#qualification-before-claiming-permission-survival).

The [native Linux development picker](../native/linux/README.md) has an X11
journey on Ubuntu. It checks initial search focus, the engine-selected result
and citation preview, clipboard readback from the Copy button and Return, and
engine exit when the window closes.

## Update consent keyboard safety

An update offer waits for an idle, empty, focused picker; Later is the default
and only the exact Install action accepts. Node monitor tests cover Enter, held
keys, composition and stale replies; Rust tests cover busy input and obsolete
tickets; Linux CI runs `gtk_offer_return_declines_and_explicit_install_button_accepts`
under Xvfb. Installed keyboard behaviour still needs platform evidence.

## Native evidence

Each `smoke-native.py` invocation writes
`OUTPUT/evidence-RUN_ID/manifest.json`, including failure and unavailable
runs. Exit 0 means pass, 1 failure, 2 unavailable; unavailable is not coverage.
The [closed schema](../scripts/native_evidence.schema.json) is checked on
write. Bundles are limited to one manifest, 1 MiB and 4,000 events,
in a new directory. Other logs are separate diagnostics.

The manifest records build, harness and fixture hashes, the observed
environment and fixed action/result codes; unobserved fields have reasons. It
attaches no screenshot, raw readback or desktop text.

Use one GUI worker per synthetic desktop, keep a failing bundle, then add the
regression at the layer that owns the cause.

## Where checks run

[`check.sh`](../scripts/check.sh) holds the commands of CI's checks as named
parts (`identities`, `scripts`, `desktop-deps`, `web`, `interface`, `format`,
`brand`, `lint`, `lint-app`, `test`, `test-app`, `fidelity`, `generated`,
`generated-headless`, `csl`). CI's jobs call
these parts, and with no arguments the script runs the parts that
`ci-plan.mjs --local` selects for the branch against `origin/main`, so a machine
runs CI's checks for its own system. CI alone adds the other systems, the
picture gate, the native GUI tests, actionlint, `cargo deny` and the release
checks. The local selection installs the locked frontend dependencies before
the desktop checks. Install system dependencies in advance. The `fidelity`
check requires Pandoc, and `lint` and `lint-app`
fail on warnings, as CI does.

[`land.sh`](../scripts/land.sh) runs `check.sh` from a clean, named branch.
It reuses a successful check for the same clean head and merge base in that worktree.
While main's latest finished push CI failed, it refuses any title but `fix` or
`revert` and names the red run. Rust uses this worktree's `target` without
sccache ([decision 0049](decisions/0049-local-gate.md)).

After passing, it pushes the checked head, preserves existing PR text or creates
a PR from `--title`/`--body-file` or the first non-merge commit, marks drafts
ready and requests squash auto-merge. Signed-off-by and Assisted-by trailers
carry into the squash commit. Until the queue is enabled, GitHub merges once
**CI result**, **Pull request conventions** and **Review gate** pass. With the
queue enabled, passing PRs enter the queue and GitHub runs the full CI suite
on the combined candidate against current main. Conventions and review pass
for the group because GitHub requires both checks on each PR before entry.
Keep the worktree until the PR merges, then run
`land.sh end NAME` or `land.sh end --merged`.

[CI](../.github/workflows/ci.yml) runs on in-repository PRs and pushes to main.
Push the first testable change to the draft and check the run for its exact
head before visual signoff or final review. If you add a workspace crate,
the focused local check is:

```sh
node --test --test-name-pattern='Release Please bumps every workspace crate' scripts/release-config.test.mjs
```

**CI result** requires every selected job to pass. Unknown inputs select all
applicable checks. A newer push cancels superseded PR checks. Add `ci:full`
before the next push to select every PR check.

| Job | Where it runs |
| --- | --- |
| Plan, web scripts and CI result | Every PR, merge group and main run. The plan checks checkout portability before selecting builds. |
| Public commit identities | PRs and main pushes. |
| Dependency policy and workflow validation | Changes to dependency metadata, workflows or other inputs that require the full plan, plus scheduled and manual runs. |
| Rust and native builds | Selected Rust and platform inputs. Linux checks the workspace and generated files. Windows checks affected workspace and WinUI inputs. macOS checks the native picker when its app, FFI or bundled CLI changes. |
| Tauri bundle and desktop checks | Tauri changes and changes to its build inputs, with coverage on Linux, Windows and macOS. |
| Picture gate and CSL suite | Changes to canvas inputs and CSL inputs, respectively. |
| Release qualification and broad workspace tests | Affected main pushes and scheduled or manual qualification. Release qualification includes performance budgets and minimum Rust. |
| CodeQL, fuzzing and system WebKit | CodeQL scans main, release tags and its schedule. Fuzzing and system WebKit run on the CI schedule and manual runs. |

**Pull request conventions** checks the title and the Tauri freeze on PR edits
for every author. **Review gate** runs main's code to require an
[independent review](development.md#landing-pitfalls) of guarded paths. Handoff edits leave the build running. After retargeting a PR onto `main`, push a commit to run builds
for the new base. **Plan the checks** (`scripts/ci-plan.mjs`) checks
checkout portability for every PR. An empty claim runs the always-on checks
when Git verifies identical trees. Known Markdown prose and website copy run
the link, decision index, and website content checks without installing or
building the desktop or discovering canvas inputs. Edits confined to Rust
source in `crates/` skip canvas discovery. The plan skips workspace lint and
tests for a change to the app alone,
the pictures without an interface change, and [CSL conformance](../crates/ibis-csl/CONFORMANCE.md)
unless the formatter or one of its workspace dependencies changes. Linux release
checks (release mode, minimum Rust, performance) run if a workspace crate can
change. Any other, generated or shared
path (Cargo files, toolchain, `build.rs`, `fixtures/`, `.github/`, `scripts/`,
`locales/`, `website/`, the other `plugins/`, `brand/`) and anything it cannot
read runs the full suite, as do main, schedules, manual runs, pushes to PRs
carrying `ci:full`, and the repository variable `CI_SELECTION=full`. The
GTK compile and WinUI build steps run for changes to their shell or shared
engine inputs. The Pandoc and Obsidian plugins run the command line's checks, whose tests drive
them. **CI result** checks each
planned job as selected-and-passed or not-selected-and-skipped.
Fork PRs skip every job, so their **CI result** fails; they keep read-only title
feedback.


All three systems use GitHub-hosted runners by default
([decision 0049](decisions/0049-local-gate.md)). Tests run on the newest
generally available images ([0074](decisions/0074-latest-os-first.md)):
`ubuntu-26.04`, `xcode-27` (macOS 27; `macos-latest` is still macOS 26) and
`windows-2025`. Release builds use the same images, except the Linux
packages, which build on `ubuntu-22.04` so a self-updating AppImage keeps
starting where earlier builds ran. Each workflow names an image once, at a
YAML anchor; the weekly Nix check uses the floating `-latest` labels. Pull requests use hosted
runners. On push, scheduled, and manually dispatched CI runs on `main`, the
repository variable `RUNNERS` can send the macOS Rust and desktop job to the
maintainer's Mac. `{"macos":["self-hosted","ibis-mac"]}` maps that job to the
machine's labels. `{}` or an unset variable keeps the job hosted.
The Mac serves one job at a time and keeps state between jobs. It runs GitHub's
[actions/runner](https://github.com/actions/runner) as the maintainer's user,
with its own `CARGO_HOME` and `RUSTUP_HOME` set in the runner's `.env`. The Rust
build cache action runs only on hosted machines.

The maintainer's machines are the primary evidence for the latest systems.
The Mac runs macOS 27. The Ubuntu box (`ssh ubu`) runs Ubuntu 26.04 headless,
with no monitor, so interface checks there run under Xvfb. The Windows laptop
(`ssh pred`) runs Windows 10 22H2, so Windows 11 evidence comes from the hosted
Windows Server 2025 runner until the laptop is upgraded; that is the closest
hosted system, not a Windows 11 desktop.

Preview's builds, signing and attestations always run on fresh hosted machines.
A fork PR runs its own copy of the workflows. The repository requires approval
for every outside contributor's workflow run. Keep those runs unapproved while
the runner is registered. Windows and Linux stay hosted. The Notepad paste
test needs an unlocked desktop and the Linux job installs packages with sudo.

Daily/manual CI runs add WebKit and two minutes of fuzzing for every parser in the
[threat model](threat-model.md) (`ibis-fuzz`, with the grown corpus cached between
nights; seeds run with `cargo test -p ibis-fuzz`). The WebKit job keeps a picture
of every scenario a guard fails on, with the WebKit version, as an artifact. It also
runs ten shuffled desktop Vitest passes with two workers and no retries. It
logs each fixed seed and Vitest names any failing tests. Any failed pass fails
qualification. Reproduce a single pass with
`pnpm -C apps/desktop exec vitest run --sequence.shuffle --sequence.seed SEED --maxWorkers=2 --retry=0`
or run the first three seeds with `bash scripts/ci-flake-hunt.sh 3`.

[Nightly qualification](../.github/workflows/nightly.yml) installs the published
Nightly packages on Ubuntu, macOS and Windows, as a person would, and runs the
installed journeys. It reads the Nightly tag once, verifies every package's
attestation against that commit and names it in each job, its **Nightly
qualification result** and each journey's evidence. Its tools come from the
workflow's own commit, so a tooling fix applies before the next Nightly. On a
hosted Mac it grants paste permission to the staged bundle only
(`scripts/macos-grant-paste.sh`), since nobody can answer the prompt there.
Ubuntu and Windows are qualified only when that Nightly's run published them
(`NIGHTLY_TAURI` in `preview.yml` at the Nightly's commit); while the Windows
and Linux Nightly is paused, the result requires the Mac alone.
The macOS installed job launches the verified nightly with 10,000 generated
BibTeX references and samples it after four minutes hidden. It sums physical
footprint across the app and its WebKit helpers and reports interrupt wake-ups (`ri_interrupt_wkups`) per
second over the same interval. The step summary and nightly report show both
against [0032](decisions/0032-release-gates.md)'s 200 MiB and 1 wake-up/s budgets.
These measurements are report-only. An over-budget or unavailable sample does
not fail qualification. Hosted runners do not establish shortcut-to-typeable
latency on a real desktop. The combined memory and summon gate waits for
phase 2 of [0065](decisions/0065-one-warm-engine-thin-shells.md).

Which result gates what:

- Main's push **CI result** judges the source alone. It gates publication: the
  one nightly a day is built from main's head only once its push CI passed, so
  a red or unfinished main keeps the preceding nightly. `land.sh`'s red-main
  rule reads the same push result.
- The daily CI run adds WebKit and fuzzing of the same source; a failure
  updates the "Daily checks failing on main" issue.
- **Nightly qualification result** judges the published Nightly; a failure
  updates the "Nightly qualification failing on main" issue. It never blocks a
  merge or the next Nightly. A manual run can start from any branch to try a
  qualification change; only runs on main report.
- A job GitHub never started, or whose runner it lost, says nothing about the
  code. When that is a first attempt's only failure,
  [Retry lost runners](../.github/workflows/retry-lost-runners.yml) reruns the
  lost job and the jobs that need it once (the whole run when several were
  lost), and that first attempt reports nothing. A job that ran and
  failed is never retried.

Run CI and Nightly qualification manually on main before a stable release.
[Preview](../.github/workflows/preview.yml) keeps full builds, signing and
install/start checks before publishing. Nix and syntax-tool workflows confirm
after merge. RustSec advisories block dependency changes on PRs and main, release
publication and the weekly check; other failures warn. Publication details are
in [RELEASING.md](../RELEASING.md).

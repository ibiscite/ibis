# Testing

This page lists checks in this checkout and what they establish. A test
definition does not certify a passing run. Plans live in
[ROADMAP.md](../ROADMAP.md); performance checks and limits are [below](#performance-checks).

## What a test must earn

Change a test’s expected result only when its behavior is meant to change,
and say so on the pull request.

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

Confirm paste permission survives the first real native Nightly update.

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

See [landing](development.md#landing) for the merge procedure.

[CI](../.github/workflows/ci.yml) runs on in-repository PRs and pushes to main.
Push the first testable change to the draft and check the run for its exact
head before visual signoff or final review. If you add a workspace crate,
the focused local check is:

```sh
node --test --test-name-pattern='Release Please bumps every workspace crate' scripts/release-config.test.mjs
```

**CI result** is the required build check. Script tests, dependency policy
and commit identities always run. The desktop bundle, frontend tests, app
lint and app tests are selected together when the Tauri code or its Rust
dependencies can change. Generated-file checks use the headless generator
when only the engine, MCP or CLI files can change. When selected, `Rust and desktop` runs
on Ubuntu, macOS and Windows, with one job per system. An app-only Swift change
runs the native Mac picker on macOS alongside the always-on checks. The Mac
build also runs when its FFI, bundled CLI, or shared inputs change. The local
gate runs the same Mac build and tests on macOS. A newer push to a PR
cancels its superseded build. Label edits leave build checks in place.
Add `ci:full` before the next push to request the full suite.
**Pull request conventions** checks the title and the Tauri freeze on PR edits
for every author. **Review gate** runs main's code to require an
[independent review](development.md#landing-pitfalls) of guarded paths. After retargeting a PR onto `main`, push a commit to run builds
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
The macOS installed job launches the verified nightly with 10,000 generated
BibTeX references and samples it after four minutes hidden. It sums physical
footprint across the Swift shell and Rust engine and reports interrupt wake-ups (`ri_interrupt_wkups`) per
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

## Performance checks

`crates/ibis-engine/tests/perf.rs` measures what a person feels, on the engine
path the desktop calls, with invented BibTeX libraries of 10,000 and 100,000
references. Each case runs in a fresh release process:

- `open_ms`: a new engine reads the file until it can search;
- `first_search_ms` and `summon_ms`: the first query after summoning the
  picker, and the recently added rows it shows first;
- `typing_p50_ms` and `typing_p95_ms`: every prefix of five queries, 252
  searches;
- `first_cite_ms`: the first citation on a formatter warmed at startup, as the
  app does it, and `format_p50_ms` over 30 warm two-reference citations;
- `refresh_ms`: re-reading the edited file while copies keep committing;
- `rss_mib` and `idle_cpu_percent`: resident memory after opening and
  searching, and CPU over 10 s with the library open and watched.

Window paint, the webview and the desktop command layer are outside it; read
from the code, the desktop adds a few cloned library summaries and 50 row
conversions per search.
`scripts/picker-budget.mjs` limits the picker's entry JavaScript and CSS to
400 KiB gzipped, and `ibis-engine/tests/library_memory.rs` counts heap bytes
at 10,000 records.

`scripts/perf.mjs` owns every limit:

```sh
node scripts/perf.mjs run                 # medians of three rounds
node scripts/perf.mjs check windows       # this machine class's budgets
node scripts/perf.mjs compare origin/main # head against a base, same machine
```

**What fails.** When selected, the release checks compare a pull request
against its base commit on the same runner: both
sides build with the pull request's harness and run in alternating rounds. A
metric fails when its median is more than 20% slower than the base **and**
slower by more than a fixed floor (2–3 ms for searching, 10 ms for citing,
30 ms for warming the formatter, 50–75 ms for opening and refreshing, 15 MiB
of memory) in both the first comparison and a second comparison that starts
with the opposite build. This reduces the effect of short bursts of shared
runner load. When the build inputs are unchanged or the base cannot build or
run the first comparison, the pull request is measured alone. A failure running
the pull request's harness fails the check. Every measured batch must also
meet the `shared` budgets, and pushes and nightlies `check shared`.

Budgets are 2× a fixed machine's median and at least 3 ms over it (a second
session on the Windows laptop ran twice as slow with background work), memory
1.2×, idle 0.5% of a core, and never above what a person notices: typing
50 ms; first search, first citation and warm formatting 100 ms. Shared-runner
budgets are 2.5× the hosted median and at least 5 ms over it, memory 1.2×,
idle 1%. Run `check` on an idle machine; it prints the load average.

Two runs of the same engine on the Windows laptop differed by at most 11% on
the judged metrics; a build that sleeps 5 ms in each search fails `compare`.

**Measured 2026-11-18**, medians of three rounds:

| Metric | Windows 10k | Windows 100k | Hosted 10k | Hosted 100k | Linux desktop |
| --- | --- | --- | --- | --- | --- |
| Open | 586 ms | 5.83 s | 249 ms | 2.58 s | pending |
| First search | 1.8 ms | 14.5 ms | 0.8 ms | 10.1 ms | pending |
| Recent rows | 0.2 ms | 1.7 ms | 0.1 ms | 1.9 ms | pending |
| Typing p50 / p95 | 1.3 / 2.0 ms | 15.5 / 22.2 ms | 0.7 / 1.1 ms | 5.6 / 9.6 ms | pending |
| First citation (warmed) | 19 ms | 21 ms | 11 ms | 14 ms | pending |
| Warm two-reference citation p50 | 51 ms | 55 ms | 30 ms | 32 ms | pending |
| Formatter warm-up at startup | 205 ms | 199 ms | 115 ms | 113 ms | pending |
| Refresh | 781 ms | 5.57 s | 459 ms | 2.40 s | pending |
| Resident memory | 45 MiB | 374 MiB | 51 MiB | 433 MiB | 52 / 432 MiB |
| Idle CPU | 0% | 0% | 0% | 0% | 0% / 0.1% |

Windows is a 4-core i7-7700HQ laptop on Windows 10, quiet. Hosted is GitHub's
`ubuntu-24.04` runner in a release check. The Linux desktop has 8 threads and
was measured at load averages of 8–48, so only its memory is recorded. Both
`check linux` and `check mac` fail with the list of pending budgets. Use `run`
to collect measurements for either system.

Two numbers miss earlier targets that nothing enforced: opening or refreshing
100k references takes about 6 s on the Windows laptop against 3 s, and Linux
memory at 100k is 433 MiB against 400 MB. The budgets stop both getting worse;
they do not accept them. A profile of opening shows one thread doing the
BibTeX work (converting entries about half, parsing a quarter, resolving
crossrefs a sixth) and then the snapshot's per-record fingerprints. Converting
entries on several threads gave the same records but no faster open on the
Windows laptop. A two-reference citation takes 2.5× a single one: each of
citeproc's text, HTML and RTF passes costs four to five times more with the
second reference.

### Daemon measurements

Measured on arm64 macOS on 2026-11-26 with a release build and the 10,000
invented references produced by `library` in `crates/ibis-engine/tests/perf.rs`.
Times include the entire `ibis search avery --file … --json` invocation.
Cold starts use a fresh daemon with the file already in the OS cache. Warm
searches reuse its loaded library and index.

| Measurement | Median | Samples |
| --- | ---: | ---: |
| Cold CLI search | 354.9 ms | 7 |
| Warm CLI search | 93.7 ms | 35 |
| One daemon RSS after searches | 64.1 MiB | 7 |
| Three concurrent `ibis serve --stdio` processes, combined RSS | 221.9 MiB | 3 |

RSS was sampled with `ps` after the same search and counts shared pages in
each process. The daemon exited 60.1 seconds after its last client disconnected.

### App measurements

These are the Tauri app's numbers against
[0032](decisions/0032-release-gates.md)'s budgets. Each native shell has to
beat them on the same system.

On Linux, the nightly from 2026-11-27 (`d03da33f`) ran with 10,000 references
from the generator in
[`macos-nightly-budget.swift`](../scripts/macos-nightly-budget.swift), so all
three systems use the same library. It used a disposable profile with update
checks off. The protocol is the same as on the Mac: start, wait 15 s, hide,
then sample over 240 s.

The installed native Mac Nightly report uses the same 10,000-reference fixture.
It verifies a search in the picker, hides it with the bundled CLI, and measures
the Swift shell and the Rust engine for its private socket together. The report
names the verified disk image digest and bundle version. A sample is unavailable
if either process cannot be identified or changes during measurement. This
report is separate from the installed citation journey.

The machine is a 4-core, 8-thread i7-4770 with 15 GiB of RAM, running Ubuntu
26.04 and WebKitGTK 2.52. The app ran under Xvfb and Openbox on X11, with
software rendering and the accessibility bridge on, at load averages below
1.3. Memory is the summed PSS of the app and every child process, including
the WebKit web, network and sandbox helpers. Wake-ups are context switches
summed over all threads, so they are an upper bound.

| Measurement | Linux 10k | Linux 50k | Budget |
| --- | --- | --- | --- |
| Hidden memory (PSS) | 413–425 MiB | 730 MiB | ≤ 200 MiB |
| Hidden idle CPU | 0.27% of a core | 0.29% | ≤ 0.2% |
| Hidden wake-ups | 24.7/s | 24.8/s | ≤ 1/s |
| Shortcut to keyboard focus, p50 / p95 | 62 / 86 ms | p95 86 ms | p95 ≤ 100 ms |

- **Memory:** at 10k, `ibis-desktop` uses 221 MiB, about 90 MiB of it for the
  library. The WebKit page uses 167–180 MiB and the network process 19 MiB.
- **Wake-ups:** about 20 a second are on the app's main thread, which matches
  a 50 ms timer.
- **Opening:** the figures time Ctrl+Shift+Y to the app holding X keyboard
  focus and include up to 23 ms of probe overhead. "avery", typed at that
  moment, arrived whole 5 times out of 5. A full accessibility check that
  Search has focus adds an AT-SPI tree walk of 90–180 ms, which is too slow to
  judge a 100 ms budget.
- **100k:** not measured, because 100k generated references exceed the app's
  64 MiB library file limit.
- **Windows:** pending.

On macOS, the installed nightly from 2026-11-26 used 255 MB of physical
footprint after four hours hidden with a real library
([0065](decisions/0065-one-warm-engine-thin-shells.md)), against the same
200 MiB budget.

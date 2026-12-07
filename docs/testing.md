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
  deadlines. The one exception is the shipped sample library
  (`crates/ibis-engine/resources/samples.csljson`): eight famous papers with
  public bibliographic metadata only, no abstracts, PDFs or text (maintainer,
  2026-12-06). Practice tests name those records; every other fixture stays invented. A Mac picker focus wait names its transition with `waitForFocus`,
  which reports the key window, first responder and picker state when it
  expires. The picker store decides which controls can hold focus, so tests
  of that rule need no window. Delete tests for withdrawn behaviour and
  review snapshot changes as code.

## Local commands

Everyday commands (setup, focused tests, landing) are in
[development](development.md#one-command-per-job). These are the specialised ones:

```sh
node --test scripts/doc-links.test.mjs
node scripts/gen.mjs --check
node scripts/contract-compat.mjs --base refs/tags/vX.Y.Z
```

`gen.mjs --check` compares the generated files with the checkout.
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
| Word field evidence | [Four invented Word documents](../fixtures/zotero/word) that Zotero refreshed in real Word for Mac: two written in Zotero's format by hand and two that `ibis call fields` wrote through [`plugins/word/mac.mjs`](../plugins/word/mac.mjs), one with footnote citations. The engine must refresh each with no citation change. The [repeatable real-Word run](../plugins/word/README.md#real-word-check) uses `mac.mjs` through Apple Events or `windows.mjs` through COM to insert citations, edit a locator, add a bibliography and check refreshes, including footnotes. A restyle between in-text and note styles through `ibis word refresh --style` was run in Word for Mac both ways, with a note that keeps typed text and a note holding two citations. `ibis word insert`, `bibliography` and `refresh`, which the picker uses for live citations, share one flow checked against a stand-in document (`crates/ibis-cli/src/word/document_tests.rs`). | The desktop runs are by hand. The Zotero refresh evidence is from Word for Mac. The Office add-in's document side is checked against a stand-in for Office.js through the real `ibis` (`plugins/word/office.test.mjs`). The add-in was run by hand in Word for Mac with invented libraries: search, insert, edit, bibliography, placeholders, restyle, citation language, Unlink, Find in PDF and Copy Cited Works. In PowerPoint and Excel for Mac it put citations into slide text and a cell, and a reference list. Its keyboard shortcut reopened it with the search ready in Word and PowerPoint for Mac, and Show Page drew a PDF page in a browser against an engine with the `page-image` method and a locally built page helper. On Windows 10 the add-in ran by hand in Word with the same checks, Show Page drew pages through the Windows page helper (`IbisOCR.exe`), the picker and `ibis word insert`, `bibliography` and `refresh --style` (to footnotes and back) wrote live fields over COM, and PowerPoint took citations, a reference list and the shortcut. Excel for Windows and Word on the web have yet to run it. |
| LibreOffice Writer | The [headless Writer check](../plugins/libreoffice/README.md#headless-check) uses Writer and the built `ibis` CLI to insert and edit APA and Chicago notes citations, write bibliographies and refresh twice. It reopens the saved ODTs to check the reference marks, footnotes and bibliography text. | Requires LibreOffice with its bundled Python. The headless check runs locally and skips when that installation is absent. |
| LaTeX evidence | [Ibis's BibTeX for every invented item](../fixtures/latex/README.md), from Zotero and from CSL-JSON, compiled with biblatex and Biber under pdfLaTeX in two styles; every finding is listed per style. | Runs only where TeX Live is installed, not yet on hosted CI. |
| Setup and flow matrices | `setup_matrix.rs` reads each kind of library (none, BibTeX, biblatex, BibDesk, CSL-JSON, RIS, CSV, EndNote XML, a folder of PDFs, Zotero open with and without Better BibTeX or sharing, Zotero closed with its database, several at once) and cites through the command line, MCP and the shared engine, cold and warm. `flow_matrix.rs` drives a shell's private engine through summons: switching apps and formats, changing or editing the library, Zotero starting, quitting or sharing, typing fast, Escape, page shorthand, several references, undo, a restart and a large library (`IBIS_MATRIX_LARGE=100000`). Each writes `target/matrix/`, one pass, fail, known, unsupported or missing line per cell, marked confusing where a researcher would be puzzled. | Zotero is a stand-in for its local API; its flows and closed-database cells run only when nothing holds Zotero's port. Flows run on macOS and Windows; Ibis knows no Linux app yet. |
| Reference set | [An invented set](../fixtures/reference-set/README.md) in the [layout the spec describes](reference-set.md), read as a library and written again byte for byte; `ibis check` against a set and its quotation check, through the real executable. | Quotations are checked in invented PDFs' text only. |
| Script tests | Workflow helpers, packages, publication, update feeds, budgets and Markdown links. | Native helpers have separate platform requirements. |

The daemon integration tests exercise every generated JSON-RPC method against
the in-process engine and stdio, race CLI and MCP startup, and check build
replacement, crash recovery and settings writes. Source-adapter tests kill a
daemon with a parser and a descendant running. The existing Windows Rust CI
job runs these tests and the named pipe's SID and first-instance tests. Unix
unit tests exercise directory permissions and peer UID comparisons.

Every native shell turn is captured from an engine into
`target/shell-replies` on each run (`cargo test -p ibis --locked --test daemon shell_replies`)
and never committed. The editor wait is captured from the daemon through a
loopback request. The Mac, WinUI and GTK decoder tests read that corpus and
check behaviour. The small hand-written examples in
[`fixtures/shell-wire`](../fixtures/shell-wire) are the wire contract for refusals and the held delivery.

The weekly [style workflow](../.github/workflows/styles.yml) renders invented
records against pinned and newest upstream styles, locales and citeproc-js.
Known exceptions are explicit. Preview compares a numbered release with its
predecessor and attaches changed style IDs to the release notes.

## Native journeys and installed updates

Confirm paste permission survives the first real native Nightly update.

Real-app journeys and the installed-update qualification are specified in the
headers of `scripts/smoke-native.py` and
`scripts/mac-update-e2e.sh`; hosted runner
coverage is in [compatibility](compatibility.md#platforms-tested-and-targeted),
and paste permission survival in [signing](code-signing.md#qualification-before-claiming-permission-survival).

The [native Linux development picker](../native/linux/README.md) has an X11
journey on Ubuntu. It checks initial search focus, the engine-selected result
and citation preview, clipboard readback from the Copy button and Return, and
engine exit when the window closes.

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

Hosted CI and the merge queue gate merges; local runs are for development ([the local-first loop](development.md#the-local-first-loop)). [`check.sh`](../scripts/check.sh) with no arguments runs the parts selected by `ci-plan.mjs --local` against `origin/main` for the current platform, for an Ubuntu machine that wants CI's selection before pushing; `check.sh PART` runs one part. Install system packages first; fidelity needs Pandoc and lint fails on warnings. Hosted CI adds other platforms, native GUI tests, actionlint, dependency policy and release checks.

[CI](../.github/workflows/ci.yml) runs for repository PRs and pushes to main. Push a testable draft and check its head's run before visual signoff or final review. After changing the PR base to main, push a commit to start builds for that base. Pull requests run the fast Linux checks for what changed (format, lint, tests, fidelity, generated files, scripts and dependency policy); `ci:full` widens that to every crate. The native pickers on macOS, Windows and Linux, the CSL suite and the release checks run from the merge queue on. A new push supersedes the previous build.

**CI result** requires selected jobs to pass and unselected jobs to skip. Script tests, dependency policy and commit identities always run. The planner selects checks for affected inputs, including the native shells and the full generated bindings when their inputs change. Markdown and website copy get link, decision index and content checks. Unknown or shared paths, main, schedules, manual runs and `CI_SELECTION=full` get full CI. A newer push cancels superseded PR checks. Forks cannot pass **CI result**. See [landing](development.md#landing) for the title and freeze gates.

For a new workspace crate, run:

```sh
node --test --test-name-pattern='Release Please bumps every workspace crate' scripts/release-config.test.mjs
```

Runner images are pinned in the workflows under the [latest OS policy](decisions/0074-latest-os-first.md). PRs and Preview use fresh hosted runners. On main, `RUNNERS` can route the macOS job to the maintainer's runner with `{"macos":["self-hosted","ibis-mac"]}`. An unset variable or `{}` keeps it hosted. Keep outside contributors' workflow runs unapproved while that runner is registered.

- **Main push CI** gates Nightly publication. A red or pending head keeps the preceding Nightly.
- **The merge queue** runs exactly what a push to main runs: the native pickers on three systems, the CSL suite and the release-mode, minimum Rust and budget checks, so main fails only on flakes.
- **Daily CI** adds bounded fuzzing. A failure updates the daily tracking issue.
- **[Nightly qualification](../.github/workflows/nightly.yml)** verifies provenance and runs the installed journey on Apple silicon. It reports failures separately from publication and records hidden memory and wake-ups.
- **[Retry lost runners](../.github/workflows/retry-lost-runners.yml)** retries once if the only failure is infrastructure loss before a job completes. Jobs that ran and failed require diagnosis. The merge queue drops a pull request as soon as its group fails, so a failed group is not rerun; instead `ci-ubuntu-deps.sh` retries a failed mirror refresh or install once after a minute before it exits 75.

Run CI and Nightly qualification manually on main before stable release. [Preview](../.github/workflows/preview.yml) runs full builds, signing and install/start checks. Nix and syntax-tool workflows confirm after merge. RustSec advisories block dependency changes and publication and fail the weekly check. See [RELEASING.md](../RELEASING.md).

## Performance checks

The engine harness in `crates/ibis-engine/tests/perf.rs` measures release builds with invented 10k and 100k reference libraries. It covers opening, searching, formatting, refreshing, memory and idle CPU. Use a real app for window and desktop latency. `ibis-engine/tests/library_memory.rs` checks heap use.

```sh
node scripts/perf.mjs run
node scripts/perf.mjs check windows
node scripts/perf.mjs compare origin/main
```

Run on an idle machine. [`perf.mjs`](../scripts/perf.mjs) owns the numeric limits. PR comparisons use both builds on one runner with the PR harness and alternating rounds. Regressions must exceed both a relative threshold and an absolute floor in two comparisons with reversed order. If base inputs are unchanged or the base cannot run, measure the head alone. Head harness failures fail the check. All measured batches must meet shared budgets.

Hosted macOS installed Nightly memory and wake-up samples are report-only pending [phase 2](decisions/0065-one-warm-engine-thin-shells.md). Historical engine, daemon and app figures are in [git history](https://github.com/ibiscite/ibis/blob/815d418fbea4f4d44e8e3ba9c07152ffdf5438fb/docs/testing.md#performance-checks).

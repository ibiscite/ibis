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
| Word field evidence | [Four invented Word documents](../fixtures/zotero/word) that Zotero refreshed in real Word for Mac: two written in Zotero's format by hand and two that `ibis call fields` wrote through [`plugins/word/mac.mjs`](../plugins/word/mac.mjs), one with footnote citations. The engine must refresh each with no citation change. `mac.mjs` repeats the real-Word run by hand on a Mac with Word: insert, edit a locator, add a bibliography and refresh, then refresh with Zotero. | Word for Mac only and run by hand. The Office add-in's document side is checked against a stand-in for Office.js through the real `ibis` (`plugins/word/office.test.mjs`); Word for Windows, Word on the web and LibreOffice have no real-app check. |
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

Every native shell turn is captured from a private engine into
`target/shell-replies` on each run (`cargo test -p ibis --locked --test daemon shell_replies`)
and never committed; the Mac, WinUI and GTK decoder tests read that corpus and
check behaviour, not bytes. The small hand-written examples in
[`fixtures/shell-wire`](../fixtures/shell-wire) are the wire contract for refusals and the held delivery.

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
headers of `scripts/smoke-native.py` and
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

Hosted CI and the merge queue gate merges; local runs are for development ([the local-first loop](development.md#the-local-first-loop)). [`check.sh`](../scripts/check.sh) with no arguments runs the parts selected by `ci-plan.mjs --local` against `origin/main` for the current platform, for an Ubuntu machine that wants CI's selection before pushing; `check.sh PART` runs one part. It installs locked desktop dependencies when selected. Install system packages first; fidelity needs Pandoc and lint fails on warnings. Hosted CI adds other platforms, native GUI tests, the picture gate, actionlint, dependency policy and release checks.

[CI](../.github/workflows/ci.yml) runs for repository PRs and pushes to main. Push a testable draft and check its head's run before visual signoff or final review. After changing the PR base to main, push a commit to start builds for that base. Use `ci:full` before the next push to request full CI. A new push supersedes the previous build.

**CI result** requires selected jobs to pass and unselected jobs to skip. Script tests, dependency policy and commit identities always run. The planner selects checks for affected inputs, including the native shells and the full generated bindings when their inputs change. Markdown and website copy get link, decision index and content checks. Unknown or shared paths, main, schedules, manual runs and `CI_SELECTION=full` get full CI. A newer push cancels superseded PR checks. Forks cannot pass **CI result**. See [landing](development.md#landing) for the title and freeze gates.

For a new workspace crate, run:

```sh
node --test --test-name-pattern='Release Please bumps every workspace crate' scripts/release-config.test.mjs
```

Runner images are pinned in the workflows under the [latest OS policy](decisions/0074-latest-os-first.md). PRs and Preview use fresh hosted runners. On main, `RUNNERS` can route the macOS job to the maintainer's runner with `{"macos":["self-hosted","ibis-mac"]}`. An unset variable or `{}` keeps it hosted. Keep outside contributors' workflow runs unapproved while that runner is registered.

- **Main push CI** gates Nightly publication. A red or pending head keeps the preceding Nightly.
- **Daily CI** adds WebKit evidence, fuzzing and shuffled Vitest. Use the logged seed to reproduce a failure or run `bash scripts/ci-flake-hunt.sh 3`. A failure updates the daily tracking issue.
- **[Nightly qualification](../.github/workflows/nightly.yml)** verifies package attestations against one Nightly head and runs the installed Mac journey. It reports failures on main without blocking merges or publication. The hosted Mac grants paste only to the staged bundle and reports hidden memory and wake-ups against the [release budgets](decisions/0032-release-gates.md). Shortcut latency needs a real desktop.
- **[Retry lost runners](../.github/workflows/retry-lost-runners.yml)** retries once if the only failure is infrastructure loss before a job completes. Jobs that ran and failed require diagnosis. The merge queue drops a pull request as soon as its group fails, so a failed group is not rerun; instead `ci-ubuntu-deps.sh` retries a failed mirror refresh or install once after a minute before it exits 75.

Run CI and Nightly qualification manually on main before stable release. [Preview](../.github/workflows/preview.yml) runs full builds, signing and install/start checks. Nix and syntax-tool workflows confirm after merge. RustSec advisories block dependency changes and publication and fail the weekly check. See [RELEASING.md](../RELEASING.md).

## Performance checks

The engine harness in `crates/ibis-engine/tests/perf.rs` measures release builds with invented 10k and 100k reference libraries. It covers opening, searching, formatting, refreshing, memory and idle CPU. Use a real app for window, webview and desktop latency. `scripts/picker-budget.mjs` checks picker assets and `ibis-engine/tests/library_memory.rs` checks heap use.

```sh
node scripts/perf.mjs run
node scripts/perf.mjs check windows
node scripts/perf.mjs compare origin/main
```

Run on an idle machine. [`perf.mjs`](../scripts/perf.mjs) owns the numeric limits. PR comparisons use both builds on one runner with the PR harness and alternating rounds. Regressions must exceed both a relative threshold and an absolute floor in two comparisons with reversed order. If base inputs are unchanged or the base cannot run, measure the head alone. Head harness failures fail the check. All measured batches must meet shared budgets.

Native shells must beat Tauri on the same system under the [release budgets](decisions/0032-release-gates.md). Hosted macOS installed Nightly memory and wake-up samples are report-only pending [phase 2](decisions/0065-one-warm-engine-thin-shells.md). Historical engine, daemon and app figures are in [git history](https://github.com/ibiscite/ibis/blob/815d418fbea4f4d44e8e3ba9c07152ffdf5438fb/docs/testing.md#performance-checks).

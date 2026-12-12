# External test suite health, 2026-12-11

One isolated Mac run passed 40 Obsidian tests in about 8.4 seconds and 37 Word adapter and model tests in about 15.8 seconds. The Obsidian run omitted the executable-discovery case below. These are single-run wall times. The daemon and CSL observations come from source review.

## Obsidian

- Remove the 200 ms timer after the Undo click. The mock returns the async click handler’s promise, and that handler awaits the engine’s undo and posts its notice before returning. Keep both assertions, which check the original file bytes and the new notice. [Test and timer](../../plugins/obsidian/main.test.mjs#L852) · [Click mock](../../plugins/obsidian/main.test.mjs#L73) · [Undo handler](../../plugins/obsidian/main.js#L1414)
- Seal executable discovery in the concurrent-start test. It clears the explicit command and prepends an invented binary to PATH, but the plugin tries installed Mac app paths first. A run can therefore exercise an installed Ibis while passing the process-count assertion. Have the fixture supply only invented candidate paths and assert which executable starts, preserving the two simultaneous requests and single-process check. [Discovery test](../../plugins/obsidian/main.test.mjs#L323) · [Candidate order](../../plugins/obsidian/main.js#L860)

## Daemon and formatter

- The retiring-engine test waits two seconds before releasing a lease. The disabled-recents test waits three seconds before checking the history file. Prefer a signal that the client reached the lease retry and a controlled flush boundary for the recents check. The Windows sharing-violation test also depends on its 425 ms wait landing between two checks. A controlled retry boundary would let the test assert cached results for the intended sharing violation. Preserve the process and file assertions in each case. [Lease check](../../crates/ibis-cli/tests/daemon.rs#L299) · [Recents check](../../crates/ibis-cli/tests/daemon.rs#L1044) · [Sharing violation](../../crates/ibis-cli/tests/daemon.rs#L686)
- The formatter gate sorts ten warm samples and uses the maximum as p95. One scheduler stall can therefore fail the warm threshold, even though the bibliography threshold uses the fastest of up to three runs. Keep the citation and 100-entry bibliography assertions in the regular suite. Measure timing with more samples in a dedicated performance job if repeat runs confirm load sensitivity. [Formatter gate](../../crates/ibis-csl/tests/format.rs#L943)

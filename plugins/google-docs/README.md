# Ibis for Google Docs

## Connectivity spike

**Chrome check pending.** The offline checks exercise the loopback listener
and simulate the popup handshake. Only a signed-in test deployment can show
whether the surrounding Google frames allow Chrome to request local access.
This probe has no library, pairing token or document operations.

1. Quit Ibis to free port 37478. In current Chrome on the Mac, use a throwaway
   test account and a new blank Google Doc. Open **Extensions → Apps Script**.
   Replace Code.gs with the contents of `spike/Code.js`, add an HTML file
   named `Ping` and paste `spike/Ping.html`. Save, run `onOpen`, authorize
   the test script, reload the Doc and choose **Ibis → Ping**.
2. Copy the entire HTTPS origin shown in the sidebar. From the repository
   root run `node plugins/google-docs/spike/ping.mjs https://HOST.googleusercontent.com`
   with that exact origin. Leave the process running. If Chrome reports an
   opaque origin, record it and stop. Never allow `null` or a wildcard.
3. Open Chrome DevTools Console and Network, click **/ping** in the sidebar
   and allow Local Network Access if prompted. Record Chrome version, OS,
   prompt or no prompt, status and body (success is `200 pong`), and any
   permissions-policy, CSP, mixed-content or CORS diagnostic.
4. If direct access fails, put the same exact sidebar origin in the
   `sidebar` constant in a temporary copy of `spike/gdocs-ping.js`. Have the
   site maintainer temporarily serve it and `spike/gdocs-ping.html` at the
   root of `https://ibiscite.org` under their existing filenames. The
   default site policy blocks the request. For this temporary deployment,
   add this path rule to `website/_headers` and check the HTML response
   in DevTools for a single Content-Security-Policy header.

   ```text
   /gdocs-ping.html
     ! Content-Security-Policy
     Content-Security-Policy: default-src 'none'; script-src 'self'; connect-src http://127.0.0.1:37478; frame-ancestors 'none'; base-uri 'none'
   ```

   Leave all other paths unchanged. Click **ibiscite.org ↗** in the sidebar,
   allow the popup and click **/ping** in the popup. Allow local access if
   prompted. Record whether the button enabled, the popup's result and
   whether `200 pong` also appeared in the sidebar. Check both consoles. A disabled button or
   missing reply means the opener handshake failed.
5. Repeat on Windows and Ubuntu, pinning the origin shown on each machine.
   Stop Node with Ctrl+C and remove the temporary files and path rule. If both routes
   fail, report the results before considering OAuth.

## Install

This is a test deployment. The sidebar uses the direct route pending the
Chrome check above. There is no Marketplace listing. Use a throwaway account,
a blank test document and an invented library. Keep clasp's account files
and deployment IDs outside the checkout.

1. From the repository root, build the CLI, then build and test the sidebar.
   In PowerShell, with the dependencies already cached, run

   ```powershell
   $env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
   $env:IBIS_TEST_PROFILE = '1'
   $env:IBIS_CONFIG_DIR = Join-Path $env:CARGO_TARGET_DIR 'gdocs-test-config'
   cargo build --locked --offline -p ibis
   $env:IBIS = Join-Path $env:CARGO_TARGET_DIR 'debug/ibis.exe'
   node plugins/google-docs/build.mjs
   node --test plugins/google-docs/gdocs.test.mjs plugins/google-docs/connection.test.mjs
   ```

   The connection tests need port 37478 free. Quit the spike first. They
   run the packaged sidebar with an in-memory document, simulated native
   approval and a real local CLI, then check the standalone ping server.
   Both suites use temporary Ibis profiles and invented references.
   Other systems use `target/debug/ibis`. The build takes an optional
   language tag (default `en-US`) and output directory. It writes just
   `Code.js`, `sidebar.html` and `appsscript.json` to `target/google-docs/`.
   The browser code includes the shared citation client, picker session
   and engine catalogue. No external JavaScript host is needed.

2. Only for live testing, create a standalone Apps Script project with a
   **Google Docs Editor add-on** test deployment. Copy those three built
   files into the project (Code.gs, sidebar.html and the manifest), or use
   `clasp push` from a separate test project containing just the built files.
   Enable the Advanced Docs v1 service and the Docs API in the test project.
   The manifest requests the documents scope for batch updates and the
   container UI scope. Choose the invented Doc, authorize the two scopes, open the Doc and choose **Extensions → Ibis → Ibis**. Inspect
   the sidebar frame's `self.origin` in DevTools. It may differ from the
   bound spike script.
3. Launch the test Ibis build with `IBIS_GOOGLE_DOCS_ORIGIN` set to that
   exact HTTPS origin and a clean `IBIS_CONFIG_DIR`. Choose the invented
   library in that profile. The native app runs `ibis gdocs serve` with
   a private input pipe. Without a pinned origin the app leaves the
   listener off. Click **Connect to Ibis**, check the origin in Ibis and
   click **Allow**. Cancel or a 60-second timeout grants nothing.
4. In Chrome on Mac, Windows and Ubuntu, check **Connections → Add to
   Google Docs** in Settings and confirm the pairing notice on each system.
   Deny once, then allow. Quit Ibis, reload the document and start Ibis: the
   sidebar should connect without asking. A second document should too.
   Disconnect in Settings: both sidebars should show Connect. Pair again.
   Accept an IME candidate with Enter and check that nothing was inserted.
   Try the four Enter keys from the search and from the details: Enter
   inserts, Shift+Enter adds and goes on, Command or Ctrl+Enter opens the
   PDF on this computer, Option or Alt+Enter shows the citation's details.
   Insert two references, edit a page, insert a bibliography at a paragraph
   boundary, refresh, then change from APA to Chicago author-date. After
   each change, undo once and refresh to check that both the visible text
   and the stored citation agree. Redo or repeat the change before continuing.
   Hand-edit a citation. Refresh, choose Keep, then Restore. Check the
   other citation stays in place and the edit survives until Restore.
   Close and reopen the Doc. Try **File → Make a copy** and copy-paste into
   another Doc. Refresh both and capture the sidebar on each OS. These
   checks are **not run**.

## Word handoff

Use an invented manuscript and keep the original Word file open and unchanged.
This exchanges citation fields and preferences. It does not merge prose edits.

1. With the original active, run `node plugins/word/mac.mjs read > word.json`
   in a shell that writes UTF-8. On Windows use `windows.mjs` in place of
   `mac.mjs` in both commands, with redirection in cmd.exe. The file contains
   embedded reference data. Keep it with the manuscript outside the checkout.
2. Open a copy of the manuscript in Google Docs. In the sidebar choose
   **Load citation data from Word** and select the JSON file. Each result
   must have one exact match in order in the active tab, with the bibliography
   on its own lines and each cited note in its own footnote. Ambiguous or
   incomplete transfers stop before writing.
3. Change a page, refresh, make a copy, reopen it and choose **Save citation
   data for Word**. With the original active run
   `node plugins/word/mac.mjs return-docs < ibis-word.json`. Check the page,
   citation order, bibliography, native Undo and another refresh. A changed
   original, reordered or added fields, or a move between text and notes
   prevents return. Try changing the original before import to check refusal.

## Document and connection

Each field carries its own code, preferences and optional Word source digest
in numbered, bounded pieces of its named range. A file copy can change the
document, tab, footnote and range IDs. Missing or split pieces stop a write.
Test **File → Make a copy** separately from pasting text, which can drop
named ranges. A copy with no ranges needs an explicit handoff.

The sidebar uses Apps Script to locate the caret and the Advanced Docs service
to read the active tab and apply revision-checked batches. Text, formatting and
range metadata change in one batch. Only the creation of new footnotes needs
a preceding batch to obtain IDs. A failed fill can remove blank marks only
at the untouched staging revision. Check Undo after insertion and conversion
in both directions, including whether a second Undo is needed for those marks.
Check an unrelated note, a stale caret, concurrent typing and manual edits.
Tables and mixed-content notes are outside the editable surface.

In the iframe check the native controls in light and dark modes and at 200%.
Compose Japanese text, choose candidates with arrows and commit with Return.
Escape during composition must leave the picker alone. Check focus after
pairing, removing an item, saving a locator, disconnect and re-pairing.

The server binds only `http://127.0.0.1:37478`. Every request needs the
literal Host and pinned Origin. A JSON POST to `/pair` sends a unique
notice to the native app. Only an affirmative reply matching that notice
on the app pipe issues a bearer token. The browser keeps it in the sidebar's
own storage, and Ibis keeps only its hash and origin in this computer's
settings. The connection outlives both, until Disconnect in the sidebar or in
Settings, or a new approval. A denial or timeout changes nothing. POST `/rpc`
checks that token and exposes only Disconnect, styles, field review,
shared placement, Google Docs fields and the sidebar's picker turns. Opening
a paper opens its PDF on this computer's screen and tells the sidebar only
whether that worked. The picker opens the app's chosen library without
a native target. It always returns editable citations, even with editable
Word citations off, and cannot append to a project file. The shared session
acknowledges a grant, writes once and reports the outcome before reloading
the sidebar. Headers are limited to 8 KiB and JSON to 1 MiB. The Apps Script
server never fetches localhost.
The popup is a ping probe only.

## Publish

After the live checks, pin the verified deployment origin, replace the
Settings install-guide link with the reviewed Marketplace listing, and
have the maintainer submit the Editor add-on for Google's review.
No publishing or OAuth setup is part of this test.

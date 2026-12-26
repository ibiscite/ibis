# Ibis — what the core should decide once

> Written on 24 December by reading the code. Some of the faults named here have been repaired since; check the app before starting one.

I read the joined tree at `cc8c74dd1`, AGENTS.md, the guide, the relevant patterns and the four earlier papers. No changes, builds or tests. The faults below are findings from reading code. Line savings are estimates of the handwritten logic that could go, before adding its replacement.

**My conclusion is that Ibis needs to own what the person agreed to, and how long that agreement lasts.** It already owns much of what the person sees. The missing part is carrying that knowledge through a click, a delay, a changed library and the eventual write.

Paths below use `E` for `crates/ibis-engine/src`, `C` for `crates/ibis-core/src/contract`, `D` for `crates/ibis-cli/src`, `M` for `native/macos/Sources/IbisNative`, `W` for `native/windows/IbisPicker`, `L` for `native/linux/src` and `P` for `plugins`.

## In order of worth

### 1. A write must check everything it can destroy
**Saw.** `E/home/library/changes.rs:94–155,264–313` checks record history, collections and source links. `E/library/store.rs:438–441` deletes highlights and their anchors automatically when a record goes. Those aren't in the check. An intervening note edit can still be lost.
`E/preview/marks.rs:106–118` already checks the old note inside a write transaction. `E/home/library/intake.rs:166–176` separately builds a revision including attachments.
**Rule.** Storage issues `Reviewed<T> { id, revision }`, with the revision covering the dependencies of the particular operation. `delete(reviewed)` checks the complete set again inside the same SQLite write transaction. Returns `Applied` or `Changed { review }`.
Put knowledge of the children beside the code that deletes them. Make the unchecked deletion private. A caller then cannot accidentally omit a child from the check. Use the same facility for Undo guards.
**Goes.** About 60–90 lines of separate revision assembly and checking in the files above. Native keeps the comparison and confirmation UI.
**First, before testers, S.** Include highlights, anchors and affected attachments in the permanent-delete guard. Test editing a note between showing Trash and confirming deletion. Generalise after testers, M.

### 2. Online work gets only the rows the person chose
**Saw.** All three apps send picks correctly (`M/Home/IntakeReview.swift:49–66`, `W/IbisWindow.IntakeReview.cs:168–176`, `L/ibis_window/intake_review.rs:189–210`). The fault is below them.
`E/home/library/changes.rs:214–222` enables online reading of the original inputs. `intake.rs:260,386–392,501–506,663–707` can look them up before `860–880` reapplies the choices. Even `named` can use the network (`E/online/lookup_input.rs:97–119`).
**Rule.** `approve(review_id, row_ids) -> LookupBatch`. Each reviewed row retains its exact local lookup inputs and their revisions. The network worker accepts only `LookupBatch`. It has no access to the original folder, pasted list or unchecked candidates.
An unticked row cannot reach the worker. A changed input needs a new review. A row's identity here is its place in that review, independent of the same-paper design.
**Goes.** Roughly 35–60 lines of rereading and reconstructing decisions in `intake.rs:860–880,920–926` and the lookup branch in `changes.rs`. Native keeps the checkboxes.
**First, before testers, S/M.** Build the lookup batch from the retained proposal. Test the actual outgoing requests for one checked row, none checked, a changed PDF and two similar rows.

### 3. The Library owns one list, its highlight and its selection
**Saw.** Select All itself is now good in `E/home/library.rs:582–599,643–656`. The engine returns every chosen row and its revision together. Windows installs them and protects a newer click (`W/IbisWindow.Browse.cs:32–71`).
Mac takes the selection and returns **without installing those rows** (`M/Home/HomeStore.swift:534–538`). GNOME compares the query before accepting the answer, but ordinary selection changes update `chosen` separately (`L/ibis_window/library.rs:197–219,248–265`). I infer that a newer selection can still lose there.
**Rule.** `browse(view, input_no, Filter | Sort | More | Select(ids) | All | Refresh) -> LibraryView { through, rows, focus, selected, commands }`. The engine retains the exact displayed revisions. A change of filter clears selection. Refresh preserves surviving IDs and requires review before acting on changed ones.
Use a view revision for pagination. Never append a page from a different reading. A destructive command takes a selection handle issued with that view. It cannot name invisible rows or silently acquire their newer revisions.
**Goes.** About 200–300 lines from `M/Home/HomeStore.swift:433–557`, `W/IbisWindow.Browse.cs:26–155`, `L/ibis_window/library.rs:134–265,1052–1067`. Keep native range gestures, scrolling and accessibility.
**First, before testers, S.** Install the full Select All answer on Mac and invalidate outstanding reads on every selection change on all three. The retained Library view is L, after testers.

### 4. Undo belongs to the completed change
**Saw.** GNOME still takes the receipt before asking (`L/ibis_window.rs:1310–1335`). Mac and Windows retain it on refusal (`M/Home/HomeStore.swift:773–795`, `W/IbisWindow.cs:361–390`). Reader Undo now clears after success (`E/preview/shell.rs:1246–1249`). Local Library Undo checks and removes its batch in one transaction (`E/home/library/changes.rs:527–530,596–631`).
**Rule.** `undo(receipt_id) -> Undone | Refused { receipt, reason } | Superseded | Unconfirmed`. The engine owns the receipt and supplies the current Undo action after every answer. Only a committed reversal consumes it. An uncertain write must be reconciled before another attempt.
Reuse this for manuscript edits, bibliography changes and Reader marks. The app cannot lose Undo by removing a button early or undo a newer change by mistake.
**Goes.** About 65–100 lines in the three receipt handlers above, plus separate clearing rules such as `M/Home/HomeStore.swift:1030,1087,1163`. Native keeps the button, dismissal and system document Undo groups.
**First, before testers, S.** Keep GNOME's receipt until an explicit success. After testers, M, give `E/home/offers.rs:189–236` ownership of the outstanding receipt.

### 5. A window's lifetime must travel with its work
**Saw.** Drop routing is shared (`E/system_actions.rs:72–106`). Its lifetime isn't. Mac checks whether the picker is open, Windows checks visibility, GNOME checks `!closed` (`M/App/IbisApplication.swift:533–541`, `W/PickerWindow.Setup.cs:665–695`, `L/main.rs:5880–5905`).
GNOME Escape hides the picker without closing it and already increments `presentation` (`L/main.rs:3324–3355`). Even a visibility check fails if someone closes and reopens before the answer arrives.
**Rule.** `start(owner: ViewId, generation, work) -> JobId`. Closing or replacing the view retires its generation. The shared client accepts a completion or executes its effect only for a live generation. Retiring a read discards it. A committed write still reports its outcome.
Use `E/preview/jobs.rs:126–139` as the model. Extend the existing event protocol with this ownership where missing. `E/events.rs:46–59` already distinguishes superseded views from receipts. `E/home/mod.rs:342–359` already knows cancellation can arrive after saving.
**Goes.** Eventually about 120–220 lines of lifetime checks, job waiting and resubscription across the drop handlers, `W/PickerEngine.cs:328–371`, `L/ibis_window.rs:945–985`, `M/Home/HomeStore.swift:980–1004`. Keep native lifetime signals and progress drawing.
**First, before testers, S.** Capture the presentation number at the drop, including before Windows reads its files. Test Escape, reopen, old answer. Shared client machinery is L, after testers.

### 6. One checked way to publish a changed file
**Saw.** `E/write/store.rs:84–119` locks the proposal store, stages and backs up. `E/write/bib.rs:45–53` checks path and bytes. `E/service/bibfile.rs:511–556` has another writer. Its unsupported-create fallback at 523–527 replaces the destination. `E/kept.rs:253–268` has another confirmation and backup.
`crates/ibis-os/src/atomic_file.rs:76–96` makes the final rename short. An outside program can still write between the last read and rename.
**Rule.** `publish(destination, Expected::Absent | Exact { identity, digest }, staged, backup_policy) -> Saved { receipt } | Changed | Unsupported`. All cooperating Ibis writers lock the same resolved destination, check under that lock and use one publication implementation.
This prevents Ibis writers racing each other and accidental replacement on create. A portable rename cannot guarantee exclusion of an uncooperative outside editor. Preserve recoverable bytes and fail closed where the required guarantee is unavailable.
**Goes.** About 50–90 lines of duplicate staging, checking and failure cleanup above. Native keeps file dialogs and OS access grants. The engine retains format-specific validation.
**First, before testers, S.** Remove the fallback to replacement. After testers, M/L, bring the kept bibliography and proposal writers together. Apply the same explicit snapshot requirement to Reader Open, which currently returns a path at `E/preview/shell.rs:1638–1643`, where Share checks the snapshot.

### 7. One decision for a key, including when an earlier input is unfinished
**Saw.** The engine already owns picker highlight recovery (`E/picker/session.rs:1348–1382`), Add eligibility (`2466–2471`), Return (`session/enter.rs:115–208`) and Escape order (`session/surface.rs:6–9`).
Mac waits for a queued Add, Windows asks for another screen, GNOME consults the last drawn draft (`M/Picker/PickerStore.swift:1542–1585`, `W/PickerWindow.Commands.cs:518–583`, `L/main.rs:3358–3408`). Word and Docs still send `seen` instead of the displayed revision (`P/word/taskpane.mjs:955–960`, `P/google-docs/sidebar.mjs:199–204`).
**Rule.** After the native control passes a key, send `Key { key, surface, shown, through, live_query } -> Handled(intent) | Close(surface) | Pass`. Resolve it in order with preceding inputs. One press gets one answer. Escape following Add sees the resulting draft.
**Goes.** About 110–180 lines of dispatch and waiting above and in `P/word/session.mjs:16–24`. Keep IME, focused controls, platform shortcuts and actual dismissal native.
**First, after testers, M.** Give Escape an engine intent and send `shown` from the panes. Keep the existing delivery fence. `D/daemon/picker.rs:398–412` still expects the next shell frame to be the acknowledgement.

### 8. Extend finding offers to Library commands and their consequences
**Saw.** `C/home.rs:958–1009` and `E/home/offers.rs:73–102,159–210` already let the engine remember what a finding action means. Library commands still reconstruct their own requests. Mac merges immediately, Windows and GNOME confirm (`M/Home/HomeLibraryBrowser.swift:214–222`, `W/IbisWindow.Browse.cs:378–382`, `L/ibis_window/library.rs:918–952`).
GNOME's header Share always chooses the draft (`L/ibis_window.rs:375–382`). Mac chooses the current section (`M/Home/HomeStore.swift:261–272`). An empty draft can even load a saved draft (`E/home/pack_scope.rs:49–64`).
**Rule.** `actions(view, selection) -> [Offer]`. `invoke(offer) -> Confirm(review) | ChooseDestination | Job`. Completion returns the new selection, reports and available actions. A confirmation names an exact proposal. No generic `confirmed: true` authorises a newly assembled change.
**Goes.** About 180–300 lines of eligibility, request construction and follow-up in those files, `W/IbisWindow.Browse.cs:289–383`, `M/Home/HomeStore.swift:1008–1093` and `L/ibis_window.rs:988–1135`. Keep native menus and sheets.
**First, before testers, S.** Correct the GNOME Share source and Mac Merge confirmation. After testers, L, make those two actions the first Library offers.

## What survives from the earlier papers

- **Layers 1–3, 6.** Narrow `PickerEffect`, Word placement, conditional Add and the test profile landed (`C/picker.rs:1069`, `E/service/document/placement.rs:186`, `E/picker/session.rs:2466`, `scripts/native_check.py:47–49`). Keep Word's live recheck and host Undo. The old Tab example is dated.
- **Layers 4–5.** Welcome now declares three steps (`E/settings/declaration.rs:1754–1791`). Practice gates remain native. Zotero Web is declared at 768–772. Windows Obsidian remains bespoke (`W/ObsidianVaults.cs:13–63`). The old blanket Settings rewrite is unwarranted.
- **Layers 7–8 and deep causes.** Opening, change push and pending-preview push landed (`C/events.rs:20–97`, `D/daemon/picker.rs:326–342`). Home still requests another reading (`E/picker/connection.rs:1916`). Handwritten queues remain (`M/Picker/PickerStore.swift:1235–1330`, `W/PickerWindow.xaml.cs:891–945`, `L/main.rs:3714–3963`, `P/word/session.mjs:184–212`). Don't move the whole queue yet.
- **Deep causes 2–5.** Command declarations landed (`C/picker_commands.rs:69,117`). Word aliases remain (`E/picker/words.rs:11–21`). The batch, growth and redesign figures are historical. They don't establish today's largest cost. The failed Welcome trial is sufficient reason to defer general page blocks.
- **Shared rules 1–2, 5–6, 10.** Finding offers, update states, drop routing, Cite Through and printed-page resolution landed (`E/preview/shell.rs:171–192,1344–1367,1679–1687`). Find now jumps on all three (`M/Preview/PreviewWindow.swift:971`, `W/PreviewWindow.Actions.cs:351`, `L/preview_window.rs:1995–2047`). Reader navigation policy remains split.
- **Shared rules 3–4, 7–9, 12.** Library, sharing, AI attention, tray eligibility, recents and Welcome gates remain partly separate. Mac prompts immediately, Windows and GNOME update the tray (`M/Settings/AiAdditions.swift:24–28`, `W/PickerWindow.Editors.cs:22–25`, `L/main.rs:854`). Windows' missing default style has no present effect because `E/home/mod.rs:44` supplies an empty default. Its session-library observation remains conditional.
- **Shared rule 11.** Still true. Word combines warnings, Docs returns early, Writer ignores kept edits (`P/word/taskpane.mjs:675–684`, `P/google-docs/sidebar.mjs:185–192`, `P/libreoffice/extension/python/ibis.py:119–124`). Later, have the engine turn the actual write receipt into ordered notices. Writer now suppresses raw UNO messages (`pythonpath/ibis_session.py:108–110`). Its extension description remains English.
- **Earlier leftovers.** The listed contract fields largely remain without direct use in the named shells. Windows does use `AccessibleName` (`PickerWindow.Commands.cs:162`). Restore review and replacement preview remain test-only (`E/sync/folder.rs:290–299`, `E/library/merge.rs:917`). The old copy APIs and Zotero handoff queue are gone. Welcome's Zotero Web offer remains a product choice.

## What should stay outside the core

Keep native drawing, focus, text composition, accessibility, gesture interpretation, file permissions, actual clipboard and document writes, and the final live destination check. Obsidian's check of the active note, cursor and text immediately before its editor transaction is particularly good (`P/obsidian/main.js:2051–2066,2712–2722`). Its citation scanning already uses the engine at 1990–1993. Its chip selection rules at 2331–2374 could eventually use the shared draft logic.

**I trust item 7 least.** A synchronous native key decision and an asynchronous engine answer have different timing requirements. A shared local decision function may be worthwhile. A round trip for every key could make the picker worse.

**For testers, I would take the small fixes in 1–6 and 8.** The first larger investment afterwards would be the retained Library view. It removes the most dangerous remaining freedom the apps have — deciding which records a command means after the person has already chosen them.
# A citation lives in a document (settled with Astra, 2026-12-24)

> Written on 24 December by reading the code. Some of the faults named here have been repaired since; check the app before starting one.

Four critics: a student on their first essay, a thesis writer who cites forty times a day, a designer who deletes half, and a maintainer. **Checked** means I read the code myself. Nobody tried this in real Word.

## The wrong idea

**Ibis treats a citation as something it sends and forgets. It should be something that lives in a document.** All four said this, each in their own words.

So the document's own facts (its style, its citations, its reference list) are replaced by app settings and guesses, and everything after Return is built again for each app, or missing.

## Faults that show it

1. **In Word, the picker can preview one style and insert another.** Once a document has a style, Word keeps it and ignores the picker's. You see (Vale, 2024) and get [12]. The design page promises the opposite. *Checked: `word/document.rs`, where the picked style is dropped when the document has one.*
2. **A document with Zotero citations is refused, and the advice damages it.** The real reason ("let Ibis update this document") becomes "refused", and the person is told to paste fixed text instead. That puts dead text among live citations. *Checked: `word.rs` `app_outcome`, `picker-word-insert-failed`.*
3. **You can't fix a citation where you made it.** With the cursor in a citation, the picker doesn't see it. Changing a page needs the Word pane, which edits only the page or the reference, not "see" or a second source. *Checked in part: Change Last Citation passes no text to compare on either system, so the replacement it promises can't happen.*
4. **You can't cite inside a footnote in Word on the Mac.** *Checked: `word/desktop.rs` accepts only the main text.*
5. **The reference list outside Word is per app, and forgotten when Ibis quits.** Two essays in Chrome share one list, and yesterday's sources are missing from it. *Read by one critic.*
6. **"Add to Google Docs" opens a page for developers.** *Read by one critic.*

## What it should become

Four ideas, shared by the picker, the Word pane, Writer, Google Docs, Obsidian, the command line and AI apps:

| Idea | Meaning |
|---|---|
| Citation | References, each with page, words before and after, and form |
| Place | An open document and a spot in it, or "an app Ibis can't see into" |
| Change | Insert, update, remove, change style, add or refresh the reference list |
| Receipt | Done, sent but not proven, copied and why, or refused and why, with Undo where it is real |

1. **In Word and Writer the document owns the style.** The Format button says "This document: APA". Changing it changes the whole document, after saying how many citations.
2. **One shortcut.** On a citation, the picker opens with it loaded and Return says Update Citation. Anywhere else, it inserts.
3. **Zotero's citations are left alone.** If the document's numbering needs them, Ibis asks once per document, in the picker. It never suggests fixed text in a document with live citations.
4. **Most people meet three owners of the format, not eight:** the document, then what was last used in this app or site, then your usual one. Choosing a format remembers it, with Undo. Use Once, Pin, Make Default and "Why this format?" stay for the people who use them, behind one "More" in the format list, and all read one ordered list of rules in the core.
5. **One reference list per open document,** kept across restarts, with the same name everywhere. After the first citation in a document without one, offer it.
6. **Apps only draw and paste.** The core performs the change at the place.

## Where they disagreed

| Question | Decision | Why |
|---|---|---|
| Delete Use Once, Pin, Make Default and "Why this format?" | **the maintainer’s choice, so not built.** Keep them, out of the way | They chose to keep features and build them better |
| Delete Projects (about 2,700 lines) | No. It is the maintainer’s choice, and not asked now | It overlaps with "Place", so look again after the testers |
| Hide the Google Docs button | **the maintainer’s choice, so not built.** Until then, the button should say what happens next | It opens a page for developers today |
| Drop the six row-detail switches | Later, with Settings (section 6) | Not what stops anyone |
| Move Obsidian to the picker's own session | Yes, after the four ideas exist | It has the best editing today and should not lose it |
| Is every insert too slow? | Measure first | It reads the document three times, but nobody has timed it |

## Order, settled with Astra

| Step | What | When |
|---|---|---|
| 1 Stop the harm | Word gives the real reason, the draft stays, nothing suggests fixed text. Word says when other citations were skipped. Writer remembers the document the shortcut was pressed in | Testers, first |
| Small part of 4 | The document interface learns to look at the selection and to make a checked change | Testers |
| 2 Preview what lands | Read the document's style when the picker opens in Word and Writer | Testers |
| 3 Edit under the cursor | Return says Update Citation when the cursor is in one | Testers, in Word and Writer |
| 6 Reference list | For the open document only, kept across restarts | Testers |
| 7 Footnotes | Cite inside one, or refuse clearly | Testers |
| 5 Fewer owners of the format | A one-off choice shouldn't change the next essay | After the testers |

**Changed by Astra's answer:**

- **No new "Place" layer.** It stays a design idea. The document interface that exists gets two more abilities.
- **No reference list per website.** One site holds hundreds of documents.
- **Updating a Zotero document waits** for a real round trip in Word: Zotero, Ibis, Zotero, Ibis. Until it passes, the offer works on a copy.
- **Two faults added:** Word says "inserted" while other citations were skipped, and Writer can cite into another document after a window switch.
- **Reading the document three times is right:** the last read protects it.

The full answer follows below.

## Must survive

Return does what its button says. Never pasting twice. Never replacing text nobody saw. "Sent" when it isn't proven. Every copy says why. Zotero's own field format, with the reference inside the document. "vale 417" as typed. Drafts kept after clicking away. Practice that touches nothing.


## The second opinion

### In short

| Question | Astra | My view |
|---|---|---|
| Should the document own the citation? | Yes. Much of it exists, but the picker doesn't use it. | Agree |
| Is "Place" the right shared idea? | As an idea, yes. In code, extend the document interface we have with "look at the selection" and "make a checked change". | Agree. A new layer would be a second one. |
| Can Word answer fast enough at opening? | Possible, speed unknown. Search works at once, the main button waits. | Measure it before building. Never guess between Insert and Update. |
| Reads everything three times? | True, but only fields and settings, not the text. The last read is what protects the document. | Keep it |
| Fault 5, the forgotten reference list | True for the picker's list, not for Writer or Google Docs | Agree |
| Fault 6, Google Docs opens a developer page | True | Checked |
| Order | 1, the small part of 4, 2, 3, 6. Footnotes run beside it. 5 after the testers. | Agree |

### What a person can lose, worst first

| What | How, today | What closes it |
|---|---|---|
| Citations that stay wrong unnoticed | Word reports "inserted" while other citations were skipped. The core counts them, the apps throw the count away. **Checked** | Say "Inserted. 3 citations still need attention." |
| A citation in the wrong document | Writer picks the document when the request arrives, and falls back to the only one open. **Checked** | Remember the document at the shortcut |
| Live citations beside dead text | The fixed-text advice after a refusal. **Checked** | Step 1 |
| A Zotero document's own citations | Nobody has tried a real trip from Zotero to Ibis and back | The trip comes before the offer |
| A quotation without its citation | The Word pane types the quotation first and cleans up on some failures. **Checked** | One change for both |
| A hand-edited reference list | The first refresh can replace it. Read by Astra. | Compare first |

### Step 1, changed after this

1. **Now:** Word says the real reason, the draft stays, and nothing suggests fixed text.
2. **Then the real trip:** Zotero, Ibis, Zotero, Ibis, in one invented Word document with notes, a hand edit and a changed reference list.
3. **Only when it passes:** the offer "Let Ibis update the citations in this document?", with the counts, what may change, and Cancel. Until then, the offer works on a copy.

I agree with Astra here, against the page. Marking a citation as Ibis's own is easy. Nobody has seen what Zotero then does with it.

### For the tester version

| Step | When |
|---|---|
| 1 Stop the harm | Tester, first |
| Small part of 4: read style and citation at the cursor | Tester |
| 2 Preview what lands | Tester |
| 3 Edit under the cursor | Tester in Word and Writer |
| 6 Reference list | Tester for the open document only. Drop one list per website: a browser site holds hundreds of documents. |
| 7 Footnotes | Tester: the rebuild, and a clear refusal where it can't cite |
| 5 Fewer owners of the format | After the testers. A one-off choice shouldn't change the next essay. |

Not important now: the eight owners as a count, the six row switches, the size of Projects, Obsidian's own session. "Change Last Citation" can't change one: call it "Reuse Last Citation".

**Google Docs:** Astra would keep the button, call it "Set Up Google Docs Test", and give testers a version that works. That needs a published test version from an account of the maintainer, so it is their choice.

Astra's full answer follows. C means read in the code, O means opinion. Nobody ran Word or Zotero for it.

---

**Opinion — Verdict 1.** The document should own the citation. That is the right idea for Ibis.
**Code — 2.** Much of that idea already exists. The picker fails to use it consistently.
**Opinion — 3.** The biggest danger is a document that looks finished but contains wrong, missing or disconnected citations.
**Opinion — 4.** Ship the tester with trustworthy insertion, correction and refresh. Defer the grand unification.
**Opinion — 5.** I would make a successful round trip through real Zotero a condition of offering to update Zotero documents.

I read the repository without changing, building or running Ibis. **C** means evidence in the code. **O** means my judgment, including likelihood estimates. Nothing here establishes real Word or Zotero behaviour.

For brevity, `fields.rs` is in `crates/ibis-engine/src/service/document/`, `picker/` is in `crates/ibis-engine/src/`, and `word/` is in `crates/ibis-cli/src/`.

### 1. Answers to Astra

**1. Can Word tell us quickly enough?**

- **C** Both platforms can read preferences and fields. The Mac launches AppleScript and enumerates fields, notes and properties. Windows starts PowerShell and uses COM. Neither desktop path provides the proposed combined opening query. `word/desktop.rs:70,203–233,522–571,833–863`, `word/windows.ps1:15–46,318–319`.
- **C** The Word pane already identifies a citation at the cursor and can open its editor. `plugins/word/office.mjs:155–162,667–670`, `plugins/word/taskpane.mjs:1365`. Writer also finds the selected citation. `plugins/libreoffice/extension/python/pythonpath/ibis_writer.py:163–172`.
- **O** Feasible, speed unknown. Fetch preferences and the enclosing field directly, asynchronously. Measure cold and warm opening on a thesis with hundreds of citations and notes.
- **O** Show **Checking document…** on Format and **Checking insertion point…** on the disabled main button. Allow immediate searching. Never queue Return while deciding between Insert and Update. On failure offer **Try Again** and keep the draft.

**2. Is Place right?**

- **C** `Document` already reads, places, writes, removes, converts and groups Undo. Its snapshot comparison deliberately excludes position. It belongs to the CLI. `word/document.rs:55–74,230–255`. JavaScript has separate orchestration. `plugins/word/client.mjs:396–549`.
- **O** Keep Place as a design idea. Extend the document interface with **inspect selection** and **apply a checked change**. Carry the document, window, story, revision and intended range. An unknown application offers delivery only. It cannot promise editing or a complete bibliography.
- **O** Share planning, validation and outcomes in Rust. The host must still own selection, transactions, actual writes and verification. “Apps only draw and paste” goes too far.

**3. Which claims hold?**

- **C** Fault 5 holds for the ordinary picker's temporary list. Its key is the application and current run. Saved recents are separate. `picker/reference_list.rs:8–28,75–92`, `picker/connection.rs:504–514,2021–2025`.
- **C** It fails as a general statement about life outside Word. Writer reads document fields. Docs stores Ibis ranges and preferences in the active document tab. `crates/ibis-cli/src/libreoffice.rs:268–305`, `plugins/google-docs/Code.js:46–53,69–116`.
- **C** Fault 6 holds. The button opens GitHub installation instructions requiring a build, test deployment and pinned origin. There is no Marketplace listing. `integrations/destinations/google-docs.rs:39–46` in the engine, `plugins/google-docs/README.md:46–88`.
- **C** Three reads holds for an ordinary successful desktop Word/Writer insert. Initial snapshot, after placeholder, before write. These are field/preference scans, not three reads of all prose. `word/document.rs:336,453,489`. Docs caches its initial read. `plugins/google-docs/gdocs.mjs:16–27`.
- **O** Three reads is a measurement lead. Removing the last check without equivalent protection would be a regression.

**4. What must be true for Zotero?** **O** Consent must cover a known, reversible change to a specific unchanged document. The full conditions are in section 4.

### 2. What a person can lose

**O** Likelihood is conditional on encountering the stated situation. There are no usage measurements. The final column gives the safety rule I would require even with the proposal.

| At risk | Today — C | Likelihood today → proposed — O | What prevents the loss — O |
|---|---|---|---|
| Citations | Writer can fall back to ordinary paste if the bridge never claims the request. Word can write plain text when editable fields are off. `libreoffice.rs:595–627` in the engine, `plugins/word/taskpane.mjs:975–982` | Material → still material if fallback survives | A requested live insert either creates a verified field or stops. Never silently downgrade. |
| Citation order and numbering | The desktop insert ignores the chosen style when preferences exist. Delayed updates can leave earlier fields unchanged. `word/document.rs:344`, `fields.rs:610–624` | High in mismatched documents → lower, still possible | Preview in actual document order. Require a complete refresh before reporting the document current. |
| Page numbers | Live fields preserve locators and refuse unprinted ones. A revision removes the previous locator before applying its replacement. `fields.rs:593–600,896–901,1007–1011` | Low today → material with incomplete editing | Distinguish unchanged, explicitly cleared and replaced. Block an update that drops an existing page without showing it. |
| Words before and after | Individual revisions preserve affixes. Whole-citation replacement rebuilds the item array. `fields.rs:853–869,891–903`. Picker transport flattens rich text. `service/prepared.rs:108–129` | Low → higher if the new editor reconstructs fields | Edit individual occurrences against their original data. Preserve unsupported properties and surrounding prose verbatim. |
| Notes | Windows copies fields and deletes originals in separate operations. A note containing only punctuation beyond the citations can be deleted. `word/windows.ps1:264–271,294–312` | Uncommon, severe → lower with the rebuild | Verify every destination before deletion. Preserve authored note content. Recover interrupted moves without repeating them. |
| Reference list | Temporary lists mix papers, omit missing records and have limits. A first refresh can rewrite a manually edited bibliography lacking an Ibis text fingerprint. `picker/reference_list.rs:75–92`, `recents.rs:213–229`, `fields.rs:702–716,796–814` | High for temporary lists → high if keyed by site | Derive membership from live fields or explicit project files. Show a comparison before replacing an unrecognised list. |
| Zotero live fields | Ordinary adoption retains field envelopes and marks citations managed. Explicit Unlink removes links. Fixed-text advice creates disconnected additions. `fields.rs:395–412`, `plugins/word/client.mjs:550–552`, `locales/en-US.ftl:1634` | Low under refusal → potentially severe after adoption | Keep live fields, identifiers and embedded data. Separate Unlink completely. Require tested recovery and Zotero reopening. |
| Clipboard | Restoration is Mac-only in this path and conditional. Private or unreadable contents may be lost. A slow app can receive the earlier copy. `picker/delivery.rs:793–795`, `locales/en-US.ftl:299–300` | Common on clipboard delivery → unchanged | Use direct insertion where possible. Where preservation cannot be guaranteed, require explicit clipboard use. Never overwrite a newer copy. |
| Draft | Ten-minute retention, history-dependent disk saving, missing items silently filtered. An uncertain write clears the draft. `ibis-core/src/contract/draft.rs:6`, `picker/draft.rs:124–150`, `picker/connection.rs:1099–1108,2962–2983` | Material → unchanged without explicit work | Retain unresolved rows and details. Keep an uncertain submission separately for inspection, with automatic retry disabled. |

**C** The proposal's strongest existing safeguards deserve credit. Ibis already claims deliveries once, distinguishes uncertainty and protects recognised manual citation edits. `picker/delivery.rs:735–744,481–491`, `fields.rs:140–149,645–665`.

### 3. What belongs in the tester

| Page step | Decision — O | Reason — O |
|---|---|---|
| 1. Stop harm | Tester, first. Separate the Docs decision. | A refusal must leave the person and document recoverable. |
| 2. Preview | Tester, join with the small part of 4 needed for inspection. | The person must know the actual style and whether Return inserts or edits. |
| 3. Edit under cursor | Tester for Word and Writer. Provide an equally discoverable Docs correction path. | Correcting a page is everyday work. Preserve every source and affix during editing. |
| 4. One Citation, one Place | Split. Minimum shared document inspection and checked changes now. Broader consolidation by 1.0. | Building the editor first risks inventing its data model twice. |
| 5. Fewer format owners | 1.0. Drop automatic remembering as proposed. | A one-off export should not silently change the next essay or another project's LaTeX syntax. |
| 6. Reference list | Tester for live documents and `.bib` correctness. Defer optional saved collections. Drop site-based bibliographies. | One browser site can contain hundreds of unrelated documents. |
| 7. Footnotes | Tester for the rebuild and safe existing-note insertion, or explicit refusal. Every entry point by 1.0. | A person must be able to trust a note-style manuscript before testing it. |

**O** My order is **1 → minimum 4 → 2 → 3 → 6**, with the existing note rebuild continuing alongside them. Finish 7, 5 and the remaining consolidation after tester feedback.

**O** Keep Google Docs visible because these people are expressly invited to test it. Rename the button **Set Up Google Docs Test** and give testers a working deployment. If that cannot be supplied, label it unavailable and remove the misleading Add action. One-click installation is unnecessary for this release.

### 4. Step 1 — the Zotero boundary

**C** The draft's “left alone unless numbering needs them” is wrong. The engine checks ownership independently of style. Consent marks each qualifying citation `ibisManaged`. A newly pasted unmanaged citation can trigger another decision. `fields.rs:395–412`.

**C** The Word pane and Writer already have a refresh-based confirmation path. Desktop Word defaults to refusal. `plugins/word/client.mjs:532–539`, `crates/ibis-cli/src/libreoffice.rs:260–266`, `word/document.rs:231–233,385–394`. The desktop outcome discards the reason. `crates/ibis-cli/src/word.rs:867–876`.

**O** Before **any** write, including a quotation, space, heading, preference or placeholder, require all of the following.

1. Identify the exact writable document, window, selection and story. Read all relevant fields, notes, bibliography and preferences. A partial or unsupported read stops the operation.
2. Prepare the entire change without touching the document. Resolve existing citations from embedded records. Verify style, locale, numbering, locators, affixes, custom results, delayed updates and bibliography exceptions.
3. Show what will change, what will remain untouched and anything Ibis cannot preserve. Refuse unsafe changes. Adoption must not silently restyle, move notes, refresh from the library or unlink anything.
4. Get explicit consent for those fields and that change. Cancel keeps the draft and leaves the document untouched. Newly introduced Zotero fields need fresh consent.
5. Recheck the document and target after consent. Apply once with verified Undo or a recoverable original. Verify the result. A partial or uncertain write stops further automatic work.

**O** I would ask this, substituting real counts and the requested action.

> **Let Ibis update citations in “Thesis.docx”?**  
> This document contains 38 Zotero citations and a reference list. Ibis will update them in APA and insert your new citation. Existing wording and numbering may change. The citations will stay editable. Your Zotero library will stay unchanged.  
> **Review Changes** · **Cancel** · **Update and Insert**

**C** The engine writes Zotero-style envelopes with embedded reference data. New Ibis records receive `urn:ibis:` identities. `fields/codec.rs:85–99`, `fields.rs:1007–1020`, `library/identity.rs:13–20` in the engine.

**O** On subsequent opening, the fields should still be live. Zotero should be able to read, edit and refresh them. Its refresh may change rendering, and an embedded Ibis reference is not necessarily linked to a Zotero library item. Do not promise identical output, library linkage or preservation of Ibis's private marker.

**C** `docs/cli.md:1065–1069` claims reciprocal refresh. The adoption test checks Ibis reading its own result, including a hand edit. `fields_tests.rs:91–116`. That does not establish what real Zotero does.

**O** Require a real Zotero → Ibis → Zotero → Ibis test with mixed sources, manual edits, notes and a customized bibliography before enabling adoption on people's originals. Until then offer **Work on a Copy**.

### 5. Five further problems, worst first

1. **C** A Word insert can report success while other fields were skipped. The desktop clients discard the counts. `word/document.rs:517–526`, `WordPane.swift:105–111`, `WordPane.cs:140–145`. **O** Say **Inserted — 3 citations still need attention**, with a way to find them.
2. **C** The Word pane types a quotation before citation preflight and attempts cleanup on some failures. `plugins/word/taskpane.mjs:695–707`. **O** Treat quotation and citation as one change.
3. **C** Writer chooses the document when its command arrives, including a fallback to the only open Writer document. `plugins/libreoffice/extension/python/ibis.py:68–86,143–155`. **O** Bind the original target at shortcut time. Never redirect a citation after a window switch.
4. **C** A LaTeX bibliography append and citation delivery can fail independently. `picker/delivery.rs:745–782`, `picker/session.rs:463–474`. **O** Show both results together and offer repair of the missing `.bib` entry without inserting the citation twice.
5. **C** The Word pane can announce a successful restyle after reporting kept fields. `plugins/word/taskpane.mjs:682–689,750–755`. **O** Give the finished document a single check for stale, skipped, disconnected and unresolved citations before submission.

### 6. What can wait or go

- **O** The count of format owners, six row switches, Projects line count and Obsidian session architecture are distractions for this tester. Keep Projects because LaTeX needs an explicit project boundary.
- **O** Drop the unsolicited first-citation bibliography offer. Keep **Add Reference List** easy to find. Offer it when checking a document that lacks one.
- **C** Fault 4 understates the problem. Windows and the pane also restrict insertion locations. `word/windows.ps1:74`, `plugins/word/office.mjs:451–453`. Writer accepts existing notes. `ibis_writer.py:147–161`.
- **C** Change Last Citation restores a draft. Both native bridges pass empty replacement candidates. `picker/session.rs:579–589`, `ibis-native-ffi/src/bridge.rs:311`, `ibis-native-ffi/src/windows.rs:231`. **O** Rename it **Reuse Last Citation** now. Keep it for text editors even after document editing exists.
- **O** Drop the universal architecture as a release milestone. The tester succeeds when someone can write, correct, reopen and submit a paper without auditing every citation by hand.
# Ibis for Google Docs

A sidebar in Google Docs that cites the papers you pick in Ibis, and keeps the
citations and the bibliography up to date.

## Install

In Ibis, open **Settings › Editors › Google Docs**, choose **Turn On** and
then **Add to Google Docs**. The page that opens has the three files of the
sidebar and says where each goes: **Extensions › Apps Script** in your document.
`ibis gdocs files FOLDER` writes the same files.

The script belongs to that one document. A copy of the document has it too, so
keep an empty one as a template. **Everyone who can edit the document can also
edit its script**. Your library stays closed to a changed script: see
[What a changed script can do](#what-a-changed-script-can-do). But Google asks to
let the script see and edit your Google Docs, because Google has no narrower
permission for what it needs. The script uses only the document it is in, and a
changed one need not. So use it only in documents whose editors you trust. A
published add-on would not have this problem.

Save the project and reload the document. Choose **Ibis › Open Citation Sidebar**, then **Connect**.
Ibis asks whether to allow it. Allow it if both show the same number.

In the style list, letters and arrow keys only pick a style. Return or **Use This
Style** changes the document, Escape keeps its style, and a choice with the mouse
changes it at once.

**Cite** opens the picker of Ibis itself, in the document's style. What you pick
goes in where the cursor was when you chose **Cite**, even if you click elsewhere
meanwhile. If the text changed so that nobody can tell where that was, nothing
goes in, and **Insert the Picked Citation** puts it at the cursor. What you choose
in the sidebar is for the tab it was showing, never for another.

Browsers may keep a page in Google Docs from reaching your own computer. The
sidebar then offers **Connect in a Small Window**. Keep that window open while
you cite.

There is no Google Workspace Marketplace listing yet. See [Publish](#publish).

## What happens to your text

- Each citation is ordinary text with its data in named ranges on that text.
  A file copy keeps it.
- Google Docs drops named ranges from text that is cut and pasted. The sidebar
  remembers what the last eight documents cited, in this browser only, and
  lists text that matches a lost citation. It becomes a citation again only
  when you choose **Repair**. **Disconnect** forgets the list. After Disconnect
  in Ibis's Settings, the sidebar forgets it the next time it is opened.
- A citation you edited by hand is kept and named. **Restore** takes the edit
  back. One with a suggestion, a link or a line break in it is left as it is and
  still counted.
- When a citation's data is damaged, Ibis says which one and changes nothing
  that depends on it.
- A note you wrote keeps your words when the style changes to one in the text.
- **Unlink Citations** turns everything in the tab into plain text.

## How it works

`Code.js` runs at Google. It finds the caret with Apps Script and reads and
writes the tab with the Docs API. Each change is one batch that Google applies
whole or not at all, and only on the revision it was planned for. New footnotes
need an earlier batch for their ids. If the second one fails, the notes Google
named go again. If Google's answer was lost, an empty note may stay, and the
sidebar says so. `sidebar.mjs` runs in the browser with the shared Word client,
and asks Ibis what to write. The rules for citations are in the engine.

`ibis gdocs serve` listens on `http://127.0.0.1:37478` while Google Docs is on.
Turned on and never connected, it is off again once Ibis closes.

- Each request needs that literal Host and the Origin of an Apps Script page,
  `https://…-script.googleusercontent.com`. Each script has its own address,
  so Ibis can't know the sidebar's in advance.
- A page gets a key only when a person allows it in the app. The notice shows
  the number the sidebar shows. Three refusals in a row stop the questions for
  a minute.
- The key works only for the address that got it, and never leaves the browser:
  another program could be listening while Ibis is closed. The sidebar sends a
  random number to `/hello`. Ibis, which keeps only the key's hash, proves with
  it that it knows that hash. Both make a pass from the same numbers, and the
  requests carry the pass. It ends when Ibis closes. A new approval replaces
  the key.
- The pass opens styles, field review, placement and formatting of the records
  the document already carries. It gives no search, file, PDF, lookup, setting
  or path.
- For a new citation the sidebar can only ask Ibis to open its picker. It gets
  the citation the person picks there. The request ends when the picker closes,
  or ten seconds after the sidebar stops asking.
- **Update from Current Library** needs a yes in Ibis each time, because the
  answer tells what the library holds. The question counts the records in the
  answer and names the first five, those with new details first. A work is
  updated only if the document already describes it: by its DOI, or by its title
  together with the author and year the library has. The sidebar names the
  others. **Choose Again** under a citation gets its paper from your library anew.
- `/bridge` is the small window. It passes on what the sidebar that opened it
  asks, and names that sidebar. It holds no key.
- `/install` and `/files/` hold nothing of yours.
- Headers are limited to 8 KiB, a document's JSON to 16 MiB and the rest to
  1 MiB. Google's servers never reach your computer.

## What a changed script can do

Someone who edits a shared document can change its script, and the change runs
in your browser when you open the sidebar. Ibis can't tell: it sees only what
the page sends, and a changed script can send the same. So the script is never
trusted. It can:

- ask Ibis to open its picker, and see the citations you pick there;
- see what you agree to update from your library;
- change the document, and use the access to your Google Docs you gave Google.

It can't search your library or list it. An address alone gets it nothing, not
even after a yes: it has to describe the work by its DOI, or by title, author
and year. After a yes it gets the work's details, with abstract and keywords,
but never your notes or annotations. Ibis can't limit what Google allows the
script. **Disconnect** in Ibis's Settings ends the first two, and [your Google
account](https://myaccount.google.com/permissions) ends the last.

## Test

```sh
scripts/dev.sh check tests -E 'test(=plugins::google_docs)'
```

To rerun against the existing debug CLI, use `scripts/dev.sh check plugin google-docs`.
An optional test name pattern narrows the run, for example
`scripts/dev.sh check plugin google-docs 'a co-author'`. Rebuild after editing
the bundled sidebar or the CLI.

The tests run the real files against an in-memory document that behaves as a
real one did, and need port 37478 free. They use invented references and
profiles of their own.

## Try it in a real document

Use a test account, an invented library and a blank document.

1. Turn it on in Settings and follow the page. Check each step's wording
   against what Google shows.
2. Connect. Say no once, then yes. Note whether the browser asks for access to
   this computer, whether the direct connection works, and whether the small
   window does.
3. Cite in a paragraph, a list, a table cell and a footnote of your own, once with
   two papers in one citation. Add a page. Insert the bibliography.
4. Change APA to Chicago notes, to Nature and back. After each, use Undo in
   Google Docs once, then **Update Citations**. Text and data must agree. Note
   how many times Undo is needed when notes are made.
5. Cut a citation and paste it elsewhere. Repair it. Copy another one, and
   repair the copy.
6. Edit one by hand: refresh, **Keep**, then **Restore**. Suggest a change
   inside another and refresh.
7. Type in a second window while a style changes. Nothing typed may be lost.
8. Reload the document, close Ibis and open it again. It connects without
   asking. Then make a copy of the document and refresh there.
9. Disconnect in Settings. The sidebar must say so at the next click.
10. After a pick, Google Docs must be in front again. Close the picker without
    picking: nothing goes in. Click elsewhere while the picker is open: the
    citation goes where the cursor was. Cite with the cursor inside a citation,
    move it and choose **Insert the Picked Citation**.
11. **Update from Current Library**: say no, then yes. The question names the
    works. Then use **Choose Again** under a citation with a page.
12. Add a second tab. Choose **Unlink Citations** in the first, go to the second
    and confirm: neither changes.
13. Use the keyboard alone, and look at the sidebar in dark mode and at 200%.

## Word handoff

This exchanges citation fields and preferences. It does not merge prose.

1. With the original open in Word, run `node plugins/word/mac.mjs read > word.json`,
   or `windows.mjs` on Windows. The file holds reference data.
2. Open a copy of the manuscript in Google Docs and choose **Load citation data
   from Word**. Each citation must have one exact match, in order. A number must
   be all its footnote says, or be raised or in brackets in the text, and the
   sidebar then shows each number in its place and asks. Citations in endnotes
   are refused, because Google Docs has none. Otherwise nothing is written.
3. Choose **Save citation data for Word**, then, with the original open, run
   `node plugins/word/mac.mjs return-docs < ibis-word.json`. A changed original,
   or added or moved citations, prevents it.

## Publish

The first release brings the sidebar as an add-on from Google's store: one press for every
document, with a script that co-authors can't change. It needs an account of the maintainer's:

- A Google Cloud project with the consent screen, a published privacy policy and
  a verified domain.
- Google's check of the `documents` scope, which it calls sensitive, and its
  review of the add-on. Unlisted add-ons are reviewed too.
- The listing's name, icon, screenshots and support address, and accepting the
  Marketplace's terms.

`Code.js` then needs `createAddonMenu()` in place of `createMenu()`. The files
from `ibis gdocs files` are what gets published, and the listing's address
replaces the page that Settings opens.

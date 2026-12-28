# Copying, pasting and notices

## Copying and pasting

- **Return does what the main button says**: "Paste into Word", "Copy Citation", "Copy References" or "Send to Editor". It says where the citation goes, also when the citation can be updated there later. The engine supplies that plan and checks it again at Return. Pressed while results or the citation load, it waits and runs once. A changed search, reference, page or format, Escape or hiding Ibis cancels a waiting Return.
- **A stale reply never wins.** A cancelled copy never writes later, and a newer clipboard write is never replaced. Cancelled work is not a failure and says nothing.
- **Slow is not failed.** The engine has ten seconds to answer. Only pressing the paste keys, or sending straight into Writer or LyX, must happen within 1.5 seconds of the delivery's start, because the person may be typing elsewhere by then. A later citation is copied, and the notice says why.
- **Writer or Ibis has a citation, never both.** Both compete for one file that only one can create. If Writer doesn't take it in time, Ibis takes it back. If the answer is lost after Writer or LyX may have it, Ibis says that it can't say whether the citation went in, closes the picker and doesn't offer the same citation again.
- **A changed file blocks delivery.** If a library file changed since it was read, the clipboard and document stay as they are until the library is reloaded.
- **Ibis replaces only text the person saw.** With a long selection the main button offers Copy. A selection that changed, or was never read, stays as it is, with the reason.
- **Every press of the opening shortcut takes the window in front.** A picker left open behind another window, also of the same app, opens anew for that one with its citation, and the button and Return follow. A request from Word or another editor ends there, and what was collected for it comes along; a citation that was waiting before is an Undo away. Pressed in Ibis itself, the target stays.
- **A promise is kept or refused.** When Word or Writer is to get an editable citation, plain text never goes in instead. Writer gets five seconds, and the picker says what it waits for. If another document came to the front since Return, Writer leaves the citation alone. If Writer never takes the citation, Ibis takes it back, nothing goes in anywhere, and the picker keeps it with **Try Again**. If nobody can know, Ibis says so and sends nothing again.
- **Selected text as the search** (Mac): short text on one line, selected in the target app, opens as the search, and Return pastes over it. It lasts one opening. Long selections, password fields, apps Ibis only copies into, and failed reads open an empty search and change nothing.
- **Reuse Last Citation** (⌘E, Ctrl+E) opens the last citation again as a new draft, with its pages and options. It changes nothing in the document: Return cites it like any other. **Forget Recent Citations** clears it.
- **Zotero in front.** The same picker opens, and Return copies, because there is nowhere in Zotero to paste. ⌘/Ctrl+Return opens the paper, as everywhere.
- **One suggestion row** above the results offers a clue from what the person was just doing, and typing hides it. A highlight made in Zotero's PDF reader in the last ten minutes offers **Cite This Page**. The references selected in Zotero offer **Cite Selection**, at most 50, in Zotero's order: read through Better BibTeX when it is installed, else by the selected rows' titles, where a title counts only when exactly one reference has it. The clipboard (read only when asked), a PDF or a browser page can offer one too. A clue expires after a minute.
- **Cite the open page.** In the Ibis reader, open the picker to add the linked reference with the current printed page label when known. A public HTTPS page in a supported browser on Mac or Windows can offer a unique library match. Elsewhere, copy its link and choose **Find Reference from Clipboard** in an empty picker. For example, `https://example.org/tides.pdf#page=17` shows PDF page 17. Append `, p. ix` to the copied text to cite the printed page ix. Ibis never assumes the two page numbers agree.
- **Clipboard managers skip a paste** on the Mac and Windows: a pasted citation is marked as temporary. A copy, and a paste that turns into a copy, are ordinary copies that they record.
- **Your clipboard comes back** (Mac and Windows): **Restore the clipboard after pasting** in Settings › Citing, on by default, puts back what the person had copied a second after the paste. No signal says when the app has read the paste, so a slower app could paste the old contents; turn it off for such an app. A copy made in that second stays. Content the source app marked private is never read or put back. The Mac restores all of it or nothing. Windows brings back text with its formatting, pictures and files; an app's private formats end with its copy. There a destination that is still busy gets longer, and one that stays busy for ten seconds keeps the citation.
- **On local X11**, the same switch restores complete plain UTF-8 text up to 64 KiB. Ibis checks every advertised format before it requests text. A private marker, an unknown format, formatting, a picture or an incomplete reply rules out restoration. The previous text stays on the local display and in the picker. A second after Ctrl+V, Ibis needs a completed transfer and uninterrupted ownership of that citation. The destination must request the citation as plain UTF-8 and clear the exact property that received the reply. Ibis cannot confirm insertion. A format query alone, an ambiguous read, an incremental transfer or a reader that quits early leaves the citation available. A newer copy wins even when its text is identical. On Wayland the hidden picker cannot safely reclaim the selection, so the switch is absent and the citation stays available.
- **After a delivery** Ibis hides and returns focus, unless the window is kept open. A copy says how to paste.

## Formats

**One format rule.** The first of these wins:

1. the project chosen for this app;
2. the website's own remembered format, in a browser;
3. the app's remembered format;
4. your format for this kind of app: citation keys or a citation style;
5. Ibis's suggestion.

An app Ibis does not know takes keys on every system unless you chose
**Anywhere** in Welcome. Then it takes your document style. Word, LibreOffice,
mail and other document apps, and unknown websites, always take a style by default.

- The format button names only the format. The list says whose format it is ("Remembered for overleaf.com") and removes that same setting. Each website keeps its own format, and Ibis stores only the host.
- **Use Once** affects this citation. **Remember** saves the format for the app or site.
- **Share references** (BibTeX, DOI links, CSL-JSON, a reading list) are ways to hand references on, not citation formats. They hold for one copy and are never remembered.
- **Why This Format?** explains the choice and compares it with one useful alternative, with **Use Once** and **Make Default**.

**Projects** are optional: a name, a format and perhaps one read-only `.bib`
([bibliography checks](sources-and-sheets.md#bibliography-checks)). They are
offered once one exists, or once an app has a second format of its own. A project
is chosen by a person, an editor or the command line, never guessed from a window
title, address, document name or website. Switching project keeps the search and
references and makes the citation again. A failed save keeps the old one.

## Editable citations in Word (planned)

Built: with Word's editable citations on, or the Writer add-on ready, the main
button puts in a citation that can be updated later. A
format chosen for this citation takes precedence.

Planned: the handoff between Word and Google Docs. Qualify it by changing a page
in Google Docs, then checking the citations and bibliography back in Word
([handoff trial](https://github.com/ibiscite/ibis/issues/2114#issuecomment-7247573715)).

## Why Ibis copied

Every copy says why, then ends with its fix in full sentences; never a bare
"Copied." The reasons are the `picker-paste-refusal` and `picker-delivery-copied`
messages in [`locales/en-US.ftl`](../../locales/en-US.ftl).

- Ibis copies instead of pasting into terminals, remote desktops, virtual machines, apps run as administrator, password fields, and while Secure Keyboard Entry is on.
- Never call the destination a password field unless the system says it is one.
- Show the right paste key for the system.
- Say "Paste sent to Word" when Ibis knows only that it sent the keys. Say "Cited in Word" only when the app confirmed it.
- Pasting on Linux starts off and is one choice for the whole desktop ([Linux paste](windows-and-linux.md#linux-paste-packages-and-shortcut-help)).

## Notices

The kinds of message, their order, words and rules are in
[Messages](../patterns.md#messages). The picker's own timings, in
`picker/session/notice.rs`:

- One notice shows at a time. Its time runs only while it can be seen, and it pauses on hover, focus or press.
- A receipt lasts 3 seconds, Undo after a removal 6, and a remark 8. Resetting all settings can be undone for 8 seconds.
- When Return put nothing in and closed the picker, the engine marks its answer (`say_outside`) and the app says outside what happened and why, also when there was nothing to paste into: a quiet notification from the icon on Windows, a desktop notification on GNOME, the pill on the Mac. It never holds the citation or a title. A paste that went in, Copy, and a Return whose button said Copy because pasting is off or the app is set to Copy Only say nothing there.
- An offer, such as opening at login or restarting to update, shows at most once per opening and never in two openings in a row.
- A mouse action can teach its key, one tip per opening. A daily "Did you know?" tip shows in the empty picker. A tip retires after three showings, once used, or when dismissed.
- Milestones, such as the 100th citation, use the same line when **Small surprises** is on.

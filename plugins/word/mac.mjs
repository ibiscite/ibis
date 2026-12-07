#!/usr/bin/env node
// SPDX-License-Identifier: MIT
// Cite in Word for Mac through Apple Events, the way Zotero's own Mac
// integration drives Word. It reads the front document's Zotero fields in
// order, asks `ibis call fields` what to write and writes it, so the document
// stays one Zotero can refresh too. It also serves as the repeatable real-Word
// check (docs/testing.md).
//
//   node plugins/word/mac.mjs refresh [--style apa] [-- ibis options]
//   node plugins/word/mac.mjs insert --key vale2024 [--page 7] [-- ibis options]
//   node plugins/word/mac.mjs edit --field b1 --key vale2024 --page 41 [-- ibis options]
//   node plugins/word/mac.mjs bibliography [-- ibis options]
//   node plugins/word/mac.mjs read
//
// `ibis options` name the library, as for any `ibis` command (`--file refs.bib`).
// IBIS names the `ibis` command; the default is `ibis` on the PATH.
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { checkUnchanged, desktop, desktopSnapshot, documentIdentity, editText } from "./client.mjs";

const US = "\u001f";
const RS = "\u001e";
const placement = Symbol();
const REFRESH_DOCUMENT = "Check the original Word document, resolve any edits, then run refresh with the same style and library options.";
const UNCONFIRMED_INSERT = `Word may have inserted the field. ${REFRESH_DOCUMENT}`;

// Every value reaches AppleScript as an argument, never in its source. A
// failure names Word's error number only: its message can quote the document.
function osascript(source, args = []) {
  try {
    return execFileSync("osascript", ["-", ...args], { input: source, encoding: "utf8", maxBuffer: 64 << 20, stdio: ["pipe", "pipe", "pipe"] })
      .replace(/\n$/, "");
  } catch (failure) {
    const code = /\((-?\d+)\)\s*$/.exec(String(failure.stderr ?? ""))?.[1];
    throw new Error(`Word did not do it${code ? ` (error ${code})` : ""}.`);
  }
}

// A field is `b<n>` (the nth field of the text), `n<note>.<n>` (in a
// footnote) or `e<note>.<n>` (in an endnote); this names it in AppleScript,
// in the document `d`.
function fieldRef(id) {
  const body = /^b(\d+)$/.exec(id);
  if (body) return `field ${body[1]} of d`;
  const note = /^([ne])(\d+)\.(\d+)$/.exec(id);
  if (note) return `field ${note[3]} of text object of ${note[1] === "n" ? "footnote" : "endnote"} ${note[2]} of d`;
  throw new Error(`no such field: ${id}`);
}

// An empty range's content is missing value in Word; it is read as "".
const PLAIN = `
on shownText(v)
  if v is missing value then return ""
  return v
end shownText`;

const READ = `${PLAIN}
on run argv
  set unitSep to ASCII character 31
  set recordSep to ASCII character 30
  set out to ""
  tell application "Microsoft Word"
    set d to active document
    set out to out & "D" & unitSep & (name of d) & unitSep & (my shownText(full name of d)) & recordSep
    set capturePlacement to (count of argv) > 0
    set caret to -1
    set selectionStart to -1
    set inField to false
    set earlierNotes to 0
    if capturePlacement and story type of selection is main text story then
      set selectionStart to selection start of selection
      set caret to selection end of selection
    end if
    repeat with i from 1 to (count of fields of d)
      set c to content of field code of field i of d
      set tracked to c contains "ZOTERO_"
      if caret >= 0 or tracked then set pos to start of content of field code of field i of d
      if caret >= 0 then
        if caret >= pos then
          if caret <= (end of content of result range of field i of d) then set inField to true
        end if
      end if
      if tracked then
        set out to out & "F" & unitSep & "b" & i & unitSep & pos & unitSep & "0" & unitSep & c & unitSep & (my shownText(content of result range of field i of d)) & recordSep
      end if
    end repeat
    repeat with j from 1 to (count of footnotes of d)
      set pos to start of content of note reference of footnote j of d
      if pos < caret then set earlierNotes to earlierNotes + 1
      repeat with i from 1 to (count of fields of text object of footnote j of d)
        set c to content of field code of field i of text object of footnote j of d
        if c contains "ZOTERO_" then
          set out to out & "F" & unitSep & "n" & j & "." & i & unitSep & pos & unitSep & j & unitSep & c & unitSep & (my shownText(content of result range of field i of text object of footnote j of d)) & recordSep
        end if
      end repeat
    end repeat
    repeat with j from 1 to (count of endnotes of d)
      set pos to start of content of note reference of endnote j of d
      repeat with i from 1 to (count of fields of text object of endnote j of d)
        set c to content of field code of field i of text object of endnote j of d
        if c contains "ZOTERO_" then
          set out to out & "F" & unitSep & "e" & j & "." & i & unitSep & pos & unitSep & j & unitSep & c & unitSep & (my shownText(content of result range of field i of text object of endnote j of d)) & recordSep
        end if
      end repeat
    end repeat
    repeat with i from 1 to (count of custom document properties of d)
      set p to custom document property i of d
      if name of p starts with "ZOTERO_PREF_" then set out to out & "P" & unitSep & (name of p) & unitSep & (value of p) & recordSep
    end repeat
    if capturePlacement then
      if inField then set caret to -1
      set out to out & "S" & unitSep & caret & unitSep & earlierNotes & unitSep & selectionStart & recordSep
    end if
  end tell
  return out
end run`;

/** The front document's Zotero fields in document order, a note's at its reference. */
export function read(capturePlacement = false) {
  const fields = [];
  const properties = [];
  let name = "";
  let identity;
  let anchor;
  for (const record of osascript(READ, capturePlacement ? ["placement"] : []).split(RS)) {
    const [kind, ...rest] = record.split(US);
    if (kind === "D") [name, identity] = rest;
    if (kind === "S") anchor = { at: Number(rest[0]), earlierNotes: Number(rest[1]), start: Number(rest[2]) };
    if (kind === "F") {
      const [id, at, note, code, text] = rest;
      fields.push({ id, at: Number(at), note: Number(note), code, text });
    }
    if (kind === "P") properties.push(rest);
  }
  const snapshot = desktopSnapshot(name, properties, fields);
  if (!identity) throw new Error("Word did not identify the active document.");
  snapshot[documentIdentity] = identity;
  if (anchor) snapshot[placement] = { ...anchor, positions: fields.map(({ at }) => at) };
  return snapshot;
}

// Formatting moves the selection into the field; the caret goes back to
// just after the citation in the text, after its note reference for a note,
// as Zotero leaves it.
function caretAfter(id) {
  const note = /^([ne])(\d+)\./.exec(id);
  if (!note) return `
      select (result range of ${fieldRef(id)})
      set selection start of selection to (selection end of selection)
    end if`;
  return `
      set q to end of content of note reference of ${note[1] === "n" ? "footnote" : "endnote"} ${note[2]} of d
      select (create range d start q end q)
    end if`;
}

const MATCH_DOCUMENT = `
on matchesDocument(d, docIdentity)
  considering case, diacriticals, hyphens, punctuation and white space
    tell application "Microsoft Word"
      return (full name of d is docIdentity) and (full name of active document is docIdentity)
    end tell
  end considering
end matchesDocument`;

function writeToDocument(source, identity, args) {
  const result = osascript(`${MATCH_DOCUMENT}\n${source}`, [identity, ...args]);
  if (result === "other-document") throw new Error("Another Word document came to the front.");
  return result;
}

// Write only into the original document and a field with the expected code and result.
function writeEdit(identity, edit) {
  const ref = fieldRef(edit.id);
  const source = `${PLAIN}
on run argv
  set {docIdentity, expect, oldText, code, txt, spans, hanging, codeOnly} to argv
  tell application "Microsoft Word"
    set d to active document
    if not my matchesDocument(d, docIdentity) then return "other-document"
    set nowCode to content of field code of ${ref}
    set nowText to my shownText(content of result range of ${ref})
  end tell
  considering case, diacriticals, hyphens and punctuation
    if nowCode is not expect or nowText is not oldText then return "changed"
  end considering
  tell application "Microsoft Word"
    if not my matchesDocument(d, docIdentity) then return "other-document"
    set content of field code of ${ref} to code
    if codeOnly is "1" then return "written"
    if not my matchesDocument(d, docIdentity) then return "other-document"
    set content of result range of ${ref} to txt
    set r to result range of ${ref}
    set base to start of content of r
    set italic of font object of r to false
    set bold of font object of r to false
    if hanging is "1" then
      set paragraph format left indent of paragraph format of r to 36
      set first line indent of paragraph format of r to -36
    end if
    set AppleScript's text item delimiters to ","
    set spanList to text items of spans
    set AppleScript's text item delimiters to ":"
    repeat with s in spanList
      if (length of s) > 0 then
        set {a, b, flags} to text items of (contents of s)
        -- Word keeps no reference to a part of a field's result, but the
        -- selection can cover one in any story, footnotes included.
        select (result range of ${ref})
        set selection start of selection to base + a
        set selection end of selection to base + b
        if flags contains "i" then set italic of font object of selection to true
        if flags contains "b" then set bold of font object of selection to true
        if flags contains "c" then set small caps of font object of selection to true
        if flags contains "u" then set underline of font object of selection to underline single
        if flags contains "p" then set superscript of font object of selection to true
        if flags contains "s" then set subscript of font object of selection to true
      end if
    end repeat
    if spans is not "" then ${caretAfter(edit.id)}
  end tell
  return "written"
end run`;
  const spans = edit.spans.map((span) => span.join(":")).join(",");
  return writeToDocument(source, identity, [edit.expect, edit.oldText, edit.code, edit.text, spans, edit.hanging ? "1" : "0", edit.codeOnly ? "1" : "0"]);
}

// Word for Mac will not delete a document property (error -1708), so each
// piece is overwritten or made, and a piece the new preferences no longer
// need is left empty: the pieces still join to the same preferences.
const WRITE_PREFS = `
on run argv
  set docIdentity to item 1 of argv
  tell application "Microsoft Word"
    set d to active document
    if not my matchesDocument(d, docIdentity) then return "other-document"
    set wanted to {}
    repeat with i from 2 to (count of argv) by 2
      set end of wanted to item i of argv
    end repeat
    repeat with i from 1 to (count of custom document properties of d)
      set p to custom document property i of d
      if name of p starts with "ZOTERO_PREF_" and (name of p) is not in wanted then
        if not my matchesDocument(d, docIdentity) then return "other-document"
        set value of p to ""
      end if
    end repeat
    repeat with i from 2 to (count of argv) by 2
      if not my matchesDocument(d, docIdentity) then return "other-document"
      try
        set value of custom document property (item i of argv) of d to item (i + 1) of argv
      on error
        if not my matchesDocument(d, docIdentity) then return "other-document"
        make new custom document property at d with properties {name:item i of argv, value:item (i + 1) of argv}
      end try
    end repeat
  end tell
end run`;

function write(_name, prefs, edits, identity) {
  if (prefs) writeToDocument(WRITE_PREFS, identity, prefs.flat());
  return edits.filter((edit) => writeEdit(identity, edit) !== "written")
    .map((edit) => edit.id);
}

// Send the prepared field code and result together in one import event.
const INSERT = `
on run argv
  set {docIdentity, selectionStart, caret, filePath} to argv
  set selectionStart to selectionStart as integer
  set caret to caret as integer
  set fragment to (POSIX file filePath) as text
  considering case, diacriticals, hyphens, punctuation and white space
    tell application "Microsoft Word"
      set d to active document
      if full name of d is not docIdentity then return "changed"
      set targetRange to create range d start caret end caret
      if start of content of targetRange is not caret or end of content of targetRange is not caret then return "changed"
      if full name of active document is not docIdentity then return "changed"
      if story type of selection is not main text story then return "changed"
      if selection start of selection is not selectionStart or selection end of selection is not caret then return "changed"
      -- Word can replace the live selection even when the supplied range is collapsed.
      if selectionStart is not caret then set selection start of selection to caret
      if full name of active document is not docIdentity or story type of selection is not main text story then return "changed"
      if selection start of selection is not caret or selection end of selection is not caret then return "changed"
      insert file at targetRange file name fragment confirm conversions false link false
    end tell
  end considering
  return "inserted"
end run`;

function rtfText(text) {
  return text.replace(/[\\{}\u0000-\u001f\u007f-\uffff]/g, (character) => {
    if ("\\{}".includes(character)) return `\\${character}`;
    if (character === "\t") return "\\tab ";
    if (character === "\r" || character === "\n") return "\\line ";
    return `\\u${(character.charCodeAt(0) << 16) >> 16} `;
  });
}

function rtfField(edit, footnote) {
  const paragraphs = edit.paragraphs.map((runs) => runs.map((run) => {
    const style = [
      run.italic && "\\i", run.bold && "\\b", run.small_caps && "\\scaps", run.underline && "\\ul",
      run.script === "superscript" && "\\super", run.script === "subscript" && "\\sub",
    ].filter(Boolean).join("");
    const text = rtfText(run.text);
    return style ? `{${style} ${text}}` : text;
  }).join("")).join("\\par ");
  const field = `{\\field{\\*\\fldinst ${rtfText(edit.code)}}{\\fldrslt ${paragraphs}}}`;
  const content = footnote ? `{\\super\\chftn}{\\footnote \\pard{\\super\\chftn} ${field}}` : field;
  const indent = edit.hanging_indent ? "\\li720\\fi-720" : "";
  return `{\\rtf1\\ansi\\uc0${indent} ${content}}`;
}

function insertFragment(identity, anchor, edit, footnote) {
  let folder;
  try {
    folder = mkdtempSync(join(tmpdir(), "ibis-word-"));
  } catch {
    throw new Error("Ibis could not prepare the Word field file.");
  }
  try {
    const path = join(folder, "field.rtf");
    try {
      writeFileSync(path, rtfField(edit, footnote), { mode: 0o600 });
    } catch {
      throw new Error("Ibis could not prepare the Word field file.");
    }
    try {
      return osascript(INSERT, [identity, String(anchor.start), String(anchor.at), path]);
    } catch (failure) {
      throw new Error(`${failure.message} ${UNCONFIRMED_INSERT}`);
    }
  } finally {
    try {
      rmSync(folder, { recursive: true, force: true });
    } catch {
      throw new Error(`Ibis could not remove its temporary Word file. ${UNCONFIRMED_INSERT}`);
    }
  }
}

async function insert(snapshot, footnote, prepare, apply) {
  const anchor = snapshot[placement];
  const identity = snapshot[documentIdentity];
  if (!anchor || anchor.at < 0) throw new Error("Place the selection in the main text outside a field.");
  const id = "new-field";
  const position = anchor.positions.findIndex((at) => at >= anchor.at);
  const index = position < 0 ? snapshot.fields.length : position;
  const fields = snapshot.fields.map((field) => ({
    ...field,
    note: field.id.startsWith("n") && footnote && field.note > anchor.earlierNotes ? field.note + 1 : field.note,
  }));
  fields.splice(index, 0, { id, code: "", text: "", note: footnote ? anchor.earlierNotes + 1 : 0 });
  const answer = await prepare({ ...snapshot, fields }, id);
  const edit = answer.edits.find((edit) => edit.id === id);
  if (!edit || edit.code_only) throw new Error("Ibis did not prepare a new Word field.");

  const before = read(true);
  checkUnchanged(before, snapshot);
  if (before.name !== snapshot.name || JSON.stringify(before[placement]) !== JSON.stringify(anchor)) {
    throw new Error("The document or selection changed while Ibis worked. Run it again.");
  }
  const status = insertFragment(identity, anchor, edit, footnote);
  if (status === "changed") throw new Error("The document or selection changed while Ibis worked. Run it again.");

  // Reconcile Word's new field numbers before applying the ordinary refresh
  // edits. The field inserted by Word never goes through the positional writer.
  let current;
  const ids = new Map();
  try {
    current = read(true);
    if (status !== "inserted" || current.name !== snapshot.name || current[documentIdentity] !== identity
        || current.prefs !== snapshot.prefs || current.fields.length !== fields.length) {
      throw new Error("Word did not confirm the inserted field.");
    }
    for (const [i, planned] of fields.entries()) {
      const actual = current.fields[i];
      const inserted = planned.id === id;
      if (actual.note !== planned.note || (inserted
        ? actual.code.trim() !== edit.code.trim() || actual.text !== editText(edit)
        : actual.code !== planned.code || actual.text !== planned.text)) {
        throw new Error("Word did not confirm the inserted field.");
      }
      ids.set(planned.id, actual.id);
    }
  } catch (failure) {
    throw new Error(`${failure.message} ${UNCONFIRMED_INSERT}`);
  }

  let result;
  try {
    result = await apply(current, {
      ...answer,
      edits: answer.edits.filter((edit) => edit.id !== id).map((edit) => ({ ...edit, id: ids.get(edit.id) })),
      kept: answer.kept.map((field) => ({ ...field, id: ids.get(field.id) })),
    });
  } catch {
    throw new Error(`Word inserted the field. Ibis could not finish refreshing the document. ${REFRESH_DOCUMENT}`);
  }
  if (result.changed.length) {
    throw new Error(`Word inserted the field. Some existing fields still need refreshing (${result.changed.join(", ")}). ${REFRESH_DOCUMENT}`);
  }
  return { ...result, written: result.written + 1 };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  await desktop({ read, insert, write });
}

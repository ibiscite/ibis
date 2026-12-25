#!/usr/bin/env node
// SPDX-License-Identifier: MIT
// Real Word checks for Mac. Insert, bibliography, and refresh use the native
// CLI. Read and Edit inspect the front document's Zotero fields with Apple
// Events and use `ibis call fields` to replace an existing citation.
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
import { randomUUID } from "node:crypto";
import { pathToFileURL } from "node:url";
import { desktop, desktopSnapshot, WordActionError } from "./client.mjs";

// Every value reaches AppleScript as an argument, never in its source. A
// failure names Word's error number only: its message can quote the document.
function osascript(source, args = []) {
  try {
    return execFileSync("osascript", ["-", ...args], { input: source, encoding: "utf8", maxBuffer: 64 << 20, stdio: ["pipe", "pipe", "pipe"] })
      .replace(/\n$/, "");
  } catch (failure) {
    const code = /\((-?\d+)\)\s*$/.exec(String(failure.stderr ?? ""))?.[1];
    throw code ? new WordActionError("actionAutomationCode", { code }) : new WordActionError("actionAutomationFailed");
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
  throw new WordActionError("actionUnknownField", { id });
}

// An empty range's content is missing value in Word; it is read as "".
const PLAIN = `
on shownText(v)
  if v is missing value then return ""
  return v
end shownText`;

const READ = `${PLAIN}
on run argv
  set unitSep to item 1 of argv
  set recordSep to item 2 of argv
  set out to ""
  tell application "Microsoft Word"
    set d to active document
    set out to out & "D" & unitSep & (name of d) & recordSep
    repeat with i from 1 to (count of fields of d)
      set c to content of field code of field i of d
      if c contains "ZOTERO_" then
        set out to out & "F" & unitSep & "b" & i & unitSep & (start of content of field code of field i of d) & unitSep & "0" & unitSep & c & unitSep & (my shownText(content of result range of field i of d)) & recordSep
      end if
    end repeat
    repeat with j from 1 to (count of footnotes of d)
      set pos to start of content of note reference of footnote j of d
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
  end tell
  return out
end run`;

/** The front document's Zotero fields in document order, a note's at its reference. */
export function read(run = osascript) {
  // Word uses ASCII 30 and 31 for hyphens. Choose fresh separators for each read.
  const column = randomUUID();
  const recordSep = randomUUID();
  const fields = [];
  const properties = [];
  let name = "";
  for (const record of run(READ, [column, recordSep]).split(recordSep)) {
    const [kind, ...rest] = record.split(column);
    if (kind === "D") name = rest[0];
    if (kind === "F") {
      const [id, at, note, code, text] = rest;
      fields.push({ id, at: Number(at), note: Number(note), code, text });
    }
    if (kind === "P") properties.push(rest);
  }
  return desktopSnapshot(name, properties, fields);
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

/**
 * Write one edit into the document named `name`, only into a field that
 * still has the code and the text it was read with.
 */
function writeEdit(name, edit) {
  const ref = fieldRef(edit.id);
  const source = `${PLAIN}
on run argv
  set {docName, expect, oldText, code, txt, spans, leftIndent, firstLineIndent, codeOnly} to argv
  tell application "Microsoft Word"
    set d to document docName
    set nowCode to content of field code of ${ref}
    set nowText to my shownText(content of result range of ${ref})
  end tell
  considering case, diacriticals, hyphens and punctuation
    if nowCode is not expect or nowText is not oldText then return "changed"
  end considering
  tell application "Microsoft Word"
    set content of field code of ${ref} to code
    if codeOnly is "1" then return "written"
    set content of result range of ${ref} to txt
    set r to result range of ${ref}
    set base to start of content of r
    set italic of font object of r to false
    set bold of font object of r to false
    set small caps of font object of r to false
    set underline of font object of r to underline none
    set superscript of font object of r to false
    set subscript of font object of r to false
    if leftIndent is not "" then
      set paragraph format left indent of paragraph format of r to (leftIndent as integer)
      set first line indent of paragraph format of r to (firstLineIndent as integer)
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
  return osascript(source, [name, edit.expect, edit.oldText, edit.code, edit.text, spans, edit.indent?.left_points ?? "", edit.indent?.first_line_points ?? "", edit.codeOnly ? "1" : "0"]);
}

// Word for Mac will not delete a document property (error -1708), so each
// piece is overwritten or made, and a piece the new preferences no longer
// need is left empty: the pieces still join to the same preferences.
const WRITE_PREFS = `
on run argv
  tell application "Microsoft Word"
    set d to document (item 1 of argv)
    set wanted to {}
    repeat with i from 2 to (count of argv) by 2
      set end of wanted to item i of argv
    end repeat
    repeat with i from 1 to (count of custom document properties of d)
      set p to custom document property i of d
      if name of p starts with "ZOTERO_PREF_" and (name of p) is not in wanted then set value of p to ""
    end repeat
    repeat with i from 2 to (count of argv) by 2
      try
        set value of custom document property (item i of argv) of d to item (i + 1) of argv
      on error
        make new custom document property at d with properties {name:item i of argv, value:item (i + 1) of argv}
      end try
    end repeat
  end tell
end run`;

function write(name, prefs, edits) {
  if (prefs) osascript(WRITE_PREFS, [name, ...prefs.flat()]);
  return edits.filter((edit) => writeEdit(name, edit) !== "written")
    .map((edit) => edit.id);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  await desktop({ read, write });
}

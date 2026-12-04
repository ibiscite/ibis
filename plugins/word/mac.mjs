#!/usr/bin/env node
// SPDX-License-Identifier: MIT
// Cite in Word for Mac through Apple Events, the way Zotero's own Mac
// integration drives Word. It reads the active document's Zotero fields in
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
import { parseArgs } from "node:util";

const US = "\u001f";
const RS = "\u001e";
const PLACEHOLDER = " ADDIN ZOTERO_ITEM CSL_CITATION {} ";
const BIBLIOGRAPHY = ' ADDIN ZOTERO_BIBL {"uncited":[],"omitted":[],"custom":[]} CSL_BIBLIOGRAPHY ';
const PREF_PIECE = 255;

function osascript(source, args = []) {
  return execFileSync("osascript", ["-", ...args], { input: source, encoding: "utf8", maxBuffer: 64 << 20 }).replace(/\n$/, "");
}

// A field is `b<n>` (the nth field of the text) or `n<note>.<n>` (the nth
// field of a footnote); `of` names it in AppleScript.
function fieldRef(id) {
  const body = /^b(\d+)$/.exec(id);
  if (body) return `field ${body[1]} of active document`;
  const note = /^n(\d+)\.(\d+)$/.exec(id);
  if (note) return `field ${note[2]} of text object of footnote ${note[1]} of active document`;
  throw new Error(`no such field: ${id}`);
}

const READ = `
on run argv
  set unitSep to ASCII character 31
  set recordSep to ASCII character 30
  set out to ""
  tell application "Microsoft Word"
    set d to active document
    set out to out & "D" & unitSep & (name of d) & recordSep
    repeat with i from 1 to (count of fields of d)
      set c to content of field code of field i of d
      if c contains "ZOTERO_" then
        set out to out & "F" & unitSep & "b" & i & unitSep & (start of content of field code of field i of d) & unitSep & "0" & unitSep & c & unitSep & (content of result range of field i of d) & recordSep
      end if
    end repeat
    repeat with j from 1 to (count of footnotes of d)
      set pos to start of content of note reference of footnote j of d
      set t to text object of footnote j of d
      repeat with i from 1 to (count of fields of t)
        set c to content of field code of field i of text object of footnote j of d
        if c contains "ZOTERO_" then
          set out to out & "F" & unitSep & "n" & j & "." & i & unitSep & pos & unitSep & j & unitSep & c & unitSep & (content of result range of field i of text object of footnote j of d) & recordSep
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

/** The active document's Zotero fields in document order, a note's at its reference. */
export function read() {
  const fields = [];
  const pieces = [];
  let name = "";
  for (const record of osascript(READ).split(RS)) {
    const [kind, ...rest] = record.split(US);
    if (kind === "D") name = rest[0];
    if (kind === "F") {
      const [id, at, note, code, text] = rest;
      fields.push({ id, at: Number(at), note: Number(note), code, text });
    }
    if (kind === "P") pieces.push([Number(rest[0].slice("ZOTERO_PREF_".length)), rest[1]]);
  }
  fields.sort((a, b) => a.at - b.at || (a.id < b.id ? -1 : 1));
  pieces.sort((a, b) => a[0] - b[0]);
  const prefs = pieces.map(([, value]) => value).join("");
  return { name, prefs: prefs || null, fields: fields.map(({ at, ...field }) => field) };
}

function ibis(params, options) {
  const command = process.env.IBIS || "ibis";
  const out = execFileSync(command, ["call", "fields", "--stdin", "--json", ...options], {
    input: JSON.stringify(params),
    encoding: "utf8",
    maxBuffer: 64 << 20,
  });
  const result = JSON.parse(out).data;
  if (result.outcome !== "refreshed") throw new Error(`Ibis refused: ${JSON.stringify(result)}`);
  return result;
}

/** Write one edit, only into a field that still has the code it was read with. */
function writeEdit(edit) {
  const ref = fieldRef(edit.id);
  // Paragraphs end with \r in Word; offsets count UTF-16 units, as Word does.
  const text = edit.paragraphs.map((runs) => runs.map((run) => run.text).join("")).join("\r");
  const spans = [];
  let offset = 0;
  edit.paragraphs.forEach((runs, index) => {
    if (index) offset += 1;
    for (const run of runs) {
      const flags = [run.italic && "i", run.bold && "b", run.small_caps && "c", run.underline && "u",
        run.script === "superscript" && "p", run.script === "subscript" && "s"].filter(Boolean).join("");
      if (flags) spans.push(`${offset}:${offset + run.text.length}:${flags}`);
      offset += run.text.length;
    }
  });
  const source = `
on run argv
  set {expect, code, txt, spans, hanging} to argv
  tell application "Microsoft Word"
    if content of field code of ${ref} is not expect then return "changed"
    set content of field code of ${ref} to code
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
    if spans is not "" then
      select (result range of ${ref})
      set selection start of selection to (selection end of selection)
    end if
  end tell
  return "written"
end run`;
  return osascript(source, [edit.expect, edit.code, text, spans.join(","), edit.hanging_indent ? "1" : "0"]);
}

const WRITE_PREFS = `
on run argv
  tell application "Microsoft Word"
    set d to active document
    set names to {}
    repeat with i from 1 to (count of custom document properties of d)
      set end of names to name of custom document property i of d
    end repeat
    repeat with n in names
      if n starts with "ZOTERO_PREF_" then delete custom document property n of d
    end repeat
    repeat with i from 1 to (count of argv)
      make new custom document property at d with properties {name:"ZOTERO_PREF_" & i, value:item i of argv}
    end repeat
  end tell
end run`;

/** Store the answer in the active document. */
export function apply(snapshot, answer) {
  if (answer.prefs !== snapshot.prefs) {
    const pieces = [];
    for (let at = 0; at < answer.prefs.length; at += PREF_PIECE) pieces.push(answer.prefs.slice(at, at + PREF_PIECE));
    osascript(WRITE_PREFS, pieces);
  }
  const changed = answer.edits.filter((edit) => writeEdit(edit) !== "written").map((edit) => edit.id);
  return { written: answer.edits.length - changed.length, changed, kept: answer.kept };
}

/** Put an empty Zotero field at the selection, in a new footnote for a note style. */
function placeholder(code, footnote) {
  const where = footnote
    ? `set newNote to make new footnote at active document
    -- A new note made this way holds the words "No Reference" (Zotero
    -- overwrites them too); its text has to start empty.
    set content of text object of newNote to ""
    set t to text object of newNote`
    : "set t to text object of selection";
  // Word gives no usable reference to a field it has just made (Zotero says
  // the same), so the new one is found again by its print-date code.
  const source = `
on run argv
  tell application "Microsoft Word"
    ${where}
    make new field at t with properties {field type:field print date}
    set d to active document
    repeat with i from 1 to (count of fields of d)
      if field type of field i of d is field print date then
        set content of field code of field i of d to item 1 of argv
        return "b" & i
      end if
    end repeat
    repeat with j from 1 to (count of footnotes of d)
      set t to text object of footnote j of d
      repeat with i from 1 to (count of fields of t)
        if field type of field i of text object of footnote j of d is field print date then
          set content of field code of field i of text object of footnote j of d to item 1 of argv
          return "n" & j & "." & i
        end if
      end repeat
    end repeat
  end tell
  return ""
end run`;
  return osascript(source, [code]);
}

const REMOVE = `
on run argv
  set which to item 1 of argv
  tell application "Microsoft Word"
    if which starts with "b" then
      delete field ((text 2 thru -1 of which) as integer) of active document
    else
      set AppleScript's text item delimiters to "."
      set j to ((text 2 thru -1 of (text item 1 of which)) as integer)
      delete footnote j of active document
    end if
  end tell
end run`;

function cite(values) {
  if (!values.key) throw new Error("name the reference with --key");
  return [{
    item: { by: "key", value: values.key },
    ...(values.page ? { locator: { term: "page", value: values.page } } : {}),
  }];
}

function main() {
  const split = process.argv.indexOf("--");
  const own = split < 0 ? process.argv.slice(2) : process.argv.slice(2, split);
  const options = split < 0 ? [] : process.argv.slice(split + 1);
  const { positionals: [command = "refresh"], values } = parseArgs({
    args: own,
    allowPositionals: true,
    options: { style: { type: "string" }, key: { type: "string" }, page: { type: "string" }, field: { type: "string" } },
  });
  const request = (snapshot, set = {}) => ({
    app: "word",
    prefs: snapshot.prefs,
    ...(values.style ? { style: values.style } : {}),
    fields: snapshot.fields.map(({ id, code, text, note }) => ({ id, code, text, note, ...(set[id] ? { set: set[id] } : {}) })),
  });
  let snapshot = read();
  let set = {};
  if (command === "read") {
    console.log(JSON.stringify(snapshot, null, 1));
    return;
  } else if (command === "insert" || command === "bibliography") {
    const notes = command === "insert" && ibis(request(snapshot), options).notes;
    const id = placeholder(command === "insert" ? PLACEHOLDER : BIBLIOGRAPHY, notes);
    snapshot = read();
    set = { [id]: command === "insert" ? { citation: cite(values) } : "bibliography" };
    let answer;
    try {
      answer = ibis(request(snapshot, set), options);
    } catch (failure) {
      // Leave no empty field behind, and no footnote made to hold it.
      osascript(REMOVE, [id]);
      throw failure;
    }
    console.log(JSON.stringify(apply(snapshot, answer)));
    return;
  } else if (command === "edit") {
    set = { [values.field]: { citation: cite(values) } };
  } else if (command !== "refresh") {
    throw new Error(`unknown command: ${command}`);
  }
  const answer = ibis(request(snapshot, set), options);
  console.log(JSON.stringify(apply(snapshot, answer)));
}

if (import.meta.url === `file://${process.argv[1]}`) main();

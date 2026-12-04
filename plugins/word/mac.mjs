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
import { parseArgs } from "node:util";
import { editText, joinPrefs, prefPieces, run } from "./client.mjs";

const US = "\u001f";
const RS = "\u001e";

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
export function read() {
  const fields = [];
  const properties = [];
  let name = "";
  for (const record of osascript(READ).split(RS)) {
    const [kind, ...rest] = record.split(US);
    if (kind === "D") name = rest[0];
    if (kind === "F") {
      const [id, at, note, code, text] = rest;
      fields.push({ id, at: Number(at), note: Number(note), code, text });
    }
    if (kind === "P") properties.push(rest);
  }
  fields.sort((a, b) => a.at - b.at || (a.id < b.id ? -1 : 1));
  return { name, prefs: joinPrefs(properties), fields: fields.map(({ at, ...field }) => field) };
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
function writeEdit(name, edit, text) {
  const ref = fieldRef(edit.id);
  // Paragraphs end with \r in Word; offsets count UTF-16 units, as Word does.
  const shown = edit.code_only ? "" : editText(edit);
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
  const source = `${PLAIN}
on run argv
  set {docName, expect, oldText, code, txt, spans, hanging, codeOnly} to argv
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
  return osascript(source, [name, edit.expect, text, edit.code, shown, spans.join(","), edit.hanging_indent ? "1" : "0", edit.code_only ? "1" : "0"]);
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

/** Store the answer in the document the snapshot was read from. */
export function apply(snapshot, answer) {
  if (answer.prefs !== snapshot.prefs) osascript(WRITE_PREFS, [snapshot.name, ...prefPieces(answer.prefs).flat()]);
  const texts = new Map(snapshot.fields.map((field) => [field.id, field.text]));
  const changed = answer.edits
    .filter((edit) => writeEdit(snapshot.name, edit, texts.get(edit.id) ?? "") !== "written")
    .map((edit) => edit.id);
  return { written: answer.edits.length - changed.length, changed, kept: answer.kept };
}

// Word gives no usable reference to a field it has just made (Zotero says
// the same), so the new one is found again where it was made: the first
// field of a new footnote, or the field at the selection in the text, as
// Zotero finds it.
const PLACEHOLDER = `
on run argv
  set {docName, code, inNote} to argv
  tell application "Microsoft Word"
    set d to document docName
    if inNote is "1" then
      set newNote to make new footnote at d
      -- A new note made this way holds the words "No Reference" (Zotero
      -- overwrites them too); its text has to start empty.
      set content of text object of newNote to ""
      make new field at text object of newNote with properties {field type:field print date}
      set j to entry_index of newNote
      set content of field code of field 1 of text object of footnote j of d to code
      return "n" & j & ".1"
    end if
    -- At the end of the selection, never over it.
    set selection start of selection to (selection end of selection)
    set p to selection start of selection
    make new field at text object of selection with properties {field type:field print date}
    set lo to p - 1
    if lo < 0 then set lo to 0
    set fieldZone to create range d start (lo) end (p + 2)
    -- A field that ends at the caret lies in this range too; the new one
    -- is the first whose code starts at or after the caret.
    repeat with k from 1 to (count of fields of fieldZone)
      if (start of content of field code of field k of fieldZone) >= p then
        set i to entry_index of (field k of fieldZone)
        set content of field code of field i of d to code
        return "b" & i
      end if
    end repeat
    error number -1728
  end tell
end run`;

// Only the placeholder, still empty, goes: a field or note that moved into
// its place, or that someone wrote in meanwhile, stays.
const REMOVE = `
on run argv
  set {docName, which, code} to argv
  tell application "Microsoft Word"
    set d to document docName
    if which starts with "b" then
      set i to (text 2 thru -1 of which) as integer
      if i > (count of fields of d) then return
      if content of field code of field i of d is code then delete field i of d
    else
      set AppleScript's text item delimiters to "."
      set j to (text 2 thru -1 of (text item 1 of which)) as integer
      if j > (count of footnotes of d) then return
      set holder to text object of footnote j of d
      if (count of fields of holder) is not 1 then return
      if content of field code of field 1 of holder is not code then return
      set noteText to content of holder
      set shown to content of result range of field 1 of holder
      if noteText is missing value then set noteText to ""
      if shown is missing value then set shown to ""
      if noteText is shown then delete footnote j of d
    end if
  end tell
end run`;

function main() {
  const split = process.argv.indexOf("--");
  const own = split < 0 ? process.argv.slice(2) : process.argv.slice(2, split);
  const options = split < 0 ? [] : process.argv.slice(split + 1);
  const { positionals: [command = "refresh"], values } = parseArgs({
    args: own,
    allowPositionals: true,
    options: { style: { type: "string" }, key: { type: "string" }, page: { type: "string" }, field: { type: "string" } },
  });
  if (command === "read") {
    console.log(JSON.stringify(read(), null, 1));
    return;
  }
  // Every step acts on the document that was in front when this started.
  let name = null;
  const placed = new Map();
  const doc = {
    read() {
      const snapshot = read();
      name ??= snapshot.name;
      if (snapshot.name !== name) throw new Error("Another document came to the front; nothing more was changed.");
      return snapshot;
    },
    placeholder(code, footnote) {
      const id = osascript(PLACEHOLDER, [name, code, footnote ? "1" : "0"]);
      placed.set(id, code);
      return id;
    },
    apply,
    remove: (id) => placed.has(id) && osascript(REMOVE, [name, id, placed.get(id)]),
  };
  run(command, values, doc, (params) => fields(process.env.IBIS || "ibis", options, params)).then(
    (written) => console.log(JSON.stringify(written)),
    (failure) => {
      console.error(failure.message);
      process.exitCode = 1;
    },
  );
}

/**
 * Ask the `ibis` command (`ibis call fields`) with `options` naming the
 * library. A refusal exits 1 with its answer on stdout, like any finding.
 */
export function fields(command, options, params) {
  let out;
  try {
    out = execFileSync(command, ["call", "fields", "--stdin", "--json", ...options], {
      input: JSON.stringify(params),
      encoding: "utf8",
      maxBuffer: 64 << 20,
    });
  } catch (failure) {
    if (!failure.stdout) throw new Error("Ibis could not be asked.");
    out = failure.stdout;
  }
  const answer = JSON.parse(out);
  if (!answer.ok) throw new Error(`Ibis failed: ${answer.error?.code ?? "unknown"}`);
  return answer.data;
}

if (import.meta.url === `file://${process.argv[1]}`) main();

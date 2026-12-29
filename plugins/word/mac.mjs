#!/usr/bin/env node
// SPDX-License-Identifier: MIT
// Real Word checks for Mac. Insert, bibliography, and refresh use the native
// CLI. Edit uses the same writer for its batch. Read inspects the front
// document’s Zotero fields with Apple Events.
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

// Let the native writer verify the old field, write both halves, and save
// preferences last. A window switch cannot strand a separate script halfway.
export function apply(snapshot, answer, run = execFileSync) {
  const texts = new Map(snapshot.fields.map(({ id, text }) => [id, text]));
  const edits = answer.edits.map(edit => [edit, texts.get(edit.id)]);
  const prefs = answer.prefs === snapshot.prefs ? null : answer.prefs;
  if (!prefs && !edits.length) return;
  try {
    run(process.env.IBIS || "ibis", ["word", "steps", "--mac-writer"], {
      input: JSON.stringify({ name: snapshot.name, prefs, edits }), stdio: ["pipe", "ignore", "inherit"],
    });
  } catch {
    throw new WordActionError("actionDocumentChanged");
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  await desktop({ read, apply });
}

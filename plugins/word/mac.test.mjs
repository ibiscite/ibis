// SPDX-License-Identifier: MIT
// Run both desktop modules with an invented engine reply and Word document.
// The stand-in inspects the insertion fragment and models the Apple Event.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const old = {
  id: "b1", at: 30, note: 0, code: ' ADDIN ZOTERO_ITEM CSL_CITATION {"citationID":"old"} ', text: "(Vale, 2024)",
};
const ref = {
  id: "n1.1", at: 40, note: 1, code: ' ADDIN ZOTERO_ITEM CSL_CITATION {"citationID":"end"} ', text: "An invented note.",
};

function endpoint() {
  const input = readFileSync(0, "utf8");
  const statePath = process.env.IBIS_TEST_STATE;
  const story = JSON.parse(readFileSync(statePath, "utf8"));
  const args = process.argv.slice(2);
  const save = () => writeFileSync(statePath, JSON.stringify(story));
  const original = "Invented volume:Original:Invented document";
  const copy = "Invented volume:Copy:Invented document";
  const refresh = story.mode.startsWith("copy-") || story.mode.startsWith("partial-");
  if (args[0] === "call") {
    const { fields } = JSON.parse(input);
    const insert = fields.find((field) => field.set);
    if (!insert) {
      console.log(JSON.stringify({ ok: true, data: { outcome: "refreshed", notes: story.note } }));
      return;
    }
    assert.equal(insert.id, "new-field");
    assert.equal(insert.code, "");
    assert.equal(insert.text, "");
    const bibliography = story.mode.startsWith("bibliography");
    const expected = bibliography ? "bibliography" : {
      citation: [{ item: { by: "key", value: "invented-lantern" } }],
    };
    assert.deepEqual(insert.set, expected);
    assert.deepEqual(fields.map(({ id, note }) => [id, note]), [
      ["new-field", story.note ? 1 : 0], ["b1", 0], ["n1.1", story.note ? 2 : 1],
    ]);
    if (story.mode === "refusal" || story.mode === "bibliography-refusal") {
      console.log(JSON.stringify({ ok: true, data: {
        outcome: "refused", reason: bibliography ? "no-style" : "reference",
      } }));
      return;
    }
    if (story.mode === "stale-text") story.fields[0].text = "An invented coauthor change.";
    if (story.mode === "stale-caret") story.caret += 1;
    const text = "Lantern \\ {lake} 🌙";
    const code = ' ADDIN ZOTERO_ITEM CSL_CITATION {"citationID":"new"} ';
    story.prepared = bibliography ? {
      id: insert.id, expect: "", code: ' ADDIN ZOTERO_BIBL {} CSL_BIBLIOGRAPHY ',
      paragraphs: [[{ text: "Invented entry one." }], [{ text: "Invented entry two." }]],
      hanging_indent: true, text: "Invented entry one.\rInvented entry two.",
    } : { id: insert.id, expect: "", code, text, paragraphs: [[{ text, italic: true }]] };
    const edits = [story.prepared];
    if (refresh) {
      for (const [index, field] of story.fields.entries()) {
        const text = `Invented refreshed field ${index + 1}.`;
        edits.push({ id: field.id, expect: field.code, code: field.code, text, paragraphs: [[{ text }]] });
      }
    }
    if (story.mode === "styled-focus") {
      const field = story.fields[1];
      const text = "An invented italic note.";
      edits.push({ id: field.id, expect: field.code, code: field.code, text, paragraphs: [[{ text, italic: true }]] });
    }
    save();
    const prefs = story.mode === "copy-at-prefs" ? "Invented preferences" : null;
    console.log(JSON.stringify({ ok: true, data: { outcome: "refreshed", edits, kept: [], prefs } }));
    return;
  }
  if (input.includes("set recordSep")) {
    if (story.inserts) story.readsAfterImport = (story.readsAfterImport ?? 0) + 1;
    const identity = story.mode === "copy-before-refresh" && story.readsAfterImport > 1 ? copy : original;
    const records = [["D", "Invented document", identity]];
    if (args[1] === "placement") records.push(["S", story.caret, 0, story.selectionStart]);
    for (const { id, at, note, code, text } of story.fields) records.push(["F", id, at, note, code, text]);
    save();
    console.log(records.map((record) => record.join("\u001f")).join("\u001e") + "\u001e");
    return;
  }

  if (input.includes("set wanted") || input.includes("set nowCode")) {
    const preferences = input.includes("set wanted");
    const switched = story.mode === "copy-at-field" || story.mode === "copy-at-prefs"
      || (story.mode === "copy-before-refresh" && story.readsAfterImport > 1);
    const identity = switched ? copy : original;
    story.writeAttempts ??= [];
    story.writeAttempts.push({ target: args[1], preferences });
    save();
    if (input.includes("return \"other-document\"") && args[1] !== identity) {
      console.log("other-document");
      return;
    }
    if (switched) story.copyWrites = (story.copyWrites ?? 0) + 1;
    if (!preferences) {
      const field = story.fields.find((field) => field.text === args[3]);
      assert.ok(field);
      if (!switched && field.id === "n1.1" && story.mode.startsWith("partial-")) {
        field.text = "An invented coauthor note edit.";
        save();
        if (story.mode === "partial-error") process.exit(1);
        console.log("changed");
        return;
      }
      if (!switched) field.text = args[5];
      if (story.mode === "styled-focus") {
        assert.match(args[6], /^0:\d+:i$/);
        // Word switches to the copy just as the font event is dispatched.
        if (input.includes("set italic of font object of selection to true")) {
          story.copyWrites = 1;
        } else {
          assert.match(input, /set range \(result range of field 1 of text object of footnote 1 of d\)/);
          assert.match(input, /set italic of font object of styledRange to true/);
          story.styledTarget = original;
        }
      }
    }
    save();
    console.log("written");
    return;
  }

  assert.match(input, /insert file at targetRange file name fragment confirm conversions false link false/);
  const [, document, selectionStart, caret, path] = args;
  assert.equal(document, original);
  assert.equal(Number(selectionStart), story.selectionStart);
  assert.equal(Number(caret), story.caret);
  if (story.mode.startsWith("selection-")) {
    // Exercise the selection guards in AppleScript without sending Word events.
    const source = input
      .replace('tell application "Microsoft Word"', `if true then
      set liveStart to ${story.selectionStart}
      set liveEnd to ${story.caret}
      set liveIdentity to docIdentity`)
      .replace("set d to active document", "")
      .replace("set targetRange to create range d start caret end caret", "")
      .replaceAll("full name of active document", "liveIdentity")
      .replaceAll("full name of d", "liveIdentity")
      .replaceAll("start of content of targetRange", "caret")
      .replaceAll("end of content of targetRange", "caret")
      .replaceAll("story type of selection", '"body"')
      .replaceAll("main text story", '"body"')
      .replaceAll("selection start of selection", "liveStart")
      .replaceAll("selection end of selection", "liveEnd")
      .replace("set liveStart to caret", story.mode === "selection-refuses-collapse" ? "set liveStart to liveStart" : "set liveStart to caret")
      .replace("insert file at targetRange file name fragment confirm conversions false link false", 'return "inserted:" & liveStart')
      .replace("end tell", "end if");
    const checked = spawnSync("/usr/bin/osascript", args, { input: source, encoding: "utf8" });
    assert.equal(checked.status, 0, checked.stderr);
    if (checked.stdout.trim() === "changed") {
      console.log("changed");
      return;
    }
    if (checked.stdout.trim() !== `inserted:${story.caret}`) story.selectedText = "";
  }
  const fragment = readFileSync(path, "utf8");
  if (story.mode === "bibliography-success") {
    assert.ok(fragment.includes(String.raw`\li720\fi-720 {\field{\*\fldinst  ADDIN ZOTERO_BIBL \{\} CSL_BIBLIOGRAPHY }`));
    assert.ok(fragment.includes(String.raw`{\fldrslt Invented entry one.\par Invented entry two.}`));
  } else {
    assert.ok(fragment.includes(String.raw`{\field{\*\fldinst  ADDIN ZOTERO_ITEM CSL_CITATION \{"citationID":"new"\} }`));
    assert.ok(fragment.includes(String.raw`{\fldrslt {\i Lantern \\ \{lake\} \u-10180 \u-8423 }}`));
  }
  assert.equal(fragment.includes("\\footnote"), story.note);
  story.inserts += 1;
  const [body, note] = story.fields;
  if (story.note) {
    note.id = "n2.1";
    note.note = 2;
  } else {
    body.id = "b2";
  }
  story.fields.unshift({
    id: story.note ? "n1.1" : "b1",
    at: story.caret,
    note: story.note ? 1 : 0,
    code: story.prepared.code,
    text: story.mode === "unconfirmed" ? "An invented edit after import." : story.prepared.text,
  });
  save();
  if (story.mode === "event-error") process.exit(1);
  if (story.mode === "import-timeout") Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 2000);
  console.log("inserted");
}

const scenarios = [
  ["body reference refusal leaves Word untouched", "refusal", false, "Ibis refused: reference"],
  ["note reference refusal leaves Word untouched", "refusal", true, "Ibis refused: reference"],
  ["bibliography refusal leaves Word untouched", "bibliography-refusal", false, "Ibis refused: no-style"],
  ["an existing field edit invalidates the prepared insertion", "stale-text", false, "The document changed while Ibis worked."],
  ["moving the caret invalidates the prepared insertion", "stale-caret", false, "The document or selection changed while Ibis worked."],
  ["a body field is imported with its code and result", "success", false, ""],
  ["a footnote is imported along with the prepared field", "success", true, ""],
  ["a bibliography is imported with its paragraphs and indent", "bibliography-success", false, ""],
  ["an unconfirmed import retains edited document content", "unconfirmed", true, "Word may have inserted the field."],
  ["an Apple Event failure after import reports the possible field", "event-error", false, "Word may have inserted the field."],
  ["a same-named copy at the refresh snapshot receives no writes", "copy-before-refresh", false, "Word inserted the field."],
  ["switching to a same-named copy before preferences stops the writes", "copy-at-prefs", false, "Word inserted the field."],
  ["switching to a same-named copy before a field write stops the writes", "copy-at-field", false, "Word inserted the field."],
  ["a skipped field after insertion tells the reader to refresh", "partial-skip", false, "Word inserted the field."],
  ["a write failure after insertion tells the reader to refresh", "partial-error", false, "Word inserted the field."],
  ["a live selection is collapsed before Word can replace it", "selection-preserved", false, ""],
  ["Word refusing to collapse its selection prevents import", "selection-refuses-collapse", false, "The document or selection changed while Ibis worked."],
  ["styling a footnote cannot format a newly active copy", "styled-focus", false, ""],
  ["a timed-out import reports that Word may have inserted the field", "import-timeout", false, "Word did not respond in time. Word may have inserted the field."],
];

for (const [name, mode, note, error] of scenarios) {
  const selected = mode.startsWith("selection-");
  test(name, { skip: process.platform === "win32" || (selected && process.platform !== "darwin") }, (t) => {
    const folder = mkdtempSync(join(tmpdir(), "ibis-word-mac-"));
    t.after(() => rmSync(folder, { recursive: true, force: true }));
    const state = join(folder, "state.json");
    const word = join(folder, "osascript");
    writeFileSync(state, JSON.stringify({
      note, mode, caret: 20, selectionStart: selected ? 5 : 20, inserts: 0, fields: [old, ref],
      selectedText: selected ? "An invented sentence." : "",
    }));
    writeFileSync(word, `#!/usr/bin/env node
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
(${endpoint.toString()})();
`, { mode: 0o700 });
    const command = mode.startsWith("bibliography") ? ["bibliography"] : ["insert", "--key", "invented-lantern"];
    const nodeArgs = [];
    if (mode === "import-timeout") {
      const preload = join(folder, "short-deadline.mjs");
      // Shorten the production deadline for this one slow endpoint without
      // making a missing timeout in the adapter pass.
      writeFileSync(preload, `
import childProcess from "node:child_process";
import { syncBuiltinESMExports } from "node:module";
const original = childProcess.execFileSync;
childProcess.execFileSync = (command, args, options) => {
  if (command === "osascript" && options.input.includes("insert file at") && options.timeout > 0) {
    options = { ...options, timeout: 750 };
  }
  return original(command, args, options);
};
syncBuiltinESMExports();
`);
      nodeArgs.push("--import", preload);
    }
    nodeArgs.push(fileURLToPath(new URL("./mac.mjs", import.meta.url)), ...command);
    const run = spawnSync(process.execPath, nodeArgs, {
      encoding: "utf8",
      timeout: 15_000,
      env: { ...process.env, PATH: `${folder}:${dirname(process.execPath)}:${process.env.PATH}`, IBIS: word, IBIS_TEST_STATE: state },
    });
    assert.equal(run.status, error ? 1 : 0, run.stderr);
    if (error) assert.ok(run.stderr.includes(error), run.stderr);
    else assert.deepEqual(JSON.parse(run.stdout), { written: mode === "styled-focus" ? 2 : 1, changed: [], kept: [] });
    const after = JSON.parse(readFileSync(state, "utf8"));
    const partial = mode.startsWith("partial-");
    const copy = mode.startsWith("copy-");
    const attempted = !error || ["event-error", "unconfirmed", "import-timeout"].includes(mode) || partial || copy;
    assert.equal(after.inserts, Number(attempted));
    assert.deepEqual(after.fields.slice(-2).map(({ code, text }) => [code, text]), [
      [old.code, partial ? "Invented refreshed field 1." : mode === "stale-text" ? "An invented coauthor change." : old.text],
      [ref.code, partial ? "An invented coauthor note edit." : mode === "styled-focus" ? "An invented italic note." : ref.text],
    ]);
    if (mode === "unconfirmed") assert.equal(after.fields[0].text, "An invented edit after import.");
    if (selected) assert.equal(after.selectedText, "An invented sentence.");
    if (attempted && error) {
      assert.match(run.stderr, /run refresh/);
      assert.doesNotMatch(run.stderr, /retry|run it again/i);
    }
    if (copy) {
      assert.equal(after.copyWrites, undefined);
      if (mode === "copy-before-refresh") assert.equal(after.writeAttempts, undefined);
      else assert.deepEqual(after.writeAttempts, [{
        target: "Invented volume:Original:Invented document", preferences: mode === "copy-at-prefs",
      }]);
    }
    if (mode === "styled-focus") {
      assert.equal(after.copyWrites, undefined);
      assert.equal(after.styledTarget, "Invented volume:Original:Invented document");
    }
    if (!attempted) assert.equal(after.fields.length, 2);
  });
}

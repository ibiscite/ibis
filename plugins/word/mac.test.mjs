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
    save();
    console.log(JSON.stringify({ ok: true, data: { outcome: "refreshed", edits: [story.prepared], kept: [], prefs: null } }));
    return;
  }
  if (input.includes("set recordSep")) {
    const records = [["D", "Invented document"]];
    if (args[1] === "placement") records.push(["S", story.caret, 0, "Invented volume:Invented document"]);
    for (const { id, at, note, code, text } of story.fields) records.push(["F", id, at, note, code, text]);
    console.log(records.map((record) => record.join("\u001f")).join("\u001e") + "\u001e");
    return;
  }

  assert.match(input, /insert file at targetRange file name fragment confirm conversions false link false/);
  const [, document, caret, path] = args;
  assert.equal(document, "Invented volume:Invented document");
  assert.equal(Number(caret), story.caret);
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
];

for (const [name, mode, note, error] of scenarios) {
  test(name, { skip: process.platform === "win32" }, (t) => {
    const folder = mkdtempSync(join(tmpdir(), "ibis-word-mac-"));
    t.after(() => rmSync(folder, { recursive: true, force: true }));
    const state = join(folder, "state.json");
    const word = join(folder, "osascript");
    writeFileSync(state, JSON.stringify({ note, mode, caret: 20, inserts: 0, fields: [old, ref] }));
    writeFileSync(word, `#!/usr/bin/env node
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
(${endpoint.toString()})();
`, { mode: 0o700 });
    const command = mode.startsWith("bibliography") ? ["bibliography"] : ["insert", "--key", "invented-lantern"];
    const run = spawnSync(process.execPath, [fileURLToPath(new URL("./mac.mjs", import.meta.url)), ...command], {
      encoding: "utf8",
      timeout: 15_000,
      env: { ...process.env, PATH: `${folder}:${dirname(process.execPath)}:${process.env.PATH}`, IBIS: word, IBIS_TEST_STATE: state },
    });
    assert.equal(run.status, error ? 1 : 0, run.stderr);
    if (error) assert.ok(run.stderr.includes(error), run.stderr);
    else assert.deepEqual(JSON.parse(run.stdout), { written: 1, changed: [], kept: [] });
    const after = JSON.parse(readFileSync(state, "utf8"));
    const attempted = !error || ["event-error", "unconfirmed"].includes(mode);
    assert.equal(after.inserts, Number(attempted));
    assert.deepEqual(after.fields.slice(-2).map(({ code, text }) => [code, text]), [
      [old.code, mode === "stale-text" ? "An invented coauthor change." : old.text], [ref.code, ref.text],
    ]);
    if (mode === "unconfirmed") assert.equal(after.fields[0].text, "An invented edit after import.");
    if (!attempted) assert.equal(after.fields.length, 2);
  });
}

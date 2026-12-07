// SPDX-License-Identifier: MIT
// Drive mac.mjs and client.mjs with an invented Word document and a refusing
// engine. Run the cleanup's AppleScript with Word's reads and deletes stood in.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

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
    assert.equal(insert.set.citation[0].item.value, "missing-lantern");
    assert.equal(insert.text, story.holders[0].result);
    const holder = story.holders[0];
    const edit = process.env.IBIS_TEST_EDIT;
    if (edit === "result") holder.text = holder.result = "An invented coauthor edit.";
    if (edit === "note") holder.text += " An invented note addition.";
    if (edit === "move") story.holders.unshift({ ...holder, result: "An invented other field.", text: "An invented other field." });
    save();
    console.log(JSON.stringify({ ok: true, data: { outcome: "refused", reason: "reference" } }));
    return;
  }

  const [docName, code, inNote, marker = ""] = args.slice(1);
  if (input.includes("make new field")) {
    assert.equal(inNote === "1", story.note);
    story.holders.push({ code, result: marker, text: marker });
    save();
    console.log(story.note ? "n1.1" : "b1");
  } else if (input.includes("set recordSep")) {
    const records = [["D", "Invented document"]];
    for (const [i, holder] of story.holders.entries()) {
      records.push(["F", story.note ? `n${i + 1}.1` : `b${i + 1}`, i + 1, story.note ? i + 1 : 0, holder.code, holder.result]);
    }
    console.log(records.map((fields) => fields.join("\u001f")).join("\u001e") + "\u001e");
  } else {
    assert.equal(docName, "Invented document");
    const list = (property) => `{${story.holders.map((holder) => JSON.stringify(holder[property])).join(", ")}}`;
    const source = input
      .replace('tell application "Microsoft Word"', `if true then
    set fixtureCodes to ${list("code")}
    set fixtureResults to ${list("result")}
    set fixtureTexts to ${list("text")}`)
      .replace("set d to document docName", "")
      .replaceAll("count of fields of d", "count of fixtureCodes")
      .replaceAll("count of footnotes of d", "count of fixtureCodes")
      .replaceAll("content of field code of field i of d", "(item i of fixtureCodes)")
      .replaceAll("content of result range of field i of d", "(item i of fixtureResults)")
      .replace("set holder to text object of footnote j of d", "")
      .replaceAll("count of fields of holder", "1")
      .replaceAll("content of field code of field 1 of holder", "(item j of fixtureCodes)")
      .replaceAll("content of result range of field 1 of holder", "(item j of fixtureResults)")
      .replaceAll("content of holder", "(item j of fixtureTexts)")
      .replace("delete field i of d", "return i")
      .replace("delete footnote j of d", "return j")
      .replace("end tell", "end if");
    const cleanup = spawnSync("/usr/bin/osascript", args, { input: source, encoding: "utf8" });
    assert.equal(cleanup.status, 0, cleanup.stderr);
    const deleted = Number(cleanup.stdout.trim());
    if (deleted) story.holders.splice(deleted - 1, 1);
    save();
  }
}

for (const note of [false, true]) {
  for (const edit of ["result", "move", ...(note ? ["note"] : []), "none"]) {
    test(`refused Mac Word ${note ? "footnote" : "body field"} cleanup after ${edit}`, { skip: process.platform !== "darwin" }, (t) => {
      const folder = mkdtempSync(join(tmpdir(), "ibis-word-mac-"));
      t.after(() => rmSync(folder, { recursive: true, force: true }));
      const state = join(folder, "state.json");
      const word = join(folder, "osascript");
      writeFileSync(state, JSON.stringify({ note, holders: [] }));
      writeFileSync(word, `#!/usr/bin/env node
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
(${endpoint.toString()})();
`, { mode: 0o700 });
      const run = spawnSync(process.execPath, [
        fileURLToPath(new URL("./mac.mjs", import.meta.url)), "insert", "--key", "missing-lantern",
      ], {
        encoding: "utf8",
        timeout: 15_000,
        env: { ...process.env, PATH: `${folder}:${dirname(process.execPath)}:${process.env.PATH}`, IBIS: word, IBIS_TEST_STATE: state, IBIS_TEST_EDIT: edit },
      });
      assert.equal(run.status, 1, run.stderr);
      assert.equal(run.stderr.trim(), "Ibis refused: reference");
      const { holders } = JSON.parse(readFileSync(state, "utf8"));
      if (edit === "result") assert.deepEqual(holders.map(({ text }) => text), ["An invented coauthor edit."]);
      if (edit === "move") {
        assert.equal(holders.length, 2);
        assert.equal(holders[0].text, "An invented other field.");
      }
      if (edit === "note") assert.match(holders[0].text, / An invented note addition\.$/);
      if (edit === "none") assert.deepEqual(holders, []);
    });
  }
}

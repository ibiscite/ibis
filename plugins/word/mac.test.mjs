// SPDX-License-Identifier: MIT
import assert from "node:assert/strict";
import { test } from "node:test";
import { apply } from "./mac.mjs";

test("one native write checks the whole batch before changing the style", () => {
  const fields = ["b1", "n1.2", "e2.1"].map(id => ({ id, text: "Vale " + id }));
  const edits = fields.map(({ id }) => ({ id, expect: "old " + id, code: "new " + id, text: "Reed" }));
  const name = "Invented.docx";
  const events = [];
  assert.throws(() => apply({ name, fields }, { prefs: "style", edits }, (_, args, { input }) => {
    events.push([args, JSON.parse(input)]);
    throw new Error("changed note");
  }));
  assert.deepEqual(events, [[["word", "steps", "--mac-writer"],
    { name, prefs: "style", edits: edits.map((edit, i) => [edit, fields[i].text]) }]]);
});

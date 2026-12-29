// SPDX-License-Identifier: MIT
import assert from "node:assert/strict";
import { test } from "node:test";
import { write } from "./mac.mjs";

test("a changed note stops the batch before the next field and the style", () => {
  const edits = ["b1", "n1.2", "e2.1"].map((id) => ({
    id, expect: "old " + id, oldText: "Vale", code: "new " + id, text: "Reed", spans: [[0, 4, "i"]],
  }));
  const prefs = [["ZOTERO_PREF_1", "style"]];
  for (const stop of [1, 3]) {
    const events = [];
    const changed = write("Invented.docx", prefs, edits, (source, args) => {
      assert.equal(args[0], "Invented.docx");
      assert.doesNotMatch(source, /\bselect(?:ion)?\b/);
      assert.doesNotMatch(source, /set d to active document/);
      events.push(args[1]);
      return stop < edits.length && events.length === stop + 1 ? "changed" : "written";
    });
    assert.deepEqual(changed, edits.slice(stop).map(({ id }) => id));
    assert.deepEqual(events, stop === 1
      ? ["old b1", "old n1.2"]
      : ["old b1", "old n1.2", "old e2.1", "ZOTERO_PREF_1"]);
  }
});

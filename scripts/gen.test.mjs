import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { derived, WINDOWS_PICKER_WORDS } from "./gen.mjs";
import { OUTPUTS } from "./generated-paths.mjs";

function writeNativeInputs(folder, macWords = {}, windowsWords = {}) {
  writeFileSync(join(folder, "picker-schema.json"), "[]");
  const pickerWords = Object.fromEntries(WINDOWS_PICKER_WORDS.map((id) => [id, `Word ${id}`]));
  writeFileSync(join(folder, "picker-words.json"),
    JSON.stringify({ "en-US": { ...pickerWords, busy: "Ibis is busy.", open: "Open Ibis" } }));
  for (const schema of ["settings-schema.json"]) {
    writeFileSync(join(folder, schema), '{"title":"SettingsPage","type":"object","properties":{}}');
  }
  writeFileSync(join(folder, "settings-declarations.json"), JSON.stringify({
    macos: { "en-US": { pages: [], words: macWords } },
    windows: { "en-US": { pages: [], words: windowsWords } },
  }));
}

import { csharpBindings } from "./gen-csharp.mjs";
import { nativeSettings } from "./gen-settings.mjs";
import { swiftBindings, swiftWords } from "./gen-swift.mjs";

// One method whose request is a tagged union and whose reply holds a record,
// a string enum, an alias and every property shape.
const contract = (reply = {}) => [{
  method: "picker/act",
  turn: "change",
  docs: "One intent.",
  error: { title: "Refusal", type: "object", properties: { text: { type: "string" } }, required: ["text"] },
  params: {
    title: "Intent",
    oneOf: [
      { type: "object", properties: { intent: { type: "string", const: "type" }, query: { type: "string" } }, required: ["intent", "query"] },
      { type: "object", properties: { intent: { type: "string", const: "undo" } }, required: ["intent"] },
    ],
  },
  result: {
    title: "State",
    type: "object",
    properties: {
      glyph: { $ref: "#/$defs/Glyph" },
      ticket: { $ref: "#/$defs/Ticket" },
      revision: { type: "integer", minimum: 0 },
      step: { type: "integer" },
      rows: { type: "array", items: { type: "string" } },
      note: { type: ["string", "null"] },
      shown: { type: "boolean" },
      ...reply,
    },
    required: ["glyph", "ticket", "revision", "step", "rows", "note"],
    $defs: { Glyph: { type: "string", enum: ["bird", "copy-only"] }, Ticket: { type: "string" } },
  },
}];

test("only a read may be sent again after a reconnect, and every method says which it is", () => {
  const read = contract();
  read[0].turn = "read";
  assert.match(swiftBindings(read), /enum PickerActMethod: ReconnectableRPC \{/);
  assert.match(csharpBindings(read), /new\("picker\/act", true,/);
  const unsaid = contract();
  delete unsaid[0].turn;
  assert.throws(() => swiftBindings(unsaid), /picker\/act needs a turn/);
});

test("an unknown schema shape or a C# name collision fails generation", () => {
  for (const generate of [swiftBindings, csharpBindings]) {
    assert.throws(() => generate(contract({ any: { type: "object" } })), /unsupported picker property/);
  }
  assert.throws(() => csharpBindings(contract({ "copy_only": { type: "string" }, "copy-only": { type: "string" } })),
    /State: copy_only and copy-only are both CopyOnly/);
  assert.throws(() => csharpBindings(contract({ state: { type: "string" } })), /State: member state would share its type's name/);
});

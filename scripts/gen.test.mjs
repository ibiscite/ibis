import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { bindings, derived, type } from "./gen.mjs";
import { OUTPUTS } from "./generated-paths.mjs";

function writeNativeInputs(folder, macWords = {}, windowsWords = {}) {
  writeFileSync(join(folder, "picker-schema.json"), "[]");
  writeFileSync(join(folder, "tauri-settings.json"), '{"pages":[],"rows":[]}');
  writeFileSync(join(folder, "picker-words.json"), '{"en-US":{"requestFailed":"The request could not finish.","open":"Open Ibis","choose":"Choose Library…","chooseLibrary":"Choose Source…","useLibrary":"Use Library","copyCitation":"Copy Citation","settings":"Settings…","quit":"Quit Ibis"}}');
  for (const schema of ["settings-schema.json", "settings-desktop-schema.json"]) {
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

test("one schema reader feeds the Swift and C# contracts", () => {
  const swift = swiftBindings(contract());
  assert.match(swift, /typealias Reply = State/);
  assert.match(swift, /\/\/\/ One intent.\nenum PickerActMethod: PickerRPC \{/);
  assert.match(swift, /case copyOnly = "copy-only"/);
  assert.match(swift, /let shown: Bool\?/);
  const csharp = csharpBindings(contract());
  assert.match(csharp, /EngineMethod<Intent, State> PickerAct \{ get; \} =\n\s+new\("picker\/act", false, EngineContractJson.Default.Intent, EngineContractJson.Default.State\);/);
  assert.match(csharp, /public enum Glyph \{ Bird, CopyOnly \}/);
  assert.match(csharp, /"copy-only" => Glyph.CopyOnly,/);
  assert.match(csharp, /\[property: JsonPropertyName\("ticket"\), JsonRequired\] string Ticket,/);
  assert.match(csharp, /ulong Revision,\n.*long Step,\n.*string\[\] Rows,\n.*string\? Note,\n.*bool\? Shown = null\);/);
  assert.match(csharp, /\[JsonPolymorphic\(TypeDiscriminatorPropertyName = "intent"/);
  assert.match(csharp, /\[JsonDerivedType\(typeof\(IntentType\), "type"\)\]/);
  assert.match(csharp, /public sealed partial record IntentType\(\n.*string Query\) : Intent;/);
  assert.match(csharp, /public sealed partial record IntentUndo : Intent;/);
  assert.doesNotMatch(csharp, /record Ticket|enum Ticket/);
});

test("only a read may be sent again after a reconnect, and every method says which it is", () => {
  const read = contract();
  read[0].turn = "read";
  assert.match(swiftBindings(read), /enum PickerActMethod: ReconnectableRPC \{/);
  assert.match(csharpBindings(read), /new\("picker\/act", true,/);
  const unsaid = contract();
  delete unsaid[0].turn;
  assert.throws(() => swiftBindings(unsaid), /picker\/act needs a turn/);
});

test("a value of distinct scalar kinds decodes by kind in Swift and C#", () => {
  const value = { $ref: "#/$defs/Value" };
  const schema = contract({ value });
  schema[0].result.$defs.Value = { anyOf: [{ type: "boolean" }, { type: "string" }] };
  const swift = swiftBindings(schema);
  assert.match(swift, /enum Value: Codable, Hashable, Sendable \{\n    case boolean\(Bool\)\n    case string\(String\)/);
  assert.match(swift, /if let value = try\? container.decode\(Bool.self\) \{ self = .boolean\(value\); return \}/);
  const csharp = csharpBindings(schema);
  assert.match(csharp, /public sealed partial record ValueBoolean\(bool Value\) : Value;/);
  assert.match(csharp, /JsonTokenType.True or JsonTokenType.False => new ValueBoolean\(reader.GetBoolean\(\)\),/);
  assert.match(csharp, /case ValueString item: writer.WriteStringValue\(item.Value\); break;/);
});

test("an unknown schema shape or a C# name collision fails generation", () => {
  for (const generate of [swiftBindings, csharpBindings]) {
    assert.throws(() => generate(contract({ any: { type: "object" } })), /unsupported picker property/);
  }
  assert.throws(() => csharpBindings(contract({ "copy_only": { type: "string" }, "copy-only": { type: "string" } })),
    /State: copy_only and copy-only are both CopyOnly/);
  assert.throws(() => csharpBindings(contract({ state: { type: "string" } })), /State: member state would share its type's name/);
});

test("a Settings control variant is emitted for both native languages", () => {
  const string = { type: "string" };
  const ref = (name) => ({ $ref: "#/$defs/" + name });
  const array = (items) => ({ type: "array", items });
  const record = (properties) => ({ type: "object", properties, required: Object.keys(properties) });
  const schema = {
    title: "SettingsPage",
    ...record({ id: string, groups: array(ref("SettingsGroup")) }),
    $defs: {
      SettingsGroup: record({ rows: array(ref("SettingsRow")) }),
      SettingsRow: record({ id: string, control: ref("SettingsControl") }),
      SettingsControl: { oneOf: [
        record({ kind: { const: "choice" }, options: array(string) }),
        record({ kind: { const: "switch" }, default: { type: "boolean" } }),
      ] },
    },
  };
  const row = { id: "example", control: { kind: "switch", default: true } };
  const pages = [{ id: "general", groups: [{ rows: [row] }] }];
  assert.match(nativeSettings(schema, pages, {}), /case `switch`\(`default`: Bool\)/);
  assert.match(nativeSettings(schema, pages, {}, true), /new SettingsControl.Switch\(true\)/);
  assert.match(nativeSettings(schema, pages, {}, true), /Match\(System\.Action<Choice> onChoice, System\.Action<Switch> onSwitch\)/);
  row.control.default = "true";
  assert.throws(() => nativeSettings(schema, pages, {}), /invalid settings boolean/);
});

test("Swift words reject distinct ids with the same generated identifier", () => {
  assert.throws(() => swiftWords({ "en-US": { openSetting: "Open", "open-setting": "Open" } }),
    /picker word name collision/);
});

test("schemas become the TypeScript the app reads", () => {
  assert.equal(type({ type: "string", enum: ["a", "b"] }), '"a" | "b"');
  assert.equal(type({ type: ["string", "null"] }), "string | null");
  assert.equal(type({ type: "array", items: { $ref: "#/$defs/Row" } }), "Row[]");
  assert.equal(type({ type: "object", additionalProperties: { type: "integer" } }), "{ [key: string]: number }");
  assert.equal(type({ type: "array", prefixItems: [{ type: "integer" }, { type: "boolean" }] }), "[number, boolean]");
  // An internally tagged enum: the tag and each variant's own fields.
  assert.equal(
    type({ oneOf: [
      { type: "object", properties: { kind: { const: "removed" }, id: { type: "string" } }, required: ["kind", "id"] },
      { type: "object", properties: { kind: { const: "reset" } }, required: ["kind"] },
    ] }),
    '{\n\tkind: "removed";\n\tid: string;\n} | {\n\tkind: "reset";\n}',
  );
  assert.equal(type({ type: "object", properties: { note: { type: "string" } } }), "{\n\tnote?: string;\n}");
});

test("engine record identifiers are opaque to display code", () => {
  const opaque = type({ type: "string", "x-ibis-opaque": "RecordId" });
  assert.match(opaque, /readonly/);
  assert.doesNotMatch(opaque, /\bstring\b/);
});

test("commands keep their wire names and throw their errors", () => {
  const text = bindings({
    commands: [
      { name: "use_sample_library", docs: "Samples.", args: [["enabled", { type: "boolean" }]], returns: { type: "null" }, error: { type: "string" } },
      { name: "choose_library", docs: "", args: [], returns: null, error: null },
    ],
    input: {},
    output: { Mode: { type: "string", enum: ["on"] } },
    constants: { DEFAULT_OUTPUT: "pandoc" },
  });
  assert.match(text, /\tuseSampleLibrary: \(enabled: boolean\) => __TAURI_INVOKE<null>\("use_sample_library", \{ enabled \}\),/);
  assert.match(text, /\tchooseLibrary: \(\) => __TAURI_INVOKE<void>\("choose_library"\),/);
  assert.match(text, /export const DEFAULT_OUTPUT = "pandoc" as const;/);
  assert.match(text, /export type Mode = "on";/);
});

test("a type that differs between sending and receiving is refused, not guessed", () => {
  assert.throws(
    () => bindings({ commands: [], input: { Row: { type: "string" } }, output: { Row: { type: "integer" } }, constants: {} }),
    /Row differs/,
  );
});

test("the options and error sections both update without replacing surrounding prose", () => {
  const folder = mkdtempSync(join(tmpdir(), "ibis-gen-test-"));
  for (const name of ["engine-contract.schema.json", "mcp-tools.json", "cli-schema.json"]) writeFileSync(join(folder, name), "{}\n");
  writeFileSync(join(folder, "cli-options.md"), "### Every option\n");
  writeFileSync(join(folder, "cli-surface.json"), '{"errors":[{"code":"not-found","exit":4}]}');
  writeFileSync(join(folder, "desktop-contract.json"), JSON.stringify({ commands: [], input: {}, output: {}, constants: {} }));
  writeNativeInputs(folder);
  const begin = "<!-- Generated by node scripts/gen.mjs from the command line's own options. -->";
  const end = "<!-- End of generated options. -->";
  const source = `# Before\n${begin}\nold\n${end}\n<!-- gen:errors -->\nold errors\n<!-- /gen:errors -->\nAfter\n`;
  try {
    const files = derived(folder, () => source);
    assert.deepEqual(Object.keys(files), Object.values(OUTPUTS), "every written file is a listed output");
    assert.equal(files["docs/cli.md"], `# Before\n${begin}\n### Every option\n${end}\n<!-- gen:errors -->\n\n| Exit | Error code |\n| --- | --- |\n| 4 | \`not-found\` |\n\n<!-- /gen:errors -->\nAfter\n`);
    assert.equal(derived(folder, () => files["docs/cli.md"])["docs/cli.md"], files["docs/cli.md"]);
    for (const broken of ["no markers", source.replace(end, ""), source.replace("<!-- gen:errors -->", ""), `${source}\n<!-- gen:errors -->`]) {
      assert.throws(() => derived(folder, () => broken), /exactly one ordered pair/);
    }
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("headless generation needs no desktop contract and leaves desktop files out", () => {
  const folder = mkdtempSync(join(tmpdir(), "ibis-gen-test-"));
  try {
    for (const name of ["engine-contract.schema.json", "mcp-tools.json", "cli-schema.json"]) writeFileSync(join(folder, name), "{}\n");
    writeFileSync(join(folder, "cli-options.md"), "Options\n");
    writeFileSync(join(folder, "cli-surface.json"), '{"errors":[]}');
    writeNativeInputs(folder, { "test-setting-label": "Mac label" }, { "test-setting-label": "Windows label" });
    const begin = "<!-- Generated by node scripts/gen.mjs from the command line's own options. -->";
    const end = "<!-- End of generated options. -->";
    const files = derived(folder, () => `${begin}\n${end}\n<!-- gen:errors -->\n<!-- /gen:errors -->`, "headless");
    assert.deepEqual(Object.keys(files), [
      "fixtures/engine-contract.schema.json", "fixtures/mcp-tools.json", "fixtures/cli-schema.json", "fixtures/cli-surface.json",
      "native/macos/Sources/IbisNative/EngineContract.swift", "native/macos/Sources/IbisNative/PickerWords.swift",
      "native/macos/Sources/IbisNative/Settings/SettingsDeclaration.swift",
      "native/windows/IbisPicker/EngineContract.g.cs", "native/windows/IbisPicker/SettingsContract.g.cs", "docs/cli.md",
    ]);
    assert.equal(files["fixtures/engine-contract.schema.json"], "{}\n");
    assert.match(files["native/macos/Sources/IbisNative/PickerWords.swift"], /\.testSettingLabel: "Mac label"/);
    assert.match(files["native/windows/IbisPicker/SettingsContract.g.cs"], /\["test-setting-label"\] = "Windows label"/);
    assert.doesNotMatch(files["native/windows/IbisPicker/SettingsContract.g.cs"], /requestFailed/);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("native generation uses the engine inputs alone and emits only native shell files", () => {
  const folder = mkdtempSync(join(tmpdir(), "ibis-gen-test-"));
  try {
    writeNativeInputs(folder);
    const files = derived(folder, () => assert.fail("native generation read a client file"), "native");
    assert.deepEqual(Object.keys(files), [
      "native/macos/Sources/IbisNative/EngineContract.swift",
      "native/macos/Sources/IbisNative/PickerWords.swift",
      "native/macos/Sources/IbisNative/Settings/SettingsDeclaration.swift",
      "native/windows/IbisPicker/EngineContract.g.cs",
      "native/windows/IbisPicker/SettingsContract.g.cs",
    ]);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

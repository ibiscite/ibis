import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { derived, escapeDirectionMarks, WINDOWS_PICKER_WORDS } from "./gen.mjs";
import { OUTPUTS } from "./generated-paths.mjs";

function writeNativeInputs(folder, macWords = {}, windowsWords = {}) {
  writeFileSync(join(folder, "picker-schema.json"), "[]");
  writeFileSync(join(folder, "layout.json"), '[["PICKER_MAC_WIDTH",640]]');
  const pickerWords = Object.fromEntries(WINDOWS_PICKER_WORDS.map((id) => [id, `Word ${id}`]));
  writeFileSync(join(folder, "picker-words.json"),
    JSON.stringify({ "en-US": { ...pickerWords, busy: "Ibis is busy.", open: "Open Ibis" } }));
  writeFileSync(join(folder, "languages.json"), JSON.stringify({ "en-US": "left-to-right" }));
  writeFileSync(join(folder, "system-words.json"), JSON.stringify({ "en-US": { Localizable: { "intent-open-ibis": "Open Ibis" } } }));
  writeFileSync(join(folder, "obsidian-words.json"),
    JSON.stringify({ languages: { ar: "ar" }, words: { "en-US": { noMatches: "No matching references" } } }));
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
import { appleLocalization, swiftBindings, swiftWords } from "./gen-swift.mjs";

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

test("a newtype variant carries its record's fields beside the tag", () => {
  const schema = contract({ outcome: { $ref: "#/$defs/Outcome" } });
  schema[0].result.$defs.Change = { type: "object", properties: { summary: { type: "string" } }, required: ["summary"] };
  schema[0].result.$defs.Outcome = { oneOf: [
    { $ref: "#/$defs/Change", type: "object", properties: { outcome: { type: "string", const: "preview" } }, required: ["outcome"] },
    { type: "object", properties: { outcome: { type: "string", const: "undone" } }, required: ["outcome"] },
  ] };
  assert.match(swiftBindings(schema), /case preview\(summary: String\)\n    case undone\n/);
  assert.match(csharpBindings(schema), /public sealed partial record OutcomePreview\(\n.*string Summary\) : Outcome;/);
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
  row.control.default = true;

  // The Welcome window's steps reuse the rows, in one value beside the pages.
  const onboarding = { title: "welcome", steps: [{ id: "library", rows: [row] }] };
  assert.throws(() => nativeSettings(schema, pages, {}, false, new Set(), onboarding), /needs the Onboarding type/);
  schema.$defs.Onboarding = record({ title: string, steps: array(ref("OnboardingStep")) });
  schema.$defs.OnboardingStep = record({ id: string, rows: array(ref("SettingsRow")) });
  assert.match(nativeSettings(schema, pages, {}, false, new Set(), onboarding),
    /static let onboarding = Onboarding\(\s*title: "welcome",\s*steps: \[\s*OnboardingStep\(/);
  assert.match(nativeSettings(schema, pages, {}, true, new Set(), onboarding),
    /internal static readonly Onboarding Onboarding = new Onboarding\(\s*"welcome",\s*\[\s*new OnboardingStep\(/);
});

test("Swift words reject distinct ids with the same generated identifier", () => {
  assert.throws(() => swiftWords({ "en-US": { openSetting: "Open", "open-setting": "Open" } }),
    /picker word name collision/);
});

test("the options and error sections both update without replacing surrounding prose", () => {
  const folder = mkdtempSync(join(tmpdir(), "ibis-gen-test-"));
  for (const name of ["engine-contract.schema.json", "mcp-tools.json", "cli-schema.json"]) writeFileSync(join(folder, name), "{}\n");
  writeFileSync(join(folder, "cli-options.md"), "### Every option\n");
  writeFileSync(join(folder, "cli-surface.json"), '{"errors":[{"code":"not-found","exit":4}]}');
  writeNativeInputs(folder);
  const begin = "<!-- Generated by node scripts/gen.mjs from the command line's own options. -->";
  const end = "<!-- End of generated options. -->";
  const source = `# Before\n${begin}\nold\n${end}\n<!-- gen:errors -->\nold errors\n<!-- /gen:errors -->\nAfter\n`;
  try {
    const plugin = "const before = 1;\n// Generated by node scripts/gen.mjs from the catalogue's obsidian-* messages.\nold\n// End of generated words.\nconst after = 2;\n";
    const reading = (cli) => (path) => (path === OUTPUTS.obsidianPlugin ? plugin : cli);
    const files = derived(folder, reading(source));
    assert.deepEqual(Object.keys(files), Object.values(OUTPUTS), "every written file is a listed output");
    assert.match(files[OUTPUTS.obsidianPlugin], /^const before = 1;\n.*\nconst LANGUAGES = \{\n  "ar": "ar"\n\};\n/s);
    assert.match(files[OUTPUTS.obsidianPlugin], /"noMatches": "No matching references"\n  \}\n\};\n\/\/ End of generated words\.\nconst after = 2;\n$/);
    assert.equal(files["docs/cli.md"], `# Before\n${begin}\n### Every option\n${end}\n<!-- gen:errors -->\n\n| Exit | Error code |\n| --- | --- |\n| 4 | \`not-found\` |\n\n<!-- /gen:errors -->\nAfter\n`);
    assert.equal(derived(folder, reading(files["docs/cli.md"]))["docs/cli.md"], files["docs/cli.md"]);
    for (const broken of ["no markers", source.replace(end, ""), source.replace("<!-- gen:errors -->", ""), `${source}\n<!-- gen:errors -->`]) {
      assert.throws(() => derived(folder, reading(broken)), /exactly one ordered pair/);
    }
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("generation includes the native Settings words and CLI files", () => {
  const folder = mkdtempSync(join(tmpdir(), "ibis-gen-test-"));
  try {
    for (const name of ["engine-contract.schema.json", "mcp-tools.json", "cli-schema.json"]) writeFileSync(join(folder, name), "{}\n");
    writeFileSync(join(folder, "cli-options.md"), "Options\n");
    writeFileSync(join(folder, "cli-surface.json"), '{"errors":[]}');
    writeNativeInputs(folder, { "test-setting-label": "Mac label" }, { "test-setting-label": "Windows label" });
    const begin = "<!-- Generated by node scripts/gen.mjs from the command line's own options. -->";
    const end = "<!-- End of generated options. -->";
    const plugin = "// Generated by node scripts/gen.mjs from the catalogue's obsidian-* messages.\n// End of generated words.\n";
    const files = derived(folder, (path) => (path === OUTPUTS.obsidianPlugin ? plugin : `${begin}\n${end}\n<!-- gen:errors -->\n<!-- /gen:errors -->`));
    assert.deepEqual(Object.keys(files), [
      "fixtures/engine-contract.schema.json", "fixtures/mcp-tools.json", "fixtures/cli-schema.json", "fixtures/cli-surface.json",
      "native/macos/Sources/IbisNative/EngineContract.swift", "native/macos/Sources/IbisNative/PickerWords.swift",
      "native/macos/SystemWords.json", "native/macos/Sources/IbisNative/Settings/SettingsDeclaration.swift",
      "native/windows/IbisPicker/EngineContract.g.cs", "native/windows/IbisPicker/SettingsContract.g.cs",
      "native/macos/Sources/IbisNative/Picker/LayoutTokens.swift", "native/windows/IbisPicker/LayoutTokens.g.cs",
      "native/linux/src/layout_tokens.rs", "docs/cli.md", "plugins/obsidian/main.js",
    ]);
    assert.equal(files["fixtures/engine-contract.schema.json"], "{}\n");
    assert.match(files["native/macos/Sources/IbisNative/PickerWords.swift"], /\.testSettingLabel: "Mac label"/);
    assert.match(files["native/windows/IbisPicker/SettingsContract.g.cs"], /\["test-setting-label"\] = "Windows label"/);
    assert.doesNotMatch(files["native/windows/IbisPicker/SettingsContract.g.cs"], /Ibis is busy/);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("native generation uses the engine inputs alone and emits only native shell files", () => {
  const folder = mkdtempSync(join(tmpdir(), "ibis-gen-test-"));
  try {
    writeNativeInputs(folder);
    const files = derived(folder, () => assert.fail("native generation read a client file"), "native");
    assert.match(files[OUTPUTS.macLayout], /static let pickerMacWidth = 640/);
    assert.match(files[OUTPUTS.windowsLayout], /const int PickerMacWidth = 640/);
    assert.match(files[OUTPUTS.linuxLayout], /const PICKER_MAC_WIDTH: u32 = 640/);
    assert.deepEqual(Object.keys(files), [
      "native/macos/Sources/IbisNative/EngineContract.swift",
      "native/macos/Sources/IbisNative/PickerWords.swift",
      "native/macos/SystemWords.json",
      "native/macos/Sources/IbisNative/Settings/SettingsDeclaration.swift",
      "native/windows/IbisPicker/EngineContract.g.cs",
      "native/windows/IbisPicker/SettingsContract.g.cs",
      "native/macos/Sources/IbisNative/Picker/LayoutTokens.swift",
      "native/windows/IbisPicker/LayoutTokens.g.cs",
      "native/linux/src/layout_tokens.rs",
    ]);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("the Mac app offers exactly the engine's languages", () => {
  const schema = JSON.parse(readFileSync(new URL("../fixtures/cli-schema.json", import.meta.url), "utf8"));
  const find = (value) => {
    if (!value || typeof value !== "object") return undefined;
    if (value.Language?.enum) return value.Language.enum;
    for (const inner of Object.values(value)) {
      const found = find(inner);
      if (found) return found;
    }
  };
  const plist = readFileSync(new URL("../native/macos/Info.plist", import.meta.url), "utf8");
  const list = plist.match(/<key>CFBundleLocalizations<\/key>\s*<array>([\s\S]*?)<\/array>/)?.[1] ?? "";
  const offered = [...list.matchAll(/<string>([^<]+)<\/string>/g)].map((match) => match[1]);
  assert.deepEqual(offered.sort(), find(schema).map(appleLocalization).sort());
});

test("generated source shows invisible direction marks as escapes", () => {
  const marked = "‎.bib ⁨Vale⁩ ؜";
  assert.equal(escapeDirectionMarks("Words.swift", marked), "\\u{200e}.bib \\u{2068}Vale\\u{2069} \\u{061c}");
  assert.equal(escapeDirectionMarks("Words.g.cs", marked), "\\u200e.bib \\u2068Vale\\u2069 \\u061c");
  assert.equal(escapeDirectionMarks("main.js", marked), "\\u200e.bib \\u2068Vale\\u2069 \\u061c");
  assert.equal(escapeDirectionMarks("notes.md", marked), marked);
});

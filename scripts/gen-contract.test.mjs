import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { refuseFixedText } from "./gen.mjs";
import { nativeSettings } from "./gen-settings.mjs";
import { swiftBindings } from "./gen-swift.mjs";
import { csharpBindings } from "./gen-csharp.mjs";
import { checkActions, contractShapes, gtkRequests } from "./gen-contract.mjs";

test("words typed into an app instead of the shared texts are refused on every system", () => {
  const root = join(import.meta.dirname, "..");
  for (const [file, line] of [
    ["AddReference.swift", 'Text("Choose a file")'],
    ["PickerResults.cs", 'button.Content = "Try again";'],
    ["PreviewWindow.xaml", '<TextBlock Text="Nothing here"/>'],
    ["adding.rs", 'row.set_tooltip_text(Some("Try again"));'],
  ]) {
    const read = (path) => readFileSync(join(root, path), "utf8") + (path.endsWith(file) ? `\n${line}\n` : "");
    assert.throws(() => refuseFixedText(read), new RegExp(`en-US\\.ftl:\n.*${file}.*$`));
  }
});

test("each action needs exactly one handler on its own route", () => {
  const shell = { method: "sample/run", action: "sample/run" };
  const ids = ["sample", "sample/run"];
  const deadlines = { sample: 100 };
  checkActions(ids, deadlines, [shell]);
  assert.throws(() => checkActions(ids, deadlines, []), /missing handler.*sample\/run/);
  assert.throws(() => checkActions(ids, deadlines, [shell, shell]), /duplicate handler.*sample\/run/);
  assert.throws(() => checkActions(ids, deadlines, [{ ...shell, action: "sample" }]), /wrong route/);
});

test("two shell handlers cannot claim the same wire name", () => {
  const record = { title: "Empty", type: "object", additionalProperties: false };
  const row = {
    method: "example/read", turn: "read", deadline: "read", deadline_ms: 100,
    params: record, result: record, error: record,
  };
  assert.throws(() => contractShapes([row, row]), /duplicate.*example\/read/);
});

const empty = { title: "Empty", type: "object", additionalProperties: false };
const method = (name, result = empty) => ({
  method: name, turn: "read", deadline: "read", deadline_ms: 100, params: empty, result, error: empty,
});
test("GTK takes both types from the engine row and rejects unknown turns", () => {
  const row = { ...method("sample/read-page"), rust: "Page" };
  const code = gtkRequests([row]);
  assert.match(code, /request_sample_read_page.*<Page as ShellRow>::Params.*<Page as ShellRow>::Result/);
  assert.throws(() => gtkRequests([{ ...row, turn: "held" }]), /needs a turn/);
  assert.throws(() => gtkRequests([row, { ...row, method: "sample/read_page" }]), /read-page.*read_page/);
});

test("preview requests wait for the scoped completion on each desktop", () => {
  const row = { ...method("preview/page", { ...empty, title: "PreviewWireReply" }), rust: "PreviewPage" };
  assert.match(gtkRequests([row]), /impl crate::preview_client::Client/);
  assert.match(swiftBindings([row], {}, [], []), /extension PreviewClient/);
  assert.match(csharpBindings([row], [], []), /abstract class PreviewRequests/);
});

const tagged = (kind, field) => ({
  type: "object", properties: { kind: { const: kind }, [field]: { type: "string" } },
});

test("an app can read the news it subscribes to", () => {
  const news = { title: "News", oneOf: [tagged("job", "state"), tagged("search", "text")] };
  const rows = [{ ...method("sample/subscribe"), news }];
  assert.match(swiftBindings(rows, {}, [], []), /enum News: Codable/);
  assert.match(csharpBindings(rows, [], []), /JsonSerializable\(typeof\(News\)\)/);
});

for (const [language, emit] of [
  ["Swift", (rows, ids) => swiftBindings(rows, {}, [], ids)],
  ["C#", (rows, ids) => csharpBindings(rows, [], ids)],
]) {
  test(language + " keeps changes out of the reconnectable reads", () => {
    assert.throws(() => emit([{ ...method("sample/grant"), turn: "held" }], []), /needs a turn/);
    const code = emit([method("sample/read"), { ...method("sample/write"), turn: "change" }], []);
    if (language === "Swift") {
      assert.match(code, /func requestSampleRead\(_ request: Empty\) async throws -> Empty/);
      assert.match(code, /func requestSampleWrite\([^\n]+\n\s+try await sendChange\(/);
    } else {
      assert.match(code, /Task<Empty> SampleReadAsync\(this PickerEngine client, Empty request,/);
      assert.match(code, /new\("sample\/write", false,/);
      assert.match(code, /Task<Empty> SampleWriteAsync\(/);
    }
  });

  test(language + " refuses names that meet after conversion in the same scope", () => {
    const names = ["read-page", "read_page"];
    const collision = /read-page.*read_page|read_page.*read-page/;
    assert.throws(() => emit(names.map((name) => method("sample/" + name)), []), collision);
    assert.throws(() => emit([method("sample")], names), collision);
    for (const shape of [
      { type: "string", enum: names },
      { type: "object", properties: Object.fromEntries(names.map((key) => [key, { type: "string" }])) },
      { oneOf: names.map((name) => tagged(name, "value")) },
    ]) {
      assert.throws(() => emit([method("sample", { title: "Reply", ...shape })], []), collision);
    }
    const reply = (field) => method("sample", { title: "Reply", oneOf: [
      tagged("first", "read-page"), tagged("second", field),
    ] });
    assert.doesNotThrow(() => emit([reply("read-page")], []));
    // Swift shares one CodingKeys across the cases. C# emits separate records.
    if (language === "Swift") assert.throws(() => emit([reply("read_page")], []), collision);
  });
}

test("generated type names cannot shadow contract types", () => {
  const schema = (title) => method("sample/read", {
    title, type: "object", properties: {}, $defs: { Mode: { type: "string", enum: ["one"] } },
  });
  assert.throws(() => csharpBindings([schema("ModeConverter")], [], []), /ModeConverter/);
  assert.throws(() => swiftBindings([schema("SampleReadMethod")], {}, [], []), /SampleReadMethod/);
});

test("settings declarations reject duplicate field, case and page accessor names", () => {
  for (const windows of [false, true]) {
    const keys = ["read-page", "read_page"];
    const root = { title: "SettingsPage", type: "object", properties: {
      id: { type: "string" }, groups: { type: "array", items: { type: "string" } },
    } };
    for (const choice of [
      { type: "string", enum: keys },
      { type: "object", properties: Object.fromEntries(keys.map((key) => [key, { type: "string" }])) },
      { oneOf: keys.map((key) => tagged(key, "value")) },
    ]) {
      assert.throws(() => nativeSettings({ ...root, $defs: { Choice: choice } }, [], {}, windows), /read-page.*read_page/);
    }
    if (!windows) {
      const pages = keys.map((id) => ({ id, groups: [] }));
      assert.throws(() => nativeSettings(root, pages, {}), /read-page-page.*read_page-page/);
    }
  }
});

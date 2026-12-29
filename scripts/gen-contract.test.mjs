import assert from "node:assert/strict";
import test from "node:test";
import { nativeSettings } from "./gen-settings.mjs";
import { swiftBindings } from "./gen-swift.mjs";
import { csharpBindings } from "./gen-csharp.mjs";
import { checkActions, contractShapes, gtkRequests } from "./gen-contract.mjs";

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
test("GTK takes both types from the engine row and never sends a held turn as an ordinary call", () => {
  const row = { ...method("sample/read-page"), rust: "Page" };
  const code = gtkRequests([row, { ...method("sample/grant"), rust: "Grant", turn: "held" }]);
  assert.match(code, /request_sample_read_page.*<Page as ShellRow>::Params.*<Page as ShellRow>::Result/);
  assert.doesNotMatch(code, /Grant/);
  assert.throws(() => gtkRequests([row, { ...row, method: "sample/read_page" }]), /read-page.*read_page/);
});

test("the disconnected receipt uses the engine's word for each observed effect", () => {
  const rows = [{ ...method("picker/delivery-receipt"), minimum: [
    [{ outcome: "unknown", uncertainty: "ctrl-held" }, "releaseControl", false],
    [{ outcome: "destination-sent", send: "unconfirmed", copied: false }, "checkDocument", false],
    [{ outcome: "stopped" }, "stopped", true],
  ] }];
  assert.match(swiftBindings(rows, {}, [], []), /unknown\(\.ctrlHeld\).*releaseControl/);
  assert.match(swiftBindings(rows, {}, [], []), /case \.stopped: true/);
  assert.match(csharpBindings(rows, [], []), /effect is DeliveryEffectStopped, true/);
  assert.match(csharpBindings(rows, [], []), /DestinationSend.Unconfirmed.*false.*checkDocument/);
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
  const code = swiftBindings([{ ...method("sample/subscribe"), news }], {}, [], []);
  assert.match(code, /enum News: Codable/);
});

for (const [language, emit] of [
  ["Swift", (rows, ids) => swiftBindings(rows, {}, [], ids)],
  ["C#", (rows, ids) => csharpBindings(rows, [], ids)],
]) {
  test(language + " emits a typed call for an ordinary turn and keeps grants out of it", () => {
    const code = emit([method("sample/read"), { ...method("sample/write"), turn: "held" }], []);
    if (language === "Swift") {
      assert.match(code, /func requestSampleRead\(_ request: Empty\) async throws -> Empty/);
      assert.doesNotMatch(code, /func requestSampleWrite/);
    } else {
      assert.match(code, /Task<Empty> SampleReadAsync\(this PickerEngine client, Empty request,/);
      assert.doesNotMatch(code, /SampleWriteAsync/);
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

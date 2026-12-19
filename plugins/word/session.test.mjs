// The Word pane's picker session against invented replies only.
import assert from "node:assert/strict";
import { test } from "node:test";
import { engineCall } from "./client.mjs";
import { deadlineMs } from "./deadlines.generated.mjs";
import { pickerEdit, pickerSession } from "./session.mjs";

test("Tab stages a completed search and Shift+Return only toggles a highlighted work", () => {
  const toggle = { id: "toggle", enabled: false, keys: [{ key: "Return", modifiers: ["shift"] }] };
  const screen = { typed_add: { key: "Tab", modifiers: [] }, actions: [toggle] };
  const tab = { key: "Tab", shiftKey: false, ctrlKey: false, altKey: false, metaKey: false };
  const enter = { ...tab, key: "Enter" };
  assert.equal(pickerEdit(tab, screen, "vale p12;"), "add");
  assert.equal(pickerEdit(tab, screen, " "), null);
  assert.equal(pickerEdit(tab, { actions: [] }, "missing"), null);
  assert.equal(pickerEdit({ ...tab, shiftKey: true }, screen, "vale"), null);
  assert.equal(pickerEdit(enter, screen, "vale"), null);
  assert.equal(pickerEdit({ ...enter, shiftKey: true }, screen, "vale;"), "disabled");
  toggle.enabled = true;
  assert.equal(pickerEdit({ ...enter, shiftKey: true }, screen, "vale; fen"), "toggle-highlighted");
});

const opening = (condition, revision, state = { revision }) => ({ revision, state, libraries: [{ condition }] });

test("adjacent typing coalesces without crossing an action or losing moves", async () => {
  const sent = [];
  const open = Promise.withResolvers();
  const call = async (_, { frame }) => {
    if (frame.method === "library/open") await open.promise;
    else sent.push(frame.params);
    const result = frame.method === "library/open" ? opening("ready", 1) : { revision: frame.id };
    return { jsonrpc: "2.0", id: frame.id, result };
  };
  const session = pickerSession(() => ({}), call, "unavailable");
  const pending = [
    session.open(), session.type("v"), session.type("vale"), session.act({ intent: "add" }),
    session.type("f"), session.type("fen"), session.act({ intent: "move", step: -1 }),
    session.act({ intent: "move", step: 1 }),
  ];
  open.resolve();
  await Promise.all(pending);
  assert.deepEqual(sent, [
    { intent: "type", query: "vale" }, { intent: "add" }, { intent: "type", query: "fen" },
    { intent: "move", step: -1 }, { intent: "move", step: 1 },
  ]);
});

test("typing over selected text cannot replace the query a queued edit acts on", async () => {
  const sent = [];
  const call = async (_, { frame }) => {
    if (frame.method === "picker/act") sent.push(frame.params);
    const result = sent.length ? { revision: sent.length + 1 } : opening("ready", 1);
    return { jsonrpc: "2.0", id: frame.id, result };
  };
  const session = pickerSession(() => ({}), call, "unavailable");
  await Promise.all([
    session.type("v"), session.type("vale"), session.act({ intent: "move", step: 1 }),
    session.act({ intent: "toggle-highlighted" }), session.type("fen"),
  ]);
  assert.deepEqual(sent, [
    { intent: "type", query: "vale" }, { intent: "move", step: 1 },
    { intent: "toggle-highlighted" }, { intent: "type", query: "fen" },
  ]);
});

test("typing continues while a single subscription carries the opening", async () => {
  const sent = [];
  const change = Promise.withResolvers();
  const rendered = Promise.withResolvers();
  const call = async (_, { frame, libraryChanged }) => {
    if (libraryChanged) {
      sent.push(libraryChanged);
      return change.promise;
    }
    sent.push(frame.method);
    return { jsonrpc: "2.0", id: frame.id, result: frame.method === "picker/act" ? { query: "vale", revision: 2 } : opening("loading", 1) };
  };
  const session = pickerSession(() => ({}), call, "unavailable");
  session.onLibraryChange(rendered.resolve, rendered.reject);
  assert.deepEqual(await session.open(), { revision: 1 });
  assert.deepEqual(await session.type("vale"), { query: "vale", revision: 2 });
  change.resolve({ method: "ibis/libraryChanged", params: opening("ready", 1, { query: "vale", revision: 3 }) });
  assert.deepEqual(await rendered.promise, { query: "vale", revision: 3 });
  assert.deepEqual(sent, ["library/open", 1, "picker/act"]);
});

test("a superseded subscription cannot redraw over the new library", async () => {
  const first = Promise.withResolvers();
  const shown = [];
  const call = async (_, { frame, libraryChanged }) => {
    if (libraryChanged) return first.promise;
    return { jsonrpc: "2.0", id: frame.id, result: frame.id === 1 ? opening("loading", 1) : opening("missing", 2) };
  };
  const session = pickerSession(() => ({}), call, "unavailable");
  session.onLibraryChange((state) => shown.push(state), assert.fail);
  await session.open();
  assert.deepEqual(await session.reopen(), { revision: 2 });
  first.resolve({ method: "ibis/libraryChanged", params: opening("ready", 1) });
  await new Promise(setImmediate);
  assert.deepEqual(shown, []);
});

test("the library subscription has no RPC turn deadline", async () => {
  const frame = { method: "ibis/libraryChanged", params: opening("ready", 1) };
  const { answer } = await engineCall("picker", { libraryChanged: 1 }, async (signal) => {
    assert.equal(signal, undefined);
    return { json: async () => frame };
  }, "unavailable");
  assert.deepEqual(answer, frame);
});

test("the pane releases the turn before writing, then reports the same delivery", async () => {
  for (const outcome of ["word-inserted", "write-failed", "unknown"]) {
    const events = [];
    const call = async (_, { frame, acknowledge }) => {
      events.push(acknowledge ?? frame.method);
      if (acknowledge) return null;
      if (frame.method === "picker/delivery-receipt") {
        assert.equal(frame.params.delivery, "a".repeat(32));
        assert.deepEqual(frame.params.effect, outcome === "unknown"
          ? { outcome, uncertainty: "word-field" } : { outcome });
      }
      const result = frame.method === "library/open" ? opening("ready", 1) : { word: {} };
      return { jsonrpc: "2.0", id: frame.id, result };
    };
    const session = pickerSession(() => ({ language: "en-US" }), call, "unavailable");
    const sent = session.deliver({ delivery: "a".repeat(32) }, async (_, beginWrite) => {
      events.push("insert");
      if (outcome !== "write-failed") beginWrite();
      if (outcome !== "word-inserted") throw new Error("write did not finish");
    });
    if (outcome !== "word-inserted") await assert.rejects(sent, /write did not finish/);
    else await sent;
    assert.deepEqual(events, ["library/open", "picker/deliver", "held", "insert", "picker/delivery-receipt"]);
  }
});

test("a change with a mismatched reply id is never repeated", async () => {
  const events = [];
  const call = async (_, { frame }) => {
    events.push(frame.method);
    return { jsonrpc: "2.0", id: 1, result: opening("ready", 1) };
  };
  const session = pickerSession(() => ({}), call, "unavailable");
  await assert.rejects(session.act({ intent: "add" }), { code: "invalid-frame" });
  assert.deepEqual(events, ["library/open", "picker/act"]);
});

test("the grant and held write each spend one deadline, including their final frame", async () => {
  let clock = 0;
  const budgets = {};
  const call = async (_, { frame, acknowledge }, budget) => {
    budgets[acknowledge ?? frame.method] = budget;
    clock += 25;
    if (acknowledge) return null;
    return { jsonrpc: "2.0", id: frame.id, result: frame.method === "library/open" ? opening("ready", 1) : { word: {} } };
  };
  const session = pickerSession(() => ({ language: "en-US" }), call, "unavailable", { now: () => clock });
  await session.deliver({ delivery: "b".repeat(32) }, async (_, beginWrite) => { beginWrite(); clock += 100; });
  assert.equal(budgets.held, deadlineMs["picker/deliver"] - 25);
  assert.equal(budgets["picker/delivery-receipt"], deadlineMs["picker/delivery-receipt"] - 125);
  let writes = 0;
  delete budgets["picker/delivery-receipt"];
  await assert.rejects(session.deliver({ delivery: "c".repeat(32) }, async (_, beginWrite) => {
    beginWrite();
    writes += 1;
    clock += deadlineMs["picker/delivery-receipt"];
  }), { code: "timed-out" });
  await assert.rejects(session.deliver({ delivery: "d".repeat(32) }, async (_, beginWrite) => {
    clock += deadlineMs["picker/delivery-receipt"];
    beginWrite();
    writes += 1;
  }), { code: "timed-out" });
  assert.equal(writes, 1);
  assert.equal(budgets["picker/delivery-receipt"], undefined);
});

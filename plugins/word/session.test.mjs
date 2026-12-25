// The Word pane's picker session against invented replies only.
import assert from "node:assert/strict";
import { test } from "node:test";
import { deadlineMs } from "./deadlines.generated.mjs";
import { replacesAdjacentPickerInput } from "./picker-inputs.generated.mjs";
import { cardLead, citesCard, copyText, resultKey, watchQuery, paneRequest, addsReference, pickerSession } from "./session.mjs";

test("Shift+Return adds, and Tab and Return keep their own jobs", () => {
  const screen = { add_key: { key: "Return", modifiers: ["shift"] } };
  const enter = { key: "Enter", shiftKey: true, ctrlKey: false, altKey: false, metaKey: false };
  assert.ok(addsReference(enter, screen));
  assert.ok(!addsReference({ ...enter, isComposing: true }, screen));
  assert.ok(!addsReference({ ...enter, shiftKey: false }, screen));
  assert.ok(!addsReference({ ...enter, ctrlKey: true }, screen));
  assert.ok(!addsReference({ ...enter, key: "Tab", shiftKey: false }, screen));
  assert.ok(!addsReference(enter, {}), "Commands add nothing");
});

test("Shift+Return while a search is delayed stages just the new result once", async () => {
  const delay = Promise.withResolvers();
  const staged = [];
  let highlight = "vale";
  const session = pickerSession(() => ({}), async (_, { frame }) => {
    if (frame.method === "library/open") return { jsonrpc: "2.0", id: frame.id, result: opening("ready", 1) };
    if (frame.params.intent === "type") {
      await delay.promise;
      highlight = frame.params.query;
    } else if (frame.params.intent === "add") staged.push(highlight);
    return { jsonrpc: "2.0", id: frame.id, result: { revision: frame.id } };
  }, "unavailable");
  await session.open();
  const search = session.type("fen");
  const add = session.act({ intent: "add" });
  delay.resolve();
  await Promise.all([search, add]);
  assert.deepEqual(staged, ["fen"]);
});

test("a refused search cancels the queued Add without replaying it on the old selection", async () => {
  const sent = [];
  const session = pickerSession(() => ({}), async (_, { frame }) => {
    if (frame.method === "library/open") return { jsonrpc: "2.0", id: frame.id, result: opening("ready", 1) };
    sent.push(frame.params.intent);
    if (frame.params.query === "refused") throw Error("refused");
    return { jsonrpc: "2.0", id: frame.id, result: { revision: frame.id } };
  }, "unavailable");
  const results = await Promise.allSettled([session.type("refused"), session.act({ intent: "add" })]);
  assert.deepEqual(results.map(r => r.status), ["rejected", "rejected"]);
  await session.type("fen");
  await session.act({ intent: "add" });
  assert.deepEqual(sent, ["type", "type", "add"]);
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
    session.act({ intent: "add" }), session.type("fen"),
  ]);
  assert.deepEqual(sent, [
    { intent: "type", query: "vale" }, { intent: "move", step: 1 },
    { intent: "add" }, { intent: "type", query: "fen" },
  ]);
});

test("one stream stays idle, delivers split frames and ignores superseded openings", async () => {
  const sent = [], shown = [];
  let stream;
  const body = new ReadableStream({ start(controller) { stream = controller; } });
  const call = async (_, { frame }) => {
    sent.push(frame.method);
    const result = frame.method === "library/open" ? opening("loading", frame.id) : { revision: frame.id };
    return { jsonrpc: "2.0", id: frame.id, result };
  };
  const session = pickerSession(() => ({}), call, "unavailable", {
    follow: async () => { sent.push("stream"); return new Response(body); },
  });
  session.onLibraryChange(value => shown.push(value), assert.fail);
  await session.open();
  await session.type("vale");
  await new Promise(setImmediate);
  assert.deepEqual(sent, ["library/open", "stream", "picker/act"]);
  const push = (event, sequence) => {
    const bytes = new TextEncoder().encode(JSON.stringify({ epoch: 1, sequence, event }) + "\n");
    stream.enqueue(bytes.slice(0, 5));
    stream.enqueue(bytes.slice(5));
  };
  push({ kind: "opened", opening: opening("ready", 1, { revision: 3, query: "valé" }) }, 1);
  await new Promise(setImmediate);
  assert.deepEqual(shown, [{ revision: 3, query: "valé" }]);
  // The citation the rows left pending arrives by itself; an older one never replaces newer rows.
  push({ kind: "picker", state: { revision: 4 } }, 2);
  push({ kind: "picker", state: { revision: 2 } }, 3);
  await new Promise(setImmediate);
  assert.deepEqual(shown.map(({ revision }) => revision), [3, 4]);
  await session.reopen();
  push({ kind: "opened", opening: opening("ready", 1, { revision: 5 }) }, 4);
  push({ kind: "word-suggestion", opening: 1 }, 5);
  await new Promise(setImmediate);
  assert.equal(shown.length, 2);
  assert.deepEqual(sent, ["library/open", "stream", "picker/act", "library/open"]);
  push({ kind: "word-suggestion", opening: 3 }, 6);
  await new Promise(setImmediate);
  assert.equal(sent.filter(method => method === "picker/act").length, 2);
  assert.equal(shown.at(-1).revision, 4);
  session.close();
});

test("a Docs sidebar never asks for a Word suggestion", async () => {
  const sent = [];
  const call = async (_, { frame }) => {
    sent.push(frame.method);
    return { jsonrpc: "2.0", id: frame.id, result: opening("ready", 1) };
  };
  const event = { kind: "word-suggestion", opening: 1 };
  const body = new ReadableStream({ start(stream) {
    stream.enqueue(new TextEncoder().encode(JSON.stringify({ epoch: 1, sequence: 1, event }) + "\n"));
  } });
  const session = pickerSession(() => ({}), call, "unavailable", {
    follow: async () => new Response(body), suggestions: false,
  });
  await session.open();
  await new Promise(setImmediate);
  session.close();
  assert.deepEqual(sent, ["library/open"]);
});

test("an Ibis that stops is told in the pane's words, never the browser's", async () => {
  const call = async (_, { frame }) => ({ jsonrpc: "2.0", id: frame.id, result: opening("ready", 1) });
  const broken = new ReadableStream({ start: (stream) => stream.error(new TypeError("network error")) });
  for (const follow of [async () => new Response(broken), async () => { throw new TypeError("Failed to fetch"); }]) {
    const session = pickerSession(() => ({}), call, "Ibis is not open", { follow });
    const told = new Promise((done) => session.onLibraryChange(() => {}, done));
    await session.open();
    assert.equal((await told).message, "Ibis is not open");
  }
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
    if (outcome === "unknown") await assert.rejects(sent, { unconfirmed: true });
    else if (outcome === "write-failed") await assert.rejects(sent, /write did not finish/);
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
  }), { code: "timed-out", unconfirmed: true });
  await assert.rejects(session.deliver({ delivery: "d".repeat(32) }, async (_, beginWrite) => {
    clock += deadlineMs["picker/delivery-receipt"];
    beginWrite();
    writes += 1;
  }), { code: "nothing-added" });
  assert.equal(writes, 1);
  assert.equal(budgets["picker/delivery-receipt"], undefined);
});

test("a citation that takes too long writes nothing, says so and stays in the picker", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let clock = 0;
  const opened = [];
  const receipts = [];
  const call = async (_, { session, frame, acknowledge }) => {
    if (acknowledge) return null;
    if (frame.method === "library/open") opened.push(session);
    if (frame.method === "picker/delivery-receipt") receipts.push(frame.params.effect);
    return { jsonrpc: "2.0", id: frame.id, result: frame.method === "library/open" ? opening("ready", 1) : { word: {} } };
  };
  const session = pickerSession(() => ({ language: "en-US" }), call, "unavailable", { now: () => clock });
  let formatted;
  let late;
  const started = Promise.withResolvers();
  const sent = session.deliver({ delivery: "e".repeat(32) }, async (_, beginWrite) => {
    started.resolve();
    await new Promise((resolve) => { formatted = resolve; });
    try {
      beginWrite();
      late = "written";
    } catch (error) {
      late = error.code;
      throw error;
    }
  });
  const refused = assert.rejects(sent, { code: "nothing-added" });
  await started.promise;
  // The timer can fire a moment before the clock agrees that the time is over.
  t.mock.timers.tick(deadlineMs["picker/delivery-receipt"]);
  await refused;
  assert.deepEqual(receipts, [{ outcome: "write-failed" }]);
  formatted();
  await new Promise(setImmediate);
  assert.equal(late, "timed-out");
  // The next try goes to the same session, which still holds the citation.
  await session.act({ intent: "enter" });
  assert.equal(opened.length, 1);
});

test("RPC and the change stream cannot follow redirects or leave the pane origin", (t) => {
  const controller = new AbortController();
  t.mock.method(globalThis, "fetch", (url, options) => ({ url, options }));
  for (const method of ["picker", "changes"]) {
    const params = { session: "invented-pane" };
    const { url, options } = paneRequest("invented-server", method, params, controller.signal);
    assert.equal(url, "/rpc");
    assert.equal(options.mode, "same-origin");
    assert.equal(options.redirect, "error");
    assert.equal(options.signal, controller.signal);
    assert.equal(options.headers["x-ibis-server"], "invented-server");
    assert.deepEqual(JSON.parse(options.body), { method, params });
  }
});

test("result navigation leaves composition, native Copy and Office Undo alone", () => {
  for (const [event, action] of [
    [{ key: "ArrowDown" }, { intent: "move", step: 1, shown: 17 }],
    [{ key: "ArrowUp" }, { intent: "move", step: -1, shown: 17 }],
    [{ key: "ArrowUp", shiftKey: true }, null],
    [{ key: "Enter" }, "choose"], [{ key: "Enter", repeat: true }, null],
    [{ key: "Enter", altKey: true }, null], [{ key: "F10", shiftKey: true, isComposing: true }, null],
    [{ key: "Escape", keyCode: 229 }, null], [{ key: "F10", shiftKey: true }, "commands"],
    [{ key: "Enter", isComposing: true }, null], [{ key: "ArrowUp", keyCode: 229 }, null],
    [{ key: "z", metaKey: true }, null], [{ key: "z", ctrlKey: true }, null],
    [{ key: "c", ctrlKey: true }, null], [{ key: "c", metaKey: true }, null],
  ]) assert.deepEqual(resultKey(event, 17), action);
});

test("Command and Ctrl with Return open the paper once and never reach Word", () => {
  for (const [held, action] of [
    [{ ctrlKey: true }, "open"], [{ metaKey: true }, "open"],
    [{ ctrlKey: true, repeat: true }, "nothing"], [{ metaKey: true, repeat: true }, "nothing"],
    [{ ctrlKey: true, shiftKey: true }, "nothing"], [{ ctrlKey: true, altKey: true }, null],
    [{ ctrlKey: true, isComposing: true }, null],
  ]) assert.equal(resultKey({ key: "Enter", ...held }), action, JSON.stringify(held));
});

test("a passage just highlighted in Zotero is what Return cites until the person chooses something else", () => {
  let time = 0;
  const vale = { item: { key: "vale" }, page: "p. 42", excerpt: "An invented passage" };
  const fen = { ...vale, item: { key: "fen" } };
  const state = { query: "", citation: [{ added: false }], suggestion: vale };
  const look = (card, change) => {
    const leads = card.show({ ...state, ...change });
    time += 1000;
    return leads;
  };

  const lead = cardLead(() => time);
  assert.equal(look(lead, { suggestion: null }), false);
  assert.equal(look(lead), true);
  assert.equal(lead.take(), vale);
  assert.equal(lead.take(), null, "one press cites it once");
  lead.renew();
  assert.equal(look(lead), false, "the same card does not come back to the top");
  assert.equal(look(lead, { suggestion: fen }), true);

  // An arrow, typing or a click on a row.
  lead.end();
  assert.equal(look(lead, { suggestion: fen }), false);
  assert.equal(lead.take(), null);
  assert.equal(look(lead, { suggestion: vale }), false, "a later card leaves a chosen row chosen");

  for (const change of [{ query: "fen" }, { citation: [{ added: true }] }, { suggestion: null }]) {
    const other = cardLead(() => time);
    assert.equal(look(other), true);
    assert.equal(look(other, change), false, JSON.stringify(change));
    assert.equal(other.take(), null);
  }
});

test("a card that came up as Return was pressed goes in only with the next press, and nothing in its place", () => {
  let time = 1000;
  const card = { item: { key: "vale" }, page: "p. 42", excerpt: "An invented passage" };
  const state = { query: "", citation: [], suggestion: null };
  const lead = cardLead(() => time);
  lead.show(state);
  time += 5000;
  assert.equal(lead.show({ ...state, suggestion: card }), true);
  time += 100;
  assert.equal(lead.take(), undefined);
  time += 400;
  assert.equal(lead.take(), card);

  // The engine may hold a newer card than the one on screen.
  const cites = (key, value) => citesCard({ citation: [
    { added: false, row: { id: card.item }, details: {} },
    { added: true, row: { id: { key } }, details: value ? { locator: { term: "page", value } } : {} },
  ] }, card);
  assert.equal(cites("vale", "42"), true);
  assert.equal(cites("vale", "2"), false);
  assert.equal(cites("vale", null), false);
  assert.equal(cites("fen", "42"), false);
  assert.equal(citesCard({ citation: [] }, card), false);
});

test("search only receives the committed IME text in either WebView event order", () => {
  const input = { value: "か" }, sent = [];
  watchQuery(input, () => sent.push(input.value));
  input.oninput({ isComposing: true });
  input.value = "海";
  input.oncompositionend();
  input.oninput({ isComposing: false });
  input.value = "海岸";
  input.oninput({ isComposing: true });
  input.oncompositionend();
  assert.deepEqual(sent, ["海", "海岸"]);
});

test("only an explicit Copy writes, with the engine reply for the shown revision", async (t) => {
  const calls = [];
  const session = pickerSession(() => ({}), async (_, { frame }) => {
    calls.push(frame.params);
    const result = frame.method === "library/open" ? opening("ready", 1) :
      { revision: frame.id, effect: { effect: "copy-citation", content: { text: "Vale (2026)" } } };
    return { id: frame.id, jsonrpc: "2.0", result };
  }, "unavailable");
  await session.open();
  const item = { key: "invented" };
  const request = () => session.rowAction(1, item, "copy-citation");
  const writes = [];
  globalThis.ClipboardItem = class { constructor(data) { return data; } };
  navigator.clipboard = { write: async ([data]) => writes.push(await (await data["text/plain"]).text()) };
  t.after(() => { delete globalThis.ClipboardItem; delete navigator.clipboard; });
  const copy = request();
  assert.deepEqual(writes, []);
  await copyText(copy.then(state => state.effect.content.text), "denied");
  assert.deepEqual(writes, ["Vale (2026)"]);
  await assert.rejects(request(), /unavailable/);
  assert.deepEqual(calls, [{}, { intent: "row-action", item, action: "copy-citation" }]);
});

test("locator typing only replaces edits of the same bound citation row", () => {
  const target = { index: 1, item: { library: "invented", key: "vale" }, occurrence: 4, revision: 9 };
  const edit = { intent: "details", target };
  assert.ok(replacesAdjacentPickerInput(edit, structuredClone(edit)));
  for (const change of [{ index: 0 }, { occurrence: 3 }, { revision: 8 }, { item: { ...target.item, key: "fen" } }]) {
    assert.equal(replacesAdjacentPickerInput(edit, { ...edit, target: { ...target, ...change } }), false);
  }
});

// The Word pane's picker session against invented replies only.
import assert from "node:assert/strict";
import { test } from "node:test";
import { leftToSettle } from "./client.mjs";
import { resultKey, watchQuery, paneRequest, pickerSession } from "./session.mjs";

test("a finished write says everything it left, in one order", () => {
  const say = { edited: count => `edited ${count}`, held: count => `held ${count}`, list: () => "list", library: () => "library" };
  assert.deepEqual(leftToSettle({ kept: [] }, say), []);
  assert.deepEqual(leftToSettle({
    warning: "warning", stale: "stale", unresolved: "unresolved", listKept: true, outdated: true,
    kept: [{ id: "1", reason: "edited" }, { id: "2", reason: "edited" }, { id: "3", reason: "held" }],
  }, say), ["warning", "edited 1", "stale", "held 1", "list", "library", "unresolved"]);
  assert.deepEqual(leftToSettle({ listKept: true, kept: [{ id: "1", reason: "edited" }] }, say), ["list"]);
});

test("press keeps the drawing of the key and a repeated task writes once", async () => {
  const frames = [], drawn = [], written = [];
  let push;
  const body = new ReadableStream({start(controller) {
    push = event => controller.enqueue(new TextEncoder().encode(JSON.stringify(event) + "\n"));
  }});
  const picker = pickerSession(() => ({}), async (_, {frame}) => {
    frames.push(frame);
    return {jsonrpc:"2.0", id:frame.id, result:{revision:7}};
  }, "offline", {follow: async () => ({ok:true,body})});
  picker.watch({draw: scene => drawn.push(scene), failed: assert.fail,
    write: async (delivery,begin) => { begin(); written.push(delivery.text); }});
  await picker.open();
  const scene = number => ({kind:"scene",scene:{number,opening:7,field:{}}});
  push(scene(1));
  await new Promise(setImmediate);
  await picker.type("Tide");
  push(scene(2));
  await picker.press(drawn[0], {touch:"button",id:"cite"});
  const task = {kind:"task",task:{opening:7,id:"first",task:{task:"deliver",delivery:{word:{},text:"Tide"}}}};
  push(task);
  push(task);
  await new Promise(setImmediate);
  assert.deepEqual(written, ["Tide"]);
  assert.deepEqual(frames.map(f => f.method), ["library/open","picker/typed","picker/press","picker/done"]);
  assert.equal(frames[2].params.scene, 1);
  assert.deepEqual(frames[3].params, {id:"first",outcome:{outcome:"delivered",effect:{outcome:"word-inserted"}}});
  picker.close();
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
    [{ key: "ArrowDown" }, { touch: "move", steps: 1 }],
    [{ key: "ArrowUp" }, { touch: "move", steps: -1 }],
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

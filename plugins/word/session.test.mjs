// The Word pane's picker session against invented replies only.
import assert from "node:assert/strict";
import { test } from "node:test";
import { leftToSettle, located, referenceDetails } from "./client.mjs";
import { numberedRows, sceneKey, watchQuery, pickerSession } from "./scene.mjs";
import { paneCommands, paneRequest } from "./session.mjs";

test("Word and Docs keep the original citation details when changing a numeric page", () => {
  const item = { locator: 0, label: "page", prefix: "see ", suffix: " n.", suppressAuthor: true };
  const was = referenceDetails(item);
  assert.deepEqual(was.locator, { term: "page", value: "0" });
  assert.deepEqual(located({ items: [item] }, 0, null), [
    { kept: { index: 0, was, now: { locator: null, prefix: "see ", suffix: " n.", form: "year-only" } } },
  ]);
});

test("a pending editor command blocks double submission and releases the pane on failure", async () => {
  const failed = [], target = new Map();
  const node = { setAttribute: target.set.bind(target), removeAttribute: target.delete.bind(target) };
  const commands = paneCommands(() => {}, error => failed.push(error));
  const first = commands.run(node, async () => { throw Error("unconfirmed"); });
  assert.equal(target.get("aria-busy"), "true");
  await commands.run(node, () => assert.fail("duplicate submission"));
  await first;
  assert.equal(commands.revision, 1);
  assert.equal(commands.busy, false);
  assert.equal(target.size, 0);
  assert.deepEqual(failed.map(error => error.message), ["unconfirmed"]);
});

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

test("Return follows the visible binding, never a question, composition or held key", () => {
  const enter = {key:"Enter"};
  const add = {id:"finish-details", keys:[{key:"Return", modifiers:["shift"]}]};
  const insert = {id:"cite", keys:[{key:"Return", modifiers:[]}]};
  assert.equal(sceneKey(enter,[insert]), insert);
  assert.equal(sceneKey({...enter,shiftKey:true},[insert,add]), add);
  for (const guard of [{repeat:true},{ctrlKey:true},{isComposing:true},{keyCode:229},{altKey:true}])
    assert.equal(sceneKey({...enter,...guard},[insert,add]), undefined);
  assert.equal(sceneKey(enter,[{id:"enable-online",keys:[]}]), undefined);
  assert.equal(sceneKey(enter,[{...insert,off:"waiting"}]), undefined);
  const zoom = {id:"larger", keys:[{key:"+", modifiers:["control"]}]};
  assert.equal(sceneKey({key:"+",ctrlKey:true,shiftKey:true},[zoom]), zoom);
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

function paneSession(write, {refuse = false, failed = assert.fail, draw: redraw = () => {}} = {}) {
  let push;
  const body = new ReadableStream({start(controller) {
    push = event => controller.enqueue(new TextEncoder().encode(JSON.stringify(event) + "\n"));
  }});
  const receipts = [];
  const pane = pickerSession(() => ({}), async (_, {frame}) => {
    if (frame.method === "picker/done") {
      receipts.push(frame.params.outcome.effect ?? frame.params.outcome);
      if (refuse) throw Error("refused");
    }
    return {jsonrpc:"2.0", id:frame.id, result:{revision:1, scene:3}};
  }, "offline", {follow: async () => ({ok:true,body})});
  pane.watch({draw:redraw, failed, write});
  const press = () => pane.act({opening:1, number:1}, {touch:"button",id:"cite"});
  const draw = (number, state) => push({kind:"scene", scene:{opening:1, number, pane:state, field:{}}});
  const task = (task = {task:"deliver",delivery:{word:{}}}) => push({kind:"task", task:{opening:1, id:"first", task}});
  return {pane, press, draw, task, receipts};
}

test("Insert waits through the task and its receipt, even when an earlier drawing is still in flight", async () => {
  const written = Promise.withResolvers();
  const {pane, press, draw, task, receipts} = paneSession(async (_, begin, pressed) => {
    assert.equal(pressed.number, 1, "delivery keeps the citation and warnings the person saw");
    begin();
    await written.promise;
  });
  await pane.open();
  let busy = true;
  const done = press().finally(() => { busy = false; });
  draw(2);
  draw(3, "pending");
  await new Promise(setImmediate);
  assert.ok(busy);
  await assert.rejects(press(), /offline/);
  task();
  await new Promise(setImmediate);
  assert.ok(busy);
  written.resolve();
  await new Promise(setImmediate);
  assert.deepEqual(receipts, [{outcome:"word-inserted"}]);
  assert.ok(busy);
  draw(4);
  await done;
  assert.equal(busy, false);
  pane.close();
});

test("a refused press ends without a task", async () => {
  const {pane, press, draw} = paneSession(assert.fail);
  await pane.open();
  const done = press();
  draw(3, "pending");
  draw(4);
  assert.equal((await done).number, 4);
  pane.close();
});

test("an expired Word write cannot start late and a write already begun stays uncertain", async t => {
  t.mock.timers.enable({apis:["setTimeout"]});
  for (const started of [false, true]) {
    let late;
    const {pane, press, draw, task, receipts} = paneSession(async (_, begin) => {
      late = begin;
      if (started) begin();
      await new Promise(() => {});
    });
    await pane.open();
    const done = press();
    draw(3, "pending");
    task();
    await new Promise(setImmediate);
    t.mock.timers.tick(19000);
    await new Promise(setImmediate);
    assert.throws(late, {code:"timed-out"});
    assert.equal(receipts[0].outcome, started ? "unknown" : "write-failed");
    draw(4);
    await assert.rejects(done, started ? {unconfirmed:true} : {code:"nothing-added"});
    pane.close();
  }
});


test("only fully visible references in a settled drawing take numbered keys", () => {
  const keys = [{key:"1"}, {key:"2"}];
  const scene = {field:{typed:4}, buttons:[{id:"cite-row",keys}], row_menus:[{rows:[0,2,3,4]}]};
  const rows = [-1,1,2,3,4].map(top => ({getBoundingClientRect:()=>({top,bottom:top+1})}));
  const read = typed => numberedRows(scene,typed,{top:0,bottom:4.5},rows).map(n => [n.row,n.chord.key]);
  assert.deepEqual(read(4), [[2,"1"],[3,"2"]]);
  assert.deepEqual(read(5), []);
  scene.searching = true;
  assert.deepEqual(read(4), []);
});

test("a missing handler cannot report that a task succeeded", async () => {
  for (const item of [{task:"chosen", works:[]}, {task:"close"}, {task:"save-file"},
    {task:"share",works:[]}, {task:"quick-look"}, {task:"copy-file"}, {task:"share-file"}, {task:"restart"},
    {task:"enable-login"}, {task:"restart-update"}, {task:"copy-crash-report"}, {task:"locate-library"}, {task:"use-own-library"},
    {task:"capture",source:"clipboard-match"}, {task:"capture",source:"screenshot"}]) {
    const {pane, task, receipts} = paneSession(assert.fail);
    await pane.open();
    task(item);
    await new Promise(setImmediate);
    assert.deepEqual(receipts, [{outcome:"failed"}]);
    pane.close();
  }
});

test("a rejected failure report leaves the draft open for the next drawing", async () => {
  const seen = [];
  const {pane, task, draw} = paneSession(assert.fail, {
    refuse:true, failed:error => seen.push(error.message), draw:scene => seen.push(scene.number),
  });
  await pane.open();
  task({task:"save-file"});
  draw(2);
  await new Promise(setImmediate);
  assert.deepEqual(seen, ["refused", 2]);
  pane.close();
});

test("a refused library reload reports failure and leaves the search usable", async () => {
  const frames = [], errors = [];
  const body = new ReadableStream({start(controller) {
    controller.enqueue(new TextEncoder().encode(JSON.stringify({
      kind:"task",task:{opening:1,id:"refresh",task:{task:"reload"}},
    }) + "\n"));
  }});
  const pane = pickerSession(() => ({}), async (_, {frame}) => {
    frames.push(frame);
    if (frame.params.reload) throw Error("unreadable");
    return {jsonrpc:"2.0", id:frame.id, result:{revision:1}};
  }, "offline", {follow:async () => ({ok:true,body})});
  pane.watch({failed:error => errors.push(error.message), query:()=>"Estuary"});
  await pane.open();
  await new Promise(setImmediate);
  await pane.type("Estuary tides");
  assert.deepEqual(errors, ["unreadable"]);
  assert.deepEqual(frames[2].params, {id:"refresh",outcome:{outcome:"failed"}});
  assert.deepEqual(frames[3].params, {opening:1,number:1,text:"Estuary tides"});
  pane.close();
});

test("reload keeps the session, draft and newest typing and refuses the old drawing", async () => {
  const frames = [];
  const loading = Promise.withResolvers();
  let push, value = "Estuary";
  const body = new ReadableStream({start(controller) {
    push = event => controller.enqueue(new TextEncoder().encode(JSON.stringify(event) + "\n"));
  }});
  const pane = pickerSession(() => ({summoned:true}), async (_, {session,frame}) => {
    frames.push({session,...frame});
    if (frame.params.reload) await loading.promise;
    return {jsonrpc:"2.0", id:frame.id, result:{revision:frame.params.reload ? 2 : 1}};
  }, "offline", {follow: async () => ({ok:true,body})});
  pane.watch({draw:assert.fail, failed:assert.fail, query:()=>value});
  await pane.open();
  push({kind:"task", task:{opening:1,id:"refresh",task:{task:"reload"}}});
  await new Promise(setImmediate);
  value = "Estuary tides";
  await pane.type(value);
  loading.resolve();
  await new Promise(setImmediate);
  assert.equal(frames[0].session, frames[1].session);
  assert.deepEqual(frames[1].params,{reload:true,resume:true,summoned:false});
  assert.deepEqual(frames[2].params,{opening:2,number:1,text:value});
  assert.deepEqual(frames[3].params,{id:"refresh",outcome:{outcome:"done"}});
  await assert.rejects(pane.press({opening:1,number:1},{touch:"button",id:"cite"}),/offline/);
  pane.close();
});

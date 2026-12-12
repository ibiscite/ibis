// The pane's picker session against a scripted engine: invented replies only.
import assert from "node:assert/strict";
import { test } from "node:test";
import { deadlineMs } from "./deadlines.generated.mjs";
import { pickerSession } from "./session.mjs";

const opening = (condition, revision) => ({ state: { revision }, libraries: [{ condition }] });

test("a large library's first read waits until it is read", async () => {
  const replies = [opening("loading", 1), opening("loading", 2), opening("ready", 3)];
  const sent = [];
  const call = async (_, { frame }) => {
    sent.push([frame.method, frame.params]);
    return { jsonrpc: "2.0", id: frame.id, result: replies.shift() };
  };
  const state = await pickerSession(() => ({ app: "invented" }), call, "unavailable").open();
  assert.deepEqual(state, { revision: 3 });
  assert.deepEqual(sent, [
    ["picker/open", { app: "invented" }],
    ["picker/wait-library", { revision: 1 }],
    ["picker/wait-library", { revision: 2 }],
  ]);
});

test("a library that names its problem stops the wait", async () => {
  const replies = [opening("loading", 1), opening("unreadable", 2)];
  const call = async (_, { frame }) => ({ jsonrpc: "2.0", id: frame.id, result: replies.shift() });
  const state = await pickerSession(() => ({}), call, "unavailable").open();
  assert.deepEqual(state, { revision: 2 });
  assert.equal(replies.length, 0);
});

test("a read that stalls stops holding the pane's turns", async () => {
  let clock = 0;
  let revision = 0;
  const call = async (_, { frame }) => {
    clock += 50;
    return { jsonrpc: "2.0", id: frame.id, result: frame.method === "picker/act" ? { acted: true } : opening("loading", ++revision) };
  };
  const session = pickerSession(() => ({}), call, "unavailable", { waitFor: 200, now: () => clock });
  assert.deepEqual(await session.open(), { revision: 5 });
  assert.deepEqual(await session.act({ intent: "type", query: "vale" }), { acted: true });
});

test("the pane releases the turn before writing, then reports the same delivery", async () => {
  for (const uncertain of [false, true]) {
    const events = [];
    const call = async (_, { frame, acknowledge }) => {
      events.push(acknowledge ?? frame.method);
      if (acknowledge) return null;
      if (frame.method === "picker/delivery-receipt") {
        assert.equal(frame.params.delivery, "a".repeat(32));
        assert.deepEqual(frame.params.effect, uncertain
          ? { outcome: "unknown", uncertainty: "word-field" } : { outcome: "word-inserted" });
      }
      const result = frame.method === "picker/open" ? opening("ready", 1) : { word: {} };
      return { jsonrpc: "2.0", id: frame.id, result };
    };
    const session = pickerSession(() => ({ language: "en-US" }), call, "unavailable");
    const sent = session.deliver({ delivery: "a".repeat(32) }, async () => {
      events.push("insert");
      if (uncertain) throw Object.assign(new Error("lost"), { kind: "picker" });
    });
    if (uncertain) await assert.rejects(sent, /lost/);
    else await sent;
    assert.deepEqual(events, ["picker/open", "picker/deliver", "held", "insert", "picker/delivery-receipt"]);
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
  assert.deepEqual(events, ["picker/open", "picker/act"]);
});

test("the grant and held write each spend one deadline, including their final frame", async () => {
  let clock = 0;
  const budgets = {};
  const call = async (_, { frame, acknowledge }, budget) => {
    budgets[acknowledge ?? frame.method] = budget;
    clock += 25;
    if (acknowledge) return null;
    return { jsonrpc: "2.0", id: frame.id, result: frame.method === "picker/open" ? opening("ready", 1) : { word: {} } };
  };
  const session = pickerSession(() => ({ language: "en-US" }), call, "unavailable", { now: () => clock });
  await session.deliver({ delivery: "b".repeat(32) }, async () => { clock += 100; });
  assert.equal(budgets.held, deadlineMs["picker/deliver"] - 25);
  assert.equal(budgets["picker/delivery-receipt"], deadlineMs["picker/delivery-receipt"] - 125);
  let writes = 0;
  delete budgets["picker/delivery-receipt"];
  await assert.rejects(session.deliver({ delivery: "c".repeat(32) }, async () => {
    writes += 1;
    clock += deadlineMs["picker/delivery-receipt"];
  }), { code: "timed-out" });
  assert.equal(writes, 1);
  assert.equal(budgets["picker/delivery-receipt"], undefined);
});

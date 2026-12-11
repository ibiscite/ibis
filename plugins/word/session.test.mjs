// The pane's picker session against a scripted engine: invented replies only.
import assert from "node:assert/strict";
import { test } from "node:test";
import { pickerSession } from "./session.mjs";

const opening = (condition, revision) => ({ state: { revision }, libraries: [{ condition }] });

test("a large library's first read waits until it is read", async () => {
  const replies = [opening("loading", 1), opening("loading", 2), opening("ready", 3)];
  const sent = [];
  const call = async (_, { frame }) => {
    sent.push([frame.method, frame.params]);
    return { result: replies.shift() };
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
  const call = async () => ({ result: replies.shift() });
  const state = await pickerSession(() => ({}), call, "unavailable").open();
  assert.deepEqual(state, { revision: 2 });
  assert.equal(replies.length, 0);
});

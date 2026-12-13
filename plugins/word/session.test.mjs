// The Word pane's picker session against invented replies only.
import assert from "node:assert/strict";
import { test } from "node:test";
import { pickerSession } from "./session.mjs";

const opening = (condition, revision, state = { revision }) => ({ revision, state, libraries: [{ condition }] });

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
    return { result: frame.method === "picker/act" ? { query: "vale", revision: 2 } : opening("loading", 1) };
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
    return { result: frame.id === 1 ? opening("loading", 1) : opening("missing", 2) };
  };
  const session = pickerSession(() => ({}), call, "unavailable");
  session.onLibraryChange((state) => shown.push(state), assert.fail);
  await session.open();
  assert.deepEqual(await session.reopen(), { revision: 2 });
  first.resolve({ method: "ibis/libraryChanged", params: opening("ready", 1) });
  await new Promise(setImmediate);
  assert.deepEqual(shown, []);
});

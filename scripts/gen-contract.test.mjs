import assert from "node:assert/strict";
import test from "node:test";
import { checkActions, contractShapes } from "./gen-contract.mjs";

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

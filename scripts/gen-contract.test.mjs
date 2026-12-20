import assert from "node:assert/strict";
import test from "node:test";
import { contractShapes } from "./gen-contract.mjs";

test("two shell handlers cannot claim the same wire name", () => {
  const record = { title: "Empty", type: "object", additionalProperties: false };
  const row = {
    method: "example/read", turn: "read", deadline: "read", deadline_ms: 100,
    params: record, result: record, error: record,
  };
  assert.throws(() => contractShapes([row, row]), /duplicate.*example\/read/);
});

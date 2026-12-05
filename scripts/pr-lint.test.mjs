import assert from "node:assert/strict";
import { test } from "node:test";
import { lint } from "./pr-lint.mjs";

const clean = { errors: [], warnings: [] };
test("accepts release-relevant Conventional Commit titles", () => {
  for (const type of ["feat", "fix", "perf", "docs", "test", "ci", "build", "refactor", "chore", "revert"]) {
    assert.deepEqual(lint({ title: `${type}: keep good entries` }), clean);
    assert.deepEqual(lint({ title: `${type}(cli)!: drop the old flag` }), clean);
  }
});

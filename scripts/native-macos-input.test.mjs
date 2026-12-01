import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

test("native Mac tests avoid raw mouse-down dispatch", () => {
  const tests = fileURLToPath(new URL("../native/macos/Tests/", import.meta.url));
  const rawMouseDown = /\b(?:mouseEvent|mouseDown|(?:left|right|other)MouseDown)\b/;
  for (const entry of readdirSync(tests, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile() || !entry.name.endsWith(".swift")) continue;
    const path = join(entry.parentPath, entry.name);
    assert.doesNotMatch(readFileSync(path, "utf8"), rawMouseDown, `${entry.name} must use the shared click helper`);
  }
});

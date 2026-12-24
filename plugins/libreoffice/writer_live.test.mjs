// SPDX-License-Identifier: MIT
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { libreOffice } from "./writer.mjs";

const office = libreOffice();

test("the add-on's commands on documents a person makes", {
  skip: !office ? "LibreOffice with Python UNO is absent" : process.platform !== "linux" && "LibreOffice is where Linux has it",
}, () => {
  const result = spawnSync(office.python, ["-W", "ignore", fileURLToPath(new URL("writer_live_test.py", import.meta.url))],
    { encoding: "utf8", timeout: 300_000 });
  assert.equal(result.status, 0, result.stderr);
});

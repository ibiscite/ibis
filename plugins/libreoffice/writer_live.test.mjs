// SPDX-License-Identifier: MIT
import "../test-profile.mjs";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { libreOffice } from "./writer.mjs";

const office = libreOffice();

test("the add-on's commands on documents a person makes", {
  skip: !office ? "LibreOffice with Python UNO is absent" : process.platform !== "linux" && "LibreOffice is where Linux has it",
}, () => {
  const cases = process.argv.slice(2);
  if (cases.length) assert.ok(process.env.IBIS, "Set IBIS to the path of the Ibis executable");
  const script = fileURLToPath(new URL("writer_live_test.py", import.meta.url));
  const result = spawnSync(office.python, ["-W", "ignore", script, ...cases],
    { encoding: "utf8", timeout: 300_000 });
  assert.equal(result.status, 0, result.stderr);
});

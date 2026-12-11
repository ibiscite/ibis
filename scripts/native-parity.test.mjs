import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { openOutcomes, renderLedger, validateLedger } from "./native-parity.mjs";

const script = fileURLToPath(new URL("native-parity.mjs", import.meta.url));
const existing = (path) => path === "native/linux/src/main.rs";
const fixture = () => ({
  sections: [{
    section: "Deliver a citation",
    outcomes: [{
      outcome: "Copy a citation.",
      macos: { state: "open", note: "Waiting for proof." },
      windows: { state: "dropped", reason: "The maintainer retired the feature." },
      linux: { state: "kept", path: "native/linux/src/main.rs" },
    }],
  }],
});

test("the generator renders each outcome and the three decisions", () => {
  const page = renderLedger(validateLedger(fixture(), existing));
  assert.match(page, /\| Copy a citation\. \| Open\. Waiting for proof\. \| Dropped\. The maintainer retired the feature\. \| \[Kept\]\(\.\.\/native\/linux\/src\/main\.rs\) \|/);
});

test("the workflow summary counts open work and outcomes kept on all three shells", () => {
  const data = fixture();
  const kept = { state: "kept", path: "native/linux/src/main.rs" };
  data.sections.push({
    section: "Find a reference",
    outcomes: [{ outcome: "Search by title.", macos: kept, windows: kept, linux: kept }],
  });
  const page = renderLedger(validateLedger(data, existing));
  assert.match(page, /\| Deliver a citation \| 1 \| 0 \| 1 \| 0 \| 0 \|/);
  assert.match(page, /\| Find a reference \| 1 \| 1 \| 0 \| 0 \| 0 \|/);
  assert.match(page, /\| All workflows \| 2 \| 1 \| 1 \| 0 \| 0 \|/);
});

test("the native parity page matches its ledger", () => {
  const generator = fileURLToPath(new URL("gen.mjs", import.meta.url));
  const result = spawnSync(process.execPath, [generator, "--docs", "--check"], { encoding: "utf8" });
  assert.equal(result.status, 0, result.stderr);
});

test("the cutover checks only the requested shell and accepts a resolved ledger", () => {
  const groups = validateLedger(fixture(), existing);
  assert.deepEqual(openOutcomes(groups, "macos"), ["Copy a citation."]);
  assert.deepEqual(openOutcomes(groups, "windows"), []);
  assert.deepEqual(openOutcomes(groups, "linux"), []);
  assert.throws(() => openOutcomes(groups, "all"), /Choose macos, windows or linux/);
});

test("the Windows and Linux cutover commands refuse open rows and accept resolved ones", (t) => {
  const root = mkdtempSync(join(tmpdir(), "ibis-native-parity-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const checker = join(root, "scripts/native-parity.mjs");
  const ledger = join(root, "docs/parity-native.json");
  const groups = fixture();
  const [row] = groups.sections[0].outcomes;
  for (const file of [checker, ledger, join(root, row.linux.path)]) {
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, "");
  }
  copyFileSync(script, checker);

  for (const [shell, name] of [["windows", "Windows"], ["linux", "Linux"]]) {
    const resolved = row[shell];
    row[shell] = { state: "open" };
    writeFileSync(ledger, JSON.stringify(groups));
    const blocked = spawnSync(process.execPath, [checker, "--cutover", shell], { encoding: "utf8" });
    assert.equal(blocked.status, 1, blocked.stderr);
    assert.match(blocked.stderr, new RegExp(`^${name} cutover blocked by 1 open outcome:\n- Copy a citation\\.`));

    row[shell] = resolved;
    writeFileSync(ledger, JSON.stringify(groups));
    const passed = spawnSync(process.execPath, [checker, "--cutover", shell], { encoding: "utf8" });
    assert.equal(passed.status, 0, passed.stderr);
    assert.match(passed.stdout, /has no open cutover outcomes/);
  }
});

test("missing or malformed decisions cannot pass as resolved", () => {
  for (const entry of [undefined, { state: "later" }, { state: "dropped", reason: "" },
    { state: "kept", path: "../main.rs" }, { state: "kept", path: "missing.rs" }]) {
    const groups = fixture();
    groups.sections[0].outcomes[0].windows = entry;
    assert.throws(() => validateLedger(groups, existing), /Windows needs open, kept.*or dropped/);
  }
});

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { gitIn, isGuarded, markersIn, parseRules, review } from "./review-check.mjs";

const rules = parseRules(readFileSync(new URL("../.github/review-paths", import.meta.url), "utf8"));

test("review-paths guards release, CI, landing, transport and delivery paths", () => {
  for (const path of [
    ".github/workflows/ci.yml",
    "scripts/ci-checked-head.sh",
    "scripts/update-feed.mjs",
    "scripts/publication-guard.mjs",
    "scripts/native-macos.sh",
    "scripts/test-msix.ps1",
    "scripts/capture-picker.sh",
    "scripts/capture-picker.ps1",
    "scripts/check-offline.py",
    "scripts/check-offline.ps1",
    "scripts/check-offline.tests.ps1",
    "scripts/smoke-native.py",
    "scripts/hands-on-macos.sh",
    "scripts/windows-journey.ps1",
    "scripts/macos-journey.swift",
    "scripts/install-and-start.sh",
    "scripts/stays-up.py",
    "scripts/update-e2e.py",
    "scripts/picker-budget.mjs",
    "scripts/csl-suite.mjs",
    "scripts/native-parity.mjs",
    "scripts/a-future-gate.mjs",
    "scripts/native-macos-contrast.swift",
    "scripts/native-macos-dmg/generate.py",
    "scripts/update-picture-baselines.sh",
    "scripts/cloud-setup.sh",
    "scripts/gen.test.mjs",
    "version.txt",
    ".github/actionlint.yaml",
    "apps/desktop/src-tauri/Info.plist",
    "native/macos/Package.swift",
    "native/macos/Sources/IbisNative/App/NightlyUpdater.swift",
    "native/macos/NightlyUpdate.plist",
    "native/macos/Sources/IbisNative/App/AppUpdates.swift",
    "native/macos/Sources/IbisNative/App/OpeningToggle.swift",
    "native/macos/Sources/IbisNative/App/UpdateRelaunch.swift",
    "native/macos/Sources/IbisNative/Picker/AccessibilityWindow.swift",
    "native/macos/Sources/IbisNative/Setup/PermissionHelper.swift",
    "native/macos/Sources/IbisNative/Settings/SettingsWindow.swift",
    "native/macos/Sources/IbisNative/Picker/PickerStore.swift",
    "native/macos/Sources/IbisNative/Picker/PickerPanel.swift",
    "native/macos/Info.plist",
    "native/macos/Sources/IbisNative/App/IbisApplication.swift",
    "native/windows/package/package.py",
    "native/linux/deb/build.sh",
    "native/linux/src/main.rs",
    "native/windows/IbisPicker/PickerWindow.xaml.cs",
    "crates/ibis-cli/src/daemon/unix.rs",
    "crates/ibis-cli/src/daemon/windows.rs",
    "crates/ibis-core/src/destination/mod.rs",
    "crates/ibis-core/src/destination/table.rs",
    "crates/ibis-core/src/contract/picker.rs",
    "crates/ibis-engine/src/delivered.rs",
    "crates/ibis-engine/src/delivered/tests.rs",
    "crates/ibis-engine/src/grants/tests.rs",
    "crates/ibis-native/src/paste/delivery.rs",
    "apps/desktop/src-tauri/src/delivery.rs",
    "apps/desktop/src-tauri/src/destination.rs",
    "apps/desktop/src-tauri/src/notice.rs",
    "apps/desktop/src-tauri/src/login_item/linux.rs",
    "apps/desktop/src-tauri/src/placement/macos.rs",
    "apps/desktop/src/features/picker/session.ts",
    "apps/desktop/src-tauri/capabilities/default.json",
    "apps/desktop/src-tauri/src/updater/offer.rs",
    ".github/pull_request_template.md",
    ".cargo/config.toml",
    "deny.toml",
    "nix/package.nix",
    "Cargo.lock",
    "apps/desktop/pnpm-lock.yaml",
    "apps/desktop/src-tauri/icons/source/com.ibiscite.ibis.desktop",
    "scripts/a-future-gate.mjs",
    ".claude/settings.json",
    ".agents/skills/review/SKILL.md",
    "AGENTS.md",
  ]) assert.equal(isGuarded(path, rules), true, path);
});

test("review-paths leaves interface work, generators and package notes unguarded", () => {
  for (const path of [
    "native/macos/Sources/IbisNative/App/ReviewState.swift",
    "native/macos/Sources/IbisNative/Picker/PickerView.swift",
    "native/macos/Sources/IbisNative/Picker/PickerPasteFeedback.swift",
    "native/macos/Sources/IbisNative/Picker/Placement.swift",
    "native/macos/Sources/IbisNative/Setup/PermissionCard.swift",
    "native/macos/Sources/IbisNative/PickerWords.swift",
    "native/linux/src/settings.rs",
    "native/windows/IbisPicker/PickerWindow.xaml",
    "locales/en-US.ftl",
    "docs/design/macos.md",
    "apps/desktop/gallery/canvas.mjs",
    "scripts/gen.mjs",
    "scripts/gen-settings.mjs",
    "scripts/gen-swift.mjs",
    "native/linux/deb/README.md",
    "native/windows/package/README.md",
    "docs/development.md",
  ]) assert.equal(isGuarded(path, rules), false, path);
});

test("a path is guarded when either side's rules guard it", () => {
  const exempt = parseRules("!scripts/x.mjs\nscripts/*\n");
  assert.equal(isGuarded("scripts/x.mjs", exempt), false);
  assert.equal(isGuarded("scripts/x.mjs", exempt, rules), true);
  assert.throws(() => parseRules("scripts/[ab].mjs"), /unsupported pattern/);
});

test("only the exact marker line counts", () => {
  const sha = "a".repeat(40);
  assert.deepEqual(markersIn([`Looks fine.\r\nIndependent review: no P1 or P2 at ${sha}\r\n`, `Independent review: no P1 or P2 at ${sha} (mostly)`, "Independent review: no P1 or P2 at abc"]), [sha]);
});

function repository(t) {
  const dir = mkdtempSync(join(tmpdir(), "ibis-review-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const raw = (...args) => execFileSync("git", args, { cwd: dir, encoding: "utf8" }).trim();
  raw("init", "-q", "-b", "main");
  raw("config", "user.email", "synthetic@example.org");
  raw("config", "user.name", "Synthetic");
  raw("config", "commit.gpgsign", "false");
  const write = (path, text) => writeFileSync(join(dir, path), text);
  const commit = (message) => { raw("add", "-A"); raw("commit", "-q", "-m", message); return raw("rev-parse", "HEAD"); };
  write("guarded.txt", Array.from({ length: 40 }, (_, i) => `line ${i + 1}`).join("\n") + "\n");
  write("guarded.bin", "A\0B");
  write("free.txt", "one\n");
  commit("base");
  raw("checkout", "-q", "-b", "pr");
  const edit = (path, from, to) => write(path, readFileSync(join(dir, path), "utf8").replace(from, to));
  edit("guarded.txt", "line 5\n", "line five\n");
  const marked = commit("guarded change");
  const check = (head, markers) => review({ base: "main", head, markers, git: gitIn(dir), guarded: (path) => path.startsWith("guarded") });
  return { raw, write, edit, commit, marked, check };
}

test("a marker at the head covers it, and a missing marker does not", (t) => {
  const repo = repository(t);
  assert.equal(repo.check(repo.marked, [repo.marked]).by, repo.marked);
  const missing = repo.check(repo.marked, []);
  assert.deepEqual([missing.needed, missing.by, missing.paths], [true, null, ["guarded.txt"]]);
  assert.equal(repo.check(repo.marked, ["f".repeat(40)]).by, null);
});

test("a marker still covers the head after main merges and unguarded edits", (t) => {
  const repo = repository(t);
  repo.raw("checkout", "-q", "main");
  repo.edit("guarded.txt", "line 35\n", "line thirty-five\n");
  repo.commit("main edits the same guarded file elsewhere");
  repo.raw("checkout", "-q", "pr");
  repo.raw("merge", "-q", "--no-edit", "main");
  repo.write("free.txt", "two\n");
  const head = repo.commit("unguarded edit");
  assert.equal(repo.check(head, [repo.marked]).by, repo.marked);
});

test("any guarded change after the marker needs a new review", (t) => {
  for (const [path, from, to] of [
    ["guarded.txt", "line five\n", "line five \n"],
    ["guarded.txt", "line 20\n", "line twenty\n"],
    ["guarded.bin", "A\0B", "A\0C"],
  ]) {
    const repo = repository(t);
    repo.edit(path, from, to);
    const head = repo.commit("later guarded change");
    assert.equal(repo.check(head, [repo.marked]).by, null, `${path}: ${JSON.stringify(to)}`);
  }
  const repo = repository(t);
  repo.raw("update-index", "--chmod=+x", "guarded.txt");
  repo.raw("commit", "-q", "-m", "mode change");
  assert.equal(repo.check(repo.raw("rev-parse", "HEAD"), [repo.marked]).by, null, "mode change");
});

test("a pull request without guarded changes needs no review", (t) => {
  const repo = repository(t);
  repo.raw("checkout", "-q", "-b", "plain", "main");
  repo.write("free.txt", "two\n");
  assert.equal(repo.check(repo.commit("unguarded only"), []).needed, false);
});

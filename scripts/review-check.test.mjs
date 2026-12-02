import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { RELEASE_APP, RELEASE_FILES, checkPullRequest, gitIn, isGuarded, markersIn, parseRules, review } from "./review-check.mjs";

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
    ".github/workflows/review-gate.yml",
    ".github/workflows/review-rerun.yml",
    "scripts/generated-paths.mjs",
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
    ".github/workflows/review-gate.yml",
    ".github/workflows/review-rerun.yml",
    "scripts/generated-paths.mjs",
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
  for (const [label, change] of [
    ["delete", (repo) => repo.raw("rm", "-q", "guarded.bin")],
    ["rename", (repo) => repo.raw("mv", "guarded.bin", "guarded-moved.bin")],
  ]) {
    const repo = repository(t);
    change(repo);
    repo.raw("commit", "-q", "-m", label);
    assert.equal(repo.check(repo.raw("rev-parse", "HEAD"), [repo.marked]).by, null, label);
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

/** Every module a source file names: static imports, re-exports, bare imports and literal import() calls. */
function importsOf(source) {
  const named = [...source.matchAll(/^\s*(?:import|export)\b[^;]*?\bfrom\s*["']([^"']+)["']|^\s*import\s*["']([^"']+)["']|\bimport\s*\(\s*["']([^"']+)["']\s*\)/gm)]
    .map((match) => match[1] ?? match[2] ?? match[3]);
  const computed = [...source.matchAll(/\bimport\s*\(\s*(?!["'][^"']*["']\s*\))/g)].length;
  return { named, computed };
}

test("the import reader sees every form of import", () => {
  const source = 'import a from "./a.mjs";\nimport "./b.mjs";\nexport { c } from "./c.mjs";\nimport {\n  d,\n} from "./d.mjs";\nawait import("./e.mjs");\nawait import(url);\n';
  assert.deepEqual(importsOf(source), { named: ["./a.mjs", "./b.mjs", "./c.mjs", "./d.mjs", "./e.mjs"], computed: 1 });
});

test("the CI planner and the review gate load only Node's modules and guarded code", () => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  // Known exception (decision 0073): the planner's one computed import loads
  // Vite from apps/desktop to find canvas inputs, and so runs the desktop's
  // unguarded Vite configuration inside Plan the checks.
  const computedAllowed = { "scripts/ci-plan.mjs": 1 };
  const seen = new Set();
  const visit = (file) => {
    if (seen.has(file)) return;
    seen.add(file);
    assert.equal(isGuarded(file, rules), true, `${file} decides CI but is not guarded`);
    const { named, computed } = importsOf(readFileSync(join(root, file), "utf8"));
    assert.equal(computed, computedAllowed[file] ?? 0, `${file} has an import() this test cannot follow`);
    for (const name of named) {
      if (name.startsWith("node:")) continue;
      assert.ok(name.startsWith("."), `${file} imports ${name}`);
      visit(relative(root, join(root, dirname(file), name)).replaceAll("\\", "/"));
    }
  };
  for (const gate of ["scripts/ci-plan.mjs", "scripts/review-check.mjs"]) visit(gate);
  assert.ok(seen.has("scripts/generated-paths.mjs"));
});

const marker = (sha) => `Independent review: no P1 or P2 at ${sha}`;
const comment = (body, login = "diyanko") => ({ user: { login }, body });

/** Main checked out with a pull request's commits fetched beside it, as the Review gate sees them. */
function pullRequest(t, { list = "guarded*\nversion.txt\n", prList = list ?? "guarded*\nversion.txt\n", change = { "guarded.txt": "two\n" } } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "ibis-review-pr-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const raw = (...args) => execFileSync("git", args, { cwd: dir, encoding: "utf8" }).trim();
  const write = (path, text) => { mkdirSync(join(dir, dirname(path)), { recursive: true }); writeFileSync(join(dir, path), text); };
  raw("init", "-q", "-b", "main");
  raw("config", "user.email", "synthetic@example.org");
  raw("config", "user.name", "Synthetic");
  raw("config", "commit.gpgsign", "false");
  const commit = (message) => { raw("add", "-A"); raw("commit", "-q", "-m", message); return raw("rev-parse", "HEAD"); };
  if (list !== null) write(".github/review-paths", list);
  write("guarded.txt", "one\n");
  write("free.txt", "one\n");
  write("version.txt", "0.1.0\n");
  const base = commit("base");
  raw("checkout", "-q", "-b", "pr");
  write(".github/review-paths", prList);
  for (const [path, text] of Object.entries(change)) write(path, text);
  const head = commit("pull request change");
  raw("checkout", "-q", "main");
  const check = (pages, env = {}) => checkPullRequest({
    cwd: dir, env: { HEAD_SHA: head, BASE_SHA: base, ...env }, comments: () => JSON.stringify(pages),
  });
  return { dir, raw, base, head, check };
}

test("only the maintainer's marker covers the head, on any page of comments", (t) => {
  const pr = pullRequest(t);
  assert.equal(pr.check([[comment(marker(pr.head), "someone-else")]]).by, null);
  const filler = Array.from({ length: 100 }, (_, i) => comment(`note ${i}`));
  const result = pr.check([filler, [comment(marker(pr.head))]]);
  assert.deepEqual([result.needed, result.by, result.paths], [true, pr.head, ["guarded.txt"]]);
});

test("a pull request that exempts a path in its own list still needs review", (t) => {
  const pr = pullRequest(t, { prList: "!guarded.txt\nguarded*\n" });
  const result = pr.check([]);
  assert.deepEqual([result.needed, result.by, result.paths], [true, null, ["guarded.txt"]]);
});

test("main without a list uses the pull request's; an unreadable one fails the check", (t) => {
  assert.deepEqual(pullRequest(t, { list: null }).check([]).paths, ["guarded.txt"]);
  const pr = pullRequest(t);
  const blob = pr.raw("rev-parse", `${pr.base}:.github/review-paths`);
  unlinkSync(join(pr.dir, ".git/objects", blob.slice(0, 2), blob.slice(2)));
  assert.throws(() => pr.check([]));
});

test("the gate refuses a head it has not fetched, and runs without checking it out", (t) => {
  const pr = pullRequest(t);
  assert.equal(pr.raw("rev-parse", "HEAD"), pr.base);
  assert.throws(() => pr.check([], { HEAD_SHA: "f".repeat(40) }), /is not fetched/);
  assert.throws(() => pr.check([], { BASE_SHA: "" }), /set HEAD_SHA and BASE_SHA/);
  assert.equal(pr.raw("rev-parse", "HEAD"), pr.base);
});

test("the release app's release files need no review; its other guarded changes do", (t) => {
  const release = pullRequest(t, { change: { "version.txt": "0.2.0\n" } });
  assert.equal(release.check([], { AUTHOR: RELEASE_APP }).needed, false);
  assert.deepEqual(release.check([], { AUTHOR: "someone-else" }).paths, ["version.txt"]);
  const mixed = pullRequest(t, { change: { "version.txt": "0.2.0\n", "guarded.txt": "two\n" } });
  assert.deepEqual(mixed.check([], { AUTHOR: RELEASE_APP }).paths, ["guarded.txt"]);
});

test("the release files are the ones release-please writes", () => {
  const config = JSON.parse(readFileSync(new URL("../release-please-config.json", import.meta.url), "utf8"));
  const { "release-type": type, packages: { ".": root } } = config;
  assert.equal(type, "simple", "simple releases write version.txt and CHANGELOG.md");
  const written = [".release-please-manifest.json", "CHANGELOG.md", "version.txt", ...root["extra-files"].map((file) => file.path ?? file)];
  assert.deepEqual([...RELEASE_FILES].sort(), [...new Set(written)].sort());
});

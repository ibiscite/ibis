import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { checkPullRequest, gitIn, isGuarded, markersIn, parseRules, review } from "./review-check.mjs";

const rules = parseRules(readFileSync(new URL("../.github/review-paths", import.meta.url), "utf8"));

test("review-paths guards changes that can affect delivery, privacy or release", () => {
  for (const path of [
    ".github/workflows/ci.yml",
    ".github/workflows/review-gate.yml",
    ".github/workflows/review-rerun.yml",
    ".github/review-paths",
    "scripts/review-check.mjs",
    "scripts/check.sh",
    "scripts/ci-plan.mjs",
    "scripts/land.sh",
    "scripts/macos-sign.sh",
    "scripts/publish-nightly.sh",
    "scripts/update-feed.mjs",
    "native/macos/Sources/IbisNative/App/NightlyUpdater.swift",
    "native/linux/src/engine.rs",
    "native/windows/IbisPicker/PickerEngine.cs",
    "crates/ibis-native/src/paste/delivery.rs",
    "apps/desktop/src-tauri/src/delivery.rs",
    "apps/desktop/src-tauri/capabilities/default.json",
    "native/macos/Ibis.entitlements",
    "crates/ibis-engine/src/diagnostics.rs",
    "AGENTS.md",
  ]) assert.equal(isGuarded(path, rules), true, path);
});

test("review-paths leaves shell UI, dependency files and agent docs unguarded", () => {
  for (const path of [
    "native/macos/Sources/IbisNative/Picker/PickerView.swift",
    "native/linux/src/settings.rs",
    "native/windows/IbisPicker/PickerWindow.xaml",
    "Cargo.lock",
    "crates/ibis-engine/Cargo.toml",
    ".agents/skills/review/SKILL.md",
    ".claude/settings.json",
    "scripts/cloud-setup.sh",
    "scripts/a-future-gate.mjs",
    "native/linux/deb/README.md",
    "native/windows/package/README.md",
    "docs/development.md",
  ]) assert.equal(isGuarded(path, rules), false, path);
});

test("a path is guarded when either side's rules guard it", () => {
  const exempt = parseRules("!scripts/check.sh\nscripts/*\n");
  assert.equal(isGuarded("scripts/check.sh", exempt), false);
  assert.equal(isGuarded("scripts/check.sh", exempt, rules), true);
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

test("a marker covers only the commit it names, so any later push needs a new one", (t) => {
  const repo = repository(t);
  repo.write("free.txt", "two\n");
  assert.equal(repo.check(repo.commit("unguarded edit"), [repo.marked]).by, null, "unguarded edit");
  repo.raw("checkout", "-q", "main");
  repo.write("free.txt", "three\n");
  repo.commit("main moves");
  repo.raw("checkout", "-q", "pr");
  repo.raw("merge", "-q", "--no-edit", "-X", "theirs", "main");
  const merged = repo.raw("rev-parse", "HEAD");
  assert.equal(repo.check(merged, [repo.marked]).by, null, "main merged");
  assert.equal(repo.check(merged, [repo.marked, merged]).by, merged);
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
function pullRequest(t, { list = "guarded*\n", prList = list ?? "guarded*\n" } = {}) {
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
  const base = commit("base");
  raw("checkout", "-q", "-b", "pr");
  write(".github/review-paths", prList);
  write("guarded.txt", "two\n");
  const head = commit("guarded change");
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

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { checkPortablePaths, crates, decide, hostedChecks, plan, wantsFull } from "./ci-plan.mjs";
import { OUTPUTS, PARITY_PAGE } from "./generated-paths.mjs";

// The workspace's shape: core at the bottom, with platform bindings and tools above.
const metadata = {
  workspace_root: "/work/ibis",
  workspace_default_members: ["core-id", "cli-id", "sources-id", "csl-id", "engine-id", "native-id", "os-id"],
  packages: [
    ["core-id", "ibis-core", "crates/ibis-core", []],
    ["cli-id", "ibis", "crates/ibis-cli", ["ibis-core", "ibis-engine", "ibis-os", "ibis-sources"]],
    ["engine-id", "ibis-engine", "crates/ibis-engine", ["ibis-core", "ibis-csl", "ibis-sources"]],
    ["csl-id", "ibis-csl", "crates/ibis-csl", ["ibis-core"]],
    ["sources-id", "ibis-sources", "crates/ibis-sources", ["ibis-core"]],
    ["native-id", "ibis-native", "crates/ibis-native", ["ibis-core"]],
    ["os-id", "ibis-os", "crates/ibis-os", []],
    ["ffi-id", "ibis-native-ffi", "crates/ibis-native-ffi", ["ibis-core", "ibis-native", "ibis-os"]],
    ["fuzz-id", "ibis-fuzz", "fuzz", ["ibis", "ibis-core", "ibis-sources"]],
  ].map(([id, name, dir, deps]) => ({
    id, name, manifest_path: `/work/ibis/${dir}/Cargo.toml`,
    dependencies: [...deps.map((dep) => ({ name: dep, path: `/work/ibis/${dep}` })), { name: "serde" }],
  })),
};
const workspace = crates(metadata);
const selected = (paths) => { const { reason, ...jobs } = plan(paths, workspace); return jobs; };
const none = { rust: false, workspace: false, csl: false, gtk: false, macos: false, winui: false, full: false };
const full = { rust: true, workspace: true, csl: true, gtk: true, macos: true, winui: true, full: true };

test("crates come from cargo metadata with their workspace dependencies", () => {
  assert.equal(workspace.find((crate) => crate.name === "ibis-core").workspace, true);
  const windows = crates({ ...metadata, workspace_root: "C:\\work\\ibis", packages: [{ ...metadata.packages[0], manifest_path: "C:\\work\\ibis\\crates\\ibis-core\\Cargo.toml" }] });
  assert.equal(windows[0].dir, "crates/ibis-core");
});

test("documentation alone runs no Rust job", () => {
  assert.deepEqual(selected(["docs/testing.md", "README.md", "docs/design/picker.md", "docs/decisions/0049-local-gate.md", ".agents/skills/verify/SKILL.md", ".claude/skills", ".github/pull_request_template.md"]), none);
});

test("an empty claim merge selects the inexpensive checks", (t) => {
  const cwd = mkdtempSync(join(tmpdir(), "ibis-claim-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const git = (...args) => execFileSync("git", [
    "-c", "user.name=Synthetic", "-c", "user.email=synthetic@example.org", "-c", "commit.gpgsign=false", ...args,
  ], { cwd, encoding: "utf8" }).trim();
  git("init", "-q", "-b", "main");
  git("commit", "-q", "--allow-empty", "-m", "base");
  const base = git("rev-parse", "HEAD"), tree = git("rev-parse", "HEAD^{tree}");
  const claim = git("commit-tree", tree, "-p", base, "-m", "empty claim");
  const merge = git("commit-tree", tree, "-p", base, "-p", claim, "-m", "synthetic PR merge");
  git("update-ref", "HEAD", merge);
  const script = fileURLToPath(new URL("./ci-plan.mjs", import.meta.url));
  const output = join(cwd, "outputs");
  const result = spawnSync(process.execPath, [script], {
    cwd, encoding: "utf8", env: { ...process.env, EVENT: "pull_request", LABELS: "[]", SELECTION: "", GITHUB_OUTPUT: output },
  });
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /Selected: identical trees/);
  assert.deepEqual(readFileSync(output, "utf8").trim().split("\n"),
    [...Object.keys(none).map((name) => `${name}=false`), "images=[]", "release=false", "broad=false", "policy=false"]);
});

test("local portability checks staged and untracked paths and ignores working-tree deletions", {
  skip: process.platform === "win32", // The fixture creates a Windows-reserved name.
}, (t) => {
  const cwd = mkdtempSync(join(tmpdir(), "ibis-ci-plan-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const git = (...args) => execFileSync("git", [
    "-c", "user.name=Synthetic", "-c", "user.email=synthetic@example.org", "-c", "commit.gpgsign=false", ...args,
  ], { cwd });
  git("init", "-q", "-b", "main");
  git("commit", "-q", "--allow-empty", "-m", "base");
  git("update-ref", "refs/remotes/origin/main", "HEAD");
  mkdirSync(join(cwd, "docs"));
  const path = "docs/aux.md";
  writeFileSync(join(cwd, path), "synthetic prose");
  const script = fileURLToPath(new URL("./ci-plan.mjs", import.meta.url));
  const run = () => spawnSync(process.execPath, [script, "--local"], { cwd, encoding: "utf8" });
  const untracked = run();
  assert.equal(untracked.status, 1);
  assert.match(untracked.stderr, /Non-portable filename on windows: "docs\/aux.md"/);
  git("add", path);
  const staged = run();
  assert.equal(staged.status, 1);
  assert.match(staged.stderr, /Non-portable filename on windows: "docs\/aux.md"/);
  git("commit", "-qm", "add reserved filename");
  rmSync(join(cwd, path));
  const deleted = run();
  assert.equal(deleted.status, 0, deleted.stderr);
});

test("Windows rejects reserved names, forbidden characters and trailing dots or spaces", () => {
  for (const path of [
    "docs/aux.md", "docs/CON .notes.md", "docs/PrN.md", "docs/nul.md", "docs/COM¹/guide.md",
    "docs/LPT9/guide.md", "docs/CONIN$.md", "docs/CONOUT$.md", "docs/GIT~1/guide.md",
    "docs/guide./index.md", "docs/guide /index.md",
    ...[..."<>:\"\\|?*", "\u0001", "\u001f"].map((character) => `docs/guide${character}.md`),
  ]) {
    assert.throws(() => checkPortablePaths([path], "windows"), /Non-portable filename/, path);
  }
  checkPortablePaths(["docs/auxiliary.md", "docs/COM10/guide.md", "docs/guide .md"], "windows");
});

test("case-insensitive checkouts reject file, directory and file-directory collisions", () => {
  for (const paths of [
    ["docs/guide.md", "docs/Guide.md"],
    ["docs/guide/intro.md", "docs/Guide/install.md"],
    ["docs/guide.md", "docs/Guide.md/index.md"],
  ]) {
    checkPortablePaths(paths, "linux");
    for (const system of ["macos", "windows"]) {
      assert.throws(() => checkPortablePaths(paths, system), /Conflicting checkout paths/);
    }
  }
});

test("macOS rejects canonical name collisions and Git directory aliases", () => {
  assert.throws(() => checkPortablePaths(["docs/café.md", "docs/cafe\u0301.md"], "macos"), /Conflicting checkout paths/);
  assert.throws(() => checkPortablePaths(["docs/.g\u200dit/guide.md"], "macos"), /Non-portable filename/);
});

test("checkout components have a 255-byte limit on Unix and a 255-code-unit limit on Windows", () => {
  for (const system of ["linux", "macos"]) {
    checkPortablePaths([`docs/${"é".repeat(126)}.md`], system);
    assert.throws(() => checkPortablePaths([`docs/${"é".repeat(126)}x.md`], system), /component exceeds 255 UTF-8 bytes/);
    assert.throws(() => checkPortablePaths([`docs/${"é".repeat(128)}/guide.md`], system), /component exceeds 255 UTF-8 bytes/);
  }
  assert.throws(() => checkPortablePaths([`docs/${"😀".repeat(127)}.md`], "windows"), /component exceeds 255 UTF-16 code units/);
});

// Build a Markdown path of the given ASCII length with room in each component.
function markdownPath(length) {
  const prefix = `docs/${`${"a".repeat(199)}/`.repeat(Math.floor((length - 9) / 200))}`;
  return `${prefix}${"b".repeat(length - prefix.length - 3)}.md`;
}

test("Unix path limits count UTF-8 bytes including the hosted checkout root", () => {
  for (const [system, max, root] of [
    ["linux", 4095, "/home/runner/work/ibis/ibis/"],
    ["macos", 1023, "/Users/runner/work/ibis/ibis/"],
  ]) {
    const atLimit = markdownPath(max - root.length);
    checkPortablePaths([atLimit], system);
    assert.throws(() => checkPortablePaths([atLimit.replace("b", "é")], system), new RegExp(`checkout path exceeds ${max} UTF-8 bytes`));
  }
});

test("Windows file and directory limits count UTF-16 code units including the hosted checkout root", () => {
  const root = "D:\\a\\ibis\\ibis\\";
  const file = markdownPath(259 - root.length);
  checkPortablePaths([file], "windows");
  assert.throws(() => checkPortablePaths([file.replace("b", "😀")], "windows"), /checkout path exceeds 259 UTF-16 code units/);
  const directory = "a".repeat(247 - root.length - "docs/".length);
  checkPortablePaths([`docs/${directory}/guide.md`], "windows");
  assert.throws(() => checkPortablePaths([`docs/${directory}a/guide.md`], "windows"), /checkout directory exceeds 247 UTF-16 code units/);
});

test("a PR must have portable filenames even for prose or a full plan", async () => {
  const longProsePath = `docs/${`${"a".repeat(140)}/`.repeat(8)}guide.md`;
  for (const [paths, error] of [
    [["docs/AUX.md"], /Non-portable filename/],
    [["docs/guide.md", "docs/Guide.md"], /Conflicting checkout paths/],
    [[longProsePath], /macos checkout path exceeds 1023 UTF-8 bytes/],
  ]) {
    for (const SELECTION of ["", "full"]) {
      await assert.rejects(decide({ EVENT: "pull_request", SELECTION }, { treePaths: () => paths }), error);
    }
  }
});

test("a workspace crate change tests every crate that depends on it", () => {
  for (const path of ["crates/ibis-cli/tests/lookup.rs", "fixtures/shell-wire/held-delivery.json"]) {
    assert.deepEqual(selected([path]), { ...none, rust: true, workspace: true, gtk: true, macos: true, winui: true }, path);
  }
  assert.match(plan(["crates/ibis-csl/src/lib.rs"], workspace).reason, /ibis, ibis-csl, ibis-engine, ibis-fuzz/);
});

test("Swift-only additions, edits and deletions run only the native Mac picker lane", async () => {
  const path = "native/macos/Sources/IbisNative/PickerView.swift";
  const tests = "native/macos/Tests/IbisNativeTests/PickerTests.swift";
  for (const tracked of [[path, tests], [tests], []]) {
    const { reason, ...jobs } = await decide({ EVENT: "pull_request" }, {
      treePaths: () => tracked,
      changedPaths: () => [path, tests],
      workspaceCrates: () => workspace,
    });
    assert.deepEqual(jobs, { ...none, macos: true }, reason);
  }
});

test("the FFI, bundled host and app icon select the Mac build", () => {
  assert.deepEqual(selected(["crates/ibis-native-ffi/src/bridge.rs"]), { ...none, rust: true, macos: true, winui: true });
  for (const path of ["crates/ibis-cli/src/daemon.rs", "crates/ibis-os/src/lib.rs"]) {
    assert.deepEqual(selected([path]), { ...none, rust: true, workspace: true, gtk: true, macos: true, winui: true }, path);
  }
  assert.deepEqual(selected(["native/macos/icon.icns"]), { ...none, macos: true });
});

test("native shell and packaging changes select their platform's build", () => {
  for (const path of ["native/linux/src/main.rs", "native/linux/deb/build.sh"]) {
    assert.deepEqual(selected([path]), { ...none, rust: true, gtk: true }, path);
  }
  for (const path of ["native/windows/IbisPicker/App.xaml", "native/windows/package/package.py"]) {
    assert.deepEqual(selected([path]), { ...none, rust: true, winui: true }, path);
  }
  assert.deepEqual(selected(["crates/ibis-native/src/lib.rs"]), { ...none, rust: true, workspace: true, gtk: true, macos: true, winui: true });
  for (const path of [
    "native/linux/Cargo.lock", "crates/ibis-engine/src/picker.rs", "crates/ibis-core/src/protocol.rs",
    "fixtures/engine-contract.schema.json", "locales/en-US.ftl",
  ]) {
    const { rust, gtk, macos, winui } = selected([path]);
    assert.deepEqual({ rust, gtk, macos, winui }, { rust: true, gtk: true, macos: true, winui: true }, path);
  }
});

test("an editor plugin change runs the command line's tests, which run the plugin", () => {
  for (const path of ["plugins/pandoc/_extensions/ibis/ibis.lua", "plugins/obsidian/main.js", "plugins/word/office.mjs"]) {
    assert.deepEqual(selected([path]), { ...none, rust: true, workspace: true, gtk: true, macos: true, winui: true }, path);
    assert.match(plan([path], workspace).reason, /\bibis\b/, path);
  }
});

test("the CSL suite runs for changes to the formatter and its dependencies", () => {
  for (const path of ["crates/ibis-core/src/lib.rs", "crates/ibis-csl/vendor/README.md", "crates/ibis-csl/tests/conformance/driver.js"]) {
    assert.deepEqual(selected([path]), { ...none, rust: true, workspace: true, csl: true, gtk: true, macos: true, winui: true }, path);
  }
  assert.equal(selected(["crates/ibis-engine/src/lib.rs"]).csl, false);
});

test("website copy and the parity ledger use the existing web checks", () => {
  for (const path of ["website/pages/home.html", "website/pages/cli.html", "website/content/status.json", "docs/parity-native.json"]) {
    assert.deepEqual(selected([path]), none, path);
    assert.deepEqual(selected([path, "crates/ibis-engine/src/lib.rs"]),
      { ...none, rust: true, workspace: true, gtk: true, macos: true, winui: true }, path);
  }
});

test("edits to the Preview workflow get workflow checks without application builds", async () => {
  const preview = ".github/workflows/preview.yml";
  for (const EVENT of ["pull_request", "merge_group", "push"]) {
    for (const paths of [[preview], [preview, "RELEASING.md"]]) {
      const env = { EVENT, LINUX: "linux", MACOS: "mac", WINDOWS: "windows" };
      const { reason, ...jobs } = await decide(env, {
        treePaths: () => paths,
        changedPaths: () => paths,
        workspaceCrates: () => { throw new Error("workflow edits need no Cargo metadata"); },
      });
      assert.deepEqual(jobs, { ...none, policy: true }, reason);
      assert.deepEqual(hostedChecks(jobs, env), {
        images: "[]", macos: false, winui: false, gtk: false, csl: false,
        release: false, broad: EVENT !== "pull_request", policy: true,
      });
    }
  }
});

test("deleting Preview or mixing it with code or unknown workflows keeps full CI", async () => {
  const preview = ".github/workflows/preview.yml";
  for (const [paths, tracked] of [
    [[preview], []],
    [[preview, "crates/ibis-engine/src/lib.rs"], [preview, "crates/ibis-engine/src/lib.rs"]],
    [[preview, ".github/workflows/unknown.yml"], [preview, ".github/workflows/unknown.yml"]],
  ]) {
    const { reason, ...jobs } = await decide({ EVENT: "merge_group" }, {
      treePaths: () => tracked,
      changedPaths: () => paths,
      workspaceCrates: () => workspace,
    });
    assert.deepEqual(jobs, full, reason);
  }
});

test("every file gen.mjs derives runs the full suite, which checks it", async () => {
  const outputs = Object.values(OUTPUTS);
  assert.ok(outputs.includes("native/macos/Sources/IbisNative/Settings/SettingsDeclaration.swift"));
  for (const path of outputs) {
    const { reason, ...jobs } = plan([path], workspace);
    assert.deepEqual(jobs, full, path);
    const read = { treePaths: () => [path], changedPaths: () => [path], workspaceCrates: () => workspace };
    assert.equal((await decide({ EVENT: "pull_request" }, read)).full, true, path);
  }
  // The script tests, which run on every pull request, compare the parity page.
  assert.deepEqual(selected([PARITY_PAGE]), none);
});

test("shared, generated, gate and unknown paths run the full suite", () => {
  for (const path of ["Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".cargo/config.toml", "crates/ibis-core/build.rs",
    "crates/ibis-sources/Cargo.toml",
    "fixtures/cases/02-pandoc.json", ".github/workflows/ci.yml", "scripts/ci-plan.mjs", "scripts/csl-suite.mjs", "scripts/csl-bundle.mjs",
    "locales/en-US.ftl", "docs/cli.md",
    "native/macos/Sources/IbisNative/EngineContract.swift", "native/macos/Sources/IbisNative/PickerWords.swift",
    "website/build.mjs", "plugins/ibis/plugin.json", "brand/logo.svg", ".config/nextest.toml", "fuzz/src/lib.rs", "docs/macos-metrics.swift",
    "deny.toml", "clippy.toml", "version.txt", "flake.nix", "nix/package.nix", "a-new-folder/file.txt", "cratesish/x.rs"]) {
    const result = plan(["docs/testing.md", path], workspace);
    assert.equal(result.full, true, path);
    const { reason, ...jobs } = result;
    assert.deepEqual(jobs, full, path);
    if (!path.startsWith("fuzz/")) assert.ok(result.reason.includes(path), result.reason);
  }
  for (const paths of [[], undefined, [""], [7]]) assert.equal(plan(paths, workspace).full, true, JSON.stringify(paths));
});

test("daily and manual runs always select every job", async () => {
  for (const EVENT of ["schedule", "workflow_dispatch"]) {
    const { reason, ...jobs } = await decide({ EVENT }, {});
    assert.deepEqual(jobs, full, EVENT);
  }
});

test("schedules, manual runs, the label and the rollback variable run everything", () => {
  for (const event of ["schedule", "workflow_dispatch", "", undefined]) assert.notEqual(wantsFull({ event }), "");
  assert.equal(wantsFull({ event: "pull_request" }), "");
  assert.notEqual(wantsFull({ event: "pull_request", labels: ["ci:full"] }), "");
  assert.notEqual(wantsFull({ event: "pull_request", selection: "full" }), "");
  assert.equal(wantsFull({ event: "pull_request", labels: ["documentation"], selection: "" }), "");
});

test("unreadable selection inputs widen to the full suite", async () => {
  const docs = {
    treePaths: () => ["docs/testing.md"],
    changedPaths: () => ["docs/testing.md"],
    workspaceCrates: () => workspace,
  };
  assert.equal((await decide({ EVENT: "pull_request", LABELS: "[]" }, docs)).full, false);
  assert.equal((await decide({ EVENT: "pull_request", LABELS: "not json" }, docs)).full, true);
  for (const LABELS of ["null", "{}", '"ci:full"', "[null]"]) {
    assert.deepEqual({ ...(await decide({ EVENT: "pull_request", LABELS }, docs)), reason: undefined }, { ...full, reason: undefined });
  }
  assert.equal((await decide({ EVENT: "pull_request", LABELS: '["ci:full"]' }, docs)).full, true);
  for (const EVENT of ["push", "merge_group"]) {
    assert.equal((await decide({ EVENT }, docs)).full, false);
    const unreadable = { ...docs, changedPaths: () => { throw new Error("missing base"); } };
    assert.equal((await decide({ EVENT }, unreadable)).full, true);
  }
  for (const broken of [
    { ...docs, changedPaths: () => { throw new Error("git diff failed"); } },
    {
      ...docs,
      treePaths: () => ["crates/ibis-cli/src/lib.rs"],
      changedPaths: () => ["crates/ibis-cli/src/lib.rs"],
      workspaceCrates: () => { throw new Error("cargo metadata failed"); },
    },
  ]) {
    const result = await decide({ EVENT: "pull_request", LABELS: "[]" }, broken);
    assert.deepEqual({ ...result, reason: undefined }, { ...full, reason: undefined });
  }
});

test("hosted checks preserve platform coverage and qualify releases from the merge queue on", () => {
  const runners = { LINUX: "linux", MACOS: "mac", WINDOWS: "windows" };
  const docs = plan(["docs/testing.md"], workspace);
  const swift = plan(["native/macos/Sources/Picker.swift"], workspace);
  for (const EVENT of ["pull_request", "merge_group", "push", "schedule"]) {
    const env = { ...runners, EVENT };
    assert.equal(hostedChecks(docs, env).images, "[]");
    assert.equal(hostedChecks(swift, env).images, EVENT === "pull_request" ? "[]" : '["mac"]');
    assert.equal(hostedChecks(full, env).release, EVENT !== "pull_request");
    assert.equal(hostedChecks(full, env).policy, true);
  }
});

test("pull requests get the fast Linux checks; every native, CSL and release check waits for the queue", () => {
  const runners = { LINUX: "linux", MACOS: "mac", WINDOWS: "windows" };
  // A workspace crate that neither the Mac app nor the desktop builds.
  const engine = { ...plan(["crates/ibis-engine/src/lib.rs"], workspace), macos: false };
  assert.equal(engine.workspace, true);
  const pr = hostedChecks(engine, { ...runners, EVENT: "pull_request" });
  assert.equal(pr.broad, false);
  assert.equal(pr.images, '["linux"]');
  const everything = hostedChecks(full, { ...runners, EVENT: "pull_request" });
  assert.equal(everything.images, '["linux"]');
  assert.deepEqual([everything.macos, everything.winui, everything.gtk, everything.csl, everything.release], [false, false, false, false, false]);
  const queue = hostedChecks(full, { ...runners, EVENT: "merge_group" });
  assert.equal(queue.images, '["linux","mac","windows"]');
  assert.deepEqual([queue.macos, queue.winui, queue.gtk, queue.csl, queue.release], [true, true, true, true, true]);
  for (const EVENT of ["merge_group", "push", "schedule"]) {
    const after = hostedChecks(engine, { ...runners, EVENT });
    assert.equal(after.broad, true);
    assert.ok(JSON.parse(after.images).includes("mac"));
    assert.equal(after.release, true);
  }
});

test("the merge queue spends a Mac only on what the Mac app builds from", () => {
  const runners = { LINUX: "linux", MACOS: "mac", WINDOWS: "windows" };
  const mac = (paths) => JSON.parse(hostedChecks(plan(paths, workspace), { ...runners, EVENT: "merge_group" }).images).includes("mac");
  for (const paths of [["docs/testing.md"], ["website/pages/index.html"], ["native/linux/src/main.rs"], ["native/windows/IbisPicker/App.cs"]]) {
    assert.equal(mac(paths), false, paths[0]);
  }
  // The app links the FFI archive, which reaches every workspace crate, and embeds the CLI.
  for (const paths of [["native/macos/Sources/Picker.swift"], ["crates/ibis-native-ffi/src/bridge.rs"], ["crates/ibis-os/src/lib.rs"], ["crates/ibis-cli/src/daemon.rs"]]) {
    assert.equal(mac(paths), true, paths[0]);
  }
  assert.equal(mac(["scripts/macos-sign.sh"]), true, "unmapped scripts, signing included, run everything");
});

test("the merge queue runs exactly the checks a push to main runs", () => {
  const runners = { LINUX: "linux", MACOS: "mac", WINDOWS: "windows" };
  const samples = [full, ...[
    ["docs/testing.md"], ["native/macos/Sources/Picker.swift"], ["native/windows/IbisPicker/App.cs"],
    ["native/linux/src/main.rs"], ["crates/ibis-engine/src/lib.rs"], ["crates/ibis-csl/src/lib.rs"],
  ].map((paths) => plan(paths, workspace))];
  for (const chosen of samples) {
    assert.deepEqual(hostedChecks(chosen, { ...runners, EVENT: "merge_group" }), hostedChecks(chosen, { ...runners, EVENT: "push" }));
  }
});

test("Rust contract edits select the full generated check without generated files in the diff", () => {
  const chosen = plan(["crates/ibis-core/src/contract/envelope.rs"], []);
  assert.equal(chosen.full, true);
  assert.equal(chosen.macos, true);
});

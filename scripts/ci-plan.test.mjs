import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { canvasInputs, checkPortablePaths, crates, decide, hostedChecks, plan, wantsFull } from "./ci-plan.mjs";
import { OUTPUTS, PARITY_PAGE } from "./generated-paths.mjs";

// The workspace's shape: core at the bottom, the desktop app and its macros apart.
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
    ["desktop-id", "ibis-desktop", "apps/desktop/src-tauri", ["ibis-core", "ibis-desktop-macros", "ibis-engine", "ibis-native"]],
    ["macros-id", "ibis-desktop-macros", "apps/desktop/src-tauri/macros", []],
    ["fuzz-id", "ibis-fuzz", "fuzz", ["ibis", "ibis-core", "ibis-sources"]],
  ].map(([id, name, dir, deps]) => ({
    id, name, manifest_path: `/work/ibis/${dir}/Cargo.toml`,
    dependencies: [...deps.map((dep) => ({ name: dep, path: `/work/ibis/${dep}` })), { name: "serde" }],
  })),
};
const workspace = crates(metadata);
const selected = (paths) => { const { reason, ...jobs } = plan(paths, workspace); return jobs; };
const none = { rust: false, workspace: false, pictures: false, csl: false, gtk: false, macos: false, winui: false, desktop: false, full: false };
const full = { rust: true, workspace: true, pictures: true, csl: true, gtk: true, macos: true, winui: true, desktop: true, full: true };

test("crates come from cargo metadata with their workspace dependencies", () => {
  assert.deepEqual(workspace.find((crate) => crate.name === "ibis-desktop"), { name: "ibis-desktop", dir: "apps/desktop/src-tauri", deps: ["ibis-core", "ibis-desktop-macros", "ibis-engine", "ibis-native"], workspace: false });
  assert.equal(workspace.find((crate) => crate.name === "ibis-core").workspace, true);
  const windows = crates({ ...metadata, workspace_root: "C:\\work\\ibis", packages: [{ ...metadata.packages[0], manifest_path: "C:\\work\\ibis\\crates\\ibis-core\\Cargo.toml" }] });
  assert.equal(windows[0].dir, "crates/ibis-core");
});

test("documentation alone runs no Rust or picture job", () => {
  assert.deepEqual(selected(["docs/testing.md", "README.md", "docs/design/picker.md", "docs/decisions/0049-local-gate.md", ".agents/skills/verify/SKILL.md", ".claude/skills", ".github/pull_request_template.md"]), none);
});

test("known content skips Cargo and canvas discovery", async () => {
  const paths = ["docs/testing.md", "docs/design/picker.md", "README.md", "CONTRIBUTING.md", "website/pages/home.html", "website/content/status.json", "docs/parity-native.json"];
  let metadataReads = 0, discoveries = 0;
  const read = {
    treePaths: () => paths,
    changedPaths: () => paths,
    workspaceCrates: () => { metadataReads++; return workspace; },
    pictureInputs: async () => { discoveries++; return new Set(); },
  };
  for (const treePaths of [() => paths, () => paths.slice(1)]) {
    const { reason, ...jobs } = await decide({ EVENT: "pull_request" }, { ...read, treePaths });
    assert.deepEqual(jobs, none);
  }
  assert.equal(metadataReads, 0);
  for (const path of ["docs/cli.md", "new note.md", "docs/illustration.png"]) {
    const result = await decide({ EVENT: "pull_request" }, {
      ...read, changedPaths: () => [path], treePaths: () => [path],
    });
    assert.equal(result.full, true, path);
  }
  assert.equal(discoveries, 0);
});

test("CLI source edits and deletions, with or without prose, skip canvas discovery", async () => {
  const path = "crates/ibis-cli/tests/human_output.rs", prose = "docs/testing.md";
  for (const [changes, tracked] of [[[path], [path]], [[path, prose], [path, prose]], [[path], []], [[path, prose], [prose]]]) {
    const { reason, ...jobs } = await decide({ EVENT: "pull_request" }, {
      treePaths: () => tracked,
      changedPaths: () => changes,
      workspaceCrates: () => workspace,
      pictureInputs: async () => { throw new Error("unexpected canvas discovery"); },
    });
    assert.deepEqual(jobs, { ...none, rust: true, workspace: true, gtk: true, macos: true, winui: true }, reason);
  }
  const removed = "apps/desktop/src-tauri/icons/128x128.png";
  const result = await decide({ EVENT: "pull_request" }, {
    treePaths: () => [prose],
    changedPaths: () => [removed, prose],
    workspaceCrates: () => workspace,
  });
  assert.equal(result.pictures, true);
  assert.match(result.reason, /was removed/);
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
    const docs = { treePaths: () => paths, changedPaths: () => paths, workspaceCrates: () => workspace, pictureInputs: async () => new Set() };
    for (const SELECTION of ["", "full"]) {
      await assert.rejects(decide({ EVENT: "pull_request", SELECTION }, docs), error);
    }
  }
});

test("a desktop-only change keeps the app's tests on all three systems and skips the workspace tests", () => {
  assert.deepEqual(selected(["apps/desktop/src-tauri/src/copy.rs"]), { ...none, rust: true, desktop: true });
  assert.deepEqual(selected(["apps/desktop/src-tauri/macros/src/lib.rs", "docs/design.md"]), { ...none, rust: true, desktop: true });
});

test("a workspace crate change tests every crate that depends on it", () => {
  for (const path of ["crates/ibis-cli/tests/lookup.rs", "fixtures/shell-wire/held-delivery.json"]) {
    assert.deepEqual(selected([path]), { ...none, rust: true, workspace: true, gtk: true, macos: true, winui: true }, path);
  }
  assert.match(plan(["crates/ibis-csl/src/lib.rs"], workspace).reason, /ibis, ibis-csl, ibis-desktop, ibis-engine, ibis-fuzz/);
  assert.doesNotMatch(plan(["crates/ibis-cli/src/lib.rs"], workspace).reason, /ibis-desktop/);
});

test("Swift-only additions, edits and deletions run only the native Mac picker lane", async () => {
  const path = "native/macos/Sources/IbisNative/PickerView.swift";
  const tests = "native/macos/Tests/IbisNativeTests/PickerTests.swift";
  for (const tracked of [[path, tests], [tests], []]) {
    const { reason, ...jobs } = await decide({ EVENT: "pull_request" }, {
      treePaths: () => tracked,
      changedPaths: () => [path, tests],
      workspaceCrates: () => workspace,
      pictureInputs: async () => { throw new Error("unexpected canvas discovery"); },
    });
    assert.deepEqual(jobs, { ...none, macos: true }, reason);
  }
});

test("the FFI, bundled host and app icon select the Mac build", () => {
  assert.deepEqual(selected(["crates/ibis-native-ffi/src/bridge.rs"]), { ...none, rust: true, macos: true });
  for (const path of ["crates/ibis-cli/src/daemon.rs", "crates/ibis-os/src/lib.rs"]) {
    assert.deepEqual(selected([path]), { ...none, rust: true, workspace: true, gtk: true, macos: true, winui: true }, path);
  }
  assert.deepEqual(selected(["apps/desktop/src-tauri/icons/icon.icns"]),
    { ...none, rust: true, macos: true, desktop: true });
});

test("native shell and packaging changes select their platform's build", () => {
  for (const path of ["native/linux/src/main.rs", "native/linux/deb/build.sh"]) {
    assert.deepEqual(selected([path]), { ...none, rust: true, gtk: true }, path);
  }
  for (const path of ["native/windows/IbisPicker/App.xaml", "native/windows/package/package.py"]) {
    assert.deepEqual(selected([path]), { ...none, rust: true, winui: true }, path);
  }
  assert.deepEqual(selected(["crates/ibis-native/src/lib.rs"]), { ...none, rust: true, workspace: true, gtk: true, macos: true, desktop: true });
  for (const path of [
    "native/linux/Cargo.lock", "crates/ibis-engine/src/picker.rs", "crates/ibis-core/src/protocol.rs",
    "fixtures/engine-contract.schema.json", "locales/en-US.ftl",
  ]) {
    const { rust, gtk, macos, winui, desktop } = selected([path]);
    assert.deepEqual({ rust, gtk, macos, winui, desktop }, { rust: true, gtk: true, macos: true, winui: true, desktop: true }, path);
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
    assert.deepEqual(selected([path]), { ...none, rust: true, workspace: true, csl: true, gtk: true, macos: true, winui: true, desktop: true }, path);
  }
  assert.equal(selected(["crates/ibis-engine/src/lib.rs"]).csl, false);
});

test("an interface change runs the pictures and the app that embeds it", () => {
  for (const path of ["apps/desktop/src/App.tsx", "apps/desktop/src/tokens.css", "apps/desktop/package.json", "apps/desktop/canvas/scenarios.ts"]) {
    assert.deepEqual(selected([path]), { ...none, rust: true, pictures: true, desktop: true }, path);
  }
  assert.deepEqual(selected(["apps/desktop/src/App.tsx", "crates/ibis-engine/src/lib.rs"]), { ...none, rust: true, workspace: true, pictures: true, gtk: true, macos: true, winui: true, desktop: true });
});

test("the canvas build can select pictures for a native asset it imports", async () => {
  const icon = "apps/desktop/src-tauri/icons/128x128.png";
  const read = {
    treePaths: () => [icon],
    changedPaths: () => [icon],
    workspaceCrates: () => workspace,
    pictureInputs: async (paths) => new Set(paths.filter((path) => path === icon)),
  };
  const { reason, ...jobs } = await decide({ EVENT: "pull_request" }, read);
  assert.deepEqual(jobs, { ...none, rust: true, pictures: true, desktop: true });
  assert.match(reason, /is a canvas build input/);
});

// This also runs without Vite when the desktop is outside the selected checks.
test("Vite reports the icon imported by the settings canvas", {
  skip: !existsSync(new URL("../apps/desktop/node_modules/vite/package.json", import.meta.url)),
}, async () => {
  const icon = "apps/desktop/src-tauri/icons/128x128.png";
  const paths = [icon, "apps/desktop/src-tauri/src/copy.rs", "docs/testing.md"];
  assert.deepEqual(await canvasInputs(paths), new Set([icon]));
});

test("website copy and the parity ledger use the existing web checks", () => {
  for (const path of ["website/pages/home.html", "website/pages/cli.html", "website/content/status.json", "docs/parity-native.json"]) {
    assert.deepEqual(selected([path]), none, path);
    assert.deepEqual(selected([path, "crates/ibis-engine/src/lib.rs"]),
      { ...none, rust: true, workspace: true, gtk: true, macos: true, winui: true, desktop: true }, path);
  }
});

test("every file gen.mjs derives runs the full suite, which checks it", async () => {
  const outputs = Object.values(OUTPUTS);
  assert.ok(outputs.includes("native/macos/Sources/IbisNative/Settings/SettingsDeclaration.swift"));
  for (const path of outputs) {
    const { reason, ...jobs } = plan([path], workspace);
    assert.deepEqual(jobs, full, path);
    const read = { treePaths: () => [path], changedPaths: () => [path], workspaceCrates: () => workspace, pictureInputs: async () => new Set() };
    assert.equal((await decide({ EVENT: "pull_request" }, read)).full, true, path);
  }
  // The script tests, which run on every pull request, compare the parity page.
  assert.deepEqual(selected([PARITY_PAGE]), none);
});

test("shared, generated, gate and unknown paths run the full suite", () => {
  for (const path of ["Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".cargo/config.toml", "crates/ibis-core/build.rs", "apps/desktop/src-tauri/build.rs",
    "crates/ibis-sources/Cargo.toml", "apps/desktop/src-tauri/Cargo.lock", "apps/desktop/rust-toolchain", "apps/desktop/.cargo/config.toml", "apps/desktop/src-tauri",
    "fixtures/cases/02-pandoc.json", ".github/workflows/ci.yml", "scripts/ci-plan.mjs", "scripts/csl-suite.mjs", "scripts/csl-bundle.mjs",
    "locales/en-US.ftl", "docs/cli.md", "apps/desktop/src/bindings.ts",
    "native/macos/Sources/IbisNative/EngineContract.swift", "native/macos/Sources/IbisNative/PickerWords.swift",
    "website/build.mjs", "plugins/ibis/plugin.json", "brand/logo.svg", ".config/nextest.toml", "fuzz/src/lib.rs", "docs/macos-metrics.swift",
    "deny.toml", "clippy.toml", "version.txt", "flake.nix", "nix/package.nix", "a-new-folder/file.txt", "apps/desktop", "cratesish/x.rs"]) {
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
    pictureInputs: async () => new Set(),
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
    {
      ...docs,
      treePaths: () => ["apps/desktop/src-tauri/icons/128x128.png"],
      changedPaths: () => ["apps/desktop/src-tauri/icons/128x128.png"],
      pictureInputs: async () => { throw new Error("canvas build failed"); },
    },
  ]) {
    const result = await decide({ EVENT: "pull_request", LABELS: "[]" }, broken);
    assert.deepEqual({ ...result, reason: undefined }, { ...full, reason: undefined });
  }
});

test("hosted checks preserve platform coverage and qualify releases after merge", () => {
  const runners = { LINUX: "linux", MACOS: "mac", WINDOWS: "windows" };
  const docs = plan(["docs/testing.md"], workspace);
  const swift = plan(["native/macos/Sources/Picker.swift"], workspace);
  const desktop = plan(["apps/desktop/src/App.tsx"], workspace);
  for (const EVENT of ["pull_request", "merge_group", "push", "schedule"]) {
    const env = { ...runners, EVENT };
    assert.equal(hostedChecks(docs, env).images, "[]");
    assert.equal(hostedChecks(swift, env).images, '["mac"]');
    assert.equal(hostedChecks(desktop, env).images, '["linux","mac","windows"]');
    assert.equal(hostedChecks(full, env).release, ["push", "schedule"].includes(EVENT));
    assert.equal(hostedChecks(full, env).policy, true);
  }
});

test("workspace Rust reaches a Mac in the merge queue but not on a pull request", () => {
  const runners = { LINUX: "linux", MACOS: "mac", WINDOWS: "windows" };
  // A workspace crate that neither the Mac app nor the desktop builds.
  const engine = { ...plan(["crates/ibis-engine/src/lib.rs"], workspace), macos: false, desktop: false };
  assert.equal(engine.workspace, true);
  const pr = hostedChecks(engine, { ...runners, EVENT: "pull_request" });
  assert.equal(pr.broad, false);
  assert.ok(!JSON.parse(pr.images).includes("mac"));
  for (const EVENT of ["merge_group", "push", "schedule"]) {
    const after = hostedChecks(engine, { ...runners, EVENT });
    assert.equal(after.broad, true);
    assert.ok(JSON.parse(after.images).includes("mac"));
    assert.equal(after.release, EVENT !== "merge_group");
  }
});

test("Rust contract edits select the full generated check without generated files in the diff", () => {
  const chosen = plan(["crates/ibis-core/src/contract/envelope.rs"], []);
  assert.equal(chosen.full, true);
  assert.equal(chosen.desktop, true);
});

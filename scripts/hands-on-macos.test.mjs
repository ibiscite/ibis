// Exercise helpers only: never run the installer, network, app or real settings.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

const source = readFileSync(new URL("./hands-on-macos.sh", import.meta.url), "utf8");
const helpers = source.split("# Main:")[0];
const quote = (value) => `'${value.replaceAll("'", "'\\''")}'`;
const skip = process.platform === "win32";
function fixture(t) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "ibis-hands-on-")));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  return { root, run: (body) => spawnSync("bash", ["-c", `${helpers}\ndir=${quote(root)}\n${body}`], {
    encoding: "utf8", timeout: 10_000,
  }) };
}

test("checksums require exactly one well-formed entry per asset and strict verification", { skip }, (t) => {
  const { root, run } = fixture(t);
  const assets = ["Ibis-macOS-Apple-silicon.dmg", "ibis-macOS-Apple-silicon.tar.gz"];
  const lines = assets.map((name) => {
    writeFileSync(join(root, name), name);
    return `${createHash("sha256").update(name).digest("hex")}  ${name}`;
  });
  const invoke = () => run(`
    system=macOS-Apple-silicon target=aarch64-apple-darwin
    shasum() {
      [ "$*" = '-a 256 --strict -c checked-sums.txt' ] || return 99
      echo STRICT_CHECK >&2
      command shasum "$@"
    }
    verify_downloads`);
  const manifest = join(root, "SHA256SUMS-aarch64-apple-darwin.txt");
  for (const bad of [
    [lines[0]], [lines[1]], [...lines, lines[1]],
    [lines[0], `bad  ${assets[1]}`],
    [lines[0], lines[1].replace("  ", "\t")],
    [...lines, `bad  ${assets[1]}`],
  ]) {
    writeFileSync(manifest, `${bad.join("\n")}\n`);
    const result = invoke();
    assert.notEqual(result.status, 0, result.stdout + result.stderr);
    assert.doesNotMatch(result.stderr, /STRICT_CHECK/, "invalid manifest must fail before verification");
  }
  writeFileSync(manifest, `${lines.join("\n")}\n`);
  const valid = invoke();
  assert.equal(valid.status, 0, valid.stdout + valid.stderr);
  writeFileSync(join(root, assets[1]), "tampered executable");
  const mismatch = invoke();
  assert.notEqual(mismatch.status, 0);
  assert.match(mismatch.stderr, /STRICT_CHECK/);
});

test("Apple silicon, also under Rosetta, selects its assets and Intel is refused", { skip }, (t) => {
  const { run } = fixture(t);
  for (const [machine, translated, expected] of [
    ["arm64", "", "macOS-Apple-silicon aarch64-apple-darwin"],
    ["x86_64", "1", "macOS-Apple-silicon aarch64-apple-darwin"],
    ["x86_64", "0", null],
    ["x86_64", "", null],
  ]) {
    const result = run(`
      uname() { echo ${quote(machine)}; }
      sysctl() { [ "$*" = '-in sysctl.proc_translated' ] || return 99; echo ${quote(translated)}; }
      choose_assets
      echo "$system $target"`);
    if (expected === null) {
      assert.notEqual(result.status, 0);
      assert.match(result.stderr, /Apple silicon/);
    } else {
      assert.equal(result.status, 0, result.stderr);
      assert.equal(result.stdout.trim(), expected);
    }
  }
});

test("symlinked files, dangling links and symlinked parents are refused without writing", { skip }, (t) => {
  const { root, run } = fixture(t);
  writeFileSync(join(root, "document"), "keep me");
  mkdirSync(join(root, "outside"));
  symlinkSync(join(root, "document"), join(root, "results.txt"));
  symlinkSync(join(root, "missing"), join(root, "dangling"));
  symlinkSync(join(root, "outside"), join(root, "parent"));
  for (const path of ["results.txt", "dangling", "parent/new-file", "outside"]) {
    assert.notEqual(run(`regular_destination "$dir/${path}"`).status, 0, path);
  }
  assert.equal(run('regular_destination "$dir/new-file"').status, 0);
  assert.equal(readFileSync(join(root, "document"), "utf8"), "keep me");
});


test("--manual refuses to launch while either Ibis app is running", { skip }, (t) => {
  const { run } = fixture(t);
  for (const processName of ["IbisNative", "ibis-desktop"]) {
    const result = run(`
      pgrep() { [ "$#" = 2 ] && [ "$1" = -x ] && [ "$2" = ${quote(processName)} ]; }
      launch_fixture() { echo LAUNCHED; return 99; }
      manual_check`);
    assert.equal(result.status, 1, processName + ": " + result.stdout + result.stderr);
    assert.match(result.stderr, /Quit all running Ibis apps before testing the shortcut/);
    assert.equal(result.stdout, "");
  }
});

test("manual EOF exits without recording an answer", { skip }, (t) => {
  const { root, run } = fixture(t);
  const result = run('exec 3</dev/null\nask "Did the invented reference appear?"');
  assert.equal(result.status, 1, result.stderr);
  assert.equal(existsSync(join(root, "results.txt")), false);
});

test("a failed copy detaches the image without publishing the staged app", { skip }, (t) => {
  const { root, run } = fixture(t);
  const result = run(`
    system=macOS-Apple-silicon
    hdiutil() { echo "IMAGE $*"; }
    ditto() { return 41; }
    arm_cleanup
    stage_app`);
  assert.equal(result.status, 41, result.stderr);
  assert.match(result.stdout, /IMAGE attach .*Ibis-macOS-Apple-silicon[.]dmg\nIMAGE detach -quiet /);
  assert.equal(existsSync(join(root, "check/Ibis Nightly.app")), false);
});

test("native staging checks the bundle metadata and preserves existing user settings", { skip }, (t) => {
  for (const [identifier, executable, status] of [
    ["com.ibiscite.ibis.native", "IbisNative", 0],
    ["com.ibiscite.ibis.nightly", "IbisNative", 1],
    ["com.ibiscite.ibis.native", "ibis-desktop", 1],
  ]) {
    const { root, run } = fixture(t);
    const saved = join(root, "Library/Application Support/com.ibiscite.ibis.native/settings.json");
    mkdirSync(join(saved, ".."), { recursive: true });
    writeFileSync(saved, "saved synthetic settings");
    const result = run(`
      HOME="$dir" system=macOS-Apple-silicon
      hdiutil() { :; }
      ditto() {
        [ "$2" = "$dir/check/Ibis Nightly.app" ] && [ -f "$dir/check/.metadata_never_index" ] || return 99
        mkdir -p "$2/Contents"
      }
      codesign() { [ "$*" = "--verify --deep --strict $dir/check/Ibis Nightly.app" ]; }
      plutil() {
        case "$2" in
          CFBundleIdentifier) echo ${quote(identifier)} ;;
          CFBundleExecutable) echo ${quote(executable)} ;;
          CFBundleShortVersionString) echo 9.9.9-nightly.209912312359 ;;
        esac
      }
      stage_app
      echo "$version"`);
    assert.equal(result.status, status, result.stdout + result.stderr);
    if (status === 0) assert.equal(result.stdout.trim(), "9.9.9-nightly.209912312359");
    assert.equal(readFileSync(saved, "utf8"), "saved synthetic settings");
  }
});

test("interrupted package checks release their mount and terminate their own app", { skip }, (t) => {
  const { run } = fixture(t);
  const result = run(`
    app_pid=41 mount="$dir/mounted" app="$dir/check/Ibis Nightly.app"
    mkdir -p "$app"
    lsregister=unregister
    unregister() { [ "$#" = 2 ] && [ "$1" = -u ] && [ "$2" = "$app" ] && echo UNREGISTER; }
    kill() { if [ "$1" = -TERM ]; then command kill "$@"; else echo "STOP $*"; fi; }
    wait() { echo "WAIT $*"; }
    hdiutil() { echo "IMAGE $*"; }
    arm_cleanup
    kill -TERM "$$"`);
  assert.equal(result.status, 143, result.stderr);
  assert.match(result.stdout, /^STOP 41\nWAIT 41\nUNREGISTER\nIMAGE detach -quiet /);
});

test("tests stage in the canonical private temporary folder, never a synced one", { skip }, (t) => {
  const { root, run } = fixture(t);
  const real = join(root, "private-var", "T");
  mkdirSync(real, { recursive: true });
  symlinkSync(join(root, "private-var"), join(root, "var"));
  const found = run(`getconf() { [ "$1" = DARWIN_USER_TEMP_DIR ] && echo ${quote(join(root, "var", "T"))}/; }
    test_base`);
  assert.equal(found.status, 0, found.stderr);
  assert.equal(found.stdout.trim(), realpathSync(real));
  assert.notEqual(run("getconf() { :; }\n    test_base").status, 0);
});

test("retry keeps the staged bundle and evidence while unregistering its exact path on TERM", { skip }, (t) => {
  const { root, run } = fixture(t);
  const base = join(root, "T");
  const generated = join(base, "ibis-test-20991231-235959.ABC123");
  const app = join(generated, "check/Ibis Nightly.app");
  const evidence = join(generated, "journey/proof");
  mkdirSync(app, { recursive: true });
  mkdirSync(join(generated, "journey"));
  writeFileSync(join(generated, "check/.metadata_never_index"), "");
  writeFileSync(evidence, "invented evidence");
  const shell = `
    codesign() { [ "$4" = ${quote(app)} ]; }
    plutil() { case "$2" in CFBundleIdentifier) echo com.ibiscite.ibis.native;; CFBundleExecutable) echo IbisNative;;
                CFBundleShortVersionString) echo 9.9.9-nightly.209912312359;; esac; }
    lsregister=unregister scripts="$dir/scripts"
    unregister() {
      [ "$#" = 2 ] && [ "$1" = -u ] && [ "$2" = ${quote(app)} ] || return 99
      echo UNREGISTER
    }
    reuse_staged_app ${quote(generated)} ${quote(base)}
    arm_cleanup
    python3() {
      [ "$2" = --app ] && [ "$3" = ${quote(app)} ] || return 99
      echo JOURNEY
      kill -TERM "$$"
    }
    run_journey`;
  const result = run(shell);
  assert.equal(result.status, 143, result.stdout + result.stderr);
  assert.equal(result.stdout, "JOURNEY\nUNREGISTER\n");
  assert.equal(existsSync(app), true);
  assert.equal(readFileSync(evidence, "utf8"), "invented evidence");
  const unrelated = join(root, "unrelated");
  mkdirSync(unrelated);
  assert.notEqual(run(`reuse_staged_app ${quote(unrelated)} ${quote(base)}`).status, 0);
  rmSync(app, { recursive: true });
  symlinkSync(unrelated, app);
  const refused = run(shell);
  assert.notEqual(refused.status, 0);
  assert.doesNotMatch(refused.stdout, /JOURNEY|UNREGISTER/);
});

test("cleanup accepts an absent staged registration and rejects a retained one", { skip }, (t) => {
  const { run } = fixture(t);
  const shell = `
    app="$dir/check/Ibis Nightly.app"
    mkdir -p "$app"
    lsregister=registry
    registry() {
      case "$1" in
        -u) [ "$2" = "$app" ] || return 99; return 1 ;;
        -dump)
          printf 'path: %s (0x12)\n' "$dir/unrelated/Ibis Nightly.app"
          if [ "$retained" = yes ]; then printf 'path: %s (0x34)\n' "$app"; fi
          ;;
      esac
    }
    arm_cleanup`;
  assert.equal(run(`retained=no
${shell}`).status, 0);
  const retained = run(`retained=yes
${shell}`);
  assert.equal(retained.status, 1);
  assert.match(retained.stderr, /Could not unregister the generated test app/);
});

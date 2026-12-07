import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./macos-grant-paste.sh", import.meta.url));
const skip = process.platform !== "darwin";
const identifier = "org.example.paste-fixture";

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), "ibis-grant-paste-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  // No command in this stub reaches the system or user permission store.
  writeFileSync(join(dir, "sudo"), `#!/bin/sh
case "$1:$2" in
  test:-f|killall:tccd) [ "$1" = killall ] ;;
  sqlite3:*)
    case "$3" in
      INSERT*) printf '%s\n' "$3" ;;
      SELECT*) printf '2\n' ;;
      *) exit 2 ;;
    esac ;;
  *) exit 2 ;;
esac
`, { mode: 0o755 });
  const run = (app, runner = "github-hosted") => spawnSync("/bin/bash", [script, app], {
    encoding: "utf8",
    env: { PATH: `${dir}:/usr/bin:/bin`, HOME: dir, RUNNER_ENVIRONMENT: runner, LC_ALL: "C" },
  });
  const requirement = (app) => {
    const result = run(app);
    assert.equal(result.status, 0, result.stdout + result.stderr);
    const inserts = result.stdout.split("\n").filter((line) => line.startsWith("INSERT "));
    assert.equal(inserts.length, 2);
    const blob = (line) => line.match(/X'([0-9a-f]+)'/)[1];
    assert.equal(blob(inserts[0]), blob(inserts[1]));
    const file = join(dir, "grant.csreq");
    writeFileSync(file, Buffer.from(blob(inserts[0]), "hex"));
    return file;
  };
  return { dir, run, requirement };
}

function adhoc(dir, name, exitCode) {
  const app = join(dir, `${name}.app`);
  mkdirSync(join(app, "Contents/MacOS"), { recursive: true });
  writeFileSync(join(app, "Contents/Info.plist"), `<?xml version="1.0"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>${identifier}</string>
<key>CFBundleExecutable</key><string>Fixture</string>
</dict></plist>`);
  execFileSync("/usr/bin/clang", ["-x", "c", "-", "-o", join(app, "Contents/MacOS/Fixture")], {
    input: `int main(void) { return ${exitCode}; }\n`,
  });
  execFileSync("/usr/bin/codesign", ["--force", "--sign", "-", app], { stdio: "pipe" });
  return app;
}

function verify(app, ...options) {
  return spawnSync("/usr/bin/codesign", ["--verify", "--strict", ...options, app], {
    encoding: "utf8", env: { ...process.env, LC_ALL: "C" },
  });
}

function requirementText(file) {
  return execFileSync("/usr/bin/csreq", ["-r", file, "-t"], { encoding: "utf8" }).trim();
}

test("the ad-hoc paste grant matches only the verified code", { skip }, (t) => {
  const f = fixture(t);
  const staged = adhoc(f.dir, "Staged Fixture", 0);
  const wrong = adhoc(f.dir, "Other Fixture", 1);
  assert.equal(verify(wrong).status, 0);

  const requirement = f.requirement(staged);
  assert.match(requirementText(requirement), /^identifier "org\.example\.paste-fixture" and cdhash H"[0-9a-f]{40}"$/);
  const matched = verify(staged, "-R", requirement);
  assert.equal(matched.status, 0, matched.stderr);
  const rejected = verify(wrong, "-R", requirement);
  assert.equal(rejected.status, 3, rejected.stderr);
  assert.match(rejected.stderr, /failed to satisfy specified code requirement/);
});

test("a certificate-signed app keeps its designated requirement", { skip }, (t) => {
  const f = fixture(t);
  const app = "/System/Applications/TextEdit.app";
  const signature = spawnSync("/usr/bin/codesign", ["-d", "-r-", app], { encoding: "utf8" });
  assert.equal(signature.status, 0, signature.stderr);
  const designated = (signature.stdout + signature.stderr).match(/^designated => (.+)$/m)[1];
  assert.equal(requirementText(f.requirement(app)), designated);
});

test("the grant refuses non-hosted runners", { skip }, (t) => {
  const result = fixture(t).run("missing.app", "self-hosted");
  assert.equal(result.status, 1);
  assert.equal(result.stdout.trim(), "::error::Only a hosted runner may change its permission store.");
  assert.equal(result.stderr, "");
});

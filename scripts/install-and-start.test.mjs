import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./install-and-start.sh", import.meta.url));
const skip = process.platform === "win32";

function fixture(t, platform, desktop = platform === "macOS" ? "custom-desktop" : "ibis-desktop.exe") {
  const dir = mkdtempSync(join(tmpdir(), "ibis-install-smoke-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const folder of ["bin", "dist", "temp", "installed"]) mkdirSync(join(dir, folder));
  const stub = (name, source) => writeFileSync(join(dir, "bin", name), `#!/usr/bin/env node\n${source}`, { mode: 0o755 });
  // List the command before the desktop app to prove selection uses identity.
  stub("find", String.raw`const { execFileSync } = require("node:child_process");
const files = execFileSync("/usr/bin/find", process.argv.slice(2), { encoding: "utf8" }).trim().split("\n");
console.log(files.sort((a, b) => Number(b.endsWith("/ibis") || b.endsWith("/ibis.exe")) - Number(a.endsWith("/ibis") || a.endsWith("/ibis.exe"))).join("\n"));`);
  const smoke = `const { appendFileSync } = require("node:fs");
const { basename } = require("node:path");
const app = process.argv.at(-1);
appendFileSync(process.env.STARTED, basename(app) + "\\n");
if (basename(app) !== process.env.DESKTOP) process.exit(42);`;
  stub("python", smoke);
  stub("python3", smoke);
  return {
    dir, stub, desktop,
    run: (options = {}) => spawnSync("bash", [script], { cwd: dir, encoding: "utf8", timeout: 120_000, // a hang guard, not a budget: stub starts are slow on a loaded machine
      env: { ...process.env, PATH: `${join(dir, "bin")}:${dirname(process.execPath)}:${process.env.PATH}`, RUNNER_OS: platform,
        RUNNER_TEMP: join(dir, "temp"), FIXTURE: dir, DESKTOP: desktop, STARTED: join(dir, "started"),
        IBIS_INSTALLED_JOURNEY: "0", RUNNER_ENVIRONMENT: "self-hosted", ARTIFACT_REVISION: "", ...options } }),
    started: () => readFileSync(join(dir, "started"), "utf8").trim().split("\n"),
  };
}

function macBundle(f, name, identifier) {
  const app = join(f.dir, "temp/ibis-dmg", name);
  mkdirSync(join(app, "Contents/MacOS"), { recursive: true });
  writeFileSync(join(app, "Contents/Info.plist"), `<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>${f.desktop}</string><key>CFBundleIdentifier</key><string>${identifier}</string></dict></plist>`);
  writeFileSync(join(app, "Contents/MacOS", f.desktop), "invented executable", { mode: 0o755 });
  writeFileSync(join(app, "Contents/MacOS/ibis"), "#!/bin/sh\nexit 0\n", { mode: 0o755 });
  f.stub("hdiutil", "");
  f.stub("codesign", "");
  f.stub("ditto", `require("node:fs").cpSync(process.argv[2], process.argv[3], { recursive: true });`);
  if (process.platform !== "darwin") f.stub("plutil", String.raw`const { readFileSync } = require("node:fs");
const [option, key, format, output, destination, file] = process.argv.slice(2);
if ([option, format, output, destination].join(" ") !== "-extract raw -o -") process.exit(2);
const match = readFileSync(file, "utf8").match(new RegExp("<key>" + key + "</key><string>([^<]+)</string>"));
if (!match) process.exit(2);
console.log(match[1]);`);
}

test("macOS install smoke starts CFBundleExecutable when the sidecar is listed first", { skip }, (t) => {
  const f = fixture(t, "macOS");
  macBundle(f, "Ibis.app", "com.ibiscite.ibis");
  const result = f.run();
  assert.equal(result.status, 0, result.stdout + result.stderr);
  assert.deepEqual(f.started(), [f.desktop]);
});

test("the installed Mac journey takes the native identity and app bundle from the disk image", { skip }, (t) => {
  const f = fixture(t, "macOS", "IbisNative");
  macBundle(f, "Ibis Nightly.app", "com.ibiscite.ibis.native");
  mkdirSync(join(f.dir, "scripts"));
  writeFileSync(join(f.dir, "scripts/ci-native-journey.sh"), 'printf "%s\\n" "$@" > "$FIXTURE/journey-args"\n');
  const result = f.run({ IBIS_INSTALLED_JOURNEY: "1", IDENTIFIER: "com.ibiscite.ibis.nightly" });
  assert.equal(result.status, 0, result.stdout + result.stderr);
  assert.deepEqual(readFileSync(join(f.dir, "journey-args"), "utf8").trim().split("\n"), [
    "python3", "scripts/smoke-native.py", "--journey",
    "--app", join(f.dir, "temp/Applications/Ibis Nightly.app"),
    "--output", "screenshots/journey-macOS",
    "--identifier", "com.ibiscite.ibis.native",
  ]);
  assert.deepEqual(f.started(), ["IbisNative"]);
});

test("a hosted runner grants paste to the staged bundle and the evidence names the tested commit", { skip }, (t) => {
  const f = fixture(t, "macOS", "IbisNative");
  macBundle(f, "Ibis Nightly.app", "com.ibiscite.ibis.native");
  mkdirSync(join(f.dir, "scripts"));
  writeFileSync(join(f.dir, "scripts/ci-native-journey.sh"), 'printf "%s\\n" "$@" > "$FIXTURE/journey-args"\n');
  writeFileSync(join(f.dir, "scripts/macos-grant-paste.sh"), 'printf "%s\\n" "$@" > "$FIXTURE/granted"\n');
  const revision = "0123456789abcdef0123456789abcdef01234567";
  const result = f.run({ IBIS_INSTALLED_JOURNEY: "1", IDENTIFIER: "com.ibiscite.ibis.nightly",
    RUNNER_ENVIRONMENT: "github-hosted", ARTIFACT_REVISION: revision });
  assert.equal(result.status, 0, result.stdout + result.stderr);
  const app = join(f.dir, "temp/Applications/Ibis Nightly.app");
  assert.equal(readFileSync(join(f.dir, "granted"), "utf8").trim(), app);
  assert.deepEqual(readFileSync(join(f.dir, "journey-args"), "utf8").trim().split("\n").slice(-2), ["--artifact-revision", revision]);
});

test("the installed Mac check rejects native metadata with the Tauri bundle identifier", { skip }, (t) => {
  const f = fixture(t, "macOS", "IbisNative");
  macBundle(f, "Ibis Nightly.app", "com.ibiscite.ibis.nightly");
  const result = f.run({ IDENTIFIER: "com.ibiscite.ibis.native" });
  assert.equal(result.status, 1, result.stdout + result.stderr);
  assert.match(result.stdout + result.stderr, /Wrong native Mac bundle identifier/);
});

test("Windows NSIS smoke starts ibis-desktop.exe with a CLI sidecar present", { skip }, (t) => {
  const f = fixture(t, "Windows");
  const populate = String.raw`for (const name of ["ibis.exe", "ibis-desktop.exe"]) fs.writeFileSync(path.join(dir, name), "invented executable");
fs.writeFileSync(path.join(dir, "uninstall.exe"), "#!/usr/bin/env node\nrequire('node:fs').rmSync(require('node:path').join(__dirname, 'ibis-desktop.exe'));\n");
fs.chmodSync(path.join(dir, "uninstall.exe"), 0o755);`;
  f.stub("pwsh", `const fs = require("node:fs"), path = require("node:path");
const dir = path.join(process.env.FIXTURE, "installed");
const command = process.argv.at(-1);
if (command.includes("Get-ChildItem")) {
  if (fs.existsSync(path.join(process.env.FIXTURE, "installed-nsis"))) console.log("invented-key");
} else if (command.includes("Get-ItemProperty")) console.log(path.join(dir, "uninstall.exe"));
else process.exit(2);`);
  f.stub("cygpath", "console.log(process.argv.at(-1));");
  // Synthetic installers only create/remove fixture files; no installer is built or run.
  writeFileSync(join(f.dir, "dist/Ibis-Windows-setup.exe"), `#!/usr/bin/env node
const fs = require("node:fs"), path = require("node:path");
const dir = path.join(process.env.FIXTURE, "installed");
${populate}
fs.writeFileSync(path.join(process.env.FIXTURE, "installed-nsis"), "yes");`, { mode: 0o755 });
  const result = f.run();
  assert.equal(result.status, 0, result.stdout + result.stderr);
  assert.deepEqual(f.started(), [f.desktop]);
});

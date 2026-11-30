// Explicit opt-in: exercises actual macOS tools with a disposable identity.
// No trust changes, app execution, repository secrets or personal app data.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, copyFileSync, readFileSync, readdirSync, readlinkSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const script = fileURLToPath(new URL("./macos-sign.sh", import.meta.url));
const buildDmg = fileURLToPath(new URL("./native-macos-dmg.sh", import.meta.url));
const layout = fileURLToPath(new URL("./native-macos-dmg/", import.meta.url));
const enabled = process.platform === "darwin" && process.env.IBIS_TEST_MACOS_SIGNING === "1";

test("two real signed DMGs and update archives retain the same requirement", { skip: !enabled }, () => {
  const dir = mkdtempSync(join(tmpdir(), "ibis-sign-native-"));
  const run = (command, args, options = {}) => {
    const result = spawnSync(command, args, { encoding: "utf8", timeout: 60000, ...options });
    assert.equal(result.status, 0, `${command}: ${result.stderr}`);
    return result.stdout;
  };
  const keychains = run("security", ["list-keychains", "-d", "user"]);
  try {
    writeFileSync(join(dir, "req.cnf"), `[req]\ndistinguished_name=dn\nx509_extensions=ext\nprompt=no\n[dn]\nCN=Ibis Disposable Test\n[ext]\nbasicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=critical,codeSigning\n`);
    run("/usr/bin/openssl", ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-config", join(dir, "req.cnf"), "-keyout", join(dir, "key.pem"), "-out", join(dir, "cert.pem")]);
    run("/usr/bin/openssl", ["pkcs12", "-export", "-inkey", join(dir, "key.pem"), "-in", join(dir, "cert.pem"), "-out", join(dir, "identity.p12"), "-passout", "pass:disposable-test"]);
    const leaf = run("/usr/bin/openssl", ["x509", "-in", join(dir, "cert.pem"), "-noout", "-fingerprint", "-sha1"]).split("=")[1].replaceAll(":", "").trim().toLowerCase();
    const requirements = [];
    for (const version of [1, 2]) {
      const source = join(dir, `source${version}`);
      const app = join(source, "Ibis Nightly.app");
      mkdirSync(join(app, "Contents", "MacOS"), { recursive: true });
      writeFileSync(join(dir, "main.c"), `int main(void) { return ${version}; }\n`);
      run("clang", [join(dir, "main.c"), "-o", join(app, "Contents", "MacOS", "test")]);
      copyFileSync(join(app, "Contents", "MacOS", "test"), join(app, "Contents", "MacOS", "ibis"));
      run("codesign", ["--force", "--sign", "-", join(app, "Contents", "MacOS", "ibis")]);
      writeFileSync(join(app, "Contents", "Info.plist"), `<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.ibiscite.ibis.native</string><key>CFBundleExecutable</key><string>test</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleVersion</key><string>${version}</string></dict></plist>`);
      run("codesign", ["--force", "--sign", "-", app]);
      const dist = join(dir, `dist${version}`);
      mkdirSync(dist);
      run("tar", ["-czf", join(dist, "Ibis-macOS-Apple-silicon.app.tar.gz"), "-C", source, "Ibis Nightly.app"], { env: { ...process.env, COPYFILE_DISABLE: "1" } });
      run("bash", [buildDmg, app, join(dist, "Ibis-macOS-Apple-silicon.dmg")]);
      writeFileSync(join(dist, "ibis-macOS-Apple-silicon.tar.gz"), "unchanged CLI fixture");
      const env = { ...process.env, MACOS_SIGNING_P12: readFileSync(join(dir, "identity.p12")).toString("base64"), MACOS_SIGNING_P12_PASSWORD: "disposable-test", MACOS_SIGNING_LEAF: leaf };
      run("bash", [script, "sign", dist, "macOS-Apple-silicon", "com.ibiscite.ibis.native"], { env });
      assert.equal(readFileSync(join(dist, "ibis-macOS-Apple-silicon.tar.gz"), "utf8"), "unchanged CLI fixture");
      run("shasum", ["-a", "256", "--check", "SHA256SUMS-aarch64-apple-darwin.txt"], { cwd: dist });
      const extracted = join(dir, `extracted${version}`);
      mkdirSync(extracted);
      run("tar", ["-xzf", join(dist, "Ibis-macOS-Apple-silicon.app.tar.gz"), "-C", extracted]);
      const signed = join(extracted, "Ibis Nightly.app");
      run("bash", [script, "requirement", signed, "com.ibiscite.ibis.native", leaf]);
      run("codesign", ["--verify", "--strict", `-R=certificate leaf = H"${leaf}"`, join(signed, "Contents", "MacOS", "ibis")]);
      // codesign writes its display output to stderr.
      const display = spawnSync("codesign", ["-d", "-r-", signed], { encoding: "utf8" });
      assert.equal(display.status, 0);
      requirements.push((display.stdout + display.stderr).match(/^designated => (.+)$/m)[1]);
      const mount = join(dir, `mount${version}`);
      run("hdiutil", ["attach", "-readonly", "-nobrowse", "-mountpoint", mount, join(dist, "Ibis-macOS-Apple-silicon.dmg")]);
      try {
        run("bash", [script, "requirement", join(mount, "Ibis Nightly.app"), "com.ibiscite.ibis.native", leaf]);
        assert.deepEqual(readdirSync(mount).filter(name => !name.startsWith(".")).sort(), ["Applications", "Ibis Nightly.app"]);
        assert.equal(readlinkSync(join(mount, "Applications")), "/Applications");
        assert.deepEqual(readFileSync(join(mount, ".DS_Store")), readFileSync(join(layout, "FinderLayout.dsstore")));
        assert.deepEqual(readFileSync(join(mount, ".background.tiff")), readFileSync(join(layout, "Background.tiff")));
      } finally {
        run("hdiutil", ["detach", mount]);
      }
    }
    assert.equal(requirements[0], requirements[1]);
    assert.equal(run("security", ["list-keychains", "-d", "user"]), keychains);
    assert.ok(!run("hdiutil", ["info"]).includes(dir), "no test disk image remains mounted");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

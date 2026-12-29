// The requirement check in scripts/macos-sign.sh refuses any app that is not
// the expected Ibis signed with the pinned certificate (#1242). macOS tools
// are stubbed; the shell under test is the real script.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const script = fileURLToPath(new URL("./macos-sign.sh", import.meta.url));
const leaf = "0123456789abcdef0123456789abcdef01234567";

function check({ bundle, designated }, identifier = "com.ibiscite.ibis.native") {
  const dir = mkdtempSync(join(tmpdir(), "ibis-sign-"));
  try {
    writeFileSync(join(dir, "plutil"), `#!/bin/sh\necho '${bundle}'\n`);
    // codesign -d -r- writes the requirement to stderr, after other lines.
    writeFileSync(join(dir, "codesign"), `#!/bin/sh\ncase "$*" in *--verify*) exit 0;; esac\necho 'Executable=/x' >&2\necho '${designated}' >&2\n`);
    for (const tool of ["plutil", "codesign"]) chmodSync(join(dir, tool), 0o755);
    return spawnSync("bash", [script, "requirement", "Ibis.app", identifier, leaf], {
      encoding: "utf8",
      env: { ...process.env, PATH: `${dir}:${process.env.PATH}` },
    });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const pinned = `designated => identifier "com.ibiscite.ibis.native" and certificate leaf = H"${leaf}"`;

test("the pinned certificate and identifier pass", { skip: process.platform === "win32" }, () => {
  const result = check({ bundle: "com.ibiscite.ibis.native", designated: pinned });
  assert.equal(result.status, 0, result.stderr);
});

test("another certificate, an ad-hoc hash or another app is refused", { skip: process.platform === "win32" }, () => {
  for (const [what, app] of [
    ["another certificate", { bundle: "com.ibiscite.ibis.native", designated: pinned.replace(leaf, "f".repeat(40)) }],
    ["an ad-hoc build", { bundle: "com.ibiscite.ibis.native", designated: 'designated => cdhash H"8d967bc8"' }],
    ["an unsigned build", { bundle: "com.ibiscite.ibis.native", designated: "code object is not signed at all" }],
    ["stable signed as nightly", { bundle: "com.ibiscite.ibis", designated: pinned }],
  ]) {
    const result = check(app);
    assert.notEqual(result.status, 0, what);
    assert.match(result.stderr, /expected/, what);
  }
});

test("hostile archives are rejected before touching a keychain", { skip: process.platform === "win32" }, () => {
  const dir = mkdtempSync(join(tmpdir(), "ibis-sign-archive-"));
  try {
    writeFileSync(join(dir, "security"), '#!/bin/sh\ntouch "$CALLED"\nexit 1\n');
    chmodSync(join(dir, "security"), 0o755);
    for (const kind of ["traversal", "symlink", "two-apps"]) {
      const generated = spawnSync("python3", ["-c", `import sys, tarfile
with tarfile.open(sys.argv[1], 'w:gz') as archive:
    for name in ({'traversal': ['../escaped'], 'symlink': ['Ibis.app'], 'two-apps': ['One.app', 'Two.app']}[sys.argv[2]]):
        info = tarfile.TarInfo(name)
        info.type = tarfile.SYMTYPE if sys.argv[2] == 'symlink' else tarfile.DIRTYPE
        info.linkname = '../../escaped' if sys.argv[2] == 'symlink' else ''
        archive.addfile(info)
`, join(dir, "Ibis-macOS-Apple-silicon.app.tar.gz"), kind], { encoding: "utf8" });
      assert.equal(generated.status, 0, generated.stderr);
      const result = spawnSync("bash", [script, "sign", dir, "macOS-Apple-silicon", "com.ibiscite.ibis.native"], {
        encoding: "utf8", env: { ...process.env, PATH: `${dir}:${process.env.PATH}`, CALLED: join(dir, "called"), MACOS_SIGNING_P12: "unused", MACOS_SIGNING_P12_PASSWORD: "unused", MACOS_SIGNING_LEAF: leaf },
      });
      assert.notEqual(result.status, 0, kind);
      assert.equal(existsSync(join(dir, "called")), false, kind);
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

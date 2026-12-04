import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { NAME, SYSTEMS, bundle, manifest, server, systemOf, version } from "./mcpb.mjs";

test("each bundle runs `ibis mcp` on its own system with the release version", () => {
  for (const [system, { platform }] of Object.entries(SYSTEMS)) {
    const shown = manifest(system);
    assert.equal(shown.manifest_version, "0.3");
    assert.deepEqual(shown.compatibility.platforms, [platform]);
    assert.equal(shown.version, version());
    assert.equal(shown.server.type, "binary");
    assert.deepEqual(shown.server.mcp_config.args, ["mcp", "--app-libraries"]);
  }
});

test("a bundle is made from one system's archives", () => {
  assert.equal(systemOf(["dist/ibis-macOS-Apple-silicon.tar.gz", "dist/ibis-macOS-Intel.tar.gz"]), "macOS");
  assert.equal(systemOf(["ibis-Linux.tar.gz"]), "Linux");
  assert.throws(() => systemOf(["ibis-macOS-Intel.tar.gz", "ibis-Linux.tar.gz"]), /one system's/);
  assert.throws(() => systemOf([]), /one system's/);
});

test("a bundle holds the command, its notices, the icon and the manifest", () => {
  const work = mkdtempSync(join(tmpdir(), "ibis-mcpb-test-"));
  try {
    const cli = join(work, "cli");
    execFileSync("mkdir", [cli]);
    for (const file of ["LICENSE", "NOTICE.md", "THIRD-PARTY-NOTICES.txt"]) writeFileSync(join(cli, file), `invented ${file}\n`);
    const archive = join(work, "ibis-Linux.tar.gz");
    const command = (shown) => {
      writeFileSync(join(cli, "ibis"), `#!/bin/sh\necho 'ibis ${shown}'\n`, { mode: 0o755 });
      execFileSync("tar", ["-czf", archive, "-C", cli, "."]);
    };
    const out = join(work, "ibis-mcp-Linux.mcpb");
    // Another release's command is refused, and the bundle already there stays.
    writeFileSync(out, "earlier bundle");
    command("0.0.1-invented");
    assert.throws(() => bundle(out, [archive]), /not ibis/);
    assert.equal(readFileSync(out, "utf8"), "earlier bundle");
    command(version());
    assert.equal(bundle(out, [archive]), "Linux");
    const listed = execFileSync("unzip", ["-Z1", out], { encoding: "utf8" }).split("\n").filter(Boolean).sort();
    assert.deepEqual(listed, ["LICENSE", "NOTICE.md", "THIRD-PARTY-NOTICES.txt", "ibis", "icon.png", "manifest.json"]);
    const shown = JSON.parse(execFileSync("unzip", ["-p", out, "manifest.json"], { encoding: "utf8" }));
    assert.deepEqual(shown, manifest("Linux"));
    const mode = execFileSync("unzip", ["-Z", out, "ibis"], { encoding: "utf8" });
    assert.match(mode, /^-rwxr-xr-x/);
    assert.equal(readFileSync(join(cli, "ibis"), "utf8"), execFileSync("unzip", ["-p", out, "ibis"], { encoding: "utf8" }));
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test("the registry entry meets the registry's limits and names each release bundle", () => {
  const hex = "0123456789abcdef".repeat(4);
  const entry = server({ macOS: hex, Linux: hex });
  assert.equal(entry.name, NAME);
  assert.ok(entry.description.length <= 100, entry.description);
  assert.equal(entry.version, version());
  for (const item of entry.packages) {
    assert.equal(item.registryType, "mcpb");
    // The registry requires "mcp" in the address.
    assert.match(item.identifier, /^https:\/\/github\.com\/ibiscite\/ibis\/releases\/download\/v[^/]+\/ibis-mcp-[A-Za-z]+\.mcpb$/);
    assert.match(item.fileSha256, /^[a-f0-9]{64}$/);
    assert.deepEqual(item.transport, { type: "stdio" });
  }
  assert.throws(() => server({}), /bundles must be named/);
  assert.throws(() => server({ Amiga: hex }), /bundles must be named/);
});

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { inflateRawSync } from "node:zlib";
import { NAME, SYSTEMS, bundle, manifest, server, systemOf } from "./mcpb.mjs";

const VERSION = "1.2.4-nightly.20260101000000";

test("each bundle runs `ibis mcp` on its own system with the release version", () => {
  for (const [system, { platform }] of Object.entries(SYSTEMS)) {
    const shown = manifest(system, VERSION);
    assert.equal(shown.manifest_version, "0.3");
    assert.deepEqual(shown.compatibility.platforms, [platform]);
    assert.equal(shown.version, VERSION);
    assert.equal(shown.server.type, "binary");
    assert.deepEqual(shown.server.mcp_config.args, ["mcp", "--app-libraries", "--settings-client", "claude-desktop"]);
  }
});

test("a bundle is made from one system's archives", () => {
  assert.equal(systemOf(["dist/ibis-macOS-Apple-silicon.tar.gz", "dist/ibis-macOS-Intel.tar.gz"]), "macOS");
  assert.equal(systemOf(["ibis-Linux.tar.gz"]), "Linux");
  assert.throws(() => systemOf(["ibis-macOS-Intel.tar.gz", "ibis-Linux.tar.gz"]), /one system's/);
  assert.throws(() => systemOf([]), /one system's/);
});

/** Each file in ZIP bytes as `{ name: { mode, text } }`, read from the central directory. */
function unzipped(bytes) {
  const end = bytes.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  const files = {};
  let at = bytes.readUInt32LE(end + 16);
  for (let left = bytes.readUInt16LE(end + 10); left > 0; left -= 1) {
    assert.equal(bytes.readUInt32LE(at), 0x02014b50);
    const nameLength = bytes.readUInt16LE(at + 28);
    const name = bytes.toString("utf8", at + 46, at + 46 + nameLength);
    const local = bytes.readUInt32LE(at + 42);
    const start = local + 30 + bytes.readUInt16LE(local + 26) + bytes.readUInt16LE(local + 28);
    const packed = bytes.subarray(start, start + bytes.readUInt32LE(at + 20));
    files[name] = { mode: bytes.readUInt32LE(at + 38) >>> 16, text: inflateRawSync(packed).toString("utf8") };
    at += 46 + nameLength + bytes.readUInt16LE(at + 30) + bytes.readUInt16LE(at + 32);
  }
  return files;
}

test("tar reads a local archive even when its absolute path includes a drive letter", () => {
  const work = mkdtempSync(join(tmpdir(), "ibis-mcpb-test-"));
  try {
    const archive = "ibis-Windows.tar.gz";
    writeFileSync(join(work, "LICENSE"), "invented licence");
    execFileSync("tar", ["-czf", archive, "LICENSE"], { cwd: work });
    // Git Bash tar also treats the backslash before "target" as a tab.
    const out = join(work, "target");
    mkdirSync(out);
    // Reaching the second notice proves the first was extracted.
    assert.throws(() => bundle(join(out, "out.mcpb"), VERSION, [join(work, archive)]), /ENOENT.*NOTICE\.md/);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

// Windows cannot run the invented shell command.
test("a bundle holds the command, PDFium, their notices, the icon and the manifest", { skip: process.platform === "win32" }, () => {
  const work = mkdtempSync(join(tmpdir(), "ibis-mcpb-test-"));
  try {
    const cli = join(work, "cli");
    mkdirSync(cli);
    for (const file of ["LICENSE", "NOTICE.md", "THIRD-PARTY-NOTICES.txt"]) writeFileSync(join(cli, file), `invented ${file}\n`);
    const pdfium = join(cli, "notices/pdfium");
    mkdirSync(join(pdfium, "licenses"), { recursive: true });
    writeFileSync(join(pdfium, "licenses/pdfium.txt"), "invented licence\n");
    const archive = join(work, "ibis-Linux.tar.gz");
    const command = (shown) => {
      writeFileSync(join(cli, "ibis"), `#!/bin/sh\necho 'ibis ${shown}'\n`, { mode: 0o755 });
      execFileSync("tar", ["-czf", archive, "-C", cli, "."]);
    };
    const out = join(work, "ibis-mcp-Linux.mcpb");
    // Another release's command is refused, and the bundle already there stays.
    writeFileSync(out, "earlier bundle");
    command("0.0.1-invented");
    assert.throws(() => bundle(out, VERSION, [archive]), /not ibis/);
    assert.equal(readFileSync(out, "utf8"), "earlier bundle");
    command(`${VERSION}+abc1234`);
    assert.throws(() => bundle(out, VERSION, [archive]), /libpdfium\.so/);
    assert.equal(readFileSync(out, "utf8"), "earlier bundle");
    writeFileSync(join(cli, "libpdfium.so"), "invented library");
    writeFileSync(join(pdfium, "combined.txt"), "invented combined notices\n");
    const index = JSON.stringify([{ id: "pdfium", files: ["pdfium/combined.txt"] }]);
    writeFileSync(join(cli, "notices/native-licences.json"), index);
    command(`${VERSION}+abc1234`);
    assert.equal(bundle(out, VERSION, [archive]), "Linux");
    const files = unzipped(readFileSync(out));
    assert.deepEqual(Object.keys(files).sort(), ["LICENSE", "NOTICE.md", "THIRD-PARTY-NOTICES.txt", "ibis", "icon.png",
      "libpdfium.so", "manifest.json", "notices/native-licences.json", "notices/pdfium/combined.txt",
      "notices/pdfium/licenses/pdfium.txt"]);
    assert.deepEqual(JSON.parse(files["manifest.json"].text), manifest("Linux", VERSION));
    assert.equal(files.ibis.mode, 0o100755);
    assert.equal(files.ibis.text, readFileSync(join(cli, "ibis"), "utf8"));
    assert.equal(files["libpdfium.so"].text, "invented library");
    assert.equal(files["notices/native-licences.json"].text, index);
    assert.equal(files["notices/pdfium/licenses/pdfium.txt"].text, "invented licence\n");
    // Where a zip tool is installed, it reads the same bundle.
    try {
      execFileSync("unzip", ["-tq", out]);
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test("the registry entry meets the registry's limits and names each release bundle", () => {
  const hex = "0123456789abcdef".repeat(4);
  const entry = server("1.2.3", { macOS: hex, Linux: hex });
  assert.equal(entry.name, NAME);
  assert.ok(entry.description.length <= 100, entry.description);
  assert.equal(entry.version, "1.2.3");
  assert.ok(entry.title.length <= 100);
  for (const { src } of entry.icons) {
    const [, file] = /^https:\/\/raw\.githubusercontent\.com\/ibiscite\/ibis\/v1\.2\.3\/(.+)$/.exec(src);
    assert.ok(src.length <= 255 && existsSync(new URL(`../${file}`, import.meta.url)), src);
  }
  for (const item of entry.packages) {
    assert.equal(item.registryType, "mcpb");
    // The registry requires "mcp" in the address.
    assert.match(item.identifier, /^https:\/\/github\.com\/ibiscite\/ibis\/releases\/download\/v1\.2\.3\/ibis-mcp-[A-Za-z]+\.mcpb$/);
    assert.match(item.fileSha256, /^[a-f0-9]{64}$/);
    assert.deepEqual(item.transport, { type: "stdio" });
  }
  assert.throws(() => server("1.2.3", {}), /bundles must be named/);
  assert.throws(() => server("1.2.3", { Amiga: hex }), /bundles must be named/);
});

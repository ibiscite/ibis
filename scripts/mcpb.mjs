#!/usr/bin/env node
// One-click install of `ibis mcp` as an MCP Bundle (.mcpb), and its MCP
// Registry entry for numbered releases.
//   node scripts/mcpb.mjs bundle OUT.mcpb VERSION ARCHIVE...  # from release CLI archives
//   node scripts/mcpb.mjs server VERSION DIR                   # server.json for DIR's bundles
// A bundle holds the release's `ibis` command with PDFium and their notices,
// the brand icon and plugins/ibis/mcpb/manifest.json with the release version.
// macOS can bundle one architecture or combine two into a universal binary.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, closeSync, copyFileSync, cpSync, mkdirSync, mkdtempSync, openSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32, deflateRawSync } from "node:zlib";

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (path) => readFileSync(join(root, path), "utf8");

export const NAME = "io.github.ibiscite/ibis";
export const SCHEMA = "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json";
const ICON = "brand/exports/png/ibis-app-icon-256.png";
/** Each bundle's system, its MCPB platform and the CLI archives it is made from. */
export const SYSTEMS = {
  macOS: { platform: "darwin", renderer: "libpdfium.dylib", archive: /^ibis-macOS-.+\.tar\.gz$/ },
  Linux: { platform: "linux", renderer: "libpdfium.so", archive: /^ibis-Linux\.tar\.gz$/ },
  Windows: { platform: "win32", renderer: "pdfium.dll", archive: /^ibis-Windows\.tar\.gz$/ },
};

export const bundleName = (system) => `ibis-mcp-${system}.mcpb`;
export const bundleUrl = (system, version) =>
  `https://github.com/ibiscite/ibis/releases/download/v${version}/${bundleName(system)}`;

/** The system a set of release archives belongs to. */
export function systemOf(archives) {
  const names = archives.map((archive) => basename(archive));
  const found = Object.entries(SYSTEMS).find(([, { archive }]) => names.length > 0 && names.every((name) => archive.test(name)));
  if (!found) throw new Error(`archives must all be one system's: ${names.join(", ") || "none given"}`);
  return found[0];
}

/** One system's manifest: the shared one, with the build's version, run only there. */
export function manifest(system, version) {
  const shared = JSON.parse(read("plugins/ibis/mcpb/manifest.json"));
  const server = shared.server;
  if (system === "Windows") {
    server.entry_point = "ibis.exe";
    server.mcp_config.command = "${__dirname}/ibis.exe";
  }
  return { ...shared, version, compatibility: { ...shared.compatibility, platforms: [SYSTEMS[system].platform] } };
}

/**
 * Every command that can run here must be this release's, so a bundle never
 * mixes builds or names the wrong version. One built for another processor
 * (an Intel slice without Rosetta) is checked by the release that built it.
 */
function checkRelease(commands, version) {
  for (const command of commands) {
    let shown;
    try {
      shown = execFileSync(command, ["--version"], { encoding: "utf8" }).trim();
    } catch (error) {
      // Node may expose Darwin's EBADARCH only as a negative errno.
      const badMacArch = process.platform === "darwin" && error.errno === -86;
      if (badMacArch || error.code === "ENOEXEC" || error.code === "EBADARCH" || /bad CPU type|exec format/i.test(String(error.stderr ?? error.message))) continue;
      throw error;
    }
    // A build names its commit after the version, as `ibis 1.2.3+abc1234`.
    const named = shown.replace(/\+[0-9a-f]{7,40}$/, "");
    if (named !== `ibis ${version}`) throw new Error(`${command} is ${shown}, not ibis ${version}`);
  }
}

/** Writes OUT from the CLI archives of one system, built as VERSION. */
export function bundle(out, version, archives) {
  const system = systemOf(archives);
  const output = resolve(out);
  const work = mkdtempSync(join(dirname(output), ".ibis-mcpb-"));
  try {
    const content = join(work, "bundle");
    const binaries = archives.map((archive, index) => {
      const into = join(work, `cli-${index}`);
      mkdirSync(into, { recursive: true });
      // Keep Windows paths out of tar's arguments. Git Bash tar interprets
      // drive letters as hosts and backslashes in -C as escapes.
      const input = openSync(archive, "r");
      try {
        execFileSync("tar", ["-xzf", "-"], { cwd: into, stdio: [input, "ignore", "inherit"] });
      } finally {
        closeSync(input);
      }
      return into;
    });
    mkdirSync(content, { recursive: true });
    for (const file of ["LICENSE", "NOTICE.md", "THIRD-PARTY-NOTICES.txt"]) {
      copyFileSync(join(binaries[0], file), join(content, file));
    }
    const binary = system === "Windows" ? "ibis.exe" : "ibis";
    checkRelease(binaries.map((dir) => join(dir, binary)), version);
    if (system !== "macOS" && binaries.length !== 1) throw new Error(`${system} takes one archive`);
    for (const name of [binary, SYSTEMS[system].renderer]) {
      const sources = binaries.map((dir) => join(dir, name));
      const dest = join(content, name);
      if (sources.length === 1) copyFileSync(sources[0], dest);
      else {
        execFileSync("lipo", ["-create", "-output", dest, ...sources]);
        const archs = execFileSync("lipo", ["-archs", dest], { encoding: "utf8" }).trim().split(/\s+/).sort();
        if (archs.join(" ") !== "arm64 x86_64") throw new Error(`${name} needs arm64 and x86_64, not: ${archs.join(" ")}`);
      }
      chmodSync(dest, 0o755);
    }
    const notices = join(content, "notices");
    cpSync(join(binaries[0], "notices"), notices, { recursive: true });
    const index = join(notices, "native-licences.json");
    const inventory = JSON.parse(readFileSync(index, "utf8"));
    const renderer = inventory.find(({ id }) => id === "pdfium");
    if (!renderer?.files.includes("pdfium/combined.txt") || !statSync(join(notices, "pdfium/combined.txt")).size) {
      throw new Error("missing PDFium notices");
    }
    if (binaries.length > 1) {
      // Keep both slices' original notices, since upstream can vary them by target.
      const from = join(binaries[1], "notices/pdfium");
      const secondary = basename(archives[1], ".tar.gz");
      if (!statSync(join(from, "combined.txt")).size) throw new Error("missing PDFium notices");
      cpSync(from, join(notices, "pdfium", secondary), { recursive: true });
      renderer.files.push(`pdfium/${secondary}/combined.txt`);
      writeFileSync(index, `${JSON.stringify(inventory)}\n`);
    }
    copyFileSync(join(root, ICON), join(content, "icon.png"));
    writeFileSync(join(content, "manifest.json"), `${JSON.stringify(manifest(system, version), null, 2)}\n`);
    // Replace OUT only once the new bundle is whole.
    const zipped = join(work, "bundle.mcpb");
    writeFileSync(zipped, zip(content));
    renameSync(zipped, output);
    return system;
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

/**
 * The files in DIR as ZIP bytes, deflated, with each file's Unix mode and a
 * fixed date so the same files give the same bundle. No zip command needed.
 */
export function zip(dir) {
  const local = [];
  const central = [];
  let offset = 0;
  for (const name of readdirSync(dir, { recursive: true }).sort()) {
    const path = join(dir, name);
    const info = statSync(path);
    if (!info.isFile()) continue;
    const data = readFileSync(path);
    const packed = deflateRawSync(data, { level: 9 });
    const fields = (signature, size) => {
      const header = Buffer.alloc(size);
      header.writeUInt32LE(signature, 0);
      return header;
    };
    const file = Buffer.from(name.split(sep).join("/"), "utf8");
    // Version 2.0, deflate, 1980-01-01 00:00, then CRC-32 and both sizes.
    const shared = Buffer.alloc(22);
    shared.writeUInt16LE(20, 0);
    shared.writeUInt16LE(8, 4);
    shared.writeUInt16LE(33, 8);
    shared.writeUInt32LE(crc32(data), 10);
    shared.writeUInt32LE(packed.length, 14);
    shared.writeUInt32LE(data.length, 18);
    const head = fields(0x04034b50, 30);
    shared.copy(head, 4);
    head.writeUInt16LE(file.length, 26);
    local.push(head, file, packed);
    const entry = fields(0x02014b50, 46);
    entry.writeUInt16LE((3 << 8) | 20, 4); // made on Unix, so the mode below counts
    shared.copy(entry, 6);
    entry.writeUInt16LE(file.length, 28);
    entry.writeUInt32LE(((0o100000 | (info.mode & 0o777)) << 16) >>> 0, 38);
    entry.writeUInt32LE(offset, 42);
    central.push(entry, file);
    offset += head.length + file.length + packed.length;
  }
  const directory = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(central.length / 2, 8);
  end.writeUInt16LE(central.length / 2, 10);
  end.writeUInt32LE(directory.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...local, directory, end]);
}

/** A release's registry entry, with each bundle's SHA-256 as `{ system: hex }`. */
export function server(version, hashes) {
  const shared = JSON.parse(read("plugins/ibis/mcpb/manifest.json"));
  const systems = Object.keys(hashes);
  if (systems.length === 0 || systems.some((system) => !SYSTEMS[system])) {
    throw new Error(`bundles must be named ${bundleName(`<${Object.keys(SYSTEMS).join("|")}>`)}`);
  }
  return {
    $schema: SCHEMA,
    name: NAME,
    title: shared.display_name,
    description: shared.description,
    version,
    websiteUrl: shared.homepage,
    icons: [{ src: `${shared.repository.url.replace("github.com", "raw.githubusercontent.com")}/v${version}/${ICON}`, mimeType: "image/png", sizes: ["256x256"] }],
    repository: { url: shared.repository.url, source: "github" },
    packages: systems.map((system) => ({
      registryType: "mcpb",
      identifier: bundleUrl(system, version),
      fileSha256: hashes[system],
      transport: { type: "stdio" },
    })),
  };
}

function hashes(folder) {
  const found = {};
  for (const file of readdirSync(folder)) {
    const system = /^ibis-mcp-(.+)\.mcpb$/.exec(file)?.[1];
    if (system) found[system] = createHash("sha256").update(readFileSync(join(folder, file))).digest("hex");
  }
  return found;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [command, ...rest] = process.argv.slice(2);
  if (command === "bundle" && rest.length > 2) {
    const [out, version, ...archives] = rest;
    console.error(`Wrote ${out} for ${bundle(out, version, archives)}.`);
  } else if (command === "server" && rest.length === 2) {
    const [version, folder] = rest;
    console.log(JSON.stringify(server(version, hashes(folder)), null, 2));
  } else {
    console.error("usage: node scripts/mcpb.mjs bundle OUT.mcpb VERSION ARCHIVE... | server VERSION DIR");
    process.exit(2);
  }
}

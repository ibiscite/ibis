#!/usr/bin/env node
// One-click install of `ibis mcp` as an MCP Bundle (.mcpb), and its MCP
// Registry entry. Nothing here publishes: the maintainer runs `mcp-publisher`.
//   node scripts/mcpb.mjs bundle OUT.mcpb ARCHIVE...   # from release CLI archives
//   node scripts/mcpb.mjs server DIR                    # server.json for DIR's bundles
// A bundle holds the release's `ibis` command with its licence and notices,
// the brand icon and plugins/ibis/mcpb/manifest.json with the release version.
// Clients choose a bundle by system, not processor, so the two macOS archives
// become one universal binary. Windows waits for a Windows CLI archive.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (path) => readFileSync(join(root, path), "utf8");

export const NAME = "io.github.ibiscite/ibis";
export const SCHEMA = "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json";
/** Each bundle's system, its MCPB platform and the CLI archives it is made from. */
export const SYSTEMS = {
  macOS: { platform: "darwin", archive: /^ibis-macOS-.+\.tar\.gz$/ },
  Linux: { platform: "linux", archive: /^ibis-Linux\.tar\.gz$/ },
};

export const version = () => read("version.txt").trim();
export const bundleName = (system) => `ibis-mcp-${system}.mcpb`;
export const bundleUrl = (system, tag = `v${version()}`) =>
  `https://github.com/ibiscite/ibis/releases/download/${tag}/${bundleName(system)}`;

/** The system a set of release archives belongs to. */
export function systemOf(archives) {
  const names = archives.map((archive) => basename(archive));
  const found = Object.entries(SYSTEMS).find(([, { archive }]) => names.length > 0 && names.every((name) => archive.test(name)));
  if (!found) throw new Error(`archives must all be one system's: ${names.join(", ") || "none given"}`);
  return found[0];
}

/** One system's manifest: the shared one, with the release version, run only there. */
export function manifest(system) {
  const shared = JSON.parse(read("plugins/ibis/mcpb/manifest.json"));
  return { ...shared, version: version(), compatibility: { ...shared.compatibility, platforms: [SYSTEMS[system].platform] } };
}

/**
 * Every command that can run here must be this release's, so a bundle never
 * mixes builds or names the wrong version. One built for another processor
 * (an Intel slice without Rosetta) is checked by the release that built it.
 */
function checkRelease(commands) {
  for (const command of commands) {
    let shown;
    try {
      shown = execFileSync(command, ["--version"], { encoding: "utf8" }).trim();
    } catch (error) {
      if (error.code === "ENOEXEC" || error.code === "EBADARCH" || /bad CPU type|exec format/i.test(String(error.stderr ?? error.message))) continue;
      throw error;
    }
    if (shown !== `ibis ${version()}`) throw new Error(`${command} is ${shown}, not ibis ${version()}`);
  }
}

/** Writes OUT from the CLI archives of one system. */
export function bundle(out, archives) {
  const system = systemOf(archives);
  const work = mkdtempSync(join(tmpdir(), "ibis-mcpb-"));
  try {
    const content = join(work, "bundle");
    const binaries = archives.map((archive, index) => {
      const into = join(work, `cli-${index}`);
      execFileSync("mkdir", ["-p", into]);
      execFileSync("tar", ["-xzf", resolve(archive), "-C", into]);
      return into;
    });
    execFileSync("mkdir", ["-p", content]);
    for (const file of ["LICENSE", "NOTICE.md", "THIRD-PARTY-NOTICES.txt"]) {
      copyFileSync(join(binaries[0], file), join(content, file));
    }
    const commands = binaries.map((dir) => join(dir, "ibis"));
    checkRelease(commands);
    const ibis = join(content, "ibis");
    if (system === "macOS") {
      execFileSync("lipo", ["-create", "-output", ibis, ...commands]);
      // Clients choose by system, so the one binary must run on every Mac.
      const archs = execFileSync("lipo", ["-archs", ibis], { encoding: "utf8" }).trim().split(/\s+/).sort();
      if (archs.join(" ") !== "arm64 x86_64") throw new Error(`the macOS bundle needs arm64 and x86_64, not: ${archs.join(" ")}`);
    } else if (commands.length === 1) copyFileSync(commands[0], ibis);
    else throw new Error(`${system} takes one archive`);
    execFileSync("chmod", ["755", ibis]);
    copyFileSync(join(root, "brand/exports/png/ibis-app-icon-256.png"), join(content, "icon.png"));
    writeFileSync(join(content, "manifest.json"), `${JSON.stringify(manifest(system), null, 2)}\n`);
    // Replace OUT only once the new bundle is whole.
    const zipped = join(work, "bundle.mcpb");
    execFileSync("zip", ["-q", "-X", "-r", zipped, "."], { cwd: content });
    renameSync(zipped, resolve(out));
    return system;
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

/** The registry entry, with each bundle's SHA-256 as `{ system: hex }`. */
export function server(hashes) {
  const shared = JSON.parse(read("plugins/ibis/mcpb/manifest.json"));
  const systems = Object.keys(hashes);
  if (systems.length === 0 || systems.some((system) => !SYSTEMS[system])) {
    throw new Error(`bundles must be named ${bundleName(`<${Object.keys(SYSTEMS).join("|")}>`)}`);
  }
  return {
    $schema: SCHEMA,
    name: NAME,
    title: shared.display_name,
    description: "Search your Zotero or BibTeX library and cite real records, read-only and offline.",
    version: version(),
    websiteUrl: shared.homepage,
    repository: { url: shared.repository.url, source: "github" },
    packages: systems.map((system) => ({
      registryType: "mcpb",
      identifier: bundleUrl(system),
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
  const [command, target, ...archives] = process.argv.slice(2);
  if (command === "bundle" && target && archives.length > 0) {
    console.error(`Wrote ${target} for ${bundle(target, archives)}.`);
  } else if (command === "server" && target && archives.length === 0) {
    console.log(JSON.stringify(server(hashes(target)), null, 2));
  } else {
    console.error("usage: node scripts/mcpb.mjs bundle OUT.mcpb ARCHIVE... | server DIR");
    process.exit(2);
  }
}

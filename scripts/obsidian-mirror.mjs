#!/usr/bin/env node
// Writes the Obsidian plugin as Obsidian's community directory reads it, with
// manifest.json at the top of the folder, into a checkout of ibiscite/obsidian-ibis.
// Usage: node scripts/obsidian-mirror.mjs FOLDER
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const plugin = fileURLToPath(new URL("../plugins/obsidian/", import.meta.url));
const folder = process.argv[2];
if (!folder) {
  console.error("usage: node scripts/obsidian-mirror.mjs FOLDER");
  process.exit(2);
}
mkdirSync(folder, { recursive: true });
for (const name of ["main.js", "manifest.json", "styles.css"]) copyFileSync(join(plugin, name), join(folder, name));
// GitHub names a repository's licence only when LICENSE starts with its text.
const licence = readFileSync(join(plugin, "LICENSE"), "utf8").replace(/^SPDX-License-Identifier: .*\n+/, "");
writeFileSync(join(folder, "LICENSE"), licence);
const readme = readFileSync(join(plugin, "README.md"), "utf8");
const source =
  "\n## Source\n\nThis repository is published from [plugins/obsidian](https://github.com/ibiscite/ibis/tree/main/plugins/obsidian)\n" +
  "in the Ibis repository. See [how to report issues and how we give credit](https://github.com/ibiscite/ibis/blob/main/CONTRIBUTING.md).\n";
writeFileSync(join(folder, "README.md"), readme + source);

// Obsidian picks the newest release an older app can run from versions.json.
const manifest = JSON.parse(readFileSync(join(plugin, "manifest.json"), "utf8"));
const versionsFile = join(folder, "versions.json");
const versions = existsSync(versionsFile) ? JSON.parse(readFileSync(versionsFile, "utf8")) : {};
versions[manifest.version] = manifest.minAppVersion;
writeFileSync(versionsFile, JSON.stringify(versions, null, 2) + "\n");

// The directory's review installs these to check main.js against Obsidian's types.
const pkg = {
  name: "obsidian-ibis",
  version: manifest.version,
  private: true,
  description: manifest.description,
  license: "MIT",
  // main.js is the source, with no build step: the review's build reproduces it as it is.
  scripts: { build: "node --check main.js" },
  devDependencies: { "@codemirror/state": "^6.5.0", "@codemirror/view": "^6.38.0", obsidian: "^1.8.7" },
};
writeFileSync(join(folder, "package.json"), JSON.stringify(pkg, null, 2) + "\n");
// A lockfile lets the review install the same versions every time.
execFileSync("npm", ["install", "--package-lock-only", "--ignore-scripts", "--no-audit", "--no-fund"], { cwd: folder, stdio: "inherit" });

// Attests each release's files as the repository's own at its tag, so anyone can
// check them with `gh attestation verify FILE --repo ibiscite/obsidian-ibis`.
mkdirSync(join(folder, ".github", "workflows"), { recursive: true });
copyFileSync(fileURLToPath(new URL("obsidian-attest.yml", import.meta.url)), join(folder, ".github", "workflows", "attest.yml"));
console.log(`${manifest.id} ${manifest.version} written to ${folder}`);

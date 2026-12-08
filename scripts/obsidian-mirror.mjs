#!/usr/bin/env node
// Writes the Obsidian plugin as Obsidian's community directory reads it, with
// manifest.json at the top of the folder, into a checkout of ibiscite/obsidian-ibis.
// Usage: node scripts/obsidian-mirror.mjs FOLDER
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
for (const name of ["main.js", "manifest.json", "styles.css", "LICENSE"]) copyFileSync(join(plugin, name), join(folder, name));
const readme = readFileSync(join(plugin, "README.md"), "utf8");
const source =
  "\n## Source\n\nThis repository is published from [plugins/obsidian](https://github.com/ibiscite/ibis/tree/main/plugins/obsidian)\n" +
  "in the Ibis repository. Please open issues and pull requests there.\n";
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
  devDependencies: { "@codemirror/state": "^6.5.0", "@codemirror/view": "^6.38.0", obsidian: "^1.8.7" },
};
writeFileSync(join(folder, "package.json"), JSON.stringify(pkg, null, 2) + "\n");
console.log(`${manifest.id} ${manifest.version} written to ${folder}`);

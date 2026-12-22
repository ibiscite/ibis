// SPDX-License-Identifier: MIT
// node plugins/google-docs/build.mjs [language] [output directory]
import { execFileSync } from "node:child_process";
import { mkdir, readFile, writeFile, copyFile } from "node:fs/promises";
import { resolve, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL(".", import.meta.url));
const dir = resolve(process.argv[3] || join(root, "../../target/google-docs"));
const source = name => readFile(join(root, name), "utf8");
const ibis = process.env.IBIS || join(root, "../../target/debug/ibis" + (process.platform === "win32" ? ".exe" : ""));
const catalogue = JSON.parse(execFileSync(ibis, ["gdocs", "words", "--language", process.argv[2] || "en-US"], { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] }));
const inline = value => JSON.stringify(value).replaceAll("<", "\\u003c");
// These modules have only named imports except the client's error catalogue.
// Omit the desktop command line and its dynamic Node imports from the browser.
const modules = ["../word/deadlines.generated.mjs", "../word/client.mjs", "../word/picker-inputs.generated.mjs", "../word/session.mjs", "gdocs.mjs", "sidebar.mjs"];
const scripts = await Promise.all(modules.map(async file =>
  (await source(file)).replace(/^import .*;\r?$/gm, "").replace(/^export /gm, "")
    .replace(/\/\*\* Ask `ibis call fields`[\s\S]*?(?=async function wordSource\()/, "")));
const bundle = "const catalogue = " + inline(catalogue) + ";\nconst english = catalogue.words;\n" + scripts.join("\n");
const html = (await source("sidebar.html")).replace("/* ibis */", () => bundle);
for (const [, key] of html.matchAll(/data-word="(\w+)"/g)) {
  if (typeof catalogue.words[key] !== "string" || !catalogue.words[key]) throw Error(key);
}
const server = "const ibisWords_ = " + inline({ app: catalogue.words.app }) + ";\n" + await source("Code.js");
await mkdir(dir, { recursive: true });
await copyFile(join(root, "appsscript.json"), join(dir, "appsscript.json"));
await writeFile(join(dir, "sidebar.html"), html);
await writeFile(join(dir, "Code.js"), server);

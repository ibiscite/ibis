#!/usr/bin/env node
// What English each translation follows.
//
//   node scripts/translations.mjs stale [TAG[,TAG...]]
//     List each message whose English changed since it was translated, as
//     "TAG id". With no tags, check every language.
//   node scripts/translations.mjs record TAG[,TAG...] [ID ...]
//     Note the English the given messages follow in each language.
//     With no ids, record only the messages each record lacks.
import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const [action, tags, ...ids] = process.argv.slice(2);
const valid = (action === "record" && tags !== undefined) || (action === "stale" && ids.length === 0);
if (!valid) {
  console.error("Usage: node scripts/translations.mjs stale [TAG[,TAG...]] | record TAG[,TAG...] [ID ...]");
  process.exit(2);
}
const args = [
  "test", "-q", "-p", "ibis-engine", "--lib", "catalogue::tests::translations",
  "--", "--ignored", "--exact", "--nocapture",
];
let output;
try {
  output = execFileSync("cargo", args, {
    cwd: root,
    encoding: "utf8",
    env: {
      ...process.env,
      IBIS_TRANSLATIONS: action,
      IBIS_TRANSLATIONS_LANGUAGE: tags,
      IBIS_TRANSLATIONS_IDS: ids.join(" "),
    },
    stdio: ["ignore", "pipe", "inherit"],
  });
} catch (error) {
  if (!error.status) throw error;
  process.exit(error.status);
}
// Only the lines the test prints, not the test runner's own.
const lines = output.split("\n").filter((line) => line && !/^(running \d+ test|test result|\.+$)/.test(line.trim()));
if (lines.length) console.log(lines.join("\n"));
else if (action === "stale") console.log("Every translation follows the current English.");

#!/usr/bin/env node
// What English each translation follows (decision 0080).
//
//   node scripts/translations.mjs stale [TAG]
//     List each message whose English changed since it was translated, as
//     "TAG id", for redrafting or review.
//   node scripts/translations.mjs record TAG [ID ...]
//     Note the English the given messages follow now, after drafting or
//     reviewing them; with no ids, every message the record lacks.
import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const [action, tag, ...ids] = process.argv.slice(2);
if (!["stale", "record"].includes(action) || (action === "record" && !tag)) {
  console.error("Usage: node scripts/translations.mjs stale [TAG] | record TAG [ID ...]");
  process.exit(2);
}
const output = execFileSync(
  "cargo",
  ["test", "-q", "-p", "ibis-engine", "--lib", "catalogue::tests::translations", "--", "--ignored", "--exact", "--nocapture"],
  {
    cwd: root,
    encoding: "utf8",
    env: {
      ...process.env,
      IBIS_TRANSLATIONS: action,
      IBIS_TRANSLATIONS_LANGUAGE: tag ?? "",
      IBIS_TRANSLATIONS_IDS: ids.join(" "),
    },
    stdio: ["ignore", "pipe", "inherit"],
  },
);
// Only the lines the test prints, not the test runner's own.
const lines = output.split("\n").filter((line) => line && !/^(running \d+ test|test result|\.+$)/.test(line.trim()));
if (lines.length) console.log(lines.join("\n"));
else if (action === "stale") console.log("Every translation follows the current English.");

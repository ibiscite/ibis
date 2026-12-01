import { readFileSync, statSync } from "node:fs";
import { parseArgs } from "node:util";

const ledger = new URL("../docs/parity-native.json", import.meta.url);
const shells = { macos: "macOS", windows: "Windows", linux: "Linux" };

function hasFields(value, ...fields) {
  return value && typeof value === "object" &&
    Object.keys(value).length === fields.length && fields.every((field) => Object.hasOwn(value, field));
}

function plainText(value) {
  return typeof value === "string" && value.trim() === value && value.length > 0 && !/[\r\n|<>]/.test(value);
}

function filePath(value) {
  return typeof value === "string" && /^[\w.-]+(?:\/[\w.-]+)*$/.test(value) &&
    value.split("/").every((part) => part !== "." && part !== "..");
}

export function validateLedger(data, exists) {
  if (!hasFields(data, "baselineCommit", "sections") ||
      !/^[a-f0-9]{40}$/.test(data.baselineCommit) || !Array.isArray(data.sections) || !data.sections.length) {
    throw new Error("The ledger needs a baseline commit and at least one section.");
  }
  const sections = new Set();
  const outcomes = new Set();

  for (const group of data.sections) {
    if (!hasFields(group, "section", "outcomes") || !plainText(group.section) ||
        sections.has(group.section) || !Array.isArray(group.outcomes) || !group.outcomes.length) {
      throw new Error("Each ledger section needs a unique name and at least one outcome.");
    }
    sections.add(group.section);

    for (const row of group.outcomes) {
      if (!hasFields(row, "outcome", "tauri", ...Object.keys(shells)) ||
          !plainText(row.outcome) || outcomes.has(row.outcome)) {
        throw new Error(`Expected a unique outcome with a Tauri source and all three native shells under ${group.section}.`);
      }
      outcomes.add(row.outcome);
      if (!filePath(row.tauri)) {
        throw new Error(`${row.outcome} Tauri source must name a file at the baseline commit.`);
      }
      for (const [shell, name] of Object.entries(shells)) {
        const entry = row[shell];
        switch (entry?.state) {
          case "open":
            if (hasFields(entry, "state") || (hasFields(entry, "state", "note") && plainText(entry.note))) continue;
            break;
          case "kept":
            if (hasFields(entry, "state", "path") && filePath(entry.path) && exists(entry.path)) continue;
            break;
          case "dropped":
            if (hasFields(entry, "state", "reason") && plainText(entry.reason)) continue;
            break;
        }
        throw new Error(`${row.outcome} ${name} needs open, kept with an existing file path, or dropped with a reason.`);
      }
    }
  }
  return data;
}

function link(label, path) {
  return `[${label}](../${path})`;
}

function cell(entry) {
  switch (entry.state) {
    case "kept": return link("Kept", entry.path);
    case "dropped": return `Dropped. ${entry.reason}`;
    case "open": return entry.note ? `Open. ${entry.note}` : "Open";
  }
}

export function renderLedger({ baselineCommit, sections }) {
  const introduction = [
    "<!-- Generated from parity-native.json by node scripts/gen.mjs --docs. -->",
    "# Native cutover parity",
    "This ledger follows the outcomes people get from the Tauri app and its companion tools. Each row links to its source at the recorded baseline commit. A kept outcome links to the native or shared code that provides it. Open outcomes still need an equivalent or a decision.",
    "The native Windows and Linux development builds can already provide some outcomes. Cutover also requires their packaged journeys to pass. See the [cutover check](../RELEASING.md#before-replacing-a-tauri-package) and the [cutover policy](decisions/0065-one-warm-engine-thin-shells.md#tauri-maintenance-and-native-cutover).",
  ];
  const baseline = `https://github.com/ibiscite/ibis/blob/${baselineCommit}`;
  const tables = sections.map(({ section, outcomes }) => [
    `## ${section}\n`,
    `| Outcome | Source | ${Object.values(shells).join(" | ")} |`,
    "| --- | --- | --- | --- | --- |",
    ...outcomes.map((row) => `| ${row.outcome} | [Baseline](${baseline}/${row.tauri}) | ${Object.keys(shells).map((shell) => cell(row[shell])).join(" | ")} |`),
  ].join("\n"));
  return [...introduction, ...tables].join("\n\n") + "\n";
}

export function openOutcomes({ sections }, shell) {
  if (!Object.hasOwn(shells, shell)) throw new Error("Choose macos, windows or linux for the cutover.");
  return sections.flatMap(({ outcomes }) => outcomes.filter((row) => row[shell].state === "open").map((row) => row.outcome));
}

export function readLedger() {
  return validateLedger(JSON.parse(readFileSync(ledger, "utf8")), (path) =>
    statSync(new URL(`../${path}`, ledger), { throwIfNoEntry: false })?.isFile());
}

function run() {
  const { values } = parseArgs({ options: { cutover: { type: "string" } } });
  const open = openOutcomes(readLedger(), values.cutover);
  const name = shells[values.cutover];
  if (open.length) {
    const noun = open.length === 1 ? "outcome" : "outcomes";
    throw new Error(`${name} cutover blocked by ${open.length} open ${noun}:\n${open.map((outcome) => `- ${outcome}`).join("\n")}`);
  }
  console.log(`${name} has no open cutover outcomes.`);
}

if (import.meta.main) {
  try {
    run();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}

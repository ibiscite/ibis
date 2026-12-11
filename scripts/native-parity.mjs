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
  if (!hasFields(data, "sections") || !Array.isArray(data.sections) || !data.sections.length) {
    throw new Error("The ledger needs at least one section.");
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
      if (!hasFields(row, "outcome", ...Object.keys(shells)) ||
          !plainText(row.outcome) || outcomes.has(row.outcome)) {
        throw new Error(`Expected a unique outcome with all three native shells under ${group.section}.`);
      }
      outcomes.add(row.outcome);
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

export function renderLedger({ sections }) {
  const shellIds = Object.keys(shells);
  const introduction = [
    "<!-- Generated from parity-native.json by node scripts/gen.mjs --docs. -->",
    "# Native cutover parity",
    "Track remaining work for native parity. Kept outcomes link to their implementation. Public test builds use the [first-citation check](compatibility.md#first-citation-check). For the previous desktop release, see [0.3.13](https://github.com/ibiscite/ibis/releases/tag/v0.3.13).",
  ];
  const workflows = [...sections, { section: "All workflows", outcomes: sections.flatMap((group) => group.outcomes) }];
  const coverage = [
    "## Coverage by workflow\n",
    "Open includes outcomes that still need work or evidence. Follow the [native desktop review procedure](../GUIDE.md#review-native-workflows) to record a result.\n",
    `| Workflow | Outcomes | Kept on all three | ${Object.values(shells).map((name) => `Open on ${name}`).join(" | ")} |`,
    "| --- | ---: | ---: | ---: | ---: | ---: |",
    ...workflows.map(({ section, outcomes }) => {
      const kept = outcomes.filter((row) => shellIds.every((shell) => row[shell].state === "kept")).length;
      const open = shellIds.map((shell) => outcomes.filter((row) => row[shell].state === "open").length);
      return `| ${section} | ${outcomes.length} | ${kept} | ${open.join(" | ")} |`;
    }),
  ].join("\n");
  const tables = sections.map(({ section, outcomes }) => [
    `## ${section}\n`,
    `| Outcome | ${Object.values(shells).join(" | ")} |`,
    "| --- | --- | --- | --- |",
    ...outcomes.map((row) => `| ${row.outcome} | ${shellIds.map((shell) => cell(row[shell])).join(" | ")} |`),
  ].join("\n"));
  return [...introduction, coverage, ...tables].join("\n\n") + "\n";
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

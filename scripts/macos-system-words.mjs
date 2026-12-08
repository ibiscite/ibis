#!/usr/bin/env node
// Checks a built Ibis.app against native/macos/SystemWords.json: every string
// the App Intents metadata names has English words under that key, with the
// same English the Swift source gives as its default, and every word is
// used by the metadata or the Swift source (decision 0080).
//
//   node scripts/macos-system-words.mjs path/to/Ibis.app
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));

/** The strings a metadata file names: its keyed strings with their English
 * defaults, and its parameter summaries, which macOS keys by their text. */
export function named(metadata) {
  const strings = new Map();
  const walk = (value) => {
    if (Array.isArray(value)) return value.forEach(walk);
    if (!value || typeof value !== "object") return;
    if (typeof value.key === "string" && Array.isArray(value.alternatives)) strings.set(value.key, value.defaultValue);
    if (typeof value.formatString === "string" && Array.isArray(value.parameterIdentifiers)) {
      strings.set(value.formatString, undefined);
    }
    Object.values(value).forEach(walk);
  };
  walk(metadata);
  return strings;
}

/** The `intent-*` ids the Swift sources name. */
export function sourceIds(sources) {
  return new Set(sources.flatMap((text) => [...text.matchAll(/"(intent-[a-z0-9-]+)"/g)].map((match) => match[1])));
}

/** What is wrong with these English words for what the app names. */
export function problems(english, strings, ids) {
  const words = { ...english.Localizable, ...english.AppShortcuts };
  const found = [];
  for (const [key, fallback] of strings) {
    if (!Object.hasOwn(words, key)) found.push(`no words for ${JSON.stringify(key)}`);
    else if (fallback !== undefined && fallback !== words[key]) {
      found.push(`${key} defaults to ${JSON.stringify(fallback)} but the catalogue says ${JSON.stringify(words[key])}`);
    }
  }
  for (const id of ids) {
    if (!Object.hasOwn(words, id)) found.push(`no words for ${id}, which the Swift source names`);
  }
  for (const key of Object.keys(words)) {
    if (!strings.has(key) && !ids.has(key)) found.push(`${JSON.stringify(key)} is not used`);
  }
  return found;
}

function swiftFiles(folder) {
  return readdirSync(folder).flatMap((name) => {
    const path = join(folder, name);
    if (statSync(path).isDirectory()) return swiftFiles(path);
    return name.endsWith(".swift") ? [path] : [];
  });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const app = process.argv[2];
  if (!app) {
    console.error("usage: node scripts/macos-system-words.mjs path/to/Ibis.app");
    process.exit(2);
  }
  const english = JSON.parse(readFileSync(join(root, "native/macos/SystemWords.json"), "utf8")).en;
  const metadata = [
    join(app, "Contents/Resources/Metadata.appintents/extract.actionsdata"),
    join(app, "Contents/PlugIns/IbisControls.appex/Contents/Resources/Metadata.appintents/extract.actionsdata"),
  ];
  const strings = new Map(metadata.flatMap((path) => [...named(JSON.parse(readFileSync(path, "utf8")))]));
  const ids = sourceIds(swiftFiles(join(root, "native/macos/Sources")).map((path) => readFileSync(path, "utf8")));
  const found = problems(english, strings, ids);
  for (const problem of found) console.error(`system words: ${problem}`);
  process.exit(found.length ? 1 : 0);
}

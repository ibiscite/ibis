// Engine code that only tests reach is a feature that lost its caller: a
// large change removed the call and left the code and its tests passing.
// This fails on any `pub` function or constant in crates/*/src whose name
// appears nowhere in non-test code but its own definition. Wire it back,
// delete it with its tests, or list it below with the reason it stays.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));

// Reached only from tests on purpose. Keep each reason short and true.
export const allowed = new Map([
  ["finish_check", "tests wait for the library check the last opening started"],
  ["pasted_list", "tests' short form of pasted_list_within"],
  ["has_history", "recents tests read whether history was kept"],
  ["wait_idle", "callers outside the engine wait for library reads"],
  ["reader_page", "groundwork for the read-only PDF reader in TODO.md"],
  ["reader_matches", "groundwork for the read-only PDF reader in TODO.md"],
  ["with_pdf_reader", "tests swap in the PDF reader child"],
  ["refresh_local", "Zotero source tests refresh without the watcher"],
  ["id_of", "Zotero source tests name items"],
  ["formats_with", "translation checks, paused with the language work"],
  ["TOKENS", "layout tokens the generator writes for the shells"],
  ["GROUPS", "the catalogue test of engine messages"],
  // Project bibliography and its preview; the Word bibliography work decides these.
  ["commit_bibliography", "Word bibliography work"],
  ["bibliography_owner", "Word bibliography work"],
  ["set_bibliography", "Word bibliography work"],
  ["bind_preview", "Word bibliography work"],
  ["commit_generation", "Word bibliography work"],
  ["preview_project", "Word bibliography work"],
  ["delivery_warnings", "Word bibliography work"],
  ["set_choice", "being replaced in tests by the app's own path"],
]);

const testFile = (path) =>
  /\/(tests|benches)\//.test(path) || /(^|[_/])tests?\.rs$/.test(path) || path.startsWith("fuzz/");

function rustFiles(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return entry.name === "target" || entry.name === "vendor" ? [] : rustFiles(path);
    return entry.name.endsWith(".rs") ? [path] : [];
  });
}

// Drop `#[cfg(test)] mod name { ... }` blocks, matching braces.
function withoutTestModules(text) {
  const start = /#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{/g;
  let out = "";
  let at = 0;
  for (let match; (match = start.exec(text)); ) {
    if (match.index < at) continue;
    let depth = 0;
    let end = match.index + match[0].length - 1;
    for (; end < text.length; end++) {
      if (text[end] === "{") depth++;
      else if (text[end] === "}" && --depth === 0) break;
    }
    out += text.slice(at, match.index);
    at = end + 1;
  }
  return out + text.slice(at);
}

export function testOnly(files) {
  const production = new Map();
  const count = (text) => {
    for (const word of text.match(/\b[A-Za-z_]\w*\b/g) ?? []) production.set(word, (production.get(word) ?? 0) + 1);
  };
  const sources = files.filter(({ path }) => !testFile(path)).map(({ path, text }) => ({ path, text: withoutTestModules(text) }));
  sources.forEach(({ text }) => count(text));
  const found = [];
  for (const { path, text } of sources) {
    if (!/^crates\/[^/]+\/src\//.test(path)) continue;
    for (const match of text.matchAll(/^[ \t]*pub(?:\([^)]*\))?\s+(?:const\s+|async\s+)?(?:fn|const)\s+([A-Za-z_]\w*)/gm)) {
      const name = match[1];
      // Test fixtures say so: `#[cfg(test)]` or `#[doc(hidden)]` right above.
      const above = text.slice(0, match.index).split("\n").slice(-4).join("\n");
      if (/#\[(cfg\(test\)|doc\(hidden\))\]\s*$/.test(above)) continue;
      if ((production.get(name) ?? 0) <= 1) found.push(`${path} ${name}`);
    }
  }
  return found;
}

test("engine code has a caller outside tests", () => {
  const files = ["crates", "native/linux"].flatMap((dir) =>
    rustFiles(join(root, dir)).map((path) => ({
      path: relative(root, path).split(sep).join("/"),
      text: readFileSync(path, "utf8"),
    })),
  );
  const found = testOnly(files);
  assert.deepEqual(found.filter((line) => !allowed.has(line.split(" ")[1])), []);
  // A listed name that has a caller again, or is gone, leaves the list.
  const names = new Set(found.map((line) => line.split(" ")[1]));
  assert.deepEqual([...allowed.keys()].filter((name) => !names.has(name)), []);
});

test("a function only a test calls is found, and one the app calls is not", () => {
  const files = [
    { path: "crates/a/src/lib.rs", text: "pub fn used() {}\npub fn lost() {}\nfn main() { used(); }" },
    { path: "crates/a/tests/t.rs", text: "fn t() { a::lost(); a::used(); }" },
    { path: "crates/a/src/b.rs", text: "#[cfg(test)]\nmod tests {\n  fn t() { lost(); }\n}" },
  ];
  assert.deepEqual(testOnly(files), ["crates/a/src/lib.rs lost"]);
});

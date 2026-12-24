#!/usr/bin/env node
// A report of core code only tests still reach, which a large change tends to
// leave behind. Read it before believing it: generators, platform code and
// helpers built for tests show up too. Run it by hand or from a cleanup:
// node scripts/leftovers.mjs
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (path) => readFileSync(join(root, path), "utf8");
const tracked = execFileSync("git", ["ls-files"], { cwd: root, encoding: "utf8" })
  .split("\n")
  .filter((path) => path && existsSync(join(root, path)));

const testFile = (path) => /\/(tests|benches)\//.test(path) || /(^|[_/])tests?\.rs$/.test(path) || path.endsWith("/test_support.rs");

/** Rust code as the product sees it: no comments, texts or test modules. */
function production(text) {
  // One pass, so a quote inside a comment or a character starts no string.
  // A name inside a format string, `"{NAME}"`, is a use.
  const code = text.replace(
    /\/\/[^\n]*|\/\*[^]*?\*\/|\bb?r(#*)"[^]*?"\1|b?"(?:[^"\\]|\\[^])*"|b?'(?:[^'\\\n]|\\[^\n][^'\n]*)'/g,
    (token) => (/^\/|'$/.test(token) ? " " : ` ${[...token.matchAll(/\{([A-Za-z_]\w*)/g)].map((match) => match[1]).join(" ")} `),
  );
  const start = /#\[cfg\((?:test|any\(test, feature = \s*\))\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:mod|fn|impl)\b[^;{]*\{/g;
  let out = "";
  let at = 0;
  for (let match; (match = start.exec(code)); ) {
    if (match.index < at) continue;
    let depth = 0;
    let end = start.lastIndex - 1;
    for (; end < code.length; end++) {
      if (code[end] === "{") depth++;
      else if (code[end] === "}" && --depth === 0) break;
    }
    out += code.slice(at, match.index);
    at = start.lastIndex = end + 1;
  }
  return out + code.slice(at);
}

/** Public functions and constants named once in production code: where they are defined. */
function unreached(files) {
  const sources = files.map(({ path, text }) => ({ path, text: production(text) }));
  const seen = new Map();
  for (const { text } of sources) for (const word of text.match(/\b[A-Za-z_]\w*\b/g) ?? []) seen.set(word, (seen.get(word) ?? 0) + 1);
  return sources
    .filter(({ path }) => /^crates\/[^/]+\/src\//.test(path))
    .flatMap(({ text }) => [...text.matchAll(/^[ \t]*pub(?:\([^)]*\))?\s+(?:const\s+|async\s+|unsafe\s+)*(?:fn|const|static)\s+([A-Za-z_]\w*)/gm)])
    .map((match) => match[1])
    .filter((name) => seen.get(name) === 1);
}

const files = tracked
  .filter((path) => /^(crates|native\/linux)\/.*\.rs$/.test(path) && !testFile(path))
  .map((path) => ({ path, text: read(path) }));

const names = [...new Set(unreached(files))].sort();
console.log(`Core code nothing but tests reaches: ${names.length}\n${names.map((name) => `  ${name}`).join("\n")}`);

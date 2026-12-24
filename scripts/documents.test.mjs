// A document names only files and test programs that exist.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, normalize } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (path) => readFileSync(join(root, path), "utf8");
const git = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).split("\n").filter(Boolean);
const documents = git("ls-files", "*.md").filter((path) => existsSync(join(root, path)));

/** Whether `path` is here, or is something a build writes. */
function exists(path) {
  if (existsSync(join(root, path))) return true;
  try {
    return git("check-ignore", path, `${path}/`).length > 0;
  } catch {
    return false;
  }
}

test("every link and repository path in a document leads somewhere", () => {
  const missing = [];
  for (const path of documents) {
    // A line about Git history may name what is gone.
    const text = read(path).replace(/^.*Git history.*$/gm, "");
    for (const [, link] of text.matchAll(/\]\(<?([^)>#\s]+)/g)) {
      if (/^[a-z]+:|^\//i.test(link) || link.includes("|")) continue;
      if (!exists(normalize(join(dirname(path), decodeURIComponent(link))))) missing.push(`${path}: ${link}`);
    }
    for (const [name] of text.matchAll(/(?<![\w/.-])(?:crates|native|scripts|docs|plugins|fixtures|website|nix|brand|locales|\.github|\.claude)\/[\w./-]*\w/g))
      if (!exists(name)) missing.push(`${path}: ${name}`);
  }
  assert.deepEqual(missing, []);
});

test("every test program a document runs exists", () => {
  const programs = new Set(git("ls-files", "*Cargo.toml").flatMap((path) => [...read(path).matchAll(/\[\[test\]\]\s+name = "(\w+)"/g)].map((match) => match[1])));
  const missing = documents.flatMap((path) =>
    [...read(path).matchAll(/cargo (?:test|nextest run)[^`\n]*? --test (\w+)/g)].filter(([, name]) => !programs.has(name)).map(([command]) => `${path}: ${command}`),
  );
  assert.deepEqual(missing, []);
});

#!/usr/bin/env node
// Decides whether an independent review covers a pull request's guarded changes
// (decision 0073). The required Review gate check (review-gate.yml) runs main's
// copy in a checkout of main that holds the pull request's commits as data,
// with REPO, PR, AUTHOR, HEAD_SHA and BASE_SHA set:
//   node scripts/review-check.mjs
// land.sh prints the guarded paths among NUL-separated paths on stdin:
//   node scripts/review-check.mjs --guarded
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export const PATHS_FILE = ".github/review-paths";
export const REVIEWER = "diyanko";
const MARKER = /^Independent review: no P1 or P2 at ([0-9a-f]{40})$/;

/**
 * The release app opens release pull requests, which Protect main lets no one
 * bypass. Their release-managed files need no review: the version files
 * release-please-config.json names, its manifest, the changelog and version.txt.
 * Any other guarded change in such a pull request still needs one.
 */
export const RELEASE_APP = "ibis-release[bot]";
export const RELEASE_FILES = Object.freeze([
  ".release-please-manifest.json", "CHANGELOG.md", "version.txt",
  "Cargo.toml", "Cargo.lock", "apps/desktop/package.json",
  "plugins/ibis/plugin.json", "plugins/ibis/.claude-plugin/plugin.json",
  "plugins/obsidian/manifest.json", "plugins/pandoc/_extensions/ibis/_extension.yml",
]);

/** The rules of a review-paths file, in order. */
export function parseRules(text) {
  return text.split("\n").map((line) => line.trim()).filter((line) => line && !line.startsWith("#")).map((line) => {
    const exempt = line.startsWith("!");
    const glob = exempt ? line.slice(1) : line;
    if (!glob || /[[\]\\]/.test(glob)) throw new Error(`${PATHS_FILE}: unsupported pattern ${line}`);
    // As in a bash case pattern, * matches any text, slashes included.
    const source = [...glob].map((char) => char === "*" ? ".*" : char === "?" ? "." : char.replace(/[.+^${}()|]/, "\\$&")).join("");
    return { exempt, pattern: new RegExp(`^${source}$`, "s") };
  });
}

/** Whether any rule set guards the path. Within a set the first matching rule decides. */
export function isGuarded(path, ...ruleSets) {
  return ruleSets.some((rules) => {
    const rule = rules.find(({ pattern }) => pattern.test(path));
    return Boolean(rule && !rule.exempt);
  });
}

/** Runs Git in a folder, returning its output. */
export function gitIn(cwd) {
  return (args, input) => execFileSync("git", ["--literal-pathspecs", ...args], {
    cwd, input, encoding: "utf8", maxBuffer: 256 * 1024 * 1024, stdio: ["pipe", "pipe", "pipe"],
  });
}

/**
 * A commit's own changes to guarded paths, measured against its merge base with
 * `base`: each path's status and modes, then a patch ID that ignores line
 * numbers but not whitespace or binary content. Empty when nothing guarded changed.
 */
export function guardedChange(base, commit, guarded, git) {
  const mergeBase = git(["merge-base", base, commit]).trim();
  const fields = git(["diff", "--no-renames", "--raw", "-z", "--no-abbrev", mergeBase, commit]).split("\0");
  const changes = [];
  for (let i = 0; i + 1 < fields.length; i += 2) {
    const [oldMode, newMode, , , status] = fields[i].slice(1).split(" ");
    const path = fields[i + 1];
    if (guarded(path)) changes.push({ path, shape: `${status} ${oldMode} ${newMode} ${path}` });
  }
  if (!changes.length) return { paths: [], fingerprint: "" };
  const paths = changes.map(({ path }) => path).sort();
  const patch = git(["diff", "--no-renames", "--binary", mergeBase, commit, "--", ...paths]);
  const id = patch ? git(["patch-id", "--verbatim"], patch).split(" ")[0] : "";
  return { paths, fingerprint: `${changes.map(({ shape }) => shape).sort().join("\n")}\n${id}` };
}

function hasCommit(git, sha) {
  return git(["cat-file", "--batch-check=%(objecttype)"], `${sha}\n`).trim() === "commit";
}

/** The review markers in comment bodies, newest last. */
export function markersIn(bodies) {
  return bodies.flatMap((body) => body.split(/\r?\n/).map((line) => line.match(MARKER)?.[1]).filter(Boolean));
}

/**
 * Whether a review covers the head: a marker at the head, or at an earlier
 * commit whose guarded changes against the merge base are the same.
 */
export function review({ base, head, markers, guarded, git }) {
  const wanted = guardedChange(base, head, guarded, git);
  if (!wanted.paths.length) return { paths: [], by: null, needed: false };
  const candidates = [...new Set(markers)].reverse();
  if (candidates.includes(head)) return { paths: wanted.paths, by: head, needed: true };
  for (const sha of candidates) {
    // A marker naming a commit this history lacks covers nothing.
    if (!hasCommit(git, sha)) continue;
    if (guardedChange(base, sha, guarded, git).fingerprint === wanted.fingerprint) return { paths: wanted.paths, by: sha, needed: true };
  }
  return { paths: wanted.paths, by: null, needed: true };
}

/**
 * The rule set a commit holds, or null when it has no list (main before this
 * file existed). Any other failure to read it is thrown, so the check fails
 * rather than drop a list.
 */
export function rulesAt(git, commit) {
  if (!git(["ls-tree", "--name-only", commit, "--", PATHS_FILE]).trim()) return null;
  return parseRules(git(["show", `${commit}:${PATHS_FILE}`]));
}

/**
 * The review state of a pull request whose commits `cwd` holds as data: main
 * checked out at BASE_SHA, the pull request fetched but never checked out.
 * `comments` returns the comments API's pages as `gh api --paginate --slurp` prints them.
 */
export function checkPullRequest({ cwd, env, comments }) {
  const git = gitIn(cwd);
  const { HEAD_SHA, BASE_SHA, AUTHOR } = env;
  if (!HEAD_SHA || !BASE_SHA) throw new Error("set HEAD_SHA and BASE_SHA");
  for (const sha of [HEAD_SHA, BASE_SHA]) {
    if (!hasCommit(git, sha)) throw new Error(`${sha} is not fetched`);
  }
  // A path either side guards needs review, so a pull request cannot unguard itself.
  const ruleSets = [rulesAt(git, BASE_SHA), rulesAt(git, HEAD_SHA)].filter(Boolean);
  if (!ruleSets.length) throw new Error(`neither side has ${PATHS_FILE}`);
  const bodies = JSON.parse(comments()).flat()
    .filter((comment) => comment.user?.login === REVIEWER).map((comment) => comment.body ?? "");
  return review({
    base: BASE_SHA, head: HEAD_SHA, markers: markersIn(bodies), git,
    // AUTHOR is the pull request's opener from the event, which only the app itself can be.
    guarded: (path) => isGuarded(path, ...ruleSets) && !(AUTHOR === RELEASE_APP && RELEASE_FILES.includes(path)),
  });
}

function main() {
  if (process.argv[2] === "--guarded") {
    const rules = parseRules(readFileSync(PATHS_FILE, "utf8"));
    for (const path of readFileSync(0, "utf8").split("\0").filter(Boolean)) {
      if (isGuarded(path, rules)) console.log(path);
    }
    return;
  }
  const { REPO, PR, HEAD_SHA } = process.env;
  if (!REPO || !PR) throw new Error("set REPO and PR");
  const result = checkPullRequest({
    cwd: process.cwd(), env: process.env,
    comments: () => execFileSync("gh", ["api", "--paginate", "--slurp", `repos/${REPO}/issues/${PR}/comments`],
      { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }),
  });
  if (!result.needed) {
    console.log("No guarded paths changed.");
  } else if (result.by) {
    console.log(`The review at ${result.by} covers the guarded changes: ${result.paths.join(", ")}`);
  } else {
    console.error(`Guarded paths changed: ${result.paths.join(", ")}`);
    console.error(`A session that did not write them reviews ${HEAD_SHA} and posts "Independent review: no P1 or P2 at ${HEAD_SHA}" from the ${REVIEWER} account; the comment reruns this check.`);
    process.exitCode = 1;
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();

#!/usr/bin/env node
// Decides whether an independent review covers a pull request's guarded changes
// (decision 0073). The required Review gate check (review-gate.yml) runs main's
// copy in a checkout of main that holds the pull request's commits as data,
// with REPO, PR, HEAD_SHA and BASE_SHA set:
//   node scripts/review-check.mjs
// land.sh prints the guarded paths among NUL-separated paths on stdin:
//   node scripts/review-check.mjs --guarded
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export const PATHS_FILE = ".github/review-paths";
export const REVIEWER = "diyanko";
const MARKER = /^Independent review: no P1 or P2 at ([0-9a-f]{40})$/;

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

/** The guarded paths a pull request's head changes against its merge base with `base`. */
export function guardedPaths(base, head, guarded, git) {
  const mergeBase = git(["merge-base", base, head]).trim();
  return git(["diff", "--no-renames", "--name-only", "-z", mergeBase, head]).split("\0").filter((path) => path && guarded(path)).sort();
}

function hasCommit(git, sha) {
  return git(["cat-file", "--batch-check=%(objecttype)"], `${sha}\n`).trim() === "commit";
}

/** The review markers in comment bodies, newest last. */
export function markersIn(bodies) {
  return bodies.flatMap((body) => body.split(/\r?\n/).map((line) => line.match(MARKER)?.[1]).filter(Boolean));
}

/** Whether a review covers the head. A marker covers only the exact commit it names. */
export function review({ base, head, markers, guarded, git }) {
  const paths = guardedPaths(base, head, guarded, git);
  if (!paths.length) return { paths, by: null, needed: false };
  return { paths, by: markers.includes(head) ? head : null, needed: true };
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
  const { HEAD_SHA, BASE_SHA } = env;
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
    guarded: (path) => isGuarded(path, ...ruleSets),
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

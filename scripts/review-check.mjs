#!/usr/bin/env node
// Decides whether an independent review covers a pull request's guarded changes
// (decision 0073). The required Pull request conventions check runs it from the
// pull request's merge commit, with REPO, PR, HEAD_SHA and BASE_SHA set:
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
    let change;
    try { change = guardedChange(base, sha, guarded, git); } catch { continue; }
    if (change.fingerprint === wanted.fingerprint) return { paths: wanted.paths, by: sha, needed: true };
  }
  return { paths: wanted.paths, by: null, needed: true };
}

function main() {
  const git = gitIn(process.cwd());
  const headRules = parseRules(readFileSync(PATHS_FILE, "utf8"));
  if (process.argv[2] === "--guarded") {
    for (const path of readFileSync(0, "utf8").split("\0").filter(Boolean)) {
      if (isGuarded(path, headRules)) console.log(path);
    }
    return;
  }
  const { REPO, PR, HEAD_SHA, BASE_SHA } = process.env;
  if (![REPO, PR, HEAD_SHA, BASE_SHA].every(Boolean)) throw new Error("set REPO, PR, HEAD_SHA and BASE_SHA");
  if (git(["rev-parse", "HEAD^2"]).trim() !== HEAD_SHA) throw new Error(`the checkout does not merge ${HEAD_SHA}`);
  // A path either side guards needs review, so a pull request cannot unguard itself.
  const ruleSets = [headRules];
  try { ruleSets.push(parseRules(git(["show", `${BASE_SHA}:${PATHS_FILE}`]))); } catch {}
  const bodies = JSON.parse(execFileSync("gh", ["api", "--paginate", "--slurp", `repos/${REPO}/issues/${PR}/comments`],
    { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 })).flat()
    .filter((comment) => comment.user?.login === REVIEWER).map((comment) => comment.body ?? "");
  const result = review({
    base: BASE_SHA, head: HEAD_SHA, markers: markersIn(bodies), git,
    guarded: (path) => isGuarded(path, ...ruleSets),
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

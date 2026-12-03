// Refuse to replace a newer Nightly or create one when release immutability is on.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

function run(command, args) {
  const result = spawnSync(command, args, {
    encoding: "utf8", stdio: ["ignore", "pipe", "pipe"],
    timeout: 60_000, killSignal: "SIGKILL", maxBuffer: 1024 * 1024,
  });
  if (result.error || result.signal) throw new Error("Publication lookup did not complete.");
  return result;
}

function githubJson(repository, path, missing = false) {
  // gh includes the actual response status even when the API returns an error.
  // Never infer absence from stderr, an empty body or an unsuccessful command.
  const result = run("gh", ["api", `repos/${repository}/${path}`, "--include"]);
  const separator = /\r?\n\r?\n/.exec(result.stdout);
  const status = /^HTTP\/[\d.]+ (\d{3})(?:[ \t][^\r\n]*)?$/.exec(result.stdout.split(/\r?\n/)[0])?.[1];
  if (!separator || !status) throw new Error("GitHub response has no confirmed HTTP status.");
  if (missing && status === "404" && result.status === 1) return undefined;
  if (result.status !== 0 || status !== "200") throw new Error("GitHub lookup failed.");
  return JSON.parse(result.stdout.slice(separator.index + separator[0].length));
}

function nightlyRef(repository) {
  const ref = githubJson(repository, "git/ref/tags/nightly", true);
  if (ref === undefined) return undefined;
  if (ref?.object?.type !== "commit" || typeof ref.object.sha !== "string" || !/^[a-f0-9]{40}$/.test(ref.object.sha)) {
    throw new Error("Nightly ref response has no valid commit.");
  }
  return ref.object.sha;
}

function main([kind, ...extra]) {
  if (extra.length || !["nightly", "new-rolling"].includes(kind)) {
    throw new Error("Usage: publication-guard.mjs nightly | new-rolling");
  }
  const repository = process.env.REPO;
  if (!/^[A-Za-z0-9_-][A-Za-z0-9_.-]*\/[A-Za-z0-9_-][A-Za-z0-9_.-]*$/.test(repository ?? "")) {
    throw new Error("Publication guard needs a valid REPO.");
  }
  if (kind === "new-rolling") {
    const setting = githubJson(repository, "immutable-releases");
    if (setting?.enabled !== false) {
      console.error("::error::Release immutability is on (or unconfirmed): a new rolling release would lock when first published. See RELEASING.md.");
      throw new Error("Rolling release creation refused.");
    }
    console.log("create");
    return;
  }
  const sha = process.env.SHA;
  if (!/^[a-f0-9]{40}$/.test(sha ?? "")) throw new Error("Publication guard needs a valid SHA.");
  const current = nightlyRef(repository);
  let publish = current === undefined;
  if (current !== undefined) {
    const result = run("gh", ["api", `repos/${repository}/compare/${current}...${sha}`, "--jq", ".status"]);
    const relation = result.stdout.trim();
    if (result.status !== 0 || !["ahead", "behind", "identical", "diverged"].includes(relation)) {
      throw new Error("Nightly commit comparison failed.");
    }
    publish = relation === "ahead";
  }
  if (!publish) console.error("::notice::Keeping the already published version.");
  console.log(publish ? "publish" : "keep");
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try { main(process.argv.slice(2)); }
  catch { console.error("::error::Publication guard failed; no downloads will be replaced."); process.exitCode = 1; }
}

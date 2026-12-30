import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const runners = { mac: "xcode-27", windows: "windows-2025", linux: "ubuntu-26.04" };
const semver = /^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$/;

function isNewer(version, latest) {
  for (let i = 1; i <= 3; i++) {
    const difference = BigInt(version[i]) - BigInt(latest[i]);
    if (difference !== 0n) return difference > 0n;
  }
  return false;
}

function requireChecks(api, repo, sha) {
  const runs = api(`${repo}/actions/workflows/ci.yml/runs?branch=main&event=push&head_sha=${sha}&per_page=1`);
  const run = runs.workflow_runs[0];
  if (!run || run.head_sha !== sha) {
    throw new Error(`CI has not tested ${sha} on main. Use a commit with passing CI.`);
  }
  if (run.status !== "completed" || run.conclusion === "cancelled") {
    throw new Error(`CI for ${sha} is ${run.conclusion ?? run.status}. Wait for it or use a commit with passing CI.`);
  }
  const { jobs } = api(`${repo}/actions/runs/${run.id}/attempts/${run.run_attempt}/jobs?per_page=100`);
  const checks = jobs.find(job => job.name === "Checks");
  if (checks?.status !== "completed" || checks.conclusion !== "success") {
    throw new Error(`Checks for ${sha}: ${checks?.conclusion ?? checks?.status ?? "missing"}. Complete CI before releasing.`);
  }
  const { statuses } = api(`${repo}/commits/${sha}/status`);
  const mac = statuses.find(status => status.context === "Mac");
  if (mac?.state !== "success") {
    throw new Error(`Mac status for ${sha}: ${mac?.state ?? "missing"}. Run scripts/dev.sh check main ${sha} on a Mac.`);
  }
}

export function prepareRelease(env, api, gaps, now = new Date()) {
  if (env.GITHUB_REF !== "refs/heads/main") throw new Error("Run Release on main.");
  const platforms = env.PLATFORMS.split(",").map(value => value.trim());
  if (new Set(platforms).size !== platforms.length || platforms.some(platform => !Object.hasOwn(runners, platform))) {
    throw new Error("Choose mac, windows, linux, or a comma-separated list without repeats.");
  }
  const requested = env.VERSION.trim();
  const parts = semver.exec(requested);
  if (requested && !parts) throw new Error("Version must be X.Y.Z or blank.");
  if (requested && platforms.length !== Object.keys(runners).length) {
    throw new Error("A numbered release must include mac, windows, and linux.");
  }

  const repo = `repos/${env.GITHUB_REPOSITORY}`;
  const { tag_name: latestTag } = api(`${repo}/releases/latest`);
  const latest = latestTag?.startsWith("v") && semver.exec(latestTag.slice(1));
  if (!latest) throw new Error("The latest numbered release must have a vX.Y.Z tag.");
  if (requested) {
    if (!isNewer(parts, latest)) throw new Error(`Version must be newer than ${latestTag}.`);
    const refs = api(`${repo}/git/matching-refs/tags/v${requested}`);
    if (refs.some(({ ref }) => ref === `refs/tags/v${requested}`)) {
      throw new Error(`Tag v${requested} already exists. Choose an unused version.`);
    }
    const missing = gaps.split("\n").filter(line => line.trim() && !line.startsWith("#"));
    if (missing.length) {
      throw new Error(`One system still lacks what another has (fixtures/parity-gaps.txt):\n${missing.join("\n")}`);
    }
    requireChecks(api, repo, env.GITHUB_SHA);
  }

  const stamp = now.toISOString().slice(0, 19).replace(/[^0-9]/g, "");
  const version = requested || `${latest[1]}.${latest[2]}.${BigInt(latest[3]) + 1n}-nightly.${stamp}`;
  return {
    matrix: JSON.stringify({ include: platforms.map(platform => ({ platform, runner: runners[platform] })) }),
    version,
    build: requested ? version : `${version}+${env.GITHUB_SHA.slice(0, 7)}`,
    stamp,
    tag: requested ? `v${version}` : `nightly-${stamp}`,
    channel: requested ? "stable" : "nightly",
    mac: platforms.includes("mac"),
  };
}

function githubApi(endpoint) {
  try {
    return JSON.parse(execFileSync("gh", ["api", endpoint], { encoding: "utf8" }));
  } catch (error) {
    throw new Error(`Could not read ${endpoint} from GitHub. Check the API error and try again.`, { cause: error });
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    const output = prepareRelease(process.env, githubApi, readFileSync("fixtures/parity-gaps.txt", "utf8"));
    appendFileSync(process.env.GITHUB_OUTPUT, Object.entries(output).map(([key, value]) => `${key}=${value}\n`).join(""));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}

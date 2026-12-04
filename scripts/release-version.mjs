// Resolve the build version from the checkout or compare two release versions.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));

export function nightlyVersion(base, commitTime) {
  const match = /^(\d+)\.(\d+)\.(\d+)$/.exec(base);
  if (!match) throw new Error(`workspace version is not plain X.Y.Z: ${base}`);
  if (!/^\d{14}$/.test(commitTime)) throw new Error(`commit time is not YYYYMMDDHHMMSS: ${commitTime}`);
  return `${match[1]}.${match[2]}.${Number(match[3]) + 1}-nightly.${commitTime}`;
}

/** Semantic version precedence (semver.org §11), as the updater compares. */
export function compareVersions(a, b) {
  const parse = (v) => {
    const m = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/.exec(v);
    if (!m) throw new Error(`not a semantic version: ${v}`);
    return { core: m.slice(1, 4).map(Number), pre: m[4] ? m[4].split(".") : [] };
  };
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++) if (x.core[i] !== y.core[i]) return Math.sign(x.core[i] - y.core[i]);
  if (!x.pre.length || !y.pre.length) return Math.sign(y.pre.length - x.pre.length);
  for (let i = 0; i < Math.max(x.pre.length, y.pre.length); i++) {
    const [p, q] = [x.pre[i], y.pre[i]];
    if (p === undefined || q === undefined) return p === undefined ? -1 : 1;
    if (p === q) continue;
    const [pn, qn] = [/^\d+$/.test(p), /^\d+$/.test(q)];
    if (pn && qn) return Math.sign(Number(p) - Number(q));
    if (pn !== qn) return pn ? -1 : 1;
    return p < q ? -1 : 1;
  }
  return 0;
}

function workspaceVersion() {
  const toml = readFileSync(join(root, "Cargo.toml"), "utf8");
  const section = toml.split(/^\[workspace\.package\]$/m)[1] ?? "";
  const match = /^version\s*=\s*"([^"]+)"/m.exec(section);
  if (!match) throw new Error("no [workspace.package] version in Cargo.toml");
  return match[1];
}

function headNightlyVersion() {
  const time = execFileSync("git", ["show", "-s", "--format=%cd", "--date=format-local:%Y%m%d%H%M%S", "HEAD"], {
    cwd: root,
    env: { ...process.env, TZ: "UTC" },
    encoding: "utf8",
  }).trim();
  return nightlyVersion(workspaceVersion(), time);
}

/** The version a Preview run at `ref` builds: a v tag's, which must be the
 * workspace's, or the Nightly version of HEAD. Read from the source, never
 * from what the build produced. */
export function expectedVersion(ref, workspace, nightly) {
  if (!ref.startsWith("refs/tags/v")) return nightly();
  const version = ref.slice("refs/tags/v".length);
  if (version !== workspace) throw new Error(`${ref} does not match the workspace version ${workspace}`);
  return version;
}

function main([command, ...args]) {
  if (command === "version") {
    console.log(headNightlyVersion());
  } else if (command === "expected" && args.length === 1) {
    console.log(expectedVersion(args[0], workspaceVersion(), headNightlyVersion));
  } else if (command === "newer" && args.length === 2) {
    process.exitCode = compareVersions(args[0], args[1]) > 0 ? 0 : 1;
  } else {
    throw new Error("usage: release-version.mjs version | expected <ref> | newer <version> <than>");
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main(process.argv.slice(2));

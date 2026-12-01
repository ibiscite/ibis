// Update feed for the in-app updater (ADR 0019).
//
//   node scripts/update-feed.mjs version
//     Prints the nightly version for HEAD: one patch above the workspace
//     version, then `-nightly.` and the commit time (UTC, YYYYMMDDHHMMSS), so
//     every build of the same commit agrees and later commits sort higher.
//
//   node scripts/update-feed.mjs release
//     Prints the workspace version, which a v tag must name.
//
//   node scripts/update-feed.mjs newer <version> <than>
//     Exits 0 if <version> is a higher semantic version than <than>, else 1.
//
//   node scripts/update-feed.mjs config <version>
//     Prints the Tauri configuration that turns a build into Ibis Nightly.
//
//   node scripts/update-feed.mjs update-packages <version>
//     Lists the packages whose signatures the feed for that version needs.
//
//   node scripts/update-feed.mjs manifest <dir> <download-base> <version> <notes> [bridge]
//     Writes <dir>/latest.json from the signed packages in <dir>, after
//     checking that every signature names the key built into the app.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));

/** Update entries name their package type so the updater uses the matching installer. */
export const PACKAGES = {
  "darwin-aarch64-app": "Ibis-macOS-Apple-silicon.app.tar.gz",
  "darwin-x86_64-app": "Ibis-macOS-Intel.app.tar.gz",
  "windows-x86_64-nsis": "Ibis-Windows-setup.exe",
  "linux-x86_64-appimage": "Ibis-Linux.AppImage",
};

function updatePackages(version, bridge = false) {
  const packages = Object.entries(PACKAGES);
  if (bridge || !version.includes("-nightly.")) return packages;
  return packages.filter(([target]) => !target.startsWith("darwin-"));
}

export function nightlyVersion(base, commitTime) {
  const match = /^(\d+)\.(\d+)\.(\d+)$/.exec(base);
  if (!match) throw new Error(`workspace version is not plain X.Y.Z: ${base}`);
  if (!/^\d{14}$/.test(commitTime)) throw new Error(`commit time is not YYYYMMDDHHMMSS: ${commitTime}`);
  return `${match[1]}.${match[2]}.${Number(match[3]) + 1}-nightly.${commitTime}`;
}

/** Ibis Nightly's own update public key (minisign, base64), separate from the
 * stable key in tauri.conf.json, so a key used on every push to main can never
 * sign a stable update (ADR 0019). */
export const NIGHTLY_PUBKEY = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDc4NTA5QzM1QzM2NDdEQjkKUldTNWZXVEROWnhRZUJ2RnlScnkvT09BTmFHek1yS21GNWRaWWQzSmpMYUtSMlJYWlNuM3RzdzIK";

/** The public key whose signatures a feed for `version` must carry. */
export function feedPublicKey(version, stablePubkey) {
  return version.includes("-nightly.") ? NIGHTLY_PUBKEY : stablePubkey;
}

/** The key ID that signed a feed's packages; one key signs a whole feed. */
export function feedKeyId(feed) {
  const ids = new Set(Object.values(feed.platforms ?? {}).map((p) => keyId(p.signature)));
  if (ids.size !== 1) throw new Error(`expected one signing key in the feed, found ${ids.size}`);
  return [...ids][0];
}

/** Ibis Nightly: a separate app with its own settings and update feed.
 * No .rpm (RPM versions cannot contain "-"). */
export function nightlyConfig(version, platform = process.platform) {
  const stable = JSON.parse(readFileSync(join(root, "apps/desktop/src-tauri/tauri.conf.json"), "utf8"));
  const identifier = "com.ibiscite.ibis.nightly";
  const linux = Object.fromEntries(["deb", "appimage"].map((format) => {
    const files = stable.bundle.linux[format].files;
    return [format, {
      // Tauri applies RFC 7396: null removes inherited Stable destinations.
      files: Object.fromEntries([
        ...Object.keys(files).map((path) => [path, null]),
        ...Object.entries(files).map(([path, source]) => [path.replaceAll(stable.identifier, identifier), source.replaceAll(stable.identifier, identifier)]),
      ]),
      ...(format === "deb" ? { desktopTemplate: `icons/source/${identifier}.desktop` } : {}),
    }];
  }));
  return {
    productName: "Ibis Nightly",
    version,
    identifier: "com.ibiscite.ibis.nightly",
    // The Linux packages must not both own /usr/bin/ibis-desktop or its
    // automatically generated hicolor icons. Other platforms keep their binary.
    ...(platform === "linux" ? { mainBinaryName: "ibis-nightly" } : {}),
    bundle: {
      targets: ["app", "dmg", "nsis", "deb", "appimage"],
      icon: stable.bundle.icon.map((path) => path.replaceAll(stable.identifier, identifier)),
      linux,
    },
    plugins: {
      updater: {
        endpoints: [`https://github.com/ibiscite/ibis/releases/download/nightly/${platform === "darwin" ? "latest.json" : "tauri-nightly.json"}`],
        pubkey: NIGHTLY_PUBKEY,
      },
    },
  };
}

/** Read the literal identity from the previous published source, never execute it. */
export function previousNightlyIdentity(source) {
  const matches = [...source.matchAll(/^\s*identifier:\s*"(io\.github\.ibiscite\.ibis\.nightly|com\.ibiscite\.ibis\.nightly)",?\s*$/gm)];
  if (matches.length !== 1) throw new Error("previous nightly source has no unambiguous supported identity");
  return matches[0][1];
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

/** The 8-byte key ID inside a Tauri (base64-wrapped minisign) key or signature. */
export function keyId(wrapped) {
  const text = Buffer.from(wrapped.trim(), "base64").toString("utf8");
  const line = text.split("\n")[1] ?? "";
  const raw = Buffer.from(line, "base64");
  if (raw.length < 10) throw new Error("not a minisign key or signature");
  return raw.subarray(2, 10).toString("hex");
}

function bridgeAsset(file) {
  return file.replace(/^Ibis-/, "Ibis-Nightly-bridge-");
}

export function bridgeNeeded(feed, assets) {
  const { version, platforms } = feed ?? {};
  if (typeof version !== "string" || !version.includes("-nightly.") || !platforms || typeof platforms !== "object") {
    throw new Error("Invalid legacy Nightly manifest");
  }
  const entries = Object.entries(PACKAGES).filter(([target, file]) => {
    return platforms[target]?.url?.endsWith(`/${bridgeAsset(file)}`);
  });
  if (!entries.length) return true;
  if (entries.length !== Object.keys(PACKAGES).length || entries.some(([, file]) => !assets.has(bridgeAsset(file)))) {
    throw new Error("The published Nightly bridge is missing packages");
  }
  return false;
}

export function manifest({ version, notes, date, base, signatures, publicKey, bridge = false }) {
  const expected = keyId(publicKey);
  const platforms = {};
  for (const [target, file] of updatePackages(version, bridge)) {
    const signature = signatures[file];
    if (!signature) throw new Error(`no signature for ${file}`);
    if (keyId(signature) !== expected) throw new Error(`${file} was not signed with the Ibis update key`);
    // Publication preflight only: the client cryptographically authenticates
    // this trusted comment before using it. Require the exact build spelling.
    const comment = Buffer.from(signature.trim(), "base64").toString("utf8").split("\n")[2] ?? "";
    const signed = comment.startsWith("trusted comment: ")
      ? comment.slice("trusted comment: ".length).split("\t").find((field) => field.startsWith("version:"))?.slice(8)
      : undefined;
    if (signed !== version) throw new Error(`${file} has no matching signed version`);
    const asset = bridge ? bridgeAsset(file) : file;
    platforms[target] = { signature: signature.trim(), url: `${base}/${asset}` };
  }
  return { version, notes, pub_date: date, platforms };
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
  } else if (command === "release") {
    console.log(workspaceVersion());
  } else if (command === "config" && args.length === 1) {
    keyId(NIGHTLY_PUBKEY); // refuses to build Ibis Nightly without a real key
    console.log(JSON.stringify(nightlyConfig(args[0])));
  } else if (command === "feed-key" && args.length === 1) {
    console.log(feedKeyId(JSON.parse(readFileSync(args[0], "utf8"))));
  } else if (command === "previous-identity" && args.length === 1) {
    console.log(previousNightlyIdentity(readFileSync(args[0], "utf8")));
  } else if (command === "update-packages" && args.length === 1) {
    for (const [, file] of updatePackages(args[0])) console.log(file);
  } else if (command === "bridge-needed" && args.length === 2) {
    const [feed, assets] = args;
    console.log(bridgeNeeded(JSON.parse(readFileSync(feed, "utf8")), new Set(assets.split("\n"))));
  } else if (command === "manifest" && (args.length === 4 || (args.length === 5 && args[4] === "bridge"))) {
    const [dir, base, version, notes, mode] = args;
    const bridge = mode === "bridge";
    if (bridge && !version.includes("-nightly.")) throw new Error("Only Nightly has a bridge feed");
    const config = JSON.parse(readFileSync(join(root, "apps/desktop/src-tauri/tauri.conf.json"), "utf8"));
    const signatures = Object.fromEntries(
      updatePackages(version, bridge).map(([, file]) => [file, readFileSync(join(dir, `${file}.sig`), "utf8")]),
    );
    const feed = manifest({
      version,
      notes,
      date: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
      base,
      signatures,
      publicKey: feedPublicKey(version, config.plugins.updater.pubkey),
      bridge,
    });
    writeFileSync(join(dir, bridge ? "bridge/latest.json" : "latest.json"), `${JSON.stringify(feed, null, 2)}\n`);
  } else {
    throw new Error("usage: update-feed.mjs version | release | newer <version> <than> | config <version> | feed-key <latest.json> | update-packages <version> | bridge-needed <latest.json> <assets> | manifest <dir> <download-base> <version> <notes> [bridge]");
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main(process.argv.slice(2));

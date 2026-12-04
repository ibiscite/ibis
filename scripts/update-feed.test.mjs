import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { PACKAGES, compareVersions, expectedVersion, keyId, manifest, nightlyVersion } from "./update-feed.mjs";

const fixture = (name) => readFileSync(new URL(`../fixtures/updates/${name}`, import.meta.url), "utf8");
const testKey = fixture("test-key.pub");
const signature = fixture("package-stable.bin.sig");

test("nightly versions sit one patch above the release and sort by commit time", () => {
  assert.equal(nightlyVersion("0.1.0", "20261019223000"), "0.1.1-nightly.20261019223000");
  assert.equal(nightlyVersion("1.9.9", "20991231235959"), "1.9.10-nightly.20991231235959");
  for (const [base, time] of [["0.1", "20261019223000"], ["0.1.0-rc.1", "20261019223000"], ["0.1.0", "202610192230"]]) {
    assert.throws(() => nightlyVersion(base, time));
  }
});

test("key IDs match between a key and the signatures it made", () => {
  assert.equal(keyId(testKey), keyId(signature));
  assert.notEqual(keyId(fixture("other-key.pub")), keyId(signature));
  assert.throws(() => keyId("bm90IGEga2V5"));
});

test("the numbered-release feed still requires both Mac update packages", () => {
  const signatures = Object.fromEntries(Object.values(PACKAGES).map((file) => [file, signature]));
  const options = { version: "9.9.9", notes: "", date: "", base: "https://example.invalid", signatures, publicKey: testKey };
  const feed = manifest(options);
  assert.deepEqual(Object.keys(feed.platforms).sort(), [
    "darwin-aarch64-app", "darwin-x86_64-app", "linux-x86_64-appimage", "windows-x86_64-nsis",
  ]);
  assert.equal(feed.platforms["windows-x86_64-nsis"].url, `${options.base}/Ibis-Windows-setup.exe`);
  assert.throws(() => manifest({ ...options, publicKey: fixture("other-key.pub") }), /not signed/);
  delete signatures["Ibis-macOS-Intel.app.tar.gz"];
  assert.throws(() => manifest(options), /no signature for Ibis-macOS-Intel.app.tar.gz/);
});

test("the shipped app carries the Ibis update key", () => {
  const config = JSON.parse(readFileSync(new URL("../apps/desktop/src-tauri/tauri.conf.json", import.meta.url), "utf8"));
  assert.equal(keyId(config.plugins.updater.pubkey), "7c3427f65b29d445");
  assert.equal(config.plugins.updater.requireSignedVersion, true);
});

test("publication refuses missing or replayed signed versions", () => {
  const make = (version, sig) => manifest({
    version, notes: "", date: "", base: "https://example.invalid",
    signatures: Object.fromEntries(Object.values(PACKAGES).map((file) => [file, sig])), publicKey: testKey,
  });
  const version = "9.9.9";
  assert.equal(make(version, signature).version, version);
  for (const sig of [fixture("package.bin.sig"), signature]) {
    assert.throws(() => make("9.9.10", sig), /signed version/);
  }
  // Publication uses the exact build version; only the client normalizes v.
  for (const v of [`v${version}`, "9.9.9-nightly.209912312359", "9.9.9+other"]) {
    assert.throws(() => make(v, signature), /signed version/);
  }
});

test("versions compare as the updater does, so the stable feed never moves back", () => {
  const ordered = ["0.1.0-nightly.20261019223000", "0.1.0-rc.1", "0.1.0-rc.2", "0.1.0-rc.10", "0.1.0", "0.1.1", "0.2.0", "0.10.0", "1.0.0"];
  for (let i = 0; i + 1 < ordered.length; i++) {
    assert.equal(compareVersions(ordered[i + 1], ordered[i]), 1, `${ordered[i + 1]} > ${ordered[i]}`);
    assert.equal(compareVersions(ordered[i], ordered[i + 1]), -1);
  }
  assert.equal(compareVersions("0.1.0-alpha", "0.1.0-alpha.1"), -1);
  assert.equal(compareVersions("0.1.0", "0.1.0"), 0);
  assert.throws(() => compareVersions("v0.1.0", "0.1.0"));
});

test("a run expects its tag's version, which must be the workspace's, or the nightly's", () => {
  const nightly = () => "0.4.1-nightly.20261125000000";
  assert.equal(expectedVersion("refs/tags/v0.4.0", "0.4.0", nightly), "0.4.0");
  assert.equal(expectedVersion("refs/heads/main", "0.4.0", nightly), "0.4.1-nightly.20261125000000");
  assert.equal(expectedVersion("refs/heads/a-branch", "0.4.0", nightly), "0.4.1-nightly.20261125000000");
  assert.throws(() => expectedVersion("refs/tags/v0.3.9", "0.4.0", nightly), /does not match the workspace version 0\.4\.0/);
});

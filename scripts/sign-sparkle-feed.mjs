// Signs the Mac update feed for the exact packages that will be published.
import { execFileSync } from "node:child_process";
import { createPrivateKey, createPublicKey, verify } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename } from "node:path";

const [signer, config = "native/macos/NightlyUpdate.plist", explicitVersion, platform,
  dist = "dist", feed = "feed"] = process.argv.slice(2);
const secret = process.env.SPARKLE_EDDSA_PRIVATE_KEY;
delete process.env.SPARKLE_EDDSA_PRIVATE_KEY;
if (!signer || !explicitVersion || !secret || !/^[A-Za-z0-9+/]{43}=$/.test(secret)) {
  throw new Error("Expected the pinned Sparkle signer and a base64 Ed25519 seed");
}
// The archive stays in this build's own immutable release; the feed lives elsewhere.
const release = process.env.RELEASE ?? "";
if (!/^https:\/\/github\.com\/[^/]+\/[^/]+\/releases\/download\/(nightly-[0-9]{14}|v[0-9]+\.[0-9]+\.[0-9]+)\/$/.test(release)) {
  throw new Error("Expected RELEASE, the download URL of this build's release");
}
// The app's CFBundleVersion: the release time, rising across both channels.
const build = process.env.BUILD ?? "";
if (!/^[1-9][0-9]{13}$/.test(build)) throw new Error("Expected BUILD, the release time as 14 digits");

const plist = (key) => execFileSync("plutil", ["-extract", key, "raw", "-o", "-", config], { encoding: "utf8" }).trim();
const seed = Buffer.from(secret, "base64");
const prefix = Buffer.from("302e020100300506032b657004220420", "hex");
const publicKey = createPublicKey(createPrivateKey({ key: Buffer.concat([prefix, seed]), format: "der", type: "pkcs8" }));
if (publicKey.export({ format: "jwk" }).x !== Buffer.from(plist("SUPublicEDKey"), "base64").toString("base64url")) {
  throw new Error("Sparkle signing key does not match the native Nightly public key");
}

const version = explicitVersion;
const feedURL = plist("SUFeedURL");
const runSigner = (args, failure) => {
  try {
    return execFileSync(signer, ["-f", "-", ...args], { input: secret + "\n", encoding: "utf8", stdio: ["pipe", "pipe", "pipe"] }).trim();
  } catch {
    // Sparkle may print malformed key input in its error message.
    throw new Error(failure);
  }
};

mkdirSync(feed, { recursive: true });
const platforms = [["arm64", "Apple-silicon"], ["x86_64", "Intel"]];
if (platform && !platforms.some(([, name]) => name === platform)) throw new Error("Unknown macOS platform");
for (const [arch, nameSuffix] of platforms) {
  if (platform && platform !== nameSuffix) continue;
  const stem = `Ibis-macOS-${nameSuffix}`;
  const source = `${dist}/${stem}.app.tar.gz`;
  const archive = readFileSync(source);
  // The release already carries this archive under its own name.
  const name = `${stem}.app.tar.gz`;
  const appcast = `${feed}/${basename(feedURL).replace("arm64.xml", `${arch}.xml`)}`;
  const url = new URL(name, release);
  const signature = runSigner(["-p", source], `Sparkle could not sign ${source}`);
  if (!verify(null, archive, publicKey, Buffer.from(signature, "base64"))) {
    throw new Error(`Sparkle signature did not verify for ${name}`);
  }
  writeFileSync(appcast, `<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>Ibis</title>
    <item>
      <title>Ibis ${version}</title>
      <sparkle:version>${build}</sparkle:version>
      <sparkle:shortVersionString>${version}</sparkle:shortVersionString>
      <sparkle:minimumSystemVersion>26.0.0</sparkle:minimumSystemVersion>
      <enclosure url="${url}" length="${archive.length}" type="application/octet-stream"
                 sparkle:edSignature="${signature}" />
    </item>
  </channel>
</rss>
`);
  runSigner([appcast], `Sparkle could not sign ${appcast}`);
  runSigner(["--verify", appcast], `Sparkle could not verify ${appcast}`);
}

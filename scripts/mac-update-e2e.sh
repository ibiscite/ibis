#!/usr/bin/env bash
# Native Mac installed-update qualification. Builds two native Nightlies (1001
# and 1002) signed with a disposable identity and Sparkle key, installs 1001,
# serves the signed appcast and archive over loopback HTTPS, and requires
# Sparkle to replace the idle app and relaunch 1002 with no updater failure.
#
# Runs only on a GitHub-hosted macOS runner: it trusts a temporary root for
# localhost TLS and writes the real com.ibiscite.ibis.native defaults, and the
# runner is discarded afterwards. The root's private key is deleted as soon as
# the localhost certificate is signed, and the trust is not removed.
set -euo pipefail
if [[ "${RUNNER_ENVIRONMENT:-}" != github-hosted || "${RUNNER_OS:-}" != macOS ]]; then
  echo "mac-update-e2e.sh runs only on a GitHub-hosted macOS runner (got '${RUNNER_ENVIRONMENT:-}' '${RUNNER_OS:-}')" >&2
  exit 1
fi
umask 077
work=$(mktemp -d)
identifier=com.ibiscite.ibis.native
keychain="$work/signing.keychain-db"
server=
cleanup_command() {
  python3 -c 'import subprocess, sys; subprocess.run(sys.argv[1:], timeout=10, check=True)' "$@" || true
}
cleanup() {
  if [[ -n "$server" ]]; then kill "$server" 2>/dev/null || true; fi
  if [[ -f "$keychain" ]]; then cleanup_command security delete-keychain "$keychain"; fi
  rm -rf "$work"
}
trap cleanup EXIT
case "$(uname -m)" in
  arm64) target=aarch64-apple-darwin; arch=arm64; platform=Apple-silicon ;;
  x86_64) target=x86_64-apple-darwin; arch=x86_64; platform=Intel ;;
esac
rustup target add "$target"
mkdir "$work/notices" "$work/Applications" "$work/dist" "$work/feed"
cp LICENSE NOTICE.md "$work/notices/"
# This package is only installed on the disposable runner.
printf 'Internal update fixture.\n' > "$work/notices/THIRD-PARTY-NOTICES.txt"
bash scripts/sparkle.sh download "$work/Sparkle.tar.xz"
tar -xJf "$work/Sparkle.tar.xz" -C "$work" ./bin/sign_update

# Start with a private loopback TLS root and leaf. Keep production HTTPS and
# Sparkle's signed-feed and signed-archive checks enabled.
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj '/CN=Ibis Update Test Root' \
  -keyout "$work/ca.key" -out "$work/ca.pem"
openssl req -new -newkey rsa:2048 -nodes -subj '/CN=localhost' \
  -keyout "$work/tls.key" -out "$work/tls.csr"
printf 'subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\n' > "$work/tls.ext"
openssl x509 -req -in "$work/tls.csr" -CA "$work/ca.pem" -CAkey "$work/ca.key" \
  -CAcreateserial -days 2 -sha256 -extfile "$work/tls.ext" -out "$work/tls.pem"
rm -f "$work/ca.key" "$work/ca.srl"
sudo security add-trusted-cert -d -r trustRoot -p ssl -s localhost -k /Library/Keychains/System.keychain "$work/ca.pem"
python3 -c 'import subprocess, sys; subprocess.run(sys.argv[1:], timeout=10)' security dump-trust-settings -d || true
python3 scripts/mac-update-e2e.py serve "$work" &
server=$!
for ((i=0; i<100; i++)); do
  [[ ! -s "$work/port" ]] || break
  kill -0 "$server"
  sleep 0.1
done
port=$(cat "$work/port")

# Generate a fresh code signing identity shared by both builds, and a separate
# Sparkle key. The release identities and secrets are never needed.
password=$(uuidgen)
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj '/CN=Ibis Update Test Signing' \
  -addext 'extendedKeyUsage=codeSigning' -addext 'keyUsage=digitalSignature' \
  -keyout "$work/sign.key" -out "$work/sign.pem"
# Keychain's PKCS#12 importer requires the legacy envelope for this temporary identity.
openssl pkcs12 -export -inkey "$work/sign.key" -in "$work/sign.pem" \
  -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 -passout "pass:$password" -out "$work/sign.p12"
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 3600 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$work/sign.p12" -k "$keychain" -P "$password" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
leaf=$(security find-certificate -Z "$keychain" | awk '/SHA-1 hash:/ {print tolower($3)}')

SPARKLE_EDDSA_PRIVATE_KEY=$(node --input-type=module -e '
  import { generateKeyPairSync } from "node:crypto";
  const { privateKey } = generateKeyPairSync("ed25519");
  console.log(Buffer.from(privateKey.export({format: "jwk"}).d, "base64url").toString("base64"));
')
public_key=$(SPARKLE_EDDSA_PRIVATE_KEY="$SPARKLE_EDDSA_PRIVATE_KEY" node --input-type=module -e '
  import { createPrivateKey, createPublicKey } from "node:crypto";
  const prefix = Buffer.from("302e020100300506032b657004220420", "hex");
  const seed = Buffer.from(process.env.SPARKLE_EDDSA_PRIVATE_KEY, "base64");
  const key = createPrivateKey({key: Buffer.concat([prefix, seed]), format: "der", type: "pkcs8"});
  console.log(Buffer.from(createPublicKey(key).export({format: "jwk"}).x, "base64url").toString("base64"));
')

app="target/$target/release/bundle-sparkle/macos/Ibis Nightly.app"
installed="$work/Applications/Ibis Nightly.app"
for build in 1001 1002; do
  version="0.0.0-nightly.$build"
  bash scripts/native-macos.sh package-app "$target" "$work/notices" "$work/Sparkle.tar.xz" "$version"
  plist="$app/Contents/Info.plist"
  /usr/libexec/PlistBuddy -c 'Merge native/macos/NightlyUpdate.plist' "$plist"
  plutil -replace SUFeedURL -string "https://localhost:$port/appcast-$arch.xml" "$plist"
  plutil -replace SUPublicEDKey -string "$public_key" "$plist"
  codesign --force --deep --timestamp=none --preserve-metadata=entitlements,flags,runtime \
    --keychain "$keychain" -s "$leaf" "$app"
  bash scripts/macos-sign.sh requirement "$app" "$identifier" "$leaf"
  if [[ "$build" == 1001 ]]; then
    ditto "$app" "$installed"
  else
    COPYFILE_DISABLE=1 tar -czf "$work/dist/Ibis-macOS-$platform.app.tar.gz" \
      -C "$(dirname "$app")" "$(basename "$app")"
  fi
done
SPARKLE_EDDSA_PRIVATE_KEY="$SPARKLE_EDDSA_PRIVATE_KEY" node scripts/sign-sparkle-nightly.mjs \
  "$work/bin/sign_update" "$plist" "$version" "$platform" "$work/dist" "$work/feed"
unset SPARKLE_EDDSA_PRIVATE_KEY

# A due background check follows Sparkle's ordinary launch scheduler.
defaults write "$identifier" SULastCheckTime -date '2001-01-01 00:00:00 +0000'
pid=$(swift scripts/mac-update-e2e.swift "$installed")
python3 scripts/mac-update-e2e.py verify "$installed" "$pid"

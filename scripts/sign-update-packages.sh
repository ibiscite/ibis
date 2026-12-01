#!/usr/bin/env bash
# Preview's "Sign the update packages" steps (preview.yml), from the repository
# root: sign the channel's update packages in dist/, whose checksums and provenance
# the step before just verified, and write feed/latest.json listing them.
#   scripts/sign-update-packages.sh release   TAG names the release (v1.2.3)
#   scripts/sign-update-packages.sh nightly   SHA names the commit
# TAURI_SIGNING_PRIVATE_KEY(_PASSWORD) and REPO come from the workflow. The
# feed refuses a signature made with any key other than the app's own.
set -euo pipefail
case "${1:-}" in
  release)
    # The feed's version must be the one the app reports, or it would offer
    # the same release again and again.
    workspace=$(node scripts/update-feed.mjs release)
    if [ "${TAG#v}" != "$workspace" ]; then
      echo "::error::$TAG does not match the workspace version $workspace."
      exit 1
    fi
    version="${TAG#v}"
    url="https://github.com/$REPO/releases/download/$TAG"
    notes="Ibis $version. Release notes: https://github.com/$REPO/releases/tag/$TAG" ;;
  nightly)
    version=$(node scripts/update-feed.mjs version)
    url="https://github.com/$REPO/releases/download/nightly"
    notes="Nightly build of ${SHA:0:12} on main." ;;
  *) echo "usage: $0 release|nightly" >&2; exit 2 ;;
esac
packages=$(node scripts/update-feed.mjs update-packages "$version")
while IFS= read -r file; do
  apps/desktop/node_modules/.bin/tauri signer sign --app-version "$version" "dist/$file" > /dev/null
done <<< "$packages"
mkdir -p feed
mv dist/*.sig feed/
node scripts/update-feed.mjs manifest feed "$url" "$version" "$notes"
if [ "$1" = nightly ]; then
  mv feed/latest.json feed/tauri-nightly.json
  if [ -d pointer/dist ]; then
    mkdir feed/bridge
    for platform in macOS-Apple-silicon macOS-Intel; do
      archive="pointer/dist/Ibis-$platform.app.tar.gz"
      apps/desktop/node_modules/.bin/tauri signer sign --app-version "$version" "$archive" > /dev/null
      mv "$archive.sig" feed/
      ln "$archive" "feed/bridge/Ibis-Nightly-bridge-$platform.app.tar.gz"
      cp "pointer/sbom/Ibis-$platform.cdx.json" "feed/bridge/Ibis-Nightly-bridge-$platform.cdx.json"
    done
    for platform in Windows Linux; do
      cp "sbom/Ibis-$platform.cdx.json" "feed/bridge/Ibis-Nightly-bridge-$platform.cdx.json"
    done
    ln dist/Ibis-Windows-setup.exe feed/bridge/Ibis-Nightly-bridge-Windows-setup.exe
    ln dist/Ibis-Linux.AppImage feed/bridge/Ibis-Nightly-bridge-Linux.AppImage
    (cd feed/bridge && shasum -a 256 Ibis-Nightly-bridge-*.app.tar.gz Ibis-Nightly-bridge-*.exe Ibis-Nightly-bridge-*.AppImage) > feed/bridge/Ibis-Nightly-bridge-SHA256SUMS.txt
    node scripts/update-feed.mjs manifest feed "$url" "$version" "On Mac, Ibis Nightly has moved to the native app." bridge
  fi
  cat feed/tauri-nightly.json
else
  cat feed/latest.json
fi
rm feed/*.sig

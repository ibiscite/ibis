#!/usr/bin/env bash
# Build the native Nightly disk image from an already packaged app.
set -euo pipefail
if [[ $# != 2 || ${1##*/} != 'Ibis Nightly.app' ]]; then
  echo 'Usage: native-macos-dmg.sh "Ibis Nightly.app" OUTPUT.dmg' >&2
  exit 2
fi

layout=$(cd "$(dirname "$0")/native-macos-dmg" && pwd)
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
image="$staging/image"
mkdir "$image"
ditto "$1" "$image/Ibis Nightly.app"
ln -s /Applications "$image/Applications"
cp "$layout/FinderLayout.dsstore" "$image/.DS_Store"
cp "$layout/Background.tiff" "$image/.background.tiff"
# Hosted runners sometimes refuse with "Resource busy"; a later attempt succeeds.
for attempt in 1 2 3; do
  if hdiutil create -fs HFS+ -format UDZO -volname 'Ibis Nightly' -srcfolder "$image" "$staging/package.dmg"; then break; fi
  [[ $attempt != 3 ]] || exit 1
  rm -f "$staging/package.dmg"
  echo "hdiutil create failed; retrying in 15 seconds ($attempt of 3)" >&2
  sleep 15
done
mv "$staging/package.dmg" "$2"

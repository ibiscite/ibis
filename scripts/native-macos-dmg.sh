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
hdiutil create -quiet -fs HFS+ -format UDZO -volname 'Ibis Nightly' -srcfolder "$image" "$staging/package.dmg"
mv "$staging/package.dmg" "$2"

#!/usr/bin/env bash
# Build a disk image from an already packaged Mac app.
set -euo pipefail
if [[ $# != 2 ]]; then
  echo 'Usage: native-macos-dmg.sh APP OUTPUT.dmg' >&2
  exit 2
fi
app=${1##*/}
case "$app" in
  'Ibis.app'|'Ibis Nightly.app') product=${app%.app} ;;
  *) echo 'Expected Ibis.app or Ibis Nightly.app' >&2; exit 2 ;;
esac

layout=$(cd "$(dirname "$0")/native-macos-dmg" && pwd)
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
image="$staging/image"
mkdir "$image"
ditto "$1" "$image/$app"
ln -s /Applications "$image/Applications"
if [[ "$product" == "Ibis Nightly" ]]; then
  cp "$layout/FinderLayout.dsstore" "$image/.DS_Store"
  cp "$layout/Background.tiff" "$image/.background.tiff"
fi
hdiutil create -quiet -fs HFS+ -format UDZO -volname "$product" -srcfolder "$image" "$staging/package.dmg"
mv "$staging/package.dmg" "$2"

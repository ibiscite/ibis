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
# Hosted runners sometimes refuse with "Resource busy"; a later attempt succeeds.
for attempt in 1 2 3; do
  if hdiutil create -fs HFS+ -format UDZO -volname "$product" -srcfolder "$image" "$staging/package.dmg"; then break; fi
  [[ $attempt != 3 ]] || exit 1
  rm -f "$staging/package.dmg"
  echo "hdiutil create failed; retrying in 15 seconds ($attempt of 3)" >&2
  sleep 15
done
mv "$staging/package.dmg" "$2"

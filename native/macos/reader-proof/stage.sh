#!/usr/bin/env bash
# Stage the branch-only renderer in the development bundle without opening it.
set -euo pipefail
if [[ $# != 1 || ! -d "$1" ]]; then
  echo 'Usage: bash native/macos/reader-proof/stage.sh EMPTY-STAGING-DIRECTORY' >&2
  exit 2
fi
stage=$(cd "$1" && pwd)
source_dir=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$source_dir/../../.." && pwd)
product="$stage/Ibis Reader Check.app"
assets="$product/Contents/Resources/Reader"
test ! -e "$product"
touch "$stage/.metadata_never_index"
ditto "$root/target/native-macos/Ibis.app" "$product"
if [[ ! -d "$assets" ]]; then
  bash "$source_dir/../Reader/stage-assets.sh" "$assets"
fi
plutil -insert IbisReaderQualification -bool true "$product/Contents/Info.plist"
plutil -replace CFBundleIdentifier -string 'org.ibiscite.ibis.reader-check' "$product/Contents/Info.plist"
plutil -replace CFBundleName -string 'Ibis Reader Check' "$product/Contents/Info.plist"
plutil -replace CFBundleDisplayName -string 'Ibis Reader Check' "$product/Contents/Info.plist"
codesign --force --sign - "$product/Contents/MacOS/ibis"
codesign --force --sign - "$product"
codesign --verify --deep --strict "$product"
python3 "$source_dir/fixtures.py" "$stage/fixtures"
printf '%s\n' "$product"

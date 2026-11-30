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
test ! -e "$product" && test ! -e "$stage/package"
touch "$stage/.metadata_never_index"
npm pack --offline --ignore-scripts --pack-destination "$stage" pdfjs-dist@6.5.438 >/dev/null
tar -xzf "$stage/pdfjs-dist-6.5.438.tgz" -C "$stage"
ditto "$root/target/native-macos/Ibis.app" "$product"
mkdir "$assets"
cp "$source_dir"/index.html "$source_dir"/reader.css "$source_dir"/reader.mjs "$assets/"
cp "$stage/package/build/pdf.mjs" "$stage/package/LICENSE" "$assets/"
{ cat "$stage/package/build/pdf.worker.mjs"; printf '\n'; cat "$source_dir/worker-policy.mjs"; } > "$assets/worker.mjs"
plutil -replace CFBundleIdentifier -string 'org.ibiscite.ibis.reader-check' "$product/Contents/Info.plist"
plutil -replace CFBundleName -string 'Ibis Reader Check' "$product/Contents/Info.plist"
plutil -replace CFBundleDisplayName -string 'Ibis Reader Check' "$product/Contents/Info.plist"
codesign --force --sign - "$product/Contents/MacOS/ibis"
codesign --force --sign - "$product"
codesign --verify --deep --strict "$product"
python3 "$source_dir/fixtures.py" "$stage/fixtures"
printf '%s\n' "$product"

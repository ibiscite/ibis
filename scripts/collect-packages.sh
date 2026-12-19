#!/usr/bin/env bash
# Collect the Mac app, disk image and standalone CLI with release checksums.
set -euo pipefail
[[ $# == 1 ]] || { echo 'Usage: collect-packages.sh BUNDLE' >&2; exit 2; }
bundle=$1
case "$TARGET" in
  aarch64-apple-darwin) platform=macOS-Apple-silicon; renderer=mac-arm64 ;;
  x86_64-apple-darwin) platform=macOS-Intel; renderer=mac-x64 ;;
  *) echo "no download name for $TARGET" >&2; exit 1 ;;
esac
notices=${NOTICES:-target/notices}
product=Ibis

mkdir dist cli
cp "$bundle/dmg/$product.dmg" "dist/Ibis-$platform.dmg"
COPYFILE_DISABLE=1 tar -czf "dist/Ibis-$platform.app.tar.gz" -C "$bundle/macos" "$product.app"
files=(LICENSE NOTICE.md THIRD-PARTY-NOTICES.txt)
for file in "${files[@]}"; do cp "$notices/$file" cli/; done
cp "target/$TARGET/release/ibis" cli/
"${PYTHON:-python3}" "$(dirname "$0")/pdfium.py" "$renderer" --output cli
codesign --force --sign - cli/libpdfium.dylib
COPYFILE_DISABLE=1 tar -czf "dist/ibis-$platform.tar.gz" -C cli ibis "${files[@]}" libpdfium.dylib notices
(cd dist && shasum -a 256 -- "Ibis-$platform.dmg" "Ibis-$platform.app.tar.gz" "ibis-$platform.tar.gz") > "dist/SHA256SUMS-$TARGET.txt"
cat "dist/SHA256SUMS-$TARGET.txt"

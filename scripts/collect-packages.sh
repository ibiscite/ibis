#!/usr/bin/env bash
# Collect the Mac app, disk image and standalone CLI with release checksums.
set -euo pipefail
[[ $# == 1 ]] || { echo 'Usage: collect-packages.sh BUNDLE' >&2; exit 2; }
bundle=$1
case "$TARGET" in
  aarch64-apple-darwin) platform=macOS-Apple-silicon ;;
  x86_64-apple-darwin) platform=macOS-Intel ;;
  *) echo "no download name for $TARGET" >&2; exit 1 ;;
esac
notices=${NOTICES:-target/notices}
product=Ibis
if [[ "${IBIS_RELEASE_CHANNEL:-nightly}" != stable ]]; then product='Ibis Nightly'; fi

mkdir dist cli
cp "$bundle/dmg/$product.dmg" "dist/Ibis-$platform.dmg"
COPYFILE_DISABLE=1 tar -czf "dist/Ibis-$platform.app.tar.gz" -C "$bundle/macos" "$product.app"
files=(LICENSE NOTICE.md THIRD-PARTY-NOTICES.txt)
for file in "${files[@]}"; do cp "$notices/$file" cli/; done
cp "target/$TARGET/release/ibis" cli/
COPYFILE_DISABLE=1 tar -czf "dist/ibis-$platform.tar.gz" -C cli ibis "${files[@]}"
(cd dist && shasum -a 256 -- "Ibis-$platform.dmg" "Ibis-$platform.app.tar.gz" "ibis-$platform.tar.gz") > "dist/SHA256SUMS-$TARGET.txt"
cat "dist/SHA256SUMS-$TARGET.txt"

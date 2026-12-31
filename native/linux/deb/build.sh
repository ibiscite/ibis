#!/usr/bin/env bash
set -euo pipefail

nightly=false
if [ "${1:-}" = --nightly ]; then
  nightly=true
  shift
fi
if [ "$#" -ne 3 ]; then
  echo 'Usage: bash native/linux/deb/build.sh [--nightly] BUILD_DIR NOTICES_DIR OUTPUT.deb' >&2
  exit 2
fi

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../../.." && pwd)
binaries=$(realpath "$1")
notices=$(realpath "$2")
output=$(realpath -m "$3")
package=ibis-gtk-dev
launcher=ibis-gtk
description='Ibis GTK development citation picker'
id=$("$binaries/ibis-gtk" --application-id)
version=$(IBIS_CONFIG_DIR="$root/.test-profile" "$binaries/ibis" --version)
version=${version#ibis }
test "$("$binaries/ibis-gtk" --version)" = "$version"
python3 "$root/scripts/build_mode.py" "$binaries/ibis-gtk" "$binaries/ibis"
if $nightly; then
  package=ibis-nightly
  launcher=ibis-nightly
  description='Ibis Nightly citation picker'
  test "$id" = "$(cat "$here/nightly-id")"
  [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+-nightly\.[0-9]{14}\+[0-9a-f]{7}$ ]]
  version=${version%%+*}
else
  test -f "$here/$id.desktop"
fi
dpkg --validate-version "$version"

umask 022
mkdir -p "$(dirname "$output")"
work=$(mktemp -d "$(dirname "$output")/.ibis-deb.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
stage="$work/package"
libexec="$stage/usr/lib/$package"
documents="$stage/usr/share/doc/$package"
mkdir -p "$stage/DEBIAN" "$stage/usr/bin" "$work/debian"

install -D -m 755 "$binaries/ibis-gtk" "$libexec/ibis-gtk"
install -D -m 755 "$binaries/ibis" "$libexec/ibis"
# Draws and reads scanned PDF pages with Poppler and Tesseract when installed.
install -D -m 755 "$binaries/IbisOCR" "$libexec/IbisOCR"
ln -s "../lib/$package/ibis-gtk" "$stage/usr/bin/$launcher"
desktop="$stage/usr/share/applications/$id.desktop"
if $nightly; then
  mkdir -p "$(dirname "$desktop")"
  sed "s/@APP_ID@/$id/g" "$here/nightly.desktop.in" > "$desktop"
else
  install -D -m 644 "$here/$id.desktop" "$desktop"
fi
install -D -m 644 "$root/brand/exports/png/ibis-app-icon-512.png" "$stage/usr/share/icons/hicolor/512x512/apps/$id.png"
install -D -m 644 "$root/native/linux/ibis-mark-symbolic.svg" "$stage/usr/share/icons/hicolor/scalable/status/$id-symbolic.svg"
bash "$here/../search/install.sh" "$stage/usr/share" "$id" "/usr/bin/$launcher"
for crate in gtk4 libadwaita; do
  if ! grep -q "^  $crate " "$notices/THIRD-PARTY-NOTICES.txt"; then
    echo "The package notices must include $crate. Run native/linux/deb/notices.py." >&2
    exit 1
  fi
done
for name in LICENSE NOTICE.md THIRD-PARTY-NOTICES.txt; do
  test -s "$notices/$name"
  install -D -m 644 "$notices/$name" "$documents/$name"
done
python3 "$root/scripts/native-licences.py" gtk "$libexec/notices"
python3 "$root/scripts/pdfium.py" --output "$libexec"
cat > "$documents/copyright" <<'COPYRIGHT'
Ibis is licensed under the GNU Affero General Public License, version 3 or later.
Source: https://github.com/ibiscite/ibis
The LICENSE, NOTICE.md and THIRD-PARTY-NOTICES.txt files carry the licence texts and attributions.
COPYRIGHT

architecture=$(dpkg --print-architecture)
cat > "$work/debian/control" <<CONTROL
Source: $package

Package: $package
Architecture: any
Description: $description
CONTROL
depends=$(cd "$work" && dpkg-shlibdeps -O "$libexec/ibis-gtk" "$libexec/ibis" "$libexec/IbisOCR" "$libexec/libpdfium.so")
depends=${depends#shlibs:Depends=}
test -n "$depends"

cat > "$stage/DEBIAN/control" <<CONTROL
Package: $package
Version: $version
Architecture: $architecture
Maintainer: Ibis project <diyanko@ibiscite.org>
Section: text
Priority: optional
Depends: libgtk-4-1 (>= 4.22), libadwaita-1-0 (>= 1.9), poppler-utils, $depends
Recommends: tesseract-ocr, libreoffice-script-provider-python
Homepage: https://ibiscite.org
Description: $description
 Search a BibTeX library and copy the selected citation.
CONTROL

dpkg-deb --root-owner-group --build "$stage" "$work/package.deb"
mv -- "$work/package.deb" "$output"
printf '%s\n' "$output"

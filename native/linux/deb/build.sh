#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 3 ]; then
  echo 'Usage: bash native/linux/deb/build.sh BUILD_DIR NOTICES_DIR OUTPUT.deb' >&2
  exit 2
fi

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../../.." && pwd)
binaries=$(realpath "$1")
notices=$(realpath "$2")
output=$(realpath -m "$3")
package=ibis-gtk-dev
id=org.ibiscite.Ibis.Development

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
ln -s "../lib/$package/ibis-gtk" "$stage/usr/bin/ibis-gtk"
install -D -m 644 "$here/$id.desktop" "$stage/usr/share/applications/$id.desktop"
install -D -m 644 "$root/brand/exports/png/ibis-mark-512.png" "$stage/usr/share/icons/hicolor/512x512/apps/$id.png"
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
cat > "$documents/copyright" <<'COPYRIGHT'
Ibis is licensed under the GNU Affero General Public License, version 3 or later.
Source: https://github.com/ibiscite/ibis
The LICENSE, NOTICE.md and THIRD-PARTY-NOTICES.txt files carry the licence texts and attributions.
COPYRIGHT

version=$("$libexec/ibis" --version)
version=${version#ibis }
dpkg --validate-version "$version"
architecture=$(dpkg --print-architecture)
cat > "$work/debian/control" <<CONTROL
Source: $package

Package: $package
Architecture: any
Description: Ibis GTK development citation picker
CONTROL
depends=$(cd "$work" && dpkg-shlibdeps -O "$libexec/ibis-gtk" "$libexec/ibis")
depends=${depends#shlibs:Depends=}
test -n "$depends"

cat > "$stage/DEBIAN/control" <<CONTROL
Package: $package
Version: $version
Architecture: $architecture
Maintainer: Ibis project <diyanko@ibiscite.org>
Section: text
Priority: optional
Depends: libgtk-4-1 (>= 4.10), libadwaita-1-0 (>= 1.4), $depends
Homepage: https://ibiscite.org
Description: Ibis GTK development citation picker
 Search a BibTeX library and copy the selected citation.
CONTROL

dpkg-deb --root-owner-group --build "$stage" "$work/package.deb"
mv -- "$work/package.deb" "$output"
printf '%s\n' "$output"

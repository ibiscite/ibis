#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -lt 2 ] || [ "$#" -gt 3 ]; then
  echo 'Usage: bash native/linux/deb/check.sh PACKAGE.deb EVIDENCE_DIR [VERSION]' >&2
  exit 2
fi

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../../.." && pwd)
archive=$(realpath "$1")
evidence=$(realpath -m "$2")
fixture="$root/fixtures/website/sample.bib"
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
installed="$scratch/root"
database="$installed/var/lib/dpkg"
mkdir -p "$database/info" "$evidence"
mkdir -m 700 "$scratch/home" "$scratch/runtime" "$scratch/config" "$scratch/cache" "$scratch/state" "$scratch/profile"

# Use the host's installed dependency versions. Package files and transaction
# records go to the alternate root, while the launch uses the host GTK stack.
cp /var/lib/dpkg/status "$database/status"
cp /var/lib/dpkg/info/*.list "$database/info/"
package=$(dpkg-deb --field "$archive" Package)
case "$package" in
  ibis-gtk-dev) launcher=ibis-gtk ;;
  ibis-nightly) launcher=ibis-nightly ;;
  *) echo "Unexpected package: $package" >&2; exit 1 ;;
esac
fakeroot dpkg --root="$installed" --log="$scratch/dpkg.log" --install "$archive"
test "$(dpkg-query --admindir="$database" -W -f='${Status}' "$package")" = 'install ok installed'
mapfile -t entries < <(dpkg-query --admindir="$database" -L "$package" |
  sed -n '\@^/usr/share/applications/[^/]*\.desktop$@p')
test "${#entries[@]}" -eq 1
desktop="${entries[0]}"
desktop-file-validate "$installed$desktop"
id=$(basename "$desktop" .desktop)
provider="$installed/usr/share/gnome-shell/search-providers/$id-search-provider.ini"
runner="$installed/usr/share/krunner/dbusplugins/$id.desktop"
service="$installed/usr/share/dbus-1/services/$id.service"
grep -qx "X-Plasma-DBusRunner-Service=$id" "$runner"
grep -qx "X-Plasma-DBusRunner-Path=/${id//.//}/search" "$runner"
grep -qx "BusName=$id" "$provider"
grep -qx "Name=$id" "$service"
grep -qx "Exec=/usr/bin/$launcher --gapplication-service" "$service"
grep -qx "ObjectPath=/${id//.//}/search" "$provider"

# Run the installed command with an invented library in a disposable profile.
engine="$installed/usr/lib/$package/ibis"
test -s "${engine%/*}/notices/pdfium/combined.txt"
python3 -c 'import ctypes, sys; ctypes.CDLL(sys.argv[1]).FPDF_LoadDocument' "${engine%/*}/libpdfium.so"
mkdir -m 700 "$scratch/cli-home" "$scratch/cli-profile"
touch "$scratch/cli-profile/.ibis-test-profile" "$scratch/profile/.ibis-test-profile"
cli=(env HOME="$scratch/cli-home" IBIS_CONFIG_DIR="$scratch/cli-profile" timeout 30 "$engine")
reported=$("${cli[@]}" --version)
if [ "$#" -eq 3 ] && [ "$reported" != "ibis $3" ]; then
  echo "The bundled CLI reports '$reported', expected 'ibis $3'." >&2
  exit 1
fi
version=${reported#ibis }
if [ "$package" = ibis-nightly ]; then version=${version%%+*}; fi
test "$version" = "$(dpkg-deb --field "$archive" Version)"
citation=$("${cli[@]}" cite vale2024lanterns --file "$fixture" --style apa)
test "$citation" = '(Vale, 2024)'

# Redirect the service's absolute path into the alternate dpkg root.
mkdir -p "$scratch/share/dbus-1/services"
sed "s|^Exec=/usr/|Exec=$installed/usr/|" "$service" > "$scratch/share/dbus-1/services/$id.service"

# Keep the chooser's GVfs helpers from outliving the disposable session.
env -i PATH="$installed/usr/bin:/usr/bin:/bin" HOME="$scratch/home" \
  XDG_CONFIG_HOME="$scratch/config" XDG_CACHE_HOME="$scratch/cache" XDG_STATE_HOME="$scratch/state" \
  XDG_RUNTIME_DIR="$scratch/runtime" XDG_DATA_HOME="$scratch/share" XDG_DATA_DIRS="$installed/usr/share:/usr/share" \
  IBIS_CONFIG_DIR="$scratch/profile" LANG=C.UTF-8 GDK_BACKEND=x11 GSK_RENDERER=cairo GIO_USE_VFS=local \
  IBIS_TEST_PROFILE=1 PYTHONDONTWRITEBYTECODE=1 \
  xvfb-run -a dbus-run-session -- /usr/bin/python3 "$here/check-launch.py" \
    "$installed" "$package" "${desktop##*/}" "$fixture" "$evidence"

fakeroot dpkg --root="$installed" --log="$scratch/dpkg.log" --remove "$package"
test ! -e "$installed$desktop"
test ! -L "$installed/usr/bin/$launcher"
test ! -e "$installed/usr/lib/$package/ibis"
test ! -e "$provider"
test ! -e "$runner"
test ! -e "$service"

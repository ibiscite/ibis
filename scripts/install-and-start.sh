#!/usr/bin/env bash
set -euo pipefail

# Exercise the exact disk image before it can be published.
scratch=$(mktemp -d "$RUNNER_TEMP/ibis-install.XXXXXX")
mount="$scratch/dmg"
cleanup() {
  hdiutil detach "$mount" >/dev/null 2>&1 || true
  rm -rf -- "$scratch"
}
trap cleanup EXIT

hdiutil attach -nobrowse -readonly -mountpoint "$mount" dist/Ibis-macOS-Apple-silicon.dmg
apps=("$mount"/*.app)
[ "${#apps[@]}" -eq 1 ] || exit 1
[ -d "${apps[0]}" ] || exit 1
installed="$scratch/${apps[0]##*/}"
ditto "${apps[0]}" "$installed"
hdiutil detach "$mount" || hdiutil detach -force "$mount"
codesign --verify --deep --strict "$installed"
plist="$installed/Contents/Info.plist"
test "$(plutil -extract CFBundleIdentifier raw -o - "$plist")" = "$IDENTIFIER"
test "$(plutil -extract CFBundleExecutable raw -o - "$plist")" = IbisNative
export IBIS_CONFIG_DIR="$scratch/profile"
mkdir "$IBIS_CONFIG_DIR"
touch "$IBIS_CONFIG_DIR/.ibis-test-profile"
test "$("$installed/Contents/MacOS/ibis" --version)" = "ibis $IBIS_VERSION"
"$installed/Contents/MacOS/ibis" search garcia --file fixtures/bibtex/fidelity.bib
"$installed/Contents/MacOS/ibis" cite accents2021 --file fixtures/bibtex/fidelity.bib --style apa
python3 scripts/stays-up.py "$installed/Contents/MacOS/IbisNative"

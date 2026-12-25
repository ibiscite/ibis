# shellcheck shell=bash
# Sourced by native-macos.sh: the only code that changes the app in /Applications.
# It installs the build in $app.
installed=${IBIS_INSTALLED_APP:-/Applications/Ibis.app} # Checks name an invented one.
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

# Whether /Applications holds the person's own Ibis, which a build that is only
# tried out never replaces. An app without the mark of a test build counts as theirs.
keeps_own_app() {
  [[ -e "$installed" && ${IBIS_OWN_LIBRARY:-} != 1 ]] &&
    ! IBIS_TEST_PACKAGE=1 python3 scripts/build_mode.py "$installed" >/dev/null 2>&1
}

# The copy in /Applications is the only one that claims the bundle id, so the
# hot key and the menu bar item always come from it.
install_app() {
  if keeps_own_app; then
    printf 'Your own Ibis is in %s, so this test build does not replace it. Set IBIS_OWN_LIBRARY=1 to replace it.\n' "$installed" >&2
    exit 1
  fi
  local staging="${installed%/*}/.Ibis.app.new" previous="${installed%/*}/.Ibis.app.old"
  local bundle_id other found
  bundle_id=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist")
  # The released app is also named Ibis.app; never replace a copy that is not this build's app.
  if [[ -e "$installed" ]]; then
    found=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$installed/Contents/Info.plist" 2>/dev/null || true)
    if [[ "$found" != "$bundle_id" ]]; then
      printf '%s holds %s, not %s; move it away first.\n' "$installed" "${found:-another app}" "$bundle_id" >&2
      exit 1
    fi
  fi
  rm -rf "$staging" "$previous"
  ditto "$app" "$staging"
  codesign --verify --strict "$staging"
  pkill -x IbisNative 2>/dev/null || true
  for _ in $(seq 50); do pgrep -x IbisNative >/dev/null || break; sleep 0.1; done
  # Two renames on one volume: the old copy is never half replaced.
  if [[ -e "$installed" ]]; then mv "$installed" "$previous"; fi
  mv "$staging" "$installed"
  rm -rf "$previous"
  # Forget every other copy that claims the bundle id, built here or earlier.
  { "$lsregister" -dump 2>/dev/null || true; } \
    | awk -v id="$bundle_id" '/^path:/ {sub(/^path: */, ""); sub(/ \(0x[0-9a-f]+\)$/, ""); path = $0}
                             $1 == "identifier:" && $2 == id {print path}' \
    | sort -u | while IFS= read -r other; do
        [[ "$other" == "$installed" ]] || "$lsregister" -u "$other" 2>/dev/null || true
      done
  "$lsregister" -f "$installed"
  printf 'Installed %s\n' "$installed"
}

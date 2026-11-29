#!/bin/bash
# Check the latest native Mac Nightly:
#   curl -fsSL https://raw.githubusercontent.com/ibiscite/ibis/main/scripts/hands-on-macos.sh | bash
# --manual opens the picker with an invented library for a hands-on check.
# --journey drives TextEdit and Terminal. The terminal and Ibis Nightly each
# need Accessibility access.
# Each mode accepts a local package directory from a checkout. The app,
# profile and evidence live in a new test folder on the desktop.
set -euo pipefail
set +x
umask 077

repo=https://github.com/ibiscite/ibis
raw=https://raw.githubusercontent.com/ibiscite/ibis/main
identifier=com.ibiscite.ibis.native
dir="" mount="" app_pid=""
fail() { echo "$*" >&2; return 1; }

no_links() {
  local path=$1
  case "$path" in /*) ;; *) path="$PWD/$path" ;; esac
  while [ "$path" != / ]; do
    [ ! -L "$path" ] || { fail "Refusing a symlinked destination."; return 1; }
    path=${path%/*}
    [ -n "$path" ] || path=/
  done
}

regular_destination() {
  no_links "$1" || return 1
  [ ! -e "$1" ] || [ -f "$1" ] || { fail "Expected a regular file destination."; return 1; }
}

cleanup() {
  local status=$?
  trap - EXIT
  if [ -n "$app_pid" ]; then
    kill "$app_pid" 2>/dev/null || true
    wait "$app_pid" 2>/dev/null || true
  fi
  if [ -n "$mount" ]; then
    hdiutil detach -quiet "$mount" || hdiutil detach -quiet -force "$mount" || status=1
  fi
  exit "$status"
}

choose_assets() {
  local chip
  chip=$(uname -m)
  if [ "$(sysctl -in sysctl.proc_translated 2>/dev/null || true)" = 1 ]; then chip=arm64; fi
  case "$chip" in
    arm64) system=macOS-Apple-silicon target=aarch64-apple-darwin ;;
    x86_64) system=macOS-Intel target=x86_64-apple-darwin ;;
    *) fail "Unsupported Mac architecture." ;;
  esac
}

verify_downloads() {
  regular_destination "$dir/checked-sums.txt" || return 1
  # shasum alone accepts an omitted file and warns without failing on bad lines.
  awk -v dmg="Ibis-$system.dmg" -v cli="ibis-$system.tar.gz" '
    { name = $NF; sub(/^\*/, "", name) }
    name == dmg || name == cli {
      count[name]++
      if (NF != 2 || length($1) != 64 || $1 ~ /[^0-9a-fA-F]/ ||
          $0 !~ /^[0-9a-fA-F]+ [ *][^[:space:]]+$/) bad = 1
      else print
    }
    END { if (bad || count[dmg] != 1 || count[cli] != 1) exit 1 }
  ' "$dir/SHA256SUMS-$target.txt" > "$dir/checked-sums.txt" || { fail "Missing, duplicate or malformed asset checksum."; return 1; }
  (cd "$dir" && shasum -a 256 --strict -c checked-sums.txt)
}

stage_app() {
  app="$dir/check/Ibis Nightly.app"
  mount="$dir/mount"
  mkdir "$mount" "$dir/check"
  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$mount" "Ibis-$system.dmg"
  no_links "$mount/Ibis Nightly.app"
  ditto "$mount/Ibis Nightly.app" "$app"
  hdiutil detach -quiet "$mount"
  mount=""
  codesign --verify --deep --strict "$app"
  local plist="$app/Contents/Info.plist"
  [ "$(plutil -extract CFBundleIdentifier raw -o - "$plist")" = "$identifier" ] ||
    fail "The disk image does not contain the native Ibis Nightly bundle."
  [ "$(plutil -extract CFBundleExecutable raw -o - "$plist")" = IbisNative ] ||
    fail "The native app executable is missing from the bundle metadata."
  version=$(plutil -extract CFBundleShortVersionString raw -o - "$plist")
}

check_command_lines() {
  local build bin
  mkdir bin
  # Stream the one regular file. The archive cannot write any paths itself.
  tar -xOzf "ibis-$system.tar.gz" ibis > bin/ibis
  chmod 700 bin/ibis
  build=$(bin/ibis --version)
  [[ "$build" == "ibis $version+"* ]] || fail "The command-line archive does not match the app version."
  [ "$("$app/Contents/MacOS/ibis" --version)" = "$build" ] || fail "The two command-line builds differ."
  echo "$build"
  for bin in bin/ibis "$app/Contents/MacOS/ibis"; do
    "$bin" search garcia --file fidelity.bib | grep -F 'accents2021'
    "$bin" cite accents2021 --file fidelity.bib --style apa
  done
}

launch_fixture() {
  "$app/Contents/MacOS/IbisNative" "$@" > "$dir/startup.log" 2>&1 &
  app_pid=$!
  sleep 3
  if ! kill -0 "$app_pid" 2>/dev/null; then
    cat "$dir/startup.log" >&2
    fail "Ibis Nightly exited during startup."
  fi
  echo "Ibis Nightly $version started on macOS $(sw_vers -productVersion) ($system)."
}

ask() {
  local answer
  while true; do
    printf '%s [y/n/s] ' "$1"
    read -r answer <&3 || return 1
    case "$answer" in
      y|Y) answer=yes ;;
      n|N) answer=no ;;
      s|S) answer=skipped ;;
      *) continue ;;
    esac
    printf '%s — %s\n' "$answer" "$1" >> "$dir/results.txt"
    return
  done
}

manual_check() {
  if pgrep -x IbisNative >/dev/null; then
    fail "Quit the running native Ibis before testing its shortcut."
    return
  fi
  launch_fixture --file "$dir/real-world.bib" --show
  echo "Use ⌥⇧⌘Y or the Ibis menu-bar menu to reopen the picker."
  ask "Search for garcia sleep. Does Ibis show the invented reference and citation preview?"
  ask "Search for sleep and add a result with Tab. Search for sleep again and add another result. Does Return give you both?"
  ask "With an empty TextEdit document, summon Ibis, choose a reference and press Return. Does the citation paste, or can you paste the copied citation with ⌘V?"
  ask "In a Terminal window, summon Ibis and choose a reference. Does Ibis copy it while leaving the command line untouched?"
  cat "$dir/results.txt"
}

# Main: never source or run the installer in automated tests.
[ "$(uname -s)" = Darwin ] || fail "This check is for macOS."
mode=${1:---package}
case "$mode" in
  --package|--manual|--journey) ;;
  *) fail "Usage: hands-on-macos.sh [--package | --manual | --journey] [DIRECTORY]" ;;
esac
[ "$#" -le 2 ] || fail "Supply at most one local package directory."
assets=""
if [ "$#" -eq 2 ]; then assets=$(cd "$2" && pwd); fi
if [ -n "$assets" ] || [ "$mode" = --journey ]; then
  scripts=$(cd "$(dirname "$0")" && pwd)
fi
if [ "$mode" = --journey ]; then
  [ -f "$scripts/smoke-native.py" ] || fail "Run --journey from a checkout."
fi
[ "$mode" != --manual ] || exec 3</dev/tty

choose_assets
no_links "$HOME/Desktop"
dir=$(mktemp -d "$HOME/Desktop/ibis-test-$(date +%Y%m%d-%H%M%S).XXXXXX")
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
cd "$dir"
for file in "Ibis-$system.dmg" "ibis-$system.tar.gz" "SHA256SUMS-$target.txt"; do
  regular_destination "$dir/$file"
  if [ -n "$assets" ]; then cp "$assets/$file" "$file"
  else curl -fsSL -o "$file" "$repo/releases/download/nightly/$file"; fi
done
verify_downloads
stage_app
mkdir profile
export IBIS_CONFIG_DIR="$dir/profile"
fixtures=(fidelity)
if [ "$mode" = --manual ]; then fixtures+=(real-world); fi
for name in "${fixtures[@]}"; do
  if [ -n "$assets" ]; then cp "$scripts/../fixtures/bibtex/$name.bib" "$name.bib"
  else curl -fsSL -o "$name.bib" "$raw/fixtures/bibtex/$name.bib"; fi
done
check_command_lines

case "$mode" in
  --manual) manual_check ;;
  --journey)
    echo "Allow both this terminal and the staged Ibis Nightly in macOS Accessibility."
    printf 'Staged app: %s\n' "$app"
    printf 'To retry this same app: python3 %q --journey --app %q --identifier %q --output %q\n' \
      "$scripts/smoke-native.py" "$app" "$identifier" "$dir/journey"
    python3 "$scripts/smoke-native.py" --journey --app "$app" \
      --identifier "$identifier" --output "$dir/journey"
    ;;
  --package) launch_fixture ;;
esac
echo "Evidence is in $dir."

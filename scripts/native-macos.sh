#!/usr/bin/env bash
# Build the native macOS app. The Swift package links the workspace's Rust archive.
set -euo pipefail
if [[ "$(uname -s)" != Darwin ]]; then
  printf '%s\n' 'The Ibis native app requires macOS.' >&2
  exit 1
fi

mode=${1:-}
case "$mode" in
  build|test|run|dev|install|shots|package) shift ;;
  *)
    printf '%s\n' 'Usage: scripts/native-macos.sh build|run [--file LIBRARY] [--show]' \
      '       scripts/native-macos.sh test [--filter TEST]' \
      '       scripts/native-macos.sh package TARGET NOTICES [SPARKLE_ARCHIVE]  build the Nightly app and disk image' \
      '       scripts/native-macos.sh install  rebuild, replace /Applications/Ibis.app and open it' \
      '       scripts/native-macos.sh dev      install, then open the picker on the review library' \
      '       scripts/native-macos.sh shots [DIR]  screenshot every review state in light and dark' >&2
    exit 2
    ;;
esac

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
package="$root/native/macos"
app="$root/target/native-macos/Ibis.app"
export CARGO_TARGET_DIR="$root/target"
# The app needs the macOS 26 SDK (Swift 6.2) even though it runs on macOS 15.
# Hosted runners and older Macs may default to an older Xcode beside a newer one.
if [[ -z "${DEVELOPER_DIR:-}" ]] && ! swift --version 2>/dev/null | grep -Eq 'Swift version (6\.[2-9]|[7-9])'; then
  newest=$(ls -d /Applications/Xcode_26*.app /Applications/Xcode-26*.app 2>/dev/null | sort -V | tail -1 || true)
  if [[ -n "$newest" ]]; then
    export DEVELOPER_DIR="$newest/Contents/Developer"
  else
    printf '%s\n' 'The native app needs Xcode 26 or its Command Line Tools (Swift 6.2).' >&2
    exit 1
  fi
fi
# SwiftPM records the deployment target as the SDK version, which makes macOS
# draw the pre-26 look. Record the SDK the app is really built with.
sdk_version=$(xcrun --sdk macosx --show-sdk-version)
link_sdk=(-Xlinker -platform_version -Xlinker macos -Xlinker 15.0 -Xlinker "$sdk_version")
swift_build=(--package-path "$package")
swift_package=("${swift_build[@]}")
scratch="$package/.build"
rust_build=()
rust_bin="$CARGO_TARGET_DIR/debug"
product=Ibis
sparkle_dir=

if [[ "$mode" == package ]]; then
  [[ $# == 2 || $# == 3 ]] || { echo 'Usage: native-macos.sh package TARGET NOTICES [SPARKLE_ARCHIVE]' >&2; exit 2; }
  target=$1 notices=$2
  case "$target" in
    aarch64-apple-darwin) arch=arm64 ;;
    x86_64-apple-darwin) arch=x86_64 ;;
    *) echo "Unknown native macOS target: $target" >&2; exit 2 ;;
  esac
  product='Ibis Nightly'
  version=$(node scripts/update-feed.mjs version)
  commit=$(git rev-parse HEAD)
  export IBIS_VERSION="$version+${commit:0:7}"
  export MACOSX_DEPLOYMENT_TARGET=15.0
  rust_build=(--release --target "$target")
  rust_bin="$CARGO_TARGET_DIR/$target/release"
  bundle="$rust_bin/bundle"
  scratch="$CARGO_TARGET_DIR/native-macos/$target/swift"
  if [[ $# == 3 ]]; then
    # Use the same private snapshot for the pin and extraction.
    mkdir -p "$(dirname "$scratch")"
    sparkle_dir=$(mktemp -d "$(dirname "$scratch")/sparkle-inputs.XXXXXX")
    trap 'rm -rf -- "$sparkle_dir"' EXIT
    cp "$3" "$sparkle_dir/input.tar.xz"
    sparkle_digest=1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27
    actual=$(shasum -a 256 < "$sparkle_dir/input.tar.xz")
    [[ ${actual%% *} == "$sparkle_digest" ]] || {
      echo 'The archive is not the pinned Sparkle 2.10.1 distribution.' >&2
      exit 2
    }
    tar -xJf "$sparkle_dir/input.tar.xz" -C "$sparkle_dir" ./Sparkle.framework ./LICENSE
    # Separate link products and installers keep Sparkle out of an ordinary build.
    scratch="$scratch-sparkle"
    bundle="$bundle-sparkle"
    link_sdk+=(-Xswiftc -F -Xswiftc "$sparkle_dir" -Xlinker -F -Xlinker "$sparkle_dir"
               -Xlinker -framework -Xlinker Sparkle
               -Xlinker -rpath -Xlinker '@executable_path/../Frameworks')
  fi
  app="$bundle/macos/$product.app"
  swift_package+=(--scratch-path "$scratch")
  swift_build=("${swift_package[@]}" --configuration release --triple "$arch-apple-macosx15.0")
  build_mark="$CARGO_TARGET_DIR/native-macos/$target/build"
  mkdir -p "$(dirname "$build_mark")"
  printf '\nIbis-Build: %s\n' "$IBIS_VERSION" > "$build_mark"
  link_sdk+=(-Xlinker -sectcreate -Xlinker __TEXT -Xlinker __ibis_build -Xlinker "$build_mark")
fi
export IBIS_NATIVE_RUST_ARCHIVE="$rust_bin/libibis_native_ffi.a"
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"

# The optional arrays are empty for the repo build (including Bash 3.2).
cargo build --locked -p ibis -p ibis-native-ffi ${rust_build[@]+"${rust_build[@]}"}
# SwiftPM treats both files as linker flags. Relink when their contents change.
fingerprint=$(shasum -a 256 "$IBIS_NATIVE_RUST_ARCHIVE" ${build_mark:+"$build_mark"})
link_stamp="$scratch/ibis-link-inputs.sha256"
if [[ ! -f "$link_stamp" || "$(cat "$link_stamp")" != "$fingerprint" ]]; then
  swift package "${swift_package[@]}" clean
  mkdir -p "$scratch"
  printf '%s\n' "$fingerprint" > "$link_stamp"
fi
if [[ "$mode" == test ]]; then
  cargo test --locked -p ibis-native-ffi
  hang_log="$CARGO_TARGET_DIR/native-macos/test-hang.txt"
  # The native CI evidence step uploads this directory even on failure.
  if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
    hang_log="$root/screenshots/native-macos-test-hang.txt"
  fi
  python3 scripts/native-macos-watchdog.py "$hang_log" \
    swift test --package-path "$package" --jobs 3 "${link_sdk[@]}" "$@"
  exit
fi

swift build "${swift_build[@]}" --jobs 3 "${link_sdk[@]}"
swift_bin=$(swift build "${swift_build[@]}" --show-bin-path "${link_sdk[@]}")
# Spotlight would register this build copy as a second app; keep it unindexed.
mkdir -p "$(dirname "$app")"
touch "$(dirname "$app")/.metadata_never_index"
# Resources are copied fresh each build, so a removed file never stays behind.
rm -rf "$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$package/Info.plist" "$app/Contents/Info.plist"
cp "$swift_bin/IbisNative" "$app/Contents/MacOS/IbisNative"
# The daemon handshake uses the CLI binary's size and modification time.
cp -p "$rust_bin/ibis" "$app/Contents/MacOS/ibis"
cp "$root/apps/desktop/src-tauri/icons/icon.icns" "$app/Contents/Resources/"
cp "$root/brand/exports/png/ibis-menu-bar.png" "$app/Contents/Resources/"
cp -R "$root/brand/exports/macos-picker" "$app/Contents/Resources/"
if [[ "$mode" == package ]]; then
  plist="$app/Contents/Info.plist"
  plutil -replace CFBundleName -string "$product" "$plist"
  plutil -replace CFBundleDisplayName -string "$product" "$plist"
  plutil -insert CFBundleShortVersionString -string "$version" "$plist"
  mkdir "$app/Contents/Resources/notices"
  for file in LICENSE NOTICE.md THIRD-PARTY-NOTICES.txt; do
    cp "$notices/$file" "$app/Contents/Resources/notices/"
  done
  if [[ -n "$sparkle_dir" ]]; then
    # Use the same commit timestamp as the Nightly version for Sparkle's build.
    plutil -replace CFBundleVersion -string "${version##*.}" "$plist"
    rm -rf -- "$app/Contents/Frameworks"
    mkdir "$app/Contents/Frameworks"
    ditto "$sparkle_dir/Sparkle.framework" "$app/Contents/Frameworks/Sparkle.framework"
    cp "$sparkle_dir/LICENSE" "$app/Contents/Resources/notices/Sparkle-LICENSE"
    # The signed outer local package deliberately carries no feed or key.
  fi
  codesign --force --sign - "$app/Contents/MacOS/ibis"
fi
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
printf 'Built %s\n' "$app"

if [[ "$mode" == package ]]; then
  mkdir -p "$bundle/dmg"
  bash scripts/native-macos-dmg.sh "$app" "$bundle/dmg/$product.dmg"
  exit
fi

review="$package/Review.csljson"
installed=/Applications/Ibis.app
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

# The copy people use lives in /Applications and is the only one that claims
# the bundle id, so the hot key and the menu bar item always come from it.
install_app() {
  local staging="/Applications/.Ibis.app.new" previous="/Applications/.Ibis.app.old"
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

if [[ "$mode" == install ]]; then
  install_app
  open "$installed"
  exit
fi

if [[ "$mode" == dev ]]; then
  install_app
  open -a "$installed" --args --file "$review" --show
  exit
fi

if [[ "$mode" == shots ]]; then
  # Each state gets its own isolated settings and invented input.
  out=${1:-"$root/target/native-macos/shots"}
  mkdir -p "$out"
  config=$(mktemp -d)
  pid=
  cleanup_shots() {
    if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; fi
    "$lsregister" -u "$app" 2>/dev/null || true
    rm -rf "$config"
  }
  trap cleanup_shots EXIT
  printf '%s\n' 'This invented library is invalid CSL JSON.' > "$config/Unreadable.csljson"
  states=(results search draft details peek no-matches larger choose copy-reason notice-offer
          missing-library unreadable-library practice refused-paste permission-card
          settings-general settings-appearance settings-library)
  idle() { ioreg -c IOHIDSystem | awk '/HIDIdleTime/ {print int($NF / 1000000000)}'; }
  pictures=()
  status=0
  for appearance in light dark; do
    for state in "${states[@]}"; do
      # The picker takes keys without activating. Give the person time to stop typing.
      for _ in $(seq 60); do (( $(idle) >= 3 )) && break; sleep 1; done
      args=(--state "$state" --appearance "$appearance")
      case "$state" in
        choose|practice|permission-card) ;;
        missing-library) args+=(--file "$config/Missing.csljson");;
        unreadable-library) args+=(--file "$config/Unreadable.csljson");;
        *) args+=(--file "$review");;
      esac
      profile="$config/$appearance-$state"
      mkdir -p "$profile"
      IBIS_CONFIG_DIR="$profile" "$app/Contents/MacOS/IbisNative" "${args[@]}" >"$profile/run.log" 2>"$profile/error.log" &
      pid=$!
      for _ in $(seq 300); do
        grep -q '^ready ' "$profile/run.log" && break
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.2
      done
      # A window ID captures Settings. A rect includes composited glass and its backdrop.
      ready=$(awk '/^ready / {print $2, $3; exit}' "$profile/run.log")
      picture="$out/$appearance-$state.png"
      rm -f "$picture"
      if [[ "$ready" == rect* ]]; then
        screencapture -o -x -R "${ready#rect }" "$picture" || status=1
      elif [[ -n "$ready" ]]; then
        screencapture -o -x -l "${ready% }" "$picture" || status=1
      else
        printf 'No window for %s (%s)\n' "$state" "$appearance" >&2
        cat "$profile/error.log" >&2
        status=1
      fi
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
      pid=
      grep -h '^columns' "$profile/error.log" >&2 || true
      if grep -h 'settle timeout\|column mismatch' "$profile/error.log" >&2; then status=1; fi
      if [[ -s "$picture" ]]; then pictures+=("$picture"); else status=1; fi
    done
  done
  xcrun swiftc -O scripts/native-macos-contrast.swift -o "$config/contrast"
  "$config/contrast" "${pictures[@]}" || status=1
  printf 'Screenshots in %s\n' "$out"
  exit "$status"
fi

if [[ "$mode" == run ]]; then
  install_app
  launch=(-a "$installed")
  if [[ -n "${IBIS_CONFIG_DIR:-}" ]]; then
    launch+=(--env "IBIS_CONFIG_DIR=$IBIS_CONFIG_DIR")
  fi
  args=()
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --file)
        if [[ $# -lt 2 ]]; then printf '%s\n' 'Provide a path after --file.' >&2; exit 2; fi
        case "$2" in
          /*) args+=(--file "$2") ;;
          *) args+=(--file "$root/$2") ;;
        esac
        shift 2
        ;;
      --show) args+=(--show); shift ;;
      *) printf 'Unknown argument: %s\n' "$1" >&2; exit 2 ;;
    esac
  done
  if [[ ${#args[@]} -eq 0 ]]; then
    open "${launch[@]}"
  else
    open "${launch[@]}" --args "${args[@]}"
  fi
fi

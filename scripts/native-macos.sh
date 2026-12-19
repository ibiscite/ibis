#!/usr/bin/env bash
# Build the native macOS app. The Swift package links the workspace's Rust archive.
set -euo pipefail
if [[ "$(uname -s)" != Darwin ]]; then
  printf '%s\n' 'The Ibis native app requires macOS.' >&2
  exit 1
fi

mode=${1:-}
case "$mode" in
  build|test|run|dev|install|shots|package|package-app) shift ;;
  *)
    printf '%s\n' 'Usage: scripts/native-macos.sh build|run [--file LIBRARY] [--show]' \
      '       scripts/native-macos.sh test [--filter TEST]' \
      '       scripts/native-macos.sh test --skip-shell-replies|--replay-shell-replies' \
      '       scripts/native-macos.sh package TARGET NOTICES [SPARKLE_ARCHIVE]  build the app and disk image' \
      '       scripts/native-macos.sh package-app TARGET NOTICES SPARKLE_ARCHIVE VERSION  build only the Nightly app' \
      '       scripts/native-macos.sh install  rebuild, replace /Applications/Ibis.app and open it' \
      '       scripts/native-macos.sh dev      install, then open the picker on the review library' \
      '       scripts/native-macos.sh shots [DIR] [--all | --only STATE ...] [--before REF] [--skip-contrast]  build the review gallery' >&2
    exit 2
    ;;
esac

skip_shell_replies=false
replay_shell_replies=false
if [[ "$mode" == test ]]; then
  case "${1:-}" in
    --skip-shell-replies)
      skip_shell_replies=true
      shift
      set -- --skip ContractFixtureTests "$@"
      ;;
    --replay-shell-replies)
      replay_shell_replies=true
      shift
      set -- --skip-build --filter ContractFixtureTests "$@"
      ;;
  esac
fi

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
package="$root/native/macos"
app="$root/target/native-macos/Ibis.app"
# A local build signs with this Mac's own pinned identity when
# scripts/macos-local-signing.sh has set one up, so macOS keeps the
# Accessibility grant across rebuilds. CI and other Macs sign ad hoc; Preview
# re-signs published builds with the Nightly identity (docs/code-signing.md).
identity=${IBIS_MACOS_SIGN_IDENTITY:-}
if [[ -z "$identity" && -z "${CI:-}" && -n "${HOME:-}" ]]; then
  dev="$HOME/Library/Application Support/IbisDev"
  keychain="$HOME/Library/Keychains/ibis-dev.keychain-db"
  if [[ -r "$dev/sign-identity" ]]; then
    identity=$(tr -d '[:space:]' < "$dev/sign-identity")
    if [[ -n "$identity" && -r "$dev/keychain-password.txt" && -e "$keychain" ]]; then
      # A dedicated keychain locks at logout; it holds only this throwaway identity.
      security unlock-keychain -p "$(<"$dev/keychain-password.txt")" "$keychain" || true
    fi
    if [[ -n "$identity" ]] && ! security find-identity -p codesigning | grep -qi "$identity"; then
      printf 'The local signing identity %s is missing; signing ad hoc, so Accessibility must be granted again.\n' "$identity" >&2
      identity=''
    fi
  fi
fi
identity=${identity:--}
if [[ "$mode" == shots ]]; then
  out='' only='' before='' all_states=false skip_contrast=false
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --all) all_states=true; shift ;;
      --skip-contrast) skip_contrast=true; shift ;;
      --only|--before)
        [[ $# -ge 2 && -n "$2" && "$2" != -* ]] || { printf 'Provide a value for %s.\n' "$1" >&2; exit 2; }
        if [[ "$1" == --only ]]; then only+="$2"$'\n'; else before=$2; fi
        shift 2
        ;;
      -*) printf 'Unknown shots option: %s\n' "$1" >&2; exit 2 ;;
      *)
        [[ -z "$out" ]] || { echo 'Provide one gallery directory.' >&2; exit 2; }
        out=$1
        shift
        ;;
    esac
  done
  out=${out:-"$root/target/native-macos/shots"}
  if [[ -n "$before" ]]; then before=$(git rev-parse --verify --end-of-options "$before^{commit}"); fi
fi
if [[ "$mode" == package || "$mode" == package-app ]]; then
  export CARGO_TARGET_DIR="$root/target"
else
  CARGO_TARGET_DIR=$(cargo metadata --locked --no-deps --format-version 1 | python3 -c \
    'import json, sys; print(json.load(sys.stdin)["target_directory"])')
  export CARGO_TARGET_DIR
fi
# The app needs the macOS 27 SDK (Swift 6.4) or newer.
# Hosted runners and older Macs may default to an older Xcode beside a newer one.
if [[ -z "${DEVELOPER_DIR:-}" ]] && ! swift --version 2>/dev/null | grep -Eq 'Swift version (6\.[4-9]|[7-9])'; then
  newest=$(ls -d /Applications/Xcode_27*.app /Applications/Xcode-27*.app 2>/dev/null | sort -V | tail -1 || true)
  if [[ -n "$newest" ]]; then
    export DEVELOPER_DIR="$newest/Contents/Developer"
  else
    printf '%s\n' 'The native app needs Xcode 27 or its Command Line Tools (Swift 6.4).' >&2
    exit 1
  fi
fi
# The oldest macOS the app runs on (decision 0074).
deployment=27.0
export MACOSX_DEPLOYMENT_TARGET=$deployment
# SwiftPM records the deployment target as the SDK version. Record the SDK the
# app is really built with, so macOS applies that SDK's behaviour.
sdk_version=$(xcrun --sdk macosx --show-sdk-version)
arch=$(uname -m)
link_platform=(-Xlinker -platform_version -Xlinker macos -Xlinker "$deployment" -Xlinker "$sdk_version")
link_sdk=("${link_platform[@]}")
swift_build=(--package-path "$package")
swift_package=("${swift_build[@]}")
scratch="$package/.build"
rust_build=()
rust_bin="$CARGO_TARGET_DIR/debug"
product=Ibis
sparkle_dir=
commit=$(git rev-parse HEAD)
version=${IBIS_RELEASE_VERSION:-$(awk '/^\[workspace\.package\]$/{found=1; next} found && /^version = / {gsub(/"/,"",$3); print $3; exit}' Cargo.toml)}

if [[ "$mode" == package || "$mode" == package-app ]]; then
  if [[ "$mode" == package-app ]]; then
    [[ $# == 4 ]] || { echo 'Expected TARGET NOTICES SPARKLE_ARCHIVE VERSION' >&2; exit 2; }
    version=$4
    set -- "$1" "$2" "$3"
  fi
  [[ $# == 2 || $# == 3 ]] || { echo 'Usage: native-macos.sh package TARGET NOTICES [SPARKLE_ARCHIVE]' >&2; exit 2; }
  target=$1 notices=$2
  case "$target" in
    aarch64-apple-darwin) arch=arm64 ;;
    x86_64-apple-darwin) arch=x86_64 ;;
    *) echo "Unknown native macOS target: $target" >&2; exit 2 ;;
  esac
  # One Mac app on both channels: the same name, identifier and settings.
  # The channel decides only the version and the update feed.
  product=Ibis
  identifier=com.ibiscite.ibis.native
  if [[ "${IBIS_RELEASE_CHANNEL:-nightly}" == stable ]]; then
    export IBIS_VERSION="$version"
  else
    export IBIS_VERSION="$version+${commit:0:7}"
  fi
  export IBIS_BUILD_COMMIT="$commit"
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
    bash scripts/sparkle.sh verify "$sparkle_dir/input.tar.xz"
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
  swift_build=("${swift_package[@]}" --configuration release --triple "$arch-apple-macosx$deployment")
  build_mark="$CARGO_TARGET_DIR/native-macos/$target/build"
  mkdir -p "$(dirname "$build_mark")"
  printf '\nIbis-Build: %s\n' "$IBIS_VERSION" > "$build_mark"
  link_sdk+=(-Xlinker -sectcreate -Xlinker __TEXT -Xlinker __ibis_build -Xlinker "$build_mark")
fi
export IBIS_NATIVE_RUST_ARCHIVE="$rust_bin/libibis_native_ffi.a"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"

if [[ "$replay_shell_replies" == false ]]; then
  # The optional arrays are empty for the repo build (including Bash 3.2).
  # The bundled licence inventory reads workspace metadata offline. A build
  # of just these two packages does not fetch all of that metadata on its own.
  cargo fetch --locked
  cargo build --locked -p ibis -p ibis-native-ffi ${rust_build[@]+"${rust_build[@]}"}
  # SwiftPM treats both files as linker flags, so it cannot see their contents
  # change. Remove only what links them, the app and the test bundle, so those
  # relink and the compiled Swift is kept.
  fingerprint=$(shasum -a 256 "$IBIS_NATIVE_RUST_ARCHIVE" ${build_mark:+"$build_mark"})
  link_stamp="$scratch/ibis-link-inputs.sha256"
  if [[ ! -f "$link_stamp" || "$(cat "$link_stamp")" != "$fingerprint" ]]; then
    if [[ -d "$scratch" ]]; then
      find "$scratch" \( -path '*/Products/*' -o -path '*-apple-macosx/*' \) \
        \( \( -name IbisNative -type f \) -o \( -name '*.xctest' -type d \) \) -prune -exec rm -rf {} +
    fi
    mkdir -p "$scratch"
    printf '%s\n' "$fingerprint" > "$link_stamp"
  fi
fi
if [[ "$mode" == test ]]; then
  if [[ "$replay_shell_replies" == false ]]; then
    unset IBIS_SHELL_REPLIES_DIR
    cargo test --locked -p ibis-native-ffi
  fi
  if [[ "$skip_shell_replies" == false && -z "${IBIS_SHELL_REPLIES_DIR:-}" ]]; then
    echo 'Capturing shell replies with the local engine.'
    cargo test --locked -p ibis --test daemon shell_replies
  fi
  hang_log="$(dirname "$app")/test-hang.txt"
  # The native CI evidence step uploads this directory even on failure.
  if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
    hang_log="$root/screenshots/native-macos-test-hang.txt"
  fi
  test_snapshot=$(mktemp -d "${TMPDIR:-/tmp}/ibis-native-tests.XXXXXXXX")
  trap 'rm -rf "$test_snapshot"' EXIT
  preferences="${CFFIXED_USER_HOME:-$HOME}/Library/Preferences"
  snapshot_preferences() {
    if [[ -d "$preferences" ]]; then
      find "$preferences" -maxdepth 1 -type f \
        \( -name '*Tests*.plist' -o -name 'com.ibiscite.*.plist' \) \
        -exec shasum -a 256 {} + | LC_ALL=C sort
    fi
  }
  snapshot_preferences > "$test_snapshot/before"
  test_status=0
  python3 scripts/native-macos-watchdog.py "$hang_log" \
      swift test --package-path "$package" --jobs 3 "${link_sdk[@]}" "$@" || test_status=$?
  snapshot_preferences > "$test_snapshot/after"
  if ! cmp -s "$test_snapshot/before" "$test_snapshot/after"; then
    echo "Native Mac tests changed preferences in the real home directory." >&2
    exit 1
  fi
  exit "$test_status"
fi

swift build "${swift_build[@]}" --product IbisNative --jobs 3 "${link_sdk[@]}"
swift build "${swift_build[@]}" --product IbisControls --jobs 3 "${link_platform[@]}"
swift build "${swift_build[@]}" --product IbisOCR --jobs 3 "${link_platform[@]}"
swift_bin=$(swift build "${swift_build[@]}" --show-bin-path "${link_sdk[@]}")
# Spotlight would register this build copy as a second app; keep it unindexed.
mkdir -p "$(dirname "$app")"
touch "$(dirname "$app")/.metadata_never_index"
# Resources are copied fresh each build, so a removed file never stays behind.
rm -rf "$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$package/Info.plist" "$app/Contents/Info.plist"
plist="$app/Contents/Info.plist"
plutil -insert CFBundleShortVersionString -string "$version" "$plist"
plutil -insert IbisBuildCommit -string "${commit:0:7}" "$plist"
# Give the signed executables fresh inodes. The previous engine can still be
# serving its review profile while a new gallery build replaces the bundle.
cp "$swift_bin/IbisNative" "$app/Contents/MacOS/IbisNative.new"
mv -f "$app/Contents/MacOS/IbisNative.new" "$app/Contents/MacOS/IbisNative"
# The daemon handshake uses the CLI binary's size and modification time.
cp -p "$rust_bin/ibis" "$app/Contents/MacOS/ibis.new"
mv -f "$app/Contents/MacOS/ibis.new" "$app/Contents/MacOS/ibis"
cp "$swift_bin/IbisOCR" "$app/Contents/MacOS/IbisMacOCR.new"
mv -f "$app/Contents/MacOS/IbisMacOCR.new" "$app/Contents/MacOS/IbisMacOCR"
cp "$root/native/macos/icon.icns" "$app/Contents/Resources/"
cp "$root/brand/exports/png/"ibis-menu-bar{,-raised,-dip-1,-dip-2}.png "$app/Contents/Resources/"
cp "$root/brand/exports/png/"ibis-menu-bar-colour{,-on-dark}{,-raised,-dip-1,-dip-2}.png "$app/Contents/Resources/"
cp "$root/brand/exports/png/"ibis-mark{,-on-dark}-512.png "$app/Contents/Resources/"
cp -R "$root/brand/exports/macos-picker" "$app/Contents/Resources/"

# What macOS shows for Ibis outside its windows (Shortcuts, Spotlight, Siri,
# the control), as a strings file per localization the app lists
# (decision 0080). The generated SystemWords.json holds every language.
system_words() {
  local resources=$1 count index localization table
  count=$(plutil -extract CFBundleLocalizations raw -o - "$package/Info.plist")
  for ((index = 0; index < count; index++)); do
    localization=$(plutil -extract "CFBundleLocalizations.$index" raw -o - "$package/Info.plist")
    mkdir -p "$resources/$localization.lproj"
    for table in Localizable AppShortcuts InfoPlist ServicesMenu; do
      plutil -extract "$localization.$table" json -o - "$package/SystemWords.json" |
        plutil -convert binary1 -o "$resources/$localization.lproj/$table.strings" -
    done
  done
}
system_words "$app/Contents/Resources"
if [[ "$mode" == package || "$mode" == package-app ]]; then
  plutil -replace CFBundleIdentifier -string "$identifier" "$plist"
  plutil -replace CFBundleName -string "$product" "$plist"
  plutil -replace CFBundleDisplayName -string "$product" "$plist"
  for service in 0 1; do
    plutil -replace "NSServices.$service.NSPortName" -string "$product" "$plist"
  done
  mkdir "$app/Contents/Resources/notices"
  for file in LICENSE NOTICE.md THIRD-PARTY-NOTICES.txt; do
    cp "$notices/$file" "$app/Contents/Resources/notices/"
  done
  if [[ -n "$sparkle_dir" ]]; then
    # Sparkle compares the release time, which rises across both channels.
    plutil -replace CFBundleVersion -string "${IBIS_BUNDLE_VERSION:-${version##*.}}" "$plist"
    rm -rf -- "$app/Contents/Frameworks"
    mkdir "$app/Contents/Frameworks"
    ditto "$sparkle_dir/Sparkle.framework" "$app/Contents/Frameworks/Sparkle.framework"
    cp "$sparkle_dir/LICENSE" "$app/Contents/Resources/notices/Sparkle-LICENSE"
    python3 scripts/native-licences.py sparkle "$app/Contents/Resources/notices" "$(bash scripts/sparkle.sh version)"
    if [[ "${IBIS_PUBLISHABLE_UPDATES:-0}" == 1 ]]; then
      /usr/libexec/PlistBuddy -c "Merge \"$package/NightlyUpdate.plist\"" "$plist"
      feed=$(plutil -extract SUFeedURL raw -o - "$plist")
      feed=${feed/arm64.xml/$arch.xml}
      # The build's own channel is the default; Settings can switch it.
      if [[ "${IBIS_RELEASE_CHANNEL:-nightly}" == stable ]]; then feed=${feed/\/nightly\//\/stable\/}; fi
      plutil -replace SUFeedURL -string "$feed" "$plist"
      notes=$(git log --first-parent -2 --format=%s "$commit" | node --input-type=module -e '
        import { readFileSync } from "node:fs";
        console.log(JSON.stringify(readFileSync(0, "utf8").trimEnd().split("\n")));
      ')
      plutil -insert IbisReleaseNotes -json "$notes" "$plist"
    fi
  fi
  codesign --force --sign "$identity" "$app/Contents/MacOS/ibis"
  codesign --force --sign "$identity" "$app/Contents/MacOS/IbisMacOCR"
fi

# Provision the same isolated renderer in local apps and exported packages.
# The provisioning tool checks the pinned archive, architecture and build.
pdfium_arch="$arch"
if [[ "$pdfium_arch" == x86_64 ]]; then pdfium_arch=x64; fi
pdfium_target="mac-$pdfium_arch"
pdfium_dir="$root/.local/pdfium"
pdfium_build=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["build"])' "$root/scripts/pdfium.json")
if [[ ! -f "$pdfium_dir/libpdfium.dylib" || ! -f "$pdfium_dir/.ibis-pdfium" || ! -f "$pdfium_dir/VERSION" ]] ||
   [[ "$(cat "$pdfium_dir/.ibis-pdfium")" != "$pdfium_target" ]] ||
   ! grep -Fxq "BUILD=$pdfium_build" "$pdfium_dir/VERSION"; then
  bash scripts/pdfium.sh "$pdfium_target"
fi
mkdir -p "$app/Contents/Frameworks"
cp "$pdfium_dir/libpdfium.dylib" "$app/Contents/Frameworks/libpdfium.dylib.new"
mv -f "$app/Contents/Frameworks/libpdfium.dylib.new" "$app/Contents/Frameworks/libpdfium.dylib"
codesign --force --sign "$identity" "$app/Contents/Frameworks/libpdfium.dylib"
python3 scripts/native-licences.py pdfium "$app/Contents/Resources/notices" "$pdfium_dir"

# SwiftPM does not run Xcode's App Intents extraction step. Compile the
# constant values of each module and put its metadata in the owning bundle.
intents="$scratch/ibis-intents"
mkdir -p "$intents"
toolchain=$(dirname "$(dirname "$(dirname "$(xcrun --find swiftc)")")")
sdk=$(xcrun --sdk macosx --show-sdk-path)
triple="$arch-apple-macosx$deployment"
protocols="$toolchain/usr/share/swift/SwiftConstantValues/AppIntents.json"
if ! plutil -extract constValueProtocols json -o "$intents/protocols.json" "$protocols" 2>/dev/null; then
  cp "$protocols" "$intents/protocols.json"
fi
xcode_version=$(xcodebuild -version | awk 'NR == 2 { print $3 }')
extract_intents() {
  local module=$1 resources=$2 source
  local sources=() compiler_flags=() metadata_flags=()
  if [[ "$module" != IbisPickerAction ]]; then
    metadata_flags=(--static-metadata-file-list "$intents/shared-metadata")
  fi
  if [[ "$module" == IbisNative && -n "$sparkle_dir" ]]; then compiler_flags=(-F "$sparkle_dir"); fi
  mkdir -p "$resources"
  find "$package/Sources/$module" -type f -name '*.swift' -print | LC_ALL=C sort > "$intents/$module.sources"
  while IFS= read -r source; do sources+=("$source"); done < "$intents/$module.sources"
  xcrun swiftc -swift-version 5 -sdk "$sdk" -target "$triple" -module-name "$module" \
    -I "$intents" -I "$package/Sources/CIbisNative" ${compiler_flags[@]+"${compiler_flags[@]}"} \
    -parse-as-library -whole-module-optimization -emit-module -emit-module-path "$intents/$module.swiftmodule" \
    -const-gather-protocols-list "$intents/protocols.json" -emit-const-values-path "$intents/$module.swiftconstvalues" \
    "${sources[@]}"
  printf '%s\n' "$intents/$module.swiftconstvalues" > "$intents/$module.constants"
  xcrun appintentsmetadataprocessor --output "$resources" \
    --toolchain-dir "$toolchain" --module-name "$module" --sdk-root "$sdk" \
    --xcode-version "$xcode_version" --platform-family macOS \
    --deployment-target "$deployment" --target-triple "$triple" \
    --source-file-list "$intents/$module.sources" --swift-const-vals-list "$intents/$module.constants" \
    ${metadata_flags[@]+"${metadata_flags[@]}"}
  test -s "$resources/Metadata.appintents/extract.actionsdata"
}

controls="$app/Contents/PlugIns/IbisControls.appex/Contents"
mkdir -p "$controls/MacOS"
cp "$swift_bin/IbisControls" "$controls/MacOS/IbisControls"
cp "$package/Controls.plist" "$controls/Info.plist"
bundle_id=$(plutil -extract CFBundleIdentifier raw -o - "$plist")
bundle_version=$(plutil -extract CFBundleVersion raw -o - "$plist")
plutil -insert CFBundleIdentifier -string "$bundle_id.controls" "$controls/Info.plist"
plutil -insert CFBundleVersion -string "$bundle_version" "$controls/Info.plist"
plutil -insert CFBundleShortVersionString -string "$version" "$controls/Info.plist"
extract_intents IbisPickerAction "$intents/shared"
printf '%s\n' "$intents/shared/Metadata.appintents/extract.actionsdata" > "$intents/shared-metadata"
extract_intents IbisNative "$app/Contents/Resources"
extract_intents IbisControls "$controls/Resources"
system_words "$controls/Resources"
node "$root/scripts/macos-system-words.mjs" "$app"
codesign --force --sign "$identity" --entitlements "$package/Controls.entitlements" "${controls%/Contents}"
codesign --force --sign "$identity" "$app"
codesign --verify --deep --strict "$app"
printf 'Built %s\n' "$app"

if [[ "$mode" == package-app ]]; then exit; fi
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
  mkdir -p "$out"
  out=$(cd "$out" && pwd)
  config=$(mktemp -d "$(dirname "$app")/review.XXXXXX")
  mkdir -p "$config/contrast-regions"
  pid='' baseline=''
  cleanup_shots() {
    if [[ -n "$pid" ]]; then
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    fi
    "$lsregister" -u "$app" 2>/dev/null || true
    if [[ -n "$baseline" ]]; then
      "$lsregister" -u "$baseline/target/native-macos/Ibis.app" 2>/dev/null || true
      git worktree remove --force "$baseline" || true
    fi
    rm -rf -- "$config"
  }
  trap 'cleanup_shots' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM

  manifest() {
    local deadline=$((SECONDS + 15)) result=0
    local scenarios=''
    if [[ "$1" == "$app" ]]; then scenarios="$review_scenarios"; fi
    IBIS_CONFIG_DIR="$config/list" IBIS_REVIEW_SCENARIOS="$scenarios" "$1/Contents/MacOS/IbisNative" --list-review-states > "$2" &
    pid=$!
    while kill -0 "$pid" 2>/dev/null; do
      if (( SECONDS >= deadline )); then
        printf 'Timed out listing review states from %s.\n' "$1" >&2
        kill -KILL "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        pid=''
        exit 1
      fi
      sleep 0.1
    done
    wait "$pid" || result=$?
    pid=''
    if (( result != 0 )) || [[ ! -s "$2" ]]; then
      printf 'The app did not list its review states from %s.\n' "$1" >&2
      exit 1
    fi
  }

  idle() { ioreg -c IOHIDSystem | awk '/HIDIdleTime/ {print int($NF / 1000000000)}'; }

  capture_shots() {
    local bundle=$1 library=$2 states=$3 destination=$4
    local state _surface fixture capture _code _name display appearance profile config_dir picture kind place
    local args=()
    mkdir -p "$destination"
    while IFS=$'\t' read -r state _surface fixture capture _code _name display; do
      for appearance in light dark; do
        # The picker takes keys without activating. Give the person time to stop typing.
        for _ in $(seq 60); do (( $(idle) >= 3 )) && break; sleep 1; done
        profile=$(mktemp -d "$config/shot.XXXXXX")
        config_dir=$profile
        # Keep OCR fixtures in English, including the mirrored layout.
        # IBIS_SHOT_LANGUAGE (such as zh-Hans or ar) shoots another language to review it.
        args=(--state "$state" --appearance "$appearance" -AppleLanguages "(${IBIS_SHOT_LANGUAGE:-en})")
        case "$fixture" in
          library) args+=(--file "$library");;
          pdf) args+=(--file "$root/fixtures/native-macos/Tidal Notebook.bib");;
          checkLibrary)
            cp "$root/fixtures/check-library.bib" "$profile/check-library.bib"
            IBIS_CONFIG_DIR="$profile" "$bundle/Contents/MacOS/ibis" settings set online_actions false >/dev/null
            args+=(--file "$profile/check-library.bib")
            ;;
          none) ;;
          missing) args+=(--file "$config/Missing.csljson");;
          unreadable) args+=(--file "$config/Unreadable.csljson");;
          blockedProfile)
            # A file in place of the profile directory makes the engine reject the read.
            touch "$profile/blocked"
            config_dir="$profile/blocked"
            ;;
          *) printf 'Unknown fixture for %s: %s\n' "$state" "$fixture" >&2; exit 1;;
        esac
        case "${display:-standard}" in
          standard) ;;
          increase-contrast) args+=(-increaseContrast YES);;
          right-to-left) args+=(-AppleTextDirection YES -NSForceRightToLeftWritingDirection YES);;
          differentiate) args+=(-differentiateWithoutColor YES);;
          reduce-transparency) args+=(-reduceTransparency YES);;
          *) printf 'Unknown display variant for %s: %s\n' "$state" "$display" >&2; exit 1;;
        esac
        picture="$destination/$appearance-$state.png"
        rm -f -- "$picture"
        local scenarios=''
        if [[ "$bundle" == "$app" ]]; then scenarios="$review_scenarios"; fi
        IBIS_CONFIG_DIR="$config_dir" IBIS_REVIEW_SCENARIOS="${scenarios:-}" "$bundle/Contents/MacOS/IbisNative" "${args[@]}" >"$profile/run.log" 2>"$profile/error.log" &
        pid=$!
        for _ in $(seq 450); do
          grep -q '^ready ' "$profile/run.log" && break
          kill -0 "$pid" 2>/dev/null || break
          sleep 0.2
        done
        read -r kind place <<< "$(awk '/^ready / {print $2, $3; exit}' "$profile/run.log")"
        if [[ "$capture" == rect && "$kind" == rect && -n "$place" ]]; then
          screencapture -o -x -R "$place" "$picture" || status=1
        elif [[ "$capture" == window && "$kind" =~ ^[0-9]+$ ]]; then
          screencapture -o -x -l "$kind" "$picture" || status=1
        else
          printf 'No %s capture for %s (%s).\n' "$capture" "$state" "$appearance" >&2
          cat "$profile/error.log" >&2
          status=1
        fi
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        pid=
        grep -E '^(columns|geometry) ' "$profile/error.log" >&2 || true
        if [[ ! -s "$picture" ]]; then
          status=1
        elif [[ "$bundle" == "$app" ]]; then
          awk '/^contrast-region / {print $2}' "$profile/run.log" > "$config/contrast-regions/${picture##*/}"
        fi
      done
    done < "$states"
  }

  gallery_shot() {
    local state=$1 appearance=$2 prefix=$3 column=$4 missing=$5 width
    local file="$prefix$appearance-$state.png" id="$column-$appearance-$state"
    printf '<figure id="%s"><figcaption><a href="#%s">%s %s</a></figcaption>\n' "$id" "$id" "$column" "$appearance"
    if [[ -s "$out/$file" ]]; then
      width=$(sips -g pixelWidth -g dpiWidth "$out/$file" |
        awk '/pixelWidth:/ { width = $2 } /dpiWidth:/ { dpi = $2 } END {
          if (width <= 0) exit 1
          printf "%.0f", (dpi > 0 ? width * 72 / dpi : width / 2)
        }')
      printf '<a href="%s"><img src="%s" width="%s" alt="%s, %s %s" loading="lazy"></a>\n' \
        "$file" "$file" "$width" "$state" "$column" "$appearance"
    else
      printf '<p>%s</p>\n' "$missing"
    fi
    printf '</figure>\n'
  }

  gallery() {
    local group name state surface _fixture _capture code _name _display missing
    cat <<'HTML'
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Ibis macOS review gallery</title>
<style>
  :root { color-scheme: light dark; font: 16px system-ui; }
  body { max-width: 112rem; margin: auto; padding: 1.5rem; }
  nav a { margin-right: 1rem; }
  section { margin-block: 2rem; }
  article { border-top: 1px solid GrayText; padding-bottom: 1rem; }
  .row { overflow-x: auto; padding: .25rem; }
  .shots { display: grid; grid-auto-flow: column; grid-auto-columns: minmax(14rem, max-content); gap: 1rem; width: max-content; }
  figure { margin: 0; min-width: 0; }
  figcaption { margin-bottom: .5rem; }
  img { display: block; max-width: 100%; height: auto; }
  :target { outline: 2px solid Highlight; outline-offset: .25rem; }
</style>
<h1>Ibis macOS review gallery</h1>
HTML
    [[ -z "$before" ]] || printf '<p>Before · <code>%s</code></p>\n' "${before:0:12}"
    printf '<nav aria-label="Surfaces">\n'
    while IFS=$'\t' read -r group name; do
      printf '<a href="#%s">%s</a>\n' "$group" "$name"
    done < "$config/surfaces"
    printf '</nav>\n'
    while IFS=$'\t' read -r group name; do
      printf '<section id="%s"><h2>%s</h2>\n' "$group" "$name"
      while IFS=$'\t' read -r state surface _fixture _capture code _name _display; do
        [[ "$surface" == "$group" ]] || continue
        printf '<article id="%s"><h3><code>%s</code> · %s</h3><div class="row"><div class="shots">\n' "$state" "$code" "$state"
        if [[ -n "$before" ]]; then
          missing='Capture failed'
          if ! awk -F '\t' -v state="$state" '$1 == state { found = 1 } END { exit !found }' "$config/before-selected"; then
            missing='New in this build'
          fi
          gallery_shot "$state" light before/ Before "$missing"
        fi
        gallery_shot "$state" light '' After 'Capture failed'
        if [[ -n "$before" ]]; then gallery_shot "$state" dark before/ Before "$missing"; fi
        gallery_shot "$state" dark '' After 'Capture failed'
        printf '</div></div></article>\n'
      done < "$config/selected"
      printf '</section>\n'
    done < "$config/surfaces"
  }

  legacy_names() {
    # Read the historical list in the baseline checkout. Current fixture and
    # capture metadata apply to the states with the same names.
    awk '
      /^[[:space:]]*states=\(/ { sub(/^[^(]*\(/, ""); in_list = 1 }
      in_list {
        done = sub(/\).*/, "")
        for (i = 1; i <= NF; i++) print $i
        if (done) exit
      }
    ' "$1"
  }

  printf '%s\n' 'This invented library is invalid CSL JSON.' > "$config/Unreadable.csljson"
  review_scenarios="$root/fixtures/review-scenarios.json"
  node -e 'const review = require(process.argv[1]); console.log(review.fixture); for (const state of review.scenarios) console.log(state.id)' \
    "$review_scenarios" > "$config/shared"
  review="$root/$(head -n 1 "$config/shared")"
  tail -n +2 "$config/shared" > "$config/shared-names"
  manifest "$app" "$config/states"
  select_states() {
    if [[ -n "$only" ]]; then
      ONLY="$only" awk -F '\t' 'BEGIN { n = split(ENVIRON["ONLY"], names, "\n"); for (i = 1; i < n; i++) wanted[names[i]] = 1 } $1 in wanted' "$1"
    elif [[ "$all_states" == true ]]; then
      cat "$1"
    else
      awk -F '\t' 'NR == FNR { ids[++n] = $1; next } { rows[$1] = $0 } END { for (i = 1; i <= n; i++) if (ids[i] in rows) print rows[ids[i]] }' \
        "$config/shared-names" "$1"
    fi
  }
  select_states "$config/states" > "$config/selected"
  if [[ -z "$only" && "$all_states" == false ]] && [[ $(wc -l < "$config/shared-names") != $(wc -l < "$config/selected") ]]; then
    printf '%s\n' 'A shared review scenario has no Mac capture state.' >&2
    exit 1
  fi
  if [[ -n "$only" ]]; then
    unknown=$(LC_ALL=C comm -23 <(printf '%s' "$only" | LC_ALL=C sort -u) <(cut -f 1 "$config/selected" | LC_ALL=C sort -u))
    [[ -z "$unknown" ]] || { printf 'Unknown review state:\n%s\n' "$unknown" >&2; exit 2; }
  fi
  awk -F '\t' 'BEGIN { OFS = FS } !seen[$2]++ { print $2, $6 }' "$config/selected" > "$config/surfaces"
  status=0
  if [[ -n "$before" ]]; then
    git worktree add --detach "$config/baseline" "$before"
    baseline="$config/baseline"
    before_app="$baseline/target/native-macos/Ibis.app"
    (cd "$baseline" && bash scripts/native-macos.sh build)
    if git -C "$baseline" grep -q -e '--list-review-states' -- native/macos/Sources/IbisNative/App/ReviewState.swift; then
      manifest "$before_app" "$config/before-states"
      select_states "$config/before-states" > "$config/before-selected"
    else
      legacy_names "$baseline/scripts/native-macos.sh" > "$config/legacy-names"
      [[ -s "$config/legacy-names" ]] || { echo 'The baseline has no review state list.' >&2; exit 1; }
      awk -F '\t' 'NR == FNR { old[$1] = 1; next } $1 in old' \
        "$config/legacy-names" "$config/selected" > "$config/before-selected"
    fi
    capture_shots "$before_app" "$baseline/native/macos/Review.csljson" "$config/before-selected" "$config/before"
    mkdir -p "$out/before"
    while IFS=$'\t' read -r state _; do
      for appearance in light dark; do
        file="$appearance-$state.png"
        rm -f -- "$out/before/$file"
        if [[ -s "$config/before/$file" ]]; then cp "$config/before/$file" "$out/before/$file"; fi
      done
    done < "$config/selected"
  fi
  capture_shots "$app" "$review" "$config/selected" "$out"
  pictures=()
  while IFS=$'\t' read -r state _; do
    for appearance in light dark; do
      picture="$out/$appearance-$state.png"
      if [[ -s "$picture" ]]; then pictures+=("$picture"); fi
    done
  done < "$config/selected"
  if [[ "$skip_contrast" == true ]]; then
    printf '%s\n' 'Contrast not checked (--skip-contrast).' >&2
  elif [[ -n "${IBIS_PSEUDO_LANGUAGE:-}" ]]; then
    # The contrast check knows the native controls it excuses by their English
    # words, which a pseudo-language rewrites. These shots are for layout.
    printf 'Contrast not checked: %s rewrites the English words it reads.\n' "$IBIS_PSEUDO_LANGUAGE" >&2
  else
    xcrun swiftc -O scripts/native-macos-contrast.swift -o "$config/contrast"
    "$config/contrast" --regions "$config/contrast-regions" ${pictures[@]+"${pictures[@]}"} || status=1
  fi
  gallery > "$config/gallery.html"
  mv -f -- "$config/gallery.html" "$out/gallery.html"
  printf 'Review gallery in %s/gallery.html\n' "$out"
  exit "$status"
fi

if [[ "$mode" == run ]]; then
  install_app
  launch=(-a "$installed")
  if [[ -n "${IBIS_CONFIG_DIR:-}" ]]; then
    launch+=(--env "IBIS_CONFIG_DIR=$IBIS_CONFIG_DIR")
  fi
  if [[ -n "${IBIS_PSEUDO_LANGUAGE:-}" ]]; then
    launch+=(--env "IBIS_PSEUDO_LANGUAGE=$IBIS_PSEUDO_LANGUAGE")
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

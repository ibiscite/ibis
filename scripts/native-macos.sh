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
      '       scripts/native-macos.sh test --skip-rust-tests|--replay-shell-replies' \
      '       scripts/dev.sh package [NOTICES [OUT]]  build the app and disk image' \
      '       scripts/native-macos.sh install  rebuild, put a test build in /Applications and open it' \
      '       scripts/native-macos.sh dev      open the picker on the review library' \
      '       scripts/native-macos.sh shots [--built] [DIR] [--all | --only STATE ...] [--before REF] [--skip-contrast]  build the review gallery' >&2
    exit 2
    ;;
esac

skip_rust_tests=false
replay_shell_replies=false
if [[ "$mode" == test ]]; then
  case "${1:-}" in
    --skip-rust-tests)
      skip_rust_tests=true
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
if [[ $mode == shots ]]; then exec bash native/macos/shots.sh "$@"; fi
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
if [[ "$mode" == package ]]; then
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
# The oldest macOS the app runs on.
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
sparkle_dir=
commit=${IBIS_BUILD_COMMIT:-$(git rev-parse HEAD)}
version=${IBIS_RELEASE_VERSION:-$(awk '/^\[workspace\.package\]$/{found=1; next} found && /^version = / {gsub(/"/,"",$3); print $3; exit}' Cargo.toml)}

if [[ "$mode" == package ]]; then
  [[ $# == 2 && -n "${IBIS_VERSION:-}" ]] || { echo 'Use scripts/dev.sh package [NOTICES [OUT]]' >&2; exit 2; }
  target=$1 notices=$2
  case "$target" in
    aarch64-apple-darwin) arch=arm64 ;;
    x86_64-apple-darwin) arch=x86_64 ;;
    *) echo "Unknown native macOS target: $target" >&2; exit 2 ;;
  esac
  rust_build=(--release --target "$target")
  rust_bin="$CARGO_TARGET_DIR/$target/release"
  bundle="$rust_bin/bundle"
  scratch="$CARGO_TARGET_DIR/native-macos/$target/swift-sparkle"
  mkdir -p "$(dirname "$scratch")"
  sparkle_dir=$(mktemp -d "$(dirname "$scratch")/sparkle-inputs.XXXXXX")
  trap 'rm -rf -- "$sparkle_dir"' EXIT
  bash scripts/sparkle.sh download "$sparkle_dir/input.tar.xz"
  tar -xJf "$sparkle_dir/input.tar.xz" -C "$sparkle_dir" ./Sparkle.framework ./LICENSE
  link_sdk+=(-Xswiftc -F -Xswiftc "$sparkle_dir" -Xlinker -F -Xlinker "$sparkle_dir"
             -Xlinker -framework -Xlinker Sparkle
             -Xlinker -rpath -Xlinker '@executable_path/../Frameworks')
  app="$bundle/macos/Ibis.app"
  swift_package+=(--scratch-path "$scratch")
  swift_build=("${swift_package[@]}" --configuration release --triple "$arch-apple-macosx$deployment")
fi
export IBIS_NATIVE_RUST_ARCHIVE="$rust_bin/libibis_native_ffi.a"
if [[ ${CI+x} ]]; then export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"; fi

if [[ "$replay_shell_replies" == false ]]; then
  # The optional arrays are empty for the repo build (including Bash 3.2).
  # The bundled licence inventory reads workspace metadata offline. A build
  # of just these two packages does not fetch all of that metadata on its own.
  if [[ $mode != package ]]; then cargo fetch --locked; fi
  bash scripts/serial.sh cargo build --locked -p ibis -p ibis-native-ffi -p ibis-gen ${rust_build[@]+"${rust_build[@]}"}
  node scripts/gen.mjs --native "$rust_bin/ibis-gen"
  # SwiftPM treats the archive as a linker flag, so it cannot see its contents
  # change. Remove only what links it, the app and the test bundle, so those
  # relink and the compiled Swift is kept.
  fingerprint=$(shasum -a 256 "$IBIS_NATIVE_RUST_ARCHIVE")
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
  export IBIS_CONFIG_DIR="${IBIS_CONFIG_DIR:-$root/.test-profile}"
  if [[ "$replay_shell_replies" == false ]]; then
    unset IBIS_SHELL_REPLIES_DIR
    # In CI, Test Mac core runs the bridge tests with the other Rust tests.
    if [[ "$skip_rust_tests" == false ]]; then
      bash scripts/serial.sh cargo test --locked -p ibis-native-ffi
    fi
  fi
  if [[ "$skip_rust_tests" == false && -z "${IBIS_SHELL_REPLIES_DIR:-}" ]]; then
    echo 'Capturing shell replies with the local engine.'
    bash scripts/serial.sh cargo test --locked -p ibis --test daemon shell_replies
  fi
  hang_log="$(dirname "$app")/test-hang.txt"
  test_snapshot=$(mktemp -d "${TMPDIR:-/tmp}/ibis-native-tests.XXXXXXXX")
  trap 'rm -rf "$test_snapshot"' EXIT
  if [[ "$replay_shell_replies" == false ]]; then
    # Keep this run's engine even if another build replaces Cargo's output.
    export IBIS_TEST_CLI="$test_snapshot/ibis"
    cp -p "$rust_bin/ibis" "$IBIS_TEST_CLI"
    # It reads PDFs with the PDFium beside it, as the installed app does.
    "${PYTHON:-python3}" scripts/pdfium.py "mac-${arch/x86_64/x64}" --output "$test_snapshot"
    codesign --force --sign - "$test_snapshot/libpdfium.dylib"
  fi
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
  bash scripts/serial.sh swift build --build-tests --package-path "$package" --jobs 3 "${link_sdk[@]}"
  # These tests open Ibis's own windows, which take the keyboard from a try that is typing into another
  # app. They wait for the lock of native_check.py, at most half an hour.
  /usr/bin/lockf -k -t 1800 "$("${PYTHON:-python3}" -c 'import tempfile; print(tempfile.gettempdir())')/ibis-try-$(id -u).lock" \
    python3 scripts/native-macos-watchdog.py "$hang_log" \
      swift test --skip-build --package-path "$package" --jobs 3 "${link_sdk[@]}" "$@" || test_status=$?
  snapshot_preferences > "$test_snapshot/after"
  if ! cmp -s "$test_snapshot/before" "$test_snapshot/after"; then
    echo "Native Mac tests changed preferences in the real home directory." >&2
    exit 1
  fi
  exit "$test_status"
fi

bash scripts/serial.sh swift build "${swift_build[@]}" --product IbisNative --jobs 3 "${link_sdk[@]}"
bash scripts/serial.sh swift build "${swift_build[@]}" --product IbisControls --jobs 3 "${link_platform[@]}"
bash scripts/serial.sh swift build "${swift_build[@]}" --product IbisOCR --jobs 3 "${link_platform[@]}"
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
# the control), as a strings file per localization the app lists.
# The generated SystemWords.json holds every language.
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
if [[ "$mode" == package ]]; then
  mkdir "$app/Contents/Resources/notices"
  for file in LICENSE NOTICE.md THIRD-PARTY-NOTICES.txt; do
    cp "$notices/$file" "$app/Contents/Resources/notices/"
  done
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
  codesign --force --sign "$identity" "$app/Contents/MacOS/ibis"
  codesign --force --sign "$identity" "$app/Contents/MacOS/IbisMacOCR"
fi

# Provision the same isolated renderer in local apps and exported packages.
# The provisioning tool checks the pinned archive, architecture and build.
pdfium_target="mac-${arch/x86_64/x64}"
"${PYTHON:-python3}" scripts/pdfium.py "$pdfium_target" --output "$app/Contents/Frameworks" \
  --notices "$app/Contents/Resources/notices"
codesign --force --sign "$identity" "$app/Contents/Frameworks/libpdfium.dylib"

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
  bash scripts/serial.sh xcrun swiftc -swift-version 5 -sdk "$sdk" -target "$triple" -module-name "$module" \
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

if [[ "$mode" == package ]]; then
  mkdir -p "$bundle/dmg"
  bash scripts/native-macos-dmg.sh "$app" "$bundle/dmg/Ibis.dmg"
  exit
fi

review="$package/Review.csljson"
source scripts/macos-install.sh
# A test build opens a test profile. Apps started by `open` get only the settings named here.
if [[ ${IBIS_OWN_LIBRARY:-} == 1 ]]; then
  launch=(--env IBIS_OWN_LIBRARY=1)
  if [[ -n "${IBIS_CONFIG_DIR:-}" ]]; then launch+=(--env "IBIS_CONFIG_DIR=$IBIS_CONFIG_DIR"); fi
else
  launch=(--env "IBIS_CONFIG_DIR=${IBIS_CONFIG_DIR:-$root/.test-profile}")
fi

if [[ "$mode" == install ]]; then
  install_app
  open "${launch[@]}" -a "$installed"
  exit
fi

if [[ "$mode" == dev ]]; then
  mode=run
  set -- --file "$review" --show
fi

if [[ "$mode" == run ]]; then
  if keeps_own_app; then
    printf 'Your own Ibis stays in %s. Running %s\n' "$installed" "$app"
    launch+=(-n -a "$app")
  else
    install_app
    launch+=(-a "$installed")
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

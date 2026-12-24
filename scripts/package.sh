#!/usr/bin/env bash
# scripts/dev.sh package [NOTICES [OUT]]. Only the release workflow publishes.
set -euo pipefail
system=$1
shift
[[ $# -le 2 ]] || { echo 'Usage: scripts/dev.sh package [NOTICES [OUT]]' >&2; exit 2; }
python=${PYTHON:-python3}
# Only the Windows signing command needs the Azure credentials.
export -n AZURE_TENANT_ID AZURE_CLIENT_ID AZURE_CLIENT_SECRET
# A release run, and any package made on GitHub, needs its stamp. Without it the
# app takes itself for a test build and refuses the person's own library.
if [[ -n ${IBIS_RELEASE_CHANNEL:-}${GITHUB_ACTIONS:-} && ! ${IBIS_BUNDLE_VERSION:-} =~ ^[0-9]{14}$ ]]; then
  echo "A release needs its 14-digit stamp in IBIS_BUNDLE_VERSION, not '${IBIS_BUNDLE_VERSION:-}'." >&2; exit 2
fi
channel=${IBIS_RELEASE_CHANNEL:-nightly}
version=${IBIS_RELEASE_VERSION:-}
if [[ -z $version ]]; then
  version=$(awk '/^version = / {gsub(/"/,"",$3); print $3; exit}' Cargo.toml)
  if [[ $channel == nightly ]]; then version="$version-nightly.$(date -u +%Y%m%d%H%M%S)"; fi
fi
commit=${IBIS_BUILD_COMMIT:-$(git rev-parse HEAD)}
export IBIS_RELEASE_CHANNEL="$channel" IBIS_RELEASE_VERSION="$version" IBIS_BUILD_COMMIT="$commit"
case "$channel" in
  nightly) export IBIS_VERSION="$version+${commit:0:7}" ;;
  stable) export IBIS_VERSION="$version" ;;
  *) echo "Unknown release channel: $channel" >&2; exit 2 ;;
esac

out=${2:-dist-local/$version}
[[ ! -e $out ]] || { echo "Choose a new output directory: $out" >&2; exit 2; }
mkdir -p target
work=$(mktemp -d target/package.XXXXXXXX)
trap 'rm -rf -- "$work"' EXIT
dist=$work/dist
cli=$work/cli
mkdir "$dist" "$cli"
cargo fetch --locked
notices=${1:-$work/notices}
if [[ $# == 0 ]]; then "$python" scripts/third-party-notices.py "$notices"; fi
cp "$notices"/{LICENSE,NOTICE.md,THIRD-PARTY-NOTICES.txt} "$cli/"

binary=ibis
sums=(sha256sum)
case "$system" in
  mac)
    target=${IBIS_MACOS_TARGET:-aarch64-apple-darwin}
    case "$target" in
      aarch64-apple-darwin) platform=macOS-Apple-silicon; renderer=mac-arm64 ;;
      x86_64-apple-darwin) platform=macOS-Intel; renderer=mac-x64 ;;
      *) echo "Unknown macOS target: $target" >&2; exit 2 ;;
    esac
    bash scripts/native-macos.sh package "$target" "$notices"
    bin=target/$target/release
    app=$bin/bundle/macos/Ibis.app
    cp "$bin/bundle/dmg/Ibis.dmg" "$dist/Ibis-$platform.dmg"
    export COPYFILE_DISABLE=1
    tar -czf "$dist/Ibis-$platform.app.tar.gz" -C "$bin/bundle/macos" Ibis.app
    sums=(shasum -a 256) ;;
  windows)
    target=x86_64-pc-windows-msvc platform=Windows renderer=win-x64 binary=ibis.exe
    cargo build --locked --release -p ibis -p ibis-native-ffi --target "$target"
    bin=${CARGO_TARGET_DIR:-target}/$target/release
    zip=$dist/Ibis-Windows-x64.zip
    packager=native/windows/package/package.py
    verify_flags=()
    if [[ -n ${IBIS_WINDOWS_SIGNING_DLIB:-} &&
          -n ${AZURE_TENANT_ID:-} && -n ${AZURE_CLIENT_ID:-} && -n ${AZURE_CLIENT_SECRET:-} &&
          -n ${IBIS_WINDOWS_SIGNING_ENDPOINT:-} && -n ${IBIS_WINDOWS_SIGNING_ACCOUNT:-} &&
          -n ${IBIS_WINDOWS_SIGNING_PROFILE:-} && -n ${IBIS_WINDOWS_PUBLISHER:-} ]]; then
      "$python" "$packager" build --stage "$bin/$binary" "$notices" "$work/staged"
      AZURE_TENANT_ID="${AZURE_TENANT_ID:-}" AZURE_CLIENT_ID="${AZURE_CLIENT_ID:-}" \
        AZURE_CLIENT_SECRET="${AZURE_CLIENT_SECRET:-}" \
        "$python" "$packager" sign "$work/staged" "$zip" "$IBIS_WINDOWS_SIGNING_DLIB" --installer "$bin/ibis-install.exe"
      verify_flags=(--signed)
    else
      echo 'Skipping Windows signing because the signing configuration is incomplete. The ZIP will be unsigned.'
      "$python" "$packager" build "$bin/$binary" "$notices" "$zip"
      "$python" scripts/installer.py "$bin/ibis-install.exe" "$zip" "$dist/Ibis-Windows-x64.exe"
    fi
    # Use the executable from the verified ZIP in the standalone CLI archive.
    bin=$work/installed
    "$python" "$packager" verify "${verify_flags[@]}" "$zip" "$bin" "$IBIS_VERSION"
    app=$bin ;;
  linux)
    target=x86_64-unknown-linux-gnu platform=Linux renderer=linux-x64
    [[ $(uname -m) == x86_64 ]] || { echo 'The Linux package requires x86_64.' >&2; exit 2; }
    bin=${CARGO_TARGET_DIR:-target}/release
    deb=$dist/Ibis-Linux-x64.deb
    cargo fetch --locked --manifest-path native/linux/Cargo.toml
    cargo build --locked --release -p ibis
    flags=() args=()
    if [[ $channel == nightly ]]; then flags=(--features nightly); args=(--nightly); fi
    cargo build --locked --release --manifest-path native/linux/Cargo.toml "${flags[@]}"
    "$python" native/linux/deb/notices.py "$PWD" "$work/gtk-notices"
    bash native/linux/deb/build.sh "${args[@]}" "$bin" "$work/gtk-notices" "$deb"
    bash native/linux/deb/check.sh "$deb" target/gtk-package-check "$IBIS_VERSION"
    # Reuse the verified inventory, including native notices and PDFium.
    dpkg-deb -x "$deb" "$work/linux"
    payload=$(dirname "$(find "$work/linux/usr/lib" -type f -name ibis-gtk -print -quit)")
    app=$payload
    cp "$work/linux/usr/share/doc/"*/{LICENSE,NOTICE.md,THIRD-PARTY-NOTICES.txt} "$payload/"
    cp brand/exports/png/ibis-app-icon-512.png "$payload/ibis.png"
    "$python" -c 'import shutil,sys; shutil.make_archive(sys.argv[1], "zip", sys.argv[2])' "$dist/Ibis-Linux-x64" "$payload"
    "$python" scripts/installer.py "$bin/ibis-install" "$dist/Ibis-Linux-x64.zip" "$dist/Ibis-Linux-x64.run"
    chmod +x "$dist/Ibis-Linux-x64.run" ;;
esac

# Only a build that refuses the person's own library holds this sentence
# (crates/ibis-os/src/paths.rs). A release must never refuse it, in any program.
refusing=$(grep -rlaF 'This is a test build of Ibis' "$app" "$bin/$binary") || [[ $? == 1 ]]
if [[ ${IBIS_BUNDLE_VERSION:-}${IBIS_PACKAGER:-} ]]; then
  [[ -z $refusing ]] || { printf 'These would refuse the person'"'"'s own library:\n%s\n' "$refusing" >&2; exit 1; }
else
  [[ -n $refusing ]] || { echo 'A local package must refuse the person'"'"'s own library.' >&2; exit 1; }
fi

# The app and standalone CLI each ship the renderer and its notices.
cp "$bin/$binary" "$cli/"
"$python" scripts/pdfium.py "$renderer" --output "$cli"
if [[ $system == mac ]]; then codesign --force --sign - "$cli/libpdfium.dylib"; fi
archive=ibis-$platform.tar.gz
(cd "$cli" && tar -czf "../dist/$archive" -- *)
if [[ $channel == stable ]]; then
  node scripts/mcpb.mjs bundle "$dist/ibis-mcp-${platform%%-*}.mcpb" "$version" "$dist/$archive"
fi
(cd "$dist" && "${sums[@]}" -- * > "SHA256SUMS-$target.txt")
mkdir -p "$(dirname "$out")"
mkdir "$out"
mv "$dist"/* "$out/"
printf 'Packaged %s in %s\n' "$IBIS_VERSION" "$out"

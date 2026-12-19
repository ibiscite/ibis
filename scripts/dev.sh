#!/usr/bin/env bash
# One command on every machine: build this system's app, start it on an
# invented library, or capture the shared review screens in light and dark.
#   scripts/dev.sh build
#   scripts/dev.sh run [LIBRARY]
#   scripts/dev.sh shots [OUT_DIR] [STATE_ID...]
#   scripts/dev.sh smoke    build, then open the picker, search and cite for real
#   scripts/dev.sh verify [BASE] [--dry-run]   run the checks that cover what changed
#   scripts/dev.sh check release              compare Ibis with Zotero Quick Copy
#   scripts/dev.sh compare [OUT] [SHOTS_ROOT]  each system's shots side by side in one page
# Screens land in OUT_DIR/{light,dark}-ID.png on Mac and
# OUT_DIR/{light,dark}/ID.png on Windows and Linux, with the same shared IDs.
# On Linux with GTK older than 4.22, the app builds and runs its checks in a
# GNOME 50 container (native/linux/Containerfile) under Docker.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# The invented library is never looked up online; IBIS_TEST_PROFILE=0 to try lookups.
# Screenshots show the real defaults, still without reaching a server.
if [[ ${1:-} == shots ]]; then export IBIS_TEST_PROFILE="${IBIS_TEST_PROFILE:-shots}"
else export IBIS_TEST_PROFILE="${IBIS_TEST_PROFILE:-1}"; fi

command=${1:-}
shift || true
if [[ $command == verify ]]; then exec "${PYTHON:-python3}" scripts/verify.py "$@"; fi
if [[ $command == check && ${1:-} == release ]]; then
  exec cargo test --locked -p ibis --test zotero_quick_copy -- --ignored
fi
if [[ $command == compare ]]; then exec "${PYTHON:-python3}" scripts/compare-shots.py "$@"; fi
library=fixtures/website/sample.bib

case "$(uname -s)" in
  Darwin) system=mac ;;
  Linux) system=linux ;;
  MINGW* | MSYS* | CYGWIN*) system=windows ;;
  *) echo "Unknown system: $(uname -s)" >&2; exit 2 ;;
esac

bundle=target/winui-picker
gtk=target/debug/ibis-gtk

# Run a command in the GNOME 50 container with the repository, the Rust
# toolchain and the proxy of the host. The app builds into its own target.
gnome() {
  docker info >/dev/null 2>&1 || { sudo -n dockerd >/tmp/dockerd.log 2>&1 & sleep 3; }
  if ! docker image inspect ibis-gnome50 >/dev/null 2>&1; then
    context=$(mktemp -d); cp native/linux/Containerfile "$context/Dockerfile"
    cp "${SSL_CERT_FILE:-/dev/null}" "$context/ca.crt" 2>/dev/null || : >"$context/ca.crt"
    docker build -q --network host --build-arg https_proxy="${HTTPS_PROXY:-}" -t ibis-gnome50 "$context"
    rm -rf "$context"
  fi
  docker run --rm --init --network host -e HTTPS_PROXY -e https_proxy="${HTTPS_PROXY:-}" -e LC_ALL=C.UTF-8 -e IBIS_TEST_PROFILE \
    -e CARGO_TARGET_DIR=/work/target/gnome50 -e CARGO_PROFILE_DEV_DEBUG=0 \
    ${IBIS_BUNDLE_VERSION:+-e IBIS_BUNDLE_VERSION} \
    ${SSL_CERT_FILE:+-e CARGO_HTTP_CAINFO=/etc/ssl/certs/ca-certificates.crt} \
    -v "${CARGO_HOME:-$HOME/.cargo}:/root/.cargo" -v "${RUSTUP_HOME:-$HOME/.rustup}:/root/.rustup" \
    -v "$PWD:/work" -w /work ibis-gnome50 "$@"
}
if [[ $system == linux ]] && ! pkg-config --atleast-version=4.22 gtk4 2>/dev/null && command -v docker >/dev/null; then
  system=gnome; gtk=target/gnome50/debug/ibis-gtk
fi
windows_app=$bundle/IbisPicker.exe

case "$system:$command" in
  mac:build) exec bash scripts/native-macos.sh build ;;
  mac:run) exec bash scripts/native-macos.sh run --file "${1:-$library}" --show ;;
  mac:shots) out=${1:-.local/shots/mac}; shift || true
    only=(); for id in "$@"; do only+=(--only "$id"); done
    exec bash scripts/native-macos.sh shots "$out" ${only[@]+"${only[@]}"} ;;
  mac:smoke) bash scripts/native-macos.sh build
    exec python3 scripts/smoke-native.py --app target/native-macos/Ibis.app --output .local/smoke/mac.json ;;

  linux:build)
    cargo build --locked -p ibis
    exec cargo build --locked --manifest-path native/linux/Cargo.toml ;;
  linux:run) exec target/debug/ibis-gtk "${1:-$library}" ;;
  linux:shots) out=${1:-.local/shots/linux}; shift || true
    exec xvfb-run -a dbus-run-session -- "${PYTHON:-python3}" native/linux/shots.py target/debug/ibis-gtk "$out" ${1:+--only "$@"} ;;
  linux:smoke) "$0" build
    exec xvfb-run -a dbus-run-session -- "${PYTHON:-python3}" native/linux/check-picker.py target/debug/ibis-gtk --first-citation ;;

  gnome:build)
    cargo build --locked -p ibis
    gnome /root/.cargo/bin/cargo build --locked --manifest-path native/linux/Cargo.toml
    exec ln -sf ../../debug/ibis target/gnome50/debug/ibis ;;
  gnome:run) echo "No display in the container: use shots or smoke." >&2; exit 2 ;;
  gnome:shots) out=${1:-.local/shots/linux}; shift || true
    gnome xvfb-run -a -s '-screen 0 1600x1000x24' dbus-run-session -- python3 native/linux/shots.py "$gtk" "$out" ${1:+--only "$@"} ;;
  gnome:smoke) "$0" build
    gnome xvfb-run -a dbus-run-session -- python3 native/linux/check-picker.py "$gtk" --first-citation ;;

  windows:build)
    cargo build --locked -p ibis -p ibis-native-ffi
    dotnet build native/windows/IbisPicker -p:Platform=x64 --output "$bundle"
    exec cp target/debug/ibis.exe target/debug/ibis_native_ffi.dll target/debug/IbisOCR.exe "$bundle" ;;
  windows:run) IBIS_CONFIG_DIR="$bundle/profile" exec "$windows_app" ;;
  windows:shots) out=${1:-.local/shots/windows}; shift || true
    exec python native/windows/qualification/shots.py "$windows_app" "$out" ${1:+--only "$@"} ;;
  windows:smoke) "$0" build
    exec python native/windows/qualification/check-picker.py "$windows_app" ;;

  *) sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2 ;;
esac

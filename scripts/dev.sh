#!/usr/bin/env bash
# One command on every machine: build this system's app, start it on an
# invented library, or capture the shared review screens in light and dark.
#   scripts/dev.sh build
#   scripts/dev.sh run [LIBRARY]
#   scripts/dev.sh shots [OUT_DIR] [STATE_ID...]
#   scripts/dev.sh smoke    build, then open the picker, search and cite for real
# Screens land in OUT_DIR/{light,dark}/ID.png with the same IDs on every
# system (fixtures/review-scenarios.json), so they compare side by side.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

command=${1:-}
shift || true
library=fixtures/website/sample.bib

case "$(uname -s)" in
  Darwin) system=mac ;;
  Linux) system=linux ;;
  MINGW* | MSYS* | CYGWIN*) system=windows ;;
  *) echo "Unknown system: $(uname -s)" >&2; exit 2 ;;
esac

bundle=target/winui-picker
windows_app=$bundle/IbisPicker.exe

case "$system:$command" in
  mac:build) exec bash scripts/native-macos.sh build ;;
  mac:run) exec bash scripts/native-macos.sh run --file "${1:-$library}" --show ;;
  mac:shots) out=${1:-.local/shots/mac}; shift || true
    only=(); for id in "$@"; do only+=(--only "$id"); done
    exec bash scripts/native-macos.sh shots "$out" "${only[@]}" ;;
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

  windows:build)
    cargo build --locked -p ibis -p ibis-native-ffi
    dotnet build native/windows/IbisPicker -p:Platform=x64 --output "$bundle"
    exec cp target/debug/ibis.exe target/debug/ibis_native_ffi.dll target/debug/IbisOCR.exe "$bundle" ;;
  windows:run) IBIS_CONFIG_DIR="$bundle/profile" exec "$windows_app" ;;
  windows:shots) out=${1:-.local/shots/windows}; shift || true
    exec python native/windows/qualification/shots.py "$windows_app" "$out" ${1:+--only "$@"} ;;
  windows:smoke) "$0" build
    exec python native/windows/qualification/check-picker.py "$windows_app" ;;

  *) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2 ;;
esac

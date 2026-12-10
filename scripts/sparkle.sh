#!/usr/bin/env bash
# Fetch or verify the Sparkle distribution used by the native Nightly.
set -euo pipefail
version=2.10.1
if [[ "${1:-}" == version ]]; then
  printf '%s\n' "$version"
  exit 0
fi
archive=${2:?Usage: sparkle.sh download|verify ARCHIVE}
case ${1:-} in
  download)
    curl --proto '=https' --proto-redir '=https' -fsSL --retry 3 -o "$archive" \
      "https://github.com/sparkle-project/Sparkle/releases/download/$version/Sparkle-$version.tar.xz"
    ;;
  verify) ;;
  *) echo 'Usage: sparkle.sh download|verify ARCHIVE' >&2; exit 2 ;;
esac
actual=$(shasum -a 256 < "$archive")
if [[ ${actual%% *} != 1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27 ]]; then
  echo "The archive is not the pinned Sparkle $version distribution." >&2
  exit 1
fi

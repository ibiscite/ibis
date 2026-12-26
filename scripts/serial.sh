#!/usr/bin/env bash
# Build when no other checkout of this repository is building. Run the tests
# afterwards, without it: a test that hangs would keep everyone waiting. A build
# gives way to the apps in use, such as a try in Word.
set -euo pipefail

if [[ $# -eq 0 ]]; then
  echo 'Usage: scripts/serial.sh COMMAND [ARG...]' >&2
  exit 2
fi

case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) PYTHON=${PYTHON:-python} ;; esac
exec "${PYTHON:-python3}" "$(dirname "${BASH_SOURCE[0]}")/build_turn.py" "$@"

#!/usr/bin/env bash
# Build when no other checkout is building. A whole test suite
# keeps the turn, for a limited time. Tests chosen by name give it up before running.
set -euo pipefail

if [[ $# -eq 0 ]]; then
  echo 'Usage: scripts/serial.sh COMMAND [ARG...]' >&2
  exit 2
fi

case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) PYTHON=${PYTHON:-python} ;; esac
exec "${PYTHON:-python3}" "$(dirname "${BASH_SOURCE[0]}")/build_turn.py" "$@"

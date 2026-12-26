#!/usr/bin/env bash
# Build when no other checkout is building. Cargo tests and nextest give up
# the turn before running, so a hung test cannot keep other builds waiting.
set -euo pipefail

if [[ $# -eq 0 ]]; then
  echo 'Usage: scripts/serial.sh COMMAND [ARG...]' >&2
  exit 2
fi

case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) PYTHON=${PYTHON:-python} ;; esac
exec "${PYTHON:-python3}" "$(dirname "${BASH_SOURCE[0]}")/build_turn.py" "$@"

#!/usr/bin/env bash
# Build when no other checkout of this repository is building. Run the tests
# afterwards, without it: a test that hangs would keep everyone waiting.
set -euo pipefail

if [[ $# -eq 0 ]]; then
  echo 'Usage: scripts/serial.sh COMMAND [ARG...]' >&2
  exit 2
fi

lock=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --path-format=absolute --git-common-dir)/ibis-build.lock
# The command does not inherit the lock, so nothing it leaves running can hold it.
exec "${PYTHON:-python3}" -c '
import fcntl
import subprocess
import sys

with open(sys.argv[1], "a") as handle:
    fcntl.flock(handle, fcntl.LOCK_EX)
    sys.exit(subprocess.run(sys.argv[2:]).returncode)
' "$lock" "$@"

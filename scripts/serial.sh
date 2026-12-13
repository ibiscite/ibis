#!/usr/bin/env bash
# Run a heavy build under the lock for the shared Cargo target directory.
set -euo pipefail

if [[ $# -eq 0 || ${CARGO_TARGET_DIR:-} != /* ]]; then
  echo 'Usage: CARGO_TARGET_DIR=/absolute/path scripts/serial.sh COMMAND [ARG...]' >&2
  exit 2
fi

exec "${PYTHON:-python3}" -c '
import fcntl
import os
import sys
from pathlib import Path

target = Path(os.environ["CARGO_TARGET_DIR"]).resolve()
target.parent.mkdir(parents=True, exist_ok=True)
# Keep the lock beside the target so cargo clean cannot unlink a held lock.
lock = target.with_name(target.name + ".lock")
with lock.open("a") as handle:
    fcntl.flock(handle, fcntl.LOCK_EX)
    os.set_inheritable(handle.fileno(), True)
    os.execvp(sys.argv[1], sys.argv[1:])
' "$@"

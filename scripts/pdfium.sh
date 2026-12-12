#!/usr/bin/env bash
# Optional target, e.g. mac-arm64. Set IBIS_PDFIUM to the printed directory.
set -euo pipefail
exec "${PYTHON:-python3}" "$(dirname "$0")/pdfium.py" "$@"

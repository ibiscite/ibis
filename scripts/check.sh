#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
if [ "${1:-}" != scripts ]; then
  cargo fmt --all --check
  cargo clippy --all-targets --locked -- -D warnings
  cargo nextest run --locked --no-fail-fast
fi
node --test scripts/*.test.mjs
for test in scripts/test_*.py scripts/*.test.py; do python3 -B "$test"; done

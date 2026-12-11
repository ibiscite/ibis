#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# Checks never look anything up on a real server.
export IBIS_ONLINE_DEFAULT="${IBIS_ONLINE_DEFAULT:-off}"

case "${1:-all}" in
  tests) exec cargo nextest run --locked --no-fail-fast ;;
  # Generated bindings match their sources; the release scripts still work.
  scripts)
    node scripts/gen.mjs --check
    node --test scripts/*.test.mjs
    for test in scripts/*.test.py; do python3 -B "$test"; done
    ;;
  all)
    cargo fmt --all --check
    cargo clippy --all-targets --locked -- -D warnings
    cargo nextest run --locked --no-fail-fast
    ;;
  *) echo 'Usage: check.sh [all|tests|scripts]' >&2; exit 2 ;;
esac

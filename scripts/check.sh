#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# Checks never look anything up on a real server.
export IBIS_TEST_PROFILE="${IBIS_TEST_PROFILE:-1}"

case "${1:-all}" in
  all|tests)
    if [[ ${1:-all} == all ]]; then
      cargo fmt --all --check
      cargo clippy --all-targets --locked -- -D warnings
    fi
    shift || true
    exec cargo nextest run --locked --no-fail-fast "$@"
    ;;
  # Generated bindings match their sources; the release scripts still work.
  scripts)
    node scripts/gen.mjs --check
    node --test scripts/*.test.mjs
    for test in scripts/*.test.py; do python3 -B "$test"; done
    ;;
  *) echo 'Usage: check.sh [all|tests [NEXTEST_ARGS...]|scripts]' >&2; exit 2 ;;
esac

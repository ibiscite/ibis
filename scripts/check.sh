#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

# Exhaustive comparison, stress and command-surface tests. Run before publishing.
release_tests='binary(=zotero_quick_copy)
  | test(=script_surface::help_and_usage_errors_have_one_envelope_at_every_visible_command)
  | test(=session_model::random_picker_sessions_keep_their_promises)
  | test(=terminal_kit::powershell_completions_find_commands_flags_and_values_in_context)
  | test(=document::office::tests::the_office_child_bounds_one_paragraph_references_and_diagnostics)'

case "${1:-all}" in
  quick-tests)
    exec cargo nextest run --locked --no-fail-fast -E "not ($release_tests)"
    ;;
  release-tests)
    exec cargo nextest run --locked --no-fail-fast -E "$release_tests"
    ;;
  all)
    cargo fmt --all --check
    cargo clippy --all-targets --locked -- -D warnings
    cargo nextest run --locked --no-fail-fast
    ;;
  # Generated bindings, schemas and docs match their sources.
  scripts) node scripts/gen.mjs --check ;;
  *) echo 'Usage: check.sh [quick-tests|release-tests|scripts]' >&2; exit 2 ;;
esac
node --test scripts/*.test.mjs
for test in scripts/test_*.py scripts/*.test.py; do python3 -B "$test"; done

#!/usr/bin/env bash
# The checks CI runs, by part, in one place: CI's jobs call these parts, and an
# Ubuntu machine can run CI's selection for a branch before it pushes.
#   bash scripts/check.sh           the parts this branch can affect, as CI plans them
#   bash scripts/check.sh all       every part
#   bash scripts/check.sh PART...   named parts
# Hosted CI covers the other systems, workflow validation, dependency policy
# and release qualification.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
python=python3
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) python=python;; esac

# The Linux web job installs PyYAML. Guarded local checks must exercise the
# same assertions before building, even when the developer uses macOS.
workflow_policy_changed() {
  local base untracked
  local paths=(.github/workflows scripts/check.sh scripts/test_workflow_policy.py)
  base=$(git merge-base origin/main HEAD 2>/dev/null) || return 0
  if ! git diff --quiet --no-renames "$base" -- "${paths[@]}"; then
    return 0
  fi
  untracked=$(git ls-files --others --exclude-standard -- "${paths[@]}") || return 0
  [ -n "$untracked" ]
}

if { [ "$#" -eq 0 ] && workflow_policy_changed; } || [ "$*" = all ]; then
  if ! "$python" -c 'import yaml' >/dev/null 2>&1; then
    echo "Workflow policy checks need PyYAML in $python. Activate a Python environment with PyYAML, then rerun." >&2
    exit 2
  fi
fi

part_identities() { node scripts/check-agent-identity.mjs; }
part_scripts() {
  node --test --test-concurrency=2 scripts/*.test.mjs
  for test in scripts/test_*.py scripts/*.test.py; do "$python" -B "$test"; done
}
part_format() { cargo fmt --all --check; }
part_brand() { "$python" brand/build.py --check; }
# Warnings fail here as they do on CI (RUSTFLAGS there), without a rebuild.
part_lint() { cargo clippy --all-targets --locked -- -D warnings; }
# cargo-nextest runs every test binary side by side; it skips doctests, so those run after.
part_test() {
  if cargo nextest --version >/dev/null 2>&1; then
    cargo nextest run --locked
    cargo test --locked --doc
  else
    echo "cargo-nextest is not installed (cargo install cargo-nextest --locked); using cargo test" >&2
    cargo test --locked
  fi
}
# Needs Pandoc: without it the comparisons would be skipped and still pass.
part_fidelity() { IBIS_REQUIRE_PANDOC=1 cargo test -p ibis --test fidelity --locked; }
part_generated() { node scripts/gen.mjs --check; }
part_csl() {
  node scripts/csl-suite.mjs
  cargo test --locked -p ibis-csl --lib conformance -- --ignored
}

gtk_available() {
  [ "$(uname -s)" = Linux ] && pkg-config --exists 'gtk4 >= 4.14' 'libadwaita-1 >= 1.4'
}
part_gtk() {
  # The picker's decoder test reads the shell replies this captures into target/shell-replies.
  cargo test --locked -p ibis --test daemon shell_replies
  CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" LC_ALL=C.UTF-8 xvfb-run -a dbus-run-session -- \
    cargo test --locked --manifest-path native/linux/Cargo.toml -- --include-ignored
}

part_macos() {
  bash scripts/native-macos.sh build
  bash scripts/native-macos.sh test
}

ALL=(identities scripts format brand lint test fidelity generated csl)
if gtk_available; then ALL+=(gtk); fi
[ "$(uname -s)" != Darwin ] || ALL+=(macos)
if [ "$#" -eq 0 ]; then
  plan=$(node scripts/ci-plan.mjs --local)
  echo "$plan"
  parts=(identities)
  parts+=(scripts)
  case "$plan" in "Full suite"*) [ "$(uname -s)" != Linux ] || parts+=(brand);; esac
  case "$plan" in *rust=true*) parts+=(format);; esac
  case "$plan" in *workspace=true*) parts+=(lint);; esac
  case "$plan" in *workspace=true*) parts+=(test);; esac
  # Linux only, as on CI, where Pandoc is installed for it.
  case "$plan" in *workspace=true*) [ "$(uname -s)" != Linux ] || parts+=(fidelity);; esac
  case "$plan" in *rust=true*) parts+=(generated);; esac
  case "$plan" in *csl=true*) parts+=(csl);; esac
  case "$plan" in *gtk=true*) if gtk_available; then parts+=(gtk); fi;; esac
  case "$plan" in *macos=true*) [ "$(uname -s)" != Darwin ] || parts+=(macos);; esac
elif [ "$*" = all ]; then
  parts=("${ALL[@]}")
else
  parts=("$@")
fi
for part in "${parts[@]}"; do
  declare -F "part_${part//-/_}" >/dev/null || { echo "Unknown part: $part (parts: ${ALL[*]})"; exit 2; }
  printf '\n== %s\n' "$part"
  "part_${part//-/_}"
done
printf '\nPassed: %s\n' "${parts[*]}"

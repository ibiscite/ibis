#!/usr/bin/env bash
# The checks CI runs, by part, in one place: CI's jobs call these parts and a
# machine runs the same ones before it pushes.
#   bash scripts/check.sh           the parts this branch can affect, as CI plans them
#   bash scripts/check.sh all       every part
#   bash scripts/check.sh PART...   named parts
# CI alone runs the picture gate (pinned Linux WebKit), the other systems,
# the desktop GUI smoke tests, actionlint, cargo deny, the release checks and the
# daily qualification; the ci:full label has no effect here.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
source scripts/ci-checked-head.sh
checked_key=''
if [ "$#" -eq 0 ] && checked_file=$(checked_gate_file); then
  rm -f -- "$checked_file"
  if working_tree_clean; then checked_key=$(checked_gate_key) || checked_key=''; fi
fi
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
part_desktop_deps() {
  command -v pnpm >/dev/null || { echo 'Install Node and pnpm as described in docs/development.md.' >&2; return 2; }
  pnpm -C apps/desktop install --frozen-lockfile
}
part_web() { (cd apps/desktop && pnpm typecheck && pnpm lint && pnpm test); }
part_interface() {
  [ -f apps/desktop/node_modules/vite/package.json ] ||
    { echo 'Run bash scripts/check.sh desktop-deps before building the interface.' >&2; return 2; }
  (cd apps/desktop && pnpm exec vite build && node ../../scripts/picker-budget.mjs dist)
}
part_format() { cargo fmt --all --check; }
part_brand() { "$python" brand/build.py --check; }
# Warnings fail here as they do on CI (RUSTFLAGS there), without a rebuild.
part_lint() { cargo clippy --all-targets --locked -- -D warnings; }
part_lint_app() { cargo clippy -p ibis-desktop -p ibis-desktop-macros --all-targets --locked -- -D warnings; }
part_test() { cargo test --locked; }
part_test_app() {
  cargo test -p ibis-desktop -p ibis-desktop-macros --locked
  # Embed the built interface; a plain debug build uses localhost:5173.
  cargo build -p ibis-desktop --locked --features tauri/custom-protocol
}
# Needs Pandoc: without it the comparisons would be skipped and still pass.
part_fidelity() { IBIS_REQUIRE_PANDOC=1 cargo test -p ibis --test fidelity --locked; }
part_generated() { node scripts/gen.mjs --check; }
part_generated_headless() { node scripts/gen.mjs --check --headless; }
part_csl() {
  node scripts/csl-suite.mjs
  cargo test --locked -p ibis-csl --lib conformance -- --ignored
}

gtk_available() {
  [ "$(uname -s)" = Linux ] && pkg-config --exists 'gtk4 >= 4.14' 'libadwaita-1 >= 1.4'
}
part_gtk() {
  CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" LC_ALL=C.UTF-8 xvfb-run -a dbus-run-session -- \
    cargo test --locked --manifest-path native/linux/Cargo.toml -- --include-ignored
}

part_macos() {
  bash scripts/native-macos.sh build
  bash scripts/native-macos.sh test
}

ALL=(identities desktop-deps scripts web interface format brand lint lint-app test test-app fidelity generated csl)
if gtk_available; then ALL+=(gtk); fi
[ "$(uname -s)" != Darwin ] || ALL+=(macos)
if [ "$#" -eq 0 ]; then
  plan=$(node scripts/ci-plan.mjs --local)
  echo "$plan"
  parts=(identities)
  case "$plan" in *desktop=true*) parts+=(desktop-deps);; esac
  parts+=(scripts)
  case "$plan" in *desktop=true*) parts+=(web interface);; esac
  case "$plan" in *rust=true*) parts+=(format);; esac
  case "$plan" in *desktop=true*) [ "$(uname -s)" != Linux ] || parts+=(brand);; esac
  case "$plan" in *workspace=true*) parts+=(lint);; esac
  case "$plan" in *desktop=true*) parts+=(lint-app);; esac
  case "$plan" in *workspace=true*) parts+=(test);; esac
  case "$plan" in *desktop=true*) parts+=(test-app);; esac
  # Linux only, as on CI, where Pandoc is installed for it.
  case "$plan" in *workspace=true*) [ "$(uname -s)" != Linux ] || parts+=(fidelity);; esac
  case "$plan" in
    *desktop=true*) parts+=(generated);;
    *rust=true*) parts+=(generated-headless);;
  esac
  case "$plan" in *csl=true*) parts+=(csl);; esac
  case "$plan" in *gtk=true*) if gtk_available; then parts+=(gtk); fi;; esac
  case "$plan" in *macos=true*) [ "$(uname -s)" != Darwin ] || parts+=(macos);; esac
  case "$plan" in *pictures=true*) echo "The picture gate runs on CI; render locally with: pnpm -C apps/desktop canvas";; esac
elif [ "$*" = all ]; then
  parts=("${ALL[@]}")
else
  parts=("$@")
fi
for part in "${parts[@]}"; do
  declare -F "part_${part//-/_}" >/dev/null || { echo "Unknown part: $part (parts: ${ALL[*]} generated-headless)"; exit 2; }
  printf '\n== %s\n' "$part"
  "part_${part//-/_}"
done
if [ -n "$checked_key" ] && working_tree_clean && [ "$(checked_gate_key)" = "$checked_key" ]; then
  if ! printf '%s\n' "$checked_key" > "$checked_file"; then
    echo 'The checks passed. The worktree could not save the checked head.' >&2
  fi
fi
printf '\nPassed: %s\n' "${parts[*]}"

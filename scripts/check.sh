#!/usr/bin/env bash
# The checks CI runs, by part, in one place: CI's jobs call these parts and a
# machine runs the same ones before it pushes.
#   bash scripts/check.sh           the parts this branch can affect, as CI plans them
#   bash scripts/check.sh all       every part
#   bash scripts/check.sh PART...   named parts
# With git config ibis.checkLinux HOST or ibis.checkWindows HOST on a machine,
# the first form sends a clean commit's parts to those machines in parallel
# (scripts/check-remote.sh) and keeps only this system's own parts here.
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

require_yaml() {
  if ! "$python" -c 'import yaml' >/dev/null 2>&1; then
    echo "Workflow policy checks need PyYAML in $python. Activate a Python environment with PyYAML, then rerun." >&2
    exit 2
  fi
}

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
# What a part needs from the machine beyond the setup in docs/development.md;
# empty when it can run here. Other machines ask before they run a part.
part_missing() {
  case "$1" in
    gtk) gtk_available || echo 'GTK 4.14 and libadwaita 1.4 on Linux';;
    fidelity) command -v pandoc >/dev/null || echo 'Pandoc';;
    brand) { command -v rsvg-convert >/dev/null && fc-list 2>/dev/null | grep -q 'Inter'; } ||
      echo "librsvg's rsvg-convert and the Inter font";;
    macos) [ "$(uname -s)" = Darwin ] || echo 'macOS';;
  esac
}
part_gtk() {
  CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" LC_ALL=C.UTF-8 xvfb-run -a dbus-run-session -- \
    cargo test --locked --manifest-path native/linux/Cargo.toml -- --include-ignored
}

part_macos() {
  bash scripts/native-macos.sh build
  bash scripts/native-macos.sh test
}

system_name() {
  case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) echo Windows;; *) uname -s;; esac
}

# The parts CI's plan selects for a system, in the order they run.
plan_parts() {
  local system=$1 plan=$2 parts=(identities)
  case "$plan" in *desktop=true*) parts+=(desktop-deps);; esac
  parts+=(scripts)
  case "$plan" in *desktop=true*) parts+=(web interface);; esac
  case "$plan" in *rust=true*) parts+=(format);; esac
  case "$plan" in *rust=true*) [ "$system" != Linux ] || parts+=(brand);; esac
  case "$plan" in *workspace=true*) parts+=(lint);; esac
  case "$plan" in *desktop=true*) parts+=(lint-app);; esac
  case "$plan" in *workspace=true*) parts+=(test);; esac
  case "$plan" in *desktop=true*) parts+=(test-app);; esac
  # Linux only, as on CI, where Pandoc is installed for it.
  case "$plan" in *workspace=true*) [ "$system" != Linux ] || parts+=(fidelity);; esac
  case "$plan" in
    *desktop=true*) parts+=(generated);;
    *rust=true*) parts+=(generated-headless);;
  esac
  case "$plan" in *csl=true*) parts+=(csl);; esac
  case "$plan" in *gtk=true*) [ "$system" != Linux ] || parts+=(gtk);; esac
  case "$plan" in *macos=true*) [ "$system" != Darwin ] || parts+=(macos);; esac
  echo "${parts[*]}"
}

# Runs the plan on this machine and the configured ones together. Each run
# records the parts that pass, so a rerun at the same commit skips them.
check_elsewhere() {
  local sha base system plan part name status=0 linux=() here=() windows=() fallback=() names=() pids=()
  local temporary; temporary=$(mktemp -d)
  # shellcheck disable=SC2064
  trap "rm -rf -- '$temporary'" EXIT
  sha=$(git rev-parse HEAD)
  base=$(git merge-base origin/main HEAD)
  system=$(system_name)
  plan=$(node scripts/ci-plan.mjs --local)
  echo "$plan"
  case "$plan" in *pictures=true*) echo "The picture gate runs on CI; render locally with: pnpm -C apps/desktop canvas";; esac
  read -ra here <<< "$(plan_parts "$system" "$plan")"
  if [ -n "$linux_host" ] && [ "$system" != Linux ]; then
    read -ra linux <<< "$(plan_parts Linux "$plan")"
    # This system keeps its own build and lint; Linux runs everything else.
    local own=()
    for part in "${here[@]}"; do case "$part" in macos|lint) own+=("$part");; esac; done
    here=(${own[@]+"${own[@]}"})
  fi
  if [ -n "$windows_host" ] && [ "$system" != Windows ]; then
    for part in ${here[@]+"${here[@]}"} ${linux[@]+"${linux[@]}"}; do [ "$part" != lint ] || { windows=(lint); break; }; done
  fi
  launch() {
    local label=$1; shift
    names+=("$label")
    (
      set +e
      bash scripts/check-remote.sh "$@" 2>&1 | while IFS= read -r line; do printf '[%s] %s\n' "$label" "$line"; done |
        tee "$temporary/$label.out"
      echo "${PIPESTATUS[0]}" > "$temporary/$label"
    ) &
    pids+=($!)
  }
  [ "${#linux[@]}" -eq 0 ] || launch "$linux_host" Linux "$linux_host" "$sha" "$base" "${linux[@]}"
  [ "${#windows[@]}" -eq 0 ] || launch "$windows_host" Windows "$windows_host" "$sha" "$base" "${windows[@]}"
  [ "${#here[@]}" -eq 0 ] || launch here "$system" local "$sha" "$base" "${here[@]}"
  wait "${pids[@]}" || true
  for name in "${names[@]}"; do
    case "$(cat "$temporary/$name" 2>/dev/null || echo 1)" in
      0) ;;
      3) if [ "$name" = "$linux_host" ]; then
           # Parts only Linux can run wait for the next run that reaches it.
           for part in ${linux[@]+"${linux[@]}"}; do
             case "$part" in gtk|fidelity|brand) echo "Not checked: $part ($linux_host was not reached)";; *) fallback+=("$part");; esac
           done
         else
           echo "Not checked: ${windows[*]} on Windows ($windows_host was not reached)"
         fi;;
      *) status=1;;
    esac
  done
  if [ "$status" = 0 ] && [ "${#fallback[@]}" -gt 0 ]; then
    echo "Running Linux's parts here instead: ${fallback[*]}"
    bash scripts/check-remote.sh "$system" local "$sha" "$base" "${fallback[@]}" || status=1
  fi
  # Parts a machine could not run are listed again where they cannot be missed.
  cat "$temporary"/*.out 2>/dev/null | grep -E '^\[[^]]*\] (Not checked|.* cannot run the checks)' || true
  return "$status"
}

ALL=(identities desktop-deps scripts web interface format brand lint lint-app test test-app fidelity generated csl)
if gtk_available; then ALL+=(gtk); fi
[ "$(uname -s)" != Darwin ] || ALL+=(macos)
if [ "${1-}" = --missing ]; then part_missing "${2-}"; exit 0; fi
linux_host='' windows_host=''
if [ "$#" -eq 0 ]; then
  linux_host=$(git config --get ibis.checkLinux || true)
  windows_host=$(git config --get ibis.checkWindows || true)
fi
if [ -n "$linux_host$windows_host" ]; then
  if working_tree_clean; then
    check_elsewhere
    if [ -n "$checked_key" ] && working_tree_clean && [ "$(checked_gate_key)" = "$checked_key" ]; then
      printf '%s\n' "$checked_key" > "$checked_file" || echo 'The checks passed. The worktree could not save the checked head.' >&2
    fi
    printf '\nPassed on every reachable machine.\n'
    exit 0
  fi
  echo 'Uncommitted changes stay on this machine, so the checks run here.'
fi
if { [ "$#" -eq 0 ] && workflow_policy_changed; } || [ "$*" = all ]; then require_yaml; fi
if [ "$#" -eq 0 ]; then
  plan=$(node scripts/ci-plan.mjs --local)
  echo "$plan"
  parts=()
  for part in $(plan_parts "$(system_name)" "$plan"); do
    [ "$part" != gtk ] || gtk_available || continue
    parts+=("$part")
  done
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

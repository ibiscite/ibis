#!/usr/bin/env bash
# Preview's "Install, start and remove" step (preview.yml), from the repository
# root: install each package in dist/ the way a user would, start the installed
# app and remove it again, so a broken installer or a package that will not
# start is never published. The app's name is read from what the package
# installs, never assumed. A failed command and the end of its output become an
# annotation, so the cause shows on the run summary.
# RUNNER_OS, RUNNER_TEMP; IDENTIFIER: the app identity the build chose;
# ARTIFACT_REVISION (optional): the commit the packages' attestations name, which
# the journey's evidence records instead of this checkout's.
set -Eeo pipefail
trap 'echo "::error::Failed at line $LINENO: $BASH_COMMAND"' ERR
show() {
  local out="$RUNNER_TEMP/show.log" rc=0
  "$@" > "$out" 2>&1 || rc=$?
  cat "$out"
  if [ "$rc" -ne 0 ]; then
    echo "::error::exit $rc from $*%0A$(tail -n 40 "$out" | tr -d '\r' | sed 's/%/%25/g' | awk '{printf "%s%%0A", $0}')"
  fi
  return "$rc"
}
stays_up=scripts/stays-up.py
# The journey needs an account with no Ibis settings, and starting the app
# writes them, so it runs before the startup check.

journey() {
  [ "${IBIS_INSTALLED_JOURNEY:-0}" = 1 ] || return 0
  local revision=()
  if [ -n "${ARTIFACT_REVISION:-}" ]; then revision=(--artifact-revision "$ARTIFACT_REVISION"); fi
  bash scripts/ci-native-journey.sh python3 scripts/smoke-native.py --journey --app "$1" --output "screenshots/journey-$RUNNER_OS" --identifier "$2" "${revision[@]}"
}

macos_budget() (
  [ "${IBIS_NIGHTLY_BUDGET:-0}" = 1 ] || return 0
  local workspace report digest
  report='Unavailable (could not create the private measurement workspace or hash the disk image).'
  if workspace=$(mktemp -d /private/tmp/ibis-budget.XXXXXX); then
    trap 'rm -rf -- "$workspace"' EXIT
    if digest=$(shasum -a 256 dist/Ibis-macOS-Apple-silicon.dmg | cut -d' ' -f1); then
      report='Unavailable (could not build the macOS measurement helpers).'
      if swiftc -O -module-cache-path "$workspace/modules" scripts/macos-nightly-budget.swift -o "$workspace/measure" &&
         swiftc -O -module-cache-path "$workspace/modules" scripts/macos-journey.swift -o "$workspace/driver"; then
        if ! report=$("$workspace/measure" "$installed" "$workspace" "$workspace/driver" "$digest") || [ -z "$report" ]; then
          report='Unavailable (the macOS measurement helper did not produce a sample).'
        fi
      fi
    fi
  fi
  printf '### Installed macOS nightly budget (report only)\n\n%s\n' "$report" | tee -a "$GITHUB_STEP_SUMMARY"
  printf 'macos-budget=%s\n' "$report" >> "$GITHUB_OUTPUT"
)

macos() {
  mount="$RUNNER_TEMP/ibis-dmg"
  apps="$RUNNER_TEMP/Applications"
  mkdir -p "$apps"
  hdiutil attach -nobrowse -readonly -mountpoint "$mount" dist/Ibis-macOS-Apple-silicon.dmg
  bundle=$(find "$mount" -maxdepth 1 -name '*.app' | head -n 1)
  test -n "$bundle" || { echo "::error::The disk image holds no app"; exit 1; }
  installed="$apps/$(basename "$bundle")"
  ditto "$bundle" "$installed"
  # A system scan can still hold the read-only image after the copy.
  hdiutil detach "$mount" || hdiutil detach -force "$mount"
  codesign --verify --deep --strict "$installed"
  local plist="$installed/Contents/Info.plist" executable
  executable=$(plutil -extract CFBundleExecutable raw -o - "$plist")
  app="$installed/Contents/MacOS/$executable"
  test -f "$app"
  test -x "$app"
  echo "installed at $app"
  local bundle_identifier
  bundle_identifier=$(plutil -extract CFBundleIdentifier raw -o - "$plist" 2>/dev/null) || bundle_identifier=
  if [ "$bundle_identifier" != "$IDENTIFIER" ] || [ "$executable" != IbisNative ]; then
      echo "::error::Wrong native Mac bundle identifier or executable."
      rm -rf "$installed"
      return 1
  fi
  echo "native Mac journey uses $bundle_identifier"
  export IBIS_CONFIG_DIR="${IBIS_CONFIG_DIR:-$RUNNER_TEMP/ibis-native-profile}"
  local bundled="$installed/Contents/MacOS/ibis"
  "$bundled" search garcia --file fixtures/bibtex/fidelity.bib
  "$bundled" cite accents2021 --file fixtures/bibtex/fidelity.bib --style apa
  # On a hosted runner nobody can answer the paste permission prompt, so
  # grant it to the staged bundle the way a person would, and nowhere else.
  if [ "${IBIS_INSTALLED_JOURNEY:-0}" = 1 ] && [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ]; then
    bash scripts/macos-grant-paste.sh "$installed"
  fi
  local qualification=0
  journey "$installed" "$bundle_identifier" || qualification=$?
  if [ "$qualification" = 0 ]; then show python3 "$stays_up" "$app" || qualification=$?; fi
  macos_budget || echo '::warning::Could not record the report-only macOS budget.'
  rm -rf "$installed"
  return "$qualification"
}

macos

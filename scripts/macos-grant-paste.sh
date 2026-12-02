#!/usr/bin/env bash
# Hosted macOS runners only (install-and-start.sh): allow a staged Ibis bundle to
# paste, as a person does under Privacy & Security > Accessibility. Nobody can
# answer that prompt on a runner, and LaunchServices makes the bundle its own
# permission owner, so the runner's own grants do not reach it. The grant is
# bound to the bundle's designated code requirement, so only that signed app
# gets it. Prints the permission stores' layout and what they now hold.
#   bash scripts/macos-grant-paste.sh "/path/Ibis Nightly.app"
set -euo pipefail
bundle=${1:?usage: macos-grant-paste.sh APP}
[ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] || { echo '::error::Only a hosted runner may change its permission store.'; exit 1; }
identifier=$(plutil -extract CFBundleIdentifier raw -o - "$bundle/Contents/Info.plist")
[[ "$identifier" =~ ^[A-Za-z0-9.-]+$ ]] || { echo '::error::Unexpected bundle identifier.'; exit 1; }
requirement=$(codesign -d -r- "$bundle" 2>&1 | sed -n 's/^designated => //p')
[ -n "$requirement" ] || { echo '::error::The staged bundle has no designated requirement.'; exit 1; }
blob=$(mktemp)
trap 'rm -f -- "$blob"' EXIT
csreq -r- -b "$blob" <<< "$requirement"
csreq=$(xxd -p "$blob" | tr -d '\n')
now=$(date +%s)
user_store="$HOME/Library/Application Support/com.apple.TCC/TCC.db"
system_store="/Library/Application Support/com.apple.TCC/TCC.db"
granted=0
for store in "$system_store" "$user_store"; do
  echo "::group::$store"
  sudo sqlite3 "$store" '.schema access' || true
  sudo sqlite3 "$store" "SELECT service, client, client_type, auth_value, auth_reason, auth_version, csreq IS NOT NULL FROM access WHERE service IN ('kTCCServiceAccessibility', 'kTCCServicePostEvent');" || true
  for service in kTCCServiceAccessibility kTCCServicePostEvent; do
    sudo sqlite3 "$store" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, csreq, flags, last_modified) VALUES ('$service', '$identifier', 0, 2, 4, 1, X'$csreq', 0, $now);"
  done
  rows=$(sudo sqlite3 "$store" "SELECT count(*) FROM access WHERE client = '$identifier' AND auth_value = 2 AND service IN ('kTCCServiceAccessibility', 'kTCCServicePostEvent');")
  echo "$identifier: $rows grants"
  granted=$((granted + rows))
  echo "::endgroup::"
done
[ "$granted" -ge 2 ] || { echo "::error::The permission store did not keep the paste grant for $identifier."; exit 1; }
# The permission daemons reread their stores when launchd starts them again.
sudo killall tccd 2> /dev/null || true
echo "Granted paste permission to $identifier."

#!/usr/bin/env bash
# Hosted macOS runners only (install-and-start.sh): allow a staged Ibis bundle to
# paste, as a person does under Privacy & Security > Accessibility. Nobody can
# answer that prompt on a runner, and LaunchServices makes the bundle its own
# permission owner, so the runner's own grants do not reach it. Bind the grant
# to the signed bundle's designated requirement, or to the exact ad-hoc build.
#   bash scripts/macos-grant-paste.sh "/path/Ibis Nightly.app"
set -euo pipefail
bundle=${1:?usage: macos-grant-paste.sh APP}
[ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] || { echo '::error::Only a hosted runner may change its permission store.'; exit 1; }
identifier=$(plutil -extract CFBundleIdentifier raw -o - "$bundle/Contents/Info.plist")
[[ "$identifier" =~ ^[A-Za-z0-9.-]+$ ]] || { echo '::error::Unexpected bundle identifier.'; exit 1; }
signature=$(codesign -d -r- --verbose=4 "$bundle" 2>&1) || { echo "$signature" >&2; exit 1; }
if grep -Fxq 'Signature=adhoc' <<< "$signature"; then
  cdhash=$(sed -n 's/^CDHash=//p' <<< "$signature")
  [[ "$cdhash" =~ ^[0-9a-f]{40}$ ]] || { echo '::error::Expected one code directory hash for the ad-hoc bundle.'; exit 1; }
  requirement="identifier \"$identifier\" and cdhash H\"$cdhash\""
else
  requirement=$(sed -n 's/^designated => //p' <<< "$signature")
  [ -n "$requirement" ] || { echo '::error::The staged bundle has no designated requirement.'; exit 1; }
fi
blob=$(mktemp)
trap 'rm -f -- "$blob"' EXIT
csreq -r- -b "$blob" <<< "$requirement"
codesign --verify --strict -R "$blob" "$bundle"
csreq=$(xxd -p "$blob" | tr -d '\n')
now=$(date +%s)
user_store="$HOME/Library/Application Support/com.apple.TCC/TCC.db"
system_store="/Library/Application Support/com.apple.TCC/TCC.db"
# Accessibility and PostEvent live in the system store; some images have no
# user store at all, so it is written only when present.
stores=("$system_store")
if sudo test -f "$user_store"; then stores+=("$user_store"); fi
granted=0
for store in "${stores[@]}"; do
  for service in kTCCServiceAccessibility kTCCServicePostEvent; do
    sudo sqlite3 "$store" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, csreq, flags, last_modified) VALUES ('$service', '$identifier', 0, 2, 4, 1, X'$csreq', 0, $now);"
  done
  rows=$(sudo sqlite3 "$store" "SELECT count(*) FROM access WHERE client = '$identifier' AND auth_value = 2 AND service IN ('kTCCServiceAccessibility', 'kTCCServicePostEvent');")
  granted=$((granted + rows))
done
[ "$granted" -ge "$((2 * ${#stores[@]}))" ] || { echo "::error::The permission store did not keep the paste grant for $identifier."; exit 1; }
# The permission daemons reread their stores when launchd starts them again.
sudo killall tccd 2> /dev/null || true
echo "Granted paste permission to $identifier."

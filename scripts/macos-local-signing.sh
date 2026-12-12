#!/usr/bin/env bash
# Give this Mac's local builds their own pinned signing identity, so macOS keeps
# the Accessibility grant across rebuilds. Local only: no GitHub, no trust change.
set -euo pipefail
set +x
umask 077
dir="$HOME/Library/Application Support/IbisDev"
keychain="$HOME/Library/Keychains/ibis-dev.keychain-db"
if [[ -e "$dir/sign-identity" || -e "$keychain" ]]; then
  printf '%s\n' "A local signing identity is already set up in $dir." >&2
  exit 2
fi
mkdir -p -m 700 "$dir"
rm -rf -- "$dir/identity"
bash "$(dirname "$0")/macos-signing-setup.sh" "$dir/identity" >/dev/null
/usr/bin/openssl rand -hex 24 > "$dir/keychain-password.txt"
password=$(<"$dir/keychain-password.txt")
security create-keychain -p "$password" "$keychain"
security set-keychain-settings "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$dir/identity/ibis-macos-signing.p12" -k "$keychain" \
  -P "$(<"$dir/identity/password.txt")" -T /usr/bin/codesign >/dev/null
security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
# list-keychains -s replaces the list, so pass every existing entry first.
keychains=()
while IFS= read -r path; do
  path=${path#*\"}
  keychains+=("${path%\"*}")
done < <(security list-keychains -d user)
security list-keychains -d user -s ${keychains[@]+"${keychains[@]}"} "$keychain"
cp "$dir/identity/leaf.txt" "$dir/sign-identity"
printf '%s\n' 'Local builds now sign with this Mac'\''s own identity.'

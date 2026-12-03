#!/usr/bin/env bash
# Preview's "Sign the update packages" step (preview.yml), from the repository
# root: sign the numbered release's update packages in dist/ after verification
# and write feed/latest.json. TAG names the release (v1.2.3).
# TAURI_SIGNING_PRIVATE_KEY(_PASSWORD) and REPO come from the workflow.
set -euo pipefail
if [ "${1:-}" != release ]; then echo "usage: $0 release" >&2; exit 2; fi
# The feed version must match the app version to avoid offering the same update again.
workspace=$(node scripts/update-feed.mjs release)
if [ "${TAG#v}" != "$workspace" ]; then
  echo "::error::$TAG does not match the workspace version $workspace."
  exit 1
fi
version="${TAG#v}"
url="https://github.com/$REPO/releases/download/$TAG"
notes="Ibis $version. Release notes: https://github.com/$REPO/releases/tag/$TAG"
packages=$(node scripts/update-feed.mjs update-packages)
while IFS= read -r file; do
  apps/desktop/node_modules/.bin/tauri signer sign --app-version "$version" "dist/$file" > /dev/null
done <<< "$packages"
mkdir -p feed
mv dist/*.sig feed/
node scripts/update-feed.mjs manifest feed "$url" "$version" "$notes"
cat feed/latest.json
rm feed/*.sig

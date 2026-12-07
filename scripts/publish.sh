#!/usr/bin/env bash
set -euo pipefail
export GH_REPO="$GITHUB_REPOSITORY"

if [ "$TAG" != nightly ]; then
  gh release create "$TAG" dist/* --target "$GITHUB_SHA" --generate-notes --latest
  exit
fi

# Keep the existing mutable release and its assets for platforms not selected.
test "$(gh release view nightly --json isPrerelease --jq .isPrerelease)" = true
ref="repos/$GH_REPO/git/ref/tags/nightly"
previous=$(gh api "$ref" --jq .object.sha)
status=$(gh api "repos/$GH_REPO/compare/$previous...$GITHUB_SHA" --jq .status)
case "$status" in ahead|identical) ;; *) echo "The Nightly already points to a newer or different history."; exit 1;; esac
gh api --method POST "repos/$GH_REPO/releases/generate-notes" \
  -f tag_name=nightly -f target_commitish="$GITHUB_SHA" --jq .body > release-notes
printf 'Ibis Nightly %s from `%s`.\n\n' "$VERSION" "$GITHUB_SHA" > notes
cat release-notes >> notes

gh release upload nightly dist/* --clobber
if [ -d feed ]; then
  names=$(gh release view nightly --json assets --jq '.assets[].name')
  for archive in feed/*.app.tar.gz; do
    if ! grep -Fxq "${archive##*/}" <<< "$names"; then gh release upload nightly "$archive"; fi
  done
  # An appcast goes live only after its immutable archive has been uploaded.
  gh release upload nightly feed/appcast-arm64.xml --clobber
fi
gh api --method PATCH "repos/$GH_REPO/git/refs/tags/nightly" -f sha="$GITHUB_SHA" > /dev/null
gh release edit nightly --title "Ibis Nightly" --notes-file notes --prerelease --latest=false

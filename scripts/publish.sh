#!/usr/bin/env bash
set -euo pipefail
export GH_REPO="$GITHUB_REPOSITORY"

if [ "$CHANNEL" != nightly ]; then
  gh release create "$TAG" dist/* --target "$GITHUB_SHA" --generate-notes --latest
else
  # Releases are immutable, so a Nightly cannot replace its files in place.
  # Each run publishes a new prerelease, moves the feed to it, then deletes the
  # Nightly it replaced: the releases page always shows one Nightly.
  previous=$(gh release list --limit 100 --json tagName \
    --jq '[.[].tagName | select(test("^nightly-[0-9]{14}$"))] | sort | last // empty')
  notes=(--generate-notes --notes "Ibis Nightly $VERSION from \`$GITHUB_SHA\`.")
  if [ -n "$previous" ]; then notes+=(--notes-start-tag "$previous"); fi
  files=(dist/*)
  if [ -d feed ]; then files+=(feed/*); fi
  # A rerun after a failed feed update finds its release already published.
  if ! gh release view "$TAG" > /dev/null 2>&1; then
    gh release create "$TAG" "${files[@]}" --target "$GITHUB_SHA" --prerelease --latest=false \
      --title "Ibis Nightly $VERSION" "${notes[@]}"
  fi
fi
# The updates branch holds each channel's current feeds: the Mac's Sparkle
# appcast, which ibiscite.org redirects to, and one small JSON feed per Windows
# and Linux package, which those apps read from GitHub. A feed goes live after
# its release, and only a newer build moves it.
branch=updates
# gh prints the error body on stdout, so a missing branch or feed means empty.
head=$(gh api "repos/$GH_REPO/git/ref/heads/$branch" --jq .object.sha 2>/dev/null) || head=""
live() {
  if [ -z "$head" ]; then return 0; fi
  local content
  content=$(gh api "repos/$GH_REPO/contents/$1?ref=$head" --jq .content 2>/dev/null) || return 0
  base64 -d <<< "$content" 2>/dev/null || true
}
entries=()
add() {
  local path=$1 file=$2 build=$3 current
  current=$(live "$path" | sed -n 's|.*<sparkle:version>\([0-9]*\)</sparkle:version>.*|\1|p; s|.*"build": *\([0-9]*\).*|\1|p' | head -n 1)
  if [ -n "$current" ] && [ "$current" -ge "$build" ]; then
    echo "The $path feed already offers build $current."
    return
  fi
  local blob
  blob=$(gh api "repos/$GH_REPO/git/blobs" -f encoding=base64 \
    -f content="$(base64 < "$file" | tr -d '\n')" --jq .sha)
  entries+=(-f "tree[][path]=$path" -f 'tree[][mode]=100644' -f 'tree[][type]=blob' -f "tree[][sha]=$blob")
}
if [ -d feed ]; then
  build=$(sed -n 's|.*<sparkle:version>\([0-9]*\)</sparkle:version>.*|\1|p' feed/appcast-arm64.xml)
  add "$CHANNEL/appcast-arm64.xml" feed/appcast-arm64.xml "$build"
fi
mkdir -p package-feeds
for package in Ibis-Windows-x64.zip:windows-x64 Ibis-Linux-x64.zip:linux-x64; do
  asset=${package%%:*}
  name=${package##*:}
  if [ ! -f "dist/$asset" ]; then continue; fi
  jq -n --arg version "$VERSION" --argjson build "$STAMP" \
    --arg url "https://github.com/$GH_REPO/releases/download/$TAG/$asset" \
    --arg sha256 "$(sha256sum "dist/$asset" | cut -d ' ' -f 1)" \
    --argjson size "$(stat -c %s "dist/$asset")" \
    --arg notes "https://github.com/$GH_REPO/releases/tag/$TAG" \
    '{version: $version, build: $build, url: $url, sha256: $sha256, size: $size, notes: $notes}' \
    > "package-feeds/$name.json"
  add "$CHANNEL/$name.json" "package-feeds/$name.json" "$STAMP"
done
if [ ${#entries[@]} -gt 0 ]; then
  # Keep the other feeds.
  base=()
  if [ -n "$head" ]; then base=(-f "base_tree=$(gh api "repos/$GH_REPO/git/commits/$head" --jq .tree.sha)"); fi
  tree=$(gh api "repos/$GH_REPO/git/trees" "${base[@]}" "${entries[@]}" --jq .sha)
  parents=()
  if [ -n "$head" ]; then parents=(-f "parents[]=$head"); fi
  commit=$(gh api "repos/$GH_REPO/git/commits" -f message="Ibis $CHANNEL $VERSION" \
    -f tree="$tree" "${parents[@]}" --jq .sha)
  if [ -n "$head" ]; then
    gh api --method PATCH "repos/$GH_REPO/git/refs/heads/$branch" -f sha="$commit" > /dev/null
  else
    gh api "repos/$GH_REPO/git/refs" -f ref="refs/heads/$branch" -f sha="$commit" > /dev/null
  fi
  head=$commit
fi
if [ "$CHANNEL" != nightly ]; then exit; fi

# Only now does nothing point at the older Nightlies, apart from a package
# this run did not build: its feed still names the Nightly that holds it.
named=$(for path in nightly/appcast-arm64.xml nightly/windows-x64.json nightly/linux-x64.json; do
  live "$path" | grep -o 'nightly-[0-9]\{14\}' || exit 1
done | sort -u) || exit 0
gh release list --limit 100 --json tagName \
  --jq '.[].tagName | select(test("^nightly(-[0-9]{14})?$"))' |
  while read -r old; do
    if [ "$old" != "$TAG" ] && ! grep -qx "$old" <<< "$named"; then gh release delete "$old" --cleanup-tag --yes; fi
  done

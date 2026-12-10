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
if [ ! -d feed ]; then exit; fi

# The updates branch holds only each channel's current feed, which ibiscite.org
# redirects to. A feed goes live after its release, and only a newer build moves it.
branch=updates
path=$CHANNEL/appcast-arm64.xml
build=$(sed -n 's|.*<sparkle:version>\([0-9]*\)</sparkle:version>.*|\1|p' feed/appcast-arm64.xml)
# gh prints the error body on stdout, so a missing branch or feed means empty.
head=$(gh api "repos/$GH_REPO/git/ref/heads/$branch" --jq .object.sha 2>/dev/null) || head=""
if [ -n "$head" ]; then
  feed_now=$(gh api "repos/$GH_REPO/contents/$path?ref=$head" --jq .content 2>/dev/null) || feed_now=""
  current=$(base64 -d <<< "$feed_now" | sed -n 's|.*<sparkle:version>\([0-9]*\)</sparkle:version>.*|\1|p')
  if [ -n "$current" ] && [ "$current" -ge "$build" ]; then
    echo "The $CHANNEL feed already offers build $current."
    exit
  fi
fi
blob=$(gh api "repos/$GH_REPO/git/blobs" -f encoding=base64 \
  -f content="$(base64 < feed/appcast-arm64.xml | tr -d '\n')" --jq .sha)
# Keep the other channel's feed.
base=()
if [ -n "$head" ]; then base=(-f "base_tree=$(gh api "repos/$GH_REPO/git/commits/$head" --jq .tree.sha)"); fi
tree=$(gh api "repos/$GH_REPO/git/trees" "${base[@]}" -f "tree[][path]=$path" -f 'tree[][mode]=100644' \
  -f 'tree[][type]=blob' -f "tree[][sha]=$blob" --jq .sha)
parents=()
if [ -n "$head" ]; then parents=(-f "parents[]=$head"); fi
commit=$(gh api "repos/$GH_REPO/git/commits" -f message="Ibis $CHANNEL $VERSION" \
  -f tree="$tree" "${parents[@]}" --jq .sha)
if [ -n "$head" ]; then
  gh api --method PATCH "repos/$GH_REPO/git/refs/heads/$branch" -f sha="$commit" > /dev/null
else
  gh api "repos/$GH_REPO/git/refs" -f ref="refs/heads/$branch" -f sha="$commit" > /dev/null
fi
if [ "$CHANNEL" != nightly ]; then exit; fi

# Only now does nothing point at the older Nightlies.
gh release list --limit 100 --json tagName \
  --jq '.[].tagName | select(test("^nightly(-[0-9]{14})?$"))' |
  while read -r old; do
    if [ "$old" != "$TAG" ]; then gh release delete "$old" --cleanup-tag --yes; fi
  done

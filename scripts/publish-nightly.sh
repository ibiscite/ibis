#!/usr/bin/env bash
# Preview's "Replace the nightly pre-release" step (preview.yml), from the
# repository root: replaces the rolling nightly release TAG with dist/ and
# the signed update feeds, unless it already holds this commit SHA or a later one.
# GH_TOKEN, REPO, SHA and TAG come from the workflow.
set -euo pipefail
node scripts/ci-main.mjs
# An older run must not replace a newer nightly, but a newer merge
# to main must not stop this one either: with frequent merges that
# would starve the nightly. Publish unless the nightly already has
# this commit or a later one.
decision=$(node scripts/publication-guard.mjs nightly)
if [ "$decision" != publish ]; then exit 0; fi
built=$(date -u '+%Y-%m-%d %H:%M UTC')
version=$(node scripts/release-version.mjs version)
cat > notes.md <<EOF
**Ibis Nightly $version**, built from \`${SHA:0:12}\` on main at $built. This development build is replaced after changes to main and may be unfinished or broken. On Linux, use the [0.3.13 release](https://github.com/$REPO/releases/tag/v0.3.13).

**macOS.** \`Ibis-macOS-Apple-silicon.dmg\` (M1 and later) or \`Ibis-macOS-Intel.dmg\` installs the native app on macOS 26 and later. It downloads verified updates in the background. Choose Restart to Update in the menu bar when it is ready. Ibis Nightly installs as a separate app.

**Windows x64.** Extract the unsigned \`Ibis-Windows-x64.zip\` and open \`IbisPicker.exe\` from the extracted folder. Keep the folder together. To update, quit the picker and extract the latest zip.

**Command line.** On macOS, unpack \`ibis-<system>.tar.gz\` and put \`ibis\` on your PATH. On Windows, run \`ibis.exe\` from the extracted folder.

**AI assistants:** \`ibis-mcp-macOS.mcpb\` installs Ibis Nightly's command line in Claude Desktop with a double-click. For every other assistant, see https://ibiscite.org/setup.

**First launch.** macOS may say the app cannot be checked for malicious software: open System Settings → Privacy & Security and choose Open Anyway.

Compare the \`SHA256SUMS-*.txt\` files below with \`shasum -a 256 <file>\` on macOS or \`Get-FileHash <file>\` in PowerShell. Check provenance with \`gh attestation verify <file> --repo $REPO --source-ref refs/heads/main --signer-workflow $REPO/.github/workflows/preview.yml\`. Add \`--predicate-type https://cyclonedx.org/bom\` to verify the SBOM attached as \`*.cdx.json\`.
EOF
# GitHub was seen to refuse the workflow token a tag at a commit unless a
# branch holds all of that commit's workflow files (otherwise it needs the
# workflows permission, which this token never has). It happens when main changes a
# workflow while the nightly builds. Ask before uploading, so a refusal
# leaves the previous nightly whole (#2475).
preflight="tags/nightly-preflight-${GITHUB_RUN_ID:-local}-${GITHUB_RUN_ATTEMPT:-1}"
if ! gh api --method POST "repos/$REPO/git/refs" -f ref="refs/$preflight" -f sha="$SHA" > /dev/null; then
  echo "::error::GitHub refused a tag at ${SHA:0:12}. This is seen when main changed a workflow file after that commit (#2475). The previous nightly is unchanged; the next nightly builds main's head."
  exit 1
fi
gh api --method DELETE "repos/$REPO/git/refs/$preflight" > /dev/null
# The first run starts from a draft, so an empty release is never public.
if ! gh release view "$TAG" --repo "$REPO" > /dev/null 2>&1; then
  # A rolling release is never created under immutable releases (#50).
  [ "$(node scripts/publication-guard.mjs new-rolling)" = create ]
  gh release create "$TAG" --repo "$REPO" --draft --prerelease --target "$SHA" --title "Ibis Nightly" --notes-file notes.md
fi
# Packages and signatures first; the update file last, so an app never
# reads a feed that names packages not yet uploaded.
published=$(gh release view "$TAG" --repo "$REPO" --json assets --jq '[.assets[].name] | join(" ")')
gh release upload "$TAG" dist/* --repo "$REPO" --clobber
gh release upload "$TAG" sbom/*.cdx.json --repo "$REPO" --clobber
# A versioned Mac archive remains valid for the preceding feed throughout upload.
for asset in feed/*.app.tar.gz; do
  if [[ " $published " != *" ${asset##*/} "* ]]; then
    gh release upload "$TAG" "$asset" --repo "$REPO"
  fi
done
gh release upload "$TAG" feed/appcast-*.xml --repo "$REPO" --clobber
# Remove every asset absent from this build.
names=$(gh release view "$TAG" --repo "$REPO" --json assets --jq '.assets[].name')
while IFS= read -r name; do
  if [ -n "$name" ] && [ ! -e "dist/$name" ] && [ ! -e "feed/$name" ] && [ ! -e "sbom/$name" ]; then gh release delete-asset "$TAG" "$name" --repo "$REPO" --yes; fi
done <<< "$names"
# Move the tag (or create it, on the first run or if it was removed),
# then publish the notes last, so they never name a commit early. A refusal
# here leaves the tag behind, so the next nightly publishes again.
if gh api "repos/$REPO/git/ref/tags/$TAG" > /dev/null 2>&1; then
  gh api --method PATCH "repos/$REPO/git/refs/tags/$TAG" -f sha="$SHA" -F force=true > /dev/null
else
  gh api --method POST "repos/$REPO/git/refs" -f ref="refs/tags/$TAG" -f sha="$SHA" > /dev/null
fi
gh release edit "$TAG" --repo "$REPO" --prerelease --draft=false --latest=false --title "Ibis Nightly" --notes-file notes.md

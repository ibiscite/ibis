#!/usr/bin/env bash
# Preview's "Replace the nightly pre-release" step (preview.yml), from the
# repository root: replaces the rolling nightly release TAG with dist/ and
# the signed update feeds, unless it already holds this commit SHA or a later one.
# GH_TOKEN, REPO, SHA, TAG come from the workflow, and NIGHTLY_TAURI: false
# while the Windows and Linux Nightly is paused, whose files then stay as they are.
set -euo pipefail
: "${NIGHTLY_TAURI:?NIGHTLY_TAURI must be true or false}"
node scripts/ci-main.mjs
# An older run must not replace a newer nightly, but a newer merge
# to main must not stop this one either: with frequent merges that
# would starve the nightly. Publish unless the nightly already has
# this commit or a later one.
decision=$(node scripts/publication-guard.mjs nightly)
if [ "$decision" != publish ]; then exit 0; fi
built=$(date -u '+%Y-%m-%d %H:%M UTC')
version=$(node scripts/update-feed.mjs version)
others="Use \`Ibis-Windows-setup.exe\` on Windows and \`Ibis-Linux.AppImage\` on Linux (\`.deb\` also available)."
if [ "$NIGHTLY_TAURI" != true ]; then
  others="Windows and Linux Nightly builds are paused until the native Mac beta ships. \`Ibis-Windows-setup.exe\`, \`Ibis-Linux.AppImage\`, \`Ibis-Linux.deb\` and their command lines stay here from an earlier Nightly and keep their own update feed."
fi
cat > notes.md <<EOF
**Ibis Nightly $version**, built from \`${SHA:0:12}\` on main at $built. This development build is replaced after changes to main and may be unfinished or broken. For the steadier version, use the [newest numbered preview release](https://github.com/$REPO/releases/latest).

**Which file:** \`Ibis-macOS-Apple-silicon.dmg\` (M1 and later) or \`Ibis-macOS-Intel.dmg\` installs the native app on macOS 26 and later. It downloads verified updates in the background. Choose Restart to Update in the menu bar when it is ready. $others Ibis Nightly installs beside the stable Ibis and uses its own settings.

**Command line:** \`ibis-<system>.tar.gz\` (\`ibis-Windows.zip\` on Windows) holds the \`ibis\` command for people, scripts and AI agents. Unpack it and put \`ibis\` on your PATH.

**First launch.** macOS may say the app cannot be checked for malicious software: open System Settings → Privacy & Security and choose Open Anyway. Windows SmartScreen may warn: choose More info, then Run anyway. On Windows, if Microsoft WebView2 Runtime is missing, the installer downloads it once; Ibis works offline after setup.

Verify a download: compare \`shasum -a 256 <file>\` (macOS, Linux) or \`Get-FileHash <file>\` (Windows) with the \`SHA256SUMS-*.txt\` files below, and check provenance with \`gh attestation verify <file> --repo $REPO --source-ref refs/heads/main --signer-workflow $REPO/.github/workflows/preview.yml\`; add \`--predicate-type https://cyclonedx.org/bom\` for the SBOM attached as \`*.cdx.json\`.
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
feeds=(feed/appcast-*.xml)
if [ "$NIGHTLY_TAURI" = true ]; then feeds=(feed/tauri-nightly.json "${feeds[@]}"); fi
gh release upload "$TAG" "${feeds[@]}" --repo "$REPO" --clobber
# The old URL must always offer the exact bridge version. Existing Windows
# and Linux clients take it once to learn their new rolling feed URL.
if [ -f feed/bridge/latest.json ]; then
  gh release upload "$TAG" feed/bridge/Ibis-Nightly-bridge-* --repo "$REPO" --clobber
  gh release upload "$TAG" feed/bridge/latest.json --repo "$REPO" --clobber
fi
# Remove packages this build no longer produces, such as an old version number.
names=$(gh release view "$TAG" --repo "$REPO" --json assets --jq '.assets[].name')
while IFS= read -r name; do
  case "$name" in latest.json|Ibis-Nightly-bridge-*) continue ;; esac
  if [ "$NIGHTLY_TAURI" != true ]; then
    case "$name" in tauri-nightly.json|*Windows*|*Linux*|SHA256SUMS-x86_64-pc-windows-msvc.txt|SHA256SUMS-x86_64-unknown-linux-gnu.txt) continue ;; esac
  fi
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

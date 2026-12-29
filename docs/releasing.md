# Release Ibis

Check [credits and notices](../CONTRIBUTING.md#giving-credit) in the files people receive,
including the website, Obsidian mirror and Homebrew tap. Link the source release or
commit when publishing from another repository.

Build and check a local Nightly with `IBIS_TEST_PACKAGE=1 scripts/dev.sh package` in
Bash. It opens test profiles only. A distributor sets `IBIS_PACKAGER=NAME` instead.
It uses the workspace version, the UTC time and the current commit. Packages
and checksums go in `dist-local/VERSION/`. Install `cargo-about` 0.9.3 for
licence notices, or pass a notices directory from the same checkout with
`scripts/dev.sh package NOTICES [OUT]`. Linux also needs `cargo-about` for GTK
and the [Debian test tools](../native/linux/deb/README.md). OUT must be new.
For a numbered build, set `IBIS_RELEASE_CHANNEL=stable` and
`IBIS_RELEASE_VERSION=X.Y.Z`. Packaging never publishes.

In **Actions → Release**, choose **Run workflow** on `main`. Leave **version**
blank for Nightly or enter a new version such as `0.3.14`. **Platforms**
defaults to `mac,windows,linux`. To ship a Nightly for fewer systems, enter a
comma-separated list. A numbered release requires all three, a new version and
passing **Checks** and **Mac** on the selected main commit. Complete the device
checks and qualification in [the release checklist](https://github.com/ibiscite/ibis/issues/3367).
Mac means Apple silicon. The workflow must start the installed copy before
publication. With the signing credentials configured, it signs the Mac app
with the pinned certificate and signs the Windows package with Microsoft
Artifact Signing. If those credentials are unavailable, the Mac build uses
ad-hoc signing and the Windows ZIP is unsigned. Releases are immutable, so each
Nightly is a new prerelease tagged `nightly-` and its time, and the run deletes the
Nightly it replaced: the releases page shows one Nightly beside the numbered
releases. A Mac release with both certificate and Sparkle signing configured
then moves its channel's signed Sparkle feed
(`stable/` or `nightly/`) on the `updates` branch, which ibiscite.org serves to
the Mac app. Its build number is the release time, so it rises across channels.
Numbered releases also publish the MCP bundles and list them in the
[MCP Registry](https://registry.modelcontextprotocol.io), whose own check runs
before anything is public (`scripts/mcp-registry.sh`).
If only the listing fails, choose **Re-run failed jobs** on that run.
Check that listing and its bundle links afterwards.
Numbered releases update the Homebrew formula. Nightly has none.

On Windows open `Ibis-Windows-x64.exe` ([per-user setup](../native/windows/package/README.md)).
On Linux make `Ibis-Linux-x64.run` executable and run it for a per-user install
under `~/.local/lib/ibis`, with a launcher and `~/.local/bin/ibis`. The .deb remains
system-managed. Keep the ZIP files alongside the installers on the release page
for automatic updates. On Mac download the disk image from the workflow's release link. Compare its
SHA-256 with the accompanying `SHA256SUMS-*.txt`. Run
`gh attestation verify FILE --repo ibiscite/ibis --source-ref refs/heads/main`
to check its provenance. See [first run](first-run.md) for opening and updating.
Obsidian's community directory installs the plugin from
[ibiscite/obsidian-ibis](https://github.com/ibiscite/obsidian-ibis). When the
plugin changes, raise `version` in `plugins/obsidian/manifest.json`, run
`node scripts/obsidian-mirror.mjs FOLDER` into a checkout of that repository,
commit and push, then publish a release tagged with the version alone, such as
`0.3.14`, with `main.js`, `manifest.json` and `styles.css` attached. The
repository's Attest release workflow then attests those files.

When `plugins/ibis` changes, raise `version` in its `plugin.json`. The Claude
manifest names no version, so Claude Code takes each commit as a new one.

Versions follow [SemVer](https://semver.org/). Dependabot sends security
updates only. Keep signing keys private. Ask before changing secrets or removing releases
or tags. Run the **Nix** workflow by hand after a change to `nix/`, the flake or
the Linux app's dependencies ([Nix and NixOS](nix.md)).

# Where Ibis is published, and where it could be

Policy facts here were checked on 2026-12-07; recheck before acting on them.

## Published now

| Place | What | How it stays current |
| --- | --- | --- |
| GitHub Releases | Mac disk images, command line archives, MCP bundle, checksums and SBOMs | The Preview workflow ([RELEASING.md](../RELEASING.md)) |
| Sparkle feeds | Mac Nightly updates, one feed per architecture | Signed by the Nightly publishing job |
| Homebrew tap `ibiscite/tap` | The `ibis` command line formula | Updated separately |
| MCP Registry | The MCP bundle | Preview's `registry` job |

## Homebrew: formula only, no app cask

Homebrew 5.0.0 deprecated casks that fail macOS Gatekeeper and removed the
`--no-quarantine` escape hatch. Homebrew 6.0.0 (11 June 2026) says those casks
are disabled from September 2026, and requires third-party taps to be
explicitly trusted before their code runs. Ibis is self-signed and not
notarised, so an app cask would be refused in the main cask repository and
would still need Open Anyway in a tap. The tap carries the command line
formula only. Revisit when Ibis has a Developer ID.

## Later, as documentation only

| Place | What it needs |
| --- | --- |
| winget | A manifest pull request to the community winget repository (`microsoft/winget-pkgs`) per release for the Windows installer, with its SHA-256; a tool such as `wingetcreate` can submit it from a release URL. Needs the signed Windows installer to avoid SmartScreen friction. |
| Scoop | A manifest in a bucket (our own or `extras`), with a URL, hash and `autoupdate` block; no signing requirement. |
| Flathub | A Flatpak manifest in `flathub/com.ibiscite.ibis`, built from source on Flathub's builders; needs a verified domain (`ibiscite.org`) and AppStream metadata. |
| AUR | A `PKGBUILD` (source or `-bin`) in a package repository on aur.archlinux.org, kept by a maintainer account; checksums from the release. |
| Microsoft Store | Already described in [RELEASING.md](../RELEASING.md#the-microsoft-store). |

Each of these adds a place to keep current. Add one only when its update step
can run from the release workflow.

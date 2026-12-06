# Maintaining and releasing Ibis

Stable publication needs the maintainer's GitHub deployment approval.
Nightlies publish automatically. Engineering and review authority is in
[AGENTS.md](AGENTS.md#trust-and-authority); future release work is in [ROADMAP.md](ROADMAP.md).

## Releases

Release Please owns versions and `CHANGELOG.md`. A milestone release takes
the next `0.N.0`, chosen when it is released (milestones are named M0 to M5);
fixes/small additions use patch versions. `Release-As: 0.N.0` in a main commit
requests a milestone version. Do not edit versions manually.

| Release | Tag | GitHub status |
| --- | --- | --- |
| Ibis X.Y.Z | `vX.Y.Z` | Numbered release; highest version is Latest. |
| Ibis Nightly | `nightly` | Rolling pre-release. |

Numbered releases and Nightly build the native Mac app for Apple silicon and
Intel. Nightly also builds `Ibis-Windows-x64.zip` and `Ibis-Linux-x64.deb`
with their bundled command lines. The numbered preview for Windows and Linux
is [Ibis 0.3.13](https://github.com/ibiscite/ibis/releases/tag/v0.3.13).

Each app and standalone CLI archive carries LICENSE, NOTICE.md and
THIRD-PARTY-NOTICES.txt. The builds generate Rust notices from their
lockfiles, and the Windows zip adds NuGet notices. Mac package verification
compares the notices byte for byte. Published packages include checksums,
build provenance and SBOM attestations.

## The note people read

For a milestone, put a short user-facing note above generated changes: what
someone can now do, what was fixed and what remains limited. Name only
behaviour demonstrated by that build. `scripts/release-notes.mjs` adds the
download table, verification steps, signing warning and changed CSL styles;
`changed-styles.txt` holds the full style list.

## How a release is built

Ibis Nightly is the public beta during development. Public stable starts at
1.0 after the complete companion scope is qualified ([ROADMAP.md](ROADMAP.md)).
Release Please maintains `chore: release X.Y.Z`. Leave that pull request open
while Nightly carries development builds. When the maintainer approves the
release, prepare the final head against main and run `bash scripts/land.sh`
like any other branch. Merge updates versions/changelog and tags through the
release app token, starting
[Preview](.github/workflows/preview.yml).

1. Build the Apple silicon and Intel Mac packages. Compare CSL output with the
   preceding release. New failures block numbered publication. The separate
   `attest-builds` job records the Mac build's provenance before signing.
2. Apply configured [macOS signing](docs/code-signing.md) and verify provenance.
   The verify job then opens the Mac packages
   (`scripts/verify-packages.py`): checksums, notices, the version from the tag
   or commit in the package's metadata and executables, the processor, the
   macOS signature (by the pinned certificate) and identity, and the command
   line's `--version`. It first plants bad copies (cut in half, a wrong
   version, notices removed) and fails unless each is refused. Install, publish
   and nightly jobs require it. Packages are then installed and started.
   Intel macOS is verified but not run, and its release-notes row says so.
3. The sbom job attests each final Mac package's provenance and binds it to its CycloneDX SBOM
   (`scripts/sbom.py`, written by the build on its own system: the Rust
   crates that target links, the embedded citeproc-js, CSL and Zotero files).
4. On branch builds, unpack the [Windows zip](native/windows/package/README.md)
   and install the [Linux deb](native/linux/deb/README.md) in a disposable root.
   Both checks run the bundled CLI and drive the picker with invented data.
   The separate `attest-nightly-native` job checks the digests and records
   provenance and one CycloneDX SBOM attestation per package. The two builds
   and their attestations must pass before Nightly can publish.
5. Stable publishing waits in `updates` for approval. It verifies exact-tag
   checksums, provenance and SBOM attestations (`scripts/verify-sboms.sh`),
   attaches packages and SBOMs to the draft, then publishes it. Numbered publishing is serialized and never changes a
   public release.
6. The `registry` job lists the release's MCP Bundle in the official MCP
   Registry with the workflow's OIDC identity. It is the only job that
   publishes with that identity, runs no build or third-party package, and
   waits in the `registry` environment, which admits only `v*` tags. It runs
   once the repository variable `MCP_REGISTRY` is `publish`.

At 02:07 UTC, and again at 08:07, 14:07 and 20:07 (GitHub often starts these
hours late), Preview builds the nightly from main's head if its push CI passed
and the nightly lacks it, then verifies the packages and that CI again before
replacing downloads; otherwise the preceding nightly stays. GitHub has refused the
workflow token a tag at a commit when no branch holds all of its workflow files,
as when main changes a workflow during the build. Publication checks this
before uploading, stops with the preceding nightly whole, and the next run builds main's head.
The merge queue runs release-mode, minimum Rust version and budget checks; daily CI adds fuzzing.
The published Nightly is checked on Apple silicon by
[Nightly qualification](.github/workflows/nightly.yml). Run both with
`workflow_dispatch` on main before a numbered release.

Ibis Nightly uses bundle ID `com.ibiscite.ibis.native` and requires macOS
26 or later. It bundles the matching `ibis` command and engine. Open the disk
image and drag Ibis Nightly to Applications. Sparkle checks and downloads
updates automatically. A staged update applies by itself once Ibis is idle:
the picker hidden, no citation in progress and no Ibis window open. **Restart to
Update** in the menu bar applies it at once when the picker is closed and no citation is in progress. If updating fails, quit Ibis Nightly,
drag it from a fresh disk image to Applications and choose **Replace**.

The native app uses architecture-specific signed appcasts on the rolling
Nightly release. The archive and disk image must contain the same signed app.
The Nightly publishing job uses the pinned Sparkle tool and the
`nightly` environment's `SPARKLE_EDDSA_PRIVATE_KEY` (the base64 seed exported by
`generate_keys -x`) after it verifies package checksums, provenance and SBOMs.
The matching public key lives in `native/macos/NightlyUpdate.plist`. Keep a
secure backup of the signing key. To restore it, import the backup with
Sparkle's `generate_keys --account ibis-native-nightly -f FILE` and set the
same environment secret. If the key is lost, replace it, update the public
key and direct existing installs to reinstall from the verified disk image.
The existing Ibis certificate is self-signed, so recovery cannot rely on
Sparkle's Developer ID key rotation.

A manual Preview run on a branch with publication disabled builds the Mac,
Windows and Linux packages and retains artifacts for 14 days. Mac packages on
a feature branch are ad-hoc signed. On main and version tags, the signing
job uses the existing pinned certificate when configured.
On a Mac, run `bash scripts/hands-on-macos.sh` to verify the published
disk image and command-line archive in a disposable profile. Add `--manual`
to open the native picker on an invented library or `--journey` to run the
TextEdit selection and paste, Terminal copy, and bundled toggle checks. Run
the journey in a clean Mac session with Accessibility enabled for the
terminal and staged app. The command prints the staged app path and how to
retry that same copy. Pass the directory containing the exact Preview
packages and checksum file after `--journey` to test a downloaded build.
Enable `macos_installed_journey` in a publication-disabled branch Preview
to exercise the same checks on the hosted Apple silicon runner.

Update Windows and Linux Nightly by downloading the latest zip or deb and
following the [install instructions](README.md#ibis-nightly-for-windows-and-linux).

## The Microsoft Store

The [WinUI packaging instructions](native/windows/package/README.md) build an
unsigned MSIX from the native Windows zip. Partner Center signs the package
submitted to the Store.

## Verifying a download

Anyone can check a file from a numbered release (use `refs/heads/main` for
the nightly):

```sh
shasum -a 256 FILE        # compare with SHA256SUMS-*.txt in the same release
gh attestation verify FILE --repo ibiscite/ibis --source-ref refs/tags/TAG \
  --signer-workflow ibiscite/ibis/.github/workflows/preview.yml
gh attestation verify FILE --repo ibiscite/ibis --source-ref refs/tags/TAG \
  --signer-workflow ibiscite/ibis/.github/workflows/preview.yml \
  --predicate-type https://cyclonedx.org/bom
```

The first attestation says the file was built from that tag by this
repository's Preview workflow; the second carries the SBOM, which must equal
the attached `Ibis-<system>.cdx.json` (app packages) or
`ibis-<system>-cli.cdx.json` (command line). Before approving a stable
release, run these three checks on one package per system from the release
candidate's workflow artifacts and note the result on the release PR.

## Immutable releases

Maintainer decision, 2026-11-25 (#50): numbered releases are immutable once
published ([decision 0019](docs/decisions/0019-updates.md)). The repository
setting is **Settings → General → Releases → Enable release immutability**;
it applies only to releases published after it is switched on. Every file a
numbered release carries (packages, checksums, SBOMs, the style list) is
attached while it is a draft, and nothing edits it after publication except
GitHub's Latest marker.

The rolling `nightly` release replaces its files and moves its tag. It was
published before immutability was enabled. If the release is missing, the
publisher creates it only when GitHub confirms that immutability is off.

## One-time setup

The workflows use the `ibis-release` GitHub App, installed only on this
repository with Contents, Pull requests and Issues read/write. Its
`RELEASE_APP_ID` and `RELEASE_APP_PRIVATE_KEY` live in `release` for main.
`RELEASE_PLEASE=enabled` enables the workflow. The app token allows its tags
to start workflows. The signing, Nightly and numbered publication environments have separate access.
These names describe workflow requirements, not an audit of live settings.

## Before switching a numbered release to a native package

Before publishing the first numbered package for a native shell, run
`node scripts/native-parity.mjs --cutover SHELL` from the repository root.
Use `macos`, `windows` or `linux`. The command lists the outcomes that still
block the switch and exits with an error if any are open.
[Preview](.github/workflows/preview.yml) runs the Mac check before building a
tagged native Mac package. Apply the same check to Windows and Linux when
their native packages join numbered releases.

Update [the ledger](docs/parity-native.json) as outcomes are kept or dropped
and run `node scripts/gen.mjs --docs` to regenerate the
[parity page](docs/native-parity.md). CI checks that the page matches the ledger.

## Before approving a stable release

Use invented libraries on each tested system. Check offline launch, shortcut
and conflict handling, hide/reopen, library selection, delivery, Quit and
persisted choices.
Retain evidence for the exact release build; a build alone is not acceptance.

## Recovering a package build

A tag without its draft stops publication. Rebuild at that existing tag with
publication off, check SHA256SUMS and verify provenance:

```sh
gh attestation verify FILE --repo ibiscite/ibis --source-ref refs/tags/TAG --source-digest TAG_COMMIT_SHA --signer-workflow ibiscite/ibis/.github/workflows/preview.yml
```

Then rerun at the same tag with publication on, or upload verified packages
to its draft. Never move/delete a release tag to recover a build.

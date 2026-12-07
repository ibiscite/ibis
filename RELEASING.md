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

Numbered releases and Nightly build the native Mac app for Apple silicon only
(M1 and later; [0074](docs/decisions/0074-latest-os-first.md)). Windows and Linux users should install [Ibis 0.3.13](https://github.com/ibiscite/ibis/releases/tag/v0.3.13) until the [native Nightlies](https://github.com/ibiscite/ibis/issues/2573) are available.

Each app and standalone CLI archive carries LICENSE, NOTICE.md and
THIRD-PARTY-NOTICES.txt. The notices job generates them from Cargo.lock.
Package verification compares them byte for byte. Published packages include
checksums, build provenance and SBOM attestations.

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

1. Build the Apple silicon Mac packages. Compare CSL
   output with the preceding release; new failures block numbered publication.
   Jobs that build or test never hold an OIDC identity: `attest-builds`,
   which only downloads and attests, records the build's provenance.
2. The sign job verifies the build's provenance, then applies
   [macOS signing](docs/code-signing.md) and writes the signed packages as a new
   artifact, so its attested input never changes and signing alone can be rerun.
   The check job then opens every package
   (`scripts/verify-packages.py`): checksums, notices, the version from the tag
   or commit in the package's metadata and executables, the processor, the
   macOS signature (by the pinned certificate) and identity, and the command
   line's `--version`. It first plants bad copies (cut in half, a wrong
   version, notices removed) and fails unless each is refused. The same job
   runs the command line from its archive, installs and starts the app, and
   builds the MCP Bundle. Publishing requires it.
3. The sbom job attests each final package's provenance and binds it to its CycloneDX SBOM
   (`scripts/sbom.py`, written by the build on its own system: the Rust
   crates that target links, the embedded citeproc-js, CSL and Zotero files).
4. Stable publishing waits in `updates` for approval. It verifies exact-tag
   checksums, provenance and SBOM attestations (`scripts/verify-sboms.sh`),
   attaches packages and SBOMs to the draft, then publishes it. Numbered publishing is serialized and never changes a
   public release.
5. The `registry` job lists the release's MCP Bundle in the official MCP
   Registry with the workflow's OIDC identity. It is the only job that
   publishes with that identity, runs no build or third-party package, and
   waits in the `registry` environment, which admits only `v*` tags. It runs
   once the repository variable `MCP_REGISTRY` is `publish`.

A merge to main that changes more than Markdown or the website builds the
Nightly. The build requires successful merge-queue CI for that exact commit
and base (`scripts/ci-main.mjs`). The signed package must start and pass the
installed citation journey before publication. An older run cannot replace
a newer Nightly. A runner GitHub loses is retried once
(`retry-lost-runners.yml`). GitHub has refused the workflow token a tag at a
commit when no branch holds all of its workflow files, as when main changes a
workflow during the build. Publication checks this before uploading and stops
with the preceding Nightly whole; the next merge publishes again.
The merge queue runs release-mode, minimum Rust version and budget checks; daily CI adds fuzzing.
The published Nightly is checked on Apple silicon by
[Nightly qualification](.github/workflows/nightly.yml). Run it and the
[installed update check](.github/workflows/mac-update-e2e.yml) before a numbered release.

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

A manual Preview run on a branch with publication disabled builds ad-hoc
signed Mac packages and retains artifacts for 14 days. On main and version
tags, the signing job uses the existing pinned certificate when configured.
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

The daily Mac installed-update check builds and signs two disposable versions.
See [testing](docs/testing.md#native-journeys-and-installed-updates).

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

## Before publishing a native package

Before publishing the first package for a native shell,
run `node scripts/native-parity.mjs --cutover SHELL` from the repository root.
Use `macos`, `windows` or `linux`. The command lists the outcomes that still
block the switch and exits with an error if any are open.
[Preview](.github/workflows/preview.yml) runs the Mac check before building a
tagged native Mac package. Apply the same check to the Windows and Linux
build steps when those packages ship.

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

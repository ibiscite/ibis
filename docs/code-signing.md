# Code signing

Operating-system signing and Ibis updater signatures serve different purposes.
An updater signature does not establish an Apple or Microsoft publisher.
[Installation help](compatibility.md#installation-blocks) covers first launch.

## Current status

Windows installers are unsigned. macOS packages can use a pinned, long-lived
self-signed identity. This is not Developer ID or notarization and does not
remove Gatekeeper warnings. The source supports both configured signing and
ad-hoc signing; it does not establish which repository secrets are set.

Preview's `sign-macos` job verifies source-bound package provenance before
importing the identity into a temporary keychain. It signs with the pinned
certificate, verifies signatures/designated requirements, removes the
keychain; the sbom job attests the signed packages. It installs no dependencies and
does not execute the app while holding the identity.

Without `MACOS_SIGNING_LEAF`, the job is disabled and packages stay ad-hoc
signed. With the pin, missing signing secrets fail the job. Stable and Nightly
use distinct bundle IDs even when they share the certificate. The certificate
is not a boundary between channels; [Sparkle signing](../GUIDE.md#release)
are separate.

## Roles and review

[AGENTS.md](../AGENTS.md) defines merge rules; signing changes get an [independent review](../GUIDE.md#develop) before merge.
The maintainer controls signing configuration and stable publication approval.
Nightly publication is automatic. Signing changes do not waive those gates.

## One-time macOS identity preparation

The reviewed helper creates an identity in a new private backup directory:

```sh
bash scripts/macos-signing-setup.sh /path/to/new-private-backup-directory
```

It creates an encrypted PKCS#12 file, password, public certificate and SHA-1
pin using a 20-year RSA certificate. It does not import the identity, change
system trust or call GitHub. Keep the directory out of the repository and
logs; back it up privately. Losing or rotating the identity can require new
paste permission grants.

## Local builds keep their grant

An ad-hoc build changes identity on every rebuild, so macOS forgets its
Accessibility grant. On a development Mac, run once:

```sh
bash scripts/macos-local-signing.sh
```

It prepares a separate identity with the helper above in
`~/Library/Application Support/IbisDev`, imports it into its own keychain and
appends that keychain to the search list. `scripts/native-macos.sh` then signs
local builds with it, warns and signs ad hoc if it is gone, and ignores it in
CI. `IBIS_MACOS_SIGN_IDENTITY` overrides it. This identity is for one Mac's
local builds only, never the Nightly's.

## GitHub configuration requiring maintainer authorization

The workflow reads these settings:

| Setting | Location |
| --- | --- |
| `MACOS_SIGNING_P12`, `MACOS_SIGNING_P12_PASSWORD` | Secrets in the `macos-signing` environment. |
| `MACOS_SIGNING_LEAF` | Repository variable: lowercase 40-digit fingerprint. Set last to enable signing. |

That environment is for `main` and `v*` tags. Preserve existing reviewers and
protections when configuring it. Removing the pin disables signing. Stable
publishing still uses its separate `updates` approval.

## Qualification before claiming permission survival

`bash scripts/macos-sign.sh requirement APP IDENTIFIER LEAF` verifies an app's
signature, pin and requirement. Preview retains package checksums and
source/provenance proofs, including signing provenance when configured.
These checks do not prove permissions survive an update.

That claim requires two signed builds in the same installed channel: grant
permission on N, update through Ibis to N+1, relaunch and paste into an invented
blank document without another grant. Record OS, versions/source SHAs and
outcomes. Equal requirements or a fresh install cannot replace this check.
Paid signing and outstanding qualification are in the roadmap.

## Native Mac Nightly updates

The native updater needs an approved HTTPS appcast and its own Sparkle EdDSA
key. The signed appcast and update archive must describe the same build as
the matching manual disk image. Put two short release notes in the signed
bundle’s `IbisReleaseNotes` array for About Ibis.

Back up the native Nightly update key offline. Installed copies keep refusing
invalid feed signatures indefinitely. If the key and its backups are lost, use
the verified Nightly disk image to deliver a build with a replacement public key. Tell
users to quit Ibis and replace it with the app from the disk image for their
Mac. Keep the existing bundle identifier and signing requirement through
that recovery. See [Nightly downloads](https://github.com/ibiscite/ibis/releases?q=nightly-&expanded=true)
and [Sparkle’s signing options](https://sparkle-project.org/documentation/customization/#security-settings).

## Windows and Linux updates

Each release run writes `CHANNEL/windows-x64.json` and `CHANNEL/linux-x64.json`
on the `updates` branch for the packages it built: version, build number, the
release asset's address, size and SHA-256, and the release page. The apps read
them from `raw.githubusercontent.com`, offer a newer build number only, and
keep a download only when its size and SHA-256 match. A feed may only name an
`ibiscite/ibis` release asset of its own package. Windows swaps the new files
into the app's folder, renaming files in use aside until the next start; Linux
opens the `.deb` in the system's installer. Neither package is signed yet, so
the feed's hash over HTTPS from GitHub is the same trust as a manual download.
An older Nightly that a feed still names is kept until a newer one replaces it.

# 0019 Updates

The opening paragraphs record the Tauri updater and old packages. See the
[current release guide](../../GUIDE.md#release) and the native decisions below.

Tauri's updater runs from Rust. Checks read a small HTTPS feed from GitHub;
until 1.0 automatic checks are on by default and can be switched off
([0008](0008-offline-by-default.md)). Packages must verify against the built-in update key; stable and
Nightly have separate keys, app identifiers, settings, shortcuts and feeds.
Stable publishing requires the maintainer's one-click approval.

Update state never opens or focuses the picker. Offers wait for empty, idle
input; native defaults decline, and only deliberate Install activation accepts.
One-use interaction ownership prevents an idle report surviving hide/reopen.
No input text reaches the updater. Offers and failures stay available in More,
the native menu and Settings.

Numbered releases use `vX.Y.Z`, the title “Ibis X.Y.Z” and GitHub's Latest marker
on the highest version. Preview status before 1.0 is stated in the notes and
website. “Ibis Nightly” uses the rolling `nightly` tag; “Ibis update feed” uses
`stable`. Both are prereleases and never Latest.

Windows ships one package, the per-user NSIS `Ibis-Windows-setup.exe`, which
also carries Windows updates. The MSI was dropped (maintainer, 2026-11-14);
Nightly never had one, since Windows Installer versions cannot carry “nightly”.

2026-11-25 (maintainer, #50): numbered releases become immutable on GitHub
(Settings → General → Releases → Enable release immutability), switched on once
the release-hardening series lands. Every file, SBOMs included, is attached
while a release is a draft. The rolling `nightly` and `stable` releases
predate the setting and stay replaceable; they must never be recreated
([RELEASING.md](../../GUIDE.md#release)).

2026-11-29 (maintainer): the native apps update quietly. On the Mac, Sparkle
downloads and verifies an update in the background; the menu bar menu then shows
one Restart to Update item, and the update applies only when no citation is in
progress ([#2135](https://github.com/ibiscite/ibis/issues/2135)). No update
window interrupts an opening. About shows two lines of what is new. Store and
Flathub installs update through their store.

2026-12-02 (maintainer, [#2443](https://github.com/ibiscite/ibis/issues/2443)):
a menu bar app is rarely quit, so a staged Mac update also applies by itself
once Ibis is idle (picker hidden, no citation in progress, no Ibis window
open). Ibis compares the Accessibility grant before and after the update and
asks again when it was lost.

2026-12-04: updates still install quietly with no interrupting window, and their state is visible in Settings › Updates and the menus, with Check for Updates….

2026-12-08 (maintainer): one Mac app. Nightly and numbered builds are the same
app, named Ibis, with the identifier `com.ibiscite.ibis.native` and one settings
profile. The channel sets only the version and the update feed, so installing
one replaces the other. This replaces the separate stable and Nightly names,
identifiers and settings above for the Mac.

2026-12-08: the rolling `nightly` release became immutable and can no longer
change. Each Nightly is now its own immutable prerelease, tagged
`nightly-YYYYMMDDHHMMSS` and never Latest. The Mac reads its signed Sparkle feed
at `https://ibiscite.org/updates/nightly/appcast-arm64.xml`, which redirects to
the `updates` branch. The release workflow commits a newer feed there only
after its release is published. Sparkle verifies the feed and the archive, so
neither host is trusted, and the address can move without a reinstall. Copies
installed from the old `nightly` release cannot update: replace them once with
the newest Nightly. Old Nightlies stay published.

**Amended** 2026-11-30 by [0071](0071-native-consolidation.md).

The Tauri-specific rules ended with [the removal of the app](https://github.com/ibiscite/ibis/issues/2510).

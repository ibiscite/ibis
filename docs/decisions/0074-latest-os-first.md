# 0074 A narrow support window, the latest systems first

**Decided** 2026-12-02 by the maintainer. It orders testing effort under
[0072](0072-standards-and-reliability-first.md)'s reliability work and
[0073](0073-milestones-and-zotero-documents.md)'s milestones, and sets the
macOS minimum in [0065](0065-one-warm-engine-thin-shells.md) and
[0066](0066-native-shells-use-system-parts.md) point 5.

## The decision

1. **Supported systems:** macOS 26 and 27; Windows 10 22H2 and the latest
   Windows 11; Ubuntu 26.04 LTS. Other Linux distributions with that glibc or
   newer may work but are not tested. The window is deliberately narrow before
   the beta and will widen later.
2. **The latest version of each comes first:** macOS 27, the latest Windows 11
   and Ubuntu 26.04 with GNOME are where Ibis is optimised and stabilised.
3. **The minimums are real:** the native Mac app targets macOS 26 and its
   update feed refuses older systems; Windows support
   starts at Windows 10 22H2 (the Store package stays Windows 11 only). Code and
   checks that exist only for older systems are deleted.
4. **Hosted CI builds and tests on the newest generally available GitHub
   images:** `ubuntu-26.04`, `xcode-27` (macOS 27) and `windows-2025`. There is
   no x64 Windows 11 hosted image; Windows Server 2025 is the closest. Linux
   packages keep building on Ubuntu 22.04: the AppImage updates itself, and a
   build that needs a newer glibc would stop starting on systems older builds
   reached. They move once the Windows and Linux Nightly is paused.
5. **The maintainer's machines are the primary evidence for the latest
   versions** where they run them ([testing](../testing.md#where-checks-run)).

2026-12-02 (maintainer): until the native Mac beta ships
([#2443](https://github.com/ibiscite/ibis/issues/2443)), the rolling Nightly
builds and publishes only the native Mac app (both architectures, with its
Sparkle appcasts) and its command line. The Tauri apps for Windows and Linux,
the Tauri Mac pointer and the checks that exist only for them pause behind one
switch in `preview.yml`, so a Windows, Linux or pointer job can no longer stop
the Mac publish ([#2479](https://github.com/ibiscite/ibis/issues/2479)). The
files they last published stay on the Nightly release as they are; none is
deleted. Numbered releases still build every platform, Linux on point 4's
Ubuntu 22.04 image; moving that image is a separate change.

The Tauri-specific rules ended with [the removal of the app](https://github.com/ibiscite/ibis/issues/2510).

2026-12-07 (maintainer): Ibis supports Apple silicon Macs only. Intel Macs
cannot run macOS 27, and building, signing and checking a second architecture
doubled the release's Mac work. Nightly and numbered releases build only
`aarch64-apple-darwin`; the last Intel Nightly stays installed but receives no
further updates. Shipping is kept light before 1.0: the merge queue is the one
full CI, every merge publishes the Nightly once that queue run has passed for
the exact commit, and a numbered release waits only for the maintainer's
approval.

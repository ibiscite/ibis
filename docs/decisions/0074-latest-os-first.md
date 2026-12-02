# 0074 A narrow support window, the latest systems first

**Decided** 2026-12-02 by the maintainer. It orders testing effort under
[0072](0072-standards-and-reliability-first.md)'s reliability work and
[0073](0073-milestones-and-zotero-documents.md)'s milestones, and replaces the
macOS 15 minimum of [0065](0065-one-warm-engine-thin-shells.md) and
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

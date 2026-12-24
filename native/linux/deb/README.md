# Native Linux Debian packages

The Release workflow installs the Debian archive into an isolated root,
opens it through the desktop launcher and verifies that a citation can be
copied and pasted into a blank editor on X11 before uploading the archive.
You can run the same check locally.

## Local Nightly candidate

Build on Ubuntu 26.04 LTS. The package needs GNOME 50's GTK 4.22 and
libadwaita 1.9 or newer. Use the same Nightly version and commit for the
shell and the adjacent CLI. From the repository root, run these commands with
`cargo-about` on `PATH`.

```sh
export IBIS_TEST_PACKAGE=1 # It opens test profiles only. A distributor sets IBIS_PACKAGER=NAME instead.
export IBIS_BUILD_COMMIT="$(git rev-parse HEAD)"
export IBIS_VERSION="0.3.14-nightly.20261207000000+$(printf '%.7s' "$IBIS_BUILD_COMMIT")"
cargo fetch --locked
cargo fetch --locked --manifest-path native/linux/Cargo.toml
cargo build --locked -p ibis
cargo build --locked --manifest-path native/linux/Cargo.toml --features nightly
python3 native/linux/deb/notices.py "$PWD" /tmp/ibis-gtk-notices
bash native/linux/deb/build.sh --nightly target/debug /tmp/ibis-gtk-notices /tmp/Ibis-Linux-x64.deb
bash native/linux/deb/check.sh /tmp/Ibis-Linux-x64.deb /tmp/ibis-gtk-nightly-evidence "$IBIS_VERSION"
```

The package scripts need `dpkg-dev`, `fakeroot`, `desktop-file-utils` and
`libgtk-3-bin` in addition to the [GTK build and X11 test tools](../README.md#build-and-verify).

The archive uses the `ibis-nightly` Debian package name. Test installation in
a disposable machine to keep the currently installed package available. The
installed desktop file and GTK application use the same Nightly ID. **Ibis
Nightly** opens the BibTeX library and default citation format already saved for
Linux Nightly. On a new profile or when a library file is missing, use
**Choose Library…** to select a BibTeX file. Choosing a replacement saves it in
the same Nightly settings. The copy action writes the selected citation to the
desktop clipboard.

Start typing in the header search field. Use Up and Down to choose a result.
The result shows its author and source when available, with the date at the
trailing edge. Undated references leave that space blank.

Open **Settings** from the picker menu or press Ctrl+, and choose **Library**.
The saved library appears beside **Choose Library…**. Ibis checks the selected
file before replacing the saved source. A cancelled or unreadable choice keeps
the current library. If the saved file moves, use **Find…** to locate it.
**General** shows the available desktop shortcut and how Enter copies a
citation.

To qualify an upgrade, install the published Linux Nightly Debian package in
the disposable environment and save an invented library and a non-default
format. Install the candidate over it, then verify that opening Ibis Nightly
uses both choices on the first launch. Compare the displayed and copied
citation and verify that the settings file is unchanged.

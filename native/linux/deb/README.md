# Native Linux Debian packages

On Ubuntu 26.04 x64, download `Ibis-Linux-x64.deb` from
[Ibis Nightly](https://github.com/ibiscite/ibis/releases/tag/nightly) and run
`sudo apt install ./Ibis-Linux-x64.deb`. Open **Ibis Nightly** from the
launcher. Its command line is `/usr/lib/ibis-nightly/ibis`. Install the latest
.deb the same way to update.

Build the native GTK picker and matching CLI from the same Ibis checkout on
the Ubuntu system that will build the package. The development archive has a distinct
Debian package and desktop ID. Its menu entry can open a BibTeX file. The
launcher uses the `ibis` beside it in the package's private library directory.

Generate the notices from the same source checkout using the repository's
`cargo-about` tool and licensing policy. The builder uses `dpkg-dev` to derive
runtime dependencies from both executables.

```sh
export CARGO_TARGET_DIR="$PWD/target"
cargo fetch --locked
cargo fetch --locked --manifest-path native/linux/Cargo.toml
cargo build --locked -p ibis
cargo build --locked --manifest-path native/linux/Cargo.toml
python3 native/linux/deb/notices.py . /tmp/ibis-gtk-notices
bash native/linux/deb/build.sh target/debug /tmp/ibis-gtk-notices /tmp/ibis-gtk-dev.deb
```

Drive the package on Ubuntu with `fakeroot`, `desktop-file-utils`, GTK's
`gtk-launch`, Xvfb, Xauth, Openbox, xdotool, xclip, ImageMagick and
`python3-pyatspi`. The check installs into a disposable dpkg root, launches the
installed desktop entry by ID on the host's GTK stack, reads the X11 clipboard,
and removes the package. It runs the bundled CLI on an invented library and
saves a screenshot of the picker.

```sh
bash native/linux/deb/check.sh /tmp/ibis-gtk-dev.deb /tmp/ibis-gtk-evidence
```

## Local Nightly candidate

Build on Ubuntu 26.04 LTS; it needs GTK 4.14 and libadwaita 1.5 or newer. Use
the same Nightly version and commit for the shell and the adjacent CLI. Build
from the repository root after generating the notices above.

```sh
export IBIS_VERSION="$(node scripts/release-version.mjs version)+$(git rev-parse --short=7 HEAD)"
cargo build --locked -p ibis
cargo build --locked --manifest-path native/linux/Cargo.toml --features nightly
bash native/linux/deb/build.sh --nightly target/debug /tmp/ibis-gtk-notices /tmp/Ibis-Linux-x64.deb
bash native/linux/deb/check.sh /tmp/Ibis-Linux-x64.deb /tmp/ibis-gtk-nightly-evidence "$IBIS_VERSION"
```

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

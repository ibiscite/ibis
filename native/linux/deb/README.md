# Native Linux Debian packages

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
and removes the package. It saves a screenshot of the invented citation.

```sh
bash native/linux/deb/check.sh /tmp/ibis-gtk-dev.deb /tmp/ibis-gtk-evidence
```

## Local Nightly candidate

Build on Ubuntu 24.04 or newer with GTK 4.10 and libadwaita 1.4 or newer. Use
the same Nightly version and commit for the shell and the adjacent CLI. Build
from the repository root after generating the notices above.

```sh
export IBIS_VERSION="$(node scripts/update-feed.mjs version)+$(git rev-parse --short=7 HEAD)"
cargo build --locked -p ibis
cargo build --locked --manifest-path native/linux/Cargo.toml --features nightly
bash native/linux/deb/build.sh --nightly target/debug /tmp/ibis-gtk-notices /tmp/Ibis-Linux-native-Nightly.deb
bash native/linux/deb/check.sh /tmp/Ibis-Linux-native-Nightly.deb /tmp/ibis-gtk-nightly-evidence
```

The archive uses the `ibis-nightly` Debian package name. Test installation in
a disposable machine to keep the currently installed package available. The
installed desktop file and GTK application use the same Nightly ID. Launch
**Ibis Nightly**, choose **Choose Library…**, and select a BibTeX file. Ibis
saves the choice in its native Nightly profile for the next launch. If a saved
library is missing, choose a replacement in the picker. The copy action
writes the selected citation to the desktop clipboard.

To qualify an upgrade, install the published Linux Nightly Debian package in
the disposable environment, then install the candidate over it. The upgrade
preserves the previous Nightly settings file. Choose the library on the first
native launch, copy a reference, then quit and relaunch to verify the choice
was saved. Reusing the web package’s existing library, format and login
setting is a separate requirement for the public Nightly switch.

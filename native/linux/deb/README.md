# Linux development package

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

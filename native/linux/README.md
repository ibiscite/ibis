# Native Linux picker

The GTK 4/libadwaita development build opens a BibTeX library from the command
line. Type a title or author, use Up and Down to change the selected result,
and press Enter or choose **Copy Citation**. Ibis shows the engine's preview
before copying plain text. After copying, the window stays open for the next
search.

Install the GTK 4 and libadwaita development packages
(`libgtk-4-dev` and `libadwaita-1-dev` on Ubuntu). The repository build needs
GTK 4.10 or later and libadwaita 1.4 or later. From the repository root, build
both executables into the same directory:

```sh
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked -p ibis
cargo build --locked --manifest-path native/linux/Cargo.toml
IBIS_CONFIG_DIR="$(mktemp -d)" target/debug/ibis-gtk fixtures/formatted/citation-review.bib
```

The shell launches the adjacent `ibis` executable and uses the existing
private picker stream. The engine owns the library, results, highlighted item,
preview and copy ticket. GTK owns the window, focus and clipboard.

Run the X11 keyboard and clipboard check on Ubuntu with Xvfb, Openbox, xdotool,
xclip and the distribution's `python3-pyatspi` installed:

```sh
xvfb-run -a dbus-run-session -- /usr/bin/python3 native/linux/check-picker.py target/debug/ibis-gtk
```

The repository build covers search, selection and copy. The Linux Nightly
continues to use the packaged desktop app. The warm socket connection, global
shortcut, Wayland and paste qualification, and packages have separate
verification.

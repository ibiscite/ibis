# Native Linux picker

The GTK 4/libadwaita development build opens a BibTeX library from the command
line. Type a title or author, use Up and Down to change the selected result,
and press Enter or choose **Copy Citation**. Ibis shows the engine's preview
before copying plain text. After copying, the window stays open for the next
search. Use **Format** beside the preview to choose an output for the current
citation. Escape closes the format menu and returns focus to Search. After a
successful copy, the next citation uses the usual format.

Grouped results show the libraries holding the reference. Choose the source
mark to change the preview. When citation keys differ and the project's
bibliography leaves the choice open, **Choose Source…** lists each library's
exact output. Use the arrow keys to choose and Enter to copy. Escape returns
to the results.

The picker explains when automatic paste is unavailable. A library warning
takes priority over that explanation. If the engine refuses a citation, the
picker shows the reason and disables copying. Screen readers announce changed
notices and the reason when Enter cannot copy, while keyboard focus stays in
Search. Web results show the publication or access date when available. Long
dates fit in the date column, with the full date available to screen readers
and in a tooltip. The status line names the library when a search finds no
matches or a file fails to open.

Settings shows the opening shortcut, Library, and the Search field symbol.

Install the GTK 4 and libadwaita development packages
(`libgtk-4-dev` and `libadwaita-1-dev` on Ubuntu). The repository build needs
GTK 4.14 or later and libadwaita 1.4 or later. From the repository root, build
both executables into the same directory:

```sh
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked -p ibis
cargo build --locked --manifest-path native/linux/Cargo.toml
IBIS_CONFIG_DIR="$(mktemp -d)" target/debug/ibis-gtk fixtures/formatted/citation-review.bib
```

Install the GTK development desktop entry to use the Wayland GlobalShortcuts
portal. Approve **Open Ibis** in the desktop prompt. The picker shows the
assigned shortcut in the desktop's readable notation. Escape or the window
close button hides the picker. The shortcut opens it again with focus in
Search. Choose **Quit Ibis** in
the header menu or press Ctrl+Q to end the shortcut session. If the portal is
unavailable or the prompt is declined, open Ibis from the application launcher.

The shell launches the adjacent `ibis` executable and uses the existing
private picker stream. The engine owns the library, results, highlighted item,
preview and copy ticket. GTK owns the window, focus and clipboard.

Run the GTK tests and the X11 keyboard and clipboard check on Ubuntu with
Xvfb, Openbox, xdotool, xclip and the distribution's `python3-pyatspi` installed.
The decoder test reads the shell replies the first command captures into `target/shell-replies`:

```sh
cargo test --locked -p ibis --test daemon shell_replies
LC_ALL=C.UTF-8 xvfb-run -a dbus-run-session -- cargo test --locked --manifest-path native/linux/Cargo.toml -- --include-ignored
xvfb-run -a dbus-run-session -- /usr/bin/python3 native/linux/check-picker.py target/debug/ibis-gtk
```

The X11 check covers search, selection, copy, and changing one citation from
APA to Pandoc. For the Wayland shortcut,
use an active Wayland desktop session, allow the shortcut, and activate it with
another native Wayland app focused. Type in Search immediately and compare the
copied citation with the adjacent CLI's output from the same invented library.

The Linux Nightly continues to use the packaged desktop app. The warm socket
connection, automatic paste and packages have separate verification.

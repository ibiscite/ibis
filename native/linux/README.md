# Native Linux picker

The GTK picker opens a library from the command line or from **Welcome** or
**Settings › Libraries**. Choose a bibliography file, or choose **Use Zotero**
when Ibis finds Zotero. With no library and no Zotero installation, the picker
offers **Try Sample References**. Practice shows the citation in Ibis and
leaves the clipboard alone.

Type a title or author and use Up and Down to move through the results. Section
headings are available to screen readers and stay out of keyboard selection.
The footer shows the **Format** control first, then the citation preview and
the primary delivery action. Hover over a format or move focus to it to see
its preview before choosing it. Changing the format applies to one citation.
The **Share references** group comes last and uses **Copy References**, even
when automatic paste is on.

Press Shift+Enter to add the highlighted reference and continue searching.
Ctrl+Enter opens the paper. Click the preview or press Alt+Enter to edit the
citation. The reference menu
offers each added reference’s page or locator, position and removal. The
editor also shows the text before and after and the forms the current format
can write for that reference. Enter in the editor cites. Alt+Enter
or Escape closes it and returns focus to Search. Ctrl+Z undoes a draft edit and Ctrl+Shift+Z redoes it. Type
`>` to find picker commands, including **Redo**. Its fixed key also appears
in **Settings › Shortcuts**. When Ibis resumes an unfinished citation, it
shows where you left off. Choose **Start Over** from the header menu to clear
the draft.

Enter delivers the preview and hides the picker by default. Ctrl+C, with no
text selected, copies even when automatic paste is on. Enable automatic paste in
**Settings › Citing** or in Welcome’s optional setup. X11 uses XTest and
waits for the window that had focus to regain it. Wayland requests
keyboard-only Remote Desktop access and uses accessibility window-activation events to check focus. If
focus or permission is unavailable, the citation stays on the clipboard.
Wayland stores the portal’s persistent restore token beside the Ibis settings
file. **Turn On Pasting…** reopens the permission session after restarting
Ibis. The desktop may ask again if the token has expired or been revoked.

The header menu opens **About Ibis**, with the version, licence, source,
releases, issue link and **Copy Version** action. Builds made from a Git checkout
copy `version (commit)` on one line. **Start on login** in
Settings asks the Background portal to manage autostart. Ibis offers **Open
Ibis**, **Settings** and **Quit Ibis** from its status item if the desktop has a
StatusNotifierItem tray host.

GTK calls `ibis-link` directly. Each session connects to the same engine
for this installation and profile. The link starts the adjacent `ibis` when
needed and checks the user and build. The engine owns the library,
results, highlighted item, citation draft, preview and delivery ticket. GTK
owns windows, focus, clipboard and desktop integration.

## Present Ibis

Open **Help › Ibis Demo**, then choose **Present**. The window fills the
screen it is on and its text grows with it. Use the arrow keys or the scene
menu to move, and **Presenter Notes** for a cue in a window of its own. The
Demo has its own sample library and settings, and takes only the language and
appearance from yours.

## Build and verify

The app targets GNOME 50. Install GTK 4.22 or later and libadwaita 1.9 or later
development packages (`libgtk-4-dev` and `libadwaita-1-dev` on Ubuntu 26.04).
Quick Look uses `pdfinfo` and `pdftoppm` from `poppler-utils`. From the repository root,
build both executables into the repository's `target/` (set in `.cargo/config.toml`):

```sh
export CARGO_BUILD_JOBS=2
cargo fetch --locked
cargo build --locked -p ibis
cargo build --locked --manifest-path native/linux/Cargo.toml
```

Install the GTK development desktop entry for portal app identification on
Wayland. Approve **Open Ibis** in the desktop shortcut prompt. The picker shows
the assigned shortcut. Escape from an empty search or the window close button
hides the picker when the shortcut or tray is available. Use the application
launcher if the shortcut is unavailable. Choose **Quit Ibis** or press Ctrl+Q
to end the shortcut session.

Run the isolated GTK and X11 checks with Xvfb, Openbox, xdotool, xclip, gapplication, and
the distribution’s `python3-pyatspi` installed:

```sh
cargo test --locked -p ibis --test daemon shell_replies
GDK_BACKEND=x11 LC_ALL=C.UTF-8 xvfb-run -a dbus-run-session -- cargo test --locked --manifest-path native/linux/Cargo.toml -- --include-ignored --test-threads=1
xvfb-run -a dbus-run-session -- /usr/bin/python3 native/linux/check-picker.py target/debug/ibis-gtk
```

Capture the shared review states (`fixtures/review-scenarios.json`) in light
and dark for screenshot review. Install ImageMagick for `import` and
`x11-utils` for `xmessage`, the writing app used in the format chooser check.

```sh
xvfb-run -a -s '-screen 0 1600x1000x24' dbus-run-session -- /usr/bin/python3 native/linux/shots.py target/debug/ibis-gtk target/linux-shots
```

The Library check runs with `home-tidy`. For Preview, put the pinned
`libpdfium.so` next to `ibis` or set `IBIS_PDFIUM` to its path. The
`preview` check opens the invented Tidal Notebook, finds “lighthouse”
and clears Find. Pass `--only preview` to require that check on its own.

Cloud sessions run Ubuntu 24.04, whose GTK is too old for the app. There
`scripts/dev.sh build`, `smoke` and `shots` build and check the app in a GNOME 50
container (`Containerfile`) under Docker, with the host's Rust toolchain and the
app in `target/gnome50`.

Check the Wayland portal prompts, focus handoff, restored permission and tray
integration in a GNOME Wayland session with an invented library and a
disposable Ibis profile. Confirm the result headings with Orca and check
autostart with the installed launcher.

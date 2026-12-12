# Arch Linux, Omarchy and Hyprland

Ibis runs on Arch Linux and on Omarchy, the Arch setup with the Hyprland
desktop. It is the same GNOME app as on Ubuntu. Where Hyprland differs,
Ibis uses Hyprland's own ways instead of GNOME's.

## Install

The `ibis-git` package builds the app and the `ibis` command from the
newest source. Until it is in the AUR, build it from this repository:

```sh
git clone https://github.com/ibiscite/ibis
cd ibis/native/linux/arch
makepkg -si
```

It needs GTK 4.22 and libadwaita 1.9 or later, which Arch has. For reading
scanned PDFs, also install `poppler`, `tesseract` and `tesseract-data-eng`.
Omarchy already has Tesseract. Update the same way you installed it. Ibis
never updates itself here, and Settings › Updates says so.

## On Hyprland

- **Shortcut.** Hyprland keeps shortcuts in its own settings, and Ibis
  never changes them. Bind a key to run `ibis-gtk`, and that key opens
  the picker. Ibis shows the command to bind in its shortcut settings.
  On Omarchy, add the binding the way Omarchy's manual describes for your
  own key bindings.
- **Paste.** Ibis pastes into the app that was in front with `wtype`, which
  Omarchy installs. On plain Arch, install `wtype` and turn on Paste in
  Settings. Without it, Ibis copies the citation and says so. Terminals
  always get a copy.
- **The app in front.** Hyprland tells Ibis which window is in front. This
  is how Ibis picks the right format for Obsidian, LibreOffice or a LaTeX
  editor.
- **Start at login.** With no portal to ask, Ibis writes its own entry in
  `~/.config/autostart`. Omarchy's session starts that entry at login.
- **Tray.** Omarchy's bar shows the Ibis tray icon. On other Hyprland
  setups, the bar needs a tray (StatusNotifier) module.

GNOME's overview search and the GNOME shortcut prompt do not exist on
Hyprland. Everything else works as on GNOME.

With Nix on any of these, see [Nix and NixOS](nix.md). The Nix package
brings its own `wtype`.

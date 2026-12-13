# Arch Linux, Omarchy and Hyprland

Ibis runs on Arch Linux and on Omarchy, the Arch setup with the Hyprland
desktop. It is the same GTK 4 and libadwaita app as on Ubuntu.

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

- **Shortcut.** Open **Settings › Shortcuts** and copy the binding shown
  there. In the current Hyprland Lua configuration, paste it into your own
  bindings. For `ibis-git`, the Super+I binding is
  `hl.bind("SUPER + I", hl.dsp.exec_cmd("ibis-gtk"))`.
  [Hyprland bindings](https://wiki.hypr.land/configuring/core/binds/)
- **Paste.** Ibis asks Hyprland to send Ctrl+V by window address once focus
  returns to that window. If focus does not return or Hyprland refuses the
  request, Ibis copies the citation and says so. Known terminals get a copy.
- **The app in front.** Hyprland tells Ibis which window is in front. This
  is how Ibis picks the right format for Obsidian, LibreOffice or a LaTeX
  editor.
- **Start at Login.** Ibis writes its own entry in `~/.config/autostart`.
  The session must run XDG autostart entries, as Omarchy or a Hyprland
  session managed by UWSM can do.
  [UWSM autostart](https://wiki.hypr.land/useful-utilities/uwsm/#autostart)
- **Tray.** Omarchy's bar shows the Ibis tray icon. On other Hyprland
  setups, the bar needs a tray (StatusNotifier) module.

See [Linux desktops](linux-desktops.md) for the desktop test and
[Nix and NixOS](nix.md) for installing with Nix.

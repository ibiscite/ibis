# Ibis on Linux desktops

Ibis uses GTK 4 and libadwaita on GNOME, KDE Plasma and Hyprland. See
[Arch Linux and Omarchy](arch.md) for Hyprland and [Nix and NixOS](nix.md)
for the system module.

## KDE Plasma 6 on Wayland

- Open Ibis from Plasma's application launcher. In the desktop shortcut prompt,
  assign **Open Ibis**. The assigned keys appear in **Settings › Shortcuts**.
  **Change Shortcut** opens Plasma's shortcut settings.
- The System Tray hosts the Ibis icon. Check the tray's hidden items if the
  icon is tucked away.
- Enable **Paste** in **Settings › Citing** and grant keyboard access in the
  desktop prompt. Ibis uses a session-only KWin script to identify the window
  in front and releases the script on quit. It leaves KWin settings alone.
  If the script is unavailable, Ibis checks focus through AT-SPI. If it cannot
  confirm the target window, it leaves the citation on the clipboard.
- **Start at Login** uses the Background portal or Ibis's own autostart entry
  if the portal is unavailable.

## Desktop checks

Run [release test sections 1 and 2](release-test.md#1-install-and-first-run)
with invented data in dedicated Wayland sessions. Use an Ubuntu 26.04 Plasma
container or VM, an Arch Hyprland container or VM with a Waybar tray, and a
NixOS 26.05 KVM host for the [NixOS checks](nix.md#develop-with-nix).

The picker check takes the installed or development binary, with `ibis` beside
it. Start it inside the Wayland session with AT-SPI bindings for Python and
`wl-paste` from wl-clipboard 2.3 or newer. Plasma also needs `ydotool` with its
daemon running. Hyprland needs `wtype` and the binding from Ibis's Settings.

```sh
python3 native/linux/check-picker.py /path/to/ibis-gtk --desktop kde --shortcut Meta+Shift+Y --paste
python3 native/linux/check-picker.py /path/to/ibis-gtk --desktop hyprland --paste
```

Assign the exact Plasma chord in the shortcut prompt and grant keyboard access
when asked. Use `--shortcut` on Hyprland if you chose a different chord from
Super+I. The check uses an isolated Ibis profile, verifies Search focus on the
first shortcut press and focus restoration after Escape, and reads text and
HTML from the clipboard after the picker hides. With `--paste` it also checks
delivery to an invented editor.

- Check that the shortcut survives restarting Ibis. On Plasma, try **Change
  Shortcut**. On Hyprland, check the copied binding matches the displayed line.
- Open the picker with the pointer on each output. Check centring and focus
  before typing, and verify that Hyprland floats the picker.
- In Kate, LibreOffice Writer and Obsidian, check the detected formats, paste
  at the cursor and rich-text paste where the editor accepts it. Try a second
  window of the same app, a closed target and a denied keyboard grant. Check
  the copy notice and clipboard when paste is refused. In a terminal, check
  that Return copies without sending keys to the shell.
- Turn **Start at Login** on and off across fresh desktop logins.
- Capture the picker, Settings and tray in light and dark at
  `/mnt/project-files/design-polish/linux-desktops/`, or in the machine's test
  kit. Compare with the GNOME captures, including the system accent, font,
  window-button layout and tray icon at 22–24 px. Keep containers and VMs
  under the test kit and record their versions and launch commands in its README.

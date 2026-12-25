# Nix and NixOS

The flake builds Ibis from source for NixOS and any Linux with Nix, and the
command line for Apple silicon Macs. It follows `main`, so it has the newest
changes before a release.

| Package | What it is | Systems |
| --- | --- | --- |
| `ibis-desktop` (default on Linux) | The GTK app, with the `ibis` command | `x86_64-linux`, `aarch64-linux` |
| `ibis` | The `ibis` command and its shell completions | Linux, `aarch64-darwin` |

Try it, or add it to your profile (Nix with `nix-command` and `flakes` on):

```sh
nix run github:ibiscite/ibis
nix profile add github:ibiscite/ibis
```

The first build compiles Ibis and takes a while.

## NixOS

Add Ibis to your system flake and turn it on:

```nix
{
  inputs.ibis.url = "github:ibiscite/ibis";
  inputs.ibis.inputs.nixpkgs.follows = "nixpkgs";

  outputs = { nixpkgs, ibis, ... }: {
    nixosConfigurations.HOST = nixpkgs.lib.nixosSystem {
      modules = [
        ./configuration.nix
        ibis.nixosModules.default
        { programs.ibis.enable = true; }
      ];
    };
  };
}
```

`programs.ibis.enable` installs the app and the command for everyone and
registers GNOME's search provider. Enable GNOME, Plasma 6 or Hyprland with your
NixOS 26.05 desktop module, which supplies the session and its portals. Set
`programs.ibis.package` to `ibis.packages.${system}.ibis` for the command alone.
With Home Manager, put either package in `home.packages`.

Update with `nix flake update ibis` and rebuild. Ibis never updates itself
when Nix installed it: **Settings › General › Updates** says so.

## What the package adds

- **Reading scanned PDFs.** Poppler and Tesseract (English, Arabic, Chinese,
  Japanese and Spanish) are built in. Build with
  `ibis.override { withOcr = false; }` to leave them out, or set
  `ocrLanguages` for other Tesseract languages.
- **Your other apps.** Ibis finds Zotero, LibreOffice, Obsidian and the
  other apps you cite into whether they come from nixpkgs, Flatpak or a
  vendor download. Zotero's data stays in `~/Zotero` as usual. Word is not
  available on Linux.
- **Paste and shortcuts.** GNOME and Plasma use their desktop portals. On
  Hyprland, add the shortcut shown in Ibis's Settings. Ibis uses Hyprland's
  compositor socket for paste. See [Linux desktops](linux-desktops.md).
- **Tray.** Plasma has a built-in StatusNotifier host. GNOME needs an extension
  such as AppIndicator. Hyprland needs a host such as Waybar's tray module.

## Develop with Nix

`nix develop` gives rustup (which reads `rust-toolchain.toml`), the GTK and
libadwaita headers, Node, Python and the Linux app's checks. Then follow the
[guide](../GUIDE.md). On a Linux host with KVM, `nix flake check -L` builds the
packages and runs the NixOS checks. The GNOME, Plasma and Hyprland Wayland VMs
each open the picker, register Ibis in a real tray and cite an invented library.
The X11 VM also checks the packaged PDF page reader. Run one VM at a time on a
shared host. Substitute `nixos-plasma6`, `nixos-hyprland` or `nixos` for the
check name as needed.

```sh
nix build .#checks.x86_64-linux.nixos-gnome -L
```

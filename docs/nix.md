# Nix and NixOS

The flake builds Ibis from source for NixOS and any Linux with Nix, and the
command line for Apple silicon Macs. It follows `main`, so it has the newest
changes before a release.

| Package | What it is | Systems |
| --- | --- | --- |
| `ibis-desktop` (default on Linux) | The GNOME app, with the `ibis` command | `x86_64-linux`, `aarch64-linux` |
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
registers GNOME's search provider. It changes nothing else: GNOME still
asks before Ibis starts at login, pastes or takes a shortcut. Set
`programs.ibis.package` to `ibis.packages.${system}.ibis` for the command
alone. With Home Manager, put either package in `home.packages`.

Update with `nix flake update ibis` and rebuild. Ibis never updates itself
when Nix installed it: **Settings › Updates** says so.

## What the package adds

- **Reading scanned PDFs.** Poppler and Tesseract (English, Arabic, Chinese,
  Japanese and Spanish) are built in. Build with
  `ibis.override { withOcr = false; }` to leave them out, or set
  `ocrLanguages` for other Tesseract languages.
- **Your other apps.** Ibis finds Zotero, LibreOffice, Obsidian and the
  other apps you cite into whether they come from nixpkgs, Flatpak or a
  vendor download. Zotero's data stays in `~/Zotero` as usual. Word is not
  available on Linux.
- **Paste, shortcut and tray.** These go through the desktop portals, as on
  any GNOME. The tray needs a StatusNotifier host, such as the AppIndicator
  extension.

## Develop with Nix

`nix develop` gives rustup (which reads `rust-toolchain.toml`), the GTK and
libadwaita headers, Node, Python and the Linux app's checks. Then follow the
[guide](../GUIDE.md). `nix flake check` builds both packages and runs a
NixOS machine that installs Ibis with the module, searches and cites an
invented library, reads a PDF page, and opens the app.

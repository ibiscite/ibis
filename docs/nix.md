# Install with Nix

Enable Nix's `nix-command` and `flakes` features. Packages build from source;
the first build can take a while.

| Package | Program | Systems |
| --- | --- | --- |
| `ibis` (default) | `ibis` command line | `x86_64-linux`, `aarch64-linux`, `x86_64-darwin`, `aarch64-darwin` |

Run the CLI or add it to your profile:

```sh
nix run github:ibiscite/ibis -- --help
nix profile add github:ibiscite/ibis
```

The default package is the CLI on every supported system. Explicitly selecting
`#ibis` gives the same package, including Bash, Zsh and Fish completions. It
works without the desktop app; see the [CLI reference](cli.md).

On Windows and Linux, [Ibis Nightly](https://github.com/ibiscite/ibis/releases/tag/nightly) has the native apps and [Ibis 0.3.13](https://github.com/ibiscite/ibis/releases/tag/v0.3.13) the newest numbered release.

## Which version is this?

`github:ibiscite/ibis` selects current `main`, including unreleased changes.
It does not follow the Stable or Nightly binary download feed. `nix profile
list` shows the locked application commit; several development commits can
declare the same Ibis version.

To select an exact source revision, use `github:ibiscite/ibis/COMMIT#ibis`.
Choose a revision that contains the flake.

Nixpkgs is pinned directly in `flake.nix` to the nixos-26.05 commit
`ac588ef1c914865dad517b337ea0eb9694a4021c`. The restored, outdated
`flake.lock` is omitted: CI runs `nix flake lock` and saves the generated lock
as an artifact. Resolving the input always selects that exact nixpkgs commit,
so it cannot drift with the channel. A consumer's configuration lock pins
Ibis's source commit as well. No `narHash` is guessed or copied from another
revision.

For a profile installation, use `nix profile list` to find its name, then
`nix profile upgrade NAME`.

## NixOS and Home Manager

Add `inputs.ibis.url = "github:ibiscite/ibis";` to your configuration flake.
Pass `inputs` to NixOS through `specialArgs`, or to Home Manager through
`extraSpecialArgs`. In a NixOS module:

```nix
{ inputs, pkgs, ... }:
let ibis = inputs.ibis.packages.${pkgs.stdenv.hostPlatform.system};
in {
  environment.systemPackages = [ ibis.ibis ];
}
```

For Home Manager, use the same expression in `home.packages`. Update with
`nix flake update ibis`, then rebuild your configuration.

## Build and CI

From a checkout:

```sh
nix flake lock
nix build .#ibis
./result/bin/ibis --version
```

The CLI uses `rustPlatform.buildRustPackage` with `Cargo.lock`.
The [Nix workflow](../.github/workflows/nix.yml) builds and runs it on Ubuntu
and macOS after relevant merges and on the weekly schedule.

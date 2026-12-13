{
  description = "Ibis: find and cite references from anywhere";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs =
    { self, nixpkgs }:
    let
      inherit (nixpkgs) lib;
      linux = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      systems = linux ++ [ "aarch64-darwin" ];
      forAll = names: f: lib.genAttrs names (system: f nixpkgs.legacyPackages.${system});
    in
    {
      overlays.default = final: _: {
        ibis = final.callPackage ./nix/cli.nix { };
        ibis-desktop = final.callPackage ./nix/desktop.nix { };
      };

      packages = forAll systems (
        pkgs:
        let
          ibis = pkgs.callPackage ./nix/cli.nix { };
          ours = {
            inherit ibis;
            ibis-desktop = pkgs.callPackage ./nix/desktop.nix { inherit ibis; };
          };
        in
        {
          inherit (ours) ibis;
          default = if pkgs.stdenv.hostPlatform.isLinux then ours.ibis-desktop else ours.ibis;
        }
        // lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux { inherit (ours) ibis-desktop; }
      );

      nixosModules.default = import ./nix/module.nix self;

      devShells = forAll systems (pkgs: {
        default = import ./nix/shell.nix { inherit pkgs; };
      });

      checks = forAll linux (pkgs: {
        nixos = import ./nix/test.nix { inherit self pkgs; };
        nixos-gnome = import ./nix/test-gnome.nix { inherit self pkgs; };
        nixos-plasma6 = import ./nix/test-plasma6.nix { inherit self pkgs; };
        nixos-hyprland = import ./nix/test-hyprland.nix { inherit self pkgs; };
      });

      formatter = forAll systems (pkgs: pkgs.nixfmt);
    };
}

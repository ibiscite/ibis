# A NixOS machine with `programs.ibis.enable`: the command searches and
# cites an invented library, reads a PDF page with the Nix-built Poppler and
# Tesseract, says Nix updates it, and the GNOME app opens on a desktop.
# Run with `nix build .#checks.x86_64-linux.nixos -L`.
{
  self,
  pkgs,
  package ? self.packages.${pkgs.stdenv.hostPlatform.system}.ibis-desktop,
}:
let
  library = pkgs.writeText "invented.bib" ''
    @article{Taylor2026,
      author = {Taylor, Ada and Ruiz, Ben},
      title = {Synthetic signals in invented tides},
      journal = {Journal of Made-Up Results},
      year = {2026}
    }
  '';
  # One page that says INVENTED TIDES, for the page helper to read.
  page = pkgs.runCommand "page.pdf" { nativeBuildInputs = [ pkgs.python3 ]; } ''
    python3 ${./test-page.py} $out
  '';
in
pkgs.testers.runNixOSTest {
  name = "ibis";
  nodes.machine =
    { modulesPath, ... }:
    {
      imports = [
        self.nixosModules.default
        "${modulesPath}/../tests/common/user-account.nix"
        "${modulesPath}/../tests/common/x11.nix"
      ];
      programs.ibis = {
        enable = true;
        inherit package;
      };
      test-support.displayManager.auto.user = "alice";
      environment.systemPackages = [ pkgs.xdotool ];
      virtualisation.memorySize = 3072;
    };

  testScript = ''
    machine.wait_for_unit("multi-user.target")

    with subtest("the command searches and cites an invented library"):
        machine.succeed("ibis --version")
        machine.succeed("su - alice -c 'ibis search tides --keys --file ${library}' | grep -x Taylor2026")
        cited = machine.succeed("su - alice -c 'ibis cite Taylor2026 --format pandoc --file ${library}'")
        assert "@Taylor2026" in cited, cited

    with subtest("the page helper reads a page with no environment, as the engine starts it"):
        helper = machine.succeed("dirname $(readlink -f $(command -v ibis))").strip() + "/IbisOCR"
        read = machine.succeed(f"env -i {helper} 1 < ${page}")
        assert "INVENTED" in read.upper(), read

    with subtest("Nix, not Ibis, updates this copy"):
        report = machine.succeed("su - alice -c 'ibis doctor --file ${library}'")
        assert "Nix keeps Ibis up to date" in report, report

    with subtest("the desktop finds the app, its icon and search provider"):
        machine.succeed("test -e /run/current-system/sw/share/applications/org.ibiscite.Ibis.Development.desktop")
        machine.succeed("test -e /run/current-system/sw/share/icons/hicolor/512x512/apps/org.ibiscite.Ibis.Development.png")
        machine.succeed("grep -q 'Exec=/nix/store/.*/bin/ibis-gtk' /run/current-system/sw/share/dbus-1/services/org.ibiscite.Ibis.Development.service")

    with subtest("the GNOME app opens"):
        machine.wait_for_x()
        machine.succeed("su - alice -c 'DISPLAY=:0 GSK_RENDERER=cairo ibis-gtk >&2 &'")
        machine.wait_until_succeeds("su - alice -c 'DISPLAY=:0 xdotool search --name Ibis'", timeout=600)
        machine.sleep(10)
        machine.screenshot("ibis")
  '';
}

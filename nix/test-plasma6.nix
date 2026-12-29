{ self, pkgs }:
import ./test-wayland.nix {
  inherit self pkgs;
  name = "plasma6";
  desktop = {
    services.desktopManager.plasma6.enable = true;
    services.displayManager = {
      plasma-login-manager.enable = true;
      defaultSession = "plasma";
      autoLogin = {
        enable = true;
        user = "alice";
      };
    };
  };
  session = "export KDE_SESSION_VERSION=6";
  # Nix wraps the programs, so their processes have other names.
  ready = "busctl --user status org.kde.plasmashell && busctl --user status org.kde.KWin";
  picker = ''${pkgs.kdotool}/bin/kdotool search --name "^Ibis$" | grep -q .'';
}

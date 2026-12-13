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
  ready = "pgrep -x plasmashell && pgrep -x kwin_wayland";
  picker = ''${pkgs.kdotool}/bin/kdotool search --name "^Ibis$" | grep -q .'';
}

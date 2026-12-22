{ self, pkgs }:
let
  bar = pkgs.writeText "ibis-waybar.json" (builtins.toJSON { modules-right = [ "tray" ]; });
in
import ./test-wayland.nix {
  inherit self pkgs;
  name = "hyprland";
  desktop = {
    programs.hyprland.enable = true;
    services.getty.autologinUser = "alice";
    programs.bash.loginShellInit = ''
      if [ "$(tty)" = /dev/tty1 ]; then
        exec start-hyprland
      fi
    '';
  };
  # The test driver's login shell wasn't started by the compositor.
  session = ''
    for socket in "$XDG_RUNTIME_DIR"/hypr/*/.socket.sock; do
      if [ -S "$socket" ]; then
        export HYPRLAND_INSTANCE_SIGNATURE=$(basename "$(dirname "$socket")")
        break
      fi
    done
  '';
  ready = "hyprctl monitors -j | ${pkgs.jq}/bin/jq -e 'length > 0'";
  tray = "${pkgs.waybar}/bin/waybar -c ${bar}";
  picker = ''
    hyprctl clients -j | ${pkgs.jq}/bin/jq -e 'any(.[]; .mapped and .title == "Ibis" and (.xwayland | not))'
  '';
}

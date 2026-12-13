{ self, pkgs }:
let
  # Use the same test-only Shell inspection as the upstream GNOME VM test.
  shellEval = "gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval";
in
import ./test-wayland.nix {
  inherit self pkgs;
  name = "gnome";
  desktop = {
    services.displayManager = {
      gdm.enable = true;
      autoLogin = {
        enable = true;
        user = "alice";
      };
    };
    services.desktopManager.gnome = {
      enable = true;
      extraGSettingsOverrides = ''
        [org.gnome.shell]
        enabled-extensions=['appindicatorsupport@rgcjonas.gmail.com']
      '';
    };
    environment.systemPackages = [ pkgs.gnomeExtensions.appindicator ];
    systemd.user.services."org.gnome.Shell@".serviceConfig.ExecStart = [
      ""
      "${pkgs.gnome-shell}/bin/gnome-shell --unsafe-mode"
    ];
  };
  ready = ''${shellEval} 'Main.layoutManager._startingUp' | grep -F "(true, 'false')"'';
  beforePicker = ''machine.send_key("esc")'';
  picker = ''
    ${shellEval} 'global.get_window_actors().some(actor => actor.meta_window.get_title() === "Ibis" && actor.visible)' \
      | grep -F "(true, 'true')"
  '';
}

# `programs.ibis.enable = true;` installs the GNOME app and the `ibis`
# command for everyone. Nothing else on the system changes: the desktop
# asks before Ibis starts at login, pastes or takes a shortcut.
self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.ibis;
in
{
  options.programs.ibis = {
    enable = lib.mkEnableOption "Ibis, which finds and cites references from anywhere";
    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.ibis-desktop;
      defaultText = lib.literalExpression "ibis.packages.\${system}.ibis-desktop";
      description = "The Ibis package: `ibis-desktop` for the app and command, or `ibis` for the command alone.";
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];
    # GNOME Shell's search provider and the D-Bus service it starts.
    services.dbus.packages = [ cfg.package ];
  };
}

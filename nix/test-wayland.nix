# A real session and StatusNotifier host. Only the test machine chooses a desktop.
{
  self,
  pkgs,
  name,
  desktop,
  beforePicker ? "",
  session ? "",
  ready,
  tray ? null,
  picker,
}:
let
  id = "org.ibiscite.Ibis.Development";
  watcher = "org.kde.StatusNotifierWatcher /StatusNotifierWatcher org.kde.StatusNotifierWatcher";
  # Run commands on Alice's bus and Wayland socket, including the GApplication
  # and the tray, which register on separate connections.
  asUser = pkgs.writeShellScript "ibis-session" ''
    export XDG_RUNTIME_DIR=/run/user/$(id -u)
    export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
    export IBIS_TEST_PROFILE=1 GDK_BACKEND=wayland GSK_RENDERER=cairo
    for socket in "$XDG_RUNTIME_DIR"/wayland-*; do
      if [ -S "$socket" ]; then
        export WAYLAND_DISPLAY="$(basename "$socket")"
        break
      fi
    done
    ${session}
    exec "$@"
  '';
  checkItem = pkgs.writeShellScript "ibis-tray" ''
    items=$(busctl --user --json=short get-property ${watcher} RegisteredStatusNotifierItems)
    for item in $(echo "$items" | ${pkgs.jq}/bin/jq -r '.data[]'); do
      owner="''${item%%/*}"
      # GNOME AppIndicator separates the bus name and path with an extra @.
      owner="''${owner%@}"
      path="/''${item#*/}"
      if busctl --user get-property "$owner" "$path" org.kde.StatusNotifierItem Id | grep -Fx 's "${id}"'; then
        exit 0
      fi
    done
    exit 1
  '';
  checkReady = pkgs.writeShellScript "desktop-ready" ready;
  checkPicker = pkgs.writeShellScript "ibis-picker" picker;
in
pkgs.testers.runNixOSTest {
  name = "ibis-${name}";
  nodes.machine =
    { modulesPath, ... }:
    {
      imports = [
        self.nixosModules.default
        "${modulesPath}/../tests/common/user-account.nix"
        desktop
      ];
      programs.ibis.enable = true;
      environment.variables.LIBGL_ALWAYS_SOFTWARE = "1";
      virtualisation = {
        memorySize = 4096;
        cores = 2;
        qemu.options = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isx86 [ "-vga virtio" ];
      };
    };

  testScript = ''
    import shlex

    def alice(command: str) -> str:
        return "su - alice -c " + shlex.quote("${asUser} " + command)

    with subtest("Alice has a Wayland desktop and a tray host"):
        machine.wait_for_unit("multi-user.target")
        machine.wait_until_succeeds(alice("${checkReady}"), timeout=300)
        ${pkgs.lib.optionalString (tray != null) ''machine.succeed(alice("${tray} >&2 &"))''}
        machine.wait_until_succeeds(alice("busctl --user get-property ${watcher} IsStatusNotifierHostRegistered") + " | grep -x 'b true'")

    with subtest("the CLI cites the invented library"):
        cited = machine.succeed(alice("ibis cite Taylor2026 --format pandoc --file ${./invented.bib}"))
        assert "@Taylor2026" in cited, cited

    with subtest("Ibis starts and registers its own tray item"):
        ${beforePicker}
        machine.succeed(alice("ibis-gtk ${./invented.bib} >&2 &"))
        machine.wait_until_succeeds(alice("busctl --user --auto-start=no call ${id} /org/ibiscite/Ibis/Development org.freedesktop.DBus.Peer Ping"))
        machine.wait_until_succeeds(alice("${checkItem}"))

    with subtest("the picker opens on ${name}"):
        machine.wait_until_succeeds(alice("${checkPicker}"), timeout=300)
        machine.screenshot("ibis-${name}")
  '';
}

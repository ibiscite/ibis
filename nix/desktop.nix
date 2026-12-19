# The GTK 4 and libadwaita app with the `ibis` command beside it.
{
  lib,
  rustPlatform,
  symlinkJoin,
  pkg-config,
  wrapGAppsHook4,
  desktop-file-utils,
  glib,
  gtk4,
  libadwaita,
  poppler-utils,
  ibis,
}:
let
  id = "org.ibiscite.Ibis.Development";
in
rustPlatform.buildRustPackage {
  pname = "ibis-desktop";
  inherit (ibis) version src;

  # The app is its own workspace. Its engine's build script also reads the
  # main workspace's lock, so both sets of crates are vendored.
  buildAndTestSubdir = "native/linux";
  cargoRoot = "native/linux";
  cargoDeps = symlinkJoin {
    # importCargoLock's Cargo config names this folder.
    name = "cargo-vendor-dir";
    paths = [
      (rustPlatform.importCargoLock { lockFile = ../native/linux/Cargo.lock; })
      (rustPlatform.importCargoLock { lockFile = ../Cargo.lock; })
    ];
  };

  env = ibis.passthru.env // {
    IBIS_TOOL_PATH = ibis.passthru.env.IBIS_TOOL_PATH or (lib.makeBinPath [ poppler-utils ]);
  };
  # The engine's build script runs `cargo metadata` for its licence list,
  # which needs a writable Cargo home inside the build sandbox.
  preBuild = "export CARGO_HOME=$TMPDIR/cargo-home";
  doCheck = false;

  nativeBuildInputs = [
    pkg-config
    glib
    wrapGAppsHook4
    desktop-file-utils
  ];
  buildInputs = [
    gtk4
    libadwaita
  ];

  # The app starts the `ibis` beside it, which finds its page helper beside
  # itself, so the command's own folder is linked in whole.
  dontWrapGApps = true;
  postInstall = ''
    mkdir -p $out/libexec/ibis
    mv $out/bin/ibis-gtk $out/libexec/ibis/
    ln -s ${ibis}/libexec/ibis/{ibis,IbisOCR,libpdfium.so,notices} $out/libexec/ibis/
    ln -s ${ibis}/bin/ibis $out/bin/ibis
    cp -rs --no-preserve=mode ${ibis}/share $out/

    install -Dm644 native/linux/deb/${id}.desktop $out/share/applications/${id}.desktop
    desktop-file-edit --set-comment "Find and cite references from anywhere" \
      $out/share/applications/${id}.desktop
    install -Dm644 brand/exports/png/ibis-app-icon-512.png \
      $out/share/icons/hicolor/512x512/apps/${id}.png
    install -Dm644 native/linux/ibis-mark-symbolic.svg \
      $out/share/icons/hicolor/scalable/status/${id}-symbolic.svg

    # GNOME Shell's overview searches the chosen libraries, and D-Bus starts
    # Ibis for a search when it is not running (system_search.rs).
    install -Dm644 /dev/stdin $out/share/gnome-shell/search-providers/${id}.search-provider.ini <<EOF
    [Shell Search Provider]
    DesktopId=${id}.desktop
    BusName=${id}
    ObjectPath=/${lib.replaceStrings [ "." ] [ "/" ] id}/search
    Version=2
    EOF
    install -Dm644 /dev/stdin $out/share/dbus-1/services/${id}.service <<EOF
    [D-BUS Service]
    Name=${id}
    Exec=$out/bin/ibis-gtk --gapplication-service
    EOF
  '';

  postFixup = ''
    wrapGApp $out/libexec/ibis/ibis-gtk
    ln -s ../libexec/ibis/ibis-gtk $out/bin/ibis-gtk
  '';

  meta = ibis.meta // {
    description = "Find and cite references from anywhere, in a GTK app";
    mainProgram = "ibis-gtk";
    platforms = lib.filter (lib.hasSuffix "-linux") ibis.meta.platforms;
  };
}

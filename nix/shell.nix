# `nix develop`: the toolchain from rust-toolchain.toml comes from rustup;
# this adds what the Linux app, its checks and the scripts need.
{ pkgs }:
pkgs.mkShell {
  # rustup's linker leaves no Nix library path in the app, so its tests and
  # debug runs find GTK through this.
  LD_LIBRARY_PATH = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux (
    pkgs.lib.makeLibraryPath (
      with pkgs;
      [
        gtk4
        libadwaita
        glib
        graphene
        pango
        harfbuzz
        cairo
        gdk-pixbuf
        vulkan-loader
      ]
    )
  );
  packages =
    with pkgs;
    [
      rustup
      cargo-nextest
      nodejs_26
      python3
      pkg-config
      git
    ]
    ++ lib.optionals stdenv.hostPlatform.isLinux [
      gtk4
      libadwaita
      glib
      xvfb-run
      dbus
      openbox
      xdotool
      xclip
      poppler-utils
      (tesseract.override { enableLanguages = [ "eng" ]; })
      (python3.withPackages (p: [
        p.pyatspi
        p.pygobject3
      ]))
    ];
}

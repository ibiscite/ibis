# The `ibis` command, its page helper and shell completions.
{
  lib,
  stdenv,
  rustPlatform,
  installShellFiles,
  fetchurl,
  python3,
  poppler-utils,
  tesseract,
  # Read scanned PDF pages. Off leaves the helper looking only in the
  # system's own folders, as it does on other distributions.
  withOcr ? stdenv.hostPlatform.isLinux,
  # Tesseract data for English and the languages Ibis speaks.
  ocrLanguages ? [
    "eng"
    "osd"
    "ara"
    "spa"
    "jpn"
    "chi_sim"
  ],
}:
let
  # The programs Ibis runs, found by their store paths: Poppler and
  # Tesseract read PDF pages.
  tools = lib.optionals withOcr [
    poppler-utils
    (tesseract.override { enableLanguages = ocrLanguages; })
  ];
  pin = builtins.fromJSON (builtins.readFile ../scripts/pdfium.json);
  host = stdenv.hostPlatform;
  system = if host.isDarwin then "mac" else if host.isMusl then "linux-musl" else "linux";
  arch = if host.isAarch64 then "arm64" else "x64";
  target = "${system}-${arch}";
  pdfium = fetchurl {
    url = "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F${pin.build}/pdfium-${target}.tgz";
    sha256 = pin.sha256.${target};
  };
  pdfiumName = if host.isDarwin then "libpdfium.dylib" else "libpdfium.so";
  # Nix updates this copy, so Ibis never offers to update itself.
  env = {
    IBIS_PACKAGER = "Nix";
  }
  // lib.optionalAttrs (tools != [ ]) { IBIS_TOOL_PATH = lib.makeBinPath tools; };
in
rustPlatform.buildRustPackage {
  pname = "ibis";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;
  src = import ./source.nix { inherit lib; };
  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = [
    "--package"
    "ibis"
  ];

  inherit env;
  # The engine's build script runs `cargo metadata` for its licence list,
  # which needs a writable Cargo home inside the build sandbox.
  preBuild = "export CARGO_HOME=$TMPDIR/cargo-home";

  # The tests start daemons, sockets and child processes and need a home
  # folder; CI runs them on every pull request.
  doCheck = false;

  nativeBuildInputs = [ installShellFiles python3 ];

  # The page helper sits beside the program it serves, out of PATH.
  postInstall = ''
    mkdir -p $out/libexec/ibis
    mv $out/bin/ibis $out/bin/IbisOCR $out/libexec/ibis/
    ln -s ../libexec/ibis/ibis $out/bin/ibis
  ''
  + lib.optionalString (builtins.hasAttr target pin.sha256) ''
    mkdir -p "$TMPDIR/pdfium"
    tar xf ${pdfium} -C "$TMPDIR/pdfium"
    install -m755 "$TMPDIR/pdfium/lib/${pdfiumName}" "$out/libexec/ibis/${pdfiumName}"
    python3 scripts/native-licences.py pdfium "$out/libexec/ibis/notices" "$TMPDIR/pdfium"
  ''
  + lib.optionalString (stdenv.buildPlatform.canExecute stdenv.hostPlatform) ''
    installShellCompletion --cmd ibis \
      --bash <($out/bin/ibis completions bash) \
      --zsh <($out/bin/ibis completions zsh) \
      --fish <($out/bin/ibis completions fish)
  '';

  passthru = { inherit env tools; };

  meta = {
    description = "Search reference libraries and prepare citations from the command line";
    homepage = "https://ibiscite.org";
    license = lib.licenses.agpl3Plus;
    mainProgram = "ibis";
    platforms = lib.platforms.linux ++ [ "aarch64-darwin" ];
  };
}

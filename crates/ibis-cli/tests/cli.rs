//! The Mac toggle test substitutes a disposable Launch Services command.

#[cfg(target_os = "macos")]
#[test]
fn bundled_native_toggle_opens_a_private_request_for_its_app() {
    use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

    let fixture = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    // The app reports its own path with symlinks resolved (/var is /private/var).
    let root = &fixture.path().canonicalize().unwrap_or_else(|error| panic!("{error}"));
    let open = root.join("open");
    fs::write(
        &open,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$TMPDIR/args\"\n[ \"$#\" -eq 4 ] && printf 'ibis toggle\\n' > \"$4\"\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    fs::set_permissions(&open, fs::Permissions::from_mode(0o700)).unwrap_or_else(|error| panic!("{error}"));
    let app = root.join("Invented Ibis.app");
    let macos = app.join("Contents/MacOS");
    fs::create_dir_all(&macos).unwrap_or_else(|error| panic!("{error}"));
    fs::write(macos.join("IbisNative"), b"").unwrap_or_else(|error| panic!("{error}"));
    let standalone = Path::new(env!("CARGO_BIN_EXE_ibis"));
    let bundled = macos.join("ibis");
    fs::copy(standalone, &bundled).unwrap_or_else(|error| panic!("{error}"));

    let output = Command::new(bundled)
        .env("PATH", root)
        .env("TMPDIR", root)
        .args(["toggle", "--json"])
        .output()
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let args = fs::read_to_string(root.join("args")).unwrap_or_else(|error| panic!("{error}"));
    let args: Vec<_> = args.lines().collect();
    assert_eq!(&args[..3], ["-g", "-a", app.to_string_lossy().as_ref()]);
    let receipt = Path::new(args[3]);
    assert_eq!(receipt.parent(), Some(Path::new("/private/tmp")));
    assert!(!receipt.exists());
}

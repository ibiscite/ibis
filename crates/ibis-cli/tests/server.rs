use std::{path::Path, process::Command};

#[test]
fn python_client_proves_stdio() {
    let python = if cfg!(windows) { "python" } else { "python3" };
    let client = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stdio_client.py");
    let output = Command::new(python)
        .arg(client)
        .arg(env!("CARGO_BIN_EXE_ibis"))
        .output()
        .unwrap_or_else(|error| panic!("can’t run the stdio proof with {python}: {error}"));
    assert!(
        output.status.success(),
        "Python stdio proof exited with {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

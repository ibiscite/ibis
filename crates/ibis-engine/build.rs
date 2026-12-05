use std::{path::Path, process::Command};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if git(&["rev-parse", "--show-prefix"]).as_deref() != Some("crates/ibis-engine/") {
        println!("cargo::rustc-env=IBIS_BUILD_COMMIT=");
        return;
    }
    for name in ["HEAD", "logs/HEAD", "packed-refs"]
        .into_iter()
        .map(str::to_owned)
        .chain(git(&["symbolic-ref", "--quiet", "HEAD"]))
    {
        if let Some(path) = git(&["rev-parse", "--git-path", &name]).filter(|path| Path::new(path).is_file()) {
            println!("cargo::rerun-if-changed={path}");
        }
    }
    let commit = git(&["rev-parse", "--verify", "HEAD"]).unwrap_or_default();
    let short = commit
        .get(..7)
        .filter(|short| short.bytes().all(|byte| byte.is_ascii_hexdigit()));
    println!("cargo::rustc-env=IBIS_BUILD_COMMIT={}", short.unwrap_or_default());
}

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    output.status.success().then_some(())?;
    Some(String::from_utf8(output.stdout).ok()?.trim().to_owned())
}

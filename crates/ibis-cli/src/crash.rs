//! Local crash capture for the daemon. A panic leaves one small text file
//! beside the app's settings, which the app offers to copy into an issue.
//! Nothing is sent anywhere, and the file holds no panic message (it can quote
//! a title or a path): only the version, the system, the time, the thread and
//! where in Ibis's source the panic happened.
use std::path::{Path, PathBuf};

/// Reports kept; older ones are removed when a new one is written.
const KEEP: usize = 5;

/// The folder the app reads: kept beside the stable profile whichever build runs.
fn folder() -> Option<PathBuf> {
    ibis_engine::identity::config_dir().map(|root| root.join("com.ibiscite.ibis/crash"))
}

/// Write a report for every panic from now on, then let the previous hook run.
pub fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|at| format!("{}:{}", crate_relative(at.file()), at.line()));
        let thread = std::thread::current().name().unwrap_or("unnamed").to_owned();
        if let Some(folder) = folder() {
            let _ = write(&folder, &report(&thread, location.as_deref(), jiff::Timestamp::now()));
        }
        previous(info);
    }));
}

/// `crates/ibis-engine/src/x.rs` for a path that names a source file inside Ibis, else its file name.
fn crate_relative(file: &str) -> String {
    let normal = file.replace('\\', "/");
    match normal.find("crates/") {
        Some(start) => normal[start..].to_owned(),
        None => normal.rsplit('/').next().unwrap_or("unknown").to_owned(),
    }
}

fn report(thread: &str, location: Option<&str>, now: jiff::Timestamp) -> String {
    format!(
        "Ibis daemon panic\nversion: {}\nsystem: {}-{}\ntime: {now}\nthread: {thread}\nlocation: {}\n",
        ibis_core::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        location.unwrap_or("unknown"),
    )
}

fn write(folder: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(folder)?;
    let stamp = jiff::Timestamp::now().as_second();
    let path = folder.join(format!("panic-{stamp:012}-{}.txt", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(text.as_bytes())?;
    prune(folder)
}

fn prune(folder: &Path) -> std::io::Result<()> {
    let mut names: Vec<_> = std::fs::read_dir(folder)?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("panic-") && name.ends_with(".txt"))
        .collect();
    names.sort();
    for old in names.iter().take(names.len().saturating_sub(KEEP)) {
        let _ = std::fs::remove_file(folder.join(old));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_names_where_but_never_what() {
        let text = report(
            "worker",
            Some("crates/ibis-engine/src/x.rs:7"),
            jiff::Timestamp::UNIX_EPOCH,
        );
        assert!(text.contains("location: crates/ibis-engine/src/x.rs:7"));
        assert!(text.contains("thread: worker"));
        assert!(text.starts_with("Ibis daemon panic\nversion: "));
    }

    #[test]
    fn source_paths_are_shortened_to_the_repository() {
        assert_eq!(
            crate_relative("/Users/runner/work/ibis/ibis/crates/ibis-cli/src/a.rs"),
            "crates/ibis-cli/src/a.rs"
        );
        assert_eq!(
            crate_relative("C:\\build\\crates\\ibis-cli\\src\\a.rs"),
            "crates/ibis-cli/src/a.rs"
        );
        assert_eq!(crate_relative("/rustc/abc/library/std/src/x.rs"), "x.rs");
    }

    #[test]
    fn only_the_newest_reports_stay() {
        let folder = tempfile::tempdir().unwrap();
        for stamp in 0..8 {
            std::fs::write(folder.path().join(format!("panic-{stamp:012}-1.txt")), "x").unwrap();
        }
        std::fs::write(folder.path().join("notes.txt"), "keep").unwrap();
        prune(folder.path()).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left.len(), KEEP + 1);
        assert!(left.contains(&"notes.txt".to_owned()) && left.contains(&"panic-000000000007-1.txt".to_owned()));
        assert!(!left.contains(&"panic-000000000000-1.txt".to_owned()));
    }
}

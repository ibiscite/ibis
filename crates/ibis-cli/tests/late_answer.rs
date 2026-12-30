//! macOS can answer after the Ibis that asked has ended. The process that asked
//! for it then puts away the old file, and nothing else.
#![cfg(target_os = "macos")]

use ibis_core::contract::Fingerprint;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const OLD: &str = "@book{oak,title={Invented Oak}}\n";

fn print(text: &str) -> String {
    let print = Fingerprint::of_bytes(text.as_bytes());
    print.as_str()[print.as_str().len() - 16..].to_owned()
}

fn waiting(folder: &Path, number: u8) -> PathBuf {
    folder.join(format!(".ibis-{}-waiting-{}-{number}", print("refs.bib"), print(OLD)))
}

/// Asks without a parent, `times` at once, and returns once all have their answer.
fn asked(file: &Path, times: usize) {
    // They wait until the shell that started them is gone.
    let ask = "(sleep 1; exec \"$0\" __file_idle \"$1\") & ".repeat(times);
    // The pipe closes with the last of them, not with the shell.
    let ended = Command::new("/bin/sh")
        .args(["-c", &ask, env!("CARGO_BIN_EXE_ibis")])
        .arg(file)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(ended.status.success(), "{ended:?}");
}

#[test]
fn a_late_answer_puts_the_old_file_away_and_nothing_else() {
    let folder = tempfile::tempdir().unwrap();
    // Two at once: Ibis was started again while the first still asked.
    let old = waiting(folder.path(), 1);
    std::fs::write(&old, OLD).unwrap();
    asked(&old, 2);
    assert!(!old.exists());

    let open = waiting(folder.path(), 2);
    std::fs::write(&open, OLD).unwrap();
    let program = std::fs::File::options().append(true).open(&open).unwrap();
    asked(&open, 1);
    assert!(open.exists(), "a program can still save into it");
    drop(program);

    let saved = waiting(folder.path(), 3);
    std::fs::write(&saved, format!("{OLD}% late")).unwrap();
    asked(&saved, 1);
    assert!(saved.exists(), "it holds a save of someone else");

    let list = folder.path().join("refs.bib");
    std::fs::write(&list, OLD).unwrap();
    asked(&list, 1);
    assert!(list.exists(), "it is no old file of Ibis");
}

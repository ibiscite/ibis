//! Saving a token at a terminal: hidden while typed, and the terminal is given back on every way out.
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::process::Stdio;
use std::time::Duration;

use ibis_engine::test_support::TestHome;
use nix::pty::openpty;
use nix::sys::termios::{LocalFlags, tcgetattr};

use crate::readiness::wait_for;

#[test]
fn a_typed_token_stays_hidden_and_the_terminal_comes_back() {
    // A token with a space is refused before the password store is asked.
    let home = TestHome::new().unwrap();
    for (typed, code) in [("invented secret\r", 3), ("\r", 2), ("invented\x03", 130)] {
        let terminal = openpty(None, None).unwrap();
        let flags = || {
            let flags = tcgetattr(&terminal.slave).unwrap().local_flags;
            // macOS sets PENDIN itself when there is input to reprocess.
            #[cfg(target_os = "macos")]
            let flags = flags - LocalFlags::PENDIN;
            flags
        };
        let before = flags();
        let side = |fd: &OwnedFd| Stdio::from(fd.try_clone().unwrap());
        let mut ibis = home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .args(["accounts", "save", "courtlistener"])
            .stdin(side(&terminal.slave))
            .stdout(side(&terminal.slave))
            .stderr(side(&terminal.slave))
            .spawn()
            .unwrap();
        let mut keys = File::from(terminal.master.try_clone().unwrap());
        // Read along: macOS drops what a closed terminal still held.
        let mut shown = keys.try_clone().unwrap();
        let screen = std::thread::spawn(move || {
            let mut screen = Vec::new();
            // Linux ends a closed terminal with an error.
            let _ = shown.read_to_end(&mut screen);
            screen
        });
        let hidden = wait_for("the question", Duration::from_secs(20), || {
            let now = tcgetattr(&terminal.slave).unwrap();
            (!now.local_flags.contains(LocalFlags::ECHO))
                .then_some(())
                .ok_or("the text still shows")
        });
        keys.write_all(typed.as_bytes()).unwrap();
        let status = wait_for("Ibis to end", Duration::from_secs(20), || {
            ibis.try_wait().unwrap().ok_or("Ibis is still running")
        });
        if status.is_err() {
            let _ = ibis.kill();
            let _ = ibis.wait();
        }
        hidden.unwrap();
        assert_eq!(status.unwrap().code(), Some(code), "{typed:?}");
        assert_eq!(flags(), before, "{typed:?}");
        drop(terminal.slave);
        let screen = screen.join().unwrap();
        let screen = String::from_utf8_lossy(&screen);
        assert!(screen.contains("token") && !screen.contains("invented"), "{screen}");
    }
}

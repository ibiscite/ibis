//! The packager appends the desktop ZIP to this executable.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    match ibis_engine::updates::setup() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Ibis: {error:?}");
            #[cfg(windows)]
            if !ibis_engine::settings::test_profile() {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("powershell.exe")
                    .creation_flags(0x08000000)
                    .env("IBIS_ERROR", error.text())
                    .args([
                        "-NoProfile",
                        "-Command",
                        "(New-Object -ComObject WScript.Shell).Popup($env:IBIS_ERROR, 0, 'Ibis', 16)",
                    ])
                    .status();
            }
            std::process::ExitCode::FAILURE
        }
    }
}

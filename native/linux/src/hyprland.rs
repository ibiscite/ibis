//! Hyprland (as on Omarchy) has no RemoteDesktop portal and no portal that
//! says which window is in front, so Ibis asks Hyprland itself, over the
//! socket every Hyprland session opens, and types Ctrl+V with `wtype`
//! through Wayland's virtual keyboard. Ibis never edits Hyprland's settings.
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

/// The most a reply about one window may hold.
const MAX_REPLY: u64 = 256 * 1024;
const TIMEOUT: Duration = Duration::from_millis(500);

/// The window in front: Hyprland's address for it and its process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub address: String,
    pub pid: Option<u32>,
}

/// Hyprland's request socket for this session, when Ibis runs inside one.
fn socket() -> Option<PathBuf> {
    socket_in(
        &std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?,
        &PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?),
    )
}

fn socket_in(instance: &str, runtime: &Path) -> Option<PathBuf> {
    if instance.is_empty() || instance.contains('/') || !runtime.is_absolute() {
        return None;
    }
    let socket = runtime.join("hypr").join(instance).join(".socket.sock");
    socket.exists().then_some(socket)
}

pub fn running() -> bool {
    socket().is_some()
}

/// The window Hyprland has in front, if any.
pub fn active() -> Option<Window> {
    active_at(&socket()?)
}

fn active_at(socket: &Path) -> Option<Window> {
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    stream.write_all(b"j/activewindow").ok()?;
    let mut reply = Vec::new();
    stream.take(MAX_REPLY).read_to_end(&mut reply).ok()?;
    window(&reply)
}

/// Hyprland's JSON for the active window; `{}` when none is.
fn window(reply: &[u8]) -> Option<Window> {
    let value: serde_json::Value = serde_json::from_slice(reply).ok()?;
    let address = value["address"].as_str().filter(|address| !address.is_empty())?;
    Some(Window {
        address: address.to_owned(),
        pid: value["pid"]
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|pid| *pid > 0),
    })
}

/// `wtype`, which Omarchy installs, found where Ibis finds its other tools.
pub fn typist() -> Option<PathBuf> {
    ibis_os::tools::find("wtype")
}

/// Whether Ibis can paste here without asking the desktop.
pub fn can_paste() -> bool {
    running() && typist().is_some()
}

/// Press Ctrl+V once in the window in front.
pub fn paste() -> bool {
    let Some(wtype) = typist() else { return false };
    Command::new(wtype)
        .args(["-M", "ctrl", "-k", "v", "-m", "ctrl"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_active_window_and_none() {
        let reply =
            br#"{"address":"0x5581a2b3c4d0","mapped":true,"pid":4242,"class":"obsidian","title":"Invented notes"}"#;
        assert_eq!(
            window(reply),
            Some(Window {
                address: "0x5581a2b3c4d0".into(),
                pid: Some(4242)
            })
        );
        assert_eq!(window(b"{}"), None);
        assert_eq!(window(b"not json"), None);
        assert_eq!(
            window(br#"{"address":"0x1","pid":-1}"#),
            Some(Window {
                address: "0x1".into(),
                pid: None
            })
        );
    }

    #[test]
    fn asks_hyprland_over_its_socket() {
        let runtime = std::env::temp_dir().join(format!("ibis-hypr-{}", std::process::id()));
        let folder = runtime.join("hypr").join("invented_1_2");
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(socket_in("invented_1_2", &runtime), None, "no socket yet");
        let listener = std::os::unix::net::UnixListener::bind(folder.join(".socket.sock")).unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 14];
            stream.read_exact(&mut request).unwrap();
            assert_eq!(&request, b"j/activewindow");
            stream.write_all(br#"{"address":"0xabc","pid":77}"#).unwrap();
        });
        let socket = socket_in("invented_1_2", &runtime).unwrap();
        assert_eq!(socket_in("../invented_1_2", &runtime), None);
        assert_eq!(
            active_at(&socket),
            Some(Window {
                address: "0xabc".into(),
                pid: Some(77)
            })
        );
        server.join().unwrap();
        std::fs::remove_dir_all(runtime).unwrap();
    }
}

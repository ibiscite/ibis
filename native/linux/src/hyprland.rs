//! Hyprland (as on Omarchy) has no RemoteDesktop portal and no portal that
//! says which window is in front, so Ibis asks Hyprland itself, over the
//! socket every Hyprland session opens. Ctrl+V goes to one window by its
//! address, so a citation can never land in a window that took focus in the
//! meantime. Ibis never edits Hyprland's settings.
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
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

/// An idle workspace answers with an empty object. A stale socket is not a session.
pub fn answers() -> bool {
    socket()
        .and_then(|path| ask(&path, "j/activewindow"))
        .and_then(|reply| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&reply).ok())
        .is_some()
}

/// Running Ibis again activates its existing picker, even without a tray host.
pub fn binding() -> &'static str {
    static BINDING: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    BINDING.get_or_init(|| bind_line(&crate::launcher()))
}

fn bind_line(launcher: &str) -> String {
    let program = match launcher {
        "ibis-nightly" => "ibis-nightly",
        _ => "ibis-gtk",
    };
    format!(r#"hl.bind("SUPER + I", hl.dsp.exec_cmd("{program}"))"#)
}

/// The window Hyprland has in front, if any.
pub fn active() -> Option<Window> {
    active_at(&socket()?)
}

fn active_at(socket: &Path) -> Option<Window> {
    window(ask(socket, "j/activewindow")?.as_bytes())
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

/// Press Ctrl+V in one window, named by its address, and in no other.
/// Hyprland sends the keys to that window even if another one took focus.
pub fn paste_into(address: &str) -> bool {
    socket().is_some_and(|socket| paste_at(&socket, address))
}

fn paste_at(socket: &Path, address: &str) -> bool {
    shortcut_requests(address).is_some_and(|requests| {
        requests
            .iter()
            .any(|request| ask(socket, request).is_some_and(|reply| reply.trim_start().starts_with("ok")))
    })
}

/// The same Ctrl+V, first as Hyprland's Lua settings spell it (0.55 on),
/// then as older releases do. Each form fails harmlessly on the other.
fn shortcut_requests(address: &str) -> Option<[String; 2]> {
    let hex = address.strip_prefix("0x")?;
    if hex.is_empty() || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some([
        format!(r#"dispatch hl.dsp.send_shortcut({{ mods = "CTRL", key = "v", window = "address:{address}" }})"#),
        format!("dispatch sendshortcut CTRL, V, address:{address}"),
    ])
}

/// One request and its reply; Hyprland answers one request per connection.
fn ask(socket: &Path, request: &str) -> Option<String> {
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    stream.write_all(request.as_bytes()).ok()?;
    let mut reply = Vec::new();
    stream.take(MAX_REPLY).read_to_end(&mut reply).ok()?;
    String::from_utf8(reply).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_lua_binding_for_the_installed_launcher() {
        let line = bind_line("ibis-gtk");
        assert_eq!(line, r#"hl.bind("SUPER + I", hl.dsp.exec_cmd("ibis-gtk"))"#);
        assert_eq!(bind_line("ibis-nightly"), line.replace("ibis-gtk", "ibis-nightly"));
        assert_eq!(bind_line("unexpected\ncommand"), line);
        let hint = crate::word_with("shortcuts-hyprland", &[("binding", &line)]);
        assert_eq!(hint.lines().last(), Some(line.as_str()));
    }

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

    #[test]
    fn ctrl_v_names_one_window_and_nothing_else() {
        let [lua, legacy] = shortcut_requests("0x5581a2b3c4d0").unwrap();
        assert_eq!(
            lua,
            r#"dispatch hl.dsp.send_shortcut({ mods = "CTRL", key = "v", window = "address:0x5581a2b3c4d0" })"#
        );
        assert_eq!(legacy, "dispatch sendshortcut CTRL, V, address:0x5581a2b3c4d0");
        for odd in ["", "0x", "5581", "0x12\"\nos.exit()", "0xzz", "0x1 2"] {
            assert_eq!(shortcut_requests(odd), None, "{odd:?}");
        }
    }

    #[test]
    fn pastes_with_whichever_form_hyprland_takes() {
        let runtime = std::env::temp_dir().join(format!("ibis-hypr-paste-{}", std::process::id()));
        std::fs::create_dir_all(&runtime).unwrap();
        let socket = runtime.join(".socket.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for reply in ["Invalid dispatcher", "ok"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = vec![0; 512];
                let read = stream.read(&mut request).unwrap();
                seen.push(String::from_utf8_lossy(&request[..read]).into_owned());
                stream.write_all(reply.as_bytes()).unwrap();
            }
            seen
        });
        assert!(paste_at(&socket, "0xabc"));
        let seen = server.join().unwrap();
        assert!(seen[0].starts_with("dispatch hl.dsp.send_shortcut("), "{seen:?}");
        assert_eq!(seen[1], "dispatch sendshortcut CTRL, V, address:0xabc");
        assert!(
            !paste_at(&socket, "not an address"),
            "nothing is sent for a bad address"
        );
        std::fs::remove_dir_all(runtime).unwrap();
    }
}

//! Hyprland (as on Omarchy) has no RemoteDesktop portal and no portal that
//! says which window is in front, so Ibis asks Hyprland itself, over the
//! socket every Hyprland session opens. Ctrl+V goes to one window by its
//! address after checking focus in the same compositor request.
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
    pub class: Option<String>,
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
        "ibis-nightly" => "ibis-nightly".to_owned(),
        // Installed for one person, its folder may not be one the desktop looks in.
        path if path.starts_with('/') && !path.contains(char::is_control) => {
            // Quoted for the shell that starts it, and then for the settings file.
            let quoted = format!("'{}'", path.replace('\'', r"'\''"));
            quoted.replace('\\', r"\\").replace('"', r#"\""#)
        }
        _ => "ibis-gtk".to_owned(),
    };
    format!(r#"hl.bind("SUPER + I", hl.dsp.exec_cmd("{program}"))"#)
}

/// The window Hyprland has in front, if any.
pub fn active() -> Option<Window> {
    active_at(&socket()?)
}

/// The title of the window named by its address, while it is in front. Hyprland
/// sends it with every answer; only an editor's is taken from there.
pub fn title(address: &str) -> Option<String> {
    title_in(ask(&socket()?, "j/activewindow")?.as_bytes(), address)
}

fn title_in(reply: &[u8], address: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(reply).ok()?;
    (value["address"].as_str() == Some(address)).then(|| value["title"].as_str().map(str::to_owned))?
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
        class: crate::desktop_focus::app_class(value["class"].as_str()),
    })
}

/// Press Ctrl+V if the window named by its address still has focus.
pub async fn paste_into(
    address: &str,
    check: impl FnOnce() -> Result<(), ibis_core::destination::CopyReason>,
) -> super::desktop_focus::Paste {
    paste_at(socket(), address, check).await
}

async fn paste_at(
    path: Option<PathBuf>,
    address: &str,
    check: impl FnOnce() -> Result<(), ibis_core::destination::CopyReason>,
) -> super::desktop_focus::Paste {
    use super::desktop_focus::Paste;
    use ibis_core::destination::CopyReason;
    let unavailable = Paste::Refused(CopyReason::PasteUnavailable);
    let Some(request) = shortcut_request(address) else {
        return unavailable;
    };
    let Ok(Some(mut stream)) = gtk::gio::spawn_blocking(move || connect(&path?)).await else {
        return unavailable;
    };
    // Return to the GTK thread after the potentially slow connect. No worker
    // queue or await separates the ownership check from the dispatch.
    if let Err(reason) = check() {
        return Paste::Refused(reason);
    }
    if stream.set_nonblocking(true).is_err() || stream.write(request.as_bytes()).ok() != Some(request.len()) {
        return unavailable;
    }
    let reply = gtk::gio::spawn_blocking(move || {
        stream.set_nonblocking(false).ok()?;
        read_reply(stream)
    })
    .await;
    // The compositor already has the complete request. Losing its answer
    // cannot prove that no keys were sent.
    match reply {
        Ok(Some(text)) if text.trim() == "ok" => Paste::Sent,
        Ok(Some(text)) if text.contains("Ibis paste target changed") => Paste::Refused(CopyReason::TargetChanged),
        _ => Paste::Partial,
    }
}

fn shortcut_request(address: &str) -> Option<String> {
    let hex = address.strip_prefix("0x")?;
    if hex.is_empty() || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    // Keep the focus test and the address-bound dispatcher on the same
    // compositor turn. XWayland may deliver to the currently focused X client.
    Some(format!(
        concat!(
            "dispatch (function() ",
            "local w = hl.get_active_window(); ",
            "assert(w and w.address == \"{0}\", \"Ibis paste target changed\"); ",
            "return hl.dsp.send_shortcut({{ mods = \"CTRL\", key = \"v\", window = \"address:{0}\" }}) ",
            "end)()",
        ),
        address
    ))
}

/// One request and its reply; Hyprland answers one request per connection.
fn ask(socket: &Path, request: &str) -> Option<String> {
    let mut stream = connect(socket)?;
    stream.write_all(request.as_bytes()).ok()?;
    read_reply(stream)
}

fn connect(socket: &Path) -> Option<UnixStream> {
    let stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    Some(stream)
}

fn read_reply(stream: UnixStream) -> Option<String> {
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
        assert_eq!(
            bind_line(r#"/home/o'k "a"/ibis"#),
            line.replace("ibis-gtk", r#"'/home/o'\\''k \"a\"/ibis'"#)
        );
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
                pid: Some(4242),
                class: Some("obsidian".into()),
            })
        );
        assert_eq!(title_in(reply, "0x5581a2b3c4d0").as_deref(), Some("Invented notes"));
        assert_eq!(title_in(reply, "0x1"), None);
        assert_eq!(window(b"{}"), None);
        assert_eq!(window(b"not json"), None);
        assert_eq!(
            window(br#"{"address":"0x1","pid":-1}"#),
            Some(Window {
                address: "0x1".into(),
                pid: None,
                class: None,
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
                pid: Some(77),
                class: None,
            })
        );
        server.join().unwrap();
        std::fs::remove_dir_all(runtime).unwrap();
    }

    #[test]
    fn ctrl_v_names_one_window_and_nothing_else() {
        let request = shortcut_request("0x5581a2b3c4d0").unwrap();
        assert!(request.starts_with("dispatch (function() local w = hl.get_active_window(); "));
        assert!(request.contains(r#"assert(w and w.address == "0x5581a2b3c4d0""#));
        assert!(
            request
                .contains(r#"hl.dsp.send_shortcut({ mods = "CTRL", key = "v", window = "address:0x5581a2b3c4d0" })"#)
        );
        for odd in ["", "0x", "5581", "0x12\"\nos.exit()", "0xzz", "0x1 2"] {
            assert_eq!(shortcut_request(odd), None, "{odd:?}");
        }
    }

    #[test]
    fn reports_success_only_when_hyprland_confirms_the_dispatch() {
        let runtime = std::env::temp_dir().join(format!("ibis-hypr-paste-{}", std::process::id()));
        std::fs::create_dir_all(&runtime).unwrap();
        let socket = runtime.join(".socket.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            let request = shortcut_request("0xabc").unwrap();
            let (mut refused, _) = listener.accept().unwrap();
            assert_eq!(refused.read(&mut [0]).unwrap(), 0, "lost ownership before dispatch");
            for reply in ["Ibis paste target changed", "ok"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut received = vec![0; request.len()];
                stream.read_exact(&mut received).unwrap();
                assert_eq!(received, request.as_bytes());
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        use crate::desktop_focus::Paste;
        use ibis_core::destination::CopyReason;
        gtk::glib::MainContext::new().block_on(async {
            let dispatch = |address: &'static str, check| paste_at(Some(socket.clone()), address, move || check);
            assert_eq!(
                dispatch("0xabc", Err(CopyReason::ClipboardChanged)).await,
                Paste::Refused(CopyReason::ClipboardChanged)
            );
            assert_ne!(dispatch("0xabc", Ok(())).await, Paste::Sent);
            assert_eq!(dispatch("0xabc", Ok(())).await, Paste::Sent);
            assert_ne!(dispatch("not an address", Ok(())).await, Paste::Sent);
        });
        server.join().unwrap();
        std::fs::remove_dir_all(runtime).unwrap();
    }
}

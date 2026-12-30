//! Citations sent straight into LyX through its LyXServer pipe, as JabRef
//! and other reference managers do: one `citation-insert` line written to
//! the pipe LyX reads. LyX makes a real citation inset from it; pasted
//! LaTeX would only be text. Ibis reads LyX's preferences to find the pipe
//! and never changes them: with the server off, the citation is copied.
use crate::logbook::State;
use crate::write::{WriteError, WriteProblem};
use ibis_core::contract::picker::{DeliveryId, DestinationSend};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The line LyX's server runs: insert a citation of `keys` at the cursor.
pub fn command(keys: &[String]) -> Option<String> {
    let usable = |key: &String| !key.is_empty() && !key.chars().any(|c| c == ',' || c == ':' || c.is_control());
    (!keys.is_empty() && keys.iter().all(usable)).then(|| format!("LYXCMD:ibis:citation-insert:{}\n", keys.join(",")))
}

/// The `\serverpipe` a LyX preferences file sets, with `~` expanded.
pub fn server_pipe(preferences: &str, home: Option<&Path>) -> Option<PathBuf> {
    preferences.lines().find_map(|line| {
        let value = line.trim().strip_prefix("\\serverpipe")?.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
            .unwrap_or(value);
        if value.is_empty() {
            return None;
        }
        Some(match (value.strip_prefix("~/"), home) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(value),
        })
    })
}

/// Where Flathub's LyX keeps the `~/.lyx` it sees.
const FLATPAK_HOME: &str = ".var/app/org.lyx.LyX";

/// LyX's user folders here, newest version last, each marked when it is
/// the Flathub build's. On Linux LyX uses `~/.lyx*`, or `~/.config/LyX*`
/// where a distribution moved it there.
fn user_dirs(home: &Path) -> Vec<(PathBuf, bool)> {
    let native = |dirs: Vec<PathBuf>| dirs.into_iter().map(|dir| (dir, false)).collect::<Vec<_>>();
    if cfg!(target_os = "macos") {
        native(listed(&home.join("Library/Application Support"), "LyX-"))
    } else if cfg!(windows) {
        native(std::env::var_os("APPDATA").map_or_else(Vec::new, |appdata| listed(Path::new(&appdata), "LyX")))
    } else {
        let sandbox = home.join(FLATPAK_HOME);
        let mut dirs = native([listed(home, ".lyx"), listed(&home.join(".config"), "LyX")].concat());
        dirs.extend(
            [listed(&sandbox, ".lyx"), listed(&sandbox.join("config"), "LyX")]
                .concat()
                .into_iter()
                .map(|dir| (dir, true)),
        );
        dirs
    }
}

/// The folders in `parent` whose names start with `prefix`, sorted.
fn listed(parent: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs
}

/// A pipe as this side sees it: Flathub's LyX names `~/.lyx/...` for what
/// sits in its own folder.
fn outside(pipe: PathBuf, home: &Path, dir: &Path) -> PathBuf {
    let app = home.join(FLATPAK_HOME);
    match (dir.starts_with(&app), pipe.strip_prefix(home.join(".lyx"))) {
        (true, Ok(rest)) => app.join(".lyx").join(rest),
        _ => pipe,
    }
}

/// The pipes a LyX here may listen on, newest version first: each
/// preferences file's `\serverpipe`, then the `.lyxpipe` or `lyxpipe`
/// beside it. With `flatpak` known, only that build's folders.
fn pipes(flatpak: Option<bool>) -> Vec<PathBuf> {
    let Some(home) = std::env::home_dir() else {
        return Vec::new();
    };
    user_dirs(&home)
        .into_iter()
        .rev()
        .filter(|(_, sandboxed)| flatpak.is_none_or(|flatpak| flatpak == *sandboxed))
        .flat_map(|(dir, _)| {
            let preferences = std::fs::read_to_string(dir.join("preferences")).unwrap_or_default();
            server_pipe(&preferences, Some(&home))
                .map(|pipe| outside(pipe, &home, &dir))
                .into_iter()
                .chain([dir.join(".lyxpipe"), dir.join("lyxpipe")])
        })
        .collect()
}

/// Only try another pipe before one has opened. A missing answer after
/// that consumes the delivery, even if the picker loses its own reply.
pub(crate) fn cite(
    settings: &Path,
    delivery: &DeliveryId,
    keys: &[String],
    app: &str,
    until: Instant,
    authorize: &mut impl FnMut() -> bool,
) -> Result<Option<DestinationSend>, WriteError> {
    let Some(command) = command(keys) else { return Ok(None) };
    let flatpak = cfg!(target_os = "linux").then(|| app.eq_ignore_ascii_case("org.lyx.LyX"));
    let Some(mut pipe) = pipes(flatpak)
        .iter()
        .take_while(|_| Instant::now() < until)
        .find_map(|pipe| Pipe::open(pipe))
    else {
        return Ok(None);
    };
    // A delayed response to another request must never allow a text fallback.
    let client = format!("ibis-{:016x}", getrandom::u64().map_err(|_| WriteProblem::NotWritten)?);
    let line = command.replacen("LYXCMD:ibis:", &format!("LYXCMD:{client}:"), 1);
    insert(settings, delivery, &line, &client, until, &mut pipe, authorize)
}

fn insert(
    settings: &Path,
    delivery: &DeliveryId,
    line: &str,
    client: &str,
    until: Instant,
    pipe: &mut Pipe,
    authorize: &mut impl FnMut() -> bool,
) -> Result<Option<DestinationSend>, WriteError> {
    let state = crate::cayw::hand_over(settings, delivery, "LyX", line.as_bytes(), |permit| {
        if Instant::now() >= until || !authorize() {
            return State::NotDone;
        }
        // WouldBlock accepted nothing. Never append a short write's
        // remainder to a pipe shared with other clients.
        loop {
            if Instant::now() >= until || permit.check().is_err() {
                return State::NotDone;
            }
            match pipe.write(line.as_bytes()) {
                Ok(n) if n == line.len() => break,
                Ok(0) => return State::NotDone,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(5))
                }
                _ => return State::Unknown,
            }
        }
        let Some(answers) = &mut pipe.answers else {
            return State::Unknown;
        };
        let mut reply = String::new();
        let mut chunk = [0; 512];
        while Instant::now() < until && reply.len() < 8192 {
            match Pipe::read(answers, &mut chunk) {
                Ok(n) if n > 0 => {
                    reply.push_str(&String::from_utf8_lossy(&chunk[..n]));
                    if Instant::now() >= until || permit.check().is_err() {
                        break;
                    }
                    if let Some(done) = answered(&reply, client) {
                        return if done { State::Done } else { State::NotDone };
                    }
                }
                Err(e) if e.kind() != io::ErrorKind::WouldBlock => break,
                _ => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
        State::Unknown
    })?;
    Ok(match state {
        State::NotDone => None,
        State::Done => Some(DestinationSend::Confirmed),
        _ => Some(DestinationSend::Unconfirmed),
    })
}

/// Only a complete response to our command on the shared reply pipe counts.
fn answered(reply: &str, client: &str) -> Option<bool> {
    reply
        .split_inclusive('\n')
        .filter(|line| line.ends_with('\n'))
        .find_map(|line| {
            let mut words = line.splitn(4, ':');
            let status = words.next()?;
            if words.next()? != client || words.next()? != "citation-insert" {
                return None;
            }
            words.next()?;
            match status {
                "INFO" => Some(true),
                "ERROR" => Some(false),
                _ => None,
            }
        })
}

fn end(pipe: &Path, suffix: &str) -> PathBuf {
    let mut name = pipe.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(unix)]
type Channel = std::fs::File;
#[cfg(windows)]
type Channel = tokio::net::windows::named_pipe::NamedPipeClient;

struct Pipe {
    input: Channel,
    answers: Option<Channel>,
    #[cfg(windows)]
    _runtime: tokio::runtime::Runtime,
}

#[cfg(unix)]
impl Pipe {
    fn open(pipe: &Path) -> Option<Self> {
        use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
        let fifo = |suffix, read: bool| {
            let path = end(pipe, suffix);
            if !std::fs::symlink_metadata(&path).ok()?.file_type().is_fifo() {
                return None;
            }
            let file = std::fs::OpenOptions::new()
                .read(read)
                .write(!read)
                .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
                .open(path)
                .ok()?;
            file.metadata().ok()?.file_type().is_fifo().then_some(file)
        };
        let answers = fifo(".out", true);
        Some(Self {
            input: fifo(".in", false)?,
            answers,
        })
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        io::Write::write(&mut self.input, bytes)
    }

    fn read(output: &mut Channel, bytes: &mut [u8]) -> io::Result<usize> {
        io::Read::read(output, bytes)
    }
}

#[cfg(windows)]
impl Pipe {
    fn open(pipe: &Path) -> Option<Self> {
        use tokio::net::windows::named_pipe::ClientOptions;
        if !pipe.to_string_lossy().starts_with(r"\\.\pipe\") {
            return None;
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_io()
            .build()
            .ok()?;
        let (input, answers) = {
            let _entered = runtime.enter();
            let answers = ClientOptions::new().write(false).open(end(pipe, ".out")).ok();
            let input = ClientOptions::new().read(false).open(end(pipe, ".in")).ok()?;
            (input, answers)
        };
        Some(Self {
            input,
            answers,
            _runtime: runtime,
        })
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.input.try_write(bytes)
    }

    fn read(output: &mut Channel, bytes: &mut [u8]) -> io::Result<usize> {
        output.try_read(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::cayw::invented;
    use std::time::Duration;

    const LINE: &str = "LYXCMD:ibis:citation-insert:a,b\n";
    const LIMIT: Duration = Duration::from_secs(5);

    // Open real local pipe ends on both platforms. Keep the server alive
    // until the client has read its answer.
    #[cfg(windows)]
    fn server(_dir: &Path) -> (Pipe, impl FnOnce(Option<&str>)) {
        use tokio::net::windows::named_pipe::ServerOptions;
        let name = PathBuf::from(format!(r"\\.\pipe\ibis-test-{:016x}", getrandom::u64().unwrap()));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .unwrap();
        let (input, output) = {
            let _entered = runtime.enter();
            let open = |suffix| {
                ServerOptions::new()
                    .first_pipe_instance(true)
                    .create(end(&name, suffix))
                    .unwrap()
            };
            (open(".in"), open(".out"))
        };
        let pipe = Pipe::open(&name).unwrap();
        let serve = move |reply: Option<&str>| {
            runtime.block_on(async {
                tokio::time::timeout(LIMIT, async {
                    input.connect().await.unwrap();
                    output.connect().await.unwrap();
                    let mut line = Vec::new();
                    while !line.ends_with(b"\n") {
                        input.readable().await.unwrap();
                        let mut buf = [0; 128];
                        match input.try_read(&mut buf) {
                            Ok(0) => panic!("empty command"),
                            Ok(n) => line.extend_from_slice(&buf[..n]),
                            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                            Err(e) => panic!("{e}"),
                        }
                    }
                    assert_eq!(line, LINE.as_bytes());
                    let Some(reply) = reply else { std::process::exit(73) };
                    output.writable().await.unwrap();
                    assert_eq!(output.try_write(reply.as_bytes()).unwrap(), reply.len());
                    // Keep the server end open until the client disconnects.
                    loop {
                        input.readable().await.unwrap();
                        match input.try_read(&mut [0; 128]) {
                            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                            Ok(0) | Err(_) => break,
                            Ok(_) => panic!("second command"),
                        }
                    }
                })
                .await
                .unwrap();
            });
        };
        (pipe, serve)
    }

    #[cfg(unix)]
    fn server(dir: &Path) -> (Pipe, impl FnOnce(Option<&str>)) {
        use std::io::{Read, Write};
        use std::os::unix::fs::OpenOptionsExt;
        let name = dir.join("lyxpipe");
        let input = end(&name, ".in");
        let output = end(&name, ".out");
        assert!(
            std::process::Command::new("mkfifo")
                .args([&input, &output])
                .status()
                .unwrap()
                .success()
        );
        assert!(Pipe::open(&name).is_none());
        let mut reader = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(input)
            .unwrap();
        let pipe = Pipe::open(&name).unwrap();
        let mut writer = std::fs::OpenOptions::new().write(true).open(output).unwrap();
        let serve = move |reply: Option<&str>| {
            let mut line = [0; 128];
            let until = Instant::now() + LIMIT;
            loop {
                assert!(Instant::now() < until);
                match reader.read(&mut line) {
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(5)),
                    result => {
                        assert_eq!(&line[..result.unwrap()], LINE.as_bytes());
                        break;
                    }
                }
            }
            let Some(reply) = reply else { std::process::exit(73) };
            writer.write_all(reply.as_bytes()).unwrap();
        };
        (pipe, serve)
    }

    fn try_server(settings: &Path, id: &DeliveryId, reply: Option<&str>) -> Option<DestinationSend> {
        let (mut pipe, serve) = server(settings.parent().unwrap());
        std::thread::scope(|scope| {
            let answer = scope.spawn(move || {
                insert(
                    settings,
                    id,
                    LINE,
                    "ibis",
                    Instant::now() + Duration::from_secs(2),
                    &mut pipe,
                    &mut || true,
                )
                .unwrap()
            });
            serve(reply);
            answer.join().unwrap()
        })
    }

    #[test]
    fn lyx_stopped_between_insert_and_reply() {
        invented::interrupted(|settings, id| {
            try_server(settings, id, None);
        });
    }

    #[test]
    fn lyx_only_a_definite_refusal_allows_text_fallback() {
        for (reply, sent, state) in [
            ("ERROR:ibis:citation-insert:Command disabled\n", None, State::NotDone),
            (
                "INFO:ibis:citation-insert:\n",
                Some(DestinationSend::Confirmed),
                State::Done,
            ),
            (
                "ERROR:other:citation-insert:disabled\nINFO:ibis:citation-insert:",
                Some(DestinationSend::Unconfirmed),
                State::Unknown,
            ),
        ] {
            let home = crate::test_support::TestHome::new().unwrap();
            let settings = home.config_dir().join("settings.json");
            let id = invented::claim(&settings);
            assert_eq!(try_server(&settings, &id, Some(reply)), sent);
            // Neither acceptance nor a lost answer grants access to a
            // possibly edited inset. Never send LyX's global undo.
            invented::check(&settings, &id, state);
        }
    }

    #[test]
    fn cancellation_at_the_pipe_writes_no_bytes() {
        let home = crate::test_support::TestHome::new().unwrap();
        let settings = home.config_dir().join("settings.json");
        let fake = home.path().join("fake");
        std::fs::write(end(&fake, ".in"), "").unwrap();
        assert!(Pipe::open(&fake).is_none());
        let id = invented::claim(&settings);
        let (mut pipe, _server) = server(home.path());
        assert_eq!(
            insert(
                &settings,
                &id,
                LINE,
                "ibis",
                Instant::now() + LIMIT,
                &mut pipe,
                &mut || false
            )
            .unwrap(),
            None
        );
        invented::check(&settings, &id, State::NotDone);
    }

    #[test]
    fn the_preferences_name_the_pipe_and_keys_become_one_command() {
        let home = Path::new("/home/invented");
        let preferences = "\\bind_file \"cua\"\n\\serverpipe \"~/.lyx/lyxpipe\"\n";
        assert_eq!(server_pipe(preferences, Some(home)), Some(home.join(".lyx/lyxpipe")));
        assert_eq!(server_pipe("\\serverpipe \"\"\n", Some(home)), None);
        // Flathub's LyX sees its own folder as `~/.lyx`.
        let flatpak = home.join(FLATPAK_HOME).join(".lyx");
        assert_eq!(
            outside(home.join(".lyx/lyxpipe"), home, &flatpak),
            flatpak.join("lyxpipe")
        );
        assert_eq!(
            outside(home.join(".lyx/lyxpipe"), home, &home.join(".lyx")),
            home.join(".lyx/lyxpipe")
        );
        assert_eq!(
            outside(PathBuf::from("/tmp/lyxpipe"), home, &flatpak),
            PathBuf::from("/tmp/lyxpipe")
        );
        assert_eq!(
            command(&["vale2026".into(), "fen2025".into()]).as_deref(),
            Some("LYXCMD:ibis:citation-insert:vale2026,fen2025\n")
        );
        assert_eq!(command(&["a,b".into()]), None);
        assert_eq!(command(&[]), None);
    }

    #[test]
    fn only_this_commands_answer_counts() {
        assert_eq!(
            answered("NOTIFY:other\nINFO:ibis:citation-insert:\n", "ibis"),
            Some(true)
        );
        assert_eq!(
            answered("ERROR:ibis:citation-insert:Command disabled\n", "ibis"),
            Some(false)
        );
        assert_eq!(answered("INFO:jabref:citation-insert:\n", "ibis"), None);
        assert_eq!(answered("ERROR:ibis:citation-insert\n", "ibis"), None);
        assert_eq!(answered("INFO:ibis:citation-insert:late", "ibis"), None);
    }
}

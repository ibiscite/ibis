//! Citations sent straight into LyX through its LyXServer pipe, as JabRef
//! and other reference managers do: one `citation-insert` line written to
//! the pipe LyX reads. LyX makes a real citation inset from it; pasted
//! LaTeX would only be text. Ibis reads LyX's preferences to find the pipe
//! and never changes them: with the server off, the citation is copied.
use std::io::Write;
use std::path::{Path, PathBuf};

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

/// Send `keys` as one citation to the LyX that `app` names: on Linux its
/// Flatpak ID or its program, so a second LyX build running never gets it.
/// `false` when LyX's server is off, LyX is not running or says it could
/// not insert (no document open), or the keys cannot be sent.
pub fn cite(keys: &[String], app: &str) -> bool {
    let Some(line) = command(keys) else {
        return false;
    };
    let flatpak = cfg!(target_os = "linux").then(|| app.eq_ignore_ascii_case("org.lyx.LyX"));
    pipes(flatpak).iter().any(|pipe| send(pipe, &line))
}

/// What LyX answered on its `.out` pipe: `Some(true)` for `INFO`,
/// `Some(false)` for `ERROR`, for this command only.
fn answered(reply: &str) -> Option<bool> {
    reply.lines().find_map(|line| {
        if line.starts_with("INFO:ibis:citation-insert") {
            Some(true)
        } else if line.starts_with("ERROR:ibis:citation-insert") {
            Some(false)
        } else {
            None
        }
    })
}

/// How long LyX gets to answer before the citation counts as sent.
const ANSWER: std::time::Duration = std::time::Duration::from_millis(800);

#[cfg(unix)]
fn send(pipe: &Path, line: &str) -> bool {
    use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
    let mut input = pipe.as_os_str().to_owned();
    input.push(".in");
    let input = PathBuf::from(input);
    // Only LyX's own pipe: never a regular file someone named like it.
    if !std::fs::symlink_metadata(&input).is_ok_and(|meta| meta.file_type().is_fifo()) {
        return false;
    }
    // LyX answers on `.out`; open it first so the answer is not missed.
    let mut output = pipe.as_os_str().to_owned();
    output.push(".out");
    let output = PathBuf::from(output);
    let mut answers = std::fs::symlink_metadata(&output)
        .is_ok_and(|meta| meta.file_type().is_fifo())
        .then(|| {
            std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&output)
                .ok()
        })
        .flatten();
    // Without a reader (LyX closed) opening fails at once instead of waiting.
    let sent = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&input)
        .and_then(|mut fifo| fifo.write_all(line.as_bytes()))
        .is_ok();
    let Some(answers) = answers.as_mut().filter(|_| sent) else {
        return sent;
    };
    // An answer that never comes still means LyX read the line.
    let deadline = std::time::Instant::now() + ANSWER;
    let mut reply = String::new();
    let mut chunk = [0; 512];
    while std::time::Instant::now() < deadline {
        match std::io::Read::read(answers, &mut chunk) {
            Ok(read) if read > 0 => {
                reply.push_str(&String::from_utf8_lossy(&chunk[..read]));
                if let Some(done) = answered(&reply) {
                    return done;
                }
            }
            _ => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
    true
}

#[cfg(windows)]
fn send(pipe: &Path, line: &str) -> bool {
    // LyX on Windows listens on `\\.\pipe\NAME.in`.
    let mut input = pipe.as_os_str().to_owned();
    input.push(".in");
    if !pipe.to_string_lossy().starts_with(r"\\.\pipe\") {
        return false;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .open(PathBuf::from(input))
        .and_then(|mut fifo| fifo.write_all(line.as_bytes()))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[cfg(unix)]
    #[test]
    fn a_running_lyx_reads_the_line_and_a_closed_one_is_not_waited_for() {
        let folder = tempfile::tempdir().unwrap();
        let pipe = folder.path().join("lyxpipe");
        let input = folder.path().join("lyxpipe.in");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&input)
                .status()
                .unwrap()
                .success()
        );
        // No reader yet: LyX is closed, so nothing waits.
        assert!(!send(&pipe, "LYXCMD:ibis:citation-insert:a\n"));
        let reader = std::thread::spawn({
            let input = input.clone();
            move || {
                use std::os::unix::fs::OpenOptionsExt;
                let mut text = String::new();
                let mut fifo = std::fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NONBLOCK)
                    .open(&input)
                    .unwrap();
                let started = std::time::Instant::now();
                while !text.ends_with('\n') && started.elapsed() < std::time::Duration::from_secs(5) {
                    let mut chunk = [0; 64];
                    if let Ok(read) = std::io::Read::read(&mut fifo, &mut chunk) {
                        text.push_str(std::str::from_utf8(&chunk[..read]).unwrap());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                text
            }
        });
        let started = std::time::Instant::now();
        while !send(&pipe, "LYXCMD:ibis:citation-insert:a\n") {
            assert!(started.elapsed() < std::time::Duration::from_secs(5));
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(reader.join().unwrap(), "LYXCMD:ibis:citation-insert:a\n");
        // A regular file with the pipe's name is never written.
        let fake = folder.path().join("fake");
        std::fs::write(folder.path().join("fake.in"), "").unwrap();
        assert!(!send(&fake, "x\n"));
    }

    #[test]
    fn only_this_commands_answer_counts() {
        assert_eq!(answered("NOTIFY:other\nINFO:ibis:citation-insert:\n"), Some(true));
        assert_eq!(answered("ERROR:ibis:citation-insert:Command disabled\n"), Some(false));
        assert_eq!(answered("INFO:jabref:citation-insert:\n"), None);
    }

    #[cfg(unix)]
    #[test]
    fn lyx_saying_it_could_not_insert_is_not_a_citation() {
        let folder = tempfile::tempdir().unwrap();
        let pipe = folder.path().join("lyxpipe");
        for end in ["lyxpipe.in", "lyxpipe.out"] {
            assert!(
                std::process::Command::new("mkfifo")
                    .arg(folder.path().join(end))
                    .status()
                    .unwrap()
                    .success()
            );
        }
        for (reply, cited) in [
            ("ERROR:ibis:citation-insert:Command disabled\n", false),
            ("INFO:ibis:citation-insert:\n", true),
        ] {
            // A stand-in LyX: read one line, then answer on `.out`.
            let lyx = std::thread::spawn({
                let folder = folder.path().to_owned();
                move || {
                    let mut line = String::new();
                    std::io::BufRead::read_line(
                        &mut std::io::BufReader::new(std::fs::File::open(folder.join("lyxpipe.in")).unwrap()),
                        &mut line,
                    )
                    .unwrap();
                    std::fs::OpenOptions::new()
                        .write(true)
                        .open(folder.join("lyxpipe.out"))
                        .unwrap()
                        .write_all(reply.as_bytes())
                        .unwrap();
                    line
                }
            });
            let started = std::time::Instant::now();
            // Until the stand-in has the pipe open, nothing is read and nothing waits.
            let mut answer = send(&pipe, "LYXCMD:ibis:citation-insert:a\n");
            while !lyx.is_finished() {
                assert!(started.elapsed() < std::time::Duration::from_secs(5));
                std::thread::sleep(std::time::Duration::from_millis(10));
                answer = send(&pipe, "LYXCMD:ibis:citation-insert:a\n");
            }
            assert_eq!(lyx.join().unwrap(), "LYXCMD:ibis:citation-insert:a\n");
            assert_eq!(answer, cited, "{reply}");
        }
    }
}

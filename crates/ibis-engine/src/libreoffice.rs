//! Live citations in LibreOffice Writer through the Ibis add-on.
//!
//! The add-on (`plugins/libreoffice/extension`) is a few Python macros that
//! read and change the open document; `ibis libreoffice edit` decides what to
//! write. Ibis never changes LibreOffice's settings: the person installs the
//! add-on through LibreOffice's own prompt, and the picker reaches the open
//! window by handing LibreOffice's own command line a script URL, which a
//! running LibreOffice runs in place. The citation waits in a file only this
//! person can read, which the add-on's `insert` takes once.
use ibis_core::contract::picker::PickerWordCitation;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The add-on's file name, which its script URLs name too.
pub const FILE: &str = "ibis.oxt";
/// The add-on's identifier in LibreOffice's extension list.
const IDENTIFIER: &str = "org.ibiscite.ibis";
/// How long a citation the picker sent waits for Writer to take it.
const FRESH: Duration = Duration::from_secs(60);
/// How long the picker waits for Writer to claim a citation before pasting it
/// as text instead. A running LibreOffice claims one in about half a second,
/// and the paste must still fit in the picker's paste deadline.
const CLAIM: Duration = Duration::from_millis(900);

const FILES: [(&str, &str); 6] = [
    (
        "META-INF/manifest.xml",
        include_str!("../../../plugins/libreoffice/extension/META-INF/manifest.xml"),
    ),
    (
        "description.xml",
        include_str!("../../../plugins/libreoffice/extension/description.xml"),
    ),
    (
        "description-en.txt",
        include_str!("../../../plugins/libreoffice/extension/description-en.txt"),
    ),
    (
        "Addons.xcu",
        include_str!("../../../plugins/libreoffice/extension/Addons.xcu"),
    ),
    (
        "python/ibis.py",
        include_str!("../../../plugins/libreoffice/extension/python/ibis.py"),
    ),
    (
        "python/pythonpath/ibis_writer.py",
        include_str!("../../../plugins/libreoffice/extension/python/pythonpath/ibis_writer.py"),
    ),
];

/// The words the add-on shows, by the key its macros use.
const WORDS: [&str; 9] = [
    "step-insert",
    "step-bibliography",
    "step-refresh",
    "not-writer",
    "no-ibis",
    "no-picker",
    "failed",
    "selection",
    "on-clipboard",
];

/// The add-on this Ibis carries, as a LibreOffice extension file, in the
/// person's Ibis language: its menu and messages come from the catalogue.
pub fn extension() -> Vec<u8> {
    let language = crate::catalogue::language();
    let say = |key: &str| crate::catalogue::say(language, &format!("libreoffice-addon-{key}"), &[]);
    // XML text: the menu file keeps its markup.
    let xml = |text: String| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let words: serde_json::Map<String, serde_json::Value> =
        WORDS.iter().map(|key| ((*key).to_owned(), say(key).into())).collect();
    // A JSON object of strings is also a Python dict.
    // The add-on runs only this Ibis, never one that a file names.
    let ibis = command().map_or(serde_json::Value::Null, |path| {
        path.to_string_lossy().into_owned().into()
    });
    let module = format!(
        "# Written by Ibis when it built this add-on.\nWORDS = {}\nIBIS = {}\n",
        serde_json::Value::Object(words),
        if ibis.is_null() {
            "None".to_owned()
        } else {
            ibis.to_string()
        }
    );
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let files = FILES
        .iter()
        .map(|(name, text)| {
            let text = text
                .replace("@VERSION@", version())
                .replace("@ADD_CITATION@", &xml(say("add-citation")))
                .replace("@ADD_BIBLIOGRAPHY@", &xml(say("add-bibliography")))
                .replace("@REFRESH@", &xml(say("refresh")));
            (*name, text)
        })
        .chain([("python/pythonpath/ibis_build.py", module)]);
    for (name, text) in files {
        // Writing to memory cannot fail.
        let _ = zip.start_file(name, options);
        let _ = zip.write_all(text.as_bytes());
    }
    zip.finish().map(std::io::Cursor::into_inner).unwrap_or_default()
}

/// The add-on's version: this Ibis's, without build details, which
/// LibreOffice's version numbers cannot hold.
pub fn version() -> &'static str {
    let version = ibis_core::VERSION;
    version.find(['-', '+']).map_or(version, |end| &version[..end])
}

/// LibreOffice's `soffice` here, if it is installed where its installers put it.
pub fn program() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("IBIS_LIBREOFFICE_PROGRAM").filter(|name| !name.is_empty()) {
        return Some(PathBuf::from(named)).filter(|path| path.is_file());
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut places: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        places.push("/Applications/LibreOffice.app/Contents/MacOS/soffice".into());
        places.extend(home.map(|home| home.join("Applications/LibreOffice.app/Contents/MacOS/soffice")));
    } else if cfg!(windows) {
        for root in ["ProgramFiles", "ProgramFiles(x86)"] {
            places.extend(
                std::env::var_os(root).map(|root| PathBuf::from(root).join(r"LibreOffice\program\soffice.exe")),
            );
        }
    } else {
        places.extend(["/usr/bin/soffice", "/usr/lib/libreoffice/program/soffice"].map(PathBuf::from));
        // The installers from libreoffice.org put each version under /opt.
        let mut opt: Vec<PathBuf> = std::fs::read_dir("/opt")
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("libreoffice"))
            .map(|entry| entry.path().join("program/soffice"))
            .collect();
        opt.sort();
        places.extend(opt.into_iter().rev());
    }
    places.into_iter().find(|path| path.is_file())
}

/// LibreOffice's user profile, which lists the extensions the person installed.
fn profile() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("IBIS_LIBREOFFICE_PROFILE").filter(|name| !name.is_empty()) {
        return Some(PathBuf::from(named));
    }
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let root = if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support/LibreOffice"))
    } else if cfg!(windows) {
        var("APPDATA").map(|root| root.join("LibreOffice"))
    } else {
        var("XDG_CONFIG_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| var("HOME").map(|home| home.join(".config")))
            .map(|root| root.join("libreoffice"))
    };
    root.map(|root| root.join("4/user"))
}

/// The version of the add-on the person installed, read from LibreOffice's
/// unpacked copy without changing anything there.
pub fn installed() -> Option<String> {
    let packages = profile()?.join("uno_packages/cache/uno_packages");
    std::fs::read_dir(packages)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join(FILE).join("description.xml"))
        .filter_map(|description| std::fs::read_to_string(description).ok())
        .filter(|text| text.contains(&format!("value=\"{IDENTIFIER}\"")))
        .find_map(|text| described_version(&text))
}

/// The `<version value="…"/>` a description names.
fn described_version(description: &str) -> Option<String> {
    let start = description.find("<version")?;
    let rest = &description[start..];
    let value = rest.find("value=\"")? + "value=\"".len();
    let end = rest[value..].find('"')?;
    Some(rest[value..value + end].to_owned())
}

/// Where the picker leaves a citation for Writer: a folder of its own in
/// Ibis's settings folder, closed to everyone else and checked. Only Ibis
/// reads it; the add-on never does.
pub fn request_path() -> Option<PathBuf> {
    let folder = ibis_os::paths::config_dir()?
        .join(crate::settings::PROFILE)
        .join("libreoffice");
    ibis_os::paths::private_folder(&folder).ok()?;
    Some(folder.join("request.json"))
}

/// What waits for Writer: the citation the picker chose.
#[derive(Serialize, Deserialize)]
pub struct Request {
    pub citation: PickerWordCitation,
    /// Seconds since 1970 when the picker sent it.
    #[serde(default)]
    pub sent: u64,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// This Ibis's command: the add-on runs it to ask what to write.
fn command() -> Option<PathBuf> {
    let current = std::env::current_exe().ok()?;
    let name = if cfg!(windows) { "ibis.exe" } else { "ibis" };
    // The Linux app links the engine itself; its command sits beside it.
    Some(if current.file_name().is_some_and(|file| file == name) {
        current
    } else {
        current.with_file_name(name)
    })
}

/// Leaves `request` for Writer whole, readable by this person only.
fn leave(path: &Path, request: &Request) -> std::io::Result<()> {
    let text = serde_json::to_vec(request).map_err(std::io::Error::other)?;
    let part = path.with_extension("part");
    let _ = std::fs::remove_file(&part);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&part)?.write_all(&text)?;
    std::fs::rename(&part, path)
}

/// Takes the citation the picker left, once, if it is still fresh.
pub fn take() -> Option<PickerWordCitation> {
    take_from(&request_path()?)
}

fn take_from(path: &Path) -> Option<PickerWordCitation> {
    // Claiming is a rename, so the picker's withdrawal and this never both win.
    let taken = path.with_extension("taken");
    std::fs::rename(path, &taken).ok()?;
    let checked = ibis_os::paths::private_file(&taken).is_ok();
    let bytes = std::fs::read(&taken);
    let _ = std::fs::remove_file(&taken);
    let request: Request = serde_json::from_slice(&bytes.ok().filter(|_| checked)?).ok()?;
    (now().saturating_sub(request.sent) <= FRESH.as_secs()).then_some(request.citation)
}

/// Takes back a citation Writer has not claimed. False once Writer has it.
fn withdraw(path: &Path) -> bool {
    let withdrawn = path.with_extension("withdrawn");
    let gone = std::fs::rename(path, &withdrawn).is_ok();
    let _ = std::fs::remove_file(&withdrawn);
    gone
}

/// The script URL that runs `function` from the add-on in a running LibreOffice.
pub fn script(function: &str) -> String {
    format!("vnd.sun.star.script:{FILE}|python|ibis.py${function}?language=Python&location=user:uno_packages")
}

/// Sends `citation` to the Writer window in front, as a live citation. True
/// once the add-on in Writer has claimed it. False when LibreOffice or the
/// add-on is missing, or Writer does not claim it in time: the request is
/// withdrawn and the citation is pasted as text, so it never goes in twice.
pub fn cite(citation: &PickerWordCitation) -> bool {
    let (Some(program), Some(_), Some(path)) = (program(), installed(), request_path()) else {
        return false;
    };
    send(&program, &path, citation, CLAIM)
}

fn send(program: &Path, path: &Path, citation: &PickerWordCitation, claim: Duration) -> bool {
    let request = Request {
        citation: citation.clone(),
        sent: now(),
    };
    if leave(path, &request).is_err() || !run(program, &[script("insert").as_str()]) {
        withdraw(path);
        return false;
    }
    let until = std::time::Instant::now() + claim;
    while std::time::Instant::now() < until {
        if !path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    !withdraw(path)
}

/// Hands `arguments` to LibreOffice's command line, which passes them to the
/// running LibreOffice, or starts it.
pub fn run(program: &Path, arguments: &[&str]) -> bool {
    let mut command = std::process::Command::new(program);
    command
        .args(arguments)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    match command.spawn() {
        Ok(mut child) => {
            // It exits once the running LibreOffice has the request.
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_add_on_names_this_version_and_its_files() {
        let bytes = extension();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut description = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("description.xml").unwrap(), &mut description).unwrap();
        assert_eq!(described_version(&description).as_deref(), Some(version()));
        assert!(!version().contains(['-', '+']));
        for (name, _) in FILES {
            assert!(archive.by_name(name).is_ok(), "{name}");
        }
        // The menu's script URLs name the add-on's file and existing functions.
        let menu = FILES.iter().find(|(name, _)| *name == "Addons.xcu").unwrap().1;
        let macros = FILES.iter().find(|(name, _)| *name == "python/ibis.py").unwrap().1;
        for function in ["add_citation", "add_bibliography", "refresh"] {
            assert!(menu.contains(&script(function).replace('&', "&amp;")), "{function}");
            assert!(macros.contains(&format!("def {function}(")), "{function}");
        }
        assert!(macros.contains("def insert("));
        // The menu and the macros' words come from the catalogue, every one of them.
        let read = |archive: &mut zip::ZipArchive<_>, name| {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut archive.by_name(name).unwrap(), &mut text).unwrap();
            text
        };
        let menu = read(&mut archive, "Addons.xcu");
        assert!(!menu.contains('@'), "{menu}");
        assert!(menu.contains(&crate::catalogue::say(None, "libreoffice-addon-add-citation", &[])));
        let words = read(&mut archive, "python/pythonpath/ibis_build.py");
        for key in WORDS {
            let said = crate::catalogue::say(None, &format!("libreoffice-addon-{key}"), &[]);
            assert!(!said.starts_with("libreoffice-addon-") && words.contains(key), "{key}");
        }
    }

    /// A stand-in `soffice` that records what it was handed and, like the
    /// add-on, claims the request when `claims`.
    #[cfg(unix)]
    fn soffice(folder: &Path, request: &Path, claims: bool) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let handed = folder.join("handed");
        let program = folder.join("soffice");
        let claim = if claims {
            format!(
                "mv '{}' '{}'\n",
                request.display(),
                request.with_extension("taken").display()
            )
        } else {
            String::new()
        };
        std::fs::write(
            &program,
            format!("#!/bin/sh\n{claim}echo \"$@\" > '{}'\n", handed.display()),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        (program, handed)
    }

    #[cfg(unix)]
    #[test]
    fn writer_claims_a_citation_once_and_an_unclaimed_one_is_taken_back_for_a_paste() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("request.json");
        let citation = PickerWordCitation {
            style: "apa".into(),
            references: Vec::new(),
        };
        // Writer claims it: sent, and the stand-in was asked to run `insert`.
        let (program, handed) = soffice(folder.path(), &path, true);
        assert!(send(&program, &path, &citation, Duration::from_secs(5)));
        assert_eq!(std::fs::read_to_string(&handed).unwrap().trim(), script("insert"));
        let taken = path.with_extension("taken");
        assert_eq!(std::fs::metadata(&taken).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::rename(&taken, &path).unwrap();
        assert_eq!(take_from(&path), Some(citation.clone()));
        assert_eq!(take_from(&path), None, "taken once");
        // Writer never claims it: taken back, so the picker pastes text and Writer later finds nothing.
        let (program, _) = soffice(folder.path(), &path, false);
        assert!(!send(&program, &path, &citation, Duration::from_millis(200)));
        assert!(!path.exists());
        assert_eq!(take_from(&path), None);
        // A citation left too long ago is not inserted.
        leave(
            &path,
            &Request {
                citation: citation.clone(),
                sent: now() - 600,
            },
        )
        .unwrap();
        assert_eq!(take_from(&path), None);
        // Nor one anybody else could have written.
        leave(&path, &Request { citation, sent: now() }).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(take_from(&path), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_request_folder_is_closed_to_everyone_else_and_never_a_link() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let own = folder.path().join("own");
        ibis_os::paths::private_folder(&own).unwrap();
        assert_eq!(std::fs::metadata(&own).unwrap().permissions().mode() & 0o777, 0o700);
        // One a shared umask left open is closed again.
        std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o777)).unwrap();
        ibis_os::paths::private_folder(&own).unwrap();
        assert_eq!(std::fs::metadata(&own).unwrap().permissions().mode() & 0o777, 0o700);
        // A link in its place is refused, wherever it points.
        let link = folder.path().join("link");
        std::os::unix::fs::symlink(&own, &link).unwrap();
        assert!(ibis_os::paths::private_folder(&link).is_err());
    }

    #[test]
    fn an_installed_add_on_is_read_from_libreoffice_s_unpacked_copy() {
        assert_eq!(
            described_version(r#"<description><identifier value="org.ibiscite.ibis"/><version value="0.4.0"/>"#)
                .as_deref(),
            Some("0.4.0")
        );
        assert_eq!(described_version("<description/>"), None);
    }
}

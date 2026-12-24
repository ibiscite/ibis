//! Live citations in LibreOffice Writer through the Ibis add-on.
//!
//! The add-on (`plugins/libreoffice/extension`) is a few Python macros that
//! read and change the open document; `ibis libreoffice edit` decides what to
//! write. Settings hands the add-on to LibreOffice's own prompt. Confirmed
//! installation and removal use LibreOffice's extension manager. The picker reaches the open
//! window by handing LibreOffice's own command line a script URL, which a
//! running LibreOffice runs in place. The citation waits in a file only this
//! person can read, which the add-on's `insert` takes once.
use ibis_core::contract::{
    ErrorCode,
    picker::{DestinationSend, PickerWordCitation},
};
use ibis_os::atomic_file::{AtomicFile, lock_within, open_private};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    #[serde(rename = "no-libreoffice")]
    NoLibreOffice,
    /// LibreOffice came without its Python support, which the add-on's macros need.
    NeedsPython,
    Needed,
    Outdated,
    Ready,
}

/// What `status` reports.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Status {
    /// `no-libreoffice`, `needs-python`, `needed`, `outdated` or `ready`, as Settings names its states.
    pub state: State,
    /// The add-on's version in LibreOffice, when it is there.
    #[serde(skip_serializing_if = "Option::is_none")]
    installed: Option<String>,
    /// The version this Ibis carries.
    pub version: String,
}

pub fn status() -> Status {
    let installed = installed();
    let version = version();
    let state = match (program(), &installed) {
        (None, _) => State::NoLibreOffice,
        (Some(program), _) if lacks_python(&program) => State::NeedsPython,
        (_, None) => State::Needed,
        (_, Some(installed)) if installed != &version => State::Outdated,
        _ => State::Ready,
    };
    Status {
        state,
        installed,
        version,
    }
}

/// Writer has one Ibis extension for each person, whichever profile Ibis runs
/// with. A test build changes it only in a Writer profile or a home of its own.
fn may_change_writer() -> Result<(), (ErrorCode, &'static str)> {
    if std::env::var_os("IBIS_LIBREOFFICE_PROFILE").is_some_and(|path| !path.is_empty())
        || ibis_os::paths::may_change_home()
    {
        return Ok(());
    }
    Err((
        ErrorCode::SourceUnavailable,
        "This is a test build of Ibis, so it leaves your LibreOffice alone. Set IBIS_OWN_LIBRARY=1 to change it.",
    ))
}

/// Hand the extension to LibreOffice. Only its own prompt installs it.
pub fn setup() -> Result<(), (ErrorCode, String)> {
    may_change_writer().map_err(|(code, message)| (code, message.to_owned()))?;
    let program = program().ok_or_else(|| (ErrorCode::NotFound, "LibreOffice is not installed here.".to_owned()))?;
    if lacks_python(&program) {
        return Err((
            ErrorCode::NotFound,
            crate::catalogue::text(NEEDS_PYTHON_MESSAGE, None, &[]).unwrap_or_default(),
        ));
    }
    let file = save_extension().map_err(|(code, message)| (code, message.to_owned()))?;
    if !run(&program, &[&file.to_string_lossy()]) {
        return Err((
            ErrorCode::Internal,
            "LibreOffice did not open the Ibis add-on.".to_owned(),
        ));
    }
    Ok(())
}

fn save_extension() -> Result<PathBuf, (ErrorCode, &'static str)> {
    let folder = crate::identity::config_dir()
        .ok_or((ErrorCode::Internal, "Ibis has no settings folder."))?
        .join(crate::settings::PROFILE);
    std::fs::create_dir_all(&folder)
        .map_err(|_| (ErrorCode::Internal, "Ibis could not save the LibreOffice add-on."))?;
    // LibreOffice names its script URLs after the file, so it keeps this name.
    let file = folder.join(FILE);
    AtomicFile::new(&file, &extension())
        .and_then(AtomicFile::replace)
        .map_err(|_| (ErrorCode::Internal, "Ibis could not save the LibreOffice add-on."))?;
    Ok(file)
}

/// Register the bundled add-on for the current user when LibreOffice supplies
/// its extension manager. Call only after the person approves installation.
pub fn register_if_available() -> Result<(), (ErrorCode, &'static str)> {
    may_change_writer()?;
    let Some(mut command) = extension_manager() else {
        return Ok(());
    };
    let file = save_extension()?;
    run_extension_manager(command.args(["add", "--force"]).arg(file))
        .then_some(())
        .ok_or((
            ErrorCode::SourceUnavailable,
            "Quit LibreOffice and try again, or add Ibis from Ibis Settings.",
        ))
}

/// Take out only the Ibis extension installed for the current user.
pub fn take_out() -> Result<(), (ErrorCode, &'static str)> {
    if installed().is_none() {
        return Ok(());
    }
    may_change_writer()?;
    let error = (
        ErrorCode::SourceUnavailable,
        "Quit LibreOffice and try again, or remove Ibis in LibreOffice under Tools > Extensions.",
    );
    let mut command = extension_manager().ok_or(error)?;
    if !run_extension_manager(command.args(["remove", IDENTIFIER])) {
        return Err(error);
    }
    // LibreOffice retires unpacked files on its next invocation. Let it
    // collect them now so a second maintenance plan sees the removal.
    if installed().is_some() {
        let mut refresh = extension_manager().ok_or(error)?;
        if !run_extension_manager(refresh.arg("list")) || installed().is_some() {
            return Err(error);
        }
    }
    if let Some(config) = crate::identity::config_dir() {
        let _ = std::fs::remove_file(config.join(crate::settings::PROFILE).join(FILE));
    }
    Ok(())
}

fn extension_manager() -> Option<std::process::Command> {
    let program = program()?;
    let names: &[&str] = if cfg!(windows) {
        &["unopkg.com", "unopkg.exe"]
    } else {
        &["unopkg"]
    };
    let resolved = std::fs::canonicalize(&program).unwrap_or_else(|_| program.clone());
    let path = [&program, &resolved]
        .into_iter()
        .flat_map(|program| names.iter().map(|name| program.with_file_name(name)))
        .find(|path| path.is_file())?;
    let mut command = std::process::Command::new(path);
    // A fixture can supply a different profile. Pass that root to the tool as
    // well, so it never changes the default profile while testing.
    if std::env::var_os("IBIS_LIBREOFFICE_PROFILE").is_some_and(|path| !path.is_empty()) {
        let user = profile()?;
        if user.file_name()? != "user" {
            return None;
        }
        let root = url::Url::from_directory_path(user.parent()?).ok()?;
        command.arg(format!("-env:UserInstallation={root}"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    Some(command)
}

fn run_extension_manager(command: &mut std::process::Command) -> bool {
    use std::process::Stdio;
    let Ok(mut child) = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// The add-on's file name, which its script URLs name too.
const FILE: &str = "ibis.oxt";
/// The add-on's identifier in LibreOffice's extension list.
const IDENTIFIER: &str = "org.ibiscite.ibis";
/// How long a citation the picker sent waits for Writer to take it.
const FRESH: Duration = Duration::from_secs(60);
/// How long the picker waits for Writer to claim a citation before pasting it
/// as text instead. A running LibreOffice claims one in about half a second,
/// and the paste must still fit in the picker's paste deadline.
const CLAIM: Duration = Duration::from_millis(900);

const FILES: [(&str, &str); 9] = [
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
        "Jobs.xcu",
        include_str!("../../../plugins/libreoffice/extension/Jobs.xcu"),
    ),
    (
        "python/ibis_files.py",
        include_str!("../../../plugins/libreoffice/extension/python/ibis_files.py"),
    ),
    (
        "python/pythonpath/ibis_session.py",
        include_str!("../../../plugins/libreoffice/extension/python/pythonpath/ibis_session.py"),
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

/// Writer's file formats that keep citations live, by the name of the filter
/// that writes them, and whose way they are stored there: Writer's own marks,
/// or the fields Word keeps. Any other format has only their text. Writer
/// also writes fields into an old `.doc`, but then opens it without their text.
const FORMATS: &[(&str, &str)] = &[
    ("writer8", "writer"),
    ("writer8_template", "writer"),
    ("OpenDocument Text Flat XML", "writer"),
    ("writerglobal8", "writer"),
    ("writerglobal8_template", "writer"),
    ("MS Word 2007 XML", "word"),
    ("MS Word 2007 XML Template", "word"),
    ("MS Word 2007 XML VBA", "word"),
    ("Office Open XML Text", "word"),
    ("Office Open XML Text Template", "word"),
    ("Office Open XML Text VBA", "word"),
    ("Rich Text Format", "word"),
];

/// The words the add-on shows, by the key its macros use.
const WORDS: &[&str] = &[
    "step-insert",
    "step-bibliography",
    "step-refresh",
    "step-locator",
    "not-writer",
    "no-ibis",
    "no-picker",
    "failed",
    "selection",
    "document",
    "position",
    "program",
    "close",
    "reply",
    "format",
    "start",
    "open",
    "read-only",
    "paragraph",
    "field-changed",
    "no-citation",
    "unfinished",
    "open-first",
    "automation",
    "on-clipboard",
    "save-for-word",
    "word-plain",
    "format-plain",
];

/// The desktop runner uses the same keys as the live add-on, in CLI English.
pub fn writer_errors() -> std::collections::BTreeMap<String, String> {
    WORDS
        .iter()
        .map(|&key| {
            let id = format!("libreoffice-addon-{key}");
            let text =
                crate::catalogue::text_in(ibis_core::contract::Language::English, &id, None, &[("kind", "{kind}")]);
            (key.to_owned(), text.unwrap_or(id))
        })
        .collect()
}

/// The add-on this Ibis carries, as a LibreOffice extension file, in the
/// person's Ibis language: its menu and messages come from the catalogue.
fn extension() -> Vec<u8> {
    let language = crate::catalogue::language();
    let title = if language.review() == ibis_core::contract::Review::Machine {
        crate::catalogue::say(language, "language-preview-name", &[("name", "Ibis")])
    } else {
        "Ibis".to_owned()
    };
    let addon = |key: &str| crate::catalogue::say(language, &format!("libreoffice-addon-{key}"), &[("kind", "{kind}")]);
    // XML text: the menu file keeps its markup.
    let xml = |text: String| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut words: serde_json::Map<String, serde_json::Value> =
        WORDS.iter().map(|key| ((*key).to_owned(), addon(key).into())).collect();
    let word = |id: &str| crate::catalogue::say(language, id, &[]);
    for (key, id) in [
        ("step-restyle", "picker-word-restyle"),
        ("adopt-zotero", "word-pane-adopt-zotero"),
        ("style", "word-pane-style"),
        ("step-refresh-library", "word-pane-refresh-library"),
        ("embedded-kept", "word-pane-embedded-kept"),
        ("library-kept", "app-library-not-refreshed"),
        ("refusal-no-citations", "home-document-no-citations"),
        ("apply", "picker-apply"),
        ("cancel", "word-pane-cancel"),
        ("refusal-invalid-locator", "problem-invalid-locator"),
        ("not-saved", "refusal-not-written"),
    ] {
        words.insert(key.into(), word(id).into());
    }
    for term in ibis_core::contract::LocatorTerm::ALL {
        let Ok(serde_json::Value::String(name)) = serde_json::to_value(term) else {
            continue;
        };
        let key = format!("locator-{name}");
        words.insert(key.clone(), word(&key).into());
    }
    words.insert("title".into(), title.clone().into());
    for reason in [
        "no-style",
        "unknown-style",
        "unreadable-prefs",
        "unreadable-field",
        "zotero-confirmation",
        "same-id",
        "reference",
        "citation",
        "locator-not-printed",
        "style-cannot-write",
        "stalled",
        "too-large",
    ] {
        let key = format!("refusal-{reason}");
        words.insert(key.clone(), word(&format!("word-pane-{key}")).into());
    }
    let version = version();
    // JSON strings and this object of strings are also Python literals.
    let ibis = std::env::current_exe()
        .ok()
        .and_then(|path| path.into_os_string().into_string().ok())
        .map_or_else(|| "None".to_owned(), |path| serde_json::Value::String(path).to_string());
    let formats: serde_json::Map<String, serde_json::Value> = FORMATS
        .iter()
        .map(|(filter, kept)| ((*filter).to_owned(), (*kept).into()))
        .collect();
    let module = format!(
        "# Written by Ibis when it built this add-on.\nWORDS = {}\nFORMATS = {}\nIBIS = {ibis}\nMAX_FRAME = {}\n",
        serde_json::Value::Object(words),
        serde_json::Value::Object(formats),
        crate::protocol::MAX_RESPONSE_BYTES,
    );
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let files = FILES
        .iter()
        .map(|(name, text)| {
            let text = text
                .replace("@VERSION@", &version)
                .replace("@TITLE@", &xml(title.clone()))
                .replace("@ADD_CITATION@", &xml(addon("add-citation")))
                .replace("@ADD_BIBLIOGRAPHY@", &xml(addon("add-bibliography")))
                .replace("@RESTYLE@", &xml(addon("restyle")))
                .replace("@LOCATOR@", &xml(addon("locator")))
                .replace("@SAVE_FOR_WORD@", &xml(addon("save-for-word")))
                .replace("@REFRESH@", &xml(addon("refresh")))
                .replace("@REFRESH_LIBRARY@", &xml(word("word-pane-refresh-library")));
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

/// Ibis's release number plus the add-on revision. The revision lets Settings
/// offer an update to the secure add-on even within the same Ibis release.
fn version() -> String {
    let version = ibis_core::VERSION;
    let release = version.find(['-', '+']).map_or(version, |end| &version[..end]);
    format!("{release}.7")
}

/// LibreOffice's `soffice` here, if it is installed where its installers put it.
fn program() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("IBIS_LIBREOFFICE_PROGRAM").filter(|name| !name.is_empty()) {
        return Some(PathBuf::from(named)).filter(|path| path.is_absolute() && path.is_file());
    }
    let home = std::env::home_dir();
    let mut places: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        places.push("/Applications/LibreOffice.app/Contents/MacOS/soffice".into());
        places.extend(home.map(|home| home.join("Applications/LibreOffice.app/Contents/MacOS/soffice")));
    } else if cfg!(windows) {
        for root in ["ProgramFiles", "ProgramFiles(x86)"] {
            places.extend(
                crate::system_actions::destinations::absolute_env(root)
                    .map(|root| root.join(r"LibreOffice\program\soffice.exe")),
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

/// The message shown when LibreOffice has no Python support.
pub const NEEDS_PYTHON_MESSAGE: &str = "settings-libreoffice-python";

/// Debian and Ubuntu package LibreOffice's Python support separately, and
/// LibreOffice refuses the add-on without it. Only a real program folder can
/// answer; a wrapper script elsewhere says nothing.
fn lacks_python(program: &Path) -> bool {
    let program = std::fs::canonicalize(program).unwrap_or_else(|_| program.to_owned());
    cfg!(target_os = "linux")
        && program.with_file_name("soffice.bin").is_file()
        && !program.with_file_name("pythonscript.py").is_file()
}

/// LibreOffice's user profile, which lists the extensions the person installed.
fn profile() -> Option<PathBuf> {
    use crate::system_actions::destinations::{absolute_env, host_config};
    if std::env::var_os("IBIS_LIBREOFFICE_PROFILE").is_some() {
        return absolute_env("IBIS_LIBREOFFICE_PROFILE");
    }
    let folder = if cfg!(any(windows, target_os = "macos")) {
        "LibreOffice"
    } else {
        "libreoffice"
    };
    Some(host_config()?.join(folder).join("4/user"))
}

/// LibreOffice leaves unpacked copies behind, even when an extension was
/// disabled. Only its active bundle registration names an installed copy.
pub fn installed() -> Option<String> {
    #[derive(Deserialize)]
    struct Registry {
        #[serde(default, rename = "extension")]
        extensions: Vec<Registration>,
    }
    #[derive(Deserialize)]
    struct Registration {
        #[serde(rename = "@url")]
        url: String,
        #[serde(default, rename = "@revoked")]
        revoked: bool,
    }

    let cache = profile()?.join("uno_packages/cache");
    let db = cache.join("registry/com.sun.star.comp.deployment.bundle.PackageRegistryBackend/backenddb.xml");
    let registry: Registry = quick_xml::de::from_str(&std::fs::read_to_string(db).ok()?).ok()?;
    let packages = cache.join("uno_packages");
    std::fs::read_dir(packages).ok()?.flatten().find_map(|entry| {
        let folder = entry.path().join(FILE);
        let url = format!(
            "vnd.sun.star.expand:$UNO_USER_PACKAGES_CACHE/uno_packages/{}/{FILE}",
            entry.file_name().to_str()?
        );
        if !registry.extensions.iter().any(|r| !r.revoked && r.url == url)
            || !folder.join("python/ibis.py").is_file()
            || !folder.join("python/pythonpath/ibis_build.py").is_file()
            || !folder.join("python/pythonpath/ibis_writer.py").is_file()
        {
            return None;
        }
        described_version(&std::fs::read_to_string(folder.join("description.xml")).ok()?)
    })
}

fn described_version(description: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Description {
        identifier: Value,
        version: Value,
    }
    #[derive(Deserialize)]
    struct Value {
        #[serde(rename = "@value")]
        value: String,
    }
    let data: Description = quick_xml::de::from_str(description).ok()?;
    (data.identifier.value == IDENTIFIER && !data.version.value.is_empty()).then_some(data.version.value)
}

/// Where the picker leaves a citation for Writer: a folder of its own in
/// Ibis's settings folder, closed to everyone else and checked. Only Ibis
/// reads it; the add-on never does.
fn request_path() -> Option<PathBuf> {
    let folder = ibis_os::paths::config_dir()?
        .join(crate::settings::PROFILE)
        .join("libreoffice");
    ibis_os::paths::private_folder(&folder).ok()?;
    Some(folder.join("request.json"))
}

/// What waits for Writer: the citation the picker chose.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    token: String,
    citation: PickerWordCitation,
    /// Seconds since 1970 when the picker sent it.
    sent: u64,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Leaves `request` for Writer whole, readable by this person only.
fn leave(path: &Path, request: &Request) -> io::Result<()> {
    let text = serde_json::to_vec(request).map_err(io::Error::other)?;
    if text.len() as u64 > ibis_os::paths::MAX_SETTINGS_BYTES {
        return Err(ibis_os::paths::settings_too_large());
    }
    AtomicFile::new(path, &text)?.create()
}

fn read(path: &Path) -> io::Result<Request> {
    let limit = ibis_os::paths::MAX_SETTINGS_BYTES;
    let mut bytes = Vec::new();
    ibis_os::paths::open_private_file(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(ibis_os::paths::settings_too_large());
    }
    serde_json::from_slice(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn fresh(request: &Request) -> bool {
    now().saturating_sub(request.sent) <= FRESH.as_secs()
}

/// Serialize publication, claim and withdrawal, never the host command.
/// A delayed macro may see a newer request, but cannot consume it.
fn lock(path: &Path) -> io::Result<std::fs::File> {
    let lock = open_private(&path.with_extension("lock"))?;
    lock_within(&lock, Duration::from_millis(150))?;
    Ok(lock)
}

fn stage(path: &Path, request: &Request) -> io::Result<()> {
    let _lock = lock(path)?;
    match read(path) {
        Ok(pending) if fresh(&pending) => return Err(io::ErrorKind::AlreadyExists.into()),
        Ok(_) => std::fs::remove_file(path)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error)
            if error.kind() == io::ErrorKind::InvalidData
                && path.metadata()?.modified()?.elapsed().is_ok_and(|age| age > FRESH) =>
        {
            std::fs::remove_file(path)?
        }
        Err(error) => return Err(error),
    }
    leave(path, request)
}

/// Only the side that removes its own request may write anything. A lost
/// acknowledgement, a missing file or a failed removal never permits paste.
fn consume(path: &Path, token: &str) -> Option<Request> {
    let _lock = lock(path).ok()?;
    let request = read(path).ok()?;
    if request.token != token {
        return None;
    }
    std::fs::remove_file(path).ok()?;
    Some(request)
}

pub fn take(token: &str) -> Option<PickerWordCitation> {
    consume(&request_path()?, token).filter(fresh).map(|r| r.citation)
}

/// The script URL that runs `function` from the add-on in a running LibreOffice.
pub fn script(function: &str) -> String {
    format!("vnd.sun.star.script:{FILE}|python|ibis.py${function}?language=Python&location=user:uno_packages")
}

/// Whether this Ibis's own add-on is in LibreOffice, so a citation can go straight in.
pub(crate) fn ready() -> bool {
    program().is_some() && installed().is_some_and(|installed| installed == version())
}

/// Have an open Writer load the add-on before it is needed. The first command
/// after LibreOffice starts loads Python, which takes longer than a citation
/// waits to be claimed. `insert` without a token does nothing. Only Linux is
/// known to pass this on without bringing LibreOffice to the front.
pub(crate) fn warm() {
    if cfg!(target_os = "linux")
        && let Some(program) = program()
    {
        run(&program, &[script("insert()").as_str()]);
    }
}

/// A claim means Writer took the request, but insertion can still fail.
/// Only an unsent or successfully withdrawn request allows a normal paste.
pub fn cite(citation: &PickerWordCitation) -> Option<DestinationSend> {
    let program = program()?;
    if !ready() {
        return None;
    }
    send(&program, &request_path()?, citation, CLAIM)
}

fn send(program: &Path, path: &Path, citation: &PickerWordCitation, claim: Duration) -> Option<DestinationSend> {
    let token = crate::library::identity::random_id().ok()?;
    let request = Request {
        token: token.clone(),
        citation: citation.clone(),
        sent: now(),
    };
    stage(path, &request).ok()?;
    if run(program, &[script(&format!("insert({token})")).as_str()]) {
        let until = Instant::now() + claim;
        while let Some(remaining) = until.checked_duration_since(Instant::now()) {
            match std::fs::symlink_metadata(path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(DestinationSend::Unconfirmed),
                Err(_) => break,
                Ok(_) => std::thread::sleep(remaining.min(Duration::from_millis(15))),
            }
        }
    }
    consume(path, &token).is_none().then_some(DestinationSend::Unconfirmed)
}

/// Hands `arguments` to LibreOffice's command line, which passes them to the
/// running LibreOffice, or starts it.
fn run(program: &Path, arguments: &[&str]) -> bool {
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

    // Asked without setting anything up: a broken guard must not reach this computer's Writer.
    #[test]
    fn a_test_build_leaves_writer_alone() {
        assert!(may_change_writer().is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_libreoffice_without_python_support_is_told_apart() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("program/soffice");
        std::fs::create_dir(program.parent().unwrap()).unwrap();
        std::fs::write(&program, "").unwrap();
        // A wrapper alone says nothing about LibreOffice.
        assert!(!lacks_python(&program));
        std::fs::write(program.with_file_name("soffice.bin"), "").unwrap();
        assert!(lacks_python(&program));
        // Distributions link their command to the program folder.
        let link = folder.path().join("soffice");
        std::os::unix::fs::symlink(&program, &link).unwrap();
        assert!(lacks_python(&link));
        std::fs::write(program.with_file_name("pythonscript.py"), "").unwrap();
        assert!(!lacks_python(&link));
    }

    #[test]
    fn the_add_on_names_this_version_and_its_files() {
        let bytes = extension();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut description = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("description.xml").unwrap(), &mut description).unwrap();
        assert_eq!(described_version(&description).as_deref(), Some(version().as_str()));
        assert!(!version().contains(['-', '+']));
        for (name, _) in FILES {
            assert!(archive.by_name(name).is_ok(), "{name}");
        }
        // The menu's script URLs name the add-on's file and existing functions.
        let menu = FILES.iter().find(|(name, _)| *name == "Addons.xcu").unwrap().1;
        let macros = FILES.iter().find(|(name, _)| *name == "python/ibis.py").unwrap().1;
        let functions: Vec<_> = menu
            .split("ibis.py$")
            .skip(1)
            .map(|rest| rest.split_once('?').unwrap().0)
            .collect();
        assert!(functions.contains(&"save_for_word"));
        for function in functions {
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
        for &key in WORDS {
            let said = crate::catalogue::say(None, &format!("libreoffice-addon-{key}"), &[("kind", "{kind}")]);
            assert!(!said.starts_with("libreoffice-addon-") && words.contains(key), "{key}");
        }
        let built: String =
            serde_json::from_str(words.lines().find_map(|line| line.strip_prefix("IBIS = ")).unwrap()).unwrap();
        assert!(Path::new(&built).is_absolute());
        assert_eq!(PathBuf::from(built), std::env::current_exe().unwrap());
    }

    #[test]
    fn writer_menu_and_error_words_follow_the_interface_language() {
        use ibis_core::contract::{Language, Review};
        for language in Language::ALL {
            let _speaking = crate::catalogue::speak(language);
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(extension())).unwrap();
            let mut read = |name| {
                let mut text = String::new();
                std::io::Read::read_to_string(&mut archive.by_name(name).unwrap(), &mut text).unwrap();
                text
            };
            let menu = read("Addons.xcu");
            let title = crate::catalogue::say(language, "language-preview-name", &[("name", "Ibis")]);
            assert_eq!(menu.contains(&title), language.review() == Review::Machine);
            let words = read("python/pythonpath/ibis_build.py");
            let problem = crate::catalogue::say(language, "libreoffice-addon-paragraph", &[]);
            assert!(words.contains(&problem));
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
            format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n{claim}", handed.display()),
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
        assert_eq!(
            send(&program, &path, &citation, Duration::from_secs(5)),
            Some(DestinationSend::Unconfirmed)
        );
        let taken = path.with_extension("taken");
        let request = read(&taken).unwrap();
        let token = request.token.clone();
        assert_eq!(
            std::fs::read_to_string(&handed).unwrap().trim(),
            script(&format!("insert({token})"))
        );
        assert_eq!(std::fs::metadata(&taken).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::rename(&taken, &path).unwrap();
        assert_eq!(send(&program, &path, &citation, CLAIM), None);
        assert!(consume(&path, "late").is_none());
        assert_eq!(consume(&path, &token).unwrap().citation, citation);
        assert!(consume(&path, &token).is_none());
        let (program, _) = soffice(folder.path(), &path, false);
        assert_eq!(send(&program, &path, &citation, Duration::from_millis(200)), None);
        assert!(!path.exists());
        leave(
            &path,
            &Request {
                sent: now() - 600,
                ..request
            },
        )
        .unwrap();
        assert!(consume(&path, &token).filter(fresh).is_none());
        leave(
            &path,
            &Request {
                token: token.clone(),
                citation,
                sent: now(),
            },
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(consume(&path, &token).is_none());
    }

    #[test]
    fn writer_and_withdrawal_cannot_both_win() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("request.json");
        let request = Request {
            token: "race".into(),
            sent: now(),
            citation: PickerWordCitation {
                style: "apa".into(),
                references: Vec::new(),
            },
        };
        stage(&path, &request).unwrap();
        std::thread::scope(|scope| {
            let claim = scope.spawn(|| consume(&path, "race"));
            let withdrawal = consume(&path, "race");
            assert_ne!(withdrawal.is_some(), claim.join().unwrap().is_some());
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_planted_request_link_is_refused_without_consuming_its_target() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("request.json");
        let target = folder.path().join("planted.json");
        let citation = PickerWordCitation {
            style: "apa".into(),
            references: Vec::new(),
        };
        leave(
            &target,
            &Request {
                token: "test".into(),
                citation,
                sent: now(),
            },
        )
        .unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        assert!(consume(&path, "test").is_none());
        assert!(target.is_file());
    }

    #[test]
    fn a_failed_writer_launch_releases_the_request_for_paste() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("request.json");
        let citation = PickerWordCitation {
            style: "apa".into(),
            references: Vec::new(),
        };
        assert_eq!(send(&folder.path().join("missing"), &path, &citation, CLAIM), None);
        assert!(!path.exists());
    }

    #[test]
    fn setup_rejects_unrelated_or_malformed_writer_metadata() {
        for xml in [
            r#"<description><identifier value="another"/><version value="1"/></description>"#,
            r#"<description><identifier value="org.ibiscite.ibis"/><version/><other value="1"/></description>"#,
            r#"<description><identifier value="org.ibiscite.ibis"/><version value="1"/>"#,
        ] {
            assert_eq!(described_version(xml), None);
        }
    }
}

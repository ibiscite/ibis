//! Live citations in LibreOffice Writer through the Ibis add-on.
//!
//! The add-on (`plugins/libreoffice/extension`) is a few Python macros that
//! read and change the open document; `ibis libreoffice edit` decides what to
//! write. Settings hands the add-on to LibreOffice's own prompt. Confirmed
//! installation and removal use LibreOffice's extension manager. The picker reaches the open
//! window by handing LibreOffice's own command line a script URL, which a
//! running LibreOffice runs in place. The citation waits in a file only this
//! person can read, which the add-on's `insert` takes once.
use crate::service::now_ms as now;
use crate::{Asked, Corrected};
use ibis_core::contract::{
    ErrorCode, Fingerprint,
    picker::{PickerHistoryDocument, PickerWordCitation},
};
use ibis_os::atomic_file::{AtomicFile, create_private};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
    if installed().is_none() || program().is_none() {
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
    let resolved = ibis_sources::real_path(&program).unwrap_or_else(|_| program.clone());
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
/// No citation waits for Writer longer than this, whatever its request says.
const LONGEST: Duration = Duration::from_secs(5);
/// A citation Writer took is on its way in. A long paper on a busy computer needs
/// more than [`LONGEST`], so Ibis listens this much longer while the add-on works on it.
const AT_WORK: Duration = Duration::from_secs(30);
/// Files of older deliveries are removed.
const OLD: Duration = Duration::from_secs(120);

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
    "step-change",
    "no-entries",
    "unlink-body",
    "left-out",
    "no-ibis",
    "no-picker",
    "failed",
    "selection",
    "not-in-citation",
    "kept-edited",
    "restore-edited",
    "kept-held",
    "kept-held-revision",
    "kept-held-link",
    "kept-held-note",
    "kept-held-picture",
    "copied",
    "save-hidden",
    "save-stale",
    "typed-protected",
    "file-kept",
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
    "citation-changed",
    "no-citation",
    "unfinished",
    "open-first",
    "automation",
    "save-for-word",
    "word-plain",
    "word-beside",
    "word-held",
    "format-plain",
];

/// The desktop runner uses the same keys as the live add-on, in CLI English.
pub fn writer_errors() -> std::collections::BTreeMap<String, String> {
    WORDS
        .iter()
        .map(|&key| {
            let id = format!("libreoffice-addon-{key}");
            let text = crate::catalogue::text_in(
                ibis_core::contract::Language::English,
                &id,
                None,
                &[("kind", "{kind}"), ("entry", "{entry}")],
            );
            (key.to_owned(), text.unwrap_or(id))
        })
        .collect()
}

/// Only a move into a note can carry a deleted inline citation through a restyle.
pub fn writes_notes(style: &str) -> bool {
    crate::settings::custom_styles::resolve(style, None).is_ok_and(|style| style.writes_notes())
}

/// The saved title can outlive the file. Its content id means nothing to a reader.
pub fn missing_style(title: &str) -> String {
    let message = crate::catalogue::say(None, "word-pane-refusal-unknown-style", &[]);
    if crate::outputs::is_custom_style(title) {
        message
    } else {
        format!("{title}\n{message}")
    }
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
    let addon = |key: &str| {
        crate::catalogue::say(
            language,
            &format!("libreoffice-addon-{key}"),
            &[("kind", "{kind}"), ("entry", "{entry}")],
        )
    };
    // XML text: the menu file keeps its markup.
    let xml = |text: String| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut words: serde_json::Map<String, serde_json::Value> =
        WORDS.iter().map(|key| ((*key).to_owned(), addon(key).into())).collect();
    let word = |id: &str| crate::catalogue::say(language, id, &[]);
    for (key, id) in [
        ("step-restyle", "picker-word-restyle"),
        ("adopt-zotero", "word-pane-adopt-zotero"),
        ("style", "word-pane-style"),
        ("language", "word-pane-language"),
        ("style-language", "word-pane-style-language"),
        ("include_url", "word-pane-include-paginated-urls"),
        ("journal_abbreviations", "word-pane-use-medline-abbreviations"),
        ("delay_updates", "word-pane-delay-updates"),
        ("step-entries", "word-pane-edit-bibliography"),
        ("step-unlink", "word-pane-unlink"),
        ("unlink-title", "word-pane-unlink-title"),
        ("unlink-tracked", "word-pane-unlink-tracked"),
        ("unlink-confirm", "word-pane-unlink-confirm"),
        ("step-typed", "word-pane-find-typed"),
        ("typed-none", "libreoffice-addon-typed-none"),
        ("typed-no-library", "word-pane-no-library"),
        ("typed-notes", "word-pane-action-typed-notes"),
        ("typed-changed", "word-pane-action-typed-changed"),
        ("typed-work-changed", "word-pane-action-typed-work-changed"),
        ("typed-pick", "word-pane-pick"),
        ("typed-reference", "picker-native-other-reference"),
        ("entry-text", "word-pane-entry-text"),
        ("omit-entry", "word-pane-omit-entry"),
        ("restore-entry", "word-pane-restore-entry"),
        ("step-undo", "word-pane-undo-change"),
        ("step-refresh-library", "word-pane-refresh-library"),
        ("library-kept", "app-library-not-refreshed"),
        ("refusal-no-citations", "home-document-no-citations"),
        ("refusal-unreadable-field", "libreoffice-addon-refusal-unreadable-field"),
        ("apply", "picker-apply"),
        ("cancel", "word-pane-cancel"),
        ("not-saved", "refusal-not-written"),
        ("nothing-to-undo", "refusal-nothing-to-undo"),
    ] {
        words.insert(key.into(), word(id).into());
    }
    let repair = crate::catalogue::say(language, "word-pane-typed-repair", &[("count", "{count}")]);
    words.insert("typed-repair".into(), repair.into());
    words.insert("title".into(), title.clone().into());
    for reason in [
        "no-style",
        "unreadable-prefs",
        "zotero-confirmation",
        "second-bibliography",
        "same-id",
        "reference",
        "another-work",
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
                .replace("@CHANGE@", &xml(addon("change")))
                .replace("@ENTRIES@", &xml(word("word-pane-edit-bibliography") + "…"))
                .replace("@TYPED@", &xml(word("word-pane-find-typed") + "…"))
                .replace("@UNLINK@", &xml(word("word-pane-unlink") + "…"))
                .replace("@SAVE_FOR_WORD@", &xml(addon("save-for-word")))
                .replace("@REFRESH@", &xml(addon("refresh")))
                .replace("@UNDO@", &xml(word("word-pane-undo-change")))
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

/// Ibis's release number, then a number made from the add-on's files, so any
/// change to them has Settings offer an update, even within the same release.
fn version() -> String {
    static FILES_NUMBER: std::sync::LazyLock<u32> = std::sync::LazyLock::new(|| {
        let mut hash = Sha256::new();
        for text in FILES.iter().flat_map(|(name, text)| [name, text]) {
            hash.update(text.len().to_le_bytes());
            hash.update(text);
        }
        let hash = hash.finalize();
        // LibreOffice reads each part of a version as a positive number.
        u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]) >> 1
    });
    let version = ibis_core::VERSION;
    let release = version.find(['-', '+']).map_or(version, |end| &version[..end]);
    format!("{release}.{}", *FILES_NUMBER)
}

/// LibreOffice's `soffice` here, if it is installed where its installers put it.
fn program() -> Option<PathBuf> {
    #[cfg(test)]
    if STAND_IN.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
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
    places.into_iter().find(|path| path.is_file() && !lacks_writer(path))
}

/// Ibis's own .deb brings LibreOffice's Python support, and with it the shared
/// part of LibreOffice. Without Writer there is nothing to set up.
fn lacks_writer(program: &Path) -> bool {
    let program = ibis_sources::real_path(program).unwrap_or_else(|_| program.to_owned());
    cfg!(target_os = "linux")
        && program.starts_with("/usr/lib/libreoffice")
        && !program.with_file_name("libswlo.so").exists()
}

/// The message shown when LibreOffice has no Python support.
pub const NEEDS_PYTHON_MESSAGE: &str = "settings-libreoffice-python";

/// Debian and Ubuntu package LibreOffice's Python support separately, and
/// LibreOffice refuses the add-on without it. Only a real program folder can
/// answer; a wrapper script elsewhere says nothing.
fn lacks_python(program: &Path) -> bool {
    let program = ibis_sources::real_path(program).unwrap_or_else(|_| program.to_owned());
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

/// Where the picker leaves citations for Writer: a folder of its own in
/// Ibis's settings folder, closed to everyone else and checked. Only Ibis
/// reads it; the add-on never does.
fn requests() -> Option<PathBuf> {
    let folder = ibis_os::paths::config_dir()?
        .join(crate::settings::PROFILE)
        .join("libreoffice");
    ibis_os::paths::private_folder(&folder).ok()?;
    Some(folder)
}

/// Add Citation and Edit Citation pass the opening through the CLI's standard input.
/// A launch that closes the picker must never scope the next shortcut.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    token: String,
    /// Only this opening can retrieve its field. An ordinary launch has none.
    pub(crate) correction: Option<Asked>,
    // The add-on holds the model identity even without a saved file.
    pub(crate) document: Option<PickerHistoryDocument>,
    /// The numbered properties that hold the document's style.
    #[serde(default)]
    properties: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize)]
struct Waiting {
    opening: Opening,
    until_ms: u64,
}

impl Opening {
    pub fn can_correct(field: &Asked) -> bool {
        crate::picker::correction::readable(&field.code)
    }

    /// Read only the add-on's existing snapshot. A first write creates the
    /// stamp, so asking the write planner for a page here would invent an ID.
    pub(crate) fn style_and_id(&self) -> (Option<String>, Option<Fingerprint>) {
        let document = crate::word::Snapshot::new(String::new(), self.properties.clone(), vec![]);
        let app = crate::FieldsApp::Libreoffice;
        let id = document.prefs.as_deref().and_then(|xml| {
            let value = crate::service::document::stamp(app, xml, None)?.1?;
            let (id, mark) = value.split_once(':')?;
            let (id, _): (Fingerprint, Fingerprint) = serde_json::from_value(serde_json::json!([id, mark])).ok()?;
            Some(id)
        });
        (document.style(app), id)
    }

    /// Writer runs the menu command synchronously. Never wait here for the
    /// picker to read the offer: it may need Writer to answer a selection query,
    /// or another window may handle the launch without opening the picker.
    pub fn launch(
        &self,
        toggle: impl FnOnce(&str) -> Result<(), ibis_core::contract::EngineError>,
    ) -> Result<(), ibis_core::contract::EngineError> {
        let settings = ibis_os::paths::settings_file().ok_or(ErrorCode::SourceUnavailable)?;
        self.launch_beside(&settings, toggle)
    }

    fn launch_beside(
        &self,
        settings: &Path,
        toggle: impl FnOnce(&str) -> Result<(), ibis_core::contract::EngineError>,
    ) -> Result<(), ibis_core::contract::EngineError> {
        let token = self.offer_beside(settings).ok_or(ErrorCode::SourceUnavailable)?;
        let launched = toggle(&token);
        if launched.is_err() {
            let _ = std::fs::remove_file(settings.with_file_name("libreoffice").join(format!("{token}.opening")));
        }
        launched
    }

    pub(crate) fn offer_beside(&self, settings: &Path) -> Option<String> {
        let folder = settings.parent()?.join("libreoffice");
        let settings = crate::settings::load(settings);
        let saved = settings.cites().ok()?;
        ibis_os::paths::private_folder(&folder).ok()?;
        sweep(&folder);
        let mut offer = self.clone();
        if !saved.portable.recent_citations() || !saved.portable.word_fields() {
            offer.document = None;
        }
        offer.offer_in(&folder, now())
    }

    fn offer_in(&self, folder: &Path, at: u64) -> Option<String> {
        let path = Handoff::new(folder, &self.token)?.request.with_extension("opening");
        if !self.document.as_ref().is_none_or(crate::recents::valid_document) {
            return None;
        }
        let bytes = serde_json::to_vec(&Waiting {
            opening: self.clone(),
            until_ms: at + OPENS_WITHIN.as_millis() as u64,
        })
        .ok()?;
        if bytes.len() as u64 > ibis_os::paths::MAX_SETTINGS_BYTES {
            return None;
        }
        let mut file = create_private(&path).ok()?;
        file.write_all(&bytes).ok()?;
        Some(self.token.clone())
    }
}

pub(crate) fn opened(settings: &Path, token: &str) -> Option<Opening> {
    let folder = settings.parent()?.join("libreoffice");
    ibis_os::paths::private_folder(&folder).ok()?;
    opening_in(&folder, token, now())
}

fn opening_in(folder: &Path, token: &str, at: u64) -> Option<Opening> {
    let path = Handoff::new(folder, token)?.request.with_extension("opening");
    let waiting: Waiting = read(&path).ok()?;
    std::fs::remove_file(path).ok()?;
    let left = waiting.until_ms.checked_sub(at)?;
    (left <= OPENS_WITHIN.as_millis() as u64
        && waiting.opening.token == token
        && waiting
            .opening
            .document
            .as_ref()
            .is_none_or(crate::recents::valid_document))
    .then_some(waiting.opening)
}

/// An app that has to start first takes this long at most.
const OPENS_WITHIN: Duration = Duration::from_secs(20);

/// What waits for Writer: the citation the picker chose.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    token: String,
    citation: PickerWordCitation,
    /// Instead of a new one: the citation this changes, and what it becomes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    corrected: Option<Corrected>,
    /// Until when Writer may take it, in milliseconds since 1970. A stopped Ibis
    /// can't take it back, and the person may be in another document by then.
    until_ms: u64,
}

/// Leaves `request` for Writer whole, readable by this person only. It never
/// waits for the disk: a flush can outlast the time a citation has.
fn leave(path: &Path, request: &impl Serialize) -> io::Result<()> {
    let text = serde_json::to_vec(request).map_err(io::Error::other)?;
    if text.len() as u64 > ibis_os::paths::MAX_SETTINGS_BYTES {
        return Err(ibis_os::paths::settings_too_large());
    }
    AtomicFile::new(path, &text)?.replace_unflushed()
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<T> {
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
    request
        .until_ms
        .checked_sub(now())
        .is_some_and(|left| left <= LONGEST.as_millis() as u64)
}

/// One citation on its way to Writer. Writer takes it, or Ibis takes it back.
#[derive(Debug, PartialEq, Eq)]
struct Handoff {
    request: PathBuf,
    taken: PathBuf,
}

/// The claim this process has, locked while it works on the citation.
static HELD: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

fn let_go() {
    HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
}

/// Who has a citation after one side tried to take it.
#[derive(Debug, PartialEq, Eq)]
enum Taking {
    Mine,
    Theirs,
    /// The file system refused. The other side may still take it.
    Unknown,
}

impl Handoff {
    /// `token` names files, so only what Ibis makes counts: 32 hexadecimal digits.
    fn new(folder: &Path, token: &str) -> Option<Self> {
        (token.len() == 32 && token.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))).then(|| Self {
            request: folder.join(format!("{token}.json")),
            taken: folder.join(format!("{token}.taken")),
        })
    }

    /// The one step both sides compete for: only one can create the file, on
    /// every system and however late. Renaming the request would not do, because
    /// on Windows two renames of a file that is already open can both succeed.
    fn take(&self) -> Taking {
        match create_private(&self.taken) {
            Ok(claim) => {
                // Held until the answer, or until this process ends: Ibis waits no longer.
                let _ = claim.try_lock();
                *HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(claim);
                Taking::Mine
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Taking::Theirs,
            Err(_) => Taking::Unknown,
        }
    }

    /// Whether the process that took the citation still works on it.
    fn at_work(&self) -> bool {
        std::fs::File::open(&self.taken)
            .is_ok_and(|claim| matches!(claim.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock)))
    }

    /// The add-on's final answer, read once.
    fn answered(&self) -> Option<Answer> {
        let answer = read(&self.request).ok()?;
        let _ = std::fs::remove_file(&self.request);
        Some(answer)
    }

    fn is_taken(&self) -> bool {
        std::fs::symlink_metadata(&self.taken).is_ok()
    }
}

/// Removes what deliveries that ended left behind, and nothing else. Writer may
/// still read the newest ones.
fn sweep(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let ours = path
            .file_stem()
            .and_then(|token| Handoff::new(folder, token.to_str()?))
            .is_some_and(|handoff| {
                path == handoff.request || path == handoff.taken || path == handoff.request.with_extension("opening")
            });
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > OLD));
        if ours && old {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The citation for Writer, once. What Ibis took back, or left too long ago, stays out.
fn take_from(folder: &Path, token: &str) -> Option<(PickerWordCitation, Option<Corrected>)> {
    let handoff = Handoff::new(folder, token)?;
    // Read first: a citation that isn't used must not count as taken.
    let request: Request = read(&handoff.request).ok()?;
    if request.token != token || !fresh(&request) || handoff.take() != Taking::Mine {
        return None;
    }
    let _ = std::fs::remove_file(&handoff.request);
    // Held up since the check, it may be long over, and Ibis may have pasted.
    fresh(&request).then_some((request.citation, request.corrected))
}

pub fn take(token: &str) -> Option<(PickerWordCitation, Option<Corrected>)> {
    take_from(&requests()?, token)
}

/// The script URL that runs `function` from the add-on in a running LibreOffice.
pub fn script(function: &str) -> String {
    format!("vnd.sun.star.script:{FILE}|python|ibis.py${function}?language=Python&location=user:uno_packages")
}

/// A LibreOffice that has the add-on and never takes a citation.
#[cfg(test)]
pub(crate) static STAND_IN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A Writer that does this with the token of each citation it is offered.
#[cfg(test)]
pub(crate) static TAKES: std::sync::Mutex<Option<fn(&str)>> = std::sync::Mutex::new(None);

/// The claim on this citation, as the add-on's process holds it while it works.
#[cfg(test)]
#[cfg(target_os = "linux")]
pub(crate) fn held(token: &str) -> std::fs::File {
    let handoff = Handoff::new(&requests().unwrap(), token).unwrap();
    assert_eq!(handoff.take(), Taking::Mine);
    HELD.lock().unwrap().take().unwrap()
}

/// Whether this Ibis's own add-on is in LibreOffice, so a citation can go straight in.
pub(crate) fn ready() -> bool {
    #[cfg(test)]
    if STAND_IN.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    program().is_some() && installed().is_some_and(|installed| installed == version())
}

/// A claim alone is never proof of a write. Keep the claim file in place
/// even after the result is read, so a late process cannot claim it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    Damaged(String),
    Changed,
    Failed,
}

impl Refusal {
    pub fn sentence(&self, language: Option<ibis_core::contract::Language>) -> String {
        match self {
            Self::Damaged(message) => message.clone(),
            Self::Changed => crate::catalogue::say(language, "picker-word-refused", &[("reason", "changed")]),
            Self::Failed => crate::catalogue::say(language, "libreoffice-addon-failed", &[]),
        }
    }
}

pub type Answer = crate::picker::DocumentEnd<Refusal>;

/// Only the process that took the request may leave an answer in its place.
pub fn answer(token: &str, result: Answer) {
    if let Some(handoff) = requests().and_then(|folder| Handoff::new(&folder, token))
        && handoff.is_taken()
    {
        let _ = leave(&handoff.request, &result);
        let_go();
    }
}

/// When the picker opened, and how many windows LibreOffice had then (0 for unknown).
/// By it Writer knows the document that was in front, the only one that may get the citation.
#[derive(Clone, Copy)]
pub(crate) struct Opened {
    /// By the computer's clock. An `Instant` can stand still while it sleeps.
    at: u64,
    windows: usize,
}

impl Opened {
    pub fn now(writer: bool) -> Self {
        Self {
            at: now(),
            windows: writer.then(ibis_os::windows::libreoffice).flatten().unwrap_or(0),
        }
    }
}

/// What became of a citation by the end of its request.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Given {
    Ended(Answer),
    /// The add-on took it and still works on it.
    AtWork(AtWork),
}

/// A citation the add-on still works on. Ask now and then: nothing else in Ibis
/// may wait for a slow Writer, neither its windows nor another process.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AtWork {
    handoff: Handoff,
    until: Instant,
}

impl AtWork {
    /// The end, once there is one. Without an answer nobody can say whether it went in.
    pub fn ended(&self) -> Option<Answer> {
        // Asked first: an answer left just before the claim was let go still counts.
        let over = Instant::now() >= self.until || !self.handoff.at_work();
        self.handoff.answered().or_else(|| over.then_some(Answer::Unknown))
    }
}

/// Send a citation into Writer and wait until `until` for Writer to take it.
/// Writer having taken it does not prove the insertion. Only a citation that was
/// never sent, or that Ibis took back, allows a normal paste.
/// It refuses unless the document in front when the picker was `opened` still is.
pub(crate) fn cite(
    citation: &PickerWordCitation,
    corrected: Option<&Corrected>,
    opening: Option<&str>,
    opened: Opened,
    pressed: Instant,
    until: Instant,
    authorize: impl FnOnce() -> bool,
) -> Option<Given> {
    #[cfg(test)]
    if let Some(take) = *TAKES.lock().unwrap() {
        let soon = until.min(Instant::now() + Duration::from_millis(100));
        return send(&requests()?, (citation, corrected), soon, authorize, |token| {
            take(token);
            true
        });
    }
    let program = program()?;
    if !ready() {
        return None;
    }
    let ago = |moment: Instant| now() - moment.elapsed().as_millis() as u64;
    let (pressed, opened, windows) = (ago(pressed), opened.at, opened.windows);
    send(&requests()?, (citation, corrected), until, authorize, |token| {
        let call = match opening {
            Some(opening) => format!("insert_for({token},{pressed},{opened},{windows},{opening})"),
            None => format!("insert({token},{pressed},{opened},{windows})"),
        };
        run(&program, &[&script(&call)])
    })
}

/// `ask` has Writer take the citation with this token, and says whether it could.
fn send(
    folder: &Path,
    (citation, corrected): (&PickerWordCitation, Option<&Corrected>),
    until: Instant,
    authorize: impl FnOnce() -> bool,
    ask: impl FnOnce(&str) -> bool,
) -> Option<Given> {
    let token = crate::library::identity::random_id().ok()?;
    let handoff = Handoff::new(folder, &token)?;
    sweep(folder);
    let request = Request {
        token: token.clone(),
        citation: citation.clone(),
        corrected: corrected.cloned(),
        until_ms: now() + until.saturating_duration_since(Instant::now()).as_millis() as u64,
    };
    leave(&handoff.request, &request).ok()?;
    // Preparing it can use up the time on a busy disk. Nobody else knows the
    // token yet, so nobody can take it.
    let allowed = Instant::now() < until && authorize();
    if !allowed || Instant::now() >= until || !ask(&token) {
        let _ = std::fs::remove_file(&handoff.request);
        return None;
    }
    while !handoff.is_taken()
        && let Some(remaining) = until.checked_duration_since(Instant::now())
    {
        std::thread::sleep(remaining.min(Duration::from_millis(15)));
    }
    if handoff.take() == Taking::Mine {
        // Taken back: a paste may follow, and Writer can no longer get it.
        let_go();
        let _ = std::fs::remove_file(&handoff.request);
        return None;
    }
    // The request was removed on claim. Its replacement is a final answer.
    // An interrupted command might already have written, so never retry it.
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        if let Some(answer) = handoff.answered() {
            return Some(Given::Ended(answer));
        }
        std::thread::sleep(left.min(Duration::from_millis(15)));
    }
    let work = AtWork {
        handoff,
        until: until + AT_WORK,
    };
    Some(work.ended().map_or_else(|| Given::AtWork(work), Given::Ended))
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
            let said = crate::catalogue::say(
                None,
                &format!("libreoffice-addon-{key}"),
                &[("kind", "{kind}"), ("entry", "{entry}")],
            );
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

    fn invented() -> PickerWordCitation {
        PickerWordCitation {
            style: "apa".into(),
            references: Vec::new(),
            change: None,
        }
    }

    fn within(milliseconds: u64) -> Instant {
        Instant::now() + Duration::from_millis(milliseconds)
    }

    #[test]
    fn a_stopped_grant_never_gives_writer_the_token() {
        let folder = tempfile::tempdir().unwrap();
        let sent = send(
            folder.path(),
            (&invented(), None),
            within(4_500),
            || {
                assert!(std::fs::read_dir(folder.path()).unwrap().next().is_some());
                false
            },
            |_| panic!("sent after cancellation"),
        );
        assert_eq!(sent, None);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn writer_takes_a_citation_once() {
        let folder = tempfile::tempdir().unwrap();
        let mut taken = None;
        let started = Instant::now();
        let sent = send(
            folder.path(),
            (&invented(), None),
            within(4_500),
            || true,
            |token| {
                taken = Some((token.to_owned(), take_from(folder.path(), token)));
                let handoff = Handoff::new(folder.path(), token).unwrap();
                leave(&handoff.request, &Answer::Arrived).unwrap();
                true
            },
        );
        assert_eq!(sent, Some(Given::Ended(Answer::Arrived)));
        // Ibis goes on as soon as Writer has it.
        assert!(started.elapsed() < Duration::from_secs(4));
        let (token, citation) = taken.unwrap();
        assert_eq!(citation, Some((invented(), None)));
        assert_eq!(take_from(folder.path(), &token), None);
    }

    #[test]
    fn writer_returns_a_damaged_citation_instead_of_permission_to_paste() {
        let folder = tempfile::tempdir().unwrap();
        let refusal = Answer::Refused(Refusal::Damaged("(Vale, 2024)".into()));
        let sent = send(
            folder.path(),
            (&invented(), None),
            within(1000),
            || true,
            |token| {
                take_from(folder.path(), token).unwrap();
                leave(&Handoff::new(folder.path(), token).unwrap().request, &refusal).unwrap();
                true
            },
        );
        assert_eq!(sent, Some(Given::Ended(refusal)));
    }

    #[test]
    fn a_slow_writer_is_listened_to_while_it_works() {
        let folder = tempfile::tempdir().unwrap();
        for (answers, end) in [(true, Answer::Arrived), (false, Answer::Unknown)] {
            let mut claim = None;
            let sent = send(
                folder.path(),
                (&invented(), None),
                within(100),
                || true,
                |token| {
                    let handoff = Handoff::new(folder.path(), token).unwrap();
                    assert_eq!(handoff.take(), Taking::Mine);
                    claim = HELD.lock().unwrap().take();
                    true
                },
            );
            let Some(Given::AtWork(work)) = sent else {
                panic!("{sent:?}")
            };
            assert_eq!(work.ended(), None);
            if answers {
                leave(&work.handoff.request, &Answer::Arrived).unwrap();
            }
            drop(claim);
            assert_eq!(work.ended(), Some(end));
        }
    }

    #[test]
    fn a_citation_ibis_took_back_never_reaches_writer() {
        let folder = tempfile::tempdir().unwrap();
        let mut asked = String::new();
        let sent = send(
            folder.path(),
            (&invented(), None),
            within(40),
            || true,
            |token| {
                asked = token.to_owned();
                true
            },
        );
        assert_eq!(sent, None);
        // The add-on runs only now, after Ibis pasted the text.
        assert_eq!(take_from(folder.path(), &asked), None);
    }

    #[test]
    fn without_time_or_without_libreoffice_nothing_is_sent() {
        let folder = tempfile::tempdir().unwrap();
        let sent = send(
            folder.path(),
            (&invented(), None),
            Instant::now(),
            || true,
            |_| panic!("asked too late"),
        );
        assert_eq!(sent, None);
        assert_eq!(
            send(folder.path(), (&invented(), None), within(4_500), || true, |_| false),
            None
        );
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
        assert!(!run(&folder.path().join("missing"), &[]));
    }

    #[test]
    fn an_unsaved_writer_opening_is_bound_even_without_history() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        std::fs::write(&settings, r#"{"recent_citations":false,"word_fields":true}"#).unwrap();
        let token = "a".repeat(32);
        let opening: Opening = serde_json::from_value(serde_json::json!({
            "token": token, "document": null, "properties": []
        }))
        .unwrap();
        opening
            .launch_beside(&settings, |seen| {
                assert_eq!(seen, token);
                Ok(())
            })
            .unwrap();
        assert!(opened(&settings, &token).is_some());
        assert!(opened(&settings, &token).is_none());
    }

    #[test]
    fn writer_launch_returns_before_the_picker_reads_the_offer() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        std::fs::write(&settings, r#"{"recent_citations":true,"word_fields":true}"#).unwrap();
        let opening = Opening {
            token: "a".repeat(32),
            correction: None,
            document: Some(PickerHistoryDocument {
                identity: "b".repeat(64),
                name: "Invented.odt".into(),
            }),
            properties: vec![],
        };
        opening
            .launch_beside(&settings, |token| {
                assert_eq!(token, opening.token);
                Ok(())
            })
            .unwrap();
        // Asynchronous launch: the menu is already free to answer Writer queries.
        assert_eq!(opened(&settings, &opening.token).unwrap().document, opening.document);
        let failure = opening.launch_beside(&settings, |_| Err(ErrorCode::Internal.into()));
        assert!(failure.is_err());
        assert!(opened(&settings, &opening.token).is_none());
    }

    #[test]
    fn unsaved_writer_opening_still_requires_its_token_without_history() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        std::fs::write(&settings, r#"{"recent_citations":false,"word_fields":true}"#).unwrap();
        let opening = Opening {
            token: "a".repeat(32),
            correction: None,
            document: None,
            properties: vec![],
        };
        let token = opening.offer_beside(&settings).unwrap();
        assert!(opened(&settings, &token).unwrap().document.is_none());
        assert!(opened(&settings, &token).is_none());
    }

    #[test]
    fn writer_opening_is_private_to_one_launch_and_expires() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        let mut opening = Opening {
            token: "a".repeat(32),
            correction: None,
            document: Some(PickerHistoryDocument {
                identity: "b".repeat(64),
                name: "Invented.odt".into(),
            }),
            properties: vec![],
        };
        let token = opening.offer_in(folder, 100).unwrap();
        assert!(opening.offer_in(folder, 101).is_none());
        assert!(opening_in(folder, &"c".repeat(32), 102).is_none());
        assert_eq!(opening_in(folder, &token, 102).unwrap().document, opening.document);
        assert!(opening_in(folder, &token, 103).is_none());
        for at in [99, 100 + OPENS_WITHIN.as_millis() as u64 + 1] {
            opening.offer_in(folder, 100).unwrap();
            assert!(opening_in(folder, &token, at).is_none());
        }
        opening.document.as_mut().unwrap().name = "folder/Invented.odt".into();
        assert!(opening.offer_in(folder, 100).is_none());
        opening.document.as_mut().unwrap().name = "Invented.odt".into();
        opening.token = "../invented".into();
        assert!(opening.offer_in(folder, 100).is_none());
    }

    #[test]
    fn only_the_opening_for_a_correction_can_take_its_field() {
        let folder = tempfile::tempdir().unwrap();
        let opening = |token: char, id: &str| Opening {
            token: token.to_string().repeat(32),
            document: None,
            properties: vec![],
            correction: Some(Asked {
                document: "invented".into(),
                id: id.into(),
                code: String::new(),
                text: String::new(),
                style: None,
                among: None,
            }),
        };
        let first = opening('a', "b1");
        let next = opening('b', "b2");
        for wanted in [&first, &next] {
            wanted.offer_in(folder.path(), 100).unwrap();
        }
        for wanted in [first, next] {
            let take = || opening_in(folder.path(), &wanted.token, 101);
            assert_eq!(take().unwrap().correction, wanted.correction);
            assert!(take().is_none());
        }
    }

    #[test]
    fn a_citation_a_stopped_ibis_left_ends_with_its_time() {
        let folder = tempfile::tempdir().unwrap();
        let sent = send(
            folder.path(),
            (&invented(), None),
            within(150),
            || true,
            |token| {
                // Ibis is gone, and Writer runs the command late.
                std::thread::sleep(Duration::from_millis(200));
                assert_eq!(take_from(folder.path(), token), None);
                true
            },
        );
        assert_eq!(sent, None);
    }

    #[test]
    fn only_files_of_old_deliveries_are_removed() {
        let folder = tempfile::tempdir().unwrap();
        let token = "0123456789abcdef0123456789abcdef";
        let old = std::time::SystemTime::now() - OLD * 2;
        let names = [
            format!("{token}.json"),
            format!("{token}.taken"),
            format!("{token}.txt"),
            format!("{}.json", "z".repeat(32)),
        ];
        for name in &names {
            let file = std::fs::File::create(folder.path().join(name)).unwrap();
            file.set_modified(old).unwrap();
        }
        let new = folder.path().join("fedcba9876543210fedcba9876543210.taken");
        std::fs::write(&new, "").unwrap();
        sweep(folder.path());
        let left = names.map(|name| folder.path().join(name).exists());
        assert_eq!(left, [false, false, true, true]);
        assert!(new.exists());
    }

    #[test]
    fn writer_and_ibis_never_both_have_a_citation() {
        let folder = tempfile::tempdir().unwrap();
        let mut won = [0, 0];
        for round in 0..200 {
            let token = crate::library::identity::random_id().unwrap();
            let handoff = Handoff::new(folder.path(), &token).unwrap();
            let request = Request {
                token: token.clone(),
                citation: invented(),
                corrected: None,
                until_ms: now() + 4_000,
            };
            leave(&handoff.request, &request).unwrap();
            let start = std::sync::Barrier::new(2);
            // Writer's side reads the request first, which takes some computers longer than this.
            let ahead = if won[0] == 0 { 3 << (round / 3).min(7) } else { 3 };
            std::thread::scope(|scope| {
                let writer = scope.spawn(|| {
                    start.wait();
                    // Each side comes a little late in turn, so both get to win.
                    std::thread::sleep(Duration::from_millis(3 * u64::from(round % 3 == 0)));
                    take_from(folder.path(), &token)
                });
                start.wait();
                std::thread::sleep(Duration::from_millis(if round % 3 == 1 { ahead } else { 0 }));
                let back = handoff.take();
                assert_ne!(back, Taking::Unknown);
                assert_ne!(back == Taking::Mine, writer.join().unwrap().is_some());
                won[usize::from(back == Taking::Mine)] += 1;
            });
        }
        assert!(won.iter().all(|&times| times > 0), "{won:?}");
    }

    #[test]
    fn writer_refuses_an_old_a_foreign_and_a_misnamed_citation() {
        let folder = tempfile::tempdir().unwrap();
        let token = "0123456789abcdef0123456789abcdef";
        for (inside, until_ms) in [
            (token, now() - 1),
            // The clock was set back since.
            (token, now() + 600_000),
            ("another", now() + 4_000),
        ] {
            let handoff = Handoff::new(folder.path(), token).unwrap();
            let request = Request {
                token: inside.into(),
                citation: invented(),
                corrected: None,
                until_ms,
            };
            leave(&handoff.request, &request).unwrap();
            assert_eq!(take_from(folder.path(), token), None, "{inside}");
            // Refused is not taken: Ibis may still paste.
            assert!(!handoff.is_taken(), "{inside}");
        }
        for name in ["", "late", "../../0123456789abcdef0123456789ab"] {
            assert!(Handoff::new(folder.path(), name).is_none(), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_request_others_can_read_or_a_planted_link_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let request = |token: &str| Request {
            token: token.into(),
            citation: invented(),
            corrected: None,
            until_ms: now() + 4_000,
        };
        let open = "0123456789abcdef0123456789abcdef";
        let handoff = Handoff::new(folder.path(), open).unwrap();
        leave(&handoff.request, &request(open)).unwrap();
        let mode = std::fs::metadata(&handoff.request).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        std::fs::set_permissions(&handoff.request, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(take_from(folder.path(), open), None);

        let planted = "fedcba9876543210fedcba9876543210";
        let handoff = Handoff::new(folder.path(), planted).unwrap();
        let target = folder.path().join("target");
        leave(&target, &request(planted)).unwrap();
        std::os::unix::fs::symlink(&target, &handoff.request).unwrap();
        assert_eq!(take_from(folder.path(), planted), None);
        assert!(target.is_file());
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

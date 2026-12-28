//! Read-only discovery of configured Zotero data-directory candidates.
//!
//! Roots are supplied by the caller: this module never inspects the environment,
//! opens a database, executes preferences or writes files. Candidates need not
//! exist and must be validated by the offline reader before use. Multiple
//! candidates require an explicit choice; discovery does not select a library.
//! Only a configured profile can name the default data directory. Unsupported profile
//! data and interrupted migrations require manual override; no database or
//! migration marker is inspected here. See Zotero's directory selection:
//! <https://github.com/zotero/zotero/blob/main/chrome/content/zotero/xpcom/dataDirectory.js>.
//! Guarded configuration opens support macOS, Windows and Linux x86-64/ARM64.
//! Other native targets refuse configuration opens; manual override still works.
// This module owns I/O on Zotero's profile and data folders, as `file::io` does for library files.
#![allow(clippy::disallowed_methods)]

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use crate::zotero_local::libraries::clean_name;

mod preferences;
#[cfg(all(
    test,
    any(
        target_os = "macos",
        all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))
    )
))]
mod regular_file_tests;

const MAX_REGISTRY_BYTES: u64 = 64 * 1024;
const MAX_PREFERENCES_BYTES: u64 = 1024 * 1024;
const MAX_PROFILES: usize = 64;

/// Platform whose Zotero profile layout is being discovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Windows,
    Linux,
}

/// Lexical directory identity; never probes or canonicalizes a candidate.
pub fn path_identity(path: &Path, platform: Platform) -> Vec<u8> {
    let bytes = path.as_os_str().as_encoded_bytes();
    if platform != Platform::Windows {
        return bytes.to_vec();
    }
    let mut identity = Vec::with_capacity(bytes.len());
    // Fold Unicode case without expanding one filename character to several.
    // Preserve non-Unicode OS units: lossy conversion could merge distinct paths.
    for chunk in bytes.utf8_chunks() {
        for character in chunk.valid().chars() {
            let mut upper = character.to_uppercase();
            let first = upper.next().unwrap_or(character);
            let folded = if upper.next().is_none() { first } else { character };
            let normalized = if folded == '\\' { '/' } else { folded };
            identity.extend_from_slice(normalized.encode_utf8(&mut [0; 4]).as_bytes());
        }
        identity.extend_from_slice(chunk.invalid());
    }
    identity
}

/// Caller-supplied roots; Debug deliberately omits personal paths.
#[derive(Clone)]
pub struct DiscoveryRoots {
    platform: Platform,
    home: PathBuf,
    profiles: PathBuf,
}

impl DiscoveryRoots {
    /// Use the platform's documented profile registry root. Windows honors a
    /// supplied roaming AppData root, otherwise `home/AppData/Roaming`.
    /// All supplied roots must be absolute on the host performing discovery.
    pub fn new(platform: Platform, home: PathBuf, roaming_app_data: Option<PathBuf>) -> Self {
        let profiles = match platform {
            Platform::MacOs => home.join("Library/Application Support/Zotero"),
            Platform::Windows => roaming_app_data
                .unwrap_or_else(|| home.join("AppData/Roaming"))
                .join("Zotero/Zotero"),
            Platform::Linux => home.join(".zotero/zotero"),
        };
        Self {
            platform,
            home,
            profiles,
        }
    }
}

impl fmt::Debug for DiscoveryRoots {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiscoveryRoots")
            .field("platform", &self.platform)
            .field("paths", &"[redacted]")
            .finish()
    }
}

/// A path for explicit downstream use, never included in Debug output.
#[derive(Clone, PartialEq, Eq)]
pub struct DataDirectory {
    path: PathBuf,
    name: String,
    base_folder: Option<PathBuf>,
    pub(crate) open_url: Option<(String, Option<String>)>,
}

impl DataDirectory {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The profile's linked attachment base folder, where `attachments:`
    /// links resolve, when its preferences name an absolute one.
    pub fn base_folder(&self) -> Option<&Path> {
        self.base_folder.as_deref()
    }

    /// The profile's name, safe to show: unique among the directories found
    /// and the only way a choice names this directory outside native code.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Debug for DataDirectory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DataDirectory")
            .field("path", &"[redacted]")
            .field("name", &self.name)
            .finish()
    }
}

/// Fixed diagnostics: neither raw I/O errors nor configuration text escape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    InvalidPath,
    UnreadableConfiguration,
    NotRegularFile,
    ConfigurationTooLarge,
    InvalidProfiles,
    TooManyProfiles,
    UnsupportedPreferences,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPath => "Zotero discovery requires an absolute directory path.",
            Self::UnreadableConfiguration => "Zotero profile configuration could not be read.",
            Self::NotRegularFile => "Zotero profile configuration is not a regular file.",
            Self::ConfigurationTooLarge => "Zotero profile configuration exceeds the size limit.",
            Self::InvalidProfiles => "Zotero profile registry is invalid.",
            Self::TooManyProfiles => "Zotero profile registry exceeds the profile limit.",
            Self::UnsupportedPreferences => {
                "Zotero preferences are invalid or unsupported; choose a directory manually."
            }
        })
    }
}

/// Unique lexical candidates in registry order, plus bounded fixed warnings.
/// No canonicalization, directory enumeration or candidate filesystem access.
#[derive(Debug, Default)]
pub struct Discovery {
    pub directories: Vec<DataDirectory>,
    pub warnings: Vec<Warning>,
}

impl Discovery {
    fn add(
        &mut self,
        path: PathBuf,
        name: Option<&str>,
        base_folder: Option<PathBuf>,
        open_url: Option<(String, Option<String>)>,
        platform: Platform,
    ) {
        let identity = path_identity(&path, platform);
        if let Some(existing) = self
            .directories
            .iter_mut()
            .find(|candidate| path_identity(&candidate.path, platform) == identity)
        {
            // Two profiles can use one data directory but different resolvers.
            if existing.open_url != open_url {
                existing.open_url = None;
            }
            return;
        }
        let name = self.unique_name(name.map(clean_name).filter(|name| !name.is_empty()));
        self.directories.push(DataDirectory {
            path,
            name,
            base_folder,
            open_url,
        });
    }

    /// Profile names are the file's to choose, so two can look alike.
    fn unique_name(&self, name: Option<String>) -> String {
        let taken = |name: &str| self.directories.iter().any(|candidate| candidate.name == name);
        let base = name.unwrap_or_else(|| format!("Profile {}", self.directories.len() + 1));
        (1..=MAX_PROFILES + 1)
            .map(|n| if n == 1 { base.clone() } else { format!("{base} ({n})") })
            .find(|name| !taken(name))
            .unwrap_or(base)
    }

    fn warn(&mut self, warning: Warning) {
        if !self.warnings.contains(&warning) {
            self.warnings.push(warning);
        }
    }
}

/// Discover configured candidates without probing their contents. Bad
/// configuration never silently becomes default.
pub fn discover(roots: &DiscoveryRoots) -> Discovery {
    let mut result = Discovery::default();
    if !roots.home.is_absolute() || !roots.profiles.is_absolute() {
        result.warn(Warning::InvalidPath);
        return result;
    }
    let registry = read_text(&roots.profiles.join("profiles.ini"), MAX_REGISTRY_BYTES);
    let profiles = match registry.and_then(|text| text.map(|text| profile_paths(&text, roots)).transpose()) {
        Ok(Some(profiles)) => profiles,
        Ok(None) => return result,
        Err(warning) => {
            result.warn(warning);
            return result;
        }
    };
    for (profile, name) in profiles {
        let text = read_text(&profile.join("prefs.js"), MAX_PREFERENCES_BYTES);
        let open_url = text
            .as_ref()
            .ok()
            .and_then(|text| preferences::open_url(text.as_deref()?));
        let base_folder = text
            .as_ref()
            .ok()
            .and_then(|text| preferences::base_folder(text.as_deref()?))
            .map(PathBuf::from)
            .filter(|folder| absolute(folder, roots.platform));
        match text.and_then(|text| {
            preferences::data_directory(text.as_deref().ok_or(Warning::UnreadableConfiguration)?)
                .map_err(|()| Warning::UnsupportedPreferences)
        }) {
            Ok(Some(path)) if absolute(Path::new(&path), roots.platform) => result.add(
                PathBuf::from(path),
                name.as_deref(),
                base_folder,
                open_url,
                roots.platform,
            ),
            Ok(Some(_)) => result.warn(Warning::InvalidPath),
            Ok(None) => result.add(
                roots.home.join("Zotero"),
                name.as_deref(),
                base_folder,
                open_url,
                roots.platform,
            ),
            Err(warning) => result.warn(warning),
        }
    }
    result
}

/// Better BibTeX as Zotero's configuration shows it, read without starting
/// Zotero or opening its database.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BetterBibtex {
    /// A profile holds the plugin, switched on or not.
    pub installed: bool,
    /// Files its automatic exports rewrite. Another writer's changes to such
    /// a file are lost at the next export.
    pub exports: Vec<PathBuf>,
    /// The exports among `exports` whose jobs are recursive.
    pub recursive: Vec<RecursiveExport>,
}

/// A recursive automatic export also writes a file for every collection it
/// covers, named from the collection and its parents in the export's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecursiveExport {
    /// The export's own file.
    pub path: PathBuf,
    /// Better BibTeX joins the collections' names with a path separator, so
    /// their files may also sit in folders below.
    pub below: bool,
}

impl BetterBibtex {
    /// Whether an automatic export rewrites `file`, a canonical path that
    /// need not exist yet. Better BibTeX names a recursive export's files
    /// from Zotero's collections, which this reading cannot see, so such an
    /// export owns every file with its extension in its folder (or below).
    pub fn keeps(&self, file: &Path) -> bool {
        self.exports
            .iter()
            .any(|path| resolved(path).is_some_and(|path| path == file))
            || self.recursive.iter().any(|export| {
                let folder = (export.path.parent()).and_then(|folder| std::fs::canonicalize(folder).ok());
                file.parent()
                    .zip(folder)
                    .is_some_and(|(parent, folder)| parent == folder || export.below && parent.starts_with(folder))
                    && export.path.extension().is_none_or(|extension| {
                        file.extension()
                            .is_some_and(|other| other.eq_ignore_ascii_case(extension))
                    })
            })
    }
}

/// `path` with links and `..` resolved; for a file not made yet, its folder's.
fn resolved(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok().or_else(|| {
        let folder = std::fs::canonicalize(path.parent()?).ok()?;
        Some(folder.join(path.file_name()?))
    })
}

/// Better BibTeX's plugin file in a profile's `extensions` folder.
const BETTER_BIBTEX_ID: &str = "better-bibtex@iris-advies.com";

/// [`BetterBibtex`] across every configured profile. Configuration that
/// cannot be read shows no plugin and names no file.
pub fn better_bibtex(roots: &DiscoveryRoots) -> BetterBibtex {
    let mut found = BetterBibtex::default();
    if !roots.home.is_absolute() || !roots.profiles.is_absolute() {
        return found;
    }
    let Ok(Some(registry)) = read_text(&roots.profiles.join("profiles.ini"), MAX_REGISTRY_BYTES) else {
        return found;
    };
    let Ok(profiles) = profile_paths(&registry, roots) else {
        return found;
    };
    for (profile, _) in profiles {
        let extensions = profile.join("extensions");
        found.installed |= std::fs::symlink_metadata(extensions.join(format!("{BETTER_BIBTEX_ID}.xpi")))
            .is_ok_and(|metadata| metadata.is_file())
            || std::fs::symlink_metadata(extensions.join(BETTER_BIBTEX_ID)).is_ok();
        let Ok(Some(text)) = read_text(&profile.join("prefs.js"), MAX_PREFERENCES_BYTES) else {
            continue;
        };
        for export in preferences::auto_exports(&text).unwrap_or_default() {
            let path = PathBuf::from(export.path);
            if !absolute(&path, roots.platform) {
                continue;
            }
            if export.recursive {
                match found.recursive.iter_mut().find(|known| known.path == path) {
                    Some(known) => known.below |= export.below,
                    None => found.recursive.push(RecursiveExport {
                        path: path.clone(),
                        below: export.below,
                    }),
                }
            }
            if !found.exports.contains(&path) {
                found.exports.push(path);
            }
        }
    }
    found
}

fn absolute(path: &Path, platform: Platform) -> bool {
    if path.as_os_str().as_encoded_bytes().iter().any(u8::is_ascii_control) {
        return false;
    }
    let Some(text) = path.to_str() else {
        return path.is_absolute();
    };
    if text.chars().any(char::is_control) {
        return false;
    }
    match platform {
        Platform::Windows => {
            let extended = text.starts_with("\\\\?\\");
            let text = text.strip_prefix("\\\\?\\").unwrap_or(text);
            let bytes = text.as_bytes();
            let unc = if extended {
                text.strip_prefix("UNC\\")
            } else {
                text.strip_prefix("\\\\").or_else(|| text.strip_prefix("//"))
            };
            if let Some(unc) = unc {
                let mut parts = unc.split(['\\', '/']);
                let server = parts.next().unwrap_or_default();
                return !matches!(server, "" | "." | "?") && parts.next().is_some_and(|share| !share.is_empty());
            }
            (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/'))
                || (!extended && path.is_absolute()) // Injected fixtures may use host paths.
        }
        _ => text.starts_with('/') || path.is_absolute(),
    }
}

fn read_text(path: &Path, limit: u64) -> Result<Option<String>, Warning> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Warning::UnreadableConfiguration),
    };
    if !metadata.is_file() {
        return Err(Warning::NotRegularFile);
    }
    if metadata.len() > limit {
        return Err(Warning::ConfigurationTooLarge);
    }
    let file = open_configuration(path)?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Warning::UnreadableConfiguration)?;
    if bytes.len() as u64 > limit {
        return Err(Warning::ConfigurationTooLarge);
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| Warning::UnreadableConfiguration)
}

fn open_configuration(path: &Path) -> Result<File, Warning> {
    if cfg!(not(any(
        target_os = "macos",
        windows,
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )
    ))) {
        return Err(Warning::UnreadableConfiguration);
    }
    let mut options = OpenOptions::new();
    options.read(true);
    // Do not follow a replaced final symlink, or wait for a FIFO writer between
    // the path check and open. ABI flags avoid an additional dependency.
    // Darwin: apple-oss-distributions/xnu bsd/sys/fcntl.h.
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        const O_NONBLOCK: i32 = 0x4;
        const O_NOFOLLOW: i32 = 0x100;
        options.custom_flags(O_NONBLOCK | O_NOFOLLOW);
    }
    // Linux x86-64: include/uapi/asm-generic/fcntl.h.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        const O_NONBLOCK: i32 = 0x800;
        const O_NOFOLLOW: i32 = 0x20000;
        options.custom_flags(O_NONBLOCK | O_NOFOLLOW);
    }
    // Linux ARM64 overrides O_NOFOLLOW; 0x20000 is O_LARGEFILE there.
    // arch/arm64/include/uapi/asm/fcntl.h, including Linux v6.12.
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        const O_NONBLOCK: i32 = 0x800;
        const O_NOFOLLOW: i32 = 0x8000;
        options.custom_flags(O_NONBLOCK | O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(|_| Warning::UnreadableConfiguration)?;
    let metadata = file.metadata().map_err(|_| Warning::UnreadableConfiguration)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(Warning::NotRegularFile);
    }
    Ok(file)
}

fn profile_paths(text: &str, roots: &DiscoveryRoots) -> Result<Vec<(PathBuf, Option<String>)>, Warning> {
    let mut profiles: Vec<(PathBuf, Option<String>)> = Vec::new();
    let mut fields = None;
    for line in text.trim_start_matches('\u{feff}').split(['\r', '\n']).chain(["[end]"]) {
        let line = line.trim();
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        if let Some(section) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if let Some((relative, path, name)) = fields.take() {
                let (relative, path, name): (Option<&str>, Option<&str>, Option<&str>) = (relative, path, name);
                let path = path.ok_or(Warning::InvalidProfiles)?;
                let path = match relative {
                    Some("1")
                        if !path.is_empty()
                            && !path.contains('\\')
                            && !path.contains(':')
                            && !path.chars().any(char::is_control)
                            && Path::new(path).components().all(|c| matches!(c, Component::Normal(_))) =>
                    {
                        roots.profiles.join(path)
                    }
                    Some("0") if absolute(Path::new(path), roots.platform) => PathBuf::from(path),
                    _ => return Err(Warning::InvalidProfiles),
                };
                if !profiles.iter().any(|(known, _)| *known == path) {
                    profiles.push((path, name.map(str::to_owned)));
                }
                if profiles.len() > MAX_PROFILES {
                    return Err(Warning::TooManyProfiles);
                }
            }
            fields = section
                .strip_prefix("Profile")
                .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                .map(|_| (None, None, None));
        } else if let Some((key, value)) = line.split_once('=') {
            if let Some((relative, path, name)) = fields.as_mut() {
                let field = match key.trim() {
                    "IsRelative" => Some(relative),
                    "Path" => Some(path),
                    "Name" => Some(name),
                    _ => None,
                };
                if let Some(field) = field
                    && field.replace(value.trim()).is_some()
                {
                    return Err(Warning::InvalidProfiles);
                }
            }
        } else {
            return Err(Warning::InvalidProfiles);
        }
    }
    if profiles.is_empty() {
        Err(Warning::InvalidProfiles)
    } else {
        Ok(profiles)
    }
}

//! User settings, stored as versioned JSON.
//!
//! Settings are small and human-editable. Saving is atomic, flushed to disk
//! before the old file is replaced, and keeps the previous file as a backup,
//! so a crash, a power cut or a bad edit never loses the last working
//! settings. Fields this build does not know are kept on save, so builds
//! that add fields within one format do not erase each other's.
//! Other format versions are refused, without migration.
//!
//! The file is meant to work on another computer too (#1561): bibliography
//! files in the home folder are written as `~/…`, and the opening shortcut is
//! kept per system. [`backup`] makes and restores a backup file from it.

use ibis_os::sync::MutexExt;
pub mod agent_access;
pub mod backup;
pub(crate) mod custom_styles;
pub mod declaration;
pub mod detail;
pub mod folder;
pub use ibis_core::contract::settings::Accent;
use ibis_core::contract::settings::{
    Appearance, BibliographyFormat, Density, InterfaceLanguage, OpeningPlacement, PickerSize, SearchIcon, TextSize,
};
pub mod native;
mod owner;
pub use owner::{Owner, Pending, Waited, Watching};
pub mod welcome;
pub mod writings;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use ibis_core::destination::System;
use ibis_os::atomic_file::{AtomicFile, create_numbered, lock_within, open_private, sync_directory};

/// Version of the settings format this build reads and writes.
pub const SCHEMA_VERSION: u32 = 2;

/// The app's name, as messages about its settings say it.
pub const APP: &str = "Ibis";

/// The app's settings folder under the config directory, one name per system.
/// Every channel of the app (Nightly and the numbered releases) shares it. The
/// pickers write it and the command line's `--app-libraries` reads it, so both
/// always name the same file.
pub const PROFILE: &str = ibis_os::paths::PROFILE;

/// How many apps keep a format of their own; the least recently chosen goes first.
pub const MAX_APP_OUTPUTS: usize = 200;

/// One app's format: an engine output id. Never a document, window or path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AppOutput {
    pub app: ibis_core::destination::AppId,
    pub output: String,
}

/// Settings are small; bound both primary and backup reads, including growth
/// after metadata was checked. Recovery uses the same bound for damaged bytes.
const MAX_SETTINGS_BYTES: u64 = ibis_os::paths::MAX_SETTINGS_BYTES;

/// The library Ibis opens at start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LibrarySetting {
    /// A BibTeX/BibLaTeX file: `{"bibtex": "/path/refs.bib"}`, or
    /// `{"bibtex": "~/Documents/refs.bib"}` inside the home folder.
    Bibtex(
        #[serde(with = "home_path")]
        #[schemars(with = "PathBuf")]
        PathBuf,
    ),
    /// Zotero libraries, read from Zotero itself: `{"zotero": "user"}`,
    /// `{"zotero": {"group": 42}}`, or several read together:
    /// `{"zotero": ["user", {"group": 42}]}`.
    Zotero(ZoteroLibraries),
    /// zotero.org libraries read online with the person's API key and kept
    /// on this computer: `{"zotero-web": [{"user": 475}, {"group": 42}]}`.
    #[serde(rename = "zotero-web")]
    ZoteroWeb(WebLibraries),
    /// A group's `.bib` at a web address, read only and kept on this
    /// computer: `{"shared-bib": "https://group.example/refs.bib"}`.
    #[serde(rename = "shared-bib")]
    SharedBib(SharedBib),
}

pub use crate::service::SharedBib;

/// One or more zotero.org libraries, in the order chosen, each at most once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "Vec<WebLibrary>", into = "Vec<WebLibrary>")]
#[schemars(with = "WebLibraryList")]
pub struct WebLibraries(Vec<WebLibrary>);

pub use ibis_core::zotero::WebLibrary;

#[derive(schemars::JsonSchema)]
#[allow(dead_code)]
struct WebLibraryList(#[schemars(length(min = 1, max = 32))] Vec<WebLibrary>);

impl WebLibraries {
    /// The libraries, or `None` when there are none, too many, or one repeats.
    pub fn new(libraries: Vec<WebLibrary>) -> Option<Self> {
        let repeats = libraries.iter().enumerate().any(|(i, l)| libraries[..i].contains(l));
        (!libraries.is_empty() && libraries.len() <= 32 && !repeats).then_some(Self(libraries))
    }

    pub fn libraries(&self) -> &[WebLibrary] {
        &self.0
    }
}

impl TryFrom<Vec<WebLibrary>> for WebLibraries {
    type Error = &'static str;
    fn try_from(value: Vec<WebLibrary>) -> Result<Self, Self::Error> {
        Self::new(value).ok_or("zotero.org libraries must be a list of 1 to 32 without repeats")
    }
}

impl From<WebLibraries> for Vec<WebLibrary> {
    fn from(value: WebLibraries) -> Self {
        value.0
    }
}

/// One or more Zotero libraries, in the order chosen, each at most once.
/// One library is written as itself and several as a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "OneOrMore", into = "OneOrMore")]
#[schemars(with = "OneOrMore")]
pub struct ZoteroLibraries(Vec<ZoteroLibrary>);

impl ZoteroLibraries {
    /// The libraries, or `None` when there are none or one repeats.
    pub fn new(libraries: Vec<ZoteroLibrary>) -> Option<Self> {
        let repeats = libraries.iter().enumerate().any(|(i, l)| libraries[..i].contains(l));
        (!libraries.is_empty() && !repeats).then_some(Self(libraries))
    }

    pub fn libraries(&self) -> &[ZoteroLibrary] {
        &self.0
    }
}

impl From<ZoteroLibrary> for ZoteroLibraries {
    fn from(library: ZoteroLibrary) -> Self {
        Self(vec![library])
    }
}

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
enum OneOrMore {
    One(ZoteroLibrary),
    More(#[schemars(length(min = 1))] Vec<ZoteroLibrary>),
}

impl TryFrom<OneOrMore> for ZoteroLibraries {
    type Error = &'static str;
    fn try_from(value: OneOrMore) -> Result<Self, Self::Error> {
        match value {
            OneOrMore::One(library) => Ok(library.into()),
            OneOrMore::More(libraries) => {
                Self::new(libraries).ok_or("Zotero libraries must be a non-empty list without repeats")
            }
        }
    }
}

impl From<ZoteroLibraries> for OneOrMore {
    fn from(value: ZoteroLibraries) -> Self {
        match value.0.as_slice() {
            [library] => OneOrMore::One(*library),
            _ => OneOrMore::More(value.0),
        }
    }
}

/// The opening shortcut chosen on each system, so one settings file or backup
/// serves a Mac and a Windows PC alike (#1561). Ibis always writes one entry
/// per system, `"shortcut": {"macos": "Control+Command+R", "windows": "Alt+Space"}`,
/// so a file shared between systems never hands one system's shortcut to
/// another. A plain string, as people write it by hand, is this system's.
#[derive(Debug, Clone, Default, PartialEq, Eq, schemars::JsonSchema)]
#[schemars(with = "Option<ShortcutInput>")]
pub struct Shortcuts(BTreeMap<System, String>);

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
enum ShortcutInput {
    Here(String),
    BySystem(BTreeMap<System, String>),
}

impl Shortcuts {
    /// The explicit shortcut for this system; `None` means the default.
    pub fn here(&self) -> Option<&str> {
        self.0.get(&crate::SYSTEM).map(String::as_str)
    }

    /// Choose this system's shortcut, or `None` for the default. Other
    /// systems' shortcuts are kept.
    pub fn set_here(&mut self, shortcut: Option<String>) {
        match shortcut {
            Some(shortcut) => self.0.insert(crate::SYSTEM, shortcut),
            None => self.0.remove(&crate::SYSTEM),
        };
    }

    /// Every system's explicit shortcut.
    pub fn by_system(&self) -> &BTreeMap<System, String> {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<BTreeMap<System, String>> for Shortcuts {
    fn from(shortcuts: BTreeMap<System, String>) -> Self {
        Self(shortcuts)
    }
}

impl Serialize for Shortcuts {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Shortcuts {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Option::<ShortcutInput>::deserialize(deserializer)? {
            None => Self::default(),
            Some(ShortcutInput::Here(shortcut)) => Self(BTreeMap::from([(crate::SYSTEM, shortcut)])),
            Some(ShortcutInput::BySystem(shortcuts)) => Self(shortcuts),
        })
    }
}

/// A bibliography path inside the home folder is written as `~/` and the
/// rest of the path with `/` between names, so the same setting finds the same
/// file on another computer with another user name or system. Other paths are
/// written as they are.
mod home_path {
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        match super::portable_path(path, std::env::home_dir().as_deref()) {
            Some(portable) => portable.serialize(serializer),
            None => path.serialize(serializer),
        }
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        let written = String::deserialize(deserializer)?;
        Ok(super::resolve_path(&written, std::env::home_dir().as_deref()))
    }
}

/// `path` as `~/…` when it is a file inside `home`; `None` keeps it as it is.
pub fn portable_path(path: &Path, home: Option<&Path>) -> Option<String> {
    let home = home.filter(|home| home.is_absolute())?;
    let names = path
        .strip_prefix(home)
        .ok()?
        .components()
        .map(|component| match component {
            std::path::Component::Normal(name) => name.to_str().filter(|name| !name.contains(['/', '\\'])),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!names.is_empty()).then(|| format!("~/{}", names.join("/")))
}

/// A written path, with a leading `~/` (or `~\` on Windows) read as `home`.
/// Without a home folder the text stays as written, so it is reported as not
/// found rather than read somewhere else.
pub fn resolve_path(written: &str, home: Option<&Path>) -> PathBuf {
    let rest = written
        .strip_prefix("~/")
        .or_else(|| written.strip_prefix("~\\").filter(|_| cfg!(windows)));
    match (rest, home.filter(|home| home.is_absolute())) {
        (Some(rest), Some(home)) => {
            let separators: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
            let mut path = home.to_path_buf();
            path.extend(rest.split(separators).filter(|name| !name.is_empty()));
            path
        }
        _ => PathBuf::from(written),
    }
}

pub use ibis_core::zotero::Library as ZoteroLibrary;

/// Where the editor endpoint listens, and the token that opens it. The token
/// is a capability, so it never prints and never leaves in a backup.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditorEndpoint {
    pub port: u16,
    pub token: String,
}

impl std::fmt::Debug for EditorEndpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorEndpoint")
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl EditorEndpoint {
    pub(super) fn fresh() -> Option<Self> {
        let token = crate::library::identity::random_id().ok()?;
        Some(Self { port: 23_124, token })
    }
}

// Other systems use a colour menu icon. Windows opts into a written item type.
macro_rules! preference_default {
    (monochrome_menu_bar: bool($on:literal)) => {
        cfg!(target_os = "macos") && $on
    };
    (show_item_type: bool($on:literal)) => {
        !cfg!(target_os = "windows") && $on
    };
    ($field:ident: bool($on:literal)) => {
        $on
    };
    ($field:ident: $type:ident($style:ident)) => {
        $type::DEFAULT
    };
}

macro_rules! defaults {
    ($($variant:ident $field:ident: $type:ident $control:tt $row:tt,)*) => {
        pub struct Defaults {
            $(pub $field: $type,)*
        }

        pub const DEFAULTS: Defaults = Defaults {
            $($field: preference_default!($field: $type $control),)*
        };
    };
}
ibis_core::preference_table!(defaults);

pub const fn paste_default(linux: bool) -> bool {
    DEFAULTS.paste && !linux
}

/// A choice as the file stores it: nothing when it is the default.
pub fn unless_default<T: PartialEq>(value: T, default: T) -> Option<T> {
    (value != default).then_some(value)
}

// Only these settings need more than a fallback to the declared default.
macro_rules! resolved {
    (interface_language: InterfaceLanguage) => {
        pub fn interface_language(&self) -> InterfaceLanguage {
            self.interface_language
                .as_deref()
                .and_then(InterfaceLanguage::from_id)
                .filter(|language| {
                    ibis_core::contract::Language::from_tag(language.id()).is_none_or(|language| language.offered())
                })
                .unwrap_or_default()
        }
    };
    (paste: bool) => {
        pub fn paste(&self) -> bool {
            self.paste.unwrap_or(paste_default(cfg!(target_os = "linux")))
        }
    };
    (online_actions: bool) => {
        pub fn online_actions(&self) -> bool {
            self.online_actions.unwrap_or_else(online_default)
        }
    };
    ($field:ident: $type:ident) => {
        pub fn $field(&self) -> $type {
            self.$field.unwrap_or(DEFAULTS.$field)
        }
    };
}

/// Quiet, device-local feedback. No reference text or library paths are stored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Delights {
    pub paste_count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citation_milestone: Option<u32>,
    #[serde(skip_serializing_if = "is_default")]
    pub library_milestone: usize,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// A website's format is kept by its site name alone: an entry holding
/// anything else, such as a full address written by hand, is dropped as it is
/// read, so it is never saved again or shown.
fn site_names_only<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Vec<AppOutput>, D::Error> {
    let mut outputs = Vec::<AppOutput>::deserialize(value)?;
    outputs.retain(|entry| {
        entry.app.system != ibis_core::destination::System::Web || {
            let name = entry.app.normalized();
            !name.is_empty() && name == entry.app.id
        }
    });
    Ok(outputs)
}

/// Settings retain unknown fields locally, without carrying them in backups.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Settings {
    #[serde(flatten)]
    pub portable: Portable,
    #[serde(flatten)]
    pub device: Device,
    #[serde(flatten)]
    #[schemars(skip)]
    pub unknown: serde_json::Map<String, Value>,
}

macro_rules! portable {
    ($($variant:ident $field:ident: $type:ident $control:tt $row:tt,)*) => {
        /// Choices that may travel to another computer in a backup.
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
        #[serde(default)]
        pub struct Portable {
            pub schema_version: u32,
            /// Explicit global shortcut per system; none stays unwritten.
            #[serde(skip_serializing_if = "Shortcuts::is_empty")]
            pub shortcut: Shortcuts,
            /// Custom picker and Reader keys per command and system; an empty one
            /// is a key taken away, and defaults stay unwritten.
            #[serde(skip_serializing_if = "BTreeMap::is_empty")]
            pub keys: BTreeMap<crate::keys::KeyCommand, Shortcuts>,
            /// The library to read, when one is chosen.
            #[serde(skip_serializing_if = "Option::is_none")]
            pub library: Option<LibrarySetting>,
            /// The default output: an id from the engine's `outputs` list, written
            /// once chosen. An unavailable style stays selected until replaced;
            /// anything but text reads as no choice, so the rest of the file is kept.
            #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "text_or_none")]
            pub output: Option<String>,
            /// Your format in Markdown, LaTeX and Typst apps: a key output's id.
            /// `output` is your format everywhere else.
            #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "text_or_none")]
            pub key_output: Option<String>,
            #[serde(skip_serializing_if = "Vec::is_empty")]
            pub pinned_styles: Vec<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub citation_locale: Option<String>,
            /// The online services switched on. A fresh profile uses the basic
            /// lookups. An empty selection disables every service.
            #[serde(skip_serializing_if = "Option::is_none")]
            pub online_services: Option<BTreeSet<ibis_core::contract::settings::OnlineService>>,
            /// The email Unpaywall asks for. It is sent only to Unpaywall, and never
            /// leaves in a backup or in diagnostics.
            #[serde(skip_serializing_if = "Option::is_none")]
            pub unpaywall_email: Option<String>,
            $(
                #[serde(skip_serializing_if = "Option::is_none")]
                pub $field: Option<<$type as native::Saved>::As>,
            )*
        }

        impl Default for Portable {
            fn default() -> Self {
                Self {
                    schema_version: SCHEMA_VERSION,
                    shortcut: Shortcuts::default(),
                    keys: BTreeMap::new(),
                    library: None,
                    output: None,
                    key_output: None,
                    pinned_styles: Vec::new(),
                    citation_locale: None,
                    online_services: None,
                    unpaywall_email: None,
                    $($field: None,)*
                }
            }
        }

        impl Portable {
            $(resolved!($field: $type);)*
        }
    };
}
ibis_core::preference_table!(portable);

/// Choices and capabilities that belong to this computer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Device {
    /// An explicitly supplied domain and the decision for a particular resolver.
    /// Never infer these from an account or include them in a backup.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub university_domain: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub university_library: Option<String>,
    /// Search destinations stay on the computer where the person enabled them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lab_catalogue: Option<crate::online::catalogue_search::LabCatalogue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bnf_endpoint: Option<String>,
    /// Library titles explicitly made searchable by the operating system on this device.
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub spotlight_libraries: std::collections::BTreeSet<ibis_core::contract::LibraryId>,
    /// Libraries the Mac's Shortcuts may search, cite and check with. Turned on by
    /// themselves: letting the system search titles never lets a shortcut in.
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub shortcuts_libraries: std::collections::BTreeSet<ibis_core::contract::LibraryId>,
    /// Stops requests from assistant connections that use this profile.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pause_ai: bool,
    /// Present while Google Docs is turned on, with the sidebar the person allowed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub google_docs: Option<crate::google_docs::GoogleDocs>,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub ai_search_denied: std::collections::BTreeSet<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ai_log_queries: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attachment_text_once: Vec<ibis_core::contract::LibraryId>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub ai_grants: BTreeMap<String, agent_access::AppGrants>,
    /// Shared by local processes. A revision of access settings, never a grant.
    #[serde(skip_serializing_if = "Option::is_none")]
    ai_access_revision: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub attachment_text_grants:
        BTreeMap<ibis_core::contract::LibraryId, ibis_core::contract::settings::SettingsGrantAttribution>,
    #[serde(skip_serializing_if = "crate::picker::NoticeMemory::is_empty")]
    pub picker_notices: crate::picker::NoticeMemory,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share_format: Option<ibis_core::contract::home::HomeExportFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delights: Option<Delights>,
    /// A native shortcut can recheck these confirmed pairs by path digest.
    /// Only Use Library chooses the bibliography for this opening.
    // Earlier display-only history did not authorize automatic recognition.
    #[serde(default, rename = "confirmed_manuscripts", skip_serializing_if = "Vec::is_empty")]
    pub document_libraries: Vec<(ibis_core::contract::Fingerprint, ibis_core::contract::Fingerprint)>,
    /// Explicit writing contexts; bibliography locations stay on this computer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writings: Vec<writings::Writing>,
    /// Normalized system/app identifiers mapped to writing names.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub writing_apps: BTreeMap<String, String>,
    /// Choosing Anywhere in Welcome makes unlisted desktop apps use the document style.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub documents_for_unlisted_apps: bool,
    /// The format chosen for each app, the most recently chosen last, at most
    /// [`MAX_APP_OUTPUTS`]. It stays on this computer.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "site_names_only")]
    pub app_outputs: Vec<AppOutput>,
    /// The Zotero profile read while Zotero is closed, by its safe name;
    /// `None` until a computer with several profiles needs a choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zotero_profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zotero_better_bibtex: Option<bool>,
    /// A `.bib` of the open libraries that Ibis keeps current, for apps that
    /// read one file (`crate::kept`); absent means none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept_bib: Option<std::path::PathBuf>,
    /// The editor endpoint; absent means off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_endpoint: Option<EditorEndpoint>,
    /// Whether Ibis checks GitHub for updates. On the Mac `None`
    /// means Sparkle has not asked yet. Windows and Linux follow the row's
    /// default, on: Ibis says when a new version is out and installs nothing
    /// until the person presses Install.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_checks: Option<bool>,
    /// The channel Windows and Linux take updates from; `None` is the
    /// channel this build came from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_channel: Option<ibis_core::contract::settings::UpdateChannel>,
    /// Libraries whose attachment text AI apps may read through `ibis mcp`,
    /// stored as the complete opaque library ids from `ibis libraries --json`.
    /// A library not listed stays closed to them. It is a
    /// grant, so it stays on this computer, as paste approvals do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachment_text: Vec<ibis_core::contract::LibraryId>,
    /// Allow attachment text tools (CLI and MCP) to read files outside the
    /// library file's folder or Zotero's storage folder, on this computer only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub attachment_text_outside_library: bool,
    /// A folder this computer keeps a copy of its settings in, such as one
    /// iCloud Drive, Dropbox or OneDrive syncs, written as `~/…` in the home
    /// folder. Other computers using the same folder offer that copy for
    /// review; nothing applies on its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup_folder: Option<String>,
    /// This computer's random id in the backup folder, made when one is chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub computer: Option<String>,
    /// The folder copy from another computer that this one last applied or
    /// kept its own settings over, so it is offered once.
    #[serde(rename = "backup_seen_fingerprint", skip_serializing_if = "Option::is_none")]
    pub backup_seen: Option<ibis_core::contract::Fingerprint>,
}

/// The most libraries `attachment_text` may name.
const MAX_ATTACHMENT_TEXT: usize = 64;

// A dedicated stdio picker can follow a vault's explicit --zotero
// selection. Keep it out of the saved settings and the shared daemon.
// Workers checking that a selection still stands see the same choice.
static PRIVATE_LIBRARY: std::sync::OnceLock<LibrarySetting> = std::sync::OnceLock::new();

/// For a private process started with --zotero, before it opens any engine.
pub fn use_personal_zotero() {
    PRIVATE_LIBRARY.get_or_init(|| LibrarySetting::Zotero(ZoteroLibrary::User.into()));
}

impl Settings {
    pub(crate) fn first_run(&self) -> bool {
        self.portable.library.is_none() && self.device.picker_notices.welcome_practiced.is_none()
    }

    pub fn chosen(&self) -> Option<&LibrarySetting> {
        PRIVATE_LIBRARY.get().or_else(|| {
            self.portable
                .library
                .as_ref()
                .filter(|_| self.portable.search_library())
        })
    }

    /// Whether the person let AI apps read `library`'s attachment text.
    pub fn attachment_text(&self, library: &ibis_core::contract::LibraryId) -> bool {
        self.device.attachment_text.contains(library)
    }

    /// The format chosen for `app`, compared as the platform compares app ids.
    pub fn app_output(&self, app: &ibis_core::destination::AppId) -> Option<&str> {
        let key = app.normalized();
        self.device
            .app_outputs
            .iter()
            .find(|entry| entry.app.system == app.system && entry.app.id == key)
            .map(|entry| entry.output.as_str())
    }

    /// Remember `output` for `app` as the most recent choice.
    /// A website ID that is not a site name is never kept.
    pub fn remember_app_output(&mut self, app: &ibis_core::destination::AppId, output: String) {
        let app = ibis_core::destination::AppId {
            system: app.system,
            id: app.normalized(),
        };
        if app.id.is_empty() {
            return;
        }
        self.device.app_outputs.retain(|entry| entry.app != app);
        self.device.app_outputs.push(AppOutput { app, output });
        let excess = self.device.app_outputs.len().saturating_sub(MAX_APP_OUTPUTS);
        self.device.app_outputs.drain(..excess);
    }

    /// Forget the normalized app identity, just as it was remembered.
    pub fn forget_app_output(&mut self, app: &ibis_core::destination::AppId) {
        let key = app.normalized();
        self.device
            .app_outputs
            .retain(|entry| entry.app.system != app.system || entry.app.normalized() != key);
    }
}

/// Whether this engine runs for a test: `IBIS_TEST_PROFILE=1`, which every
/// test home, shell test fixture, dev script and the CI set, or `shots`, for
/// screenshots. No outside host is reached even after a test turns online
/// actions on, and update checks wait to be asked.
pub use ibis_os::paths::test_profile;

fn online_default() -> bool {
    // Unit tests check the real default; their HTTP client refuses every outside host.
    if cfg!(test) {
        return DEFAULTS.online_actions;
    }
    // Tests start offline; screenshots show the real default.
    DEFAULTS.online_actions && std::env::var_os("IBIS_TEST_PROFILE").is_none_or(|value| value != "1")
}

impl Portable {
    /// The selected services, independent of the Online actions switch.
    pub fn online_services(&self) -> BTreeSet<ibis_core::contract::settings::OnlineService> {
        self.online_services
            .clone()
            .unwrap_or_else(|| Self::implicit_online_services(self.online_actions))
    }

    fn implicit_online_services(master: Option<bool>) -> BTreeSet<ibis_core::contract::settings::OnlineService> {
        // Older settings omitted an empty service list even when the master switch was saved.
        if master.is_some() {
            BTreeSet::new()
        } else {
            ibis_core::contract::settings::OnlineService::LOOKUP
                .into_iter()
                .collect()
        }
    }

    pub fn set_online_actions(&mut self, on: bool) {
        self.edit_online_services();
        self.online_actions = Some(on);
    }

    /// Writes down the online defaults in force, so a change to one service
    /// keeps the others as they were.
    pub fn edit_online_services(&mut self) -> &mut BTreeSet<ibis_core::contract::settings::OnlineService> {
        let master = self.online_actions;
        self.online_actions = Some(self.online_actions());
        self.online_services
            .get_or_insert_with(|| Self::implicit_online_services(master))
    }

    /// Whether `service` may be reached: Online actions and its own switch are
    /// on, and Unpaywall has an email to send.
    pub fn online_service(&self, service: ibis_core::contract::settings::OnlineService) -> bool {
        use ibis_core::contract::settings::OnlineService;
        self.online_actions()
            && crate::resting::service_offered(service)
            && self.online_services().contains(&service)
            && (service != OnlineService::Unpaywall || self.unpaywall_email.is_some())
    }

    /// This system's custom keys.
    pub fn keys_here(&self) -> BTreeMap<crate::keys::KeyCommand, String> {
        self.keys
            .iter()
            .filter_map(|(command, keys)| Some((*command, keys.here()?.to_owned())))
            .collect()
    }

    /// What these settings choose for the picker on this system.
    pub fn picker_choices(&self) -> crate::picker::PickerChoices {
        crate::picker::PickerChoices {
            keys: crate::keys::picker_keys(crate::SYSTEM, self.shortcut.here(), &self.keys_here()),
            text_size: self.text_size(),
            picker_size: self.picker_size(),
            commands_in_search: self.commands_in_search(),
            always_add_page: self.always_add_page(),
            remember_search: self.remember_search(),
            citation_locale: self.citation_locale.clone(),
            plain_references: self.bibliography_format() == BibliographyFormat::PlainText,
            word_fields: self.word_fields(),
            show_tips: self.show_tips(),
            details: crate::picker::RowDetails {
                authors: self.row_authors(),
                year: self.row_year(),
                venue: self.row_venue(),
                citekey: self.row_citekey(),
                doi: self.row_doi(),
                tags: self.row_tags(),
                size: self.density(),
            },
        }
    }

    /// Every command's effective keys on this system.
    pub fn effective_keys(&self) -> BTreeMap<crate::keys::Target, Vec<crate::keys::Binding>> {
        crate::keys::effective(crate::SYSTEM, self.shortcut.here(), &self.keys_here())
    }
}

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("settings.json changed while saving; try again")]
    Changed,
    #[error("settings are being saved by another Ibis; wait for it to finish, then try again")]
    Busy,
    #[error("the settings file could not be read: {0}")]
    Unreadable(#[from] io::Error),
    #[error("the settings file is not valid: {0}")]
    Invalid(String),
    /// An invalid Zotero list member, counted from one; no member value is kept.
    #[error(
        "the settings file is not valid: Zotero library entry {position} must be \"user\" or {{\"group\": <non-negative integer ID>}}"
    )]
    InvalidZoteroLibraryEntry { position: usize },
    #[error("the settings file was written by a newer version of Ibis (format {0}); it was left unchanged")]
    NewerVersion(u32),
    /// A refused backup when the primary entry is absent; retain its error source.
    #[error("settings.json.bak: {0}")]
    Backup(#[source] Box<SettingsError>),
}

impl From<SettingsError> for ibis_core::contract::EngineError {
    /// The code, and the reason, which names the settings: the code alone says
    /// that the input isn't valid or that a library couldn't be read.
    fn from(error: SettingsError) -> Self {
        let code = error.code();
        match error {
            SettingsError::Invalid(_) | SettingsError::InvalidZoteroLibraryEntry { .. } => {
                Self::because(code, ibis_core::contract::ErrorReason::SettingsInvalid)
            }
            SettingsError::Backup(inner) => (*inner).into(),
            SettingsError::Busy | SettingsError::Changed | SettingsError::Unreadable(_) => {
                Self::because(code, ibis_core::contract::ErrorReason::SettingsUnavailable)
            }
            SettingsError::NewerVersion(_) => code.into(),
        }
    }
}

impl SettingsError {
    /// The code every front end reports this failure under.
    pub fn code(&self) -> ibis_core::contract::ErrorCode {
        use ibis_core::contract::ErrorCode;
        match self {
            Self::NewerVersion(_) => ErrorCode::NewerFormat,
            Self::Backup(inner) => inner.code(),
            Self::Invalid(_) | Self::InvalidZoteroLibraryEntry { .. } => ErrorCode::BadInput,
            Self::Unreadable(_) | Self::Changed | Self::Busy => ErrorCode::SourceUnavailable,
        }
    }
}

/// The outcome of the existing primary-file read, independent of parsing or backup recovery.
/// This is in-memory provenance, never a persisted setting or raw diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimaryRead {
    /// The read and entry metadata returned NotFound; the backup was tried before defaults.
    Missing,
    /// UTF-8 contents were read; `Loaded::problem` says whether they were valid.
    Present,
    /// The read failed without confirming an absent entry; backup recovery was attempted.
    Unreadable,
}

/// Result of loading: the settings to use, and a problem to show the user, if any.
#[derive(Debug)]
pub struct Loaded {
    pub(crate) settings: Settings,
    pub problem: Option<SettingsError>,
    /// Captured by the primary read, not inferred from the returned settings.
    pub primary_read: PrimaryRead,
    /// Recovery provenance from the same read, even if the backup equals defaults.
    pub from_backup: bool,
    /// Links to a project's file were followed by this read; the next write keeps that.
    followed: bool,
}

impl Loaded {
    /// Only a primary read may supply settings to citation and native effects.
    pub fn cites(&self) -> Result<&Settings, &SettingsError> {
        self.problem.as_ref().map_or(Ok(&self.settings), Err)
    }

    /// A backup may supply the interface language even when citation settings are unavailable.
    pub fn interface_language(&self) -> Option<String> {
        if !self.from_backup && self.problem.is_some() {
            return None;
        }
        self.settings.portable.interface_language.clone()
    }
}

fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
}

/// A stored choice read leniently: anything but text, as another version may
/// have written, is no choice at all.
fn text_or_none<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::String(text) => Some(text),
        _ => None,
    })
}

pub(crate) fn parse(text: &str) -> Result<Settings, SettingsError> {
    parse_value(serde_json::from_str(without_bom(text)).map_err(|e| SettingsError::Invalid(e.to_string()))?)
}

/// The text after a leading byte order mark, which Windows PowerShell 5 and
/// older Notepad write at the start of UTF-8 files. JSON forbids it, but the
/// file is still the person's settings.
pub(crate) fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

fn parse_value(value: Value) -> Result<Settings, SettingsError> {
    let settings = parse_fields(value)?;
    validate_settings(&settings)?;
    Ok(settings)
}

fn parse_fields<T: serde::de::DeserializeOwned>(mut value: Value) -> Result<T, SettingsError> {
    if let Some(fields) = value.as_object_mut() {
        fields.remove("$schema");
    }
    let invalid = |e: serde_json::Error| SettingsError::Invalid(e.to_string());
    // The version is checked before any other field: a newer format may
    // change field types, and must still be recognised as newer.
    let version = match value.get("schema_version") {
        None => u64::from(SCHEMA_VERSION),
        Some(v) => v
            .as_u64()
            .ok_or_else(|| SettingsError::Invalid("schema_version must be a whole number".into()))?,
    };
    if version > u64::from(SCHEMA_VERSION) {
        return Err(SettingsError::NewerVersion(u32::try_from(version).unwrap_or(u32::MAX)));
    }
    if version < u64::from(SCHEMA_VERSION) {
        return Err(SettingsError::Invalid(format!("unsupported settings format {version}")));
    }
    let settings = T::deserialize(&value).map_err(|error| {
        // Untagged enums discard the failing member's context. Inspect the
        // existing JSON only after failure; never include that value in text.
        if let Some(libraries) = value.pointer("/library/zotero").and_then(Value::as_array) {
            for (index, library) in libraries.iter().enumerate() {
                if ZoteroLibrary::deserialize(library).is_err() {
                    return SettingsError::InvalidZoteroLibraryEntry { position: index + 1 };
                }
            }
        }
        invalid(error)
    })?;
    Ok(settings)
}

fn validate_settings(settings: &Settings) -> Result<(), SettingsError> {
    writings::validate(&settings.device.writings).map_err(|error| SettingsError::Invalid(error.to_string()))?;
    if settings.device.attachment_text.len() > MAX_ATTACHMENT_TEXT {
        return Err(SettingsError::Invalid("too many attachment text libraries".into()));
    }
    if settings.device.writing_apps.len() > 200
        || settings.device.writing_apps.iter().any(|(key, name)| {
            let Some((system, id)) = key.split_once(':') else {
                return true;
            };
            let system = match system {
                "macos" => System::Macos,
                "windows" => System::Windows,
                "linux" => System::Linux,
                _ => return true,
            };
            key.len() > 512
                || id.is_empty()
                || key.chars().any(char::is_control)
                || ibis_core::destination::AppId { system, id: id.into() }.normalized() != id
                || writings::find(settings, name).is_err()
        })
    {
        return Err(SettingsError::Invalid("invalid writing app choices".into()));
    }
    Ok(())
}

/// Load settings, falling back to the backup, then to defaults. Report a missing
/// primary when a backup is recovered, and other primary problems unconditionally.
/// With no primary, a refused backup reports its own error instead of being treated as absent.
pub fn load(path: &Path) -> Loaded {
    load_bytes(path, read_regular_bytes(path))
}

/// [`load`] for a Return, and for whoever holds a lock it needs: no disk is
/// asked where a project's file is.
pub fn load_at_once(path: &Path) -> Loaded {
    followed(parse_bytes(path, read_regular_bytes(path)), false)
}

/// Load the observation already captured by the owner, without rereading a
/// primary that an editor may have changed since its fingerprint was taken.
fn load_bytes(path: &Path, primary: io::Result<Vec<u8>>) -> Loaded {
    followed(parse_bytes(path, primary), true)
}

fn followed(mut loaded: Loaded, look: bool) -> Loaded {
    loaded.followed = writings::follow(&mut loaded.settings, look);
    loaded
}

/// Where a project's `file` really is, also when it was away before.
pub(crate) fn real_place(path: &Path, file: &Path) -> PathBuf {
    let saved = parse_bytes(path, read_regular_bytes(path)).settings;
    let mut writings = saved.device.writings.iter();
    writings
        .any(|writing| !writing.followed && writing.bibliography.as_deref() == Some(file))
        .then(|| writings::known(file).or_else(|| writings::look(file)))
        .flatten()
        .unwrap_or_else(|| file.to_path_buf())
}

/// [`real_place`], kept: a link pointed elsewhere from now on takes no project
/// along.
pub(crate) fn keep_followed(path: &Path, file: &Path) -> PathBuf {
    let real = real_place(path, file);
    if load(path).followed {
        // Unsaved, this process still knows the real places.
        let _ = transaction(path, |_| Ok::<_, SettingsError>(()));
    }
    real
}

fn parse_bytes(path: &Path, primary: io::Result<Vec<u8>>) -> Loaded {
    let primary = primary
        .and_then(|bytes| String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)));
    let (primary_read, primary) = match primary {
        Ok(text) => (PrimaryRead::Present, parse(&text)),
        Err(e)
            if e.kind() == io::ErrorKind::NotFound
                && fs::symlink_metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            (PrimaryRead::Missing, Err(SettingsError::Unreadable(e)))
        }
        Err(e) => (PrimaryRead::Unreadable, Err(SettingsError::Unreadable(e))),
    };
    match primary {
        Ok(settings) => Loaded {
            settings,
            problem: None,
            primary_read,
            from_backup: false,
            followed: false,
        },
        Err(problem) => {
            let backup_path = backup_path(path);
            let backup = read_regular(&backup_path)
                .map_err(SettingsError::from)
                .and_then(|text| parse(&text));
            let from_backup = backup.is_ok();
            let mut problem = Some(problem);
            let settings = backup.unwrap_or_else(|error| {
                if primary_read == PrimaryRead::Missing {
                    let absent = matches!(&error, SettingsError::Unreadable(e) if e.kind() == io::ErrorKind::NotFound)
                        && fs::symlink_metadata(&backup_path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
                    problem = (!absent).then_some(SettingsError::Backup(Box::new(error)));
                }
                Settings::default()
            });
            Loaded {
                settings,
                problem,
                primary_read,
                from_backup,
                followed: false,
            }
        }
    }
}

/// Create an absent settings file for its editor without replacing any entry
/// another writer created meanwhile. Existing regular files remain editable,
/// including half-written JSON; this operation never repairs their contents.
fn ensure_file(path: &Path) -> Result<(), SettingsError> {
    let _writer = writer_lock(path)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    write_editor_schema(path)?;
    let before = snapshot(path);
    if let Ok(bytes) = &before {
        if let Ok(mut value) =
            serde_json::from_slice::<Value>(bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(bytes))
            && let Some(fields) = value.as_object_mut()
            && fields.get("$schema").and_then(Value::as_str) != Some(EDITOR_SCHEMA)
            && parse_value(value.clone()).is_ok()
        {
            value["$schema"] = Value::from(EDITOR_SCHEMA);
            let json = json_bytes(&value)?;
            let target = fs::canonicalize(path)?;
            let replacement = owner::writing(|| AtomicFile::new(&target, &json)?.stored())?;
            if before != snapshot(path) {
                return Err(SettingsError::Changed);
            }
            owner::writing(|| replacement.replace())?;
            owner::committed(before, json);
        }
        return Ok(());
    }
    if fs::symlink_metadata(path).is_ok() {
        return require_regular(path).map_err(Into::into);
    }
    let loaded = load(path);
    if let Some(problem) = loaded.problem {
        return Err(problem);
    }
    let json = settings_json(&loaded.settings)?;
    match AtomicFile::new(path, &json)?.create() {
        Ok(()) => {
            owner::committed(Err(io::ErrorKind::NotFound), json);
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => require_regular(path).map_err(Into::into),
        Err(error) => Err(error.into()),
    }
}

const EDITOR_SCHEMA: &str = "./settings.schema.json";

fn json_bytes(value: &impl Serialize) -> Result<Vec<u8>, SettingsError> {
    let mut json = serde_json::to_vec_pretty(value).map_err(|error| SettingsError::Invalid(error.to_string()))?;
    json.push(b'\n');
    Ok(json)
}

fn settings_json(settings: &Settings) -> Result<Vec<u8>, SettingsError> {
    #[derive(Serialize)]
    struct File<'a> {
        #[serde(rename = "$schema")]
        schema: &'static str,
        #[serde(flatten)]
        settings: &'a Settings,
    }
    json_bytes(&File {
        schema: EDITOR_SCHEMA,
        settings,
    })
}

fn write_editor_schema(path: &Path) -> Result<(), SettingsError> {
    static SCHEMA: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let schema = if let Some(cached) = SCHEMA.get() {
        cached
    } else {
        let mut schema = schemars::schema_for!(Settings);
        let fields = schema
            .as_object_mut()
            .and_then(|root| root.get_mut("properties"))
            .and_then(Value::as_object_mut)
            .ok_or_else(|| SettingsError::Invalid("settings schema has no properties".into()))?;
        fields.insert("$schema".into(), serde_json::json!({ "type": "string" }));
        let mut describe = |field: &str, id: &str| {
            let property = fields
                .get_mut(field)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| SettingsError::Invalid(format!("settings schema has no {field} property")))?;
            let description = crate::catalogue::text(id, None, &[]).unwrap_or_default();
            property.insert("description".into(), Value::from(description));
            Ok::<_, SettingsError>(())
        };
        for &key in ibis_core::contract::settings::Preference::ALL {
            describe(key.file_key(), declaration::help_line_id(key))?;
        }
        describe("shortcut", declaration::shortcut_help_line_id())?;
        describe("library", declaration::library_help_line_id())?;
        let keys = fields
            .get_mut("keys")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| SettingsError::Invalid("settings schema has no keys property".into()))?;
        let binding_schema = keys.get("additionalProperties").cloned().unwrap_or(Value::Null);
        let descriptions = declaration::key_help_lines()
            .filter_map(|(command, id)| {
                let Value::String(command) = serde_json::to_value(command).ok()? else {
                    return None;
                };
                let description = crate::catalogue::text(id, None, &[])?;
                Some((
                    command,
                    serde_json::json!({ "allOf": [binding_schema], "description": description }),
                ))
            })
            .collect::<serde_json::Map<_, _>>();
        keys.insert("properties".into(), Value::Object(descriptions));
        let bytes = json_bytes(&schema)?;
        SCHEMA.get_or_init(|| bytes)
    };
    let schema_path = path.with_file_name(EDITOR_SCHEMA.trim_start_matches("./"));
    if !read_regular_bytes(&schema_path).is_ok_and(|bytes| bytes == *schema) {
        AtomicFile::new(&schema_path, schema)?.replace()?;
    }
    Ok(())
}

type Snapshot = Result<Vec<u8>, io::ErrorKind>;
fn snapshot(path: &Path) -> Snapshot {
    read_regular_bytes(path).map_err(|error| error.kind())
}

/// A save flushes a few small files. A turn in [`Owner`] waits longer than this.
const WRITER_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// One process owns the writer section, including direct saves outside a queue.
/// Another process saving waits its turn too, and only one that holds the lock
/// for longer than [`WRITER_WAIT`], as a suspended one does, makes it refuse.
/// The empty lock file stays in place: removing it would split the lock domain.
pub(super) fn writer_lock(path: &Path) -> Result<WriterLock, SettingsError> {
    static WRITER: Mutex<()> = Mutex::new(());
    // A save started while this thread already holds the writer would wait on
    // itself forever: refuse it at once instead, and fail loudly in tests.
    if HOLDING.get() {
        debug_assert!(false, "a settings writer was started while this thread holds one");
        return Err(SettingsError::Busy);
    }
    #[cfg(test)]
    if WRITER.try_lock().is_err() {
        writer_attempted();
    }
    let local = WRITER.recover_lock();
    let target = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            let linked = fs::canonicalize(path)?;
            if is_side_file(path, &linked) {
                path.to_path_buf()
            } else {
                linked
            }
        }
        _ => path.to_path_buf(),
    };
    let lock = target.with_extension("json.lock");
    if let Some(parent) = lock.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    match fs::symlink_metadata(&lock) {
        Ok(metadata) if !metadata.file_type().is_file() => {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "settings lock is not a regular file").into());
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let file = open_private(&lock)?;
    let acquired = lock_within(&file, WRITER_WAIT);
    #[cfg(test)]
    writer_attempted();
    acquired.map_err(|error| match error.kind() {
        io::ErrorKind::WouldBlock => SettingsError::Busy,
        _ => SettingsError::Unreadable(error),
    })?;
    HOLDING.set(true);
    Ok(WriterLock { file, _local: local })
}

/// Keep the current primary settings stable against Ibis writes while a
/// native client publishes an already checked citation.
pub(crate) fn with_delivery_settings<T>(
    path: &Path,
    deliver: impl FnOnce(Option<&Settings>) -> T,
) -> Result<T, SettingsError> {
    let _writer = writer_lock(path)?;
    let loaded = load_at_once(path);
    Ok(deliver(loaded.cites().ok()))
}

thread_local! {
    static HOLDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) struct WriterLock {
    file: fs::File,
    _local: MutexGuard<'static, ()>,
}

#[cfg(test)]
thread_local! {
    static WRITER_ATTEMPT: std::cell::RefCell<Option<std::sync::mpsc::Sender<()>>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
fn writer_attempted() {
    WRITER_ATTEMPT.with(|attempt| {
        if let Some(attempt) = attempt.take() {
            let _ = attempt.send(());
        }
    });
}

impl Drop for WriterLock {
    fn drop(&mut self) {
        HOLDING.set(false);
        // Closing this descriptor alone is insufficient: a concurrently
        // spawned child may share its open file description until exec.
        // End the transaction's lock explicitly before releasing the file.
        while self
            .file
            .unlock()
            .is_err_and(|error| error.kind() == io::ErrorKind::Interrupted)
        {}
    }
}

fn write_settings_checked(
    path: &Path,
    settings: &Settings,
    recovering: bool,
    expected: &Snapshot,
    keep_backup: bool,
) -> Result<bool, SettingsError> {
    validate_settings(settings)?;
    let before = load(path);
    if let Some(problem) = before.problem {
        let source = match &problem {
            SettingsError::Backup(error) => error.as_ref(),
            _ => &problem,
        };
        if matches!(source, SettingsError::NewerVersion(_)) {
            return Err(problem);
        }
    }
    // Finish an earlier failed clear before making that history available again.
    if !before.settings.portable.recent_citations() && settings.portable.recent_citations() {
        crate::recents::clear_locked(path, true, false)?;
    }
    let temporary = path.with_extension("json.tmp");
    let backup = backup_path(path);
    for candidate in [path, temporary.as_path(), backup.as_path()] {
        if let Err(error) = require_regular(candidate) {
            // A dangling primary/backup may point to the fresh output name.
            let absent = error.kind() == io::ErrorKind::NotFound
                && (candidate == temporary.as_path()
                    || fs::symlink_metadata(candidate).is_err_and(|e| e.kind() == io::ErrorKind::NotFound));
            if !absent {
                return Err(SettingsError::Unreadable(error));
            }
        }
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = settings_json(settings)?;
    if json.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(settings_too_large().into());
    }
    if recovering {
        preserve_invalid(path)?;
    }
    // A settings file linked into a synced folder stays linked: the file it
    // points to is replaced, never the link (#1561). A link to one of Ibis's
    // own side files (an interrupted write, the backup) is replaced instead.
    let target = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            let linked = fs::canonicalize(path)?;
            if is_side_file(path, &linked) {
                path.to_path_buf()
            } else {
                linked
            }
        }
        _ => path.to_path_buf(),
    };
    write_editor_schema(path)?;
    let replacement = owner::writing(|| AtomicFile::new(&target, &json)?.stored())?;
    if *expected != snapshot(path) {
        return Err(SettingsError::Changed);
    }
    let backed_up = !keep_backup && !recovering && path.exists();
    if backed_up {
        let copy = AtomicFile::new(&backup, &read_regular_bytes(path)?)?;
        owner::writing(|| copy.replace())?;
    }
    if *expected != snapshot(path) {
        return Err(SettingsError::Changed);
    }
    owner::writing(|| replacement.replace())?;
    if before.settings.portable.library != settings.portable.library {
        crate::service::pdf_search_changed(before.settings.portable.library.is_some());
    }
    owner::committed(expected.clone(), json);
    Ok(backed_up)
}

/// Whether `linked` is a file Ibis keeps beside `path`, such as
/// `settings.json.tmp`, `settings.json.bak` or `settings.json.invalid-1`.
fn is_side_file(path: &Path, linked: &Path) -> bool {
    let same_folder = match (path.parent().map(fs::canonicalize), linked.parent()) {
        (Some(Ok(folder)), Some(linked_folder)) => folder == linked_folder,
        _ => false,
    };
    let (Some(file), Some(name)) = (
        path.file_name().and_then(|s| s.to_str()),
        linked.file_name().and_then(|s| s.to_str()),
    ) else {
        return false;
    };
    let numbered = |suffix: &str, prefix: &str| {
        suffix
            .strip_prefix(prefix)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    same_folder
        && name
            .strip_prefix(file)
            .and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(|suffix| {
                matches!(suffix, "tmp" | "bak") || numbered(suffix, "tmp-") || numbered(suffix, "invalid-")
            })
}

/// Copies that a sync service made of the settings file when two computers
/// changed it at once, such as `settings 2.json` (iCloud Drive),
/// `settings-PC.json` (OneDrive), `settings (conflicted copy).json` (Dropbox),
/// `settings (1).json` (Google Drive) or `settings.sync-conflict-….json`
/// (Syncthing). Ibis never merges them; it names them so the person can choose.
/// Only names are returned, from the folder of the file and, for a linked file,
/// the folder it points to; at most [`MAX_CONFLICTS`], sorted.
pub fn sync_conflicts(path: &Path) -> Vec<String> {
    let (Some(stem), Some(folder)) = (path.file_stem().and_then(|s| s.to_str()), path.parent()) else {
        return Vec::new();
    };
    let mut folders = vec![folder.to_path_buf()];
    if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
        && let Some(linked) = fs::canonicalize(path)
            .ok()
            .and_then(|target| target.parent().map(Path::to_path_buf))
        && !folders.contains(&linked)
    {
        folders.push(linked);
    }
    let mut names: Vec<String> = folders
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flat_map(|entries| entries.take(MAX_FOLDER_ENTRIES).flatten())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_sync_conflict(stem, name))
        .collect();
    names.sort();
    names.dedup();
    names.truncate(MAX_CONFLICTS);
    names
}

/// At most this many conflict copies are named.
pub const MAX_CONFLICTS: usize = 5;
/// A settings folder is small; a large synced folder is not read to its end.
const MAX_FOLDER_ENTRIES: usize = 4096;

fn is_sync_conflict(stem: &str, name: &str) -> bool {
    let Some(middle) = name.strip_prefix(stem).and_then(|rest| rest.strip_suffix(".json")) else {
        return false;
    };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    middle.strip_prefix(' ').is_some_and(digits)
        || middle
            .strip_prefix(" (")
            .and_then(|rest| rest.strip_suffix(')'))
            .is_some_and(|inside| digits(inside) || inside.contains("conflicted copy"))
        || middle
            .strip_prefix('-')
            .is_some_and(|host| !host.is_empty() && !host.contains('.'))
        || middle.starts_with(".sync-conflict-")
}

/// Copy and flush the damaged bytes before opening the temporary output.
/// Exclusive creation never overwrites an occupied name and works on
/// filesystems without hard links.
fn preserve_invalid(path: &Path) -> io::Result<()> {
    let bytes = match read_regular_bytes(path) {
        // A missing primary has no damaged bytes to preserve. Refuse a dangling
        // symlink rather than discarding an existing entry during recovery.
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && fs::symlink_metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            return Ok(());
        }
        other => other?,
    };
    let (invalid, mut file) = create_numbered(&path.with_extension("json"), ".invalid").map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            io::Error::new(error.kind(), "settings recovery names are exhausted")
        } else {
            error
        }
    })?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    sync_directory(&invalid);
    Ok(())
}

/// Change settings on disk: read the file as it is now, apply `change` and
/// save the result. Edits made since loading are kept. Recovery always needs
/// an explicit restore, so an ordinary edit cannot promote older cited choices.
#[cfg(test)]
fn update(path: &Path, change: impl FnOnce(&mut Settings)) -> Result<Settings, SettingsError> {
    transaction(path, |settings| {
        change(settings);
        Ok::<_, SettingsError>(())
    })
    .map(|(settings, ())| settings)
}

/// One checked read/change/write transaction, shared by CLI and app commands.
/// Refused edits publish nothing, and concurrent Ibis processes cannot lose edits.
pub(crate) fn transaction<T, E: From<SettingsError>>(
    path: &Path,
    change: impl FnOnce(&mut Settings) -> Result<T, E>,
) -> Result<(Settings, T), E> {
    transaction_with_backup(path, false, change)
}

fn transaction_with_backup<T, E: From<SettingsError>>(
    path: &Path,
    keep_backup: bool,
    change: impl FnOnce(&mut Settings) -> Result<T, E>,
) -> Result<(Settings, T), E> {
    let _writer = writer_lock(path).map_err(E::from)?;
    let before = snapshot(path);
    let loaded = load_at_once(path);
    if let Some(problem) = loaded.problem {
        return Err(problem.into());
    }
    let current = loaded.settings;
    let mut changed = current.clone();
    let result = change(&mut changed)?;
    if !changed.portable.recent_citations() || !current.portable.recent_citations() {
        changed.device.document_libraries.clear();
    }
    if before != snapshot(path) {
        return Err(SettingsError::Changed.into());
    }
    validate_settings(&changed).map_err(E::from)?;
    if changed != current || loaded.followed {
        write_settings_checked(path, &changed, false, &before, keep_backup).map_err(E::from)?;
    }
    drop(_writer);
    if current.portable.recent_citations() && !changed.portable.recent_citations() {
        crate::recents::clear_disabled(path).map_err(SettingsError::from)?;
    }
    Ok((changed, result))
}

// Metadata follows ordinary file symlinks, preserving their existing behavior.
// This refuses special files before opening them; it is not an external-writer lock.
pub(crate) use ibis_os::paths::{read_regular_bytes, require_regular, settings_too_large};

fn read_regular(path: &Path) -> io::Result<String> {
    String::from_utf8(read_regular_bytes(path)?).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

use ibis_core::contract::{Problem, Recovery, RecoveryInfo};

impl From<&crate::settings::SettingsError> for Problem {
    fn from(error: &crate::settings::SettingsError) -> Self {
        use crate::settings::SettingsError as S;
        let (code, recovery) = match error {
            S::Changed => ("changed", Recovery::Retry),
            S::Busy => ("busy", Recovery::Retry),
            S::Unreadable(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                ("read-only", Recovery::ReviewSettings)
            }
            S::Unreadable(_) => ("unreadable", Recovery::Retry),
            S::Invalid(_) | S::InvalidZoteroLibraryEntry { .. } => ("invalid", Recovery::ReviewSettings),
            S::NewerVersion(_) => ("newer", Recovery::UpgradeIbis),
            S::Backup(inner) => return inner.as_ref().into(),
        };
        Self {
            code: format!("settings-{code}"),
            info: RecoveryInfo::new(&format!("app-settings-error-{code}"), recovery),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_in_process_saves_wait_and_the_last_save_survives_reopen() -> Result<(), Box<dyn std::error::Error>> {
        use std::sync::mpsc;
        use std::time::Duration;
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("settings.json");
        let (started, holding) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let first_path = path.clone();
        let first = std::thread::spawn(move || {
            update(&first_path, |settings| {
                started.send(()).unwrap_or_else(|error| panic!("{error}"));
                held.recv_timeout(Duration::from_secs(5))
                    .unwrap_or_else(|error| panic!("{error}"));
                settings.portable.monochrome_menu_bar = Some(false);
            })
        });
        holding.recv_timeout(Duration::from_secs(5))?;
        let (attempt, attempted) = mpsc::channel();
        let last_path = path.clone();
        let last_settings = Settings {
            portable: crate::settings::Portable {
                text_size: Some(TextSize::Larger),
                ..Default::default()
            },
            ..Default::default()
        };
        let expected = last_settings.clone();
        let last = std::thread::spawn(move || {
            WRITER_ATTEMPT.with(|slot| slot.replace(Some(attempt)));
            update(&last_path, |s| *s = last_settings.clone())
        });
        // The second save has reached the contended writer while the first
        // still holds it. No scheduling delay or sleep creates the overlap.
        let overlapping = attempted.recv_timeout(Duration::from_secs(5));
        let released = release.send(());
        drop(release);
        overlapping?;
        released?;
        first.join().map_err(|_| "first save panicked")??;
        last.join().map_err(|_| "last save panicked")??;
        let reopened = load(&path);
        assert!(reopened.problem.is_none(), "{:?}", reopened.problem);
        assert_eq!(reopened.settings, expected);
        assert_eq!(
            load(&backup_path(&path)).settings.portable.monochrome_menu_bar,
            Some(false)
        );
        Ok(())
    }

    #[test]
    fn a_save_waits_for_the_save_of_another_process() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = directory.path().join("settings.json");
        // A second handle stands in for the other process: the system keeps them apart too.
        let other = open_private(&path.with_extension("json.lock")).unwrap_or_else(|error| panic!("{error}"));
        other.try_lock().unwrap_or_else(|error| panic!("{error}"));
        let held = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(other);
        });
        update(&path, |settings| settings.portable.text_size = Some(TextSize::Larger))
            .unwrap_or_else(|error| panic!("{error}"));
        held.join().unwrap_or_else(|_| panic!("the other save"));
        assert_eq!(load(&path).settings.portable.text_size, Some(TextSize::Larger));
    }

    #[test]
    fn a_child_inheriting_a_lock_descriptor_does_not_hold_up_the_next_save() {
        use std::io::BufRead;
        use std::process::{Child, Command, Stdio};
        const CHILD: &str = "IBIS_SETTINGS_INHERITED_LOCK_CHILD";
        if std::env::var_os(CHILD).is_some() {
            // The serial test runner can leave its progress prefix on the current line.
            println!("\nibis-lock-child-ready");
            std::io::stdout().flush().unwrap_or_else(|error| panic!("{error}"));
            loop {
                std::thread::park();
            }
        }
        struct Running(Child);
        impl Drop for Running {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = directory.path().join("settings.json");
        let locked = writer_lock(&path).unwrap_or_else(|error| panic!("{error}"));
        let mut child = Running(
            Command::new(std::env::current_exe().unwrap_or_else(|error| panic!("{error}")))
                .args([
                    "--exact",
                    "settings::tests::a_child_inheriting_a_lock_descriptor_does_not_hold_up_the_next_save",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .stdin(Stdio::from(
                    locked.file.try_clone().unwrap_or_else(|error| panic!("{error}")),
                ))
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap_or_else(|error| panic!("{error}")),
        );
        let output = child.0.stdout.take().unwrap_or_else(|| panic!("child stdout"));
        let (sent, ready) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(output).lines().map_while(Result::ok) {
                if line == "ibis-lock-child-ready" {
                    let _ = sent.send(());
                    break;
                }
            }
        });
        ready
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or_else(|error| panic!("{error}"));
        drop(locked);
        let saved = update(&path, |settings| settings.portable.text_size = Some(TextSize::Larger))
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(saved.portable.text_size, Some(TextSize::Larger));
        assert_eq!(load(&path).settings.portable.text_size, Some(TextSize::Larger));
    }

    #[test]
    fn opening_the_settings_file_creates_defaults_once_and_keeps_existing_edits() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = directory.path().join("settings.json");
        ensure_file(&path).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(load(&path).settings, Settings::default());
        let json: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["$schema"], "./settings.schema.json");
        let schema: Value =
            serde_json::from_slice(&fs::read(path.with_file_name("settings.schema.json")).unwrap()).unwrap();
        assert_eq!(
            schema["properties"]["small_surprises"]["description"],
            crate::catalogue::text("general-small-surprises-description", None, &[]).unwrap()
        );
        assert!(schema["properties"]["keys"]["properties"]["actions"]["description"].is_string());
        fs::write(&path, br#"{"text_size":"larger", "invented_field":17}"#).unwrap();
        ensure_file(&path).unwrap();
        let json: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["$schema"], "./settings.schema.json");
        assert_eq!(json["invented_field"], 17);
        assert_eq!(load(&path).settings.portable.text_size, Some(TextSize::Larger));
        std::fs::write(&path, b"{ still editing").unwrap_or_else(|error| panic!("{error}"));
        ensure_file(&path).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(std::fs::read(&path).unwrap_or_default(), b"{ still editing");
        std::fs::remove_file(&path).unwrap_or_else(|error| panic!("{error}"));
        std::fs::write(backup_path(&path), br#"{"text_size":"larger"}"#).unwrap_or_else(|error| panic!("{error}"));
        assert!(ensure_file(&path).is_err());
        assert!(!path.exists(), "opening the editor cannot promote a recovery copy");
        assert_eq!(load(&path).settings.portable.text_size, Some(TextSize::Larger));
    }

    fn dir(name: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("ibis-settings-{name}-"))
            .tempdir()
            .unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn settings_reads_refuse_oversized_primary_and_backup_files() {
        let directory = dir("bounded");
        let path = directory.path().join("settings.json");
        let mut text = String::from(r#"{"paste":false}"#);
        text.extend(std::iter::repeat_n(' ', 1024 * 1024 - text.len()));
        fs::write(&path, &text).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            load(&path).settings.portable.paste,
            Some(false),
            "the limit is inclusive"
        );
        text.push(' ');
        fs::write(&path, &text).unwrap_or_else(|e| panic!("{e}"));
        for _ in 0..2 {
            let loaded = load(&path);
            assert_eq!(loaded.primary_read, PrimaryRead::Unreadable);
            assert!(
                matches!(loaded.problem, Some(SettingsError::Unreadable(e)) if e.kind() == io::ErrorKind::FileTooLarge)
            );
            assert!(update(&path, |s| s.portable.paste = Some(true)).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap_or_default(), text);
        }
        fs::rename(&path, backup_path(&path)).unwrap_or_else(|e| panic!("{e}"));
        let loaded = load(&path);
        assert!(!loaded.from_backup);
        assert!(
            matches!(loaded.problem, Some(SettingsError::Backup(error)) if matches!(error.as_ref(), SettingsError::Unreadable(e) if e.kind() == io::ErrorKind::FileTooLarge))
        );
    }

    #[test]
    #[cfg(unix)]
    fn saving_and_recovering_settings_keep_the_existing_file_mode() {
        use std::os::unix::fs::PermissionsExt;
        for recovering in [false, true] {
            let directory = dir("save-mode");
            let path = directory.path().join("settings.json");
            fs::write(&path, r#"{"paste":false}"#).unwrap_or_else(|e| panic!("{e}"));
            if recovering {
                fs::copy(&path, backup_path(&path)).unwrap_or_else(|e| panic!("{e}"));
                fs::write(&path, "{").unwrap_or_else(|e| panic!("{e}"));
            }
            fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap_or_else(|e| panic!("{e}"));
            for larger in [TextSize::Larger, TextSize::Smaller] {
                if recovering && load(&path).problem.is_some() {
                    restore_backup(&path).map(|_| ()).map_err(|error| error.to_string())
                } else {
                    update(&path, |s| s.portable.text_size = Some(larger))
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                }
                .unwrap_or_else(|e| panic!("{e}"));
                assert_eq!(
                    fs::metadata(&path)
                        .unwrap_or_else(|e| panic!("{e}"))
                        .permissions()
                        .mode()
                        & 0o777,
                    0o640
                );
                assert_eq!(
                    load(&path).settings.portable.paste,
                    Some(false),
                    "reopening keeps copy only"
                );
            }
        }
    }

    fn restore_backup(path: &Path) -> Result<bool, backup::BackupError> {
        let (_, plan) = crate::settings_backup::prepare(path.to_path_buf(), backup_path(path))?;
        Owner::open(path.to_path_buf()).restore(&plan)
    }

    /// Windows PowerShell 5 and older Notepad start UTF-8 files with a byte
    /// order mark; the settings still read, and a file that doesn't read
    /// sends the person to Settings, not to "The input isn't valid".
    #[test]
    fn settings_saved_with_a_byte_order_mark_still_read() {
        assert!(parse("\u{feff}{\"schema_version\":2}").is_ok());
        let directory = dir("byte-order-mark");
        let path = directory.path().join("settings.json");
        fs::write(&path, "\u{feff}{\"schema_version\":2,\"paste\":false}").unwrap_or_else(|e| panic!("{e}"));
        let loaded = load(&path);
        assert!(loaded.problem.is_none());
        assert!(!loaded.settings.portable.paste());
        let error: ibis_core::contract::EngineError = parse("{").unwrap_err().into();
        assert_eq!(error.reason, Some(ibis_core::contract::ErrorReason::SettingsInvalid));
    }

    #[test]
    #[cfg(unix)]
    fn a_dangling_backup_cannot_alias_a_fresh_temporary_output() {
        let directory = dir("dangling-backup-output");
        let path = directory.path().join("settings.json");
        let temporary = path.with_extension("json.tmp-1");
        fs::write(&path, b"{}").unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(&temporary, backup_path(&path)).unwrap_or_else(|e| panic!("{e}"));
        assert!(update(&path, |s| s.portable.output = Some("keys".into())).is_err());
        assert_eq!(fs::read(&path).unwrap_or_default(), b"{}");
        assert_eq!(
            fs::read_link(backup_path(&path)).unwrap_or_else(|e| panic!("{e}")),
            temporary
        );
        assert!(!temporary.exists());
    }

    #[test]
    fn picker_preferences_round_trip_and_stay_optional() {
        for text in ["{}", r#"{"text_size":null}"#] {
            assert_eq!(parse(text).map(|settings| settings.portable.text_size).ok(), Some(None));
        }
        let saved = serde_json::to_string(&Settings::default()).unwrap_or_default();
        for field in ["output", "density", "text_size", "row_", "paste"] {
            assert!(!saved.contains(field), "{field} is written only once chosen");
        }
        let settings = parse(
            r#"{"schema_version": 2, "output": "chicago-author-date", "density": "small", "text_size": "smaller", "row_year": false, "paste": false, "shortcut":"Control+Command+R", "update_checks":false}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(settings.portable.paste, Some(false));
        assert_eq!(settings.portable.output.as_deref(), Some("chicago-author-date"));
        assert_eq!(settings.portable.density, Some(Density::Small));
        assert_eq!(settings.portable.text_size, Some(TextSize::Smaller));
        assert_eq!(settings.portable.row_year, Some(false));
        let directory = dir("preferences");
        let path = directory.path().join("nested/settings.json");
        update(&path, |s| *s = settings.clone()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(load(&path).settings, settings);
    }

    #[test]
    fn update_checks_stay_unasked_until_the_person_answers() {
        assert_eq!(Settings::default().device.update_checks, None);
        assert_eq!(parse("{}").map(|s| s.device.update_checks).ok(), Some(None));
        let saved = serde_json::to_string(&Settings::default()).unwrap_or_default();
        assert!(!saved.contains("update_checks"));
        assert_eq!(
            parse(r#"{"schema_version": 2, "update_checks": true}"#)
                .map(|s| s.device.update_checks)
                .ok(),
            Some(Some(true))
        );
        assert!(parse(r#"{"schema_version": 2, "update_checks": "yes"}"#).is_err());
    }

    #[test]
    fn a_backup_recovery_saves_and_keeps_each_damaged_file() {
        for backup in [
            "{}",
            r#"{"library":{"bibtex":"refs.bib"},"future_choice":{"kept":[true,null,"参考"]}}"#,
        ] {
            let directory = dir("recover-save");
            let path = directory.path().join("settings.json");
            fs::write(backup_path(&path), backup).unwrap_or_else(|e| panic!("{e}"));
            let occupied = path.with_extension("json.invalid-1");
            fs::write(&occupied, "previous damaged settings").unwrap_or_else(|e| panic!("{e}"));
            let damaged = [
                b"".as_slice(),
                b"{ not json",
                br#"{"density":"tiny"}"#,
                br#"{"library":{"zotero":["user",{"group":-1}]}}"#,
                b"\xff",
            ];
            for (index, bad) in damaged.into_iter().enumerate() {
                fs::write(&path, bad).unwrap_or_else(|e| panic!("{e}"));
                let loaded = load(&path);
                assert!(loaded.from_backup);
                // Explicit Restore repairs the primary even when values match the backup.
                assert!(!restore_backup(&path).unwrap_or_else(|e| panic!("recovery save failed: {e}")));
                let mut repaired = load(&path);
                assert!(repaired.settings.device.ai_access_revision.take().is_some());
                assert!(repaired.problem.is_none());
                assert_eq!(repaired.settings, loaded.settings);
                assert_eq!(fs::read_to_string(backup_path(&path)).unwrap_or_default(), backup);
                assert_eq!(
                    fs::read_to_string(&occupied).unwrap_or_default(),
                    "previous damaged settings"
                );
                for (previous, expected) in damaged.into_iter().take(index + 1).enumerate() {
                    assert_eq!(
                        fs::read(path.with_extension(format!("json.invalid-{}", previous + 2)))
                            .unwrap_or_else(|e| panic!("{e}")),
                        expected
                    );
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn recovery_never_writes_through_a_planted_temporary_link() {
        let directory = dir("temporary-link");
        let path = directory.path().join("settings.json");
        fs::write(&path, "{ damaged").unwrap_or_else(|e| panic!("{e}"));
        fs::write(backup_path(&path), "{}").unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(path.with_extension("json.invalid-1"), path.with_extension("json.tmp"))
            .unwrap_or_else(|e| panic!("{e}"));
        restore_backup(&path).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            fs::read_to_string(path.with_extension("json.invalid-1")).unwrap_or_default(),
            "{ damaged"
        );
        assert!(load(&path).problem.is_none());
    }

    #[test]
    fn updates_keep_edits_made_since_loading_and_refuse_invalid_files_without_a_backup() {
        let directory = dir("update");
        let path = directory.path().join("settings.json");
        update(&path, |s| s.portable.output = Some("typst".into())).unwrap_or_else(|e| panic!("{e}"));
        // The user edits the file while the app runs.
        let edited = r#"{"schema_version": 2, "shortcut": "Alt+Space", "output": "typst"}"#;
        fs::write(&path, edited).unwrap_or_else(|e| panic!("{e}"));
        let after = update(&path, |s| s.portable.output = Some("keys".into())).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(after.portable.shortcut.here(), Some("Alt+Space"));
        assert_eq!(load(&path).settings, after);
        fs::remove_file(backup_path(&path)).unwrap_or_else(|e| panic!("{e}"));
        fs::write(&path, "{ not json").unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(
            update(&path, |s| s.portable.output = Some("pandoc".into())),
            Err(SettingsError::Invalid(_))
        ));
        assert_eq!(fs::read_to_string(&path).unwrap_or_default(), "{ not json");
    }

    #[test]
    fn saves_keep_fields_another_ibis_version_wrote() {
        let directory = dir("unknown");
        let path = directory.path().join("settings.json");
        let newer_build = serde_json::json!({
            "schema_version": 2,
            "output": "apa",
            "window_position": { "display": "synthetic", "x": 10, "y": -20 },
            "later_flag": [true, null, 1.5],
        });
        fs::write(&path, newer_build.to_string()).unwrap_or_else(|e| panic!("{e}"));
        update(&path, |s| s.portable.shortcut.set_here(Some("Alt+Space".into()))).unwrap_or_else(|e| panic!("{e}"));
        let saved: Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap_or_default()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            saved["shortcut"][serde_json::to_value(crate::SYSTEM)
                .unwrap_or_default()
                .as_str()
                .unwrap_or_default()],
            "Alt+Space"
        );
        assert_eq!(saved["output"], "apa");
        assert_eq!(saved["window_position"], newer_build["window_position"]);
        assert_eq!(saved["later_flag"], newer_build["later_flag"]);
    }

    #[test]
    fn a_language_another_build_saved_is_kept_and_changes_nothing() {
        let directory = dir("language");
        let path = directory.path().join("settings.json");
        let other_build =
            serde_json::json!({"schema_version": 2, "output": "apa", "density": "small", "interface_language": "de"});
        fs::write(&path, other_build.to_string()).unwrap_or_else(|e| panic!("{e}"));
        let loaded = load(&path);
        assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
        assert_eq!(loaded.settings.portable.output.as_deref(), Some("apa"));
        assert_eq!(loaded.settings.portable.density, Some(Density::Small));
        update(&path, |s| s.portable.text_size = Some(TextSize::Larger)).unwrap_or_else(|e| panic!("{e}"));
        let written: Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap_or_default()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(written["interface_language"], "de");
        assert_eq!(written["text_size"], "larger");
    }

    #[test]
    fn old_formats_need_explicit_restore_without_migration() {
        for old in [
            r#"{"schema_version": 1, "library": "/synthetic/refs.bib", "output": "typst"}"#,
            r#"{"library": "/synthetic/refs.bib", "output": "typst"}"#,
            r#"{"schema_version": 1, "shortcut": "Alt+Y"}"#,
            r#"{"schema_version": 0, "library": {"bibtex": "/synthetic/refs.bib"}}"#,
        ] {
            let directory = dir("old-format");
            let path = directory.path().join("settings.json");
            fs::write(&path, old).unwrap_or_else(|e| panic!("{e}"));
            let loaded = load(&path);
            assert!(matches!(loaded.problem, Some(SettingsError::Invalid(_))));
            assert_eq!(loaded.settings, Settings::default());
            assert!(!loaded.from_backup);
            assert!(matches!(
                update(&path, |_| panic!("cannot update an old format without a valid backup")),
                Err(SettingsError::Invalid(_))
            ));
            assert_eq!(fs::read_to_string(&path).unwrap_or_default(), old);

            let backup = r#"{"schema_version":2,"shortcut":"Alt+Space"}"#;
            fs::write(backup_path(&path), backup).unwrap_or_else(|e| panic!("{e}"));
            let loaded = load(&path);
            assert!(matches!(loaded.problem, Some(SettingsError::Invalid(_))));
            assert!(loaded.from_backup);
            assert_eq!(loaded.settings.portable.shortcut.here(), Some("Alt+Space"));
            assert_eq!(loaded.settings.portable.output, None);
            assert_eq!(loaded.settings.portable.library, None);
            assert_eq!(fs::read_to_string(&path).unwrap_or_default(), old);

            assert!(update(&path, |_| {}).is_err());
            assert!(!restore_backup(&path).unwrap_or_else(|e| panic!("{e}")));
            let mut repaired = load(&path);
            assert!(repaired.settings.device.ai_access_revision.take().is_some());
            assert_eq!(repaired.settings, loaded.settings);
            assert!(repaired.problem.is_none());
            assert_eq!(fs::read_to_string(backup_path(&path)).unwrap_or_default(), backup);
            assert_eq!(
                fs::read_to_string(path.with_extension("json.invalid-1")).unwrap_or_default(),
                old
            );
        }
    }

    #[test]
    fn zotero_libraries_are_written_as_documented() {
        let cases = [
            (
                LibrarySetting::Zotero(ZoteroLibrary::User.into()),
                serde_json::json!({ "zotero": "user" }),
            ),
            (
                LibrarySetting::Zotero(ZoteroLibrary::Group(42).into()),
                serde_json::json!({ "zotero": { "group": 42 } }),
            ),
            (
                LibrarySetting::Zotero(
                    ZoteroLibraries::new(vec![ZoteroLibrary::User, ZoteroLibrary::Group(42)])
                        .unwrap_or_else(|| panic!("valid")),
                ),
                serde_json::json!({ "zotero": ["user", { "group": 42 }] }),
            ),
            (
                LibrarySetting::Bibtex(PathBuf::from("/synthetic/refs.bib")),
                serde_json::json!({ "bibtex": "/synthetic/refs.bib" }),
            ),
        ];
        for (setting, json) in cases {
            assert_eq!(serde_json::to_value(&setting).unwrap_or_else(|e| panic!("{e}")), json);
            let text = serde_json::json!({ "schema_version": 2, "library": json }).to_string();
            assert_eq!(
                parse(&text).unwrap_or_else(|e| panic!("{e}")).portable.library,
                Some(setting)
            );
        }
        for bad in [
            r#"{"zotero": "everyone"}"#,
            r#"{"zotero": {"group": -1}}"#,
            r#"{"zotero": []}"#,
            r#"{"zotero": ["user", "user"]}"#,
            r#"{"zotero": ["user", "everyone"]}"#,
            r#"{"onedrive": "x"}"#,
            r#""/a/bare/path.bib""#,
        ] {
            let text = format!(r#"{{"schema_version": 2, "library": {bad}}}"#);
            assert!(
                matches!(
                    parse(&text),
                    Err(SettingsError::Invalid(_) | SettingsError::InvalidZoteroLibraryEntry { .. })
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn invalid_zotero_list_members_name_the_position_without_the_value() {
        for bad in [
            serde_json::json!("synthetic-private-value"),
            serde_json::json!({ "group": "synthetic-private-value" }),
            serde_json::json!({ "group": -1 }),
            serde_json::json!({ "group": 1.5 }),
            serde_json::json!({ "group": null }),
            serde_json::json!({ "unknown": "synthetic-private-value" }),
            serde_json::json!({ "group": 42, "unknown": "synthetic-private-value" }),
            serde_json::json!(["synthetic-private-value"]),
            serde_json::json!(null),
            serde_json::json!(false),
            serde_json::json!(42),
        ] {
            for position in 1..=3 {
                let mut libraries = vec![serde_json::json!("user"), serde_json::json!({ "group": 42 })];
                libraries.insert(position - 1, bad.clone());
                let mut settings = serde_json::json!({ "schema_version": 2, "library": { "zotero": libraries } });
                let Err(error) = parse(&settings.to_string()) else {
                    panic!("expected the invalid-member error");
                };
                assert_eq!(
                    error.to_string(),
                    format!(
                        "the settings file is not valid: Zotero library entry {position} must be \"user\" or {{\"group\": <non-negative integer ID>}}"
                    )
                );
                assert!(
                    matches!(error, SettingsError::InvalidZoteroLibraryEntry { position: actual } if actual == position)
                );
                settings["schema_version"] = serde_json::json!(99);
                assert!(matches!(
                    parse(&settings.to_string()),
                    Err(SettingsError::NewerVersion(99))
                ));
            }
        }
    }
}

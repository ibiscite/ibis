//! User settings, stored as versioned JSON.
//!
//! Settings are small and human-editable. Saving is atomic, flushed to disk
//! before the old file is replaced, and keeps the previous file as a backup,
//! so a crash, a power cut or a bad edit never loses the last working
//! settings. Fields this build does not know are kept on save, so builds
//! that add fields within one format do not erase each other's (ADR 0022).
//! Other format versions are refused, without migration (ADR 0016).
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
use ibis_os::atomic_file::{AtomicFile, create_numbered, open_private, sync_directory};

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
}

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
        use std::fmt::Write;
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).ok()?;
        let mut token = String::with_capacity(32);
        for byte in bytes {
            write!(token, "{byte:02x}").ok()?;
        }
        Some(Self { port: 23_124, token })
    }
}

/// What each unset switch means. Choices with several values own theirs as
/// their type's `Default`. These are the only place a default is written: the
/// file names only choices that differ ([`unless_default`]), and the app reads
/// the same values through its generated bindings.
pub struct Defaults {
    pub paste: bool,
    pub online_actions: bool,
    pub menu_bar: bool,
    pub monochrome_menu_bar: bool,
    pub recent_citations: bool,
    pub learn_search: bool,
    pub small_surprises: bool,
    pub show_tips: bool,
    pub show_copy_receipt: bool,
    pub show_copied_text: bool,
    pub give_back_clipboard: bool,
    pub word_fields: bool,
    pub row_authors: bool,
    pub row_year: bool,
    pub row_venue: bool,
    pub row_citekey: bool,
    pub row_doi: bool,
    pub row_tags: bool,
    pub search_library: bool,
    pub double_click_sends: bool,
    pub commands_in_search: bool,
    pub remember_search: bool,
    pub preview_panel: bool,
}

const MACOS_MONOCHROME_MENU_BAR_DEFAULT: bool = true;

pub const DEFAULTS: Defaults = Defaults {
    paste: true,
    online_actions: true,
    menu_bar: true,
    monochrome_menu_bar: cfg!(target_os = "macos") && MACOS_MONOCHROME_MENU_BAR_DEFAULT,
    recent_citations: true,
    learn_search: true,
    small_surprises: true,
    show_tips: true,
    show_copy_receipt: true,
    show_copied_text: true,
    give_back_clipboard: true,
    word_fields: true,
    row_authors: true,
    row_year: true,
    row_venue: true,
    row_citekey: false,
    row_doi: false,
    row_tags: false,
    search_library: true,
    double_click_sends: true,
    commands_in_search: true,
    remember_search: false,
    preview_panel: false,
};

pub const fn paste_default(linux: bool) -> bool {
    DEFAULTS.paste && !linux
}

/// Every shell draws the item-type mark now, so it is on everywhere.
pub const SHOW_ITEM_TYPE_DEFAULT: bool = true;

/// A choice as the file stores it: nothing when it is the default.
pub fn unless_default<T: PartialEq>(value: T, default: T) -> Option<T> {
    (value != default).then_some(value)
}

/// Each saved choice, or its default when unset, read the same way from the
/// file and from its interface view.
macro_rules! resolved {
    ($($owner:ty),*) => {$(
        impl $owner {
            pub fn paste(&self) -> bool { self.paste.unwrap_or(paste_default(cfg!(target_os = "linux"))) }
            pub fn menu_bar(&self) -> bool { self.menu_bar.unwrap_or(DEFAULTS.menu_bar) }
            pub fn monochrome_menu_bar(&self) -> bool {
                self.monochrome_menu_bar.unwrap_or(DEFAULTS.monochrome_menu_bar)
            }
            pub fn recent_citations(&self) -> bool { self.recent_citations.unwrap_or(DEFAULTS.recent_citations) }
            pub fn learn_search(&self) -> bool { self.learn_search.unwrap_or(DEFAULTS.learn_search) }
            pub fn small_surprises(&self) -> bool { self.small_surprises.unwrap_or(DEFAULTS.small_surprises) }
            pub fn show_tips(&self) -> bool { self.show_tips.unwrap_or(DEFAULTS.show_tips) }
            pub fn show_copy_receipt(&self) -> bool { self.show_copy_receipt.unwrap_or(DEFAULTS.show_copy_receipt) }
            pub fn show_copied_text(&self) -> bool { self.show_copied_text.unwrap_or(DEFAULTS.show_copied_text) }
            pub fn row_authors(&self) -> bool { self.row_authors.unwrap_or(DEFAULTS.row_authors) }
            pub fn row_year(&self) -> bool { self.row_year.unwrap_or(DEFAULTS.row_year) }
            pub fn row_venue(&self) -> bool { self.row_venue.unwrap_or(DEFAULTS.row_venue) }
            pub fn row_citekey(&self) -> bool { self.row_citekey.unwrap_or(DEFAULTS.row_citekey) }
            pub fn row_doi(&self) -> bool { self.row_doi.unwrap_or(DEFAULTS.row_doi) }
            pub fn row_tags(&self) -> bool { self.row_tags.unwrap_or(DEFAULTS.row_tags) }
            pub fn search_library(&self) -> bool { self.search_library.unwrap_or(DEFAULTS.search_library) }
            pub fn interface_language(&self) -> InterfaceLanguage { self.interface_language.as_deref().and_then(InterfaceLanguage::from_id).unwrap_or_default() }
            pub fn bibliography_format(&self) -> BibliographyFormat { self.bibliography_format.unwrap_or_default() }
            pub fn double_click_sends(&self) -> bool { self.double_click_sends.unwrap_or(DEFAULTS.double_click_sends) }
            pub fn commands_in_search(&self) -> bool { self.commands_in_search.unwrap_or(DEFAULTS.commands_in_search) }
            pub fn show_item_type(&self) -> bool { self.show_item_type.unwrap_or(SHOW_ITEM_TYPE_DEFAULT) }
            pub fn remember_search(&self) -> bool { self.remember_search.unwrap_or(DEFAULTS.remember_search) }
            pub fn picker_size(&self) -> PickerSize { self.picker_size.unwrap_or_default() }
            pub fn search_icon(&self) -> SearchIcon { self.search_icon.unwrap_or_default() }
            pub fn preview_panel(&self) -> bool { self.preview_panel.unwrap_or(DEFAULTS.preview_panel) }
            pub fn give_back_clipboard(&self) -> bool {
                self.give_back_clipboard.unwrap_or(DEFAULTS.give_back_clipboard)
            }
            pub fn word_fields(&self) -> bool { self.word_fields.unwrap_or(DEFAULTS.word_fields) }
            pub fn density(&self) -> Density { self.density.unwrap_or_default() }
            pub fn text_size(&self) -> TextSize { self.text_size.unwrap_or_default() }
            pub fn appearance(&self) -> Appearance { self.appearance.unwrap_or_default() }
            pub fn accent(&self) -> Accent { self.accent.unwrap_or_default() }
            pub fn picker_placement(&self) -> OpeningPlacement { self.picker_placement.unwrap_or_default() }
        }
    )*};
}
resolved!(Portable, Interface);

/// Picker content size in logical pixels and optional top-left position as
/// fractions of the display's usable width and height. Keys are native stable
/// display IDs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PickerWindow {
    pub width: u32,
    pub height: u32,
    pub custom_size: bool,
    #[serde(default)]
    pub position: Option<(f64, f64)>,
}

/// Quiet, device-local feedback. No reference text or library paths are stored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Delights {
    pub first_run: [i32; 3],
    pub paste_count: u32,
    pub paste_tip: bool,
    pub welcome: bool,
    pub libraries: BTreeMap<String, u8>,
    pub fact_index: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citation_milestone: Option<u32>,
    #[serde(skip_serializing_if = "is_default")]
    pub library_milestone: usize,
    /// The first screen with the person's own library offered its one
    /// practice paste (maintainer, 2026-11-18); it is never offered again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub practice_offered: bool,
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

/// Choices that may travel to another computer in a backup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Portable {
    pub schema_version: u32,
    /// Quiet bird facts and milestones; absent means enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_surprises: Option<bool>,
    /// One "Did you know?" tip a day in the picker; absent means shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_tips: Option<bool>,
    /// A receipt confirms each copy; absent means shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_copy_receipt: Option<bool>,
    /// The copy receipt shows what was copied; absent means shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_copied_text: Option<bool>,
    /// Explicit global shortcut per system; none stays unwritten.
    #[serde(skip_serializing_if = "Shortcuts::is_empty")]
    pub shortcut: Shortcuts,
    /// Custom picker keys per command and system; defaults stay unwritten.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<ibis_core::contract::picker::PickerActionId, Shortcuts>,
    /// Optional provider to refresh. Removing it leaves the Ibis library intact.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library: Option<LibrarySetting>,
    /// The default output: an id from the engine's `outputs` list, written
    /// once chosen. An id this Ibis does not list means the engine's default;
    /// anything but text reads as no choice, so the rest of the file is kept.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "text_or_none")]
    pub output: Option<String>,
    /// Your format in Markdown, LaTeX and Typst apps: a key output's id
    /// (decision 0042). `output` is your format everywhere else.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "text_or_none")]
    pub key_output: Option<String>,
    /// Result row density. `None` means compact.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<Density>,
    /// Default position on the active display. `None` means Centre.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picker_placement: Option<OpeningPlacement>,
    /// Text size in the picker and Settings. `None` means the default size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_size: Option<TextSize>,
    /// Which details a result row shows under its title; absent means shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_authors: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_year: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_venue: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_citekey: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_doi: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_tags: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_library: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interface_language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bibliography_format: Option<BibliographyFormat>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pinned_styles: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub double_click_sends: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commands_in_search: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_item_type: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remember_search: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picker_size: Option<PickerSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_icon: Option<SearchIcon>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citation_locale: Option<String>,
    /// Whether Peek opens alongside the picker when a reference is highlighted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_panel: Option<bool>,
    /// Whether Enter pastes into the app the picker was opened from. `None`
    /// means on; `false` only copies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paste: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub online_actions: Option<bool>,
    /// The online services switched on. A fresh profile uses the basic
    /// lookups. An empty selection disables every service.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub online_services: Option<BTreeSet<ibis_core::contract::settings::OnlineService>>,
    /// The email Unpaywall asks for. It is sent only to Unpaywall, and never
    /// leaves in a backup or in diagnostics.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unpaywall_email: Option<String>,
    /// Whether a Mac paste puts back what was copied before. `None` means off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub give_back_clipboard: Option<bool>,
    /// Whether Enter in Word puts in a citation that updates; absent means on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word_fields: Option<bool>,
    /// The menu bar item; absent means shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu_bar: Option<bool>,
    /// Whether the menu bar or tray icon is drawn in one colour; absent means in colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monochrome_menu_bar: Option<bool>,
    /// Whether the picker remembers what was cited in each app; absent means on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recent_citations: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learn_search: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub appearance: Option<Appearance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<Accent>,
}

/// Choices and capabilities that belong to this computer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Device {
    /// Library titles explicitly made searchable by the operating system on this device.
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub spotlight_libraries: std::collections::BTreeSet<ibis_core::contract::LibraryId>,
    /// Stops requests from assistant connections that use this profile.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pause_ai: bool,
    /// The connected Google Docs sidebar, until the person disconnects it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub google_docs: Option<crate::google_docs::Grant>,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub ai_search_denied: std::collections::BTreeSet<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ai_log_queries: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attachment_text_once: Vec<ibis_core::contract::LibraryId>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub ai_grants: BTreeMap<String, agent_access::AppGrants>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub attachment_text_grants:
        BTreeMap<ibis_core::contract::LibraryId, ibis_core::contract::settings::SettingsGrantAttribution>,
    #[serde(skip_serializing_if = "crate::picker::NoticeMemory::is_empty")]
    pub picker_notices: crate::picker::NoticeMemory,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delights: Option<Delights>,
    /// Explicit writing contexts; bibliography locations stay on this computer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writings: Vec<writings::Writing>,
    /// Normalized system/app identifiers mapped to writing names.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub writing_apps: BTreeMap<String, String>,
    /// The format chosen for each app, the most recently chosen last, at most
    /// [`MAX_APP_OUTPUTS`]. It stays on this computer (decision 0040).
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
    /// The editor endpoint; absent means off (decision 0008).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_endpoint: Option<EditorEndpoint>,
    /// Whether Ibis checks GitHub for updates (ADR 0019). On the Mac `None`
    /// means Sparkle has not asked yet. Windows and Linux follow the row's
    /// default, on: Ibis says when a new version is out and installs nothing
    /// until the person presses Install.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_checks: Option<bool>,
    /// The channel Windows and Linux take updates from; `None` is the
    /// channel this build came from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_channel: Option<ibis_core::contract::settings::UpdateChannel>,
    /// Frames explicitly dragged by the person, indexed by display.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub picker_windows: BTreeMap<String, PickerWindow>,
    /// Libraries whose attachment text AI apps may read through `ibis mcp`,
    /// stored as the complete opaque library ids from `ibis libraries --json`.
    /// A library not listed stays closed to them (decision 0055). It is a
    /// grant, so it stays on this computer, as paste approvals do (decision 0031).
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

impl Settings {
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
pub fn test_profile() -> bool {
    std::env::var_os("IBIS_TEST_PROFILE").is_some_and(|value| value == "1" || value == "shots")
}

/// An isolated settings profile (including a demo) owns a separate store.
/// The installed profile always uses private local app data, even when
/// settings backups travel through a shared folder.
pub(crate) fn library_root(settings: &Path) -> Result<PathBuf, ibis_core::contract::EngineError> {
    if ibis_os::paths::settings_file().as_deref() == Some(settings) {
        return crate::library::store::LocalLibrary::data_root();
    }
    Ok(settings
        .parent()
        .ok_or(ibis_core::contract::ErrorCode::BadInput)?
        .to_owned())
}

/// An unreadable store is not evidence of an empty profile.
pub(crate) fn first_run(file: &Path, settings: &Settings) -> bool {
    settings.portable.library.is_none()
        && library_root(file)
            .and_then(|root| crate::library::store::LocalLibrary::has_records(&root))
            .is_ok_and(|has_records| !has_records)
}

fn online_default() -> bool {
    // Unit tests check the real default; their HTTP client refuses every outside host.
    if cfg!(test) {
        return DEFAULTS.online_actions;
    }
    // Tests start offline; screenshots show the real default.
    DEFAULTS.online_actions && std::env::var_os("IBIS_TEST_PROFILE").is_none_or(|value| value != "1")
}

impl Portable {
    pub fn online_actions(&self) -> bool {
        self.online_actions.unwrap_or_else(online_default)
    }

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
            && self.online_services().contains(&service)
            && (service != OnlineService::Unpaywall || self.unpaywall_email.is_some())
    }

    /// This system's custom picker keys.
    pub fn keys_here(&self) -> BTreeMap<ibis_core::contract::picker::PickerActionId, String> {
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
            remember_search: self.remember_search(),
            citation_locale: self.citation_locale.clone(),
            word_fields: self.word_fields(),
            show_tips: self.show_tips(),
            details: crate::picker::RowDetails {
                authors: self.row_authors(),
                year: self.row_year(),
                venue: self.row_venue(),
                citekey: self.row_citekey(),
                doi: self.row_doi(),
                tags: self.row_tags(),
            },
        }
    }

    /// Every command's effective keys on this system.
    pub fn effective_keys(&self) -> BTreeMap<crate::keys::Target, Vec<crate::keys::Binding>> {
        crate::keys::effective(crate::SYSTEM, self.shortcut.here(), &self.keys_here())
    }
}

impl Default for Portable {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            appearance: None,
            accent: None,
            small_surprises: None,
            show_tips: None,
            show_copy_receipt: None,
            show_copied_text: None,
            shortcut: Shortcuts::default(),
            keys: BTreeMap::new(),
            library: None,
            output: None,
            key_output: None,
            density: None,
            picker_placement: None,
            text_size: None,
            row_authors: None,
            row_year: None,
            row_venue: None,
            row_citekey: None,
            row_doi: None,
            row_tags: None,
            search_library: None,
            interface_language: None,
            bibliography_format: None,
            pinned_styles: Vec::new(),
            double_click_sends: None,
            commands_in_search: None,
            show_item_type: None,
            remember_search: None,
            picker_size: None,
            search_icon: None,
            citation_locale: None,

            preview_panel: None,
            paste: None,
            give_back_clipboard: None,
            word_fields: None,
            menu_bar: None,
            monochrome_menu_bar: None,
            recent_citations: None,
            learn_search: None,
            online_actions: None,
            online_services: None,
            unpaywall_email: None,
        }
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
    /// The code, and for a file that doesn't read, the reason that sends the
    /// person to Settings rather than "The input isn't valid".
    fn from(error: SettingsError) -> Self {
        let code = error.code();
        match error {
            SettingsError::Invalid(_) | SettingsError::InvalidZoteroLibraryEntry { .. } => {
                Self::because(code, ibis_core::contract::ErrorReason::SettingsInvalid)
            }
            SettingsError::Backup(inner) => (*inner).into(),
            _ => code.into(),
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
}

/// Interface preferences can be recovered without granting citation choices.
#[derive(Debug, Clone, Default)]
pub struct Interface {
    pub shortcut: Option<String>,
    pub update_checks: Option<bool>,
    pub output: Option<String>,
    pub key_output: Option<String>,
    pub appearance: Option<Appearance>,
    pub accent: Option<Accent>,
    pub density: Option<Density>,
    pub picker_placement: Option<OpeningPlacement>,
    pub text_size: Option<TextSize>,
    pub row_authors: Option<bool>,
    pub row_year: Option<bool>,
    pub row_venue: Option<bool>,
    pub row_citekey: Option<bool>,
    pub row_doi: Option<bool>,
    pub row_tags: Option<bool>,
    pub search_library: Option<bool>,
    pub interface_language: Option<String>,
    pub bibliography_format: Option<BibliographyFormat>,
    pub double_click_sends: Option<bool>,
    pub commands_in_search: Option<bool>,
    pub show_item_type: Option<bool>,
    pub remember_search: Option<bool>,
    pub picker_size: Option<PickerSize>,
    pub search_icon: Option<SearchIcon>,
    pub preview_panel: Option<bool>,
    pub paste: Option<bool>,
    pub give_back_clipboard: Option<bool>,
    pub word_fields: Option<bool>,
    pub menu_bar: Option<bool>,
    pub monochrome_menu_bar: Option<bool>,
    pub recent_citations: Option<bool>,
    pub learn_search: Option<bool>,
    pub small_surprises: Option<bool>,
    pub show_tips: Option<bool>,
    pub show_copy_receipt: Option<bool>,
    pub show_copied_text: Option<bool>,
    pub delights: Option<Delights>,
    pub picker_windows: BTreeMap<String, PickerWindow>,
}
impl From<&Settings> for Interface {
    fn from(settings: &Settings) -> Self {
        let portable = &settings.portable;
        Self {
            shortcut: portable.shortcut.here().map(str::to_owned),
            update_checks: settings.device.update_checks,
            output: crate::format::documents(settings).id,
            key_output: portable.key_output.clone(),
            appearance: portable.appearance,
            accent: portable.accent,
            density: portable.density,
            picker_placement: portable.picker_placement,
            text_size: portable.text_size,
            row_authors: portable.row_authors,
            row_year: portable.row_year,
            row_venue: portable.row_venue,
            row_citekey: portable.row_citekey,
            row_doi: portable.row_doi,
            row_tags: portable.row_tags,
            search_library: portable.search_library,
            interface_language: portable.interface_language.clone(),
            bibliography_format: portable.bibliography_format,
            double_click_sends: portable.double_click_sends,
            commands_in_search: portable.commands_in_search,
            show_item_type: portable.show_item_type,
            remember_search: portable.remember_search,
            picker_size: portable.picker_size,
            search_icon: portable.search_icon,

            preview_panel: portable.preview_panel,
            paste: portable.paste,
            give_back_clipboard: portable.give_back_clipboard,
            word_fields: portable.word_fields,
            menu_bar: portable.menu_bar,
            monochrome_menu_bar: portable.monochrome_menu_bar,
            recent_citations: portable.recent_citations,
            learn_search: portable.learn_search,
            small_surprises: portable.small_surprises,
            show_tips: portable.show_tips,
            show_copy_receipt: portable.show_copy_receipt,
            show_copied_text: portable.show_copied_text,
            delights: settings.device.delights.clone(),
            picker_windows: settings.device.picker_windows.clone(),
        }
    }
}
impl Loaded {
    /// Only a primary read may supply settings to citation and native effects.
    pub fn cites(&self) -> Result<&Settings, &SettingsError> {
        self.problem.as_ref().map_or(Ok(&self.settings), Err)
    }

    /// Recovery supplies presentation only; it cannot be passed to format selection.
    /// ```compile_fail
    /// let loaded = ibis_engine::settings::load(std::path::Path::new("settings.json"));
    /// ibis_engine::format::choose(&loaded.interface().unwrap(), None);
    /// ```
    pub fn interface(&self) -> Result<Interface, &SettingsError> {
        if self.from_backup {
            Ok((&self.settings).into())
        } else {
            self.cites().map(Interface::from)
        }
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

/// Load the observation already captured by the owner, without rereading a
/// primary that an editor may have changed since its fingerprint was taken.
fn load_bytes(path: &Path, primary: io::Result<Vec<u8>>) -> Loaded {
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
            let replacement = AtomicFile::new(&target, &json)?;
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
        macro_rules! describe_preferences {
            ($($variant:ident $field:ident: $type:ty,)*) => {
                $(
                    describe(stringify!($field), declaration::help_line_id(
                        ibis_core::contract::settings::Preference::$variant
                    ))?;
                )*
            };
        }
        ibis_core::preference_table!(describe_preferences);
        describe("shortcut", declaration::shortcut_help_line_id())?;
        describe("library", declaration::library_help_line_id())?;
        let keys = fields
            .get_mut("keys")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| SettingsError::Invalid("settings schema has no keys property".into()))?;
        let binding_schema = keys.get("additionalProperties").cloned().unwrap_or(Value::Null);
        let descriptions = declaration::picker_key_help_lines()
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

/// One process owns the writer section, including direct saves outside a queue.
/// Only another process can make the stable side-file lock refuse immediately.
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
    let acquired = file.try_lock();
    #[cfg(test)]
    writer_attempted();
    acquired.map_err(|error| match error {
        fs::TryLockError::WouldBlock => SettingsError::Busy,
        fs::TryLockError::Error(error) => SettingsError::Unreadable(error),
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
    let loaded = load(path);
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
    if let Some(problem) = load(path).problem {
        let source = match &problem {
            SettingsError::Backup(error) => error.as_ref(),
            _ => &problem,
        };
        if matches!(source, SettingsError::NewerVersion(_)) {
            return Err(problem);
        }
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
    let replacement = AtomicFile::new(&target, &json)?;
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
    let loaded = load(path);
    if let Some(problem) = loaded.problem {
        return Err(problem.into());
    }
    let current = loaded.settings;
    let mut changed = current.clone();
    let result = change(&mut changed)?;
    if before != snapshot(path) {
        return Err(SettingsError::Changed.into());
    }
    validate_settings(&changed).map_err(E::from)?;
    if changed != current {
        write_settings_checked(path, &changed, false, &before, keep_backup).map_err(E::from)?;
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
    #[test]
    fn attachment_text_outside_library_settings_are_device_only_and_off_by_default() {
        let defaults = super::parse(r#"{"schema_version":2}"#).unwrap();
        assert!(!defaults.device.attachment_text_outside_library);
        let settings = super::parse(r#"{"schema_version":2,"attachment_text_outside_library":true}"#).unwrap();
        assert!(settings.device.attachment_text_outside_library);
        assert_eq!(
            serde_json::to_value(&settings).unwrap()["attachment_text_outside_library"],
            true
        );
        let backup = super::backup::export(&settings, "0.0.0").unwrap();
        assert!(!backup.contains("attachment_text_outside_library"));
    }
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
                settings.portable.menu_bar = Some(false);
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
        assert_eq!(load(&backup_path(&path)).settings.portable.menu_bar, Some(false));
        Ok(())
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
            r#"{"schema_version": 2, "output": "chicago-author-date", "density": "compact", "text_size": "smaller", "row_year": false, "paste": false, "shortcut":"Control+Command+R", "update_checks":false}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(settings.portable.paste, Some(false));
        assert_eq!(settings.portable.output.as_deref(), Some("chicago-author-date"));
        assert_eq!(settings.portable.density, Some(Density::Compact));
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
                let repaired = load(&path);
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
    fn settings_with_an_old_backup_origin_still_load() {
        let directory = dir("backup-origin");
        let path = directory.path().join("settings.json");
        fs::write(
            &path,
            r#"{"schema_version":2,"output":"apa","backup_seen":{"computer":"invented","saved_at":100}}"#,
        )
        .unwrap();
        let loaded = load(&path);
        let saved = loaded.cites().unwrap();
        assert_eq!(saved.portable.output.as_deref(), Some("apa"));
        assert!(saved.device.backup_seen.is_none());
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
            serde_json::json!({"schema_version": 2, "output": "apa", "density": "compact", "interface_language": "de"});
        fs::write(&path, other_build.to_string()).unwrap_or_else(|e| panic!("{e}"));
        let loaded = load(&path);
        assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
        assert_eq!(loaded.settings.portable.output.as_deref(), Some("apa"));
        assert_eq!(loaded.settings.portable.density, Some(Density::Compact));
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
            let repaired = load(&path);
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

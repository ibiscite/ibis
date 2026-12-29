//! Compiled sources. Discovery only suggests choices. Choosing an export
//! grants the same file read as browsing to it, never access to a running app.
use crate::Cancellation;
use ibis_core::contract::{
    Snapshot,
    integration::{SourceControl, SourceInfo},
};
use ibis_sources::adapter::{self, AdapterError, SourceAdapter};
use ibis_sources::{
    FileLoads, LoadedLibrary, SourceError, SourceRevision, SourceSnapshot,
    managers::{self, FoundFile},
};
use std::path::{Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/sources.rs"));

pub(crate) use sources_file::Module as FILE;
pub(crate) use sources_zotero::Module as ZOTERO;
pub(crate) use sources_zotero::{Local, Web, groups, zotero_error};
pub use sources_zotero::{find_zotero, zotero_profile_choices};

pub(crate) struct Context<'a> {
    pub cancel: &'a Cancellation,
    pub loads: Option<&'a FileLoads>,
}

pub(crate) enum Choice<'a> {
    Open(&'a Path),
    Reload(&'a Path, &'a Snapshot),
}

pub(crate) struct Read {
    pub loaded: LoadedLibrary,
    pub observation: SourceSnapshot,
    pub revision: Option<SourceRevision>,
}

pub(crate) type WatchResult = Result<(LoadedLibrary, SourceRevision), SourceError>;

pub(crate) trait Source: Send + Sync {
    fn info(&self) -> SourceInfo;
    fn find(&self, _home: &Path) -> Vec<FoundFile> {
        Vec::new()
    }

    /// Only a separately approved built-in can read a running manager.
    fn live_adapter(&self) -> bool {
        false
    }
}

pub(crate) fn adapter(
    name: &str,
    program: Option<&Path>,
    configured: Option<&Path>,
) -> Result<SourceAdapter, AdapterError> {
    if name == adapter::BOOKMARKS || SOURCES.iter().any(|s| s.live_adapter() && s.info().id == name) {
        return SourceAdapter::built_in(name, program);
    }
    SourceAdapter::at(name, configured.ok_or(AdapterError::NotFound)?.to_owned())
}

pub(crate) fn controls() -> impl Iterator<Item = SourceInfo> {
    SOURCES.iter().map(|source| source.info())
}

// One bounded inspection for the whole inventory. Never open an export here.
pub(crate) fn discover() -> Vec<(SourceInfo, FoundFile)> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let Some(home) = home.filter(|home| home.is_absolute()) else {
        return Vec::new();
    };
    ibis_sources::inspect_io(move || discover_in(&home)).unwrap_or_default()
}

pub(crate) fn discover_in(home: &Path) -> Vec<(SourceInfo, FoundFile)> {
    let mut choices: Vec<(SourceInfo, FoundFile)> = Vec::new();
    for source in SOURCES {
        let info = source.info();
        for file in source.find(home) {
            if let Some(previous) = choices.iter_mut().find(|(_, f)| f.path == file.path) {
                // Explicit recent-library evidence wins over a guessed export name.
                if file.from_preferences {
                    *previous = (info, file);
                }
            } else {
                choices.push((info, file));
            }
        }
    }
    choices
}

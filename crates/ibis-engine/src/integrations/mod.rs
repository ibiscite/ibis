//! Compiled local sources. Discovery only suggests paths. Choosing an export
//! grants the same file read as browsing to it, never access to a running app.
use crate::Cancellation;
use ibis_core::contract::{
    Snapshot,
    integration::{SourceControl, SourceInfo},
};
use ibis_sources::adapter::{self, AdapterError, SourceAdapter};
use ibis_sources::{
    FileLoads, LoadedLibrary, SourceError, SourceRevision, SourceSnapshot, SourceWatch,
    managers::{self, FoundFile},
};
use std::path::{Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/sources.rs"));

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
type ChangeSink = Box<dyn FnMut(WatchResult) -> Option<Snapshot> + Send>;

pub(crate) trait Source: Send + Sync {
    fn info(&self) -> SourceInfo;
    fn find(&self, home: &Path) -> Vec<FoundFile>;

    /// Only a separately approved built-in can read a running manager.
    fn live_adapter(&self) -> bool {
        false
    }

    fn read(&self, cx: Context<'_>, choice: Choice<'_>) -> Result<Read, SourceError> {
        sources_file::read(cx, choice)
    }

    fn watch(
        &self,
        path: &Path,
        observation: Option<SourceSnapshot>,
        model: Snapshot,
        changed: ChangeSink,
    ) -> Result<SourceWatch, SourceError> {
        SourceWatch::with_library(path, observation, model, changed)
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

pub(crate) static FILE: &dyn Source = &sources_file::Module;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovered_files_use_the_same_read_as_a_chosen_file() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        for dir in ["Documents/JabRef", "Downloads", "Mendeley Desktop", "Documents/EndNote"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let exports = [
            ("endnote", "Documents/My EndNote Library.xml"),
            ("endnote", "Documents/EndNote/Maps.XML"),
            ("invented", "Invented.bib"),
            ("jabref", "Documents/JabRef/Invented.BIB"),
            ("mendeley", "Downloads/My Collection.bib"),
            ("mendeley", "Mendeley Desktop/library.bib"),
        ];
        for (id, path) in exports {
            let text = if id == "endnote" {
                include_str!("../../../../fixtures/endnote/invented.xml")
            } else {
                "@book{key, title={Invented}}"
            };
            std::fs::write(root.join(path), text).unwrap();
        }
        for path in [
            "Documents/unrelated.xml",
            "Downloads/unrelated.bib",
            "Documents/EndNote/Maps.enl",
            "Mendeley Desktop/metadata.sqlite",
            "Documents/JabRef/.hidden.bib",
        ] {
            std::fs::write(root.join(path), "").unwrap();
        }
        std::fs::create_dir(root.join("Documents/EndNote.xml")).unwrap();
        let files = discover_in(root);
        assert_eq!(files.len(), exports.len());
        let cancel = Cancellation::default();
        let cx = || Context {
            cancel: &cancel,
            loads: None,
        };
        for ((info, file), (id, path)) in files.into_iter().zip(exports) {
            assert_eq!(info.id, id);
            assert_eq!(file.path, root.join(path));
            assert!(!file.from_preferences);
            let module = SOURCES.iter().find(|source| source.info() == info).unwrap();
            let read = module.read(cx(), Choice::Open(&file.path)).unwrap();
            assert!(!read.loaded.snapshot.objects().is_empty());
            let chosen = FILE.read(cx(), Choice::Open(&file.path)).unwrap();
            assert_eq!(chosen.loaded.library, read.loaded.library);
            assert_eq!(
                chosen.loaded.snapshot.fingerprints(),
                read.loaded.snapshot.fingerprints()
            );
        }
        cancel.cancel();
        assert_eq!(FILE.read(cx(), Choice::Open(root)).err(), Some(SourceError::Cancelled));
    }

    #[test]
    fn the_live_endnote_reader_requires_the_builtin_program() {
        let home = tempfile::tempdir().unwrap();
        let program = home.path().join("ibis.exe");
        let external = home.path().join("external.exe");
        assert_eq!(adapter("endnote", None, Some(&external)), Err(AdapterError::NotFound));
        assert_eq!(
            adapter("endnote", Some(&program), Some(&external)),
            SourceAdapter::built_in(adapter::ENDNOTE, Some(&program))
        );
        assert_eq!(adapter("invented", Some(&program), None), Err(AdapterError::NotFound));
    }
}

//! Who still needs what would go from a `.bib`: the rest of the file, and each
//! document of the project that Ibis knows, read now. What nobody can tell
//! counts as needed.
use super::{Document, Why};
use crate::write::{self, Proposals, change};
use ibis_core::contract::{MAX_TEXT_BYTES, TextKind};
use ibis_core::syntax::manuscript;
use ibis_sources::bibtex_edit::{BibFile, Name, Need};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Documents read for one answer, and how long that may take.
const MAX_DOCUMENTS: usize = 2_000;
const LIMIT: Duration = Duration::from_secs(10);

/// What the project's documents cite.
pub(super) struct Cited {
    documents: Vec<(String, HashSet<String>)>,
    /// Some document couldn't be read whole.
    unread: bool,
}

impl Cited {
    /// By the documents of the `.bib` at `path`: those that an earlier change
    /// names, the texts in its folder, and what they include.
    pub fn around(files: &Proposals, path: &Path) -> Self {
        let mut cited = Self {
            documents: Vec::new(),
            unread: false,
        };
        let mut seen = BTreeSet::new();
        // The include of a LaTeX file is found from the folder of the first one.
        let mut pending: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut add = |path: PathBuf| {
            let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
            pending.push((path, folder));
        };
        let named = change::documents_of(files, path).into_iter();
        let noted = files.logbook().documents_with(&Document::Bib { path: path.into() });
        let cites = |path: &PathBuf| path.extension().is_none_or(|kind| !kind.eq_ignore_ascii_case("bib"));
        let documents = named.chain(noted).filter(cites);
        documents.filter(|path| path.exists()).for_each(&mut add);
        match path.parent().map(std::fs::read_dir) {
            Some(Ok(entries)) => {
                let paths = entries.flatten().map(|entry| entry.path());
                paths.filter(|path| TextKind::of(path).is_some()).for_each(&mut add);
            }
            _ => cited.unread = true,
        }
        let until = Instant::now() + LIMIT;
        let stop = move || Instant::now() > until;
        while let Some((path, root)) = pending.pop() {
            if !seen.insert(path.clone()) {
                continue;
            }
            if seen.len() > MAX_DOCUMENTS || stop() {
                cited.unread = true;
                break;
            }
            let read = TextKind::of(&path).and_then(|kind| {
                let bytes = ibis_sources::document::read(&path, MAX_TEXT_BYTES as u64, Arc::new(stop)).ok()?;
                Some((kind, bytes))
            });
            let Some((kind, bytes)) = read else {
                cited.unread = true;
                continue;
            };
            // A key is plain text in every old encoding too.
            let text = String::from_utf8_lossy(&bytes);
            let scan = manuscript::scan(kind, ibis_sources::document::without_bom(&text), &stop);
            cited.unread |= !scan.complete() || !scan.problems.is_empty() || scan.unresolved_includes;
            for name in scan.unread_files {
                let folder = match kind {
                    TextKind::Typst if name.starts_with('/') => &root,
                    TextKind::Typst => path.parent().unwrap_or(&root),
                    _ => &root,
                };
                let mut include = folder.join(name.trim_start_matches('/'));
                if kind == TextKind::Latex && include.extension().is_none() {
                    include.set_extension("tex");
                }
                pending.push((include, root.clone()));
            }
            let cites = scan.citations.into_iter().flat_map(|cited| cited.cites);
            let keys = cites.map(|cite| cite.key.to_lowercase()).collect();
            cited.documents.push((write::place(&path), keys));
        }
        cited
    }

    fn need(&self, key: &str) -> Option<Need> {
        let key = key.to_lowercase();
        let by = self.documents.iter().find(|(_, keys)| keys.contains(&key));
        by.map(|(place, _)| Need::By(place.clone()))
            .or_else(|| self.unread.then_some(Need::CantTell))
    }
}

/// Why `names` can't go from the list, of which `rest` would stay.
pub(super) fn why(names: &[Name], rest: &BibFile<'_>, cited: &Cited) -> Option<Why> {
    let need = |name: &Name| {
        let document = || match name {
            Name::Key(key) => cited.need(key),
            Name::Macro(_) | Name::None => None,
        };
        rest.needs(name).or_else(document)
    };
    let mut needs: Vec<_> = names.iter().filter_map(need).collect();
    // Who it is says more than that nobody can tell.
    needs.sort_by_key(|need| matches!(need, Need::CantTell));
    needs.into_iter().next().map(|need| match need {
        Need::By(by) => Why::Used(by),
        Need::CantTell => Why::CantTell,
    })
}

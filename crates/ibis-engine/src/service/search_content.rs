//! Publish searchable text and the remaining PDF counts together.
mod cache;

use super::*;
use ibis_core::search::{Passage, SearchContent};
use ibis_sources::{
    pdf::Refusal,
    zotero_source::{LocalZotero, ZoteroReading},
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

// A settings save retires the in-memory result even when the library
// snapshot itself did not change.
static SETTINGS: AtomicU64 = AtomicU64::new(0);
pub(crate) fn pdf_search_changed(clear: bool) {
    SETTINGS.fetch_add(1, Ordering::Release);
    if clear {
        cache::clear();
    }
}

/// Why a group of PDFs was not looked in during a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UnreadReason {
    StillReading,
    OutsideLibrary,
    SwitchedOff,
    TooLarge,
    CouldNotOpen,
}

/// PDFs a search did not look in, with why and how many.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UnreadPdfs {
    pub reason: UnreadReason,
    pub count: usize,
}

/// One short localized line explaining which PDFs were not searched.
pub fn unread_summary(unread: &[UnreadPdfs], language: Language) -> Option<String> {
    if unread.is_empty() {
        return None;
    }
    let mut parts = Vec::with_capacity(unread.len());
    for entry in unread {
        if entry.count == 0 {
            continue;
        }
        let id = match entry.reason {
            UnreadReason::StillReading => "search-unread-still-reading",
            UnreadReason::TooLarge => "search-unread-too-large",
            UnreadReason::CouldNotOpen => "search-unread-could-not-open",
            UnreadReason::OutsideLibrary => "search-unread-outside-library",
            UnreadReason::SwitchedOff => "search-unread-switched-off",
        };
        if let Some(part) = crate::catalogue::count_in(language, id, entry.count) {
            parts.push(part);
        }
    }
    if parts.is_empty() {
        return None;
    }
    crate::catalogue::text_in(language, "search-unread-line", None, &[("reasons", &parts.join(", "))])
}

/// Empty-result line for an unfinished or partial search; never a plain "No matches".
pub fn no_matches_unread(unread: &[UnreadPdfs], language: Language) -> Option<String> {
    let coverage = unread_summary(unread, language)?;
    let id = if unread.iter().any(|entry| entry.reason == UnreadReason::StillReading) {
        "search-no-matches-reading"
    } else {
        "search-no-matches-partial"
    };
    crate::catalogue::text_in(language, id, None, &[("coverage", &coverage)])
}

type Coverage = BTreeMap<ItemRef, (ItemRef, Option<UnreadReason>)>;

fn counts(pdfs: &Coverage, scope: SearchScope<'_>, access: TextAccess<'_>) -> Vec<UnreadPdfs> {
    let mut counts = BTreeMap::new();
    for (parent, reason) in pdfs.values() {
        if scope.libraries.is_some_and(|ids| !ids.contains(&parent.library))
            || scope.items.is_some_and(|items| !items.contains(parent))
        {
            continue;
        }
        let reason = match access {
            TextAccess::Agent(ids) if !ids.contains(&parent.library) => Some(UnreadReason::SwitchedOff),
            _ => *reason,
        };
        if let Some(reason) = reason {
            *counts.entry(reason).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .map(|(reason, count)| UnreadPdfs { reason, count })
        .collect()
}

#[derive(Clone)]
struct Revision {
    settings: u64,
    reader: bool,
    publication: Weak<()>,
    zotero: Option<Weak<ZoteroReading>>,
}

impl Revision {
    fn matches(&self, other: &Self) -> bool {
        self.settings == other.settings
            && self.reader == other.reader
            && self.publication.ptr_eq(&other.publication)
            && match (&self.zotero, &other.zotero) {
                (Some(previous), Some(current)) => previous.ptr_eq(current),
                (None, None) => true,
                _ => false,
            }
    }
}

pub(super) struct Indexing {
    revision: Revision,
    cancel: Cancellation,
    ready: Option<Arc<SearchContent>>,
    /// Nothing more is to be read.
    whole: bool,
    pdfs: Coverage,
    /// Tells a search that came too early that it can run again.
    wake: Option<Wake>,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

impl Engine {
    /// The words of `search` that only the PDF of `item` has, to find them in it.
    pub(crate) fn passage(&self, search: &str, item: &ItemRef) -> Option<Passage> {
        let state = self.state().ok()?;
        let content = self
            .search_content(&state, SearchScope::default(), TextAccess::Local)
            .0?;
        state.index.passage(search, item, &content, &|| false)
    }

    /// What is not read yet of the words inside PDFs: nothing, or whether at least
    /// the marked ones are there. Reading starts here at the latest, and `wake` is
    /// called whenever more is there.
    pub(crate) fn words_unread(&self, wake: Option<Wake>) -> Option<bool> {
        let state = self.state().ok()?;
        self.search_content(&state, SearchScope::default(), TextAccess::Local);
        let mut cache = self.shared.search_content.recover_lock();
        let indexing = cache.as_mut().filter(|indexing| {
            !indexing.whole && indexing.revision.publication.ptr_eq(&Arc::downgrade(&state.accepted))
        })?;
        indexing.wake = wake.or(indexing.wake.take());
        Some(indexing.ready.is_some())
    }

    fn file_search_enabled(&self) -> bool {
        self.pdf.is_some()
            && self.settings_path().is_none_or(|path| {
                crate::settings::load_at_once(path)
                    .cites()
                    .is_ok_and(|s| s.device.search_pdfs.unwrap_or(true))
            })
    }

    pub(super) fn search_content(
        &self,
        state: &Arc<State>,
        scope: SearchScope<'_>,
        access: TextAccess<'_>,
    ) -> (Option<Arc<SearchContent>>, Vec<UnreadPdfs>) {
        let files = state.index.pdfs().next().is_some();
        if !files && state.zotero_search.is_none() {
            return (None, vec![]);
        }
        let revision = Revision {
            settings: SETTINGS.load(Ordering::Acquire),
            reader: self.pdf.is_some(),
            publication: Arc::downgrade(&state.accepted),
            zotero: state.zotero_search.as_ref().map(|(reading, _)| Arc::downgrade(reading)),
        };
        let mut cache = self.shared.search_content.recover_lock();
        let mut wake = None;
        if let Some(previous) = cache.as_mut() {
            if previous.revision.matches(&revision) {
                return (previous.ready.clone(), counts(&previous.pdfs, scope, access));
            }
            previous.cancel.cancel();
            wake = previous.wake.take();
        }
        let enabled = files && self.file_search_enabled();
        let mut pdfs = Coverage::new();
        for a in state.index.pdfs() {
            if let Some(parent) = &a.parent {
                pdfs.insert(
                    a.id.clone(),
                    (
                        parent.clone(),
                        Some(if enabled {
                            UnreadReason::StillReading
                        } else {
                            UnreadReason::SwitchedOff
                        }),
                    ),
                );
            }
        }
        if let Some((z, _)) = &state.zotero_search {
            z.search_pdfs(|id, parent| {
                pdfs.insert(id, (parent, Some(UnreadReason::StillReading)));
            });
        }
        let unread = counts(&pdfs, scope, access);
        if matches!(access, TextAccess::Agent(ids) if ids.is_empty()) {
            return (None, unread);
        }
        let whole = state.zotero_search.is_none() && (!enabled || pdfs.is_empty());
        let cancel = Cancellation::default();
        let pending = Indexing {
            revision: revision.clone(),
            cancel: cancel.clone(),
            ready: None,
            whole,
            pdfs: pdfs.clone(),
            wake,
        };
        *cache = Some(pending);
        if whole {
            return (None, unread);
        }
        let state = state.clone();
        let mut engine = self.clone();
        if !enabled {
            engine.pdf = None;
        }
        if std::thread::Builder::new()
            .name("ibis-search-text".into())
            .spawn(move || {
                let publish = |content, whole, pdfs| {
                    let mut cache = engine.shared.search_content.recover_lock();
                    if let Some(current) = cache.as_mut().filter(|current| current.revision.matches(&revision)) {
                        current.ready = Some(Arc::new(content));
                        current.whole = whole;
                        current.pdfs = pdfs;
                        let wake = current.wake.clone();
                        drop(cache);
                        let _ = engine.shared.notify();
                        if let Some(wake) = wake {
                            wake();
                        }
                    }
                };
                let mut content = SearchContent::default();
                if let Some((zotero, _)) = &state.zotero_search {
                    // These are at hand. The text of every PDF takes a while.
                    zotero.index_marks(&mut content);
                    publish(content.clone(), false, pdfs.clone());
                }
                let content = engine.index_search_content(
                    &state,
                    content,
                    &cancel,
                    revision.settings,
                    &mut pdfs,
                    &|content, pdfs| {
                        publish(content.clone(), false, pdfs.clone());
                    },
                );
                for (_, why) in pdfs.values_mut() {
                    if *why == Some(UnreadReason::StillReading) {
                        *why = Some(if content.has_room() {
                            UnreadReason::CouldNotOpen
                        } else {
                            UnreadReason::TooLarge
                        });
                    }
                }
                publish(content, true, pdfs);
            })
            .is_err()
            && let Some(current) = cache.as_mut()
        {
            current.whole = true;
            for (_, why) in current.pdfs.values_mut() {
                *why = Some(UnreadReason::CouldNotOpen);
            }
            return (None, counts(&current.pdfs, scope, access));
        }
        (None, unread)
    }

    fn index_search_content(
        &self,
        state: &State,
        mut content: SearchContent,
        cancel: &Cancellation,
        settings: u64,
        pdfs: &mut Coverage,
        progress: &dyn Fn(&SearchContent, &Coverage),
    ) -> SearchContent {
        let deadline = Instant::now() + Duration::from_secs(30);
        let stop = {
            let cancel = cancel.clone();
            Arc::new(move || cancel.is_cancelled() || Instant::now() >= deadline)
        };
        if let Some((zotero, port)) = &state.zotero_search {
            zotero.index_search_text(
                LocalZotero::on_port(*port),
                &mut content,
                stop.clone(),
                |id, complete| {
                    if let Some((_, why)) = pdfs.get_mut(&id) {
                        *why = (!complete).then_some(UnreadReason::TooLarge);
                    }
                },
            );
        }
        let Some(reader) = &self.pdf else { return content };
        // Each local read already has a deadline. A slow file should not
        // strand every PDF that follows it.
        let cancel = cancel.clone();
        let stop = Arc::new(move || cancel.is_cancelled() || SETTINGS.load(Ordering::Acquire) != settings);
        let mut last = Instant::now();
        let snapshot = state.index.snapshot();
        let mut parents: BTreeMap<PathBuf, BTreeMap<&ItemRef, &SnapshotObject>> = BTreeMap::new();
        let registry = self.shared.sources.recover_lock();
        for attachment in state.index.pdfs() {
            if stop() {
                return content;
            }
            if let Some(parent) = attachment.parent.as_ref().and_then(|id| snapshot.get(id))
                && let Some(path) = registry.file_path(&attachment.id.library)
            {
                parents.entry(path).or_default().insert(parent.object.id(), parent);
            }
        }
        let folders = registry.file_paths();
        drop(registry);
        if parents.is_empty() {
            return content;
        }
        let cache = cache::open(&folders);
        if stop() || !self.file_search_enabled() {
            return content;
        }
        for (path, parents) in parents {
            if stop() || !content.has_room() {
                break;
            }
            let source: Vec<_> = parents
                .values()
                .map(|row| (row.object.id(), &row.fingerprints.full))
                .collect();
            let Ok(attachments) = ibis_sources::attachment_files(&path, &source, false, &*stop) else {
                continue;
            };
            for ((parent, _), attachments) in parents.into_iter().zip(attachments) {
                for (key, path) in attachments {
                    if stop() || !content.has_room() {
                        return content;
                    }
                    let id = ItemRef {
                        library: parent.library.clone(),
                        key,
                    };
                    let Some((_, why)) = pdfs.get_mut(&id) else { continue };
                    *why = match path {
                        Err(ibis_sources::SourceError::AttachmentOutsideLibrary) => Some(UnreadReason::OutsideLibrary),
                        Ok(Some(path)) => match cache::pages(cache.as_ref(), &id, reader, &path, stop.clone()) {
                            Ok(pages) => {
                                let mut complete = true;
                                for page in pages {
                                    complete &= content.add_attachment(parent.clone(), &page);
                                }
                                (!complete).then_some(UnreadReason::TooLarge)
                            }
                            Err(Refusal::TooLarge) => Some(UnreadReason::TooLarge),
                            Err(_) => Some(UnreadReason::CouldNotOpen),
                        },
                        _ => Some(UnreadReason::CouldNotOpen),
                    };
                    if last.elapsed() >= Duration::from_secs(1) {
                        progress(&content, pdfs);
                        last = Instant::now();
                    }
                }
            }
        }
        content
    }
}

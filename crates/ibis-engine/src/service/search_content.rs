//! Index available attachment bodies off the search thread. The cache belongs
//! to the exact published snapshot and holds no paths or document text on disk.
use super::*;
use ibis_core::search::{Passage, SearchContent};
use ibis_sources::reading::{Body, TextState, text_of};
use ibis_sources::zotero_source::{LocalZotero, ZoteroReading};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone)]
struct Revision {
    index: Weak<SnapshotIndex>,
    zotero: Option<Weak<ZoteroReading>>,
}

impl Revision {
    fn matches(&self, other: &Self) -> bool {
        self.index.ptr_eq(&other.index)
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
    /// Tells a search that came too early that it can run again.
    wake: Option<Wake>,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

impl Engine {
    /// The words of `search` that only the PDF of `item` has, to find them in it.
    pub(crate) fn passage(&self, search: &str, item: &ItemRef) -> Option<Passage> {
        let state = self.state().ok()?;
        let content = self.search_content(&state)?;
        state.index.passage(search, item, &content, &|| false)
    }

    /// Whether the words inside PDFs are still being read, which starts here at
    /// the latest. `wake` is called once they are there.
    pub(crate) fn words_unread(&self, wake: Option<Wake>) -> bool {
        let Ok(state) = self.state() else { return false };
        if self.search_content(&state).is_some() {
            return false;
        }
        let mut cache = self.shared.search_content.recover_lock();
        match cache.as_mut().filter(|indexing| indexing.ready.is_none()) {
            Some(indexing) => {
                indexing.wake = wake.or(indexing.wake.take());
                true
            }
            None => false,
        }
    }

    pub(super) fn search_content(&self, state: &Arc<State>) -> Option<Arc<SearchContent>> {
        let has_source = state.libraries.values().any(|info| {
            info.zotero.is_some() || self.pdf.is_some() && info.capabilities.contains(&SourceCapability::AttachmentText)
        });
        if !has_source {
            return None;
        }
        let revision = Revision {
            index: Arc::downgrade(&state.index),
            zotero: state.zotero_search.as_ref().map(|(reading, _)| Arc::downgrade(reading)),
        };
        let mut cache = self.shared.search_content.recover_lock();
        let mut wake = None;
        if let Some(previous) = cache.as_mut() {
            if previous.revision.matches(&revision) {
                return previous.ready.clone();
            }
            previous.cancel.cancel();
            wake = previous.wake.take();
        }
        let cancel = Cancellation::default();
        let pending = Indexing {
            revision: revision.clone(),
            cancel: cancel.clone(),
            ready: None,
            wake,
        };
        let state = state.clone();
        let engine = self.clone();
        if std::thread::Builder::new()
            .name("ibis-search-text".into())
            .spawn(move || {
                let content = engine.index_search_content(&state, &cancel);
                let mut cache = engine.shared.search_content.recover_lock();
                if let Some(current) = cache.as_mut().filter(|current| current.revision.matches(&revision)) {
                    current.ready = Some(Arc::new(content));
                    let wake = current.wake.take();
                    drop(cache);
                    let _ = engine.shared.notify();
                    if let Some(wake) = wake {
                        wake();
                    }
                }
            })
            .is_ok()
        {
            *cache = Some(pending);
        }
        None
    }

    fn index_search_content(&self, state: &State, cancel: &Cancellation) -> SearchContent {
        let mut content = SearchContent::default();
        let deadline = Instant::now() + Duration::from_secs(30);
        let stop = {
            let cancel = cancel.clone();
            Arc::new(move || cancel.is_cancelled() || Instant::now() >= deadline)
        };
        if let Some((zotero, port)) = &state.zotero_search {
            zotero.index_search_text(LocalZotero::on_port(*port), &mut content, |id| id, stop.clone());
        }
        let Some(reader) = &self.pdf else { return content };
        let snapshot = state.index.snapshot();
        let mut parents: BTreeMap<PathBuf, BTreeMap<&ItemRef, &SnapshotObject>> = BTreeMap::new();
        let registry = self.shared.sources.recover_lock();
        for object in snapshot.objects() {
            if stop() {
                return content;
            }
            if let LibraryObject::Attachment(attachment) = &object.object
                && attachment.media_type.eq_ignore_ascii_case("application/pdf")
                && attachment.availability == Availability::OnDisk
                && let Some(parent) = attachment.parent.as_ref().and_then(|id| snapshot.get(id))
                && let Some(path) = registry.file_path(&attachment.id.library)
            {
                parents.entry(path).or_default().insert(parent.object.id(), parent);
            }
        }
        drop(registry);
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
                for (_, path) in attachments {
                    if stop() || !content.has_room() {
                        return content;
                    }
                    let Ok(Some(path)) = path else { continue };
                    if let TextState::Text(text) = text_of(None, Some((reader, &path)), stop.clone()) {
                        match text.body {
                            Body::Whole(text) => content.add_attachment(parent.clone(), &text),
                            Body::Pages(pages) => {
                                for page in pages {
                                    content.add_attachment(parent.clone(), &page);
                                }
                            }
                        }
                    }
                }
            }
        }
        content
    }
}

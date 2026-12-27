//! Publish searchable text and the remaining PDF counts together.
mod cache;
pub(crate) use cache::observe_library;

use super::*;
use ibis_core::search::{Passage, SearchContent};
use ibis_sources::{
    pdf::Refusal,
    zotero_source::{LocalZotero, SearchRead, ZoteroReading},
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
    CloudOnly,
    Missing,
    SearchLimit,
    TimedOut,
    PartlyRead,
}

fn refusal(reason: Refusal) -> UnreadReason {
    match reason {
        Refusal::TooLarge => UnreadReason::TooLarge,
        Refusal::CloudOnly => UnreadReason::CloudOnly,
        Refusal::Missing => UnreadReason::Missing,
        Refusal::TimedOut => UnreadReason::TimedOut,
        _ => UnreadReason::CouldNotOpen,
    }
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
            UnreadReason::CloudOnly => "search-unread-cloud-only",
            UnreadReason::Missing => "search-unread-missing",
            UnreadReason::SearchLimit => "search-unread-search-limit",
            UnreadReason::TimedOut => "search-unread-timed-out",
            UnreadReason::PartlyRead => "search-unread-partly-read",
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
    // Only the file reader uses the PDF cache. Zotero supplies its own text and highlights.
    file_settings: Option<u64>,
    allowed: Option<BTreeSet<LibraryId>>,
    outside: bool,
    publication: Weak<()>,
    zotero: Option<Weak<ZoteroReading>>,
}

impl Revision {
    fn slot<'a>(&self, shared: &'a Shared) -> &'a Mutex<Option<Indexing>> {
        if self.allowed.is_some() {
            &shared.agent_search_content
        } else {
            &shared.search_content
        }
    }

    fn matches(&self, other: &Self) -> bool {
        self.file_settings == other.file_settings
            && self.allowed == other.allowed
            && self.outside == other.outside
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

    /// Until reading finishes, whether the marks are ready and how many PDFs remain.
    pub(crate) fn words_unread(&self, wake: Option<Wake>) -> Option<(bool, usize)> {
        let state = self.state().ok()?;
        let (content, unread) = self.search_content(&state, SearchScope::default(), TextAccess::Local);
        let mut cache = self.shared.search_content.recover_lock();
        let indexing = cache.as_mut().filter(|indexing| {
            !indexing.whole && indexing.revision.publication.ptr_eq(&Arc::downgrade(&state.accepted))
        })?;
        indexing.wake = wake.or(indexing.wake.take());
        let left = unread.iter().find(|pdfs| pdfs.reason == UnreadReason::StillReading);
        Some((content.is_some(), left.map_or(0, |pdfs| pdfs.count)))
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
        let enabled = files && self.pdf.is_some();
        let revision = Revision {
            file_settings: enabled.then(|| SETTINGS.load(Ordering::Acquire)),
            allowed: match access {
                TextAccess::Local => None,
                TextAccess::Agent(ids) => Some(ids.clone()),
            },
            outside: matches!(access, TextAccess::Agent(_)) && self.outside_library(),
            publication: Arc::downgrade(&state.accepted),
            zotero: state.zotero_search.as_ref().map(|(reading, _)| Arc::downgrade(reading)),
        };
        let mut cache = revision.slot(&self.shared).recover_lock();
        let mut wake = None;
        if let Some(previous) = cache.as_mut() {
            if previous.revision.matches(&revision) {
                return (previous.ready.clone(), counts(&previous.pdfs, scope, access));
            }
            previous.cancel.cancel();
            wake = previous.wake.take();
        }
        let item = |library: &LibraryId, key: &str| ItemRef {
            library: library.clone(),
            key: key.into(),
        };
        if matches!(access, TextAccess::Agent(ids) if ids.is_empty()) {
            *cache = None;
            drop(cache);
            let in_scope = |library: &LibraryId, key: &str| {
                scope.libraries.is_none_or(|ids| ids.contains(library))
                    && scope.items.is_none_or(|items| items.contains(&item(library, key)))
            };
            let mut count = state
                .index
                .pdfs()
                .filter_map(|a| a.parent.as_ref())
                .filter(|parent| in_scope(&parent.library, &parent.key))
                .count();
            if let Some((z, _)) = &state.zotero_search {
                z.visit_pdf_attachments(|library, _, parent| count += usize::from(in_scope(library, parent)));
            }
            let unread = (count > 0).then_some(UnreadPdfs {
                reason: UnreadReason::SwitchedOff,
                count,
            });
            return (None, unread.into_iter().collect());
        }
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
            z.visit_pdf_attachments(|library, key, parent| {
                pdfs.insert(
                    item(library, key),
                    (item(library, parent), Some(UnreadReason::StillReading)),
                );
            });
        }
        let unread = counts(&pdfs, scope, access);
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
        let engine = self.clone();
        if std::thread::Builder::new()
            .name("ibis-search-text".into())
            .spawn(move || {
                let publish = |content, whole, pdfs| {
                    let mut cache = revision.slot(&engine.shared).recover_lock();
                    if let Some(current) = cache.as_mut().filter(|current| current.cancel.same(&cancel)) {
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
                if revision.allowed.is_none()
                    && let Some((zotero, _)) = &state.zotero_search
                {
                    // These are at hand. The text of every PDF takes a while.
                    zotero.index_marks(&mut content);
                    publish(content.clone(), false, pdfs.clone());
                }
                let content =
                    engine.index_search_content(&state, content, &cancel, &revision, &mut pdfs, &|content, pdfs| {
                        publish(content.clone(), false, pdfs.clone());
                    });
                for (_, why) in pdfs.values_mut() {
                    if *why == Some(UnreadReason::StillReading) {
                        *why = Some(if content.has_room() {
                            UnreadReason::CouldNotOpen
                        } else if revision.allowed.is_some() {
                            UnreadReason::SearchLimit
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
        revision: &Revision,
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
                revision.allowed.as_ref(),
                revision.outside,
                |id, read| {
                    if let Some((_, why)) = pdfs.get_mut(&id) {
                        *why = match read {
                            SearchRead::Complete => None,
                            SearchRead::Partial => Some(UnreadReason::PartlyRead),
                            SearchRead::OutsideLibrary => Some(UnreadReason::OutsideLibrary),
                            SearchRead::Refused(reason) => Some(refusal(reason)),
                            SearchRead::Budget => Some(UnreadReason::SearchLimit),
                            SearchRead::CouldNotOpen => Some(UnreadReason::CouldNotOpen),
                        };
                    }
                },
            );
        }
        let (Some(reader), Some(settings)) = (&self.pdf, revision.file_settings) else {
            return content;
        };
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
            if revision
                .allowed
                .as_ref()
                .is_some_and(|ids| !ids.contains(&attachment.id.library))
            {
                continue;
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
        let listed = revision.allowed.as_ref().map(|ids| {
            Self::listed_files(state, None)
                .filter(|(file, _)| ids.contains(&file.id.library) && file.availability != Availability::Online)
                .map(|(file, _)| &file.id)
                .collect::<BTreeSet<_>>()
        });
        if stop() {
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
            let Ok(attachments) = ibis_sources::attachment_files(&path, &source, revision.outside, &*stop) else {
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
                    if listed.as_ref().is_some_and(|files| !files.contains(&id)) {
                        continue;
                    }
                    *why = match path {
                        Err(ibis_sources::SourceError::AttachmentOutsideLibrary) => Some(UnreadReason::OutsideLibrary),
                        Ok(Some(path)) => match cache::pages(cache.as_ref(), &id, reader, &path, stop.clone()) {
                            Ok(pages) => {
                                let mut complete = true;
                                for page in pages {
                                    complete &= content.add_attachment(parent.clone(), &page);
                                }
                                (!complete).then_some(if listed.is_some() {
                                    UnreadReason::SearchLimit
                                } else {
                                    UnreadReason::TooLarge
                                })
                            }
                            Err(reason) if listed.is_some() => Some(refusal(reason)),
                            Err(Refusal::TooLarge) => Some(UnreadReason::TooLarge),
                            Err(_) => Some(UnreadReason::CouldNotOpen),
                        },
                        Ok(None) | Err(ibis_sources::SourceError::Missing) if listed.is_some() => {
                            Some(UnreadReason::Missing)
                        }
                        Err(ibis_sources::SourceError::OnlineOnly) if listed.is_some() => Some(UnreadReason::CloudOnly),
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    fn one(reason: UnreadReason) -> UnreadPdfs {
        UnreadPdfs { reason, count: 1 }
    }

    fn check_linked_pdf(engine: Engine, home: &Path, personal_hits: usize) {
        let settings = home.join("settings.json");
        let engine = engine.with_online_settings(settings.clone());
        let cancel = Cancellation::default();
        let request = serde_json::from_value(json!({"query":"brass lantern"})).unwrap();
        let granted = BTreeSet::from([engine.libraries().unwrap().libraries[0].id.clone()]);

        // Warm the person's index, including the live child inventory.
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let reply = engine.search(&request, &cancel).unwrap();
            if reply.hits.len() == personal_hits && !reply.unread.iter().any(|u| u.reason == UnreadReason::StillReading)
            {
                break;
            }
            assert!(Instant::now() < deadline, "personal search did not finish");
            std::thread::sleep(Duration::from_millis(10));
        }
        for outside in [false, true, false] {
            fs::write(
                &settings,
                json!({"schema_version":2, "attachment_text_outside_library":outside}).to_string(),
            )
            .unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let reply = engine.search_for_agent(&request, &granted, &cancel).unwrap();
                if !outside {
                    assert!(reply.hits.is_empty(), "a previous index exposed an outside PDF");
                }
                if !reply.unread.iter().any(|u| u.reason == UnreadReason::StillReading) {
                    assert_eq!(reply.hits.len(), usize::from(outside));
                    let mut expected = Vec::new();
                    if !outside {
                        expected.push(one(UnreadReason::OutsideLibrary));
                    }
                    if personal_hits == 0 {
                        // The second bibliography PDF is past the reader's listing limit.
                        expected.push(one(UnreadReason::CouldNotOpen));
                    }
                    assert_eq!(reply.unread, expected);
                    break;
                }
                assert!(Instant::now() < deadline, "agent indexing did not finish");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert_eq!(engine.search(&request, &cancel).unwrap().hits.len(), personal_hits);
    }

    fn open_live(server: &sources::zotero_fixture::Server) -> Engine {
        let engine = Engine::with_zotero_port(server.port).unwrap();
        let cancel = Cancellation::default();
        engine
            .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
            .unwrap();
        engine
    }

    fn agent_search(engine: &Engine, count: usize) -> SearchResult {
        let cancel = Cancellation::default();
        let granted = BTreeSet::from([engine.libraries().unwrap().libraries[0].id.clone()]);
        let request = serde_json::from_value(json!({"query":"brass lantern","limit": count})).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let denied = engine.search_for_agent(&request, &BTreeSet::new(), &cancel).unwrap();
            if !denied.unread.is_empty() {
                assert_eq!(
                    denied.unread,
                    [UnreadPdfs {
                        reason: UnreadReason::SwitchedOff,
                        count
                    }]
                );
                break;
            }
            assert!(Instant::now() < deadline, "attachment inventory did not arrive");
            std::thread::sleep(Duration::from_millis(10));
        }
        loop {
            let result = engine.search_for_agent(&request, &granted, &cancel).unwrap();
            if !result
                .unread
                .iter()
                .any(|entry| entry.reason == UnreadReason::StillReading)
            {
                return result;
            }
            assert!(Instant::now() < deadline, "agent index did not finish");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn live_agent_search_reuses_the_inventory_for_three_hundred_pdfs() {
        let home = crate::test_support::scratch().unwrap();
        let server = sources::zotero_fixture::Server::with_pdfs(300);
        server.attachment.lock().unwrap()["data"]["filename"] = json!("book.pdf");
        // Only the first file is downloaded. The rest use the same storage root.
        let folder = home.path().join("storage/PDF00000");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("book.pdf"), b"%PDF-1.7\n").unwrap();
        let path = home.path().join("storage/PDFA0001/book.pdf");
        *server.attachment_file_url.lock().unwrap() = Some(url::Url::from_file_path(path).unwrap().into());
        let result = agent_search(&open_live(&server), 300);
        assert!(result.unread.is_empty());
        assert_eq!(result.hits.len(), 300);
        let requests = server.requests.lock().unwrap();
        let calls = |part: &str| requests.iter().filter(|line| line.contains(part)).count();
        assert_eq!(calls("/items?itemType=attachment&"), 1);
        assert_eq!(calls("/children?"), 0);
        assert_eq!(calls("/file/view/url"), 1);
        assert_eq!(calls("/fulltext "), 300);
    }

    #[test]
    fn live_agent_search_reports_partial_pages() {
        let server = sources::zotero_fixture::Server::new();
        server.fulltext.lock().unwrap()["totalPages"] = json!(100);
        let result = agent_search(&open_live(&server), 1);
        assert_eq!(result.hits.len(), 1);
        assert_eq!(result.unread, [one(UnreadReason::PartlyRead)]);
    }

    #[test]
    fn live_agent_search_reports_omitted_text_and_missing_files() {
        let server = sources::zotero_fixture::Server::new();
        server.fulltext.lock().unwrap()["content"] = json!(format!("brass lantern {}", " ".repeat(2 * 1024 * 1024)));
        let result = agent_search(&open_live(&server), 1);
        assert_eq!(result.hits.len(), 1);
        assert_eq!(result.unread, [one(UnreadReason::SearchLimit)]);

        let server = sources::zotero_fixture::Server::new();
        server.attachment.lock().unwrap()["data"]["filename"] = json!("missing.pdf");
        server.fulltext.lock().unwrap()["content"] = json!("");
        let result = agent_search(&open_live(&server), 1);
        assert!(result.hits.is_empty());
        assert_eq!(result.unread, [one(UnreadReason::Missing)]);
    }

    #[test]
    fn live_zotero_agent_search_respects_linked_pdf_permission() {
        let home = crate::test_support::scratch().unwrap();
        let linked = home.path().join("outside.pdf");
        fs::write(&linked, b"%PDF-1.7\n").unwrap();
        let server = sources::zotero_fixture::Server::new();
        {
            let mut file = server.attachment.lock().unwrap();
            file["data"]["linkMode"] = json!("linked_file");
            file["data"]["path"] = json!(linked);
        }
        check_linked_pdf(open_live(&server), home.path(), 1);
    }

    fn open_closed(home: &Path, mode: i64, location: Option<&str>) -> Engine {
        let engine = sources::tests::invented_profiles(home, 0)().unwrap();
        let data = home.join("library");
        let db = rusqlite::Connection::open(data.join("zotero.sqlite")).unwrap();
        db.execute(
            "INSERT INTO itemAttachments VALUES(14,10,?1,'application/pdf',?2,NULL)",
            rusqlite::params![mode, location],
        )
        .unwrap();
        db.execute_batch("INSERT INTO fulltextItems VALUES(14,1,1,13,13,1,1);")
            .unwrap();
        drop(db);
        let folder = data.join("storage/FILE0001");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(".zotero-ft-cache"), "Brass lantern").unwrap();
        let open = json!({"action":"open-zotero","profile":"Invented library"});
        engine
            .dispatch(Method::Libraries, &open, &Cancellation::default())
            .unwrap();
        engine
    }

    #[test]
    fn changing_a_file_library_keeps_zoteros_indexed_text_available() {
        let home = crate::test_support::scratch().unwrap();
        let engine = open_closed(home.path(), 0, Some("storage:missing.pdf"));
        assert_eq!(agent_search(&engine, 1).hits.len(), 1);

        pdf_search_changed(false);
        let granted = BTreeSet::from([engine.libraries().unwrap().libraries[0].id.clone()]);
        let request = serde_json::from_value(json!({"query":"brass lantern"})).unwrap();
        let result = engine
            .search_for_agent(&request, &granted, &Cancellation::default())
            .unwrap();
        assert_eq!(result.hits.len(), 1);
        assert!(result.unread.is_empty());
    }

    #[test]
    fn closed_zotero_agent_search_respects_linked_pdf_permission() {
        let home = crate::test_support::scratch().unwrap();
        let linked = home.path().join("outside.pdf");
        fs::write(&linked, b"%PDF-1.7\n").unwrap();
        check_linked_pdf(
            open_closed(home.path(), 2, Some(linked.to_str().unwrap())),
            home.path(),
            1,
        );
    }

    #[test]
    fn indexed_zotero_text_alone_cannot_authorize_a_page_image() {
        let home = crate::test_support::scratch().unwrap();
        let root = home.path();
        let engine = open_closed(root, 0, Some("storage:paper.pdf")).with_pdf_reader(
            ibis_sources::pdf::PdfReader::new(root.join("missing-extractor"))
                .with_index(root.join("index"), Some(root.join("unused-helper"))),
        );
        let cancel = Cancellation::default();
        let item = ItemSelector::Id(ItemRef {
            library: engine.libraries().unwrap().libraries[0].id.clone(),
            key: "SYNTH001".into(),
        });
        let outline = OutlineRequest { item };
        let selected = || engine.outline(&outline, &cancel).unwrap().value.attachments.remove(0);
        let attachment = selected();
        assert_eq!(attachment.text, TextAvailability::Available);
        // A later download requires a fresh id even when the extractor
        // cannot start and the indexed text stays the same.
        let bytes = ibis_sources::pdf::invented::invented_pdf(&["Brass lantern"], None);
        fs::write(root.join("library/storage/FILE0001/paper.pdf"), &bytes).unwrap();
        let request = PageImageRequest {
            attachment: attachment.id,
            pdf_page: 1,
            width: None,
        };
        let failure = engine.page_image(&request, &cancel).err().unwrap();
        assert_eq!(failure.code, ErrorCode::NotFound);
        let current = selected();
        assert_ne!(current.id, request.attachment);
        assert_eq!(current.text, TextAvailability::Available);
        let sent = engine
            .attachment_file(&current.id, bytes.len() as u64, &cancel)
            .unwrap();
        assert_eq!(sent.value.bytes, bytes.len() as u64);
    }

    #[test]
    fn reader_and_agent_agree_on_indexed_text_with_and_without_a_download() {
        use ibis_sources::{reading::TextState, zotero_source::ZoteroError};
        for live in [true, false] {
            let imported = (0, "imported_file");
            let linked = (2, "linked_file");
            for ((mode, link_mode), location, expected) in [
                (imported, Some("storage:missing.pdf"), None),
                ((1, "imported_url"), None, None),
                (linked, None, Some(UnreadReason::Missing)),
                (linked, Some("attachments:missing.pdf"), Some(UnreadReason::Missing)),
                #[cfg(unix)]
                (imported, Some("storage:escape.pdf"), Some(UnreadReason::OutsideLibrary)),
            ] {
                let home = crate::test_support::scratch().unwrap();
                let key = if live { "PDFA0001" } else { "FILE0001" };
                let folder = home.path().join("library/storage").join(key);
                fs::create_dir_all(&folder).unwrap();
                #[cfg(unix)]
                if location == Some("storage:escape.pdf") {
                    let target = home.path().join("outside.pdf");
                    fs::write(&target, b"%PDF-1.7\n").unwrap();
                    std::os::unix::fs::symlink(target, folder.join("escape.pdf")).unwrap();
                }
                let server = live.then(sources::zotero_fixture::Server::new);
                let engine = if let Some(server) = &server {
                    {
                        let mut file = server.attachment.lock().unwrap();
                        let data = &mut file["data"];
                        data["linkMode"] = json!(link_mode);
                        if let Some(name) = location.and_then(|path| path.strip_prefix("storage:")) {
                            data["filename"] = json!(name);
                            // Zotero answers 404 for a file it hasn't downloaded.
                            if name == "escape.pdf" {
                                *server.attachment_file_url.lock().unwrap() =
                                    Some(url::Url::from_file_path(folder.join(name)).unwrap().into());
                            }
                        } else if let Some(path) = location {
                            data["path"] = json!(path);
                        }
                    }
                    open_live(server)
                } else {
                    let missing = folder.join("missing.pdf");
                    let path = if mode == 2 && location.is_some() {
                        missing.to_str()
                    } else {
                        location
                    };
                    open_closed(home.path(), mode, path)
                };
                let case = format!("live={live} mode={mode} location={location:?}");
                let result = agent_search(&engine, 1);
                assert_eq!(result.hits.len(), usize::from(expected.is_none()), "{case}");
                assert_eq!(
                    result.unread,
                    expected.map(one).into_iter().collect::<Vec<_>>(),
                    "{case}"
                );

                let (reader, port) = engine.zotero_reading().unwrap();
                let mut transport = LocalZotero::on_port(port);
                let parent = ItemRef {
                    library: engine.libraries().unwrap().libraries[0].id.clone(),
                    key: if live { "SYNTH234" } else { "SYNTH001" }.into(),
                };
                let files = reader.attachments(&mut transport, &parent).unwrap();
                let file = files.iter().find(|a| a.key == key).unwrap();
                let read = reader.text(&mut transport, &parent, file, None, false, Arc::new(|| false));
                let unread = match read {
                    Ok((TextState::Text(_), None)) => None,
                    Ok((TextState::Refused(Refusal::Missing), None)) => Some(UnreadReason::Missing),
                    Err(ZoteroError::AttachmentOutsideLibrary) => Some(UnreadReason::OutsideLibrary),
                    other => panic!("unexpected reader result for {case}: {other:?}"),
                };
                assert_eq!(unread, expected, "{case}");
                if let Some(server) = server
                    && expected.is_some()
                {
                    let calls = server.requests.lock().unwrap();
                    assert!(!calls.iter().any(|line| line.contains("/fulltext")), "{case}");
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn bib_agent_search_respects_linked_pdf_permission_and_listing_limit() {
        use std::os::unix::fs::PermissionsExt;

        let home = crate::test_support::scratch().unwrap();
        let folder = home.path().join("library");
        fs::create_dir(&folder).unwrap();
        let linked = home.path().join("outside.pdf");
        fs::write(&linked, b"%PDF-1.7\n").unwrap();
        let bib = folder.join("books.bib");
        // Attachment 99 sorts past the reader's limit even in snapshot key order.
        let padding = "notes.txt;".repeat(99);
        let path = linked.display();
        fs::write(&bib, format!(
            "@book{{atlas,title={{Atlas}},file={{{path}}}}}\n@book{{maps,title={{Maps}},file={{{padding}{path}}}}}\n"
        )).unwrap();
        let program = home.path().join("invented-ibis");
        fs::write(
            &program,
            "#!/bin/sh\ncat >/dev/null\nprintf '{\"read\":{\"pages\":1,\"labels\":null,\"text\":[\"Brass lantern\"]}}'\n",
        ).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
        engine.open_file_id(&bib, &Cancellation::default()).unwrap();
        check_linked_pdf(engine, home.path(), 0);
    }
}

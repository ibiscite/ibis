//! Several new references added together, where the library keeps them.
use super::*;
use ibis_core::contract::SnapshotObject;
use std::collections::HashSet;
use std::io::Write as _;
use std::sync::Arc;

/// Zotero takes one reference at a time, and the journal that undoes them keeps
/// the last 200. Zotero's own import is made for whole libraries.
pub(crate) const MAX_ZOTERO: usize = 100;

/// One new reference as it will be written.
pub(crate) struct NewWork {
    pub fields: Map<String, Value>,
    /// The key it states. It gets another where this one is taken.
    pub key: Option<String>,
    /// The person wants it beside a work it looks like.
    pub apart: bool,
    /// Zotero gets the first, a library file all of them.
    pub pdfs: Vec<Pdf>,
}

pub(crate) struct Batch {
    pub added: usize,
    /// Identities returned by the destination.
    pub items: Vec<ItemRef>,
    /// What its Undo asks for.
    pub undo: Option<Fingerprint>,
    /// Why the rest was not added.
    pub stopped: Option<WriteError>,
    /// PDFs that did not follow their reference.
    pub without_pdf: usize,
}

impl Engine {
    /// Add one reference as the person typed it, under the key they chose.
    pub(crate) fn add_new(
        &self,
        settings: &Path,
        destination: Destination,
        fields: Map<String, Value>,
        key: Option<String>,
        cancel: &Cancellation,
    ) -> Result<Batch, WriteError> {
        let library = destination.library().clone();
        let snapshot = self.snapshot().map_err(|_| WriteProblem::NotOpen)?;
        let mut records = snapshot.objects().iter().filter_map(|row| row.object.as_record());
        if let Some(key) = &key
            && records.any(|record| record.id.library == library && record.answers_to(key))
        {
            return Err(WriteProblem::KeyTaken.into());
        }
        let mut proposal = Proposal::by_person(destination, fields);
        proposal.preferred_key = key;
        let AddOutcome::Added { proposal, record, .. } = self.add(settings, proposal, Review::None, None, cancel)?
        else {
            return Err(WriteProblem::AlreadyInLibrary.into());
        };
        let item = match &proposal.receipt {
            Some(Receipt::Zotero { key, .. }) => Some(ItemRef {
                library,
                key: key.clone(),
            }),
            _ => record.map(|record| record.id),
        };
        Ok(Batch {
            added: 1,
            items: item.into_iter().collect(),
            undo: self.undo_of(settings, &proposal),
            stopped: None,
            without_pdf: 0,
        })
    }

    /// Add what `choose` picks after it has seen the references that are there
    /// now. A library file gets them in one change, which nothing can come
    /// between; Zotero one by one, and what it took before a failure stays.
    pub(crate) fn add_works(
        &self,
        settings: &Path,
        destination: &Destination,
        choose: impl FnOnce(&[Arc<SnapshotObject>]) -> Result<Vec<NewWork>, WriteError>,
        cancel: &Cancellation,
    ) -> Result<Batch, WriteError> {
        match destination {
            Destination::Bibtex { file, .. } => self.add_to_file(settings, file, choose, cancel),
            Destination::Zotero { library, .. } => {
                let snapshot = self.snapshot().map_err(|_| WriteProblem::NotOpen)?;
                let rows = snapshot.objects().iter();
                let there: Vec<_> = rows
                    .filter(|row| row.object.id().library == *library)
                    .cloned()
                    .collect();
                self.add_to_zotero(settings, destination, &there, choose(&there)?, cancel)
            }
        }
    }

    fn add_to_file(
        &self,
        settings: &Path,
        file: &Target,
        choose: impl FnOnce(&[Arc<SnapshotObject>]) -> Result<Vec<NewWork>, WriteError>,
        cancel: &Cancellation,
    ) -> Result<Batch, WriteError> {
        let store = Proposals::beside(settings);
        let before = bib::read(&file.path)?;
        let current = bib::load(file, &before)?;
        let bibliography = bib::to_add(&current, &before)?;
        let objects = current.snapshot.objects();
        let works = choose(objects)?;
        if works.is_empty() {
            return Err(WriteProblem::AlreadyInLibrary.into());
        }
        for work in works.iter().filter(|work| !work.apart) {
            if let Some(line) = Identity::new(&work.fields).unread_in(&bibliography, &current) {
                return Err(WriteError::on_line(WriteProblem::SameUnread, line));
            }
        }
        let keys = keys(&works, KeyStyle::infer(objects), |key| !bibliography.key_unused(key));
        let mut entries = Vec::with_capacity(works.len());
        for (work, key) in works.iter().zip(&keys) {
            cancelled(cancel)?;
            entries.push(bib::entry(&bibliography, key, &work.fields)?);
        }
        let named: Vec<_> = keys.iter().map(String::as_str).collect();
        let after = bib::appended(&bibliography, &entries.join("\n\n"), &named)?;
        let mut pdfs = saved::Copies::new(&file.path, &before, &bibliography)?;
        for (work, key) in works.into_iter().zip(&keys) {
            for pdf in work.pdfs {
                cancelled(cancel)?;
                pdfs.add(key, &work.fields, pdf)?;
            }
        }
        let after = pdfs.attached(after)?;
        let store = store.lock()?;
        let token = if pdfs.first().is_none() {
            bib::save(&store, file, &before, &after, cancel, || Ok(()))?
        } else {
            let plan = change::Plan {
                step: if keys.len() == 1 {
                    change::Step::Add
                } else {
                    change::Step::Import
                },
                ..pdfs.plan(file, &before, &after)?
            };
            change::write(&store, plan, |_| Ok(()), || Ok(()), cancel)?
        };
        drop(store);
        let _ = self.reload_libraries(Some(&file.library), &Cancellation::default());
        let items = self
            .snapshot()
            .ok()
            .and_then(|snapshot| {
                keys.iter()
                    .map(|key| {
                        snapshot
                            .unique_key_owner(key)
                            .filter(|id| id.library == file.library)
                            .cloned()
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .unwrap_or_default();
        Ok(Batch {
            added: keys.len(),
            items,
            undo: Some(token),
            stopped: None,
            without_pdf: 0,
        })
    }

    fn add_to_zotero(
        &self,
        settings: &Path,
        destination: &Destination,
        there: &[Arc<SnapshotObject>],
        works: Vec<NewWork>,
        cancel: &Cancellation,
    ) -> Result<Batch, WriteError> {
        if works.len() > MAX_ZOTERO {
            return Err(WriteProblem::TooMany.into());
        }
        let used: HashSet<String> = there
            .iter()
            .filter_map(|row| row.object.as_record())
            .flat_map(Record::lookup_keys)
            .map(str::to_lowercase)
            .collect();
        let mut given = HashSet::new();
        let mut batch = Batch {
            added: 0,
            items: vec![],
            undo: None,
            stopped: None,
            without_pdf: 0,
        };
        let mut ids = vec![];
        for work in works {
            // Zotero gives a key of its own to a reference that brings none.
            let key = work.key.filter(|key| {
                let key = key.to_lowercase();
                !used.contains(&key) && given.insert(key)
            });
            let mut proposal = Proposal::by_person(destination.clone(), work.fields);
            proposal.preferred_key = key;
            let identity = Identity::new(&proposal.fields);
            let mut pdfs = work.pdfs.into_iter();
            let pdf = pdfs.next();
            match self.add_unread(settings, proposal, work.apart, Review::None, pdf, cancel) {
                Ok(AddOutcome::Added {
                    proposal,
                    attachment_saved,
                    ..
                }) => {
                    batch.added += 1;
                    batch.without_pdf += pdfs.len() + usize::from(attachment_saved == Some(false));
                    if let Some(Receipt::Zotero { key, .. }) = &proposal.receipt {
                        batch.items.push(ItemRef {
                            library: destination.library().clone(),
                            key: key.clone(),
                        });
                    }
                    ids.push(proposal.id.clone());
                }
                // Someone added it to Zotero since the review.
                Ok(AddOutcome::Existing(_)) => {}
                // Or an earlier try brought it. An app's request that waits stops this.
                Err(error)
                    if error.kind() == WriteProblem::AlreadyInLibrary
                        && !work.apart
                        && self.holds_by_now(destination.library(), &identity) => {}
                Ok(AddOutcome::Preview(_)) => {
                    batch.stopped = Some(WriteProblem::Invalid.into());
                    break;
                }
                Err(error) => {
                    batch.stopped = Some(error);
                    break;
                }
            }
        }
        if ids.is_empty() {
            return Err(batch.stopped.unwrap_or_else(|| WriteProblem::AlreadyInLibrary.into()));
        }
        // One Undo for all of them, instead of one each.
        let store = Proposals::beside(settings);
        batch.undo = store.lock().ok().and_then(|store| {
            let each: Vec<_> = ids.iter().filter_map(|id| change::of_zotero(&store, id)).collect();
            change::keep_zotero(&store, destination.library(), ids, &each).ok()
        });
        let _ = self.reload_libraries(Some(destination.library()), &Cancellation::default());
        Ok(batch)
    }

    /// Whether the library has the work once it is read again.
    fn holds_by_now(&self, library: &LibraryId, identity: &Identity) -> bool {
        let _ = self.reload_libraries(Some(library), &Cancellation::default());
        self.snapshot().is_ok_and(|snapshot| {
            let rows = snapshot
                .objects()
                .iter()
                .filter(|row| row.object.id().library == *library);
            super::existing(rows, identity, &Cancellation::default()).is_ok_and(|found| found.is_some())
        })
    }

    /// What the Undo of one addition asks for.
    fn undo_of(&self, settings: &Path, proposal: &Proposal) -> Option<Fingerprint> {
        let of_zotero = || change::of_zotero(&Proposals::beside(settings), &proposal.id);
        proposal.change().cloned().or_else(of_zotero)
    }

    /// Take the change `offer` names back, and return the PDFs it leaves. What
    /// someone changed since stays. The next try is for what only something
    /// passing held up.
    pub(crate) fn undo_change(
        &self,
        settings: &Path,
        offer: &change::Offer,
        cancel: &Cancellation,
    ) -> Result<change::Undone, WriteError> {
        let store = Proposals::beside(settings);
        let result = if offer.stuck {
            change::let_go(&store, &offer.file).map(|_| change::Undone::default())
        } else if let change::Step::Zotero { library, ids } = &offer.step {
            self.undo_zotero(settings, &store, &offer.change, (library, ids), cancel)
        } else {
            store.lock().and_then(|store| {
                let undone = change::undo_locked(&store, &offer.file, &offer.change, cancel);
                match &undone {
                    Ok(undone) if undone.can_pass() => {}
                    Ok(undone) if undone.refused() => change::refused(&store, &offer.change),
                    Ok(_) => {
                        for added in store.list().unwrap_or_default() {
                            if added.change() == Some(&offer.change) {
                                let _ = store.decide(&added.id, Status::Undone);
                            }
                        }
                    }
                    Err(error) if error.kind().can_pass() => {}
                    Err(_) => change::refused(&store, &offer.change),
                }
                undone
            })
        };
        let _ = self.reload_libraries(None, &Cancellation::default());
        result
    }

    /// Undo by its name alone, as the windows do.
    #[cfg(test)]
    pub(crate) fn undo_named(
        &self,
        settings: &Path,
        named: Option<&Fingerprint>,
        cancel: &Cancellation,
    ) -> Result<change::Undone, WriteError> {
        let offer = named.and_then(|named| change::offer(&Proposals::beside(settings), named));
        self.undo_change(settings, &offer.ok_or(WriteProblem::Changed)?, cancel)
    }

    fn undo_zotero(
        &self,
        settings: &Path,
        store: &Proposals,
        named: &Fingerprint,
        (library, ids): (&LibraryId, &[String]),
        cancel: &Cancellation,
    ) -> Result<change::Undone, WriteError> {
        let mut left = vec![];
        let mut why = None;
        for id in ids.iter().rev() {
            let gone = cancelled(cancel).map_err(WriteError::from).and_then(|()| {
                let store = store.lock()?;
                self.take_out(settings, &store, id, cancel)
            });
            if let Err(error) = gone {
                if error.kind().can_pass() {
                    left.push(id.clone());
                }
                why.get_or_insert(error);
            }
        }
        left.reverse();
        let store = store.lock()?;
        if left.is_empty() {
            change::forget(&store, named);
        } else if left != ids {
            change::keep_zotero(&store, library, left, std::slice::from_ref(named))?;
        }
        why.map_or(Ok(change::Undone::default()), Err)
    }
}

/// The key of each: its own where that is free, the first to state it first,
/// and else one in the file's style that none of them states.
fn keys(works: &[NewWork], style: KeyStyle, taken: impl Fn(&str) -> bool) -> Vec<String> {
    let mut used = HashSet::new();
    let stated: Vec<Option<&String>> = works
        .iter()
        .map(|work| {
            let own = work.key.as_ref();
            own.filter(|key| usable_citation_key(key) && !taken(key) && used.insert(key.to_lowercase()))
        })
        .collect();
    works
        .iter()
        .zip(stated)
        .map(|(work, stated)| {
            stated.cloned().unwrap_or_else(|| {
                let fields = CitableFields::new(work.fields.clone());
                let key = style.key(&fields, |key| taken(key) || used.contains(&key.to_lowercase()));
                used.insert(key.to_lowercase());
                key
            })
        })
        .collect()
}

/// `bytes` in a new file in `directory`, to be put in place later.
pub(super) fn staged(directory: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile, WriteError> {
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|_| WriteProblem::NotWritten)?;
    file.write_all(bytes).map_err(|_| WriteProblem::NotWritten)?;
    file.as_file().sync_all().map_err(|_| WriteProblem::NotWritten)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    thread_local! {
        /// The key of the item that never came.
        static LOST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }

    /// Items by key: the title, the version, and whether it is in the bin.
    type Items = Arc<Mutex<Vec<(String, String, u64, bool)>>>;

    /// A Zotero that keeps what it is sent and refuses the title `refused`.
    /// Its first answer about a title with “Lost” or “Late” breaks off; the
    /// late one was kept all the same.
    fn zotero(refused: &'static str) -> (Items, Destination) {
        let items = Items::default();
        let kept = items.clone();
        let mut version = 3;
        let mut broke = HashSet::new();
        let route = zotero::tests::serve(move |line, sent| {
            let mut items = kept.lock().unwrap();
            let key = line.split("/items/").nth(1).map(|key| key[..8].to_owned());
            let at = key.and_then(|key| items.iter().position(|item| item.0 == key));
            if line.contains("itemTypeCreatorTypes") {
                return (200, version, json!([{"creatorType":"author"}]));
            }
            if line.contains("itemTypeFields") {
                return (200, version, json!([{"field":"title"}]));
            }
            if line.starts_with("POST") && line.ends_with("/collections") {
                version += 1;
                return (200, version, json!({"successful":{"0":{"key":"ABCD2345"}}}));
            }
            if line.starts_with("POST") {
                let title = sent[0]["title"].as_str().unwrap();
                if title == refused {
                    return (412, version, Value::Null);
                }
                let key = sent[0]["key"].as_str().unwrap();
                assert!(items.iter().all(|item| item.0 != key), "a key is one item");
                let breaks = (title.contains("Lost") || title.contains("Late")) && broke.insert(title.to_owned());
                if breaks && title.contains("Lost") {
                    LOST.set(key.to_owned());
                    return (500, version, Value::Null);
                }
                version += 1;
                items.push((key.to_owned(), title.to_owned(), version, false));
                if breaks {
                    return (500, version, Value::Null);
                }
                return (200, version, json!({"successful":{"0":{"key":key}}}));
            }
            let Some(item) = at.map(|at| &mut items[at]) else {
                return if line.contains("/items/") {
                    (404, version, Value::Null)
                } else if line.contains("format=versions") {
                    (200, version, json!({}))
                } else {
                    (200, version, json!([]))
                };
            };
            if line.contains("/children") {
                return (200, version, json!([]));
            }
            if line.starts_with("PATCH") {
                version += 1;
                item.3 = true;
                return (204, version, Value::Null);
            }
            (
                200,
                version,
                json!({"key":item.0,"version":item.2,"data":{"deleted":item.3}}),
            )
        });
        let destination = Destination::Zotero {
            library: LibraryId::new("invented").unwrap(),
            zotero: ibis_core::zotero::Library::User,
            route,
            name: "Zotero".into(),
        };
        (items, destination)
    }

    fn works(titles: &[&str]) -> Vec<NewWork> {
        let fields = |title: &&str| json!({"type":"book","title":title,"author":[{"family":"Vale"}]});
        titles
            .iter()
            .map(|title| NewWork {
                fields: fields(title).as_object().unwrap().clone(),
                key: None,
                apart: false,
                pdfs: vec![],
            })
            .collect()
    }

    fn there(items: &Items) -> Vec<String> {
        let items = items.lock().unwrap();
        items.iter().filter(|item| !item.3).map(|item| item.1.clone()).collect()
    }

    #[test]
    fn zotero_keeps_what_it_took_before_a_refusal_and_undo_takes_back_only_that() {
        let dir = crate::test_support::scratch().unwrap();
        let settings = dir.path().join("settings.json");
        let (items, destination) = zotero("Invented Bridge");
        let engine = Engine::new().unwrap();
        let cancel = Cancellation::default();
        let titles = ["Invented Atlas", "Invented Lake", "Invented Bridge", "Invented Moor"];
        let batch = engine
            .add_works(&settings, &destination, |_| Ok(works(&titles)), &cancel)
            .unwrap();
        assert_eq!(batch.added, 2);
        assert!(batch.stopped.is_some());
        assert_eq!(there(&items), ["Invented Atlas", "Invented Lake"]);

        // Someone corrects the first in Zotero: Undo leaves it for good.
        items.lock().unwrap()[0].2 += 40;
        engine.undo_named(&settings, batch.undo.as_ref(), &cancel).unwrap_err();
        assert_eq!(there(&items), ["Invented Atlas"]);
        assert!(change::offer(&Proposals::beside(&settings), &batch.undo.unwrap()).is_none());
    }

    #[test]
    fn an_addition_that_broke_off_is_tried_again_under_its_key_and_never_made_twice() {
        let dir = crate::test_support::scratch().unwrap();
        let settings = dir.path().join("settings.json");
        let (items, destination) = zotero("");
        let engine = Engine::new().unwrap();
        let cancel = Cancellation::default();
        let add = |title: &str, apart| {
            let mut works = works(&[title]);
            works[0].apart = apart;
            engine
                .add_works(&settings, &destination, |_| Ok(works), &cancel)
                .map_err(|error| error.kind())
        };
        for apart in [false, true] {
            let title = format!("Invented Lost {apart}");
            assert_eq!(add(&title, apart).err(), Some(WriteProblem::ZoteroWrite));
            assert!(!there(&items).contains(&title));
            let batch = add(&title, apart).unwrap();
            assert_eq!(items.lock().unwrap().last().unwrap().0, LOST.take());
            engine.undo_named(&settings, batch.undo.as_ref(), &cancel).unwrap();
            assert!(!there(&items).contains(&title));
        }

        // An app's request is not taken for what the person tried to add.
        assert_eq!(add("Invented Lost words", false).err(), Some(WriteProblem::ZoteroWrite));
        let store = Proposals::beside(&settings);
        let tried = store.list().unwrap().pop().unwrap();
        let mut asked = Proposal::by_person(destination.clone(), works(&["Invented Lost words"]).remove(0).fields);
        asked.source = Some(crate::write::Source {
            app: "codex".into(),
            name: "Codex".into(),
        });
        let refused = engine.submit_add(&settings, asked, &cancel).unwrap_err();
        assert_eq!(refused.kind(), WriteProblem::AlreadyInLibrary);
        assert_eq!(store.get(&tried.id).unwrap(), tried);

        // One that came all the same is there: Ibis says so and adds nothing,
        // whether or not someone changed it since.
        for (title, changed) in [("Invented Late too", 0), ("Invented Late", 40)] {
            assert_eq!(add(title, false).err(), Some(WriteProblem::ZoteroWrite));
            items.lock().unwrap().last_mut().unwrap().2 += changed;
            for _ in 0..2 {
                assert_eq!(add(title, false).err(), Some(WriteProblem::AlreadyInLibrary));
            }
        }
        assert_eq!(there(&items), ["Invented Late too", "Invented Late"]);
        items.lock().unwrap().retain(|item| item.1 == "Invented Late");

        // So does the next try for a separate copy, once.
        assert_eq!(add("Invented Late copy", true).err(), Some(WriteProblem::ZoteroWrite));
        assert_eq!(
            add("Invented Late copy", true).err(),
            Some(WriteProblem::AlreadyInLibrary)
        );
        items.lock().unwrap().retain(|item| item.1 == "Invented Late");
        // Someone who wants another copy gets it, and so does one who threw it away.
        add("Invented Late", true).unwrap();
        assert_eq!(there(&items).len(), 2);
        items.lock().unwrap().iter_mut().for_each(|item| item.3 = true);
        add("Invented Late", false).unwrap();
        assert_eq!(there(&items), ["Invented Late"]);
    }

    #[test]
    fn an_apps_request_that_broke_off_waits_again_and_keeps_its_key() {
        use ibis_core::contract::system_actions::AiAdditionDecision::Add;
        let dir = crate::test_support::scratch().unwrap();
        let settings = dir.path().join("settings.json");
        let (items, destination) = zotero("");
        let engine = Engine::new().unwrap();
        let cancel = Cancellation::default();
        let store = Proposals::beside(&settings);
        drop(store.lock().unwrap());
        for (title, waits) in [("Invented Lost", true), ("Invented Late", false)] {
            let mut asked = Proposal::by_person(destination.clone(), works(&[title]).remove(0).fields);
            asked.source = Some(crate::write::Source {
                app: "codex".into(),
                name: "Codex".into(),
            });
            let id = store.create(asked, vec![]).unwrap().id;
            let add = || engine.review_ai_addition(&settings, Add { id: id.clone() }, &cancel);
            assert_eq!(add().unwrap_err().kind(), WriteProblem::ZoteroWrite);
            store
                .recover(store.list().unwrap(), &settings, &engine.zotero_root())
                .unwrap();
            let status = if waits { Status::Pending } else { Status::Applied };
            assert_eq!(store.get(&id).unwrap().status, status);
            assert_eq!(add().is_ok(), waits);
            assert_eq!(store.get(&id).unwrap().status, Status::Applied);
            assert_eq!(items.lock().unwrap().iter().filter(|item| item.1 == title).count(), 1);
            if waits {
                assert_eq!(items.lock().unwrap().last().unwrap().0, LOST.take());
            }
        }
    }

    #[test]
    fn a_whole_library_is_never_sent_to_zotero_one_by_one() {
        let dir = crate::test_support::scratch().unwrap();
        let settings = dir.path().join("settings.json");
        let (items, destination) = zotero("");
        let titles: Vec<String> = (0..=MAX_ZOTERO).map(|i| format!("Invented volume {i}")).collect();
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        let refused = Engine::new().unwrap().add_works(
            &settings,
            &destination,
            |_| Ok(works(&titles)),
            &Cancellation::default(),
        );
        assert!(refused.is_err());
        assert_eq!(there(&items), [""; 0]);
    }
}

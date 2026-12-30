use super::*;
use crate::service::verification::ConfirmedWork;
use ibis_core::contract::{ItemRef, Record, Snapshot};
use std::collections::BTreeMap;

/// Which work a person saw at each address, so that a job can tell when a key moved to another entry.
#[derive(Clone, Default)]
pub(crate) struct Shown(Arc<Mutex<Rows>>);

#[derive(Default)]
struct Rows {
    source: Option<settings::LibrarySetting>,
    by_item: BTreeMap<ItemRef, (u64, ConfirmedWork)>,
    order: BTreeMap<u64, ItemRef>,
    next: u64,
}

impl Shown {
    pub(crate) fn library(&self, source: Option<&settings::LibrarySetting>) {
        let mut rows = self.0.recover_lock();
        if rows.source.as_ref() != source {
            *rows = Rows {
                source: source.cloned(),
                ..Rows::default()
            };
        }
    }

    pub(crate) fn remember(&self, item: &ItemRef, work: ConfirmedWork) {
        let mut rows = self.0.recover_lock();
        rows.next += 1;
        let number = rows.next;
        if let Some((old, _)) = rows.by_item.insert(item.clone(), (number, work)) {
            rows.order.remove(&old);
        }
        rows.order.insert(number, item.clone());
        if rows.order.len() > ibis_core::syntax::MAX_DOCUMENT_ITEMS
            && let Some((_, oldest)) = rows.order.pop_first()
        {
            rows.by_item.remove(&oldest);
        }
    }

    fn work(&self, item: &ItemRef, source: Option<&settings::LibrarySetting>) -> Option<ConfirmedWork> {
        let rows = self.0.recover_lock();
        let (_, work) = rows.by_item.get(item).filter(|_| rows.source.as_ref() == source)?;
        Some(work.clone())
    }

    pub(super) fn record(&self, record: &Record) {
        self.remember(&record.id, ConfirmedWork::read(record));
    }
}

#[derive(Clone)]
pub(super) struct Checked {
    pub pack: Option<Arc<crate::service::PackedDocument>>,
    pub path: String,
    pub fingerprint: Fingerprint,
    /// How many citations the library lacks.
    pub unresolved: usize,
    /// What the document cites, as the check read it. A list read later never replaces this.
    pub works: Vec<(ItemRef, ConfirmedWork)>,
}

impl Checked {
    pub fn items(&self) -> Vec<ItemRef> {
        self.works.iter().map(|(item, _)| item.clone()).collect()
    }

    /// Whether all of `items` are works this document cites.
    pub fn has(&self, items: &[ItemRef]) -> bool {
        !items.is_empty()
            && items
                .iter()
                .all(|item| self.works.iter().any(|(cited, _)| cited == item))
    }
}

impl Work {
    /// The scanner fingerprints the original file, including any byte-order mark.
    fn same_document(&self, path: &Path, fingerprint: &Fingerprint) -> bool {
        let cancel = self.cancel.clone();
        ibis_sources::document::read(
            path,
            ibis_sources::document::MAX_OFFICE_BYTES,
            Arc::new(move || cancel.is_cancelled()),
        )
        .is_ok_and(|bytes| Fingerprint::of_bytes(&bytes) == *fingerprint)
    }

    pub(super) fn recheck_pack(
        &self,
        doc: &crate::service::PackedDocument,
        library_file: Option<String>,
    ) -> Result<(), String> {
        let changed = || self.words.get("home-document-changed");
        self.standing(doc.path.to_str().ok_or_else(changed)?)
            .map_err(|_| changed())?;
        if !self.same_document(&doc.path, &doc.fingerprint) {
            return Err(changed());
        }
        let own = self.named_bibliography(&doc.path)?;
        if own.is_none() {
            let loaded = settings::load(&self.settings);
            let defaults = settings::Settings::default();
            let saved = loaded.cites().unwrap_or(&defaults);
            let source = library_source(library_file, saved).map_err(|_| changed())?;
            self.engine
                .open_chosen(source.as_ref(), saved.device.zotero_profile.as_deref(), &self.cancel)
                .map_err(|_| changed())?;
        }
        if !doc
            .matches(own.as_ref().unwrap_or(&self.engine), &self.cancel)
            .map_err(|_| changed())?
        {
            return Err(changed());
        }
        Ok(())
    }

    /// Stop before anything leaves when a reference is no longer the work the person saw, or the
    /// document no longer the one that was checked. A corrected title or year is still the same work.
    pub(super) fn verify(
        &mut self,
        work: &mut HomeWork,
        source: Option<&settings::LibrarySetting>,
    ) -> Result<(), String> {
        use HomeWork::*;
        let changed = || self.words.get("home-document-changed");
        let opens = matches!(work, OpenReference { .. });
        let from_picker = matches!(
            work,
            PrepareShare {
                source: HomePackSource::Draft { .. },
                ..
            }
        );
        let shares = matches!(work, PrepareShare { .. });
        let (items, path): (&mut [ItemRef], _) = match work {
            CopyCitation { items, .. }
            | Ability { items, .. }
            | ReviewBibliography { items, .. }
            | ExportReferences { items, .. }
            | PrepareShare {
                source: HomePackSource::Selection { items } | HomePackSource::Draft { items },
                ..
            } => (items, None),
            OpenReference { item } => (std::slice::from_mut(item), None),
            // Nothing was shown that could be out of date.
            PrepareShare {
                source: HomePackSource::Document { path },
                ..
            } if self.checked.as_ref().is_none_or(|doc| doc.path != *path) => return Ok(()),
            PrepareShare {
                source: HomePackSource::CheckedDocument { path } | HomePackSource::Document { path },
                ..
            }
            | ExportDocument { path, .. }
            | FinishDocument { path, .. } => (&mut [], Some(path.as_str())),
            _ => return Ok(()),
        };
        let mut cited = vec![];
        // The library the check read: a manuscript's own bibliography, or else the open one.
        let mut own = None;
        let path_checked = path.is_some();
        if let Some(path) = path {
            let doc = self
                .checked
                .as_ref()
                .filter(|doc| doc.path == path)
                .ok_or_else(changed)?;
            self.standing(&doc.path)?;
            if !self.same_document(Path::new(&doc.path), &doc.fingerprint) {
                return Err(changed());
            }
            cited.clone_from(&doc.works);
            own = self.named_bibliography(Path::new(&doc.path))?;
        }
        // What a report lists comes from the bibliography its document names, which need not be open.
        let report = self.checked.as_ref().filter(|doc| doc.has(items));
        if let Some(doc) = report
            && let Some(theirs) = self.named_bibliography(Path::new(&doc.path))?
        {
            self.engine = theirs;
        }
        let engine = own.as_ref().unwrap_or(&self.engine);
        let snapshot = engine.snapshot().map_err(|e| self.words.error(e))?;
        for id in items {
            let seen = |doc: &Checked| Some(doc.works.iter().find(|(item, _)| item == id)?.1.clone());
            let known = if let Some(doc) = report {
                seen(doc)
            } else if from_picker {
                self.picked.work(id, source).or_else(|| self.shown.work(id, source))
            } else {
                self.shown.work(id, source).or_else(|| self.picked.work(id, source))
            };
            // Opening sends nothing away, and Zotero never gives an item's address to another.
            if known.is_none() && (opens || ibis_core::zotero::is_item_key(&id.key)) {
                continue;
            }
            *id = self.locate(&snapshot, id, known.as_ref())?;
        }
        for (id, work) in &cited {
            self.locate(&snapshot, id, Some(work))?;
        }
        // What is shown and handed over are the very entries that were compared.
        if shares && path_checked {
            self.compared = true;
            if let Some(own) = own {
                self.engine = own;
            }
        }
        Ok(())
    }

    pub(super) fn locate(
        &self,
        snapshot: &Snapshot,
        id: &ItemRef,
        known: Option<&ConfirmedWork>,
    ) -> Result<ItemRef, String> {
        snapshot
            .get(id)
            .and_then(|row| row.object.as_record())
            .filter(|record| known.is_some_and(|work| work.still(record)))
            .map(|record| record.id.clone())
            .ok_or_else(|| {
                let title = known
                    .map(|work| work.title.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&id.key);
                self.words.with("home-reference-changed", &[("title", title)])
            })
    }
}

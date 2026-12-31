//! Add one reference or import several, with one duplicate rule and one choice of keys.
use super::*;
use ibis_core::contract::SnapshotObject;
use ibis_core::same_paper::Description;
use std::collections::HashSet;
use std::sync::Arc;

/// Zotero takes one reference at a time, and the journal that undoes them keeps
/// the last 200. Zotero's own import is made for whole libraries.
pub(crate) const MAX_ZOTERO: usize = 100;

/// The change that made a library file only so that a reference could go into it.
pub(crate) const MADE_FOR: &str = "create-library-to-add";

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

/// Whether anything has this name, a link to nothing included.
fn there(path: &Path) -> bool {
    !path
        .symlink_metadata()
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

impl Engine {
    /// The one add path for every front end: the picker, `add-lookup`, an AI
    /// app, a verified citation and an AI project append. One duplicate rule
    /// ([`Identity`]), one key rule (the target library's own key style),
    /// one entry writer ([`bib::entry`]), one journal and one undo
    /// ([`Engine::remove_addition`]). With [`Review::Confirm`] nothing is
    /// written until the preview's `confirm` comes back.
    pub(crate) fn add(
        &self,
        settings_path: &Path,
        proposal: ReferenceRequest,
        review: Review,
        pdf: Option<Pdf>,
        cancel: &Cancellation,
    ) -> Result<AddOutcome, WriteError> {
        let library = proposal.target.library().clone();
        let outcome = self.add_unread(settings_path, proposal, false, review, pdf, cancel)?;
        if matches!(&outcome, AddOutcome::Added { proposal, .. } if proposal.receipt.is_some()) {
            let _ = self.reload_libraries(Some(&library), &Cancellation::default());
        }
        Ok(outcome)
    }

    /// [`Engine::add`], for a caller that reads the library again itself.
    /// `apart` adds what looks like a work that is there: the person said so.
    fn add_unread(
        &self,
        settings_path: &Path,
        proposal: ReferenceRequest,
        apart: bool,
        review: Review,
        pdf: Option<Pdf>,
        cancel: &Cancellation,
    ) -> Result<AddOutcome, WriteError> {
        let store = Proposals::beside(settings_path).lock_for(&proposal.target)?;
        permit_commit(settings_path, &proposal, |_| Ok(()))?;
        let entries = store.list()?;
        let unsure = entries.iter().filter(|other| other.broke_off());
        let unsure: BTreeSet<String> = unsure.map(|other| other.id.clone()).collect();
        let working = store.recover(entries, settings_path, &self.zotero_root())?;
        let identity = Identity::new(&proposal.fields);
        let same = |other: &&ReferenceRequest| {
            other.edit.is_none()
                && other.target.same_library(&proposal.target)
                && identity.matches(&Identity::new(&other.fields))
        };
        // It came after all, which only this check found out. So this is the
        // next try, which a separate copy gets no second time either.
        let mut settled = working.iter().filter(|other| unsure.contains(&other.id));
        if settled.any(|other| matches!(other.status, ReviewState::Kept | ReviewState::Applied) && same(&other)) {
            return Err(WriteProblem::AlreadyInLibrary.into());
        }
        // Only a person's own try goes on from theirs: an AI app's request
        // is never taken for something the person added, nor the reverse.
        let tried = working.iter().find(|other| {
            other.status == ReviewState::Writing
                && other.broke_off()
                && other.source.is_none()
                && proposal.source.is_none()
                && same(other)
        });
        let tried = tried.cloned();
        let mut waiting = working
            .iter()
            .filter(|other| matches!(other.status, ReviewState::Pending | ReviewState::Writing));
        if let Some(same) = waiting.find(same).filter(|_| !apart && tried.is_none()) {
            if same.status == ReviewState::Pending
                && proposal.source.is_some()
                && same.source == proposal.source
                && same.fields.get("wikidata") == proposal.fields.get("wikidata")
            {
                return Ok(AddOutcome::Added {
                    proposal: Box::new(same.clone()),
                    record: None,
                    attachment_saved: None,
                });
            }
            return Err(WriteProblem::AlreadyInLibrary.into());
        }
        let identity = (!apart).then_some(&identity);
        let create = matches!(review, Review::Confirm { create: true, .. });
        let planned = store.asking_zotero(|| self.plan_add(settings_path, &proposal, identity, pdf, create, cancel))?;
        let plan = match planned {
            Planned::Existing(record) => return Ok(AddOutcome::Existing(record)),
            Planned::New(plan) => *plan,
        };
        if !apart {
            // The library here may not show yet what Ibis just added, or what
            // came only after the person said no to it.
            let decided = |other: &&ReferenceRequest| {
                matches!(
                    other.status,
                    ReviewState::Kept | ReviewState::Applied | ReviewState::Rejected
                )
            };
            for other in working.iter().filter(decided).filter(same) {
                store.asking_zotero(|| plan.refuse_again(other.receipt.as_ref()))?;
            }
        }
        if let Review::Confirm { shown, also, .. } = &review {
            let mut preview = plan.preview(&proposal.target);
            if let Some(also) = also {
                let both = format!("{}\n{also}", preview.changes.confirm.as_str());
                preview.changes.confirm = Fingerprint::of_bytes(both.as_bytes());
            }
            if shown.as_ref() != Some(&preview.changes.confirm) {
                return Ok(AddOutcome::Preview(Box::new(preview)));
            }
        }
        if !apart
            && proposal.source.is_none()
            && let Some(record) = store.asking_zotero(|| self.on_zotero_org(&plan, &proposal))?
        {
            return Ok(AddOutcome::Existing(record));
        }
        let receipt = match store.asking_zotero(|| plan.untaken(tried.as_ref().and_then(|tried| tried.receipt.clone())))
        {
            Err(error) if apart && error.kind == WriteProblem::AlreadyInLibrary => None,
            receipt => receipt?,
        };
        let record = plan.record(&proposal.target);
        if create
            && let Destination::Bibtex { file, .. } = &proposal.target
            && !there(&file.resolved)
        {
            bib::create(&store, &file.resolved, "", (MADE_FOR, "home-local-save"), || {
                Ok(cancelled(cancel)?)
            })?;
        }
        let mut proposal = proposal;
        if proposal.source.is_some() {
            proposal.question = Some(plan.preview(&proposal.target).contents);
            if let Plan::Bibtex { key, .. } = &plan {
                proposal.preferred_key = Some(key.clone());
            }
        }
        let mut proposal = match tried.filter(|_| receipt.is_some()) {
            Some(tried) => ReferenceRequest {
                id: tried.id,
                created_ms: tried.created_ms,
                receipt,
                ..proposal
            },
            None => store.create(proposal, working)?,
        };
        let attachment_saved = if proposal.source.is_none() {
            let group = match &review {
                Review::Import(group) => Some(group.as_str()),
                _ => None,
            };
            self.commit_add(settings_path, &store, &mut proposal, plan, group, cancel)?
        } else {
            None
        };
        Ok(AddOutcome::Added {
            proposal: Box::new(proposal),
            record,
            attachment_saved,
        })
    }

    pub(super) fn plan_add(
        &self,
        settings_path: &Path,
        proposal: &ReferenceRequest,
        identity: Option<&Identity>,
        pdf: Option<Pdf>,
        create: bool,
        cancel: &Cancellation,
    ) -> Result<Planned, WriteError> {
        match &proposal.target {
            Destination::Bibtex { file, .. } => {
                let before = match create && !there(&file.resolved) {
                    true => String::new(),
                    false => bib::read(&file.path)?,
                };
                let current = bib::load(file, &before)?;
                if let Some(identity) = identity
                    && let Some(record) = existing(current.snapshot.objects(), identity, cancel)?
                {
                    return Ok(Planned::Existing(record));
                }
                let bibliography = bib::to_add(&current, &before)?;
                if let Some(line) = identity.and_then(|identity| identity.unread_in(&bibliography, &current)) {
                    return Err(WriteError::on_line(WriteProblem::SameUnread, line));
                }
                let fields = CitableFields::new(proposal.fields.clone());
                let key = match &proposal.preferred_key {
                    Some(key) if !bibliography.key_unused(key) => return Err(WriteProblem::KeyTaken.into()),
                    Some(key) => key.clone(),
                    None => {
                        KeyStyle::infer(current.snapshot.objects()).key(&fields, |key| !bibliography.key_unused(key))
                    }
                };
                let mut fields = proposal.fields.clone();
                if proposal.source.is_some() {
                    mark(&mut fields);
                }
                let entry = bib::entry(&bibliography, &key, &fields)?;
                let after = bib::appended(&bibliography, &entry, &[&key])?;
                let mut pdfs = saved::Copies::new(&file.path, &before, &bibliography)?;
                if let Some(pdf) = pdf {
                    pdfs.add(&key, &fields, pdf)?;
                }
                let after = pdfs.attached(after)?;
                Ok(Planned::New(Box::new(Plan::Bibtex {
                    before,
                    after,
                    key,
                    pdfs,
                })))
            }
            Destination::Zotero {
                library, zotero, route, ..
            } => {
                let client = zotero::connect(settings_path, &self.zotero_root(), route, *zotero)?;
                let version = client.library_version(*zotero)?;
                cancelled(cancel)?;
                let web = matches!(route, zotero::Route::Web { .. });
                if identity.is_some()
                    && !web
                    && let Some(record) = self.in_zotero(&client, library, *zotero, &proposal.fields)?
                {
                    return Ok(Planned::Existing(record));
                }
                // Zotero can only be asked for a DOI, and zotero.org only after
                // the yes. Until then, a paper this library surely has, and
                // Zotero still has, is not added again.
                if let Some(identity) = identity
                    && (web || !identity.has_doi())
                    && let Ok(snapshot) = self.snapshot()
                {
                    let wanted = Description::of(&proposal.fields.clone().into_iter().collect());
                    let mut records = snapshot.objects().iter().filter_map(|row| row.object.as_record());
                    let held = records.find(|record| {
                        let theirs = Identity::of(record);
                        let same = if identity.has_doi() {
                            identity.same_doi(&theirs) && identity.matches(&theirs)
                        } else {
                            identity.surely(&theirs) && wanted.surely(&Description::of(&record.csl))
                        };
                        record.id.library == *library
                            && same
                            && matches!(client.item_version(*zotero, &record.id.key), Ok(Some(_)))
                    });
                    if let Some(record) = held {
                        return Ok(Planned::Existing(Box::new(record.clone())));
                    }
                }
                let mut plan = client.prepare(
                    *zotero,
                    version,
                    &proposal.fields,
                    proposal.preferred_key.as_deref(),
                    proposal.source.is_some(),
                    pdf,
                )?;
                if proposal.source.is_some() {
                    plan.for_question(proposal.question.as_deref())?;
                }
                Ok(Planned::New(Box::new(Plan::Zotero { client, plan })))
            }
        }
    }

    /// The reference with this DOI that Zotero has.
    fn in_zotero(
        &self,
        client: &zotero::Client,
        library: &LibraryId,
        zotero: super::ZoteroLibrary,
        fields: &Map<String, Value>,
    ) -> Result<Option<Box<Record>>, WriteError> {
        let Some(key) = client.lookup(zotero, fields)? else {
            return Ok(None);
        };
        let item = ItemRef {
            library: library.clone(),
            key,
        };
        let snapshot = self.snapshot().map_err(|_| WriteProblem::NotOpen)?;
        let record = snapshot.get(&item).and_then(|row| row.object.as_record());
        Ok(Some(Box::new(record.ok_or(WriteProblem::AlreadyInLibrary)?.clone())))
    }

    /// What zotero.org already has of this addition. It names the DOI there,
    /// so nobody asks before the person said yes to sending it.
    pub(super) fn on_zotero_org(
        &self,
        plan: &Plan,
        proposal: &ReferenceRequest,
    ) -> Result<Option<Box<Record>>, WriteError> {
        match (plan, &proposal.target) {
            (
                Plan::Zotero { client, .. },
                Destination::Zotero {
                    library,
                    zotero,
                    route: zotero::Route::Web { .. },
                    ..
                },
            ) => self.in_zotero(client, library, *zotero, &proposal.fields),
            _ => Ok(None),
        }
    }

    pub(super) fn commit_add(
        &self,
        settings_path: &Path,
        store: &Locked,
        proposal: &mut ReferenceRequest,
        plan: Plan,
        group: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<Option<bool>, WriteError> {
        cancelled(cancel)?;
        let status = proposal.written();
        let again = proposal.broke_off();
        let receipt = match &plan {
            Plan::Bibtex { key, pdfs, .. } => AddedTo::Bibtex {
                key: key.clone(),
                pdf: pdfs.first(),
                change: None,
            },
            Plan::Zotero { client, plan } => store.asking_zotero(|| plan.receipt(client, proposal.receipt.take()))?,
        };
        proposal.status = ReviewState::Writing;
        proposal.receipt = Some(receipt);
        let mut made = None;
        let publish = |proposal: &ReferenceRequest| {
            cancelled(cancel)?;
            match (&proposal.target, plan) {
                (
                    Destination::Bibtex { file, .. },
                    Plan::Bibtex {
                        before, after, pdfs, ..
                    },
                ) => {
                    let steps = pdfs.steps(file, &before, &after)?;
                    let mut plan = bib::plan(("add-reference", "home-add-reference"), steps)?;
                    proposal.answer(&mut plan);
                    made = Some(bib::publish(store, file, &before, plan, cancel, || Ok(()))?);
                    Ok(None)
                }
                (Destination::Zotero { route, zotero, .. }, Plan::Zotero { plan, .. }) => {
                    let client = zotero::connect(settings_path, &self.zotero_root(), route, *zotero)?;
                    client.add(&store.logbook(), plan, proposal, group, cancel).map(Some)
                }
                _ => Err(WriteProblem::Invalid.into()),
            }
        };
        let published = store.asking_zotero(|| permit_commit(settings_path, proposal, publish));
        if let Some(change) = &made {
            proposal.changed(change);
        }
        let mut attachment_saved = None;
        match published {
            Ok(Some(made)) => {
                if let Some(AddedTo::Zotero {
                    version,
                    attachment,
                    attachment_version,
                    ..
                }) = &mut proposal.receipt
                {
                    *version = made.version;
                    *attachment_version = made.attachment_version;
                    attachment_saved = attachment.as_ref().map(|_| attachment_version.is_some());
                    if let Some(id) = undo::of_zotero(store, &proposal.id) {
                        let _ = store.logbook().confirmed(&id, proposal);
                    }
                }
            }
            Ok(None) => {
                if let Some(AddedTo::Bibtex { pdf, .. }) = &proposal.receipt {
                    attachment_saved = pdf.as_ref().map(|_| true);
                }
            }
            Err(error) => {
                // A dropped Zotero response can follow a successful write.
                // Recovery checks the exact object key before settling it, and
                // an earlier try can still arrive whatever this one ran into.
                if error.kind != WriteProblem::ZoteroWrite && !again {
                    proposal.unwritten();
                    // Why the library was not changed matters more than this.
                    if store.save(proposal).is_err() {
                        ibis_os::sync::log(format_args!("Ibis could not note that a reference was not added"));
                    }
                }
                return Err(error);
            }
        }
        proposal.status = status;
        let _ = store.save(proposal);
        Ok(attachment_saved)
    }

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
        let mut proposal = ReferenceRequest::by_person(destination, fields);
        proposal.preferred_key = key;
        let AddOutcome::Added { proposal, record, .. } = self.add(settings, proposal, Review::None, None, cancel)?
        else {
            return Err(WriteProblem::AlreadyInLibrary.into());
        };
        let item = match &proposal.receipt {
            Some(AddedTo::Zotero { key, .. }) => Some(ItemRef {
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
        let action = if keys.len() == 1 {
            ("add-reference", "home-add-reference")
        } else {
            ("import", "home-local-import")
        };
        let plan = bib::plan(action, pdfs.steps(file, &before, &after)?)?;
        let store = store.lock()?;
        let token = bib::publish(&store, file, &before, plan, cancel, || Ok(()))?;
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
        let group = Proposals::new_id();
        for work in works {
            // Zotero gives a key of its own to a reference that brings none.
            let key = work.key.filter(|key| {
                let key = key.to_lowercase();
                !used.contains(&key) && given.insert(key)
            });
            let mut proposal = ReferenceRequest::by_person(destination.clone(), work.fields);
            proposal.preferred_key = key;
            let identity = Identity::new(&proposal.fields);
            let mut pdfs = work.pdfs.into_iter();
            let pdf = pdfs.next();
            match self.add_unread(
                settings,
                proposal,
                work.apart,
                Review::Import(group.clone()),
                pdf,
                cancel,
            ) {
                Ok(AddOutcome::Added {
                    proposal,
                    attachment_saved,
                    ..
                }) => {
                    batch.added += 1;
                    batch.without_pdf += pdfs.len() + usize::from(attachment_saved == Some(false));
                    if let Some(AddedTo::Zotero { key, .. }) = &proposal.receipt {
                        batch.items.push(ItemRef {
                            library: destination.library().clone(),
                            key: key.clone(),
                        });
                    }
                    batch.undo = self.undo_of(settings, &proposal).or(batch.undo);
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
        if batch.added == 0 {
            return Err(batch.stopped.unwrap_or_else(|| WriteProblem::AlreadyInLibrary.into()));
        }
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
    pub(crate) fn undo_of(&self, settings: &Path, proposal: &ReferenceRequest) -> Option<Fingerprint> {
        let of_zotero = || undo::of_zotero(&Proposals::beside(settings), &proposal.id);
        proposal.change().cloned().or_else(of_zotero)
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

#[cfg(test)]
mod tests;

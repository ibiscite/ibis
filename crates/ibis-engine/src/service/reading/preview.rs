//! Resolve a specific, readable attachment without running any text extractor.
use super::*;
use crate::picker::session::palette::Links;
use crate::preview::{PreviewAttachment, PreviewError, PreviewSource, PreviewTarget, Tried};
use ibis_sources::pdf::LocalPdf;
use std::sync::Mutex;

impl Engine {
    pub(crate) fn preview_snapshot(
        &self,
        target: PreviewTarget,
        cancel: &Cancellation,
    ) -> Result<(PreviewSource, Fingerprint, Vec<u8>), PreviewError> {
        self.preview_snapshot_noting(target, &Mutex::default(), cancel)
    }

    /// [`Self::preview_snapshot`], noting what it finds as it goes.
    pub(crate) fn preview_snapshot_noting(
        &self,
        target: PreviewTarget,
        tried: &Mutex<Tried>,
        cancel: &Cancellation,
    ) -> Result<(PreviewSource, Fingerprint, Vec<u8>), PreviewError> {
        let stopped: Arc<dyn Fn() -> bool + Send + Sync> = {
            let cancel = cancel.clone();
            Arc::new(move || cancel.is_cancelled())
        };
        let mut saved_hash = None;
        let (path, expected, mut source) = match target {
            PreviewTarget::File(path) => {
                let path = std::path::absolute(path).map_err(|_| PreviewError::File(TextAvailability::NotLocal))?;
                let title = path.file_name().and_then(|s| s.to_str()).map(String::from);
                let identity = Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes());
                tried.recover_lock().file = Some(path.clone());
                (
                    path.clone(),
                    None,
                    PreviewSource {
                        title,
                        cite: None,
                        authors: None,
                        year: None,
                        path,
                        stamp: None,
                        selected: None,
                        reference: None,
                        attachments: vec![],
                        identity,
                        library_revision: None,
                    },
                )
            }
            PreviewTarget::Item { item, attachment } => {
                let state = self.state()?;
                let snapshot = state.index.snapshot();
                let parent = select(snapshot, &state.libraries, &item).or_else(|error| {
                    let ItemSelector::Key(key) = &item else { return Err(error); };
                    let mut dois = ibis_core::identifier::dois_in(key);
                    let Some(doi) = dois.pop().filter(|_| dois.is_empty()) else { return Err(error); };
                    snapshot.objects().iter().find(|object| {
                        matches!(&object.object, LibraryObject::Record(record)
                            if ibis_core::identifier::record_doi(record).is_some_and(|value| value.eq_ignore_ascii_case(&doi)))
                    }).map(Arc::as_ref).ok_or(error)
                })?;
                let LibraryObject::Record(record) = &parent.object else {
                    return Err(PreviewError::NoPdf);
                };
                let (title, authors, year) = reference_details(record);
                *tried.recover_lock() = Tried {
                    title: title.clone(),
                    zotero: Links::reveal(self, &record.id, cancel),
                    web: Links::web(self, &record.id),
                    ..Tried::default()
                };
                let owner = self.owner(&state, parent)?;
                if let Owner::File(library) = &owner {
                    tried.recover_lock().library_file = Some(library.clone());
                }
                let revision = library_revision(&state, &record.id.library)?;
                let locate = self.attachment_resolver(&owner, parent, Reach::Read, cancel)?;
                let mut attachments = vec![];
                let mut selected = None;
                for listed in self
                    .listed(&state, &owner, parent)?
                    .into_iter()
                    .filter(|a| a.is_pdf() && !a.link_only)
                {
                    cancel.check()?;
                    let saved = if matches!(owner, Owner::Snapshot)
                        && let Some(settings) = &self.online_settings
                    {
                        crate::library::store::LocalLibrary::saved_pdf(settings, &record.id, Some(&listed), cancel)?
                    } else {
                        None
                    };
                    let location = match &saved {
                        Some((path, _)) => Ok(Some(path.clone())),
                        None => locate(&listed),
                    };
                    // A .bib slot is positional and its parsed metadata omits
                    // paths. Keep the file's identity across a reorder, but
                    // invalidate the switcher token for the former occupant.
                    let identity = match (&owner, &location) {
                        (Owner::File(_), Ok(Some(path))) => {
                            let file = Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes());
                            crate::picker::pdf_places::key(&record.id, file.as_str())
                        }
                        _ => crate::picker::pdf_places::key(&record.id, &listed.key),
                    };
                    let slot = attachment_slot(parent, &listed, &revision);
                    let id = Fingerprint::of_bytes(format!("{}:{slot}", identity.as_str()).as_bytes());
                    let found = location.clone().ok().flatten();
                    let file = match location {
                        Ok(Some(path)) => LocalPdf::open(&path, stopped.clone())
                            .map(|pdf| (path, pdf.stamp()))
                            .map_err(|error| match error {
                                Refusal::Missing if matches!(owner, Owner::Zotero(..)) => {
                                    TextAvailability::NotDownloaded
                                }
                                _ => error.into(),
                            }),
                        Ok(None) => Err(match owner {
                            Owner::File(_) => TextAvailability::Missing,
                            Owner::Zotero(..) => TextAvailability::NotDownloaded,
                            Owner::Snapshot => TextAvailability::NoFile,
                        }),
                        Err(e) if e.reason == Some(ErrorReason::AttachmentOutsideLibrary) => {
                            Err(TextAvailability::OutsideLibrary)
                        }
                        Err(e) => Err(match e.reason {
                            Some(ErrorReason::OnlineOnlyFile) => TextAvailability::CloudOnly,
                            Some(ErrorReason::FileReadTimeout) => TextAvailability::TimedOut,
                            _ => TextAvailability::NotLocal,
                        }),
                    };
                    let availability = file.as_ref().err().copied().unwrap_or(TextAvailability::Available);
                    attachments.push(PreviewAttachment {
                        id: id.clone(),
                        title: attachment_title(&listed.title),
                        availability,
                    });
                    // The one that opens, or the first that did not: the failure speaks of it.
                    if attachment.as_ref().map_or(
                        selected.is_none() && (file.is_ok() || attachments.len() == 1),
                        |wanted| wanted == &id,
                    ) {
                        let path = found.or_else(|| {
                            // Ibis may not read a file outside the library's folder. The person may open it.
                            let anywhere = self.attachment_resolver(&owner, parent, Reach::Open, cancel).ok()?;
                            anywhere(&listed).ok().flatten()
                        });
                        tried.recover_lock().file = path.and_then(|path| ibis_sources::openable_file(&path));
                    }
                    if attachment
                        .as_ref()
                        .map_or(selected.is_none() && file.is_ok(), |wanted| wanted == &id)
                    {
                        let (path, stamp) = file.map_err(PreviewError::File)?;
                        saved_hash = saved.map(|(_, hash)| hash);
                        selected = Some((path, stamp, identity, id));
                    }
                }
                let Some((path, stamp, identity, id)) = selected else {
                    return Err(if attachment.is_some() {
                        PreviewError::Stale
                    } else if let Some(first) = attachments.first() {
                        PreviewError::File(first.availability)
                    } else {
                        PreviewError::NoPdf
                    });
                };
                (
                    path.clone(),
                    Some(stamp),
                    PreviewSource {
                        title,
                        cite: Some(parent.fingerprints.cite.clone()),
                        authors,
                        year,
                        path,
                        stamp: None,
                        reference: Some(record.id.clone()),
                        attachments,
                        identity,
                        selected: Some(id),
                        library_revision: Some(revision),
                    },
                )
            }
        };
        cancel.check()?;
        let (stamp, bytes) =
            PdfReader::attachment_snapshot(&path, stopped).map_err(|e| PreviewError::File(e.into()))?;
        if expected.is_some_and(|s| s != stamp) {
            return Err(PreviewError::Stale);
        }
        if let Some(item) = &source.reference
            && source.library_revision.as_ref() != Some(&self.reader_generation(&item.library)?)
        {
            return Err(PreviewError::Stale);
        }
        source.stamp = Some(stamp);
        let revision = Fingerprint::of_bytes(&bytes);
        if saved_hash.is_some_and(|hash| hash != revision) {
            return Err(PreviewError::Stale);
        }
        cancel.check()?;
        Ok((source, revision, bytes))
    }
}

fn reference_details(record: &ibis_core::contract::Record) -> (Option<String>, Option<String>, Option<String>) {
    let title = record
        .csl
        .get("title")
        .and_then(Value::as_str)
        .and_then(attachment_title);
    let authors = record
        .csl
        .get("author")
        .and_then(Value::as_array)
        .map(|authors| {
            authors
                .iter()
                .filter_map(|name| {
                    let word = |key| name.get(key).and_then(Value::as_str);
                    word("literal").map(str::to_owned).or_else(|| {
                        let name = [word("given"), word("family")]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join(" ");
                        (!name.is_empty()).then_some(name)
                    })
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|name| !name.is_empty());
    let year = record
        .csl
        .get("issued")
        .and_then(|date| date.pointer("/date-parts/0/0"))
        .and_then(Value::as_i64)
        .map(|year| year.to_string());
    (title, authors, year)
}

impl PreviewSource {
    pub(crate) fn bind(&mut self, parent: &ibis_core::contract::SnapshotObject) -> Result<(), EngineError> {
        let record = parent.object.as_record().ok_or(ErrorCode::BadInput)?;
        self.reference = Some(record.id.clone());
        self.cite = Some(parent.fingerprints.cite.clone());
        (self.title, self.authors, self.year) = reference_details(record);
        Ok(())
    }
}

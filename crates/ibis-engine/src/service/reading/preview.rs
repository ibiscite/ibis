//! Resolve a specific, readable attachment without running any text extractor.
use super::*;
use crate::picker::session::palette::Links;
use crate::preview::{PreviewAttachment, PreviewError, PreviewSource, PreviewTarget, Tried};
use ibis_sources::pdf::LocalPdf;
use std::sync::Mutex;

// A .bib names attachments by position. A Reader window identifies them by file.
fn preview_id(item: &ItemRef, owner: &Owner, listed: &SourceAttachment, path: Option<&std::path::Path>) -> Fingerprint {
    if let (Owner::File(_), Some(path)) = (owner, path) {
        let file = Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes());
        crate::picker::pdf_places::key(item, file.as_str())
    } else {
        crate::picker::pdf_places::key(item, &listed.key)
    }
}

impl Engine {
    /// Select the quote's PDF. Check its text revision once we have a file stamp.
    pub(crate) fn preview_quote_target(
        &self,
        attachment: &str,
        cancel: &Cancellation,
    ) -> Result<PreviewTarget, PreviewError> {
        cancel.check()?;
        let state = self.state()?;
        let (parent, owner, listed) = self.attachment_metadata(&state, attachment, true)?;
        let locate = self.attachment_resolver(&owner, &parent, Reach::Read, cancel)?;
        let path = locate(&listed)?.ok_or(PreviewError::NoPdf)?;
        let item = parent.object.id();
        Ok(PreviewTarget::Item {
            item: ItemSelector::Id(item.clone()),
            attachment: Some(preview_id(item, &owner, &listed, Some(&path))),
        })
    }

    /// External viewers take a file and physical page, or Zotero's own link.
    pub(crate) fn passage_pdf(
        &self,
        item: &ItemRef,
        wanted: &Fingerprint,
        zotero: bool,
        page: Option<std::num::NonZeroU32>,
        cancel: &Cancellation,
    ) -> Result<String, EngineError> {
        let state = self.state()?;
        let parent = state.index.snapshot().get(item).ok_or(ErrorCode::NotFound)?;
        let owner = self.owner(&state, parent)?;
        let locate = self.attachment_resolver(&owner, parent, Reach::Open, cancel)?;
        for listed in self.listed(&state, &owner, parent)? {
            cancel.check()?;
            if !listed.is_pdf() || listed.link_only {
                continue;
            }
            let path = if zotero { None } else { locate(&listed).ok().flatten() };
            if &preview_id(item, &owner, &listed, path.as_deref()) != wanted {
                continue;
            }
            let uri = if zotero {
                state
                    .libraries
                    .get(&item.library)
                    .and_then(|info| info.zotero)
                    .and_then(|library| ibis_sources::zotero_local::open::pdf_uri(library, &listed.key, page))
            } else {
                path.and_then(|p| ibis_sources::openable_file(&p))
                    .and_then(|p| url::Url::from_file_path(p).ok())
                    .map(String::from)
            };
            return uri.ok_or_else(|| error(ErrorCode::NotFound));
        }
        Err(error(ErrorCode::NotFound))
    }

    pub(crate) fn preview_snapshot(
        &self,
        target: PreviewTarget,
        cancel: &Cancellation,
    ) -> Result<(PreviewSource, Fingerprint, Vec<u8>), PreviewError> {
        self.preview_snapshot_noting(target, None, &Mutex::default(), cancel)
    }

    /// [`Self::preview_snapshot`], noting what it finds as it goes.
    pub(crate) fn preview_snapshot_noting(
        &self,
        target: PreviewTarget,
        quote_attachment: Option<&str>,
        tried: &Mutex<Tried>,
        cancel: &Cancellation,
    ) -> Result<(PreviewSource, Fingerprint, Vec<u8>), PreviewError> {
        let stopped: Arc<dyn Fn() -> bool + Send + Sync> = {
            let cancel = cancel.clone();
            Arc::new(move || cancel.is_cancelled())
        };
        let library_revision = self.reader_revision()?;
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
                *tried.recover_lock() = Tried {
                    title: reference_details(record).0,
                    zotero: Links::reveal(self, &record.id, cancel),
                    web: Links::web(self, &record.id),
                    ..Tried::default()
                };
                let noting = Some((tried, attachment.as_ref()));
                let files = self.located(&state, parent, noting, &stopped, cancel)?;
                let mut source = reference_source(parent, record, &files, library_revision);
                let chosen = files.into_iter().find(|found| match &attachment {
                    Some(wanted) => &found.id == wanted,
                    None => found.file.is_ok(),
                });
                let Some(found) = chosen else {
                    return Err(if attachment.is_some() {
                        PreviewError::Stale
                    } else if let Some(first) = source.attachments.first() {
                        PreviewError::File(first.availability)
                    } else {
                        PreviewError::NoPdf
                    });
                };
                let (path, stamp) = found.file.map_err(PreviewError::File)?;
                source.path.clone_from(&path);
                source.identity = found.id.clone();
                source.selected = Some(found.id);
                (path, Some(stamp), source)
            }
        };
        cancel.check()?;
        // A Reader id survives replacement at the same path. A verified
        // quotation also needs the exact PDF that supplied the passage.
        let quoted = if let Some(attachment) = quote_attachment {
            let found = self.attachment_state(attachment, true, cancel)?;
            if !found.current
                || !matches!(found.text, TextState::Text(_))
                || self.found_file(&found, cancel)?.as_ref() != Some(&path)
            {
                return Err(PreviewError::Stale);
            }
            Some(found.pdf.ok_or(PreviewError::Stale)?)
        } else {
            None
        };
        let (stamp, bytes) =
            PdfReader::attachment_snapshot(&path, stopped).map_err(|e| PreviewError::File(e.into()))?;
        if expected.is_some_and(|s| s != stamp) {
            return Err(PreviewError::Stale);
        }
        source.stamp = Some(stamp);
        let revision = Fingerprint::of_bytes(&bytes);
        if quoted.is_some_and(|pdf| !pdf.matches_snapshot(stamp, &revision)) {
            return Err(PreviewError::Stale);
        }
        cancel.check()?;
        Ok((source, revision, bytes))
    }

    /// Changes with anything the open libraries say, a file's paths included.
    pub(crate) fn reader_revision(&self) -> Result<Fingerprint, EngineError> {
        let mut seen = self.state()?.index.snapshot().fingerprints().full.as_str().to_owned();
        let sources = self.shared.sources.recover_lock();
        sources.read_from().for_each(|file| seen.push_str(file.as_str()));
        Ok(Fingerprint::of_bytes(seen.as_bytes()))
    }

    /// What an open PDF's reference says now, refused once the reference is
    /// gone or no longer has this PDF. The library may change in any other way
    /// while someone reads. A source that is away or can't be reached says
    /// nothing against the PDF, so it stays with its reference.
    pub(crate) fn current_source(&self, open: &PreviewSource) -> Result<PreviewSource, EngineError> {
        let (Some(_), Some(item)) = (&open.selected, &open.reference) else {
            return Ok(open.clone());
        };
        let revision = self.reader_revision()?;
        let state = self.state()?;
        let snapshot = state.index.snapshot();
        let parent = snapshot
            .get(item)
            .ok_or(EngineError::because(ErrorCode::NotFound, ErrorReason::ReferenceGone))?;
        let record = parent.object.as_record().ok_or_else(|| error(ErrorCode::NotFound))?;
        let kept = |attachments| PreviewSource {
            path: open.path.clone(),
            stamp: open.stamp,
            identity: open.identity.clone(),
            selected: open.selected.clone(),
            attachments,
            ..reference_source(parent, record, &[], revision.clone())
        };
        let files = match self.located(
            &state,
            parent,
            None,
            &(Arc::new(|| false) as _),
            &Cancellation::default(),
        ) {
            Err(PreviewError::Source(_)) => {
                return Ok(kept(open.attachments.clone()));
            }
            files => files.map_err(|_| pdf_changed())?,
        };
        let same = |found: &&Located| matches!(&found.file, Ok((path, stamp)) if path == &open.path && Some(*stamp) == open.stamp);
        let attachments = reference_source(parent, record, &files, revision.clone()).attachments;
        if let Some(found) = files.iter().find(same) {
            return Ok(PreviewSource {
                identity: found.id.clone(),
                selected: Some(found.id.clone()),
                ..kept(attachments)
            });
        }
        let away = |found: &Located| matches!(found.file, Err(TextAvailability::NotLocal | TextAvailability::TimedOut));
        if files
            .iter()
            .any(|found| Some(&found.id) == open.selected.as_ref() && away(found))
        {
            return Ok(kept(attachments));
        }
        Err(pdf_changed())
    }

    /// Every PDF a reference has, and where it is now. `noting` keeps what a
    /// failure to open the wanted one, or any, should speak of.
    fn located(
        &self,
        state: &State,
        parent: &SnapshotObject,
        noting: Option<(&Mutex<Tried>, Option<&Fingerprint>)>,
        stopped: &Arc<dyn Fn() -> bool + Send + Sync>,
        cancel: &Cancellation,
    ) -> Result<Vec<Located>, PreviewError> {
        let item = parent.object.id();
        let owner = self.owner(state, parent)?;
        if let (Some((tried, _)), Owner::File(library)) = (noting, &owner) {
            tried.recover_lock().library_file = Some(library.clone());
        }
        let locate = self.attachment_resolver(&owner, parent, Reach::Read, cancel)?;
        let mut found: Vec<Located> = Vec::new();
        for listed in self.listed(state, &owner, parent)? {
            if !listed.is_pdf() || listed.link_only {
                continue;
            }
            cancel.check()?;
            let location = locate(&listed);
            let place = location.as_ref().ok().cloned().flatten();
            let id = preview_id(item, &owner, &listed, place.as_deref());
            let file = match location {
                Ok(Some(path)) => LocalPdf::open(&path, stopped.clone())
                    .map(|pdf| (path, pdf.stamp()))
                    .map_err(|error| match error {
                        Refusal::Missing if matches!(owner, Owner::Zotero(..)) => TextAvailability::NotDownloaded,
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
            // The one that opens, or the first that did not: the failure speaks of it.
            if let Some((tried, wanted)) = noting
                && wanted.map_or(
                    found.is_empty() || (file.is_ok() && found.iter().all(|earlier| earlier.file.is_err())),
                    |wanted| wanted == &id,
                )
            {
                let path = place.or_else(|| {
                    // Ibis may not read a file outside the library's folder. The person may open it.
                    let anywhere = self.attachment_resolver(&owner, parent, Reach::Open, cancel).ok()?;
                    anywhere(&listed).ok().flatten()
                });
                tried.recover_lock().file = path.and_then(|path| ibis_sources::openable_file(&path));
            }
            found.push(Located {
                id,
                title: attachment_title(&listed.title),
                file,
            });
        }
        Ok(found)
    }
}

/// One PDF of a reference.
struct Located {
    id: Fingerprint,
    title: Option<String>,
    file: Result<(std::path::PathBuf, ibis_sources::pdf::PdfStamp), TextAvailability>,
}

pub(crate) fn pdf_changed() -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::PdfChanged)
}

/// What the reference itself gives a preview, before a file is chosen.
fn reference_source(
    parent: &SnapshotObject,
    record: &ibis_core::contract::Record,
    files: &[Located],
    revision: Fingerprint,
) -> PreviewSource {
    let (title, authors, year) = reference_details(record);
    let attachments = files.iter().map(|found| PreviewAttachment {
        id: found.id.clone(),
        title: found.title.clone(),
        availability: found
            .file
            .as_ref()
            .err()
            .copied()
            .unwrap_or(TextAvailability::Available),
    });
    PreviewSource {
        title,
        cite: Some(parent.fingerprints.cite.clone()),
        authors,
        year,
        path: Default::default(),
        stamp: None,
        reference: Some(record.id.clone()),
        attachments: attachments.collect(),
        identity: Fingerprint::of_bytes(b""),
        selected: None,
        library_revision: Some(revision),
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
    let year = ibis_core::summary::issued_year(record.csl.get("issued")).map(|year| year.to_string());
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

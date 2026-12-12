//! Resolve a specific, readable attachment without running any text extractor.
use super::*;
use crate::preview::{PreviewAttachment, PreviewError, PreviewSource, PreviewTarget};
use ibis_sources::pdf::LocalPdf;

impl Engine {
    pub(crate) fn preview_snapshot(
        &self,
        target: PreviewTarget,
        cancel: &Cancellation,
    ) -> Result<(PreviewSource, Vec<u8>), PreviewError> {
        let stopped: Arc<dyn Fn() -> bool + Send + Sync> = {
            let cancel = cancel.clone();
            Arc::new(move || cancel.is_cancelled())
        };
        let (path, expected, source) = match target {
            PreviewTarget::File(path) => {
                let path = std::path::absolute(path).map_err(|_| PreviewError::File(TextAvailability::NotLocal))?;
                let title = path.file_name().and_then(|s| s.to_str()).map(String::from);
                let identity = Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes());
                (
                    path,
                    None,
                    PreviewSource {
                        title,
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
                let parent = select(state.index.snapshot(), &state.libraries, &item)?;
                let LibraryObject::Record(record) = &parent.object else {
                    return Err(PreviewError::NoPdf);
                };
                let owner = self.owner(&state, parent)?;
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
                    let location = locate(&listed);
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
                    if attachment
                        .as_ref()
                        .map_or(selected.is_none() && file.is_ok(), |wanted| wanted == &id)
                    {
                        let (path, stamp) = file.map_err(PreviewError::File)?;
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
                let title = record
                    .csl
                    .get("title")
                    .and_then(Value::as_str)
                    .and_then(attachment_title);
                (
                    path,
                    Some(stamp),
                    PreviewSource {
                        title,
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
        cancel.check()?;
        Ok((source, bytes))
    }
}

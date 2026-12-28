//! Whole attachments. Only a person's explicit Open in the desktop picker
//! returns a location. AI apps use the same permissions and IDs as `read`.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ibis_core::contract::picker::PickerAttachment;
use ibis_sources::pdf::{LocalPdf, PdfReader};
use std::path::{Path, PathBuf};

/// One attachment's file, in base64.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AttachmentFile {
    pub attachment: String,
    /// A file name to show, made from the attachment's title; never its path.
    pub name: String,
    pub media_type: String,
    pub bytes: u64,
    pub data_base64: String,
}

impl Engine {
    /// The file of the attachment `attachment` names, refused when it is a
    /// link, is not a regular local file, or holds more than `max_bytes`.
    pub fn attachment_file(
        &self,
        attachment: &str,
        max_bytes: u64,
        cancel: &Cancellation,
    ) -> Result<health::Checked<AttachmentFile>, EngineError> {
        let found = self.attachment_state(attachment, false, cancel)?;
        if found.text == TextState::Refused(Refusal::CloudOnly) {
            return Err(unreadable(found.text));
        }
        if !found.current {
            return Err(error(ErrorCode::NotFound));
        }
        let path = self
            .found_file(&found, cancel)?
            .ok_or_else(|| EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NoAttachmentText))?;
        let cancelled = cancel.clone();
        let stop = Arc::new(move || cancelled.is_cancelled());
        let bytes = if found.listed.is_pdf() {
            let pdf = found.pdf.as_ref().ok_or_else(|| match found.text {
                TextState::Refused(Refusal::TooLarge) => error(ErrorCode::ResourceLimit),
                _ => EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NoAttachmentText),
            })?;
            pdf.bytes(&path, max_bytes, stop)
        } else {
            PdfReader::any_attachment_bytes(&path, max_bytes, stop).map(Some)
        }
        .map_err(|refusal| match refusal {
            Refusal::TooLarge => error(ErrorCode::ResourceLimit),
            Refusal::CloudOnly => unreadable(TextState::Refused(refusal)),
            _ => EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NoAttachmentText),
        })?
        .ok_or_else(|| error(ErrorCode::NotFound))?;
        cancel.check()?;
        let media_type = match found.listed.media_type.trim() {
            "" => "application/octet-stream".to_owned(),
            known => known.to_owned(),
        };
        Ok(health::Checked {
            source_health: own_health(&found.state, &found.parent),
            value: AttachmentFile {
                attachment: attachment.to_owned(),
                name: file_name(&found.listed.title, &media_type),
                bytes: bytes.len() as u64,
                media_type,
                data_base64: STANDARD.encode(&bytes),
            },
        })
    }
}

impl Engine {
    /// Resolve only on demand, never while projecting search results. The
    /// picker needs file identity, not extracted text or an AI read grant.
    /// With [`Reach::Read`], a wanted file Ibis may not read says why.
    pub(super) fn picker_files<T>(
        &self,
        item: &ItemRef,
        wanted: Option<&str>,
        reach: Reach,
        cancel: &Cancellation,
        project: impl Fn(PickerAttachment, LocalPdf, Option<PathBuf>, Option<ReadableKind>, &Path) -> T,
    ) -> Result<Vec<T>, EngineError> {
        cancel.check()?;
        let state = self.state()?;
        let parent = state.index.snapshot().get(item).ok_or(ErrorCode::NotFound)?;
        let LibraryObject::Record(record) = &parent.object else {
            return Err(error(ErrorCode::NotFound));
        };
        let revision = library_revision(&state, &item.library)?;
        let owner = self.owner(&state, parent)?;
        let locate = self.attachment_resolver(&owner, parent, reach, cancel)?;
        let stopped = cancel.clone();
        let stop: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(move || stopped.is_cancelled());
        let mut files = Vec::new();
        for (index, listed) in self
            .listed_until(&state, &owner, parent, cancel.deadline())?
            .into_iter()
            .enumerate()
        {
            cancel.check()?;
            let slot = attachment_slot(parent, &listed, &revision);
            if listed.link_only || wanted.is_some_and(|id| !id.starts_with(&slot)) {
                continue;
            }
            let path = match locate(&listed) {
                Ok(Some(path)) => path,
                Err(why) if reach == Reach::Read && wanted.is_some() => return Err(why),
                _ => continue,
            };
            // No symlinks, cloud fetches or text extraction. Drop each handle
            // after listing, but copy from the verified handle on selection.
            let Ok(file) = LocalPdf::open_any(&path, stop.clone()) else {
                continue;
            };
            let location = Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes());
            let id = format!("{slot}.{}.{}", location.as_str(), file.stamp().fingerprint().as_str());
            if wanted.is_some_and(|wanted| wanted != id) {
                continue;
            }
            let Some(name) = path.file_name() else { continue };
            let label = name
                .to_string_lossy()
                .replace(|c: char| c.is_control() || ibis_core::model::is_hidden(c), " ");
            let label = match attachment_title(&listed.title).filter(|title| title != &label) {
                Some(title) => format!("{} — {label}", title.chars().take(80).collect::<String>()),
                None => label,
            };
            let open = file.can_open_as_document().then(|| ibis_sources::plain_path(&path));
            let mut suggestion = share::reference_file_name(record, &path);
            if share::extension(&path).is_empty() {
                // Do not let punctuation in the reference title supply a file type.
                suggestion.push_str(".bin");
            }
            let kind = self.readable_kind(&listed.media_type);
            let entry = PickerAttachment {
                id,
                // The library order distinguishes even two identical basenames.
                label: format!("{}. {label}", index + 1),
                can_open: open.is_some(),
                can_read: kind.is_some(),
                name: suggestion,
            };
            files.push(project(entry, file, open, kind, &path));
        }
        cancel.check()?;
        if revision != library_revision(&*self.state()?, &item.library)? {
            return Err(error(ErrorCode::NotFound));
        }
        Ok(files)
    }

    pub(crate) fn picker_attachments(
        &self,
        item: &ItemRef,
        cancel: &Cancellation,
    ) -> Result<Vec<PickerAttachment>, EngineError> {
        self.picker_files(item, None, Reach::Open, cancel, |entry, _, _, _, _| entry)
    }

    pub(crate) fn open_attachment(
        &self,
        item: &ItemRef,
        id: &str,
        cancel: &Cancellation,
    ) -> Result<String, EngineError> {
        self.picker_files(item, Some(id), Reach::Open, cancel, |_, _, open, _, _| open)?
            .pop()
            .flatten()
            .and_then(|path| url::Url::from_file_path(path).ok())
            .map(String::from)
            .ok_or_else(|| error(ErrorCode::NotFound))
    }

    pub(crate) fn save_attachment_copy(
        &self,
        item: &ItemRef,
        id: &str,
        destination: &Path,
        replace: bool,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        let destination = if replace {
            share::replaceable_path(destination)?
        } else {
            share::destination_path(destination)?
        };
        let there = replace.then(|| share::seen(&destination)).flatten();
        let file = self
            .picker_files(item, Some(id), Reach::Open, cancel, |_, file, _, _, _| file)?
            .pop()
            .ok_or_else(|| error(ErrorCode::NotFound))?;
        if there.is_some() {
            let stopped = cancel.clone();
            if LocalPdf::open_any(&destination, Arc::new(move || stopped.is_cancelled()))
                .is_ok_and(|existing| existing.stamp() == file.stamp())
            {
                return Ok(());
            }
        }
        let mut staged = ibis_os::atomic_file::AtomicFile::shared(&destination).map_err(|e| share::written(&e))?;
        file.copy_to(staged.file_mut())
            .map_err(|_| error(ErrorCode::SourceUnavailable))?;
        let stored = staged.stored().map_err(|e| share::written(&e))?;
        cancel.check()?;
        share::place_copy(stored, &destination, there)
    }
}

/// A plain name for the file, from its title and type, with no path in it.
fn file_name(title: &str, media_type: &str) -> String {
    let stem: String = title
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect();
    let stem = if stem.is_empty() { "Attachment".to_owned() } else { stem };
    let extension = match media_type.to_ascii_lowercase().as_str() {
        "application/pdf" => "pdf",
        "application/epub+zip" => "epub",
        "text/html" => "html",
        "text/plain" => "txt",
        _ => return stem,
    };
    if stem
        .rsplit_once('.')
        .is_some_and(|(_, known)| known.eq_ignore_ascii_case(extension))
    {
        stem
    } else {
        format!("{stem}.{extension}")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_hold_no_path_and_keep_one_extension() {
        assert_eq!(
            super::file_name("Invented atlas", "application/pdf"),
            "Invented atlas.pdf"
        );
        assert_eq!(super::file_name("atlas.PDF", "application/pdf"), "atlas.PDF");
        assert_eq!(super::file_name("../home/x\n", "text/html"), ".. home x.html");
        assert_eq!(super::file_name("", "image/png"), "Attachment");
    }
}

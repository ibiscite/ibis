//! Whole attachments. Only a person's explicit Open in the desktop picker
//! returns a location. AI apps use the same permissions and IDs as `read`.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ibis_sources::pdf::{LocalPdf, PdfReader};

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

/// A menu choice, never a path supplied by the shell. The slot also binds
/// the work and library revision. Replacing a file in place retires it.
#[derive(Clone, PartialEq)]
pub(crate) struct FileChoice {
    pub label: String,
    pub name: String,
    pub can_open: bool,
    pub pdf: bool,
    pub plain: bool,
    slot: String,
    location: Fingerprint,
    stamp: ibis_sources::pdf::PdfStamp,
}

pub(crate) struct ChosenFile {
    pub path: std::path::PathBuf,
    pub preview: Fingerprint,
    file: LocalPdf,
    kind: Option<ReadableKind>,
}

impl Engine {
    /// Capture the confirmed destination before the (possibly slow) library
    /// checks. A newly occupied path is never permission to replace a file.
    pub(crate) fn save_chosen_file(
        &self,
        item: &ItemRef,
        choice: &FileChoice,
        path: &std::path::Path,
        replace: bool,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        let destination = if replace {
            share::replaceable_path(path)?
        } else {
            share::destination_path(path)?
        };
        let there = if replace {
            Some(
                share::seen(&destination)
                    .ok_or_else(|| EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationChanged))?,
            )
        } else {
            None
        };
        if self.chose(&destination) || self.settings_path().is_some_and(|p| same_file(p, &destination)) {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationInUse));
        }
        let source = self.chosen_file(item, choice, Reach::Open, cancel)?;
        if there.is_some() && same_file(&source.path, &destination) {
            return Ok(());
        }
        let mut staged = ibis_os::atomic_file::AtomicFile::shared(&destination).map_err(|e| share::written(&e))?;
        source
            .file
            .copy_to(staged.file_mut())
            .map_err(|_| error(ErrorCode::SourceUnavailable))?;
        let stored = staged.stored().map_err(|e| share::written(&e))?;
        cancel.check()?;
        share::place_copy(
            self.settings_path(),
            "save-attachment",
            stored,
            &destination,
            there,
            || !cancel.is_cancelled(),
        )
    }

    /// Resolve only after a file command. A menu drops each handle in turn.
    /// Open, Read and Save recheck the choice and use the verified file.
    fn with_files<T>(
        &self,
        item: &ItemRef,
        wanted: Option<&FileChoice>,
        reach: Reach,
        cancel: &Cancellation,
        project: impl Fn(FileChoice, ChosenFile) -> T,
    ) -> Result<Vec<T>, EngineError> {
        cancel.check()?;
        let state = self.state()?;
        let parent = state.index.snapshot().get(item).ok_or(ErrorCode::NotFound)?;
        let record = parent.object.as_record().ok_or(ErrorCode::NotFound)?;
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
            if listed.link_only || wanted.is_some_and(|choice| choice.slot != slot) {
                continue;
            }
            let path = match locate(&listed) {
                Ok(Some(path)) => path,
                Err(reason) if wanted.is_some() => return Err(reason),
                _ => continue,
            };
            let Ok(file) = LocalPdf::open_any(&path, stop.clone()) else {
                continue;
            };
            let Some(name) = path.file_name() else { continue };
            let label = name
                .to_string_lossy()
                .replace(|c: char| c.is_control() || ibis_core::model::is_hidden(c), " ");
            let label = match attachment_title(&listed.title).filter(|title| title != &label) {
                Some(title) => format!("{} — {label}", title.chars().take(80).collect::<String>()),
                None => label,
            };
            let mut name = share::reference_file_name(record, &path);
            if share::extension(&path).is_empty() {
                name.push_str(".bin");
            }
            let kind = ReadableKind::of(&listed.media_type);
            let choice = FileChoice {
                label: format!("{}. {label}", index + 1),
                name,
                can_open: file.can_open_as_document(),
                pdf: listed.is_pdf() && file.can_open_as_document(),
                plain: file.can_open_as_document() && kind.is_some(),
                slot,
                location: Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes()),
                stamp: file.stamp(),
            };
            if wanted.is_none_or(|old| *old == choice) {
                let preview = preview::preview_id(item, &owner, &listed, Some(&path));
                files.push(project(
                    choice,
                    ChosenFile {
                        path: ibis_sources::plain_path(&path),
                        preview,
                        kind,
                        file,
                    },
                ));
            }
        }
        cancel.check()?;
        if revision != library_revision(&*self.state()?, &item.library)? {
            return Err(error(ErrorCode::NotFound));
        }
        Ok(files)
    }

    /// Read only the edition chosen from the menu. Web, EPUB and office
    /// attachments go through the same isolated parser as library searches.
    pub(crate) fn attachment_words(&self, file: ChosenFile, cancel: &Cancellation) -> Result<String, &'static str> {
        use ibis_sources::document::{MAX_OFFICE_BYTES, Refusal as Why};
        use ibis_sources::pdf::MAX_TEXT_BYTES;
        let kind = file.kind.ok_or("picker-reading-unavailable")?;
        let limit = if kind == ReadableKind::Plain {
            MAX_OFFICE_BYTES.min(MAX_TEXT_BYTES as u64)
        } else {
            MAX_OFFICE_BYTES
        };
        let stopped = cancel.clone();
        let bytes = LocalPdf::bytes_at(
            &file.path,
            file.file.stamp(),
            limit,
            Arc::new(move || stopped.is_cancelled()),
        )
        .map_err(|why| match why {
            Refusal::TooLarge => "picker-reading-too-large",
            Refusal::Missing => "picker-reading-changed",
            _ => "picker-reading-unavailable",
        })?;
        let text = self
            .words_of(kind, &bytes, &|| cancel.is_cancelled())
            .ok_or("picker-reading-unavailable")?
            .map_err(|why| {
                if why == Why::TooLarge {
                    "picker-reading-too-large"
                } else {
                    "picker-reading-unavailable"
                }
            })?;
        if text.len() > MAX_TEXT_BYTES {
            return Err("picker-reading-too-large");
        }
        let words = PageWords::lines(text.chars());
        if words.trim().is_empty() {
            return Err("picker-reading-empty");
        }
        cancel.check().map_err(|_| "picker-reading-unavailable")?;
        Ok(words)
    }

    pub(crate) fn file_choices(&self, item: &ItemRef, cancel: &Cancellation) -> Result<Vec<FileChoice>, EngineError> {
        self.with_files(item, None, Reach::Open, cancel, |choice, _| choice)
    }

    pub(crate) fn chosen_file(
        &self,
        item: &ItemRef,
        choice: &FileChoice,
        reach: Reach,
        cancel: &Cancellation,
    ) -> Result<ChosenFile, EngineError> {
        self.with_files(item, Some(choice), reach, cancel, |_, file| file)?
            .pop()
            .ok_or_else(|| error(ErrorCode::NotFound))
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

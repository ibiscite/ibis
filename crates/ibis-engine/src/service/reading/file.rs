//! An attachment's whole file, for an AI app the person let read the library
//! (extended 2026-12: text, page images and the file itself,
//! under one per-library choice). The file is found as `read` finds it and
//! read as a regular local file; no path or location leaves the engine.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ibis_sources::pdf::PdfReader;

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

//! A single explicit check. Only the DOI and configured email go to Unpaywall. Neither the
//! downloaded bytes nor the reader's answer goes through a library or index.
use super::{
    Cancellation, Engine, EngineError, ErrorCode, OpenAccessStatus, download, lookup_unpaywall, unpaywall_ready,
};
use ibis_core::contract::{Fingerprint, Language};
use ibis_core::identifier::public_doi;
use ibis_sources::reading::DocumentText;
use serde::Serialize;

/// The same limit as a local quotation check.
pub const MAX_FREE_QUOTE_CHARS: usize = 1024;

#[derive(Debug, Serialize)]
pub struct FreeCopyCheck {
    pub doi: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_copies: Option<super::CopyOptions>,
    #[serde(flatten)]
    pub outcome: FreeCopyOutcome,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum FreeCopyOutcome {
    Preview {
        confirm: Fingerprint,
    },
    NoCopy,
    Unchecked,
    Inconclusive,
    NotFound,
    /// Only printed labels, never a PDF's physical page numbers.
    Found {
        pages: Option<String>,
    },
    Multiple,
}

impl Engine {
    /// Preview the exact disclosure first. Changing the DOI, words or email
    /// invalidates consent. This local operation has no RPC or AI tool.
    pub fn check_free_copy(
        &self,
        doi: &str,
        quote: &str,
        confirm: Option<&str>,
        language: Option<Language>,
        cancel: &Cancellation,
    ) -> Result<FreeCopyCheck, EngineError> {
        use FreeCopyOutcome::*;
        if self.for_ai_app || !quote.chars().any(char::is_alphanumeric) || quote.chars().count() > MAX_FREE_QUOTE_CHARS
        {
            return Err(ErrorCode::BadInput.into());
        }
        let doi = public_doi(doi).ok_or(ErrorCode::BadInput)?;
        let mut http = unpaywall_ready(self, cancel)?.http;
        let email = http.pin_unpaywall_email()?;
        let shown = Fingerprint::of_bytes(format!("free-copy\0{doi}\0{email}\0{quote}").as_bytes());
        let say = |id: &str, args: &[(&str, &str)]| match language {
            Some(language) => crate::catalogue::say(language, id, args),
            None => crate::catalogue::text(id, None, args).unwrap_or_else(|| id.to_owned()),
        };
        if confirm != Some(shown.as_str()) {
            return Ok(FreeCopyCheck {
                message: say("free-copy-disclosure", &[("doi", &doi), ("email", &email)]),
                doi,
                outcome: Preview { confirm: shown },
                other_copies: None,
            });
        }
        let reader = self.pdf_reader().ok_or(ErrorCode::SourceUnavailable)?;
        let check = lookup_unpaywall::check(&http, doi.clone());
        cancel.check()?;
        let url = check
            .open_access
            .filter(|copy| copy.is_oa)
            .and_then(|copy| copy.pdf_url);
        let outcome = match url {
            None if check.status == OpenAccessStatus::CouldNotCheck => Unchecked,
            None => NoCopy,
            Some(url) => {
                let pdf = download::snapshot(&http, &url, cancel)
                    .ok()
                    .and_then(|bytes| reader.snapshot_document(bytes.into(), &|| cancel.is_cancelled()).ok());
                cancel.check()?;
                match pdf {
                    Some(document) => {
                        crate::service::reading::check_passage(&DocumentText::from_pdf(document), quote, cancel)?
                    }
                    None => Unchecked,
                }
            }
        };
        let message = match &outcome {
            Preview { .. } => unreachable!(),
            Unchecked => say("free-copy-unchecked", &[]),
            Inconclusive => say("free-copy-inconclusive", &[]),
            NoCopy => say("free-copy-unavailable", &[]),
            NotFound => say("free-copy-not-found", &[]),
            Multiple => say("free-copy-multiple", &[]),
            Found { pages: None } => say("free-copy-unknown-page", &[]),
            Found { pages: Some(pages) } => say("free-copy-found", &[("pages", pages)]),
        };
        let other_copies = if matches!(outcome, NoCopy | Unchecked) {
            super::CopyOptions::for_dois(self, language, std::iter::once(doi.as_str()))
        } else {
            None
        };
        Ok(FreeCopyCheck {
            doi,
            message,
            outcome,
            other_copies,
        })
    }
}

//! A Word or OpenDocument brief's table of authorities (`ibis authorities`),
//! read from its body paragraphs through the document child, and a copy of a
//! Word brief with Word's own table of authorities fields: an entry field
//! (`TA`) after each citation Ibis traced, as Word's Mark Citation writes
//! them, and the table fields (`TOA`) where the brief has a `[table of
//! authorities]` paragraph. Word fills in the page numbers. The brief itself
//! is never changed, and citations Ibis could not trace stay unmarked.

use super::super::{Cancellation, Engine, error};
use super::copy::{CopyError, CopyPaths};
use super::stop;
use crate::authorities::{Authorities, AuthorityKind, MarkRefusal, MarkedCopy, trace};
use ibis_core::contract::{EngineError, ErrorCode};
use ibis_sources::document::{AuthorityMark, Kind, Refusal};
use std::collections::BTreeSet;

/// The order of a brief's table: cases, the Constitution, statutes,
/// regulations, rules, treatises, then other authorities.
const TABLE_ORDER: [AuthorityKind; 7] = [
    AuthorityKind::Cases,
    AuthorityKind::ConstitutionalProvisions,
    AuthorityKind::Statutes,
    AuthorityKind::Regulations,
    AuthorityKind::Rules,
    AuthorityKind::Treatises,
    AuthorityKind::OtherAuthorities,
];

impl Engine {
    pub(crate) fn office_authorities(
        &self,
        request: &crate::authorities::AuthoritiesRequest,
        cancel: &Cancellation,
    ) -> Result<Authorities, EngineError> {
        let Some(reader) = &self.documents else {
            return Err(error(ErrorCode::SourceUnavailable));
        };
        let refused = |mut data: Authorities, reason| {
            data.copy = Some(MarkedCopy::Refused { reason });
            Ok(data)
        };
        // Without a copy that can be written, the brief is still read.
        let (document, output) = match &request.output {
            None => (read(request, cancel)?, None),
            Some(output) => match CopyPaths::new(&request.document, output)?.read(cancel) {
                Ok((bytes, output)) => (bytes, Some(Ok(output))),
                Err(CopyError::Document(refusal)) => return Err(unreadable(refusal)),
                Err(CopyError::Engine(failure)) => return Err(failure),
                Err(CopyError::SameFile) => (read(request, cancel)?, Some(Err(MarkRefusal::SameFile))),
                Err(CopyError::OutputExists) => (read(request, cancel)?, Some(Err(MarkRefusal::OutputExists))),
                Err(CopyError::OutputUnwritable) => (read(request, cancel)?, Some(Err(MarkRefusal::OutputUnwritable))),
            },
        };
        let cancelled = stop(cancel);
        let text = match reader.office_text(&document, &*cancelled) {
            Ok(text) => text,
            Err(refusal) => {
                cancel.check()?;
                return Err(unreadable(refusal));
            }
        };
        cancel.check()?;
        let (mut data, traced) = trace(text.paragraphs.iter().map(|paragraph| paragraph.text.as_str()));
        data.paragraphs = true;
        let output = match output {
            None => return Ok(data),
            Some(Err(reason)) => return refused(data, reason),
            Some(Ok(output)) => output,
        };
        if text.kind != Kind::Docx || request.output.as_deref().and_then(Kind::of) != Some(Kind::Docx) {
            return refused(data, MarkRefusal::NotWord);
        }
        if text.marked {
            return refused(data, MarkRefusal::AlreadyMarked);
        }
        if traced.is_empty() {
            return refused(data, MarkRefusal::NothingToMark);
        }
        let mut first = BTreeSet::new();
        let mut marks = Vec::with_capacity(traced.len());
        for found in &traced {
            let paragraph = text
                .paragraphs
                .get(found.line)
                .ok_or_else(|| error(ErrorCode::Internal))?;
            marks.push(AuthorityMark {
                paragraph: paragraph.index,
                at: found.end,
                text: found.text.clone(),
                category: found.kind.word_category(),
                first: first.insert((found.kind, found.text.to_lowercase())),
            });
        }
        // One mark per place: a later citation ending at the same byte adds nothing.
        marks.dedup_by(|later, earlier| later.paragraph == earlier.paragraph && later.at == earlier.at);
        let kinds: BTreeSet<AuthorityKind> = traced.iter().map(|found| found.kind).collect();
        let table: Vec<u8> = TABLE_ORDER
            .iter()
            .filter(|kind| kinds.contains(kind))
            .map(|kind| kind.word_category())
            .collect();
        let placed = text
            .paragraphs
            .iter()
            .any(|paragraph| paragraph.text.trim() == "[table of authorities]");
        let count = marks.len();
        let written = match reader.mark_authorities(&document, marks, table, &*cancelled) {
            Ok(written) => written,
            Err(_) => {
                cancel.check()?;
                return refused(data, MarkRefusal::Unreadable);
            }
        };
        match output.create(self.settings_path(), "mark-authorities", &written, cancel) {
            Ok(()) => {}
            Err(CopyError::Engine(failure)) => return Err(failure),
            Err(CopyError::OutputExists) => return refused(data, MarkRefusal::OutputExists),
            Err(_) => return refused(data, MarkRefusal::OutputUnwritable),
        }
        data.copy = Some(MarkedCopy::Written {
            marks: count,
            table: placed,
        });
        Ok(data)
    }
}

fn unreadable(refusal: Refusal) -> EngineError {
    match refusal {
        Refusal::Missing => error(ErrorCode::NotFound),
        Refusal::TooLarge => error(ErrorCode::ResourceLimit),
        _ => error(ErrorCode::BadInput),
    }
}

fn read(request: &crate::authorities::AuthoritiesRequest, cancel: &Cancellation) -> Result<Vec<u8>, EngineError> {
    ibis_sources::document::read(
        &request.document,
        ibis_sources::document::MAX_OFFICE_BYTES,
        stop(cancel),
    )
    .map_err(unreadable)
}

/// A document's own words.
pub(crate) struct PlainText {
    /// The lines of a text file, or the paragraphs of an office document's body.
    pub lines: Vec<String>,
    pub paragraphs: bool,
    /// What stands in an office document's notes and text boxes.
    #[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
    pub aside: Vec<String>,
}

impl Engine {
    /// A manuscript's lines, or the body paragraphs of a Word or OpenDocument
    /// file read through the document child, with its notes and text boxes.
    pub(crate) fn plain_lines(
        &self,
        path: &std::path::Path,
        max_text: u64,
        cancel: &Cancellation,
    ) -> Result<PlainText, EngineError> {
        if Kind::of(path).is_none() {
            let text = ibis_sources::document::read_text(path, max_text, stop(cancel)).map_err(unreadable)?;
            return Ok(PlainText {
                lines: text.lines().map(str::to_owned).collect(),
                paragraphs: false,
                aside: Vec::new(),
            });
        }
        let Some(reader) = &self.documents else {
            return Err(error(ErrorCode::SourceUnavailable));
        };
        let bytes = ibis_sources::document::read(path, ibis_sources::document::MAX_OFFICE_BYTES, stop(cancel))
            .map_err(unreadable)?;
        let text = reader.office_text(&bytes, &*stop(cancel));
        cancel.check()?;
        let text = text.map_err(unreadable)?;
        Ok(PlainText {
            lines: text.paragraphs.into_iter().map(|paragraph| paragraph.text).collect(),
            paragraphs: true,
            aside: text.aside,
        })
    }
}

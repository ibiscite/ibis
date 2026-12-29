//! A copy of one occurrence leaves the shelf, undo history and delivery ticket alone.
use super::*;
use ibis_core::contract::{CitationForm, Fingerprint, picking::PickerTask};

#[derive(Clone, Copy, PartialEq)]
pub(in crate::picker) enum Kind {
    Citation,
    Entry,
    Key,
    Doi,
    Link,
    OpenLink,
    OpenTime,
    CopyTime,
    Question,
    Export(&'static str),
}

#[derive(Clone, PartialEq)]
pub(in crate::picker) struct Request {
    pub kind: Kind,
    pub item: ItemRef,
    pub cite: Fingerprint,
    pub details: PickerDetails,
    pub style: String,
    pub library: known::Library,
}

impl Request {
    pub(in crate::picker) fn task(&self, session: &Session, engine: &crate::Engine) -> Option<PickerTask> {
        use Kind::*;
        if session.known.library != Some(self.library) || session.current_style().unwrap_or_default() != self.style {
            return None;
        }
        let snapshot = engine.snapshot().ok()?;
        let work = snapshot.get(&self.item)?;
        if work.fingerprints.cite != self.cite {
            return None;
        }
        let record = work.object.as_record()?;
        let text = match self.kind {
            Doi => ibis_core::identifier::record_doi(record)?,
            Link | OpenLink => crate::picker::links::link(record)?,
            CopyTime => ibis_core::identifier::shared_recording_link(record, self.details.locator.as_ref()?)?,
            OpenTime => ibis_core::identifier::recording_link(record, self.details.locator.as_ref()?)?,
            Question => crate::picker::question(record, session.language)?,
            Key => crate::picker::row(work, session.language, Default::default())?.citation_key?,
            Citation | Entry | Export(_) => {
                let row = crate::picker::row(work, session.language, Default::default())?;
                let output = match self.kind {
                    Export(id) => id,
                    _ => &self.style,
                };
                let empty = PickerDetails::default();
                let details = if self.kind == Citation { &self.details } else { &empty };
                let mut draft = crate::picker::citation_draft([(&row, details)], output, false);
                draft.output_locale.clone_from(&session.known.front.locale);
                if self.kind == Entry {
                    draft.form = CitationForm::BibliographyOnly;
                }
                let request = crate::citations::draft_request(draft).ok()?;
                let prepared = engine
                    .prepare_picker_citation(&request, None, &crate::Cancellation::default())
                    .ok()?;
                let _guard = engine.lock_picker_delivery(&prepared.items()).ok()?;
                engine.still_current(&prepared).ok()?;
                let content = prepared.result().copy_content(1)?;
                let rich = self.kind == Citation || self.kind == Entry && !session.controls.plain_references;
                return Some(PickerTask::Copy {
                    text: content.text.to_owned(),
                    html: content.html.filter(|_| rich).map(str::to_owned),
                    rtf: content.rtf.filter(|_| rich).map(str::to_owned),
                });
            }
        };
        let _guard = engine.lock_picker_delivery(std::slice::from_ref(&self.item)).ok()?;
        let latest = engine.snapshot().ok()?;
        if latest.get(&self.item)?.fingerprints.full != work.fingerprints.full {
            return None;
        }
        if matches!(self.kind, OpenLink | OpenTime) {
            Some(PickerTask::Open { uri: text, page: None })
        } else {
            Some(PickerTask::Copy {
                text,
                html: None,
                rtf: None,
            })
        }
    }
    pub(in crate::picker) fn unavailable(&self) -> &'static str {
        match self.kind {
            Kind::Entry => "picker-peek-no-entry",
            Kind::Export("selection") => "picker-selection-unavailable",
            Kind::Doi => "picker-copy-no-doi",
            Kind::Key => "picker-copy-no-key",
            Kind::OpenLink | Kind::Link => "picker-copy-no-link",
            _ => "picker-copy-missing",
        }
    }
}

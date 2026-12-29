//! The citation being built: kept between openings, and waiting for its own library.

use super::*;
use ibis_core::contract::picker::{PickerPickRequest, PickerPickResult};

impl<'a> Connection<'a> {
    pub(super) fn leave_editor(&mut self) {
        if let Some(request) = self.editor.take() {
            self.editors.cancel(&request.id);
        }
    }

    /// What was collected for an editor that never got it is the person's citation
    /// from here on. One that was waiting when the editor asked is an Undo away.
    pub(super) fn keep_editor_citation(&mut self) {
        if !self.session.has_unsent_editor_citation() {
            return;
        }
        let library = self.citing.clone();
        let waiting = self
            .waiting_citation(library.as_ref(), false)
            .map(|resume| resume.citation);
        let waiting = waiting.or_else(|| {
            let deliveries = crate::delivered::Deliveries::beside(&self.settings);
            Some(self.drafts.unsent(library.as_ref(), &deliveries)?.0)
        });
        let waiting = waiting.map(|draft| PickerDraft { waiting: None, ..draft });
        self.session.keep_editor_citation(waiting);
        self.keep();
    }

    /// One citation for a Google document, picked in the desktop picker.
    pub(super) fn pick(&mut self, request: &PickerPickRequest) -> PickerPickResult {
        match request {
            PickerPickRequest::Begin { style } => {
                self.asked = None;
                match self.editors.begin_docs(style) {
                    Ok(asked) => {
                        self.asked = Some(asked);
                        PickerPickResult::Waiting {}
                    }
                    Err(crate::cayw::Refusal::Busy) => PickerPickResult::Busy {},
                    Err(_) => PickerPickResult::Closed {},
                }
            }
            PickerPickRequest::Wait {} => {
                let result = self
                    .asked
                    .as_ref()
                    .map_or(PickerPickResult::Ended {}, editors::Asked::wait);
                if result != (PickerPickResult::Waiting {}) {
                    // The picker closes its own request once it has its receipt.
                    self.asked = None;
                }
                result
            }
            PickerPickRequest::Cancel {} => {
                self.asked = None;
                PickerPickResult::Ended {}
            }
        }
    }

    pub(super) fn end_editor_delivery(&mut self) {
        self.leave_editor();
        let loaded = self.owner().view();
        let defaults = settings::Settings::default();
        let scope = crate::picker::format_scope::for_destination(loaded.cites().unwrap_or(&defaults), None, None);
        self.engine.citations().invalidate(SessionId::PICKER);
        self.session.end_editor(scope);
    }

    /// A citation belongs to the library it was collected in. The one from before waits there with its
    /// pages and order, and `library` starts with its own and an empty search.
    pub(super) fn switch_citation(&mut self, library: Option<settings::LibrarySetting>) {
        let before = std::mem::replace(&mut self.citing, library);
        self.put_citation_away(before);
        self.session.forget_search();
    }

    /// The citation of `library` waits there, also while an editor asks for one of its own.
    pub(super) fn put_citation_away(&mut self, library: Option<settings::LibrarySetting>) {
        // One whose library is still being read waits in that opening.
        let citation = match self.loading.as_mut().and_then(|loading| loading.opening.as_mut()) {
            Some(_) => None,
            None if self.session.keeps_draft() => self.session.take_resume(true),
            None => None,
        };
        self.citation_waits(library, citation);
    }

    pub(super) fn citation_waits(&mut self, library: Option<settings::LibrarySetting>, citation: Option<PickerResume>) {
        let Some(resume) = citation.filter(|resume| !resume.citation.is_empty()) else {
            return;
        };
        let since = SystemTime::now() - resume.dismissed_for.unwrap_or_default();
        self.waiting.retain(|(waits_for, ..)| *waits_for != library);
        self.waiting.push((library, resume, since));
    }

    /// The citation collected in `library` is in a document, or may be. Another library can be open by the
    /// time a slow insertion answers, and that one's citation stays.
    pub(super) fn citation_left(&mut self, library: Option<settings::LibrarySetting>, corrected: bool) {
        if library == self.citing {
            self.session.delivery_closed();
            self.keep();
            return;
        }
        if corrected {
            return;
        }
        self.waiting.retain(|(waits_for, ..)| *waits_for != library);
        if !self.memory_only_draft {
            let _ = self.drafts.save(library.as_ref(), &PickerDraft::default());
        }
    }

    pub(super) fn waiting_citation(
        &mut self,
        library: Option<&settings::LibrarySetting>,
        fresh: bool,
    ) -> Option<PickerResume> {
        let place = self
            .waiting
            .iter()
            .position(|(waits_for, ..)| waits_for.as_ref() == library)?;
        let (_, resume, since) = self.waiting.remove(place);
        let age = since
            .elapsed()
            .ok()
            .filter(|age| *age < crate::picker::DRAFT_KEPT_FOR)?;
        Some(PickerResume {
            citation: resume.citation,
            destination: resume.destination,
            dismissed_for: fresh.then_some(age),
            ..PickerResume::default()
        })
    }

    /// Save the citation when it changed, for an engine that takes over.
    /// Nothing is kept while recent citations are off, and a
    /// file that cannot be written costs only that.
    pub(super) fn keep(&mut self) {
        if self.runner.is_some() {
            return;
        }
        if self.memory_only_draft
            || self.loading.is_some()
            || !self.session.keeps_draft()
            || self.session.has_prepared_reference_list()
        {
            return;
        }
        let enabled = self.history().enabled(&self.settings);
        let draft = if enabled {
            self.session.saved_draft()
        } else {
            PickerDraft::default()
        };
        let current = self.saved.as_ref().is_some_and(|(saved, at)| {
            *saved == draft && (draft.is_empty() || at.elapsed() < crate::picker::DRAFT_KEPT_FOR / 2)
        });
        if !current {
            // A citation that wasn't written is tried again at the next turn.
            let written = if enabled {
                self.drafts.save(self.citing.as_ref(), &draft)
            } else {
                self.drafts.clear()
            };
            self.saved = written.is_ok().then(|| (draft, Instant::now()));
        }
    }
}

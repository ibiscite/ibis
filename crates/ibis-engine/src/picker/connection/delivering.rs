//! Handing the citation over, and writing down that it arrived.

use super::*;

/// Snapshot the target at grant time. Re-entry can change the picker
/// before a held write finishes, and an uncertain write is not a success.
pub(super) struct Delivered {
    /// The library its citation was collected in.
    pub(super) library: Option<settings::LibrarySetting>,
    /// It changed one of the document's. The collected one still waits.
    pub(super) corrected: bool,
    pub(super) items: Vec<ItemRef>,
    pub(super) epoch: Arc<u64>,
    pub(super) capture: Option<CitationCapture>,
    pub(super) citation: Option<(PickerDraft, Option<SystemCitation>, Option<SystemCitation>)>,
    pub(super) reference_list: Option<(crate::picker::reference_list::AppReferenceList, Arc<()>)>,
    pub(super) target: Option<AppId>,
    pub(super) identity: Option<String>,
    pub(super) name: Option<String>,
    pub(super) document: Option<PickerHistoryDocument>,
    pub(super) owed: Option<crate::additions::Owed>,
}

impl<'a> Connection<'a> {
    /// Whole or not at all: never while the library could not be opened. That
    /// it is the one Settings choose is asked when the file is written.
    pub(super) fn keep_bib(&self) {
        let Some(file) = self.owner().view().settings.device.kept_bib.clone() else {
            return;
        };
        let whole = match &self.selection {
            Some(selection) => !selection.explicit,
            None => false,
        };
        if whole
            && self.retained_failure.is_none()
            && let Some(looked) = self.looked_at_source()
        {
            let (selection, settings, kept) = (self.selection.clone(), self.settings.clone(), file.clone());
            let chosen = move || {
                let saved = settings::load(&settings);
                saved.cites().is_ok_and(|saved| {
                    saved.device.kept_bib.as_ref() == Some(&kept)
                        && match &selection {
                            Some(selection) => selection.is_chosen(saved),
                            None => saved.chosen().is_none(),
                        }
                })
            };
            crate::kept::check(&self.engine, &file, looked, Box::new(chosen));
        }
    }

    pub(super) fn record_write(&self, outcome: crate::write::WriteOutcome) -> Result<(), EngineError> {
        crate::delivered::Deliveries::beside(&self.settings)
            .record(outcome, true)
            .map_err(|_| ErrorCode::SourceUnavailable)?;
        Ok(())
    }

    pub(super) fn record_delivery(&mut self, mut delivered: Delivered) {
        let settings = self.settings.clone();
        if delivered.citation.is_some()
            && !delivered
                .items
                .iter()
                .any(|item| item.library == crate::online::lookup_library())
        {
            let context = crate::recents::learning::Context {
                app: delivered.target.as_ref(),
                document: delivered.document.as_ref().map(|doc| doc.identity.as_str()),
                shelf: &[],
            };
            let _ = crate::recents::learning::record(&settings, context, &delivered.items);
            self.session.has_last_citation = self.history().record(&settings, &mut delivered);
        }
        if let Some(app) = &delivered.target {
            crate::grants::Grants::beside(&settings).remember(
                app,
                delivered.identity.as_deref(),
                delivered.name.as_deref(),
            );
        }
        let _ = self.owner().change(|saved| {
            let surprises = saved.portable.small_surprises();
            let delights = saved.device.delights.get_or_insert_default();
            delights.paste_count = delights.paste_count.saturating_add(1);
            if surprises && matches!(delights.paste_count, 1 | 10 | 100 | 1_000 | 10_000) {
                delights.citation_milestone = Some(delights.paste_count);
            }
            Ok::<_, settings::SettingsError>(())
        });
    }
}

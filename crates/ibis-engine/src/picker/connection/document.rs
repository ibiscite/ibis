//! A manuscript chosen in a file dialog can suggest a library. A window
//! title, history identity or editor request grants no such access.
use super::*;
use crate::chosen::Chosen;
use ibis_core::contract::TextKind;
use ibis_core::contract::settings::WritingPlace;

/// Keep the path and the exact document behind the row in the engine.
#[derive(PartialEq, Eq)]
pub(in crate::picker) struct DocumentLibrary {
    document: Chosen,
    fingerprint: Fingerprint,
    pub(super) file: PathBuf,
    pub(super) format: &'static str,
}

impl DocumentLibrary {
    fn identity(&self) -> (Fingerprint, Fingerprint) {
        let digest = |path: &Path| Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes());
        (digest(&self.document), digest(&self.file))
    }

    fn resolve(document: Chosen, cancel: &Cancellation) -> Option<Self> {
        let format = match TextKind::of(&document)? {
            TextKind::Latex => settings::declaration::key_format(WritingPlace::Latex)?,
            TextKind::Markdown | TextKind::Quarto => settings::declaration::key_format(WritingPlace::Markdown)?,
            TextKind::Typst => "typst",
        };
        let (file, fingerprint) = crate::service::document::sibling_bibliography(&document, cancel)?;
        Some(Self {
            document,
            fingerprint,
            file,
            format,
        })
    }

    fn current(&self, cancel: &Cancellation) -> bool {
        Self::resolve(self.document.clone(), cancel).as_ref() == Some(self)
    }

    pub(super) fn draft_notice(&self, language: Language) -> String {
        crate::catalogue::say(
            language,
            "picker-manuscript-draft",
            &[
                ("library", &crate::project_name(&self.file)),
                ("document", &crate::project_name(&self.document)),
            ],
        )
    }

    fn card(&self, language: Language, saved: &settings::Settings) -> Option<PickerSuggestion> {
        let library = crate::project_name(&self.file);
        let document = self.document.file_name()?.to_str()?;
        if document.contains(ibis_core::model::is_hidden) || document.contains(char::is_control) {
            return None;
        }
        let again = saved.device.document_libraries.contains(&self.identity());
        let label = if again {
            "picker-manuscript-again"
        } else {
            "picker-manuscript-offer"
        };
        let excerpt = crate::catalogue::say(language, label, &[("library", &library), ("document", document)]);
        let output = crate::outputs::find(self.format)?;
        Some(PickerSuggestion {
            kind: PickerSuggestionKind::DocumentLibrary,
            item: None,
            title: library,
            excerpt,
            page: None,
            citation: Some(crate::picker::output_name(&output, language)),
            action_label: crate::catalogue::say(language, "picker-manuscript-use", &[]),
        })
    }
}

impl Connection<'_> {
    fn document_scope_is_current(&self, saved: &settings::Settings) -> bool {
        self.session.scope().is_some_and(|scope| {
            scope.project.is_none()
                && crate::picker::scope_is_current(scope, Some(saved), self.target.as_ref(), self.site.as_ref())
        })
    }

    fn allows_document(&self, saved: &settings::Settings) -> bool {
        self.session.can_offer_document()
            && self.practice.is_none()
            && self.citing.as_ref() == self.source()
            && !self.selection.as_ref().is_some_and(|selection| selection.explicit)
            && saved.chosen() == self.source()
            && self.document_scope_is_current(saved)
    }

    fn document_problem(&mut self, label: &str) -> PickerState {
        self.session
            .set_document_remark(crate::catalogue::say(self.language, label, &[]));
        self.session.state(&self.engine)
    }

    pub(super) fn offer_document(&mut self, path: &Path) -> PickerState {
        self.session.clear_suggestion();
        let loaded = settings::load_at_once(&self.settings);
        let offer = loaded.cites().ok().and_then(|saved| {
            if !self.allows_document(saved) || !path.is_absolute() || TextKind::of(path).is_none() {
                return None;
            }
            let document = crate::chosen::file(path).ok()?;
            let offer = DocumentLibrary::resolve(document, &Cancellation::default())?;
            let card = offer.card(self.language, saved)?;
            Some((offer, card))
        });
        let Some((offer, card)) = offer else {
            return self.document_problem("picker-manuscript-missing");
        };
        self.session.offer_document(offer, card);
        self.session.state(&self.engine)
    }

    /// Validate in a fresh engine. A failed read never replaces the library
    /// or its draft. Only the native reopen following this press can take it.
    pub(super) fn use_document_library(&mut self, shown: u64) -> PickerState {
        let Some(offer) = self.session.take_document(shown) else {
            return self.session.state(&self.engine);
        };
        let cancel = Cancellation::default();
        if !settings::load_at_once(&self.settings)
            .cites()
            .is_ok_and(|saved| self.allows_document(saved))
            || !offer.current(&cancel)
        {
            return self.document_problem("picker-manuscript-changed");
        }
        let session = self.services.checks.session(Some(Selection::file(offer.file.clone())));
        let read = (self.services.engine)()
            .and_then(|engine| session.load(engine.with_online_settings(self.settings.clone()), false, &cancel));
        let Ok(read) = read else {
            return self.document_problem("picker-manuscript-unavailable");
        };
        if !read.engine.reads_current_files() || !offer.current(&cancel) {
            return self.document_problem("picker-manuscript-changed");
        }
        self.pending_document = Some((offer, read));
        let mut state = self.session.state(&self.engine);
        state.effect = Some(PickerEffect::ReopenLibrary {});
        state
    }

    pub(super) fn reopen_document(
        &mut self,
        request: &PickerOpenRequest,
        saved: Option<&settings::Settings>,
        correcting: bool,
    ) -> Option<(DocumentLibrary, Option<library::Loaded>)> {
        let pending = self.pending_document.take();
        if pending.is_none() && (!request.reload || self.active_document.is_none()) {
            return None;
        }
        if correcting
            || request.file.is_some()
            || request.editor.is_some()
            || request.summoned != Some(false)
            || !request.resume
            || request.presentation.as_ref().is_some_and(|shown| shown.word_pane)
            || request.history_document != self.history_document
            || request.identity != self.target_identity
            || crate::picker::open_destination(request) != self.target
            || crate::picker::open_site(request) != self.site
        {
            return None;
        }
        if request.reload {
            // The author may have written more since confirmation. Only an
            // explicit reload of the same target can continue that choice.
            let active = self.active_document.as_ref()?;
            if !self.session.can_reload_document() || !self.document_scope_is_current(saved?) {
                return None;
            }
            let current = DocumentLibrary::resolve(active.document.clone(), &Cancellation::default())?;
            return (current.file == active.file && current.format == active.format).then_some((current, None));
        }
        let (offer, read) = pending?;
        if !self.allows_document(saved?)
            || !offer.current(&Cancellation::default())
            || !read.engine.reads_current_files()
        {
            return None;
        }
        self.owner()
            .change(|saved| {
                if !self.allows_document(saved) {
                    return Err(settings::SettingsError::Changed);
                }
                let identity = offer.identity();
                let recent = &mut saved.device.document_libraries;
                recent.retain(|(document, _)| document != &identity.0);
                recent.insert(0, identity);
                recent.truncate(32);
                Ok(())
            })
            .ok()?;
        Some((offer, Some(read)))
    }
}

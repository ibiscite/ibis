//! The file dialog establishes a choice. A foreground file URL can only
//! suggest the same pair again, never establish a new one.
use super::*;
use crate::chosen::Chosen;
use ibis_core::contract::TextKind;
use ibis_core::contract::settings::WritingPlace;
use ibis_os::file_io::{Pool, Scope};

fn digest(path: &Path) -> Fingerprint {
    Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes())
}

/// Check the spelling before URL parsing can normalize it. In particular,
/// never resolve a path or follow a link in order to find a remembered file.
pub(super) fn foreground_document(
    request: &mut PickerOpenRequest,
    saved: Option<&settings::Settings>,
) -> Option<(Chosen, Fingerprint)> {
    let presentation = request.presentation.as_mut()?;
    let raw = presentation.foreground_document.take()?;
    if presentation.word_pane
        || request.summoned != Some(true)
        || request.reload
        || request.editor.is_some()
        || request.writer_token.is_some()
        || request.file.is_some()
        || request.site.is_some()
        || ibis_core::destination::is_browser(&crate::picker::open_destination(request)?)
    {
        return None;
    }
    let saved = saved.filter(|saved| saved.portable.recent_citations())?;
    let recent = &saved.device.document_libraries;
    let path = raw.strip_prefix("file:///")?;
    if recent.is_empty() || path.len() > 16 * 1024 || path.contains(['?', '#', ' ']) || path.contains(char::is_control)
    {
        return None;
    }
    for segment in path.split('/') {
        if segment.split('%').skip(1).any(|escape| {
            !escape
                .as_bytes()
                .get(..2)
                .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
        }) {
            return None;
        }
        let name = percent_encoding::percent_decode_str(segment).decode_utf8().ok()?;
        if matches!(&*name, "" | "." | "..") || name.contains(['/', '\\']) || name.contains(char::is_control) {
            return None;
        }
    }
    let path = url::Url::parse(&raw).ok()?.to_file_path().ok()?;
    TextKind::of(&path)?;
    let id = digest(&path);
    let (_, approved) = recent.iter().find(|(known, _)| *known == id)?;
    Some((Chosen::saved(&path), approved.clone()))
}

/// Keep the path and the exact document behind the row in the engine.
#[derive(PartialEq, Eq)]
pub(in crate::picker) struct DocumentLibrary {
    document: Chosen,
    fingerprint: Fingerprint,
    pub(in crate::picker) foreground: bool,
    pub(super) file: PathBuf,
    pub(super) format: &'static str,
}

impl DocumentLibrary {
    fn identity(&self) -> (Fingerprint, Fingerprint) {
        (digest(&self.document), digest(&self.file))
    }

    fn format_for(document: &Path) -> Option<&'static str> {
        match TextKind::of(document)? {
            TextKind::Latex => settings::declaration::key_format(WritingPlace::Latex),
            TextKind::Markdown | TextKind::Quarto => settings::declaration::key_format(WritingPlace::Markdown),
            TextKind::Typst => Some("typst"),
        }
    }

    fn resolve(document: Chosen, expected: Option<&Fingerprint>, cancel: &Cancellation) -> Option<Self> {
        let format = Self::format_for(&document)?;
        let (file, fingerprint) = crate::service::document::sibling_bibliography(&document, cancel)?;
        if expected.is_some_and(|approved| digest(&file) != *approved) {
            return None;
        }
        // Check the approved sibling through a local, no-follow handle.
        // No bibliography bytes are read until Use Library.
        let stop = cancel.clone();
        ibis_sources::zotero_local::closed::with_local_file(
            &file,
            Arc::new(move || stop.is_cancelled()),
            Duration::from_secs(1),
            |_| (),
        )
        .ok()??;
        Some(Self {
            document,
            fingerprint,
            foreground: expected.is_some(),
            file,
            format,
        })
    }

    fn permitted(&self, saved: &settings::Settings) -> bool {
        !self.foreground || self.remembered(saved)
    }

    fn remembered(&self, saved: &settings::Settings) -> bool {
        saved.portable.recent_citations() && saved.device.document_libraries.contains(&self.identity())
    }

    fn recheck(&self, cancel: &Cancellation) -> Option<Self> {
        let mut current = Self::resolve(self.document.clone(), Some(&digest(&self.file)), cancel)?;
        current.foreground = self.foreground;
        Some(current)
    }

    fn current(&self, cancel: &Cancellation) -> bool {
        self.recheck(cancel).as_ref() == Some(self)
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

    fn card(&self, language: Language, again: bool) -> Option<PickerSuggestion> {
        let library = crate::project_name(&self.file);
        let document = self.document.file_name()?.to_str()?;
        if document.contains(ibis_core::model::is_hidden) || document.contains(char::is_control) {
            return None;
        }
        let label = if again {
            "picker-manuscript-again"
        } else {
            "picker-manuscript-offer"
        };
        let excerpt = crate::catalogue::say(language, label, &[("library", &library), ("document", document)]);
        let output = crate::outputs::find(self.format)?;
        Some(PickerSuggestion {
            offer: crate::picker::next_offer(),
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

    pub(super) fn offer_foreground(
        &mut self,
        (document, approved): (Chosen, Fingerprint),
        saved: &settings::Settings,
    ) -> bool {
        if self.session.has_draft()
            || !self.allows_document(saved)
            || !saved.portable.recent_citations()
            || !saved
                .device
                .document_libraries
                .contains(&(digest(&document), approved.clone()))
        {
            return false;
        }
        // The two saved fingerprints already tell us when nothing would change.
        if matches!(self.source(), Some(settings::LibrarySetting::Bibtex(path)) if digest(path) == approved)
            && self.session.format().as_deref() == DocumentLibrary::format_for(&document)
        {
            return false;
        }

        let language = self.language;
        let background = self.session.wake.is_some();
        let read = move |cancel: &Cancellation| {
            // Bound the whole operation, including parsing. A stalled read keeps
            // its slot, and another opening never waits for one to be free.
            static READS: OnceLock<Pool> = OnceLock::new();
            let budget = if background {
                Duration::from_secs(3)
            } else {
                Duration::from_millis(100)
            };
            let worker = cancel.within(budget);
            let stopped = || cancel.is_cancelled();
            let scope = Scope::new(&stopped, budget);
            let offer = READS
                .get_or_init(|| Pool::new(2, 0))
                .run(&scope, Admission::Immediate, move || {
                    DocumentLibrary::resolve(document, Some(&approved), &worker)
                })
                .ok()??;
            let card = offer.card(language, true)?;
            Some((offer, card))
        };
        if background {
            return self.session.read_document(read);
        }
        // Without a change stream the opening is the only chance to show the row.
        let Some((offer, card)) = read(&Cancellation::default()) else {
            return false;
        };
        self.session.offer_document(offer, card);
        true
    }

    pub(super) fn offer_document(&mut self, path: &Path) -> PickerState {
        self.session.clear_suggestion();
        let loaded = settings::load_at_once(&self.settings);
        let offer = loaded.cites().ok().and_then(|saved| {
            if !self.allows_document(saved) || !path.is_absolute() || TextKind::of(path).is_none() {
                return None;
            }
            let document = crate::chosen::file(path).ok()?;
            let offer = DocumentLibrary::resolve(document, None, &Cancellation::default())?;
            let card = offer.card(self.language, offer.remembered(saved))?;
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
            .is_ok_and(|saved| self.allows_document(saved) && offer.permitted(saved))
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
            let current = active.recheck(&Cancellation::default())?;
            return (current.file == active.file && current.format == active.format).then_some((current, None));
        }
        let (offer, read) = pending?;
        if !self.allows_document(saved?)
            || !offer.permitted(saved?)
            || !offer.current(&Cancellation::default())
            || !read.engine.reads_current_files()
        {
            return None;
        }
        self.owner()
            .change(|saved| {
                if !self.allows_document(saved) || !offer.permitted(saved) {
                    return Err(settings::SettingsError::Changed);
                }
                if !saved.portable.recent_citations() {
                    return Ok(());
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

//! Opening the picker: what the shell asks for, and the first screen it gets.

use super::*;

/// What an opening asked for that waits for its library.
#[derive(Default)]
pub(super) struct Opening {
    pub(super) language: Language,
    pub(super) presentation: Option<PickerPresentation>,
    pub(super) reload: bool,
    pub(super) restore: bool,
    pub(super) continuing: bool,
}

impl<'a> Connection<'a> {
    /// What Settings may say about the library this connection read last.
    pub(super) fn opened(&self) -> Option<settings::native::Opened<'_>> {
        use settings::native::Opened;
        // The open library's live count outlasts an earlier check of the same library.
        let checked = self
            .checked
            .as_ref()
            .filter(|(library, _)| Some(library) != self.source());
        match checked {
            Some((library, Ok(references))) => Some(Opened::Ready {
                library,
                references: *references,
            }),
            Some((library, Err(reason))) => Some(Opened::Failed {
                library,
                reason: *reason,
            }),
            None => {
                let library = self.source()?;
                let (snapshot, _) = self.engine.health().ok()?;
                let references = crate::health::counts(&snapshot).values().sum();
                Some(Opened::Ready { library, references })
            }
        }
    }

    pub(super) fn open(&mut self, request: PickerOpenRequest) -> Result<PickerOpenResult, EngineError> {
        // Writer asks for its citations in the picker itself, never in a pane or for an editor.
        let pane = request.presentation.as_ref().is_some_and(|shown| shown.word_pane);
        let asked = (request.writer_token.is_none() && request.editor.is_none() && !pane && !self.memory_only_draft)
            .then(crate::libreoffice::asked)
            .flatten();
        self.open_on(request, asked)
    }

    pub(super) fn opening_paste_refusal(&self, enabled: bool) -> Option<CopyReason> {
        if self.editor.is_some() {
            return None;
        }
        delivery::opening_refusal(
            &self.settings,
            crate::SYSTEM,
            self.target.as_ref().map(|app| (app, self.target_identity.as_deref())),
            enabled,
            self.access.permits_paste(),
        )
    }

    /// Answer an opening from what its library read found: the session
    /// opened over it, or over the library still loading. What waits for
    /// the library (a resumed draft, the reference list, a milestone) waits
    /// in `opening` until it is read.
    pub(super) fn finish_open(
        &mut self,
        source: Option<&settings::LibrarySetting>,
        library: Library,
        opening: &mut Opening,
        completing: Option<u64>,
    ) -> PickerOpenResult {
        let ready = source.is_some() && matches!(library, Library::Read(None));
        let revision = completing.unwrap_or_else(crate::picker::next_offer);
        let mut result = crate::picker::open_result(
            &self.settings,
            crate::picker::Destination::App {
                app: self.target.as_ref(),
                site: self.site.as_ref(),
            },
            source,
            library,
            opening.language,
            revision,
        );
        if let Some(failure) = self.retained_failure {
            result
                .status
                .push(crate::picker::refresh_failed(self.language, failure.reason));
        }
        if completing.is_none() {
            self.start_picker(opening, &result);
        } else if let Some(runner) = &mut self.runner {
            runner.status = result.status.clone();
        }
        self.library_for_picker(ready);
        result
    }

    /// Speak `language` from here on. A shell that named its language in
    /// `picker/hello` keeps it: a request for another is a mistake in the shell.
    pub(super) fn speak_as(&mut self, language: Language) -> Result<crate::catalogue::Speaking, EngineError> {
        if self.greeted && language != self.language {
            return Err(ErrorCode::Usage.into());
        }
        self.language = language;
        Ok(crate::catalogue::speak(language))
    }

    pub(super) fn open_practice(
        &mut self,
        request: PickerPracticeOpenRequest,
    ) -> Result<PickerPracticeResult, EngineError> {
        self.leave_editor();
        self.session.clear_suggestion();
        let _speaking = self.speak_as(request.language)?;
        let choices = settings::load(&self.settings)
            .cites()
            .map(|saved| saved.portable.picker_choices())
            .unwrap_or_default();
        let (practice, result) = PickerPractice::open(request.language, request.words, request.output, choices)?;
        self.stop_loading();
        self.engine.citations().invalidate(SessionId::PICKER);
        self.home.clear();
        self.practice = Some(practice);
        Ok(result)
    }
}

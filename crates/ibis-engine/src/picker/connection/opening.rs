//! Opening the picker: what the shell asks for, and the first screen it gets.

use super::*;

/// What an opening asked for that waits for its library.
#[derive(Default)]
pub(super) struct Opening {
    pub(super) suggested: Option<document::Manuscript>,
    pub(super) manuscript: Option<document::Manuscript>,
    pub(super) language: Language,
    pub(super) writer_change: Option<crate::Asked>,
    pub(super) presentation: Option<PickerPresentation>,
    pub(super) reload: bool,
    pub(super) restore: bool,
    pub(super) continuing: bool,
    pub(super) app_run: Option<String>,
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
        let asked = (request.writer_token.is_none()
            && request.editor.is_none()
            && !pane
            && request.practice.is_none()
            && request.choose.is_none()
            && !request.reload
            && request.presentation.as_ref().is_none_or(|p| p.document.is_none())
            && super::super::open_destination(&request)
                .as_ref()
                .is_none_or(delivery::is_writer))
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
            self.editor.as_ref().map_or(
                crate::picker::Destination::App {
                    app: self.target.as_ref(),
                    site: self.site.as_ref(),
                },
                crate::picker::Destination::Editor,
            ),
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
}

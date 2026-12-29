//! Opening the picker: what the shell asks for, and the first screen it gets.

use super::*;

/// What an opening asked for that waits for its library.
#[derive(Default)]
pub(super) struct Opening {
    pub(super) language: Language,
    pub(super) foreground: Option<(crate::chosen::Chosen, Option<Fingerprint>)>,
    pub(super) document_notice: Option<String>,
    pub(super) presentation: Option<PickerPresentation>,
    pub(super) reload: bool,
    pub(super) fresh: bool,
    pub(super) resume: Option<PickerResume>,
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
        let read = library;
        let loading = matches!(read, Library::Loading);
        let degraded = if loading { None } else { self.retained_failure };
        let saved = settings::load(&self.settings);
        let history = self.history();
        history.picked.library(source);
        self.session.shown_works = history.picked.clone();
        if self._history_files.is_none() {
            history.dirty.store(true, Ordering::Release);
        }
        self.session.has_last_citation = history.last(&self.settings).is_some();
        let app = self.target.as_ref().map(AppId::normalized);
        let list = history.refs.lock();
        let recent = list.ids(app.as_deref());
        let cited_in = DocumentScope::of(app.as_deref(), self.history_document.as_ref());
        let cited = list.cited(cited_in.as_ref());
        let epoch = list.epoch();
        drop(list);
        let editor = self.editor.clone();
        let reference_list = opening
            .app_run
            .as_deref()
            .filter(|_| editor.is_none() && !loading)
            .and_then(|run| history.app_runs.open(run, self.target.as_ref()));
        let corrects = opening
            .resume
            .as_ref()
            .is_some_and(|resume| resume.correcting.is_some());
        let resume = if loading {
            opening.resume.as_ref().map(PickerResume::while_loading)
        } else {
            opening.resume.take()
        };
        let mut unread = None;
        // Each opening reads what settings choose for the picker.
        let choices = saved
            .cites()
            .map(|saved| saved.portable.picker_choices())
            .unwrap_or_default();
        self.session.set_choices(&self.engine, choices);
        let refusal = self.opening_paste_refusal(saved.cites().is_ok_and(|saved| saved.portable.paste()));
        let writer_ready = saved
            .cites()
            .is_ok_and(|saved| delivery::writer_ready(self.target.as_ref(), saved.portable.paste))
            || corrects && crate::libreoffice::ready();
        if writer_ready && completing.is_none() {
            crate::libreoffice::warm();
        }
        let language = opening.language;
        let presentation = opening.presentation.clone().unwrap_or_default();
        let history_document = self.history_document.clone();
        let explicit = self.selection.as_ref().is_some_and(|selection| selection.explicit);
        // Only confirmation applies the suggested format. A reload keeps
        // the current choice, including a return to the saved default.
        let document_format = if opening.reload {
            self.session.document_format()
        } else {
            let chosen = self.active_document.as_ref().map(|document| document.format.to_owned());
            chosen.or_else(|| self.writer_style.clone())
        }
        .filter(|_| self.active_document.is_some() || self.writer_style.is_some());
        let (session, engine) = (&mut self.session, &self.engine);
        let mut result = crate::picker::open_result(
            &self.settings,
            editor.as_ref().map_or(
                crate::picker::Destination::App {
                    app: self.target.as_ref(),
                    site: self.site.as_ref(),
                },
                crate::picker::Destination::Editor,
            ),
            source,
            read,
            language,
            |scope, mut pending| {
                pending.paste_refusal = refusal;
                pending.writer_ready = writer_ready;
                pending.writer_binding = self.writer_binding.clone();
                pending.corrects = corrects;
                pending.history_document = history_document;
                pending.document_format = document_format;
                pending.explicit_library = explicit;
                pending.cited = cited;
                pending.cited_in = cited_in;
                pending.history_epoch = epoch;
                pending.presentation = presentation;
                if let Some(failure) = degraded {
                    pending.problem = Some(crate::picker::refresh_failed(language, failure.reason));
                }
                let ready = pending.ready();
                pending.reference_list = reference_list;
                // A library that cannot be read empties no citation.
                let resume = if ready || loading {
                    resume
                } else {
                    unread = resume;
                    None
                };
                if completing.is_some() {
                    session.complete_library(engine, pending, resume)
                } else {
                    session.open(engine, pending, scope.clone(), recent, language, resume)
                }
            },
        );
        self.citation_waits(self.citing.clone(), unread);
        if let Some(revision) = completing {
            result.revision = revision;
        } else {
            self.learn_project();
        }
        if !loading {
            self.engine.words_unread(None); // Read beside the opening, so the first search has them.
        }
        // Wherever the library was switched, the picker that opens on it says so and can undo it.
        if completing.is_none()
            && !self.session.word_pane()
            && let Ok(saved) = saved.cites()
            && saved.portable.library.as_ref() == source
            && let Some(undo) = self.owner().library_undo(saved)
        {
            self.session.set_library_undo(undo);
        }
        let ready = result
            .libraries
            .iter()
            .any(|library| library.condition == PickerLibraryCondition::Ready);
        // A ready opening writes what it holds, so a restored citation is as
        // fresh as its opening; one still loading leaves the file alone.
        self.saved = (!ready).then(|| (PickerDraft::default(), Instant::now()));
        if ready {
            if opening.reload && degraded.is_none() && !self.session.undoes_library() {
                self.session.set_remark(crate::catalogue::say(
                    self.language,
                    "library-reloaded",
                    &[(
                        "name",
                        &crate::picker::actions::library_display_name(
                            result.libraries[0].kind,
                            &result.libraries[0].name,
                        ),
                    )],
                ));
            } else if opening.fresh && degraded.is_none() {
                self.milestone();
            }
            self.keep();
        }
        if let Some(message) = &opening.document_notice {
            self.session.set_document_remark(message.clone());
        }
        self.session.assistant_notice = self.assistant_notice();
        self.show_project_reference();
        let offered = !loading
            && !opening.reload
            && result.state.deliver.is_none()
            && opening
                .foreground
                .take()
                .zip(saved.cites().ok())
                .is_some_and(|(document, saved)| self.offer_foreground(document, saved));
        if offered
            || self.session.has_remark()
            || self.session.undoes_library()
            || self.session.assistant_notice.is_some()
            || self.session.project_reference.is_some()
        {
            let mut refreshed = self.session.state(&self.engine);
            refreshed.deliver = result.state.deliver.take();
            refreshed.query_set = result.state.query_set;
            result.state = refreshed;
        }
        // Over Zotero, or in the Word pane, the picker offers what was just
        // highlighted in Zotero's reader. The pane cites it in the document's
        // own style, so its card holds no format and no citation text.
        let word_pane = self.session.word_pane();
        if ready
            && !offered
            && matches!(self.source(), Some(settings::LibrarySetting::Zotero(_)))
            && let Some(target) = self
                .target
                .as_ref()
                .filter(|app| word_pane || ibis_core::destination::finds_in_app(app))
            && let Ok(saved) = saved.cites()
        {
            let format = if word_pane {
                None
            } else {
                let history = self.history();
                let last = history
                    .refs
                    .lock()
                    .apps()
                    .map(|id| AppId {
                        system: target.system,
                        id: id.into(),
                    })
                    .find(|app| !ibis_core::destination::finds_in_app(app));
                crate::format::choose(saved, last.as_ref()).id
            };
            let change = self
                .changes
                .as_ref()
                .filter(|_| word_pane)
                .map(|s| (Arc::downgrade(s), result.revision));
            result.state.suggestion_pending = self.session.read_suggestion(&self.engine, format, change);
        }
        self.session
            .announcements
            .update(&mut result.state, Change::Refresh, language);
        result
    }

    fn milestone(&mut self) {
        let references = self.engine.health().ok().map_or(0, |(_, libraries)| {
            libraries.iter().map(|library| library.objects).sum()
        });
        let milestone = [
            (10_000, "delight-library10000"),
            (1_000, "delight-library1000"),
            (100, "delight-library100"),
        ]
        .into_iter()
        .find(|(threshold, _)| references >= *threshold);
        let Ok((_, remark)) = self.owner().change(|saved| {
            if !saved.portable.small_surprises() {
                return Ok::<_, settings::SettingsError>(None);
            }
            if let Some(count) = saved
                .device
                .delights
                .as_mut()
                .and_then(|delights| delights.citation_milestone.take())
            {
                return Ok(crate::catalogue::count_in(
                    self.language,
                    "delight-citation",
                    count as usize,
                ));
            }
            let Some((threshold, id)) = milestone else {
                return Ok(None);
            };
            let delights = saved.device.delights.get_or_insert_default();
            if threshold <= delights.library_milestone {
                return Ok(None);
            }
            delights.library_milestone = threshold;
            Ok(Some(crate::catalogue::say(self.language, id, &[])))
        }) else {
            return;
        };
        if let Some(text) = remark {
            self.session.set_remark(text);
        }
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

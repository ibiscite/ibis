//! What a person does in the open picker: choosing, answering a notice, changing the format.

use super::*;

impl<'a> Connection<'a> {
    pub(super) fn act_announced(&mut self, intent: PickerIntent) -> Result<PickerState, EngineError> {
        self.session.after_refusal(&intent)?;
        let change = Change::from(&intent);
        let chooses = PickerSession::chooses_rows(&intent);
        let answer = self.act(intent);
        if chooses {
            self.session.refused = answer.as_ref().err().copied();
        }
        let mut state = answer?;
        self.session.announcements.update(&mut state, change, self.language);
        Ok(state)
    }

    pub(super) fn act(&mut self, intent: PickerIntent) -> Result<PickerState, EngineError> {
        // Some connection-owned intents never reach the session.
        let before = self.session.observe_input(&intent);
        let mut state = self.apply_intent(intent)?;
        state.query_set = before.is_some_and(|text| text != state.query);
        Ok(state)
    }

    /// The citation at the cursor of Word. It is read while the picker opens, so it can
    /// arrive before the library does.
    fn citation_here(&mut self, citation: &str) -> Result<PickerState, EngineError> {
        let asked = serde_json::from_str(citation).map_err(|_| ErrorCode::BadInput)?;
        if self.loading.as_ref().is_some_and(|loading| loading.opening.is_some()) {
            self.here = Some(Here::Citation(asked));
        } else {
            self.session.citation_here(&self.engine, asked);
        }
        Ok(self.session.state(&self.engine))
    }

    /// The same for the line around the cursor of another app.
    fn text_here(&mut self, before: String, after: String) -> PickerState {
        if self.loading.as_ref().is_some_and(|loading| loading.opening.is_some()) {
            self.here = Some(Here::Line(before, after));
        } else {
            self.session.text_here(&self.engine, &before, &after);
        }
        self.session.state(&self.engine)
    }

    fn apply_intent(&mut self, intent: PickerIntent) -> Result<PickerState, EngineError> {
        // A search queued while the bibliography was being read can arrive
        // before the shell reopens. Dismissal and other edits still cancel it.
        if !intent.is_passive() {
            if !matches!(intent, PickerIntent::Type { .. }) {
                self.pending_document = None;
            }
            // A delayed opening must never offer over newer input, even
            // if the person has already emptied the search again.
            if let Some(opening) = self.loading.as_mut().and_then(|load| load.opening.as_mut()) {
                opening.foreground = None;
            }
        }
        if self.session.app_reference_list().is_some() {
            self.history().enabled(&self.settings);
        }
        // A press on an older question changes no setting: the session shows the new one.
        if let PickerIntent::Online {
            command: PickerActionId::EnableOnlineLookup,
            sends,
        } = &intent
            && self.session.consents(&self.engine, sends.as_deref())
        {
            self.owner()
                .change(|saved| {
                    saved.portable.set_online_actions(true);
                    Ok::<_, settings::SettingsError>(())
                })
                .map_err(|error| error.code())?;
        }
        let intent = match intent {
            PickerIntent::SuggestDocument { path } => return Ok(self.offer_document(Path::new(&path))),
            PickerIntent::CitationHere { citation } => return self.citation_here(&citation),
            PickerIntent::TextHere { before, after } => return Ok(self.text_here(before, after)),
            PickerIntent::UseDocumentLibrary { shown } => return Ok(self.use_document_library(shown)),
            PickerIntent::AssistantOutput { id, decision, file } => {
                return self.decide_assistant_output(id, decision, file);
            }
            intent => intent,
        };
        let dismissing = matches!(intent, PickerIntent::Dismiss);
        if dismissing {
            self.preview_picker_open = false;
            self.leave_editor();
            self.keep_editor_citation();
        }
        // What these intents teach or forget of answered notices is saved, so
        // the next launch remembers it too.
        let before = matches!(
            intent,
            PickerIntent::Type { .. }
                | PickerIntent::OpenPalette { .. }
                | PickerIntent::InputUsed { mouse: false, .. }
                | PickerIntent::NoticeContext { .. }
        )
        .then(|| self.session.notice_memory().retired.clone());
        let crash_report = self.session.notice_crash_report();
        if let PickerIntent::NoticeFeedback {
            opening,
            prompt: NoticePrompt::ProjectReference,
            feedback,
        } = intent
        {
            return self.decide_project_reference(opening, feedback);
        }
        if let PickerIntent::NoticeFeedback {
            opening,
            prompt,
            feedback,
        } = &intent
            && self.session.accepts_notice_feedback(*opening, *prompt, *feedback)
            && self
                .owner()
                .change(|saved| {
                    saved.device.picker_notices.record(*prompt, *feedback, crash_report);
                    Ok::<_, settings::SettingsError>(())
                })
                .is_err()
        {
            self.session.suppress_notices();
            return Err(ErrorCode::SourceUnavailable.into());
        }
        let intent = match intent {
            PickerIntent::ScreenText { lines } => self.session.screen_text(&lines)?,
            PickerIntent::ZoteroRows { titles } => {
                self.session.zotero_selected_rows(&self.engine, titles);
                None
            }
            intent => Some(intent),
        };
        // Only a new search or the standing Zotero notice can take up a background read.
        let retry = matches!(intent, Some(PickerIntent::RefreshNotice {})) && self.session.waiting_for_zotero();
        let typing =
            matches!(&intent, Some(PickerIntent::Type { query }) if crate::picker::session::accepts_query(query));
        if retry || typing {
            let whole = self.session.draft().is_empty();
            if self.take_found(whole) {
                let status = self
                    .retained_failure
                    .map(|failure| crate::picker::refresh_failed(self.language, failure.reason));
                self.session.set_refresh_problem(status);
                self.session.refresh(&self.engine);
            }
            let again = std::mem::take(&mut self.retired)
                || self.retained_failure.is_some()
                || (retry && self.session.waiting_for_zotero());
            if let Some(source) = self.source().cloned().filter(|_| again && self.loading.is_none()) {
                self.start_check(&source, whole);
            }
        }
        // Typing and moving answer with the rows, and the citation follows.
        self.session.defer_preview(
            self.rows_first
                && matches!(
                    intent,
                    Some(PickerIntent::Type { .. } | PickerIntent::Move { .. } | PickerIntent::Highlight { .. })
                ),
        );
        let format_choice = match &intent {
            Some(PickerIntent::UseFormat { id }) => id.clone(),
            _ => None,
        };
        self.session.assistant_notice = if dismissing { None } else { self.assistant_notice() };
        self.show_project_reference();
        let state = match intent {
            Some(PickerIntent::ReopenLast) => self
                .history()
                .last(&self.settings)
                .ok_or_else(|| ErrorCode::NotFound.into())
                .and_then(|last| self.session.reopen_last(&self.engine, last)),
            Some(intent) => self.session.apply_intent(&self.engine, intent),
            None => Ok(self.session.state(&self.engine)),
        };
        // A refused intent leaves nothing deferred for the next reply.
        self.session.defer_preview(false);
        let mut state = state?;
        if let Some(seconds) = state.kept_seconds {
            self.owner().updates.wait(Duration::from_secs(seconds));
        }
        if let Some(token) = self.session.undone_library.take() {
            self.owner().undo_reset(token)?;
            state.effect = Some(PickerEffect::ReopenLibrary {});
        }
        if let Some(id) = format_choice {
            self.history().record_format(&id);
        }
        if let Some(before) = before {
            let after = &self.session.notice_memory().retired;
            let learned: Vec<_> = after.difference(&before).cloned().collect();
            let forgot: Vec<_> = before.difference(after).cloned().collect();
            if !learned.is_empty() || !forgot.is_empty() {
                let _ = self.owner().change(|saved| {
                    let memory = &mut saved.device.picker_notices;
                    for prompt in learned {
                        memory.retire_id(prompt);
                    }
                    for prompt in &forgot {
                        memory.retired.remove(prompt);
                    }
                    Ok::<_, settings::SettingsError>(())
                });
            }
        }
        self.keep();
        Ok(state)
    }

    pub(super) fn show_project_reference(&mut self) {
        let project = self.session.scope().and_then(|scope| scope.project.clone());
        self.session.project_reference = self.owner().additions.open(project.as_deref());
    }

    /// The person answered or dismissed the notice about a cited reference
    /// that is not in its project's `.bib`. An answer to an earlier message
    /// leaves the one shown now alone.
    fn decide_project_reference(&mut self, message: u64, feedback: NoticeFeedback) -> Result<PickerState, EngineError> {
        if !matches!(feedback, NoticeFeedback::Shown) {
            let shown = self.session.project_reference.take();
            if let Some(shown) = shown.filter(|shown| crate::additions::message(shown) == message) {
                let decision = match shown.actions.first() {
                    Some(first) if matches!(feedback, NoticeFeedback::Answered) => first.decision,
                    _ => ProjectReferenceDecision::Dismiss,
                };
                if let Some(query) = self.owner().additions.decide(&shown.id, decision)? {
                    return self.act(PickerIntent::Type { query });
                }
            }
        }
        self.show_project_reference();
        Ok(self.session.state(&self.engine))
    }

    pub(super) fn assistant_notice(&self) -> Option<PickerNotice> {
        let proposal = assistant::next(&self.engine, &self.settings)?;
        let rows = self.session.prepare_output_insert(&self.engine, &proposal.items).ok()?;
        let title = &rows.first()?.title;
        let app = crate::agent_apps::label(&proposal.app)?;
        let text = crate::catalogue::say(
            self.language,
            if rows.len() == 1 {
                "picker-assistant-output"
            } else {
                "picker-assistant-output-more"
            },
            &[("app", app), ("title", title), ("count", &(rows.len() - 1).to_string())],
        );
        let action_label = crate::catalogue::say(
            self.language,
            match proposal.kind {
                PickerOutputKind::Insert => "picker-assistant-insert",
                PickerOutputKind::Export => "picker-assistant-export",
            },
            &[],
        );
        Some(PickerNotice {
            id: 0,
            remaining_ms: None,
            text,
            kind: PickerNoticeKind::Offer,
            action: Some(PickerNoticeAction::Respond),
            action_label: Some(action_label),
            command: Some(PickerActionId::RespondToNotice),
            status: None,
            dismissible: true,
            prompt: None,
            opening: 0,
            copies: None,
            assistant_output: Some(PickerAssistantOutput {
                id: proposal.id,
                kind: proposal.kind,
            }),
        })
    }

    fn decide_assistant_output(
        &mut self,
        id: Fingerprint,
        decision: PickerOutputDecision,
        file: Option<String>,
    ) -> Result<PickerState, EngineError> {
        if decision == PickerOutputDecision::Reject && file.is_some() {
            return Err(ErrorCode::BadInput.into());
        }
        let decided = assistant::decide(&self.engine, &self.settings, &id, decision, |proposal| {
            if !self.session.can_review_output(proposal.kind) {
                return Err(ErrorCode::BadInput.into());
            }
            match (proposal.kind, file) {
                (PickerOutputKind::Insert, None) => self
                    .session
                    .prepare_output_insert(&self.engine, &proposal.items)
                    .map(Some),
                (PickerOutputKind::Export, Some(file)) => {
                    self.engine.share(
                        &crate::request::ShareRequest {
                            items: proposal
                                .items
                                .iter()
                                .cloned()
                                .map(crate::request::ItemSelector::Id)
                                .collect(),
                            document: None,
                            style: None,
                            output_locale: None,
                            pdfs: false,
                            reference_files: true,
                            folder: false,
                            numbered: false,
                            sources: false,
                            destination: Some(PathBuf::from(file)),
                            dialect: None,
                        },
                        &Cancellation::default(),
                    )?;
                    Ok(None)
                }
                _ => Err(ErrorCode::BadInput.into()),
            }
        });
        let approved = match decided {
            Ok(approved) => approved,
            // Show what the proposal holds now, so the next press answers that.
            Err(error) => {
                self.session.assistant_notice = self.assistant_notice();
                return Err(error);
            }
        };
        let exported = matches!(approved, Some(None));
        match approved {
            Some(Some(rows)) => self.session.stage_output_insert(rows),
            Some(None) => self.session.set_remark(crate::catalogue::say(
                self.language,
                "picker-assistant-export-done",
                &[],
            )),
            None => {}
        }
        self.session.assistant_notice = if exported { None } else { self.assistant_notice() };
        let state = self.session.state(&self.engine);
        self.keep();
        Ok(state)
    }

    pub(super) fn read_format(&mut self) -> Result<PickerState, EngineError> {
        if self.session.is_editor() {
            return Ok(self.session.refresh(&self.engine));
        }
        let owner = self.owner();
        let scope = crate::picker::read_format(&owner, self.target.as_ref(), self.site.as_ref())?;
        // Reading back the same settings makes no choice for the manuscript.
        if self.active_document.is_some() && self.session.scope() == Some(&scope) {
            return Ok(self.session.refresh(&self.engine));
        }
        Ok(self.set_scope(scope))
    }

    pub(super) fn change_format(&mut self, request: PickerChangeFormatRequest) -> Result<PickerState, EngineError> {
        if self.session.is_editor() {
            return Err(ErrorCode::Usage.into());
        }
        if let PickerChangeFormatRequest::CitationLocale { locale } = request {
            let owner = self.owner();
            settings::native::change_settings(
                ibis_core::contract::settings::SettingsChangeRequest::SetCitationLocale { locale },
                &owner,
                self.opened().as_ref(),
                |_, _| Err(ErrorCode::BadInput.into()),
            )?;
            let loaded = owner.read();
            let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
            self.session.set_choices(&self.engine, saved.portable.picker_choices());
            return Ok(self.session.refresh(&self.engine));
        }
        let pin = matches!(request, PickerChangeFormatRequest::Pin { .. });
        let chosen = match &request {
            PickerChangeFormatRequest::Remember { format, .. }
            | PickerChangeFormatRequest::MakeUsual { format, .. } => Some(format.clone()),
            _ => None,
        };
        let owner = self.owner();
        let scope = crate::picker::change_format(request, &owner, self.target.as_ref(), self.site.as_ref())?;
        if pin {
            return Ok(self.session.state(&self.engine));
        }
        if let Some(chosen) = chosen {
            self.history().record_format(&chosen);
        }
        Ok(self.set_scope(scope))
    }

    pub(super) fn format_menu(&self, request: PickerFormatMenuRequest) -> Result<PickerFormatMenu, EngineError> {
        let scope = self
            .session
            .format_menu_scope(request.revision)
            .ok_or(ErrorCode::BadInput)?;
        if request.query.len() > 4096 {
            return Err(ErrorCode::BadInput.into());
        }
        let owner = self.owner();
        let loaded = owner.read();
        let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
        Ok(crate::picker::format_scope::menu(
            self.language,
            &request,
            self.format_choices(saved),
            scope,
            self.session.format().as_deref(),
            saved,
            self.target
                .as_ref()
                .is_some_and(|app| app.system != ibis_core::destination::System::Web),
        ))
    }

    fn set_scope(&mut self, scope: PickerFormatScope) -> PickerState {
        if self.session.app_reference_list().is_some() {
            self.history().enabled(&self.settings);
        }
        if self.active_document.is_some() || self.session.scope() != Some(&scope) {
            self.engine.citations().invalidate(SessionId::PICKER);
        }
        let state = self.session.set_scope(&self.engine, scope);
        self.learn_project();
        self.keep();
        state
    }

    /// Have the project's keys ready before a citation needs them.
    pub(super) fn learn_project(&self) {
        let owner = self.owner();
        let loaded = owner.view();
        if let Some(name) = self.session.scope().and_then(|scope| scope.project.as_deref())
            && let Ok(saved) = loaded.cites()
            && let Ok(writing) = settings::writings::find(saved, name)
            && let Some(path) = &writing.bibliography
        {
            owner.additions.learn(path);
        }
    }

    fn format_choices(&self, saved: &settings::Settings) -> crate::picker::format_scope::PickerFormatChoices {
        let history = self.history();
        let formats = history
            .formats
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::picker::format_scope::menu_choices(
            self.language,
            self.target.as_ref(),
            self.site.as_ref(),
            &formats,
            saved,
        )
    }
}

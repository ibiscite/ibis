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
        let changes = self.changes.as_deref();
        if crate::delivered::Deliveries::beside(&self.settings)
            .record(outcome.clone(), changes.map(|changes| changes.session()), true)
            .map_err(|_| ErrorCode::SourceUnavailable)?
            && let Some(changes) = changes
        {
            changes.delivery(None, outcome);
        }
        Ok(())
    }

    /// The held turn: the grant goes out through `grant`, and the turn ends
    /// with the shell's word on its native write.
    pub(super) fn deliver(
        &mut self,
        params: &Value,
        until: Instant,
        mut grant: impl FnMut(&PickerDeliverResult) -> io::Result<DeliveryAck>,
    ) -> io::Result<Turned> {
        let method = ShellMethod::Deliver.as_str();
        let refuse = |connection: &Self, error: EngineError| {
            connection.services.problems.note(method, error);
            Ok(Turned::Reply(Err(connection.refusal(error))))
        };
        let _turn = match &self.access {
            Access::Warm {
                turn,
                draining,
                unfenced,
                ..
            } => {
                let held = turn.lock().map_err(|_| io::Error::other("delivery unavailable"))?;
                if draining.load(Ordering::Acquire) {
                    return Ok(Turned::Draining);
                }
                // A pasting shell holds the endpoint fence for the whole turn.
                if let Some(unfenced) = unfenced
                    && unfenced()?
                {
                    return refuse(self, ErrorCode::BadInput.into());
                }
                Some(held)
            }
            Access::Private { .. } => None,
        };
        if self.session.palette_input().is_some() {
            return refuse(self, ErrorCode::BadInput.into());
        }
        let Ok(request) = decode::<shell_methods::Deliver>(params) else {
            return refuse(self, ErrorCode::BadInput.into());
        };
        let delivery = request.delivery.clone();
        let promised_paste = request.intent.promised_paste();
        // Check before looking up a spent ticket, even after reconnecting.
        // The atomic claim under the writer leases also catches races.
        if crate::delivered::Deliveries::beside(&self.settings).contains(&delivery) {
            return refuse(self, ErrorCode::AlreadyDelivered.into());
        }
        if self.pending.is_some() {
            return refuse(self, ErrorCode::Cancelled.into());
        }
        let editor = self.editor.as_ref();
        if editor.is_some_and(|request| !self.editors.waiting(&request.id)) {
            self.end_editor_delivery();
            return refuse(self, ErrorCode::Cancelled.into());
        }
        let copy_to_clipboard = matches!(request.intent, DeliveryIntent::Copy {});
        let corrects = self.session.corrects();
        let placeholder = match self.session.take_placeholder(&request) {
            Ok(mark) => mark,
            Err(error) => return refuse(self, error),
        };
        let remember_citation = placeholder.is_none()
            && !request.intent.bibliography()
            && !corrects
            && !self.session.shares_references()
            && !self.session.has_prepared_reference_list();
        let history = self.history();
        let epoch = self.session.opening.history_epoch.clone();
        let mut citation_text = None;
        let mut granted = None;
        let mut editor_finished = false;
        let mut editor_has_it = false;
        let mut pasting = false;
        let entered = self.session.take_entered();
        let mut left_out = self
            .session
            .take_receipt_loss(&request.ticket)
            .filter(|_| !request.intent.bibliography());
        let (session, target, site) = (&self.session, self.target.as_ref(), self.site.as_ref());
        let reference_list = session
            .app_reference_list()
            .filter(|_| remember_citation)
            .cloned()
            .and_then(|list| list.epoch().map(|epoch| (list, epoch)));
        let corrected = |new| session.corrected(new);
        let target_label = session.delivery_target();
        let owner = self.owner();
        let delivered = delivery::deliver(
            &self.engine,
            &self.settings,
            request,
            delivery::Context {
                additions: &owner.additions,
                placeholder: placeholder.as_deref(),
                session: self.changes.as_ref().map(|changes| changes.session()),
                draft: (editor.is_none() && !corrects && !self.memory_only_draft)
                    .then(|| session.saved_draft().fingerprint())
                    .flatten(),
                until,
                #[cfg(test)]
                now: &Instant::now,
                system: crate::SYSTEM,
                destination: target.map(|app| (app, self.target_identity.as_deref())),
                target_label: target_label.as_deref(),
                refusal: session.delivery_refusal().or_else(|| {
                    if !self.access.permits_paste() {
                        Some(CopyReason::UnsupportedSystem)
                    } else {
                        (!session.paste_ready()).then_some(CopyReason::PasteUnavailable)
                    }
                }),
                promised_editable: placeholder.is_none() && session.promises_editable(),
                writer_binding: &self.writer_binding,
                corrected: session.corrects_field().then_some(&corrected),
                over: session.over(),
                entered,
                shares_references: placeholder.is_none() && session.shares_references(),
                language: self.language,
                editor: editor.map(|request| PickerEditorDelivery {
                    copy: copy_to_clipboard || request.copy,
                }),
                for_docs: editor.is_some_and(|request| request.docs),
                bibliography: session.bibliography(),
                project: session.scope().and_then(|scope| scope.project.as_deref()),
                word_pane: session.word_pane(),
                keep_open: session.keep_open(),
            },
            |saved| match editor {
                Some(request) => session.answers_editor(request),
                None => {
                    (!session.repeating()
                        || (saved.is_some_and(|saved| saved.portable.recent_citations())
                            && history.refs.lock().current(&epoch)))
                        && session.reference_list_is_current(saved)
                        && session
                            .scope()
                            .is_some_and(|scope| crate::picker::scope_is_current(scope, saved, target, site))
                }
            },
            |mut result: PickerDeliverResult| -> io::Result<DeliveryAck> {
                if let Some(request) = editor {
                    // The window that shows the picker has no Word to put this in.
                    let live = result.word.take();
                    // The request may have ended between checking the ticket and the grant.
                    if !self.editors.waiting(&request.id) {
                        editor_finished = true;
                        return Ok(DeliveryAck::Declined);
                    }
                    editor_finished = true;
                    let accepted = grant(&result)?;
                    if accepted == DeliveryAck::Held {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    if copy_to_clipboard || accepted != DeliveryAck::Written {
                        return Ok(accepted);
                    }
                    // The optional clipboard effect ends before the editor receives its citation.
                    let written = self.editors.answer(&request.id, result.text, live, until);
                    editor_has_it = written.is_some();
                    return Ok(if written == Some(true) {
                        DeliveryAck::Written
                    } else {
                        DeliveryAck::Declined
                    });
                }
                pasting = !result.authorize_send
                    && (result.plan.action == DeliveryAction::Paste || result.destination_send.is_some());
                // Only Held permits a direct send. Its actual result follows on this turn.
                let accepted = grant(&result)?;
                if result.authorize_send && accepted == DeliveryAck::Held {
                    return Ok(accepted);
                }
                let accepted = if result.authorize_send {
                    DeliveryAck::Stopped
                } else {
                    accepted
                };
                if accepted == DeliveryAck::Held && result.word.is_none() && !session.word_pane() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                granted = Some(delivery::Granted {
                    id: delivery.clone(),
                    promised_paste,
                    left_out: left_out.take(),
                    expected: delivery::Expected::from_grant(&result, accepted),
                    text: result.text.clone(),
                    target_label: result.plan.target_label,
                    language: self.language,
                });
                if (matches!(accepted, DeliveryAck::Written | DeliveryAck::Held) || result.destination_send.is_some())
                    && remember_citation
                {
                    citation_text = Some(SystemCitation {
                        text: result.text,
                        html: result.html,
                        rtf: result.rtf,
                    });
                }
                Ok(accepted)
            },
        );
        if let Some(changes) = &self.changes
            && let Ok(delivery::Delivered { ack: Ok(ack), .. }) = &delivered
            && let Ok(Some(outcome)) =
                crate::delivered::Deliveries::beside(&self.settings).lookup(&ibis_core::contract::write::WriteLookup {
                    operation: delivery.clone().into(),
                    session: Some(changes.session().into()),
                })
        {
            changes.delivery(Some(*ack), outcome);
        }
        let for_editor = editor.is_some();
        if editor_finished {
            self.end_editor_delivery();
        }
        if editor_has_it {
            self.session.editor_has_it();
        }
        match delivered {
            Ok(delivered) if for_editor => {
                if delivered.ack? == DeliveryAck::Written {
                    self.session.delivery_closed();
                    Ok(Turned::Reply(Ok(Value::Bool(true))))
                } else {
                    refuse(self, ErrorCode::Cancelled.into())
                }
            }
            Ok(delivery::Delivered {
                ack: copied,
                items,
                owed,
            }) => {
                // A paste granted but never acknowledged may have happened:
                // it is not offered again after a restart.
                if pasting && copied.is_err() {
                    self.session.delivery_closed();
                    self.keep();
                }
                let ack = copied?;
                self.last_delivery = granted;
                if matches!(ack, DeliveryAck::Written | DeliveryAck::Held) {
                    let mut capture = None;
                    let citation = citation_text.map(|citation| {
                        let session = &self.session;
                        let mut entries = session.pending();
                        capture = session.capture_citation(&self.engine, &entries);
                        if session.read_search()
                            && entries.iter().any(|entry| entry.details != PickerDetails::default())
                        {
                            if let Some(history) = &mut capture {
                                history.repeat = None;
                            }
                            // The app's reference list needs only the works.
                            for entry in &mut entries {
                                entry.details = PickerDetails::default();
                            }
                            return (session.delivery_draft(entries), None, None);
                        }
                        let bibliography = self
                            .session
                            .bibliography()
                            .filter(|entry| {
                                let text = &entry.content.text;
                                !text.is_empty() && text.len() <= 64 * 1024
                            })
                            .map(|entry| SystemCitation {
                                text: entry.content.text.clone(),
                                html: entry.html.clone(),
                                rtf: entry.rtf.clone(),
                            });
                        (session.delivery_draft(entries), Some(citation), bibliography)
                    });
                    let delivered = Delivered {
                        library: self.citing.clone(),
                        corrected: corrects,
                        items,
                        epoch,
                        capture,
                        citation,
                        reference_list,
                        target: self.target.clone(),
                        identity: self.target_identity.clone(),
                        name: self.session.captured_name().map(str::to_owned),
                        document: self.history_document.clone(),
                        owed,
                    };
                    if ack == DeliveryAck::Held {
                        self.pending = Some((
                            Instant::now() + ShellMethod::DeliveryReceipt.deadline().duration(),
                            delivered,
                        ));
                    } else {
                        if let Some(grant) = &self.last_delivery
                            && matches!(grant.expected, delivery::Expected::Clipboard(..))
                        {
                            self.confirming_copy =
                                Some((grant.id.clone(), self.session.copy_resume(placeholder.is_some())));
                        }
                        self.record_delivery(delivered);
                        self.session.delivery_closed();
                        self.keep();
                    }
                } else {
                    // Nothing left, but the ticket was spent: render again.
                    self.session.forget_preview();
                }
                Ok(Turned::Delivered)
            }
            Err(error) => {
                self.services.problems.note(method, error.problem());
                use crate::citations::SessionError;
                let refusal = match error {
                    SessionError::WriterRefused(reason) => {
                        let error = EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NotTaken);
                        ShellError {
                            text: reason.sentence(Some(self.language)),
                            ..self.refusal(error)
                        }
                    }
                    SessionError::Engine(error) if error.reason == Some(ErrorReason::NotTaken) => {
                        let app = target_label.as_deref().unwrap_or_default();
                        ShellError {
                            text: crate::catalogue::say(self.language, "picker-delivery-not-taken", &[("app", app)]),
                            ..self.refusal(error)
                        }
                    }
                    SessionError::Engine(error) => self.refusal(error),
                    _ => self.refusal(ErrorCode::Cancelled.into()),
                };
                if refusal.reason == Some(ErrorReason::NotTaken) {
                    self.session.not_taken(&refusal.text);
                }
                Ok(Turned::Reply(Err(refusal)))
            }
        }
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

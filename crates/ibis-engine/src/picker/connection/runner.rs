//! The ordered side of a picker connection. Workers only answer questions.
//! Only this thread changes the session, publishes scenes and hands out tasks.
use super::*;
use crate::method::Deadline;
use crate::picker::{
    Entries,
    citing::{
        self, Input, Out, Press,
        delivery::{Front, Order, Outcome},
        known::{self, Answer, Question},
    },
};
use ibis_core::contract::picking::*;
use std::{collections::VecDeque, sync::mpsc};

pub(super) struct Runner {
    pub(super) session: citing::Session,
    pub(super) scope: PickerFormatScope,
    jobs: BTreeMap<u64, Cancellation>,
    answers: mpsc::Receiver<(u64, Answer)>,
    send: mpsc::Sender<(u64, Answer)>,
    entries: Arc<Mutex<Entries>>,
    news: VecDeque<Event>,
    set: Option<PickerSetText>,
    guard: Option<u64>,
    pending: Option<(Order, Option<u64>)>,
    sent: Option<Sent>,
    double_click: bool,
    format: String,
    pub(super) status: Vec<PickerStatus>,
}

struct Sent {
    id: DeliveryId,
    order: u64,
    until: Option<Instant>,
    action: DeliveryAction,
    field: bool,
    retired: bool,
    delivered: Delivered,
    fence: Option<std::fs::File>,
}

impl Drop for Runner {
    fn drop(&mut self) {
        for job in self.jobs.values() {
            job.cancel();
        }
    }
}

#[cfg(test)]
impl Runner {
    pub(super) fn idle(&self) -> bool {
        self.jobs.is_empty()
    }
    pub(super) fn expire(&mut self) {
        self.sent.as_mut().unwrap().until = Some(Instant::now());
    }
    pub(super) fn opening(&self) -> u64 {
        self.session.opening
    }
}

impl Runner {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.sent.as_ref()?.until
    }

    fn start(&mut self, cx: &Connection<'_>, job: u64, question: Question) {
        let cancel = Cancellation::default();
        self.jobs.insert(job, cancel.clone());
        let engine = cx.engine.clone();
        let language = cx.language;
        let send = self.send.clone();
        let wake = cx.services.wake_changes.clone();
        let entries = self.entries.clone();
        let work = move || {
            let _speaking = crate::catalogue::speak(language);
            // Preparing a ticket replaces the previous one. A cancelled writer
            // must never publish after its successor, even in the engine cache.
            let answer = if matches!(question, Question::Citation(_)) {
                let mut entries = entries.recover_lock();
                if cancel.is_cancelled() {
                    return;
                }
                known::answer(&engine, &mut entries, &question, &cancel)
            } else {
                known::answer(&engine, &mut Entries::default(), &question, &cancel)
            };
            if !cancel.is_cancelled() && send.send((job, answer)).is_ok() {
                wake();
            }
        };
        std::thread::spawn(work);
    }

    pub(super) fn draw(&mut self) {
        let scene = self
            .session
            .scene(self.set.clone(), self.double_click, &self.format, &self.status);
        self.news.push_back(Event::Scene { scene: Arc::new(scene) });
    }

    fn step(&mut self, cx: &Connection<'_>, input: Input) {
        for effect in self.session.step(input) {
            match effect {
                Out::Start(job, question) => self.start(cx, job, question),
                Out::Stop(job) => {
                    if let Some(cancel) = self.jobs.remove(&job) {
                        cancel.cancel();
                    }
                }
                Out::Task(task) => {
                    if let Ok(id) = task_id() {
                        self.task(id, task);
                    }
                }
                Out::Formats(query) => {
                    let owner = cx.owner();
                    let loaded = owner.read();
                    if let Ok(saved) = loaded.cites() {
                        let current = self.session.current_style();
                        let menu = crate::picker::format_scope::menu(
                            cx.language,
                            &PickerFormatMenuRequest {
                                revision: self.session.opening,
                                query,
                                selection: None,
                            },
                            cx.format_choices(saved),
                            &self.scope,
                            current,
                            saved,
                            false,
                        );
                        self.session.show_formats(menu);
                    }
                }
                Out::Remember(format) => {
                    let change = PickerChangeFormatRequest::Remember {
                        expected: self.scope.clone(),
                        format: format.clone(),
                    };
                    match crate::picker::change_format(change, &cx.owner(), cx.target.as_ref(), cx.site.as_ref()) {
                        Ok(scope) => {
                            self.scope = scope;
                            let mut front = self.session.known.front.clone();
                            front.format = Some(format.clone());
                            self.format = crate::outputs::find(&format)
                                .map(|f| crate::picker::output_name(&f, cx.language))
                                .unwrap_or(format);
                            self.step(cx, Input::Front(front));
                        }
                        Err(_) => {
                            self.session.notice =
                                Some(crate::catalogue::say(cx.language, "picker-format-save-failed", &[]))
                        }
                    }
                }
                Out::Save(draft) => {
                    if !cx.sample && cx.choose.is_none() && !cx.memory_only_draft && cx.history().enabled(&cx.settings)
                    {
                        let _ = cx.drafts.save(cx.citing.as_ref(), &draft);
                    }
                }
                Out::SetField { text, replaces } => {
                    self.set = Some(PickerSetText {
                        id: crate::picker::next_offer(),
                        text,
                        after: replaces,
                        selected: false,
                    })
                }
                Out::Deliver(order) => self.pending = Some((order, self.guard)),
            }
        }
    }

    fn receipt(&mut self, cx: &Connection<'_>, order: u64, outcome: Outcome) {
        self.step(cx, Input::Receipt { order, outcome });
        self.draw();
    }

    fn stopped(&self, id: &'static str) -> Outcome {
        Outcome::NotWritten(crate::picker::details::not_taken(&crate::catalogue::say(
            self.session.language(),
            id,
            &[],
        )))
    }

    fn hand_over(&mut self, cx: &Connection<'_>, order: Order) -> Option<()> {
        if self.deadline().is_some() {
            return None;
        }
        if cx.sample || cx.choose.is_some() {
            if !self.session.still_offered(&order) {
                return None;
            }
            let draft = self.session.delivery_draft();
            let task = if cx.sample {
                PickerTask::PracticeComplete {
                    citation: self.session.known.citation_now()?.shown.text.clone(),
                    items: draft.items.into_iter().map(|i| i.item).collect(),
                }
            } else {
                let works = self.session.picked();
                if works.is_empty() || cx.choose == Some(PickerChoose::One) && works.len() != 1 {
                    return None;
                }
                PickerTask::Chosen { works }
            };
            self.task(task_id().ok()?, task);
            self.receipt(cx, order.id, Outcome::Arrived);
            return Some(());
        }
        let _turn = match &cx.access {
            Access::Warm { turn, draining, .. } => {
                let turn = turn.recover_lock();
                if draining.load(Ordering::Acquire) {
                    return None;
                }
                Some(turn)
            }
            _ => None,
        };
        let fence = match cx.delivery_fence {
            Some(lock) => Some(lock().ok()??),
            None => None,
        };
        let id = task_id().ok()?;
        let front = &self.session.known.front;
        if front.app != cx.target || !self.session.still_offered(&order) {
            return None;
        }
        let owner = cx.owner();
        let request = PickerDeliverRequest {
            ticket: order.ticket,
            content_hash: order.content_hash,
            intent: order.intent,
            refusal: None,
            delivery: id.clone(),
        };
        let citation = self.session.known.citation_now()?;
        let epoch = cx.history().refs.lock().epoch();
        let mut task = None;
        let lyx = front.app.as_ref().and_then(ibis_core::destination::citation_host)
            == Some(ibis_core::destination::CitationHost::Lyx);
        let mut direct = None;
        let result = delivery::deliver(
            &cx.engine,
            &cx.settings,
            request,
            delivery::Context {
                additions: &owner.additions,
                placeholder: None,
                draft: (!cx.memory_only_draft)
                    .then(|| self.session.person.draft.kept().fingerprint())
                    .flatten(),
                until: Instant::now() + Deadline::Delivery.duration(),
                #[cfg(test)]
                now: &Instant::now,
                system: crate::SYSTEM,
                destination: cx.target.as_ref().map(|app| (app, cx.target_identity.as_deref())),
                target_label: front.label.as_deref(),
                refusal: front.refusal,
                promised_editable: order.live,
                writer_binding: &cx.writer_binding,
                corrected: None,
                over: None,
                entered: None,
                shares_references: order.shares,
                language: cx.language,
                editor: None,
                for_docs: false,
                bibliography: citation.bibliography.as_ref(),
                project: self.scope.project.as_deref(),
                word_pane: front.pane,
                keep_open: self.session.stays,
            },
            |saved| crate::picker::scope_is_current(&self.scope, saved, cx.target.as_ref(), cx.site.as_ref()),
            |grant| {
                let action = if front.pane {
                    DeliveryAction::SendToEditor
                } else {
                    grant.plan.action
                };
                if grant.authorize_send {
                    return Ok(
                        if order.action == DeliveryAction::Paste && (lyx || front.writer && order.live) {
                            delivery::Dispatch::Held
                        } else {
                            delivery::Dispatch::Stopped
                        },
                    );
                }
                if let Some(sent) = grant.destination_send {
                    direct = Some(sent);
                    return Ok(delivery::Dispatch::Declined);
                }
                if action != order.action
                    || grant.word.is_some() != order.live
                    || (!front.pane
                        && matches!(order.intent,
                        DeliveryIntent::Return { shown_reason, .. } | DeliveryIntent::ReturnBibliography { shown_reason, .. }
                        if grant.plan.reason != shown_reason))
                {
                    return Ok(delivery::Dispatch::Stopped);
                }
                task = Some(PickerHandOver {
                    before: None,
                    action,
                    text: grant.text,
                    html: grant.html,
                    rtf: grant.rtf,
                    give_back: grant.give_back,
                    reopen: grant.reopen,
                    word: grant.word,
                    over: grant.over,
                });
                Ok(delivery::Dispatch::Held)
            },
        );
        if let Some(sent) = direct {
            // A failed final record cannot undo a send the bridge already made.
            let outcome = match (sent, result.is_ok()) {
                (DestinationSend::Confirmed, true) => Outcome::Arrived,
                _ => Outcome::Unknown,
            };
            self.receipt(cx, order.id, outcome);
            return Some(());
        }
        let result = result.ok()?;
        let delivery = Box::new(task?);
        self.sent = Some(Sent {
            fence,
            id: id.clone(),
            order: order.id,
            until: Some(Instant::now() + Deadline::HeldWrite.duration()),
            action: delivery.action,
            field: delivery.word.is_some(),
            retired: false,
            delivered: Delivered {
                library: cx.citing.clone(),
                corrected: false,
                items: result.items,
                epoch,
                capture: None,
                citation: Some((
                    self.session.delivery_draft(),
                    Some(SystemCitation {
                        text: delivery.text.clone(),
                        html: delivery.html.clone(),
                        rtf: delivery.rtf.clone(),
                    }),
                    None,
                )),
                reference_list: None,
                target: cx.target.clone(),
                identity: cx.target_identity.clone(),
                name: front.label.clone(),
                document: cx.history_document.clone(),
                owed: result.owed,
            },
        });
        self.task(id, PickerTask::Deliver { delivery });
        Some(())
    }

    fn task(&mut self, id: DeliveryId, task: PickerTask) {
        self.news.push_back(Event::Task {
            task: Arc::new(PickerTaskNews {
                opening: self.session.opening,
                id,
                clipboard_guard: self.guard,
                task,
            }),
        });
    }
}

fn task_id() -> Result<DeliveryId, EngineError> {
    crate::library::identity::random_id()?
        .try_into()
        .map_err(|_| ErrorCode::Internal.into())
}

impl Connection<'_> {
    pub(super) fn reader_changed(&mut self) {
        if let Some(mut r) = self.runner.take() {
            r.step(self, Input::Reader);
            r.draw();
            self.runner = Some(r);
        }
    }

    pub(super) fn start_picker(&mut self, opening: &Opening, result: &PickerOpenResult) {
        let (send, answers) = mpsc::channel();
        let history = self.history();
        history.picked.library(self.citing.as_ref());
        let app = self.target.as_ref().map(AppId::normalized);
        let recent = if self.sample {
            vec![]
        } else {
            history.refs.lock().ids(app.as_deref())
        };
        let saved = settings::load(&self.settings);
        let choices = saved.cites().map(|s| s.portable.picker_choices()).unwrap_or_default();
        let presentation = opening.presentation.clone().unwrap_or_default();
        let pane = presentation.word_pane;
        let refusal = presentation
            .copy
            .or_else(|| self.opening_paste_refusal(result.paste_enabled))
            .or_else(|| (!presentation.paste_ready).then_some(CopyReason::PasteUnavailable));
        let format = self.writer_style.clone().or_else(|| result.format_scope.format.clone());
        let name = result
            .formats
            .iter()
            .find(|f| Some(&f.id) == format.as_ref())
            .map(|f| f.name.clone())
            .or_else(|| format.clone())
            .unwrap_or_default();
        let front = Front {
            app: self.target.clone(),
            label: presentation.target_name,
            refusal: refusal.filter(|_| !pane),
            pastes: presentation.paste_ready && !pane,
            fields: choices.word_fields || pane && self.target.is_none(),
            pane,
            writer: !pane
                && saved
                    .cites()
                    .is_ok_and(|s| delivery::writer_ready(self.target.as_ref(), s.portable.paste)),
            format,
            locale: choices.citation_locale.clone(),
            ..Default::default()
        };
        let mut session = citing::Session::new(result.revision, opening.language, recent);
        session.controls = choices;
        session.fixed_style = pane || self.writer_style.is_some();
        session.step(Input::Front(front));
        let status = result.status.clone();
        let mut sent = None;
        let mut set = None;
        if let Some(earlier) = &mut self.runner {
            sent = earlier.sent.take();
            if !opening.continuing
                && let Some(sent) = &mut sent
            {
                sent.retired = true;
            }
        }
        if opening.continuing
            && let Some(earlier) = &mut self.runner
        {
            if let Some((order, _)) = earlier.pending.take() {
                let outcome = earlier.stopped("picker-delivery-stopped");
                earlier.session.step(Input::Receipt {
                    order: order.id,
                    outcome,
                });
            }
            session.resume(&mut earlier.session);
            if !session.person.field.is_empty() {
                set = Some(PickerSetText {
                    id: crate::picker::next_offer(),
                    after: 0,
                    text: session.person.field.text().to_owned(),
                    selected: false,
                });
            }
        } else if !self.sample
            && self.choose.is_none()
            && !self.memory_only_draft
            && opening.restore
            && history.enabled(&self.settings)
            && let Some((draft, _, unknown)) = self.drafts.unsent(
                self.citing.as_ref(),
                &crate::delivered::Deliveries::beside(&self.settings),
            )
        {
            session.step(Input::Restore(draft));
            if unknown {
                session.notice = Some(crate::catalogue::say(self.language, "picker-delivery-no-answer", &[]));
            }
        }
        // Library reading and processor construction can run in parallel.
        // Key formats leave the formatter worker unstarted.
        if let Some(output) = session.current_style().and_then(crate::outputs::find)
            && let ibis_core::contract::OutputSpec::Csl { style } = &output.output
        {
            self.engine.warm_style(style, session.known.front.locale.as_deref());
        }
        // Share the ticket lock across openings on this engine.
        let entries = self.runner.take().map(|r| r.entries.clone()).unwrap_or_default();
        self.runner = Some(Runner {
            session,
            scope: result.format_scope.clone(),
            jobs: BTreeMap::new(),
            answers,
            send,
            entries,
            news: VecDeque::new(),
            set,
            guard: None,
            pending: None,
            sent,
            double_click: result.double_click_sends,
            format: name,
            status,
        });
    }

    pub(super) fn library_for_picker(&mut self, ready: bool) {
        if let Some(mut r) = self.runner.take() {
            r.step(
                self,
                Input::Library(ready.then(|| known::Library {
                    reading: crate::picker::next_offer(),
                })),
            );
            r.draw();
            self.runner = Some(r);
        }
    }

    pub(super) fn drain_picker(&mut self, events: &mut VecDeque<Event>) {
        let Some(mut r) = self.runner.take() else { return };
        while let Ok((job, answer)) = r.answers.try_recv() {
            if r.jobs.remove(&job).is_some() {
                r.step(self, Input::Answer { job, answer });
                r.draw();
            }
        }
        if let Some((order, guard)) = r.pending.take() {
            r.guard = guard;
            let number = order.id;
            if r.hand_over(self, order).is_none() {
                r.receipt(self, number, r.stopped("picker-delivery-stopped"));
            }
        }
        if let Some(sent) = &mut r.sent
            && sent.until.is_some_and(|until| Instant::now() >= until)
        {
            sent.until = None;
            sent.fence = None;
            let order = sent.order;
            if !sent.retired {
                r.receipt(self, order, Outcome::Unknown);
            }
        }
        if let Some(Event::Scene { scene }) = r.news.iter().rev().find(|e| matches!(e, Event::Scene { .. }))
            && let Some(line) = &scene.citation
        {
            let history = self.history();
            for reference in &line.references {
                if let Some(row) = r
                    .session
                    .person
                    .draft
                    .items
                    .iter()
                    .filter_map(|i| i.row.as_ref())
                    .find(|row| row.id == reference.item)
                {
                    history
                        .picked
                        .remember(&row.id, crate::service::verification::ConfirmedWork::shown(row));
                }
            }
        }
        events.append(&mut r.news);
        self.runner = Some(r);
    }

    pub(super) fn typed(&mut self, typed: PickerTyped) -> Result<PickerHeard, EngineError> {
        let mut r = self.runner.take().ok_or(ErrorCode::BadInput)?;
        if typed.opening == r.session.opening {
            if self.loading.is_none() && self.source().is_some() && self.take_found() {
                r.status.retain(|s| s.cause != PickerProblemKind::LibraryRefreshFailed);
                if let Some(failure) = self.retained_failure {
                    r.status
                        .push(crate::picker::refresh_failed(self.language, failure.reason));
                }
                r.step(
                    self,
                    Input::Library(Some(known::Library {
                        reading: crate::picker::next_offer(),
                    })),
                );
            }
            if (std::mem::take(&mut self.retired) || self.retained_failure.is_some())
                && self.loading.is_none()
                && let Some(source) = self.source().cloned()
            {
                self.start_check(&source);
            }
            r.step(
                self,
                Input::Typed {
                    text: typed.text,
                    number: typed.number,
                },
            );
            r.draw();
        }
        self.runner = Some(r);
        Ok(PickerHeard {})
    }

    pub(super) fn pressed(&mut self, press: PickerPress) -> Result<PickerHeard, EngineError> {
        let mut r = self.runner.take().ok_or(ErrorCode::BadInput)?;
        if press.opening == r.session.opening {
            if let PickerTouch::DocumentStyle { id } = &press.what
                && r.session.known.front.pane
                && let Some(style) = crate::outputs::find(id)
                && matches!(style.output, ibis_core::contract::OutputSpec::Csl { .. })
            {
                let mut front = r.session.known.front.clone();
                front.format = Some(id.clone());
                r.format = style.name.clone();
                r.step(self, Input::Front(front));
            }
            if let PickerTouch::Front { paste_ready, copy } = &press.what
                && !r.session.known.front.pane
            {
                let mut front = r.session.known.front.clone();
                front.pastes = *paste_ready;
                front.refusal = copy
                    .or_else(|| {
                        self.opening_paste_refusal(
                            settings::load(&self.settings).cites().is_ok_and(|s| s.portable.paste()),
                        )
                    })
                    .or_else(|| (!paste_ready).then_some(CopyReason::PasteUnavailable));
                r.step(self, Input::Front(front));
            }
            let cancel = matches!(
                press.what,
                PickerTouch::Leave {}
                    | PickerTouch::Composing {}
                    | PickerTouch::Front { .. }
                    | PickerTouch::DocumentStyle { .. }
            );
            let what = r.session.resolve(press.scene, press.what);
            let escape = matches!(what, Press::Escape);
            if (escape || cancel)
                && let Some((order, _)) = r.pending.take()
            {
                r.receipt(self, order.id, r.stopped("picker-delivery-stopped"));
            } else {
                let close = r.session.closes(&what);
                r.guard = press.clipboard_guard;
                r.step(
                    self,
                    Input::Press {
                        opening: press.opening,
                        screen: press.scene,
                        what,
                    },
                );
                r.draw();
                if close && let Ok(id) = task_id() {
                    r.task(id, PickerTask::Close {});
                }
            }
        }
        self.runner = Some(r);
        Ok(PickerHeard {})
    }

    pub(super) fn done(&mut self, done: PickerDone) -> Result<PickerHeard, EngineError> {
        let mut r = self.runner.take().ok_or(ErrorCode::BadInput)?;
        if r.sent.as_ref().is_some_and(|sent| sent.id == done.id) {
            let mut sent = r.sent.take().unwrap();
            let (effect, word) = match done.outcome {
                PickerOutcome::Delivered { effect, word }
                    if match effect {
                        DeliveryEffect::WordInserted {} => {
                            sent.field && matches!(&word, None | Some(WordInsertion::Written { .. }))
                        }
                        DeliveryEffect::PasteSent {} => {
                            !sent.field && (sent.action == DeliveryAction::Paste || self.memory_only_draft)
                        }
                        DeliveryEffect::Copied { .. } => !self.memory_only_draft,
                        DeliveryEffect::Stopped {}
                        | DeliveryEffect::WriteFailed {}
                        | DeliveryEffect::Unknown { .. } => true,
                        _ => false,
                    } =>
                {
                    (effect, word)
                }
                _ => (
                    DeliveryEffect::Unknown {
                        uncertainty: PasteUncertainty::NoAnswer,
                    },
                    None,
                ),
            };
            let effect = match effect {
                DeliveryEffect::Copied {
                    reason: Some(CopyReason::ClipboardChanged),
                } => DeliveryEffect::Stopped {},
                other => other,
            };
            let record = crate::delivered::Deliveries::beside(&self.settings).finish(&done.id, effect);
            let outcome = if record.is_err() {
                Outcome::Unknown
            } else {
                match effect {
                    DeliveryEffect::Unknown { .. } => Outcome::Unknown,
                    DeliveryEffect::Stopped {} | DeliveryEffect::WriteFailed {} => {
                        if let Some(owed) = sent.delivered.owed.take() {
                            owed.failed();
                        }
                        r.stopped(if matches!(effect, DeliveryEffect::Stopped {}) {
                            "picker-delivery-stopped"
                        } else {
                            "picker-delivery-write-failed"
                        })
                    }
                    _ => {
                        if let Some(owed) = sent.delivered.owed.take() {
                            owed.arrived();
                        }
                        if !sent.retired {
                            let receipt = delivery::receipt(
                                crate::SYSTEM,
                                delivery::ReceiptFacts {
                                    effect,
                                    word,
                                    language: self.language,
                                    target_label: sent.delivered.name.clone(),
                                    attempted_paste: sent.action == DeliveryAction::Paste,
                                },
                                &self.owner().view().settings.portable,
                                None,
                            );
                            r.session.confirmation = Some(receipt.text);
                        }
                        self.record_delivery(sent.delivered);
                        Outcome::Arrived
                    }
                }
            };
            if !sent.retired {
                r.receipt(self, sent.order, outcome);
            }
        }
        self.runner = Some(r);
        Ok(PickerHeard {})
    }
}

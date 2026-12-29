//! The ordered side of a picker connection. Workers only answer questions.
//! Only this thread changes the session, publishes scenes and hands out tasks.
use super::*;
use crate::method::Deadline;
use crate::picker::correction::Correction;
use crate::picker::{
    Entries,
    citing::{
        self, Input, Out, Press,
        delivery::{Front, Order, Outcome},
        known::{self, Answer, Question},
    },
};
use ibis_core::contract::picker::PickerDocument;
use ibis_core::contract::picking::*;
use std::{collections::VecDeque, sync::mpsc};

pub(super) struct Runner {
    pub(super) epoch: Arc<u64>,
    pub(super) switch_to: Option<document::Manuscript>,
    pub(super) manuscript: Option<document::Manuscript>,
    document: Option<(PickerDocument, bool)>,
    initial: Option<PickerPress>,
    bound: bool,
    pub(super) session: citing::Session,
    pub(super) scope: PickerFormatScope,
    project: Option<settings::writings::Writing>,
    list: Option<crate::picker::reference_list::AppReferenceList>,
    jobs: BTreeMap<u64, Cancellation>,
    answers: mpsc::Receiver<(u64, Answer)>,
    send: mpsc::Sender<(u64, Answer)>,
    entries: Arc<Mutex<Entries>>,
    news: VecDeque<Event>,
    set: Option<PickerSetText>,
    guard: Option<u64>,
    pending: Option<(Order, Option<u64>)>,
    extra_copy: Option<DeliveryId>,
    actions: VecDeque<DeliveryId>,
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
    correcting: bool,
    retired: bool,
    delivered: Delivered,
    fence: Option<ibis_os::atomic_file::FileLock>,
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
        let document = match &self.session.correction {
            Some(Correction::Field { snapshot, .. }) => Some(snapshot.clone()),
            _ => None,
        };
        let work = move || {
            let _speaking = crate::catalogue::speak(language);
            // Preparing a ticket replaces the previous one. A cancelled writer
            // must never publish after its successor, even in the engine cache.
            let answer = if matches!(question, Question::Citation(_)) {
                let mut entries = entries.recover_lock();
                if cancel.is_cancelled() {
                    return;
                }
                known::answer(&engine, &mut entries, &question, document.as_ref(), &cancel)
            } else {
                known::answer(&engine, &mut Entries::default(), &question, document.as_ref(), &cancel)
            };
            if !cancel.is_cancelled() && send.send((job, answer)).is_ok() {
                wake();
            }
        };
        std::thread::spawn(work);
    }

    fn capture(&mut self, cx: &Connection<'_>, fact: PickerDocument, writer: bool) {
        self.bound = true;
        let resuming = self.session.correction.is_some();
        self.session.document(&cx.engine, fact, writer);
        if !resuming && self.session.correction.is_some() {
            self.set = None;
        }
        if let Some(f) = self.session.current_style().and_then(crate::outputs::find) {
            self.format = crate::picker::output_name(&f, cx.language);
        }
    }

    pub(super) fn forget_history(&mut self, cx: &Connection<'_>) {
        self.list = None;
        self.step(cx, Input::ForgetHistory);
        self.draw();
    }

    fn read_list(&mut self, cx: &Connection<'_>) {
        if self.session.correction.is_some() {
            return;
        }
        self.session.list = self.list.as_ref().and_then(|list| {
            let found = list.in_library(&cx.engine)?;
            if found.lost > 0 || !list.is_current(&found.epoch) {
                return None;
            }
            let items = found
                .items
                .iter()
                .map(|item| {
                    let row = crate::picker::row(found.snapshot.get(item)?, cx.language, Default::default())?;
                    Some(crate::picker::draft::KeptItem::new(
                        &row,
                        &PickerDetails::default(),
                        false,
                    ))
                })
                .collect::<Option<Vec<_>>>()?;
            Some(Arc::new(crate::picker::draft::PickerDraft {
                items,
                ..Default::default()
            }))
        });
    }

    fn heard(&self) -> PickerHeard {
        let scene = self.news.iter().rev().find_map(|event| match event {
            Event::Scene { scene } if self.session.known.front.pane => Some(scene.number),
            _ => None,
        });
        PickerHeard { scene }
    }

    pub(super) fn draw(&mut self) {
        let scene = self.session.scene(
            if self.document.is_none() {
                self.set.clone()
            } else {
                None
            },
            self.double_click,
            &self.format,
            &self.status,
        );
        self.news.push_back(Event::Scene { scene: Arc::new(scene) });
    }

    fn step(&mut self, cx: &Connection<'_>, input: Input) {
        let out = self.session.step(input);
        self.run(cx, out);
    }
    fn run(&mut self, cx: &Connection<'_>, effects: Vec<Out>) {
        for effect in effects {
            match effect {
                Out::Start(job, question) => self.start(cx, job, question),
                Out::Stop(job) => {
                    if let Some(cancel) = self.jobs.remove(&job) {
                        cancel.cancel();
                    }
                }
                Out::Inspect(offer) => {
                    let permitted = settings::load_at_once(&cx.settings).cites().is_ok_and(|saved| {
                        saved.portable.recent_citations()
                            && self.scope.project.is_none()
                            && saved.chosen() == cx.source()
                            && crate::picker::scope_is_current(
                                &self.scope,
                                Some(saved),
                                cx.target.as_ref(),
                                cx.site.as_ref(),
                            )
                    });
                    match permitted.then(|| offer.inspect()).flatten() {
                        Some(checked) if offer.file().is_none() => self.session.manuscript = Some(checked),
                        Some(checked) => {
                            if let Ok(id) = task_id() {
                                self.switch_to = Some(checked);
                                self.task(id, PickerTask::Reload {});
                            }
                        }
                        None => {
                            let label = if offer.file().is_some() {
                                "picker-manuscript-changed"
                            } else {
                                "picker-manuscript-missing"
                            };
                            self.session.notice = Some(crate::catalogue::say(cx.language, label, &[]));
                        }
                    }
                }
                Out::Paper(item, cite) => {
                    if let Ok(snapshot) = cx.engine.snapshot()
                        && let Some(source) = snapshot.get(&item).filter(|s| s.fingerprints.cite == cite)
                        && let Some(row) = crate::picker::row(source, cx.language, self.session.controls.details)
                    {
                        let mut paper = PickerPeek {
                            heading: row.title,
                            publication: [
                                Some(row.full_byline),
                                row.year,
                                row.journal,
                                row.about,
                                row.citation_key,
                            ]
                            .into_iter()
                            .flatten()
                            .collect(),
                            menu: vec![],
                            pending: false,
                            sentence: row.sentence,
                            citation: None,
                            entry: None,
                            note: None,
                            file_uri: None,
                            history: None,
                        };
                        if !cx.sample && !cx.memory_only_draft {
                            paper.file_uri = cx.engine.reference_pdf(&item, &Cancellation::default()).ok().flatten();
                            cx.show_peek_history(&item, &mut paper);
                        }
                        self.session.paper = Some((item, paper));
                    }
                }
                Out::Read(item, cite, printed, words) => {
                    if cx.sample || cx.memory_only_draft {
                        continue;
                    }
                    if cx
                        .engine
                        .snapshot()
                        .is_ok_and(|library| library.get(&item).is_some_and(|s| s.fingerprints.cite == cite))
                        && cx
                            .engine
                            .reference_pdf(&item, &Cancellation::default())
                            .is_ok_and(|pdf| pdf.is_some())
                        && let Ok(id) = task_id()
                    {
                        self.task(id, PickerTask::Read { item, printed, words });
                    } else {
                        self.session.notice = Some(crate::catalogue::say(cx.language, "preview-error-no-pdf", &[]));
                    }
                }
                Out::Open(item, cite, page) => {
                    let current = cx.engine.snapshot().ok().is_some_and(|snapshot| {
                        snapshot
                            .get(&item)
                            .is_some_and(|source| source.fingerprints.cite == cite)
                    });
                    if !current {
                        continue;
                    }
                    let links = crate::picker::links::Links::for_reference(
                        &cx.engine,
                        Some(&item),
                        page,
                        &Cancellation::default(),
                    );
                    let target = if page.is_some() {
                        links.page
                    } else {
                        links.open.map(|uri| (uri, None))
                    };
                    if let Some((uri, page)) = target
                        && let Ok(id) = task_id()
                    {
                        self.task(id, PickerTask::Open { uri, page });
                    } else {
                        self.session.notice =
                            Some(crate::catalogue::say(cx.language, "picker-native-no-citation", &[]));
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
                                query: query.clone(),
                                selection: None,
                            },
                            cx.format_choices(saved),
                            &self.scope,
                            current,
                            saved,
                            false,
                        );
                        let effects = self.session.show_formats(menu, query);
                        self.run(cx, effects);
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
                Out::Stage(fact, item, cite) => {
                    let locator = match &fact {
                        known::Fact::Page(page) => page
                            .printed
                            .as_deref()
                            .and_then(ibis_sources::pdf::citable_label)
                            .as_deref()
                            .and_then(crate::picker::page_locator),
                        _ => None,
                    };
                    if known::clue(&cx.engine, &fact, cx.language, &Cancellation::default())
                        .is_some_and(|hint| matches!(hint,known::Hint::Found(r) if r.id==item && r.cite==cite))
                        && self.session.stage_page(&cx.engine, &item, locator).is_ok()
                    {
                        self.step(cx, Input::Reader);
                    } else {
                        self.session.notice =
                            Some(crate::catalogue::say(cx.language, "picker-native-no-citation", &[]));
                    }
                }
                Out::SaveKeys(keys) => {
                    match cx.engine.save_keys(&keys, &Cancellation::default()) {
                        Ok(()) => {
                            let names = keys.iter().map(|k| k.key.as_str()).collect::<Vec<_>>().join(", ");
                            self.session.confirmation = Some(crate::catalogue::say(
                                cx.language,
                                "picker-keys-saved",
                                &[("keys", &names)],
                            ));
                        }
                        Err(e) => self.session.notice = Some(save_error(cx, e.into(), "picker-save-citation-keys")),
                    }
                    self.step(
                        cx,
                        Input::Library(Some(known::Library {
                            reading: crate::picker::next_offer(),
                        })),
                    );
                }
                Out::SaveEntry(record, confirm, pdf) => {
                    use crate::online::{AddRequest, Added, Destination, add_checked};
                    let destination = match cx.source() {
                        Some(settings::LibrarySetting::Bibtex(path)) => Destination::Bibtex { path: path.clone() },
                        Some(settings::LibrarySetting::Zotero(_)) if self.session.zotero => {
                            Destination::Library { library: None }
                        }
                        _ => continue,
                    };
                    let request = AddRequest {
                        record: (*record).clone(),
                        confirm,
                        pdf: pdf.as_ref().map(|file| PathBuf::from(&file.path)),
                        destination,
                    };
                    match add_checked(
                        &cx.engine,
                        request,
                        pdf.as_ref().map(|file| &file.hash),
                        &Cancellation::default(),
                    )
                    .map(|r| r.data)
                    {
                        Ok(Added::Preview { preview }) => self.session.review = Some((record, preview, pdf)),
                        Ok(result) => {
                            let id = if matches!(
                                result,
                                Added::Zotero {
                                    attachment_saved: Some(false),
                                    ..
                                }
                            ) {
                                "picker-online-pdf-failed"
                            } else if matches!(result, Added::Existing { .. }) {
                                "picker-online-held-unnamed"
                            } else if self.session.zotero {
                                "picker-online-saved-zotero"
                            } else {
                                "picker-online-saved-bibtex"
                            };
                            self.session.confirmation = Some(crate::catalogue::say(cx.language, id, &[]));
                            self.step(
                                cx,
                                Input::Library(Some(known::Library {
                                    reading: crate::picker::next_offer(),
                                })),
                            );
                        }
                        Err(e) => self.session.notice = Some(save_error(cx, e, "picker-online-zotero")),
                    }
                }
                Out::Save(_) if self.session.correction.is_some() || self.session.refused.is_some() => (),
                Out::Save(draft) => {
                    self.session.unsaved = !cx.sample
                        && cx.choose.is_none()
                        && !cx.memory_only_draft
                        && cx.history().enabled(&cx.settings)
                        && cx.drafts.save(cx.citing.as_ref(), &draft).is_err();
                }
                Out::SetField { text, replaces } => {
                    self.set = Some(PickerSetText {
                        id: crate::picker::next_offer(),
                        selected: !text.is_empty(),
                        text,
                        after: replaces,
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

    fn current_scope(&self, cx: &Connection<'_>, saved: Option<&settings::Settings>) -> bool {
        self.scope.project.is_some() == self.project.is_some()
            && crate::picker::scope_is_current(&self.scope, saved, cx.target.as_ref(), cx.site.as_ref())
    }

    fn drag(
        &self,
        cx: &Connection<'_>,
        scene: u64,
        row: Option<usize>,
    ) -> Option<ibis_core::contract::picker::PickerDragResult> {
        let prepared = self.session.drag(&cx.engine, scene, row)?;
        let writing = self.project.as_ref();
        let project = delivery::checked_project(&cx.owner().additions, writing, Some(&prepared)).ok()?;
        settings::with_delivery_settings(&cx.settings, |saved| {
            if !self.current_scope(cx, saved) || !delivery::same_project(writing, saved) {
                return None;
            }
            let items = prepared.items();
            let _publication = cx.engine.lock_picker_delivery(&items).ok()?;
            cx.engine.still_current(&prepared).ok()?;
            if project.is_some_and(|read| !read.is_current()) {
                return None;
            }
            let copy = prepared.result().copy_content(items.len())?;
            Some(ibis_core::contract::picker::PickerDragResult {
                text: copy.text.to_owned(),
                html: copy.html.map(str::to_owned),
                rtf: copy.rtf.map(str::to_owned),
            })
        })
        .ok()?
    }

    fn hand_over(&mut self, cx: &Connection<'_>, order: Order) -> Option<()> {
        if let Some(manuscript) = &self.manuscript {
            manuscript.inspect()?;
        }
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
        owner.updates.wait(Deadline::HeldWrite.duration());
        let request = PickerDeliverRequest {
            ticket: order.ticket,
            content_hash: order.content_hash,
            intent: order.intent,
            refusal: None,
            delivery: id.clone(),
        };
        if self
            .session
            .excerpt
            .as_ref()
            .is_some_and(|excerpt| !excerpt.current(&cx.engine))
        {
            return None;
        }
        let before = self.session.excerpt.as_ref().and_then(|excerpt| excerpt.before());
        let citation = self.session.known.citation_now()?;
        let epoch = cx.history().refs.lock().epoch();
        let mut task = None;
        let lyx = front.app.as_ref().and_then(ibis_core::destination::citation_host)
            == Some(ibis_core::destination::CitationHost::Lyx);
        let mut direct = None;
        let mut editor_sent = None;
        let mut extra = None;
        let correct = |new| self.session.corrected(new);
        let change = self.session.correction.as_ref();
        if change.is_some_and(|c| !c.permits(order.action, order.live)) {
            return None;
        }
        let result = delivery::deliver(
            &cx.engine,
            &cx.settings,
            request,
            delivery::Context {
                additions: &owner.additions,
                placeholder: None,
                draft: (!cx.memory_only_draft && change.is_none())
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
                corrected: match change {
                    Some(Correction::Field { .. }) => Some(&correct),
                    _ => None,
                },
                over: match change {
                    Some(Correction::Text(over)) => Some(over),
                    _ => None,
                },
                entered: None,
                shares_references: order.shares,
                language: cx.language,
                editor: cx.editor.as_ref().map(|_| PickerEditorDelivery { copy: false }),
                for_docs: front.editor == Some(true),
                bibliography: citation.bibliography.as_ref(),
                project: self.project.as_ref(),
                word_pane: front.pane,
                keep_open: self.session.stays && change.is_none(),
            },
            |saved| match &cx.editor {
                Some(editor) => {
                    cx.editors.waiting(&editor.id) && self.scope == crate::picker::format_scope::for_editor(editor)
                }
                None => self.current_scope(cx, saved),
            },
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
                if let Some(editor) = &cx.editor {
                    if action != DeliveryAction::SendToEditor {
                        return Ok(delivery::Dispatch::Stopped);
                    }
                    if editor.copy {
                        extra = Some(PickerTask::Copy {
                            text: grant.text.clone(),
                            html: grant.html,
                            rtf: grant.rtf,
                        });
                    }
                    editor_sent = cx.editors.answer(
                        &editor.id,
                        grant.text,
                        grant.word,
                        Instant::now() + Deadline::Delivery.duration(),
                    );
                    return Ok(if editor_sent.is_some() {
                        delivery::Dispatch::Written
                    } else {
                        delivery::Dispatch::Stopped
                    });
                }
                task = Some(PickerHandOver {
                    before: before.clone(),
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
        if let Some(sent) = editor_sent {
            self.receipt(
                cx,
                order.id,
                if sent && result.is_ok() {
                    Outcome::Arrived
                } else {
                    Outcome::Unknown
                },
            );
            if sent
                && result.is_ok()
                && let Ok(id) = task_id()
            {
                if let Some(task) = extra {
                    self.extra_copy = Some(id.clone());
                    self.task(id, task);
                } else {
                    self.task(id, PickerTask::Close {});
                }
            }
            return Some(());
        }
        if let Some(sent) = direct {
            let (outcome, close) = bridge_receipt(sent, result.is_ok(), self.session.stays && change.is_none());
            self.receipt(cx, order.id, outcome);
            if let Some(close) = close {
                self.task(id, close);
            }
            return Some(());
        }
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                let text = crate::catalogue::message_in(
                    cx.language,
                    &error.problem().info.message,
                    crate::catalogue::Audience::App,
                );
                self.receipt(
                    cx,
                    order.id,
                    Outcome::NotWritten(crate::picker::details::not_taken(&text)),
                );
                return Some(());
            }
        };
        if !matches!(result.ack, Ok(delivery::Dispatch::Held)) {
            return None;
        }
        let delivery = Box::new(task?);
        let draft = self.session.delivery_draft();
        let capture = (change.is_none() && !cx.memory_only_draft && cx.history().enabled(&cx.settings))
            .then(|| {
                use crate::recents::{Cited, CitedItem, CitedVersion};
                let at_ms = crate::service::now_ms();
                let snapshot = cx.engine.snapshot().ok()?;
                let mut revisions = vec![];
                let items = draft
                    .items
                    .iter()
                    .map(|entry| {
                        let record = snapshot.get(&entry.located(&snapshot)?)?.object.as_record()?;
                        if let Some(version) = CitedVersion::capture(record, at_ms) {
                            revisions.push(version);
                        }
                        Some(CitedItem {
                            item: entry.item.clone(),
                            work: crate::picker::details::work(record)?,
                            details: entry.details.clone(),
                        })
                    })
                    .collect::<Option<Vec<_>>>();
                Some(CitationCapture {
                    revisions,
                    repeat: items.map(|items| Cited {
                        items,
                        keep_order: draft.keep_order,
                        at_ms,
                    }),
                })
            })
            .flatten();
        self.sent = Some(Sent {
            fence,
            id: id.clone(),
            order: order.id,
            until: Some(Instant::now() + Deadline::HeldWrite.duration()),
            action: delivery.action,
            field: delivery.word.is_some(),
            correcting: change.is_some(),
            retired: false,
            delivered: Delivered {
                items: result.items,
                epoch,
                capture,
                citation: (change.is_none() && !cx.memory_only_draft).then_some((
                    draft,
                    Some(SystemCitation {
                        text: citation.shown.text.clone(),
                        html: citation.shown.html.clone(),
                        rtf: citation.shown.rtf.clone(),
                    }),
                    citation.bibliography.as_ref().map(|entry| SystemCitation {
                        text: entry.content.text.clone(),
                        html: entry.html.clone(),
                        rtf: entry.rtf.clone(),
                    }),
                )),
                reference_list: self.list.as_ref().and_then(|list| Some((list.clone(), list.epoch()?))),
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
        if !matches!(
            task,
            PickerTask::Deliver { .. } | PickerTask::Copy { .. } | PickerTask::Close {}
        ) {
            if self.actions.len() == 64 {
                self.actions.pop_front();
            }
            self.actions.push_back(id.clone());
        }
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

// Writer and LyX write directly, so no shell paste will hide the picker.
// A failed final record cannot undo a send the bridge already made.
fn bridge_receipt(sent: DestinationSend, recorded: bool, stays: bool) -> (Outcome, Option<PickerTask>) {
    match (sent, recorded) {
        (DestinationSend::Confirmed, true) => (Outcome::Arrived, (!stays).then_some(PickerTask::Close {})),
        _ => (Outcome::Unknown, None),
    }
}

#[test]
fn only_a_confirmed_bridge_write_closes_an_unpinned_picker() {
    use DestinationSend::{Confirmed, Unconfirmed};
    assert!(matches!(
        bridge_receipt(Confirmed, true, false),
        (Outcome::Arrived, Some(PickerTask::Close {}))
    ));
    assert!(matches!(
        bridge_receipt(Confirmed, true, true),
        (Outcome::Arrived, None)
    ));
    assert!(matches!(
        bridge_receipt(Unconfirmed, true, false),
        (Outcome::Unknown, None)
    ));
    assert!(matches!(
        bridge_receipt(Confirmed, false, false),
        (Outcome::Unknown, None)
    ));
}

fn save_error(cx: &Connection<'_>, error: EngineError, action: &str) -> String {
    if error.reason == Some(ibis_core::contract::ErrorReason::ZoteroAddAuthorization) && cx.engine.ask_zotero().is_ok()
    {
        let label = crate::catalogue::say(cx.language, action, &[]);
        crate::catalogue::say(cx.language, "picker-zotero-asks", &[("action", &label)])
    } else {
        crate::catalogue::error(&error, crate::catalogue::Audience::App)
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
        let project = result
            .format_scope
            .project
            .as_deref()
            .and_then(|name| settings::writings::find(saved.cites().ok()?, name).ok().cloned());
        let document = match &self.writer_binding {
            WriterBinding::Unverified => Some((PickerDocument::Unavailable {}, true)),
            WriterBinding::Verified {
                correction: Some(asked),
                ..
            } => Some((
                PickerDocument::Word {
                    style: asked.style.clone(),
                    citation: Some(serde_json::to_string(asked).unwrap_or_default()),
                },
                true,
            )),
            _ => presentation.document.map(|d| (d, false)),
        };
        if !pane
            && !self.sample
            && self.editor.is_none()
            && let Some(path) = project.as_ref().and_then(|writing| writing.bibliography.as_deref())
        {
            self.owner().additions.learn(path);
        }
        let refusal = presentation
            .copy
            .or_else(|| self.opening_paste_refusal(result.paste_enabled))
            .or_else(|| (!presentation.paste_ready).then_some(CopyReason::PasteUnavailable));
        let format = self
            .writer_style
            .clone()
            .or_else(|| opening.manuscript.as_ref().map(|doc| doc.format.to_owned()))
            .or_else(|| result.format_scope.format.clone());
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
            refusal: refusal.filter(|_| !pane && self.editor.is_none()),
            pastes: presentation.paste_ready && !pane,
            fields: choices.word_fields || pane && self.target.is_none(),
            correcting: false,
            pane,
            editor: self.editor.as_ref().map(|e| e.docs),
            form: self.editor.as_ref().map(|e| e.form).unwrap_or_default(),
            writer: !pane
                && saved
                    .cites()
                    .is_ok_and(|s| delivery::writer_ready(self.target.as_ref(), s.portable.paste)),
            format,
            locale: choices.citation_locale.clone(),
        };
        let mut session = citing::Session::new(result.revision, opening.language, recent);
        session.manuscript = opening.suggested.clone();
        session.why = {
            use ibis_core::destination::{FormatFrom::*, FormatKind};
            let scope = &result.format_scope;
            let kind = crate::catalogue::say(
                self.language,
                if scope.kind == FormatKind::Keys {
                    "picker-why-keys"
                } else {
                    "picker-why-documents"
                },
                &[],
            );
            let reason = match scope.from {
                Writing => Some((
                    "picker-why-project",
                    "project",
                    scope.project.as_deref().unwrap_or_default(),
                )),
                App => Some((
                    "picker-why-remembered",
                    "app",
                    scope.remembered_for.as_deref().unwrap_or_default(),
                )),
                Yours => Some(("picker-why-yours", "kind", kind.as_str())),
                Suggestion => Some(("picker-why-suggestion", "kind", kind.as_str())),
                Editor | GoogleDocs => None,
            };
            reason.map(|(id, key, extra)| crate::catalogue::say(self.language, id, &[("format", &name), (key, extra)]))
        };
        session.controls = choices;
        session.fixed_style = pane || self.editor.is_some() || self.writer_style.is_some();
        session.step(Input::Front(front));
        let status = result.status.clone();
        let mut sent = None;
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
            let same_app = earlier.session.known.front.app == self.target;
            session.resume(&mut earlier.session, opening.same_document && same_app);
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
        // A different library has its own draft. Only the words cross over,
        // so neither a row choice nor a delayed result from the old one can.
        if !opening.continuing
            && (opening.reload || opening.restore)
            && let Some(earlier) = &self.runner
        {
            session
                .person
                .field
                .retype(earlier.session.person.field.text(), 0, opening.language);
        }
        let set = (!session.person.field.is_empty()).then(|| PickerSetText {
            id: crate::picker::next_offer(),
            after: 0,
            text: session.person.field.text().to_owned(),
            selected: false,
        });
        // Library reading and processor construction can run in parallel.
        // Key formats leave the formatter worker unstarted.
        if let Some(output) = session.current_style().and_then(crate::outputs::find)
            && let ibis_core::contract::OutputSpec::Csl { style } = &output.output
        {
            self.engine.warm_style(style, session.known.front.locale.as_deref());
        }
        // Share the ticket lock across openings on this engine.
        let entries = self.runner.take().map(|r| r.entries.clone()).unwrap_or_default();
        let list = opening
            .app_run
            .as_deref()
            .filter(|_| {
                !self.sample && !self.memory_only_draft && self.choose.is_none() && history.enabled(&self.settings)
            })
            .and_then(|run| history.app_runs.open(run, self.target.as_ref()));
        if !self.sample && !self.memory_only_draft && self.choose.is_none() && history.enabled(&self.settings) {
            session.last = history.last(&self.settings).map(Arc::new);
        }
        let epoch = history.refs.lock().epoch();
        session.restrict_repeats(
            history.enabled(&self.settings).then_some(*epoch),
            self.document_scope().as_ref(),
        );
        self.runner = Some(Runner {
            epoch,
            switch_to: None,
            manuscript: opening.manuscript.clone(),
            document,
            initial: None,
            bound: false,
            list,
            session,
            scope: result.format_scope.clone(),
            project,
            jobs: BTreeMap::new(),
            answers,
            send,
            entries,
            news: VecDeque::new(),
            set,
            guard: None,
            pending: None,
            extra_copy: None,
            actions: VecDeque::new(),
            sent,
            double_click: result.double_click_sends,
            format: name,
            status,
        });
    }

    pub(super) fn library_for_picker(&mut self, ready: bool) {
        if let Some(mut r) = self.runner.take() {
            if ready && let Some((fact, writer)) = r.document.take() {
                r.capture(self, fact, writer);
                if let Some(initial) = r.initial.take()
                    && r.session.correction.is_none()
                    && r.session.refused.is_none()
                {
                    let what = r.session.resolve(initial.scene, initial.what);
                    r.step(
                        self,
                        Input::Press {
                            opening: initial.opening,
                            screen: initial.scene,
                            what,
                        },
                    );
                }
            }
            let writable = ready
                && r.manuscript.is_none()
                && r.session.correction.is_none()
                && r.session.refused.is_none()
                && !self.sample
                && !self.memory_only_draft
                && !r.session.known.front.pane
                && self.choose.is_none();
            r.session.zotero = writable && matches!(self.source(), Some(settings::LibrarySetting::Zotero(_)));
            r.session.save_entry = writable
                && (matches!(self.source(), Some(settings::LibrarySetting::Bibtex(_)))
                    || (r.session.zotero && self.engine.default_add_library().is_some()));
            r.session.online = r.session.save_entry
                && settings::load(&self.settings)
                    .cites()
                    .is_ok_and(|s| s.portable.online_actions());
            r.session.repeats = if ready { self.repeats() } else { vec![] };
            if ready {
                r.read_list(self);
            } else {
                r.session.list = None;
            }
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
        if !self.sample && self.choose.is_none() && !self.memory_only_draft && r.session.correction.is_none() {
            let waiting = self.owner().additions.awaiting_confirmation();
            if r.session.proposals != waiting {
                r.session.proposals = waiting;
                r.draw();
            }
        }
        while let Ok((job, answer)) = r.answers.try_recv() {
            if r.jobs.remove(&job).is_some() {
                r.step(
                    self,
                    Input::Answer {
                        job,
                        answer: Box::new(answer),
                    },
                );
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
                    Input::Library((!self.file_missing()).then(|| known::Library {
                        reading: crate::picker::next_offer(),
                    })),
                );
            }
            // A saved Zotero library reports a failed refresh on its search rows.
            // Retry on the next edit, while those rows are still current.
            let retry_zotero = r.session.known.rows_now(&r.session.person).is_some_and(|rows| {
                rows.status.iter().any(|status| {
                    status.cause == PickerProblemKind::LibraryRefreshFailed && status.fix == Some(PickerFix::OpenZotero)
                })
            });
            if (std::mem::take(&mut self.retired) || self.retained_failure.is_some() || retry_zotero)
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
        let heard = r.heard();
        self.runner = Some(r);
        Ok(heard)
    }

    pub(super) fn pressed(&mut self, press: PickerPress) -> Result<PickerHeard, EngineError> {
        // Observations about the shell are not input from the person.
        if matches!(
            press.what,
            PickerTouch::Manager { .. } | PickerTouch::Shown { .. } | PickerTouch::Used { .. }
        ) {
            return Ok(PickerHeard::default());
        }
        let mut r = self.runner.take().ok_or(ErrorCode::BadInput)?;
        if press.opening == r.session.opening {
            if let PickerTouch::Drag { provider, row } = &press.what {
                r.step(self, Input::Drag);
                if !self.sample
                    && !self.memory_only_draft
                    && self.choose.is_none()
                    && provider.len() <= 128
                    && let Some(content) = r.drag(self, press.scene, *row)
                    && let Ok(id) = task_id()
                {
                    r.draw();
                    r.task(
                        id,
                        PickerTask::Drag {
                            provider: provider.clone(),
                            content,
                        },
                    );
                } else if !self.sample && self.choose.is_none() {
                    r.session.notice = Some(crate::catalogue::say(self.language, "picker-delivery-stopped", &[]));
                    r.draw();
                }
                self.runner = Some(r);
                return Ok(PickerHeard::default());
            }
            if r.document.is_some() && matches!(press.what, PickerTouch::Selected { .. }) {
                r.initial = Some(press);
                self.runner = Some(r);
                return Ok(PickerHeard::default());
            }
            if !self.sample && self.editor.is_none() && self.choose.is_none() && !r.session.known.front.pane {
                let fact = match &press.what {
                    PickerTouch::Cursor { before, after } => Some(PickerDocument::Text {
                        before: before.clone(),
                        after: after.clone(),
                        selected: None,
                    }),
                    PickerTouch::CitationHere { citation } => Some(PickerDocument::Word {
                        style: None,
                        citation: Some(citation.clone()),
                    }),
                    _ => None,
                };
                if let Some(fact) = fact
                    && !r.bound
                    && r.document.is_none()
                    && r.session.accepts_document(press.scene)
                {
                    if r.session.known.library.is_none() {
                        r.document = Some((fact, false));
                    } else {
                        r.capture(self, fact, false);
                    }
                }
            }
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
            let leave = matches!(press.what, PickerTouch::Leave {});
            let cancel = matches!(
                press.what,
                PickerTouch::Leave {}
                    | PickerTouch::Composing {}
                    | PickerTouch::Front { .. }
                    | PickerTouch::DocumentStyle { .. }
            );
            let what = if self.sample
                && matches!(
                    &press.what,
                    PickerTouch::Drop { .. } | PickerTouch::Browser { .. } | PickerTouch::Page { .. }
                ) {
                Press::Cancel
            } else {
                match press.what {
                    PickerTouch::Passage {
                        cite,
                        attachment,
                        pdf_page,
                        words,
                        quoting,
                    } => Press::Excerpt(
                        r.session
                            .review_excerpt(&self.engine, press.scene, attachment, pdf_page, words, quoting)
                            .filter(|review| cite.as_ref().is_none_or(|seen| seen == &review.cite)),
                    ),
                    what => r.session.resolve(press.scene, what),
                }
            };
            if matches!(what, Press::Reopen(_)) && r.session.correction.is_none() {
                r.session.last = self.history().last(&self.settings).map(Arc::new);
                r.session.repeats = self.repeats();
                r.read_list(self);
            }
            if leave && self.editor.is_some() {
                self.leave_editor();
            }
            let escape = matches!(what, Press::Escape);
            if (escape || cancel)
                && let Some((order, _)) = r.pending.take()
            {
                r.receipt(self, order.id, r.stopped("picker-delivery-stopped"));
            } else {
                let close = r.session.closes(&what);
                r.guard = press.clipboard_guard;
                let start = r.news.len();
                r.step(
                    self,
                    Input::Press {
                        opening: press.opening,
                        screen: press.scene,
                        what,
                    },
                );
                // The app checks reader and other action targets against
                // the scene produced by this press, even when it closed a menu.
                let mut tasks = r.news.split_off(start);
                r.draw();
                r.news.append(&mut tasks);
                if close {
                    self.leave_editor();
                }
                if close && let Ok(id) = task_id() {
                    r.task(id, PickerTask::Close {});
                }
            }
        }
        let heard = r.heard();
        self.runner = Some(r);
        Ok(heard)
    }

    pub(super) fn done(&mut self, done: PickerDone) -> Result<PickerHeard, EngineError> {
        let mut r = self.runner.take().ok_or(ErrorCode::BadInput)?;
        if let Some(at) = r.actions.iter().position(|id| *id == done.id) {
            r.actions.remove(at);
            // No current action asks for a path or for captured text. Never
            // let an unsolicited payload replace a newer search.
            if !matches!(done.outcome, PickerOutcome::Done {}) {
                r.session.notice = Some(crate::catalogue::say(
                    self.language,
                    "picker-native-request-failed",
                    &[],
                ));
                r.draw();
            }
        } else if r.extra_copy.as_ref() == Some(&done.id) {
            r.extra_copy = None;
            if matches!(done.outcome, PickerOutcome::Done {}) {
                if let Ok(id) = task_id() {
                    r.task(id, PickerTask::Close {});
                }
            } else {
                r.session.notice = Some(crate::catalogue::say(
                    self.language,
                    "picker-delivery-sent-copy-failed",
                    &[],
                ));
                r.draw();
            }
        } else if let Some(mut sent) = r.sent.take_if(|sent| sent.id == done.id) {
            let (effect, word) = match done.outcome {
                PickerOutcome::Delivered { effect, word }
                    if match effect {
                        DeliveryEffect::WordInserted {} => {
                            sent.field
                                && matches!(
                                    &word,
                                    None | Some(
                                        WordInsertion::Written { .. } | WordInsertion::WrittenWithWarning { .. }
                                    )
                                )
                        }
                        DeliveryEffect::PasteSent {} => {
                            !sent.field && (sent.action == DeliveryAction::Paste || self.memory_only_draft)
                        }
                        DeliveryEffect::Copied { .. } => !self.memory_only_draft && !sent.correcting && !sent.field,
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
            let outcome = if record.is_err() {
                Outcome::Unknown
            } else {
                match effect {
                    DeliveryEffect::Unknown { .. } => Outcome::Unknown,
                    DeliveryEffect::Stopped {} | DeliveryEffect::WriteFailed {} => {
                        if let Some(owed) = sent.delivered.owed.take() {
                            owed.failed();
                        }
                        if matches!(effect, DeliveryEffect::Stopped {}) && (sent.correcting || sent.field) {
                            r.stopped("picker-document-unavailable")
                        } else {
                            Outcome::NotWritten(crate::picker::details::not_taken(&receipt.text))
                        }
                    }
                    _ => {
                        if let Some(owed) = sent.delivered.owed.take() {
                            owed.arrived();
                        }
                        if !sent.retired {
                            r.session.confirmation = Some(receipt.text);
                        }
                        self.record_delivery(sent.delivered);
                        if !sent.retired && !self.memory_only_draft {
                            r.session.last = self.history().last(&self.settings).map(Arc::new);
                            r.session.repeats = self.repeats();
                            r.read_list(self);
                        }
                        Outcome::Arrived
                    }
                }
            };
            if !sent.retired {
                r.receipt(self, sent.order, outcome);
            }
        }
        let heard = r.heard();
        self.runner = Some(r);
        Ok(heard)
    }
}

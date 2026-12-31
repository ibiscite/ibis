//! The ordered side of a picker connection. Workers only answer questions.
//! Only this thread changes the session, publishes scenes and hands out tasks.
mod files;
mod notices;
mod questions;

use super::*;
use crate::method::Deadline;
use crate::picker::DocumentEnd;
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

/// How often Ibis looks whether a slow Writer is done.
const ASK_WRITER: std::time::Duration = std::time::Duration::from_millis(100);
/// How long an app may take to put its window away.
const AWAY: std::time::Duration = std::time::Duration::from_secs(2);

/// A citation for Writer that waits for the picker to leave.
struct Away {
    id: DeliveryId,
    order: Order,
    /// When Return was pressed. The cursor of that moment is where it goes.
    returned: Instant,
    until: Instant,
    /// Whether the picker left, once the app has said so.
    gone: Option<bool>,
}

pub(super) struct Runner {
    notify_on_open: Option<PickerPresentation>,
    notice: Option<notices::Notice>,
    pub(super) epoch: Arc<u64>,
    pub(super) switch_to: Option<document::Manuscript>,
    pub(super) manuscript: Option<document::Manuscript>,
    document: Option<(PickerDocument, bool)>,
    initial: Option<PickerPress>,
    bound: bool,
    pub(super) session: citing::Session,
    library_until: Option<Instant>,
    removal_until: Option<(u64, Instant)>,
    paused: Option<(u64, std::time::Duration)>,
    active_at: Instant,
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
    /// Writer gets this one once the picker is out of the way.
    away: Option<Away>,
    extra_copy: Option<DeliveryId>,
    word_command: Option<DeliveryId>,
    actions: VecDeque<DeliveryId>,
    save: Option<files::Save>,
    exporting: Option<(DeliveryId, ibis_core::contract::Fingerprint)>,
    choosing: Option<(DeliveryId, u64, Option<Fingerprint>)>,
    capture: Option<(DeliveryId, u64, PickerCapture)>,
    sent: Option<Sent>,
    at_work: Option<AtWork>,
    double_click: bool,
    format: String,
    pub(super) status: Vec<PickerStatus>,
}

struct Sent {
    /// The exact grant, kept only until this opening hears the result.
    receipt_text: Option<String>,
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

/// Writer took this citation and was not done when its request ended.
struct AtWork {
    work: crate::libreoffice::AtWork,
    id: DeliveryId,
    order: u64,
    /// A correction starts no history.
    correcting: bool,
    stays: bool,
    retired: bool,
    delivered: Delivered,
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
        self.sent
            .as_ref()
            .and_then(|sent| sent.until)
            .into_iter()
            .chain(self.away.as_ref().map(|away| away.until))
            .chain(self.at_work.is_some().then(|| Instant::now() + ASK_WRITER))
            .chain(self.library_until)
            .chain(self.removal_until.map(|(_, until)| until))
            .min()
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
        questions::start(cancel.clone(), move || {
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
        });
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
        if self.session.correction.is_some() || self.scope.requires_bibliography {
            self.session.list = None;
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
        if self.session.library_undo.is_none() {
            self.library_until = None;
        }
        let removed = self.session.removed.as_ref().map(|(id, _)| *id);
        if removed != self.removal_until.map(|(id, _)| id) {
            self.removal_until = removed.map(|id| (id, Instant::now() + std::time::Duration::from_secs(6)));
        }
        let mut scene = self.session.scene(
            if self.document.is_none() {
                self.set.clone()
            } else {
                None
            },
            self.double_click,
            &self.format,
            &self.status,
        );
        if self
            .paused
            .is_some_and(|(id, _)| scene.says.first().is_none_or(|say| say.id != id))
        {
            self.paused = None;
        }
        if let Some(notice) = &mut self.notice {
            notice.draw(&mut scene, &self.session);
        }
        self.news.push_back(Event::Scene { scene: Arc::new(scene) });
    }

    fn step(&mut self, cx: &Connection<'_>, input: Input) {
        if matches!(input, Input::Press { .. } | Input::Typed { .. }) {
            self.active_at = Instant::now();
            if !matches!(
                input,
                Input::Press {
                    what: Press::Cancel | Press::Rejected,
                    ..
                }
            ) {
                self.notice = None;
                self.notify_on_open = None;
            }
        }
        // A file picker can outlive the proposal. Even clearing newly typed
        // words must not revive a save that belonged to an earlier screen.
        if matches!(
            input,
            Input::Typed { .. }
                | Input::Library(_)
                | Input::Front(_)
                | Input::Press {
                    what: Press::Escape,
                    ..
                }
        ) {
            self.exporting = None;
        }
        if let Input::Library(library) = &input {
            self.session.files = if library.is_some() && self.session.can_open_files() {
                citing::files::Files::index(&cx.engine)
            } else {
                Default::default()
            };
        }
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
                    let loaded = settings::load_at_once(&cx.settings);
                    let permitted = loaded.cites().is_ok_and(|saved| {
                        offer.permitted(saved)
                            && self.scope.project.is_none()
                            && saved.chosen() == cx.source()
                            && crate::picker::scope_is_current(
                                &self.scope,
                                Some(saved),
                                cx.target.as_ref(),
                                cx.site.as_ref(),
                                cx.text,
                            )
                    });
                    match permitted.then(|| offer.inspect()).flatten() {
                        Some(checked) if offer.file().is_none() => {
                            self.session.manuscript = loaded.cites().ok().map(|saved| checked.review(saved));
                        }
                        Some(checked) => {
                            let Some(file) = checked.file() else { continue };
                            let library = cx.services.checks.session(Some(Selection::file(file.to_owned())));
                            let read = (cx.services.engine)().and_then(|engine| {
                                library.load(
                                    engine.with_online_settings(cx.settings.clone()),
                                    false,
                                    &Cancellation::default(),
                                )
                            });
                            if !read.is_ok_and(|read| read.engine.reads_current_files()) {
                                self.session.notice =
                                    Some(crate::catalogue::say(cx.language, "picker-manuscript-unavailable", &[]));
                                continue;
                            }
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
                        let origin = source.object.as_record().and_then(|record| {
                            let key = record.citation_key().ok()??;
                            let sources = record
                                .citation_keys
                                .iter()
                                .map(|claim| crate::catalogue::say(cx.language, claim.source.label_id(), &[]))
                                .collect::<Vec<_>>()
                                .join(", ");
                            Some(crate::catalogue::say(
                                cx.language,
                                "picker-key-origin",
                                &[("key", key), ("sources", &sources)],
                            ))
                        });
                        let mut paper = citing::Session::paper_summary(&row, origin);
                        if self.session.can_open_files() {
                            paper.file_uri = cx.engine.reference_pdf(&item, &Cancellation::default()).ok().flatten();
                            cx.show_peek_history(&item, &mut paper);
                        }
                        self.session.paper = Some((row, paper));
                        let mut work = vec![];
                        self.session.ask_panels(&mut work);
                        self.run(cx, work);
                    }
                }
                Out::One(request) => {
                    if let Some(task) = request.task(&self.session, &cx.engine)
                        && let Ok(id) = task_id()
                    {
                        self.task(id, task);
                    } else {
                        self.session.notice = Some(crate::catalogue::say(cx.language, request.unavailable(), &[]));
                    }
                }
                Out::File(target, action) => self.file(cx, target, action),
                Out::Read(item, cite, printed, words) => {
                    if !self.session.can_open_files() {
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
                        self.task(
                            id,
                            PickerTask::Read {
                                item,
                                attachment: None,
                                printed,
                                words,
                            },
                        );
                    } else {
                        self.session.notice = Some(crate::catalogue::say(cx.language, "preview-error-no-pdf", &[]));
                    }
                }
                Out::Recover(action) => self.recover(cx, action),
                Out::Open(item, cite, page) => {
                    let current = cx.engine.snapshot().ok().is_some_and(|snapshot| {
                        snapshot
                            .get(&item)
                            .is_some_and(|source| source.fingerprints.cite == cite)
                    });
                    if !current {
                        continue;
                    }
                    let page = page.map(|printed| {
                        let places = cx
                            .history()
                            .enabled(&cx.settings)
                            .then(|| PdfPlaces::beside(&cx.settings));
                        cx.engine
                            .printed_page(&item, &printed.to_string(), places.as_ref(), &Cancellation::default())
                            .unwrap_or(printed)
                    });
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
                        self.session.notice = Some(crate::catalogue::say(
                            cx.language,
                            if page.is_some() {
                                "palette-page-example"
                            } else {
                                "open-reference-missing"
                            },
                            &[],
                        ));
                    }
                }
                Out::Task(task) => {
                    if let PickerTask::Share { works } = &task
                        && !cx.engine.snapshot().is_ok_and(|snapshot| {
                            works.iter().all(|work| {
                                snapshot
                                    .get(&work.item)
                                    .is_some_and(|row| row.fingerprints.cite == work.cite)
                            })
                        })
                    {
                        self.session.notice =
                            Some(crate::catalogue::say(cx.language, "picker-native-engine-changed", &[]));
                        continue;
                    }
                    if let Ok(id) = task_id() {
                        if let PickerTask::Capture { source } = &task {
                            self.capture = Some((id.clone(), self.session.person.field.number(), *source));
                        }
                        if matches!(task, PickerTask::ChooseFile { .. }) {
                            self.choosing = Some((
                                id.clone(),
                                self.session.person.field.number(),
                                self.session.review.as_ref().map(|r| r.preview.changes.confirm.clone()),
                            ));
                        }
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
                            &query,
                            cx.format_choices(saved),
                            &self.scope,
                            current,
                        );
                        let effects = self.session.show_formats(menu, query);
                        self.run(cx, effects);
                    }
                }
                Out::ResizeText(from, to) => {
                    match cx.owner().change(|saved| {
                        // A Settings window may have changed the size since this button was drawn.
                        if saved.portable.text_size() == from {
                            saved.portable.text_size =
                                (to != ibis_core::contract::settings::TextSize::Default).then_some(to);
                        }
                        Ok::<_, settings::SettingsError>(())
                    }) {
                        Ok((saved, ())) => self.session.controls.text_size = saved.portable.text_size(),
                        Err(_) => {
                            self.session.notice =
                                Some(crate::catalogue::say(cx.language, "settings-choice-failed", &[]))
                        }
                    }
                }
                Out::ChangeFormat(change) => {
                    let pin = matches!(*change, PickerChangeFormatRequest::Pin { .. });
                    match crate::picker::change_format(
                        *change,
                        &cx.owner(),
                        cx.target.as_ref(),
                        cx.site.as_ref(),
                        cx.text,
                    ) {
                        Ok(_) if pin => {
                            self.run(cx, vec![Out::Formats(String::new())]);
                        }
                        Ok(scope) => {
                            self.scope = scope.clone();
                            self.session.scope = Some(scope);
                            let mut front = self.session.known.front.clone();
                            front.format = self.scope.format.clone();
                            self.format = front
                                .format
                                .as_deref()
                                .and_then(crate::outputs::find)
                                .map(|f| crate::picker::output_name(&f, cx.language))
                                .unwrap_or_else(|| crate::catalogue::say(cx.language, "citations-unlisted", &[]));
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
                        known::Fact::Page(page) => match known::reader_locator(page) {
                            Ok(locator) => locator,
                            Err(()) => continue,
                        },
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
                Out::Enable(request) => {
                    let current = match request.as_ref() {
                        Press::Lookup(query, token) => {
                            crate::online::Disclosure::new(&cx.engine, query).is_some_and(|d| d.token() == *token)
                        }
                        // CheckPdf reads the file again and checks both hash and disclosure before sending.
                        Press::CheckPdf(_) => true,
                        _ => false,
                    };
                    if current
                        && cx
                            .owner()
                            .change(|saved| {
                                saved.portable.set_online_actions(true);
                                Ok::<_, settings::SettingsError>(())
                            })
                            .is_ok()
                    {
                        let mut effects = vec![];
                        self.session.enabled(*request, &mut effects);
                        self.run(cx, effects);
                    } else {
                        self.session.notice = Some(crate::catalogue::say(cx.language, "picker-delivery-stopped", &[]));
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
                        Err(e) => self.session.notice = Some(cx.refused(e.into())),
                    }
                    self.step(
                        cx,
                        Input::Library(Some(known::Library {
                            reading: crate::picker::next_offer(),
                        })),
                    );
                }
                Out::SaveEntry(record, confirm, pdf, send, file) => {
                    use crate::online::{AddRequest, Added, Destination, add_checked};
                    let destination = if let Some(path) = &file {
                        Destination::Bibtex { path: path.clone() }
                    } else {
                        match cx.source() {
                            Some(settings::LibrarySetting::Bibtex(path)) => Destination::Bibtex { path: path.clone() },
                            Some(settings::LibrarySetting::Zotero(_)) if self.session.zotero => {
                                Destination::Library { library: None }
                            }
                            _ => continue,
                        }
                    };
                    let zotero = matches!(destination, Destination::Library { .. });
                    let request = AddRequest {
                        record: (*record).clone(),
                        confirm,
                        create: false,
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
                        Ok(Added::Preview { preview }) => {
                            self.session.review = Some(citing::Review {
                                record,
                                preview: *preview,
                                pdf,
                                file,
                            })
                        }
                        Ok(result) => {
                            self.session.entry_undo = match &result {
                                Added::Bibtex { undo, .. } | Added::Zotero { undo, .. } => undo.clone(),
                                _ => None,
                            };
                            let mut receipt =
                                crate::catalogue::addition(Some(cx.language), &result).unwrap_or_else(|| {
                                    crate::catalogue::say(cx.language, "picker-online-held-unnamed", &[])
                                });
                            if pdf.is_some() && matches!(result, Added::Existing { .. }) {
                                let place = if zotero { "zotero" } else { "file" };
                                receipt.push(' ');
                                receipt.push_str(&crate::catalogue::say(
                                    cx.language,
                                    "picker-online-pdf-held",
                                    &[("where", place)],
                                ));
                            }
                            self.session.confirmation = Some(receipt);
                            self.step(
                                cx,
                                Input::Library(Some(known::Library {
                                    reading: crate::picker::next_offer(),
                                })),
                            );
                            if send {
                                let saved = match &result {
                                    Added::Existing { record }
                                    | Added::Bibtex { record, .. }
                                    | Added::Zotero {
                                        record: Some(record), ..
                                    } => Some(record),
                                    _ => None,
                                };
                                let row = saved.and_then(|record| {
                                    let snapshot = cx.engine.snapshot().ok()?;
                                    let object = snapshot.get(&record.id)?;
                                    if object.object.as_record()?.csl != record.csl {
                                        return None;
                                    }
                                    crate::picker::row(object, cx.language, Default::default())
                                });
                                if let Some(row) = row {
                                    let mut effects = vec![];
                                    let draft = crate::picker::draft::PickerDraft {
                                        items: vec![crate::picker::draft::KeptItem::new(
                                            &row,
                                            &PickerDetails::default(),
                                            false,
                                        )],
                                        ..Default::default()
                                    };
                                    self.session.prepare(draft, &mut effects);
                                    self.session.ask(&mut effects);
                                    self.run(cx, effects);
                                } else {
                                    self.session.notice = Some(crate::catalogue::say(
                                        cx.language,
                                        "picker-native-citation-unavailable",
                                        &[],
                                    ));
                                }
                            }
                        }
                        Err(e) => self.session.notice = Some(cx.refused(e)),
                    }
                }
                Out::Save(_) if self.session.correction.is_some() || self.session.refused.is_some() => (),
                Out::Save(draft) => {
                    self.session.unsaved = self.session.desktop()
                        && cx.history().enabled(&cx.settings)
                        && cx
                            .drafts
                            .save_for(cx.citing.as_ref(), &draft, destination(cx.target.as_ref()))
                            .is_err();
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

    fn decide_output(
        &mut self,
        cx: &Connection<'_>,
        id: &ibis_core::contract::Fingerprint,
        decision: PickerOutputDecision,
        file: Option<String>,
    ) {
        use crate::picker::assistant;
        // The confirmation digest, displayed titles and export must all refer to the same records.
        let Ok(snapshot) = cx.engine.snapshot() else { return };
        let engine = crate::Engine::from_snapshot(snapshot.clone());
        let answer = assistant::decide(&engine, &cx.settings, id, decision, |proposal| {
            match (proposal.kind, file) {
                (PickerOutputKind::Insert, None) => proposal
                    .items
                    .iter()
                    .map(|item| {
                        let row = crate::picker::row(snapshot.get(item)?, cx.language, Default::default())?;
                        Some(crate::picker::draft::KeptItem::new(
                            &row,
                            &PickerDetails::default(),
                            false,
                        ))
                    })
                    .collect::<Option<Vec<_>>>()
                    .map(Some)
                    .ok_or_else(|| EngineError::new(ErrorCode::BadInput)),
                (PickerOutputKind::Export, Some(path)) => {
                    engine.share(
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
                            destination: Some(PathBuf::from(path)),
                            dialect: None,
                        },
                        &Cancellation::default(),
                    )?;
                    Ok(None)
                }
                _ => Err(ErrorCode::BadInput.into()),
            }
        });
        self.session.output = assistant::describe(&cx.engine, &cx.settings, cx.language);
        match answer {
            Ok(Some(Some(items))) => {
                let mut effects = vec![];
                self.session.stage_output(items, &mut effects);
                self.run(cx, effects);
            }
            Ok(Some(None)) => {
                self.session.confirmation =
                    Some(crate::catalogue::say(cx.language, "picker-assistant-export-done", &[]))
            }
            Err(error) => self.session.notice = Some(crate::catalogue::error(&error, crate::catalogue::Audience::App)),
            Ok(None) => (),
        }
    }

    fn recover(&mut self, cx: &Connection<'_>, action: citing::Recovery) {
        use citing::Recovery;
        match action {
            Recovery::Assistant(id, decision)
                if self.session.reviews_output() && self.session.output.as_ref().is_some_and(|p| p.0 == id) =>
            {
                use ibis_core::contract::picker::{PickerOutputDecision, PickerOutputKind};
                if decision == PickerOutputDecision::Review
                    && self
                        .session
                        .output
                        .as_ref()
                        .is_some_and(|p| p.1 == PickerOutputKind::Export)
                {
                    if let Ok(task) = task_id()
                        && self.exporting.is_none()
                    {
                        self.exporting = Some((task.clone(), id));
                        self.task(
                            task,
                            PickerTask::SaveFile {
                                replace: false,
                                title: crate::catalogue::say(cx.language, "picker-assistant-export", &[]),
                                name: "references.zip".into(),
                            },
                        );
                    }
                } else {
                    self.decide_output(cx, &id, decision, None);
                }
            }
            Recovery::Library(token) if self.session.library_undo == Some(token) => {
                self.library_until = None;
                self.session.library_undo = None;
                if cx.owner().undo_reset(token).is_ok() {
                    if let Ok(id) = task_id() {
                        self.task(id, PickerTask::Reload {});
                    }
                } else {
                    self.session.notice =
                        Some(crate::catalogue::say(cx.language, "picker-native-nothing-to-undo", &[]));
                }
            }
            Recovery::Project(id, decision) if self.session.project_problem.as_ref().is_some_and(|p| p.id == id) => {
                match cx.owner().additions.decide(&id, decision) {
                    Ok(Some(text)) if self.session.person.field.is_empty() => {
                        let replaces = self.session.person.field.number();
                        self.session.person.field.retype(&text, replaces, cx.language);
                        let mut out = vec![Out::SetField { text, replaces }];
                        self.session.ask(&mut out);
                        self.run(cx, out);
                    }
                    Err(error) => self.session.notice = Some(cx.refused(error)),
                    _ => (),
                }
            }
            Recovery::Addition(undo) if self.session.entry_undo.as_ref() == Some(&undo) => {
                self.session.entry_undo = None;
                match crate::online::undo(
                    &cx.engine,
                    crate::online::UndoRequest { undo },
                    &Cancellation::default(),
                ) {
                    Ok(answer) => {
                        let pdfs: Vec<_> = answer.data.pdf.into_iter().collect();
                        self.session.confirmation =
                            crate::catalogue::left(Some(cx.language), &pdfs, &answer.data.claims);
                        self.step(
                            cx,
                            Input::Library(Some(known::Library {
                                reading: crate::picker::next_offer(),
                            })),
                        );
                    }
                    Err(error) => self.session.notice = Some(cx.refused(error)),
                }
            }
            _ => (),
        }
    }

    fn receipt(&mut self, cx: &Connection<'_>, order: u64, outcome: Outcome) {
        self.step(cx, Input::Receipt { order, outcome });
        self.draw();
    }

    /// Remember a citation a bridge put in.
    fn landed(&mut self, cx: &Connection<'_>, mut delivered: Delivered) {
        if delivered.rememberable() && cx.history().record(&cx.settings, &mut delivered) {
            self.session.repeats = cx.repeats(&self.session);
            self.read_list(cx);
        }
    }

    /// Settle a citation Writer still worked on, once it has ended.
    fn ask_writer(&mut self, cx: &Connection<'_>) {
        let Some(end) = self.at_work.as_ref().and_then(|at| at.work.ended()) else {
            return;
        };
        let Some(mut at) = self.at_work.take() else { return };
        let claims = crate::logbook::Logbook::beside(&cx.settings);
        let owed = at.delivered.owed.take();
        let sent = match end {
            DocumentEnd::Refused(reason) => {
                if let Some(owed) = owed {
                    owed.failed();
                }
                let settled = claims
                    .not_sent(&at.id)
                    .and_then(|()| claims.finish(&at.id, DeliveryEffect::Stopped {}));
                if !at.retired {
                    let outcome = if settled.is_ok() {
                        self.not_written(cx, &crate::citations::SessionError::WriterRefused(reason))
                    } else {
                        Outcome::Unknown
                    };
                    self.receipt(cx, at.order, outcome);
                    self.back();
                }
                return;
            }
            DocumentEnd::Arrived => DestinationSend::Confirmed,
            DocumentEnd::Unknown => DestinationSend::Unconfirmed,
        };
        if let Some(owed) = owed {
            owed.arrived();
        }
        let recorded = claims
            .finish(
                &at.id,
                DeliveryEffect::DestinationSent {
                    send: sent,
                    copied: false,
                },
            )
            .is_ok();
        if sent == DestinationSend::Confirmed && recorded && cx.writer_id.is_some() && !at.correcting {
            self.landed(cx, at.delivered);
        }
        if at.retired {
            return;
        }
        let (outcome, close) = bridge_receipt(sent, recorded, at.stays);
        self.receipt(cx, at.order, outcome);
        match (close, task_id()) {
            (Some(close), Ok(id)) => self.task(id, close),
            _ => self.back(),
        }
    }

    /// Show the picker again after it left for Writer.
    fn back(&mut self) {
        if let Ok(id) = task_id() {
            self.task(id, PickerTask::Back {});
        }
    }

    fn not_written(&self, cx: &Connection<'_>, error: &crate::citations::SessionError) -> Outcome {
        let text = if matches!(error, crate::citations::SessionError::Engine(e) if e.reason == Some(ibis_core::contract::ErrorReason::NotTaken))
            && let Some(app) = self.session.known.front.label.as_deref()
        {
            crate::catalogue::say(cx.language, "picker-delivery-not-taken", &[("app", app)])
        } else {
            crate::catalogue::message_in(
                cx.language,
                &error.problem().info.message,
                crate::catalogue::Audience::App,
            )
        };
        Outcome::NotWritten(crate::picker::details::not_taken(&text))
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
            && crate::picker::scope_is_current(&self.scope, saved, cx.target.as_ref(), cx.site.as_ref(), cx.text)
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
            let rich = !self.session.controls.plain_references
                || prepared.request_form() != ibis_core::contract::CitationForm::BibliographyOnly;
            Some(ibis_core::contract::picker::PickerDragResult {
                file_uri: None,
                text: copy.text.to_owned(),
                html: copy.html.filter(|_| rich).map(str::to_owned),
                rtf: copy.rtf.filter(|_| rich).map(str::to_owned),
            })
        })
        .ok()?
    }

    /// Writer's add-on puts the citation in, not a paste. As with Word, the picker
    /// leaves first, or it would swallow what is typed until Writer has answered.
    fn step_away(&mut self, cx: &Connection<'_>, order: &Order) -> Option<DeliveryId> {
        let front = &self.session.known.front;
        let writer = front.writer
            && order.live
            && order.placeholder.is_none()
            && order.action == DeliveryAction::Paste
            && front.app == cx.target
            && cx.editor.is_none()
            && self.session.delivers()
            && self.session.still_offered(order);
        let id = writer.then(task_id)?.ok()?;
        self.task(id.clone(), PickerTask::Away {});
        Some(id)
    }

    fn hand_over(&mut self, cx: &Connection<'_>, order: Order, returned: Instant) -> Option<()> {
        if let Some(manuscript) = &self.manuscript {
            manuscript.inspect()?;
        }
        if self.sent.as_ref().is_some_and(|s| s.until.is_some()) {
            return None;
        }
        if !self.session.delivers() {
            if !self.session.still_offered(&order) {
                return None;
            }
            let task = if self.session.practice_words.is_some() {
                let cites = self.session.citation();
                let draft = crate::picker::citation_draft(
                    cites.iter().map(|cite| (&cite.row, &cite.details)),
                    self.session.current_style()?,
                    self.session.person.draft.keep_order,
                );
                PickerTask::PracticeComplete {
                    citation: self.session.known.citation_now()?.shown.text.clone(),
                    items: crate::citations::draft_request(draft).ok()?.items,
                }
            } else {
                let works = self.session.picked();
                if works.is_empty() || self.session.choose == Some(PickerChoose::One) && works.len() != 1 {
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
        let citation = if order.placeholder.is_none() {
            Some(self.session.known.citation_now()?)
        } else {
            None
        };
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
        let mut result = delivery::deliver(
            &cx.engine,
            &cx.settings,
            request,
            delivery::Context {
                additions: &owner.additions,
                placeholder: order.placeholder.as_deref(),
                draft: (citation.is_some() && !self.session.embedded() && change.is_none())
                    .then(|| self.session.person.draft.kept().fingerprint())
                    .flatten(),
                until: returned + Deadline::Delivery.duration(),
                #[cfg(test)]
                now: &Instant::now,
                system: crate::SYSTEM,
                destination: cx.target.as_ref().map(|app| (app, cx.target_identity.as_deref())),
                target_label: front.label.as_deref(),
                refusal: front.refusal,
                promised_editable: order.live,
                writer_binding: &cx.writer_binding,
                opened: cx.opened,
                corrected: match change {
                    Some(Correction::Field { .. }) => Some(&correct),
                    _ => None,
                },
                over: match change {
                    Some(Correction::Text(over)) => Some(over),
                    _ => None,
                },
                shares_references: order.shares,
                language: cx.language,
                editor: cx.editor.is_some(),
                bibliography: citation.and_then(|c| c.bibliography.as_ref()),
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
                if action != order.action || grant.word.is_some() != order.live {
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
                        &id,
                        grant.text,
                        Instant::now() + Deadline::Delivery.duration(),
                    );
                    return match editor_sent {
                        Some(false) => Err(std::io::ErrorKind::ConnectionAborted.into()),
                        Some(true) => Ok(delivery::Dispatch::Written),
                        None => Ok(delivery::Dispatch::Stopped),
                    };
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
            // It got its one answer. Held any longer, it would refuse the next.
            if let Some(editor) = &cx.editor {
                cx.editors.cancel(&editor.id);
            }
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
        // Writer can finish inside the bridge, without a later shell receipt.
        // Both routes must capture the same works from the granted drawing.
        let snapshot = |result: delivery::Delivered| {
            let draft = self.session.delivery_draft();
            // A lookup is private to this opening and has no address for Reopen Last.
            let citation = citation.filter(|_| {
                !draft
                    .items
                    .iter()
                    .any(|i| i.item.library == crate::online::lookup_library())
            });
            let capture = (citation.is_some()
                && change.is_none()
                && !self.session.embedded()
                && cx.history().enabled(&cx.settings))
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
            Delivered {
                items: result.items,
                epoch,
                capture,
                citation: citation
                    .filter(|_| change.is_none() && !self.session.embedded())
                    .map(|citation| {
                        (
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
                        )
                    }),
                reference_list: self.list.as_ref().and_then(|list| Some((list.clone(), list.epoch()?))),
                target: cx.target.clone(),
                identity: cx.target_identity.clone(),
                name: front.label.clone(),
                document: cx.history_document.clone(),
                owed: result.owed,
            }
        };
        if let Some(work) = result.as_mut().ok().and_then(|result| result.at_work.take()) {
            // No later request, window or process waits for a slow Writer.
            let correcting = change.is_some();
            let delivered = snapshot(result.ok()?);
            // Writer does one thing at a time, so an earlier one has ended.
            self.ask_writer(cx);
            self.at_work = Some(AtWork {
                work,
                id,
                order: order.id,
                correcting,
                stays: self.session.stays && !correcting,
                retired: false,
                delivered,
            });
            return Some(());
        }
        if let Some(sent) = direct {
            let (outcome, close) = bridge_receipt(sent, result.is_ok(), self.session.stays && change.is_none());
            if sent == DestinationSend::Confirmed
                && cx.writer_id.is_some()
                && change.is_none()
                && let Ok(result) = result
            {
                let delivered = snapshot(result);
                self.landed(cx, delivered);
            }
            self.receipt(cx, order.id, outcome);
            if let Some(close) = close {
                self.task(id, close);
            }
            return Some(());
        }
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                let outcome = self.not_written(cx, &error);
                self.receipt(cx, order.id, outcome);
                return Some(());
            }
        };
        if !matches!(result.ack, Ok(delivery::Dispatch::Held)) {
            return None;
        }
        let delivery = Box::new(task?);
        self.sent = Some(Sent {
            receipt_text: (order.placeholder.is_none() && owner.view().settings.portable.show_copied_text())
                .then(|| delivery.text.clone()),
            fence,
            id: id.clone(),
            order: order.id,
            until: Some(Instant::now() + Deadline::HeldWrite.duration()),
            action: delivery.action,
            field: delivery.word.is_some(),
            correcting: change.is_some(),
            retired: false,
            delivered: snapshot(result),
        });
        self.task(id, PickerTask::Deliver { delivery });
        Some(())
    }

    fn task(&mut self, id: DeliveryId, task: PickerTask) {
        if matches!(task, PickerTask::Word { .. }) {
            if self.word_command.is_some() {
                return;
            }
            self.word_command = Some(id.clone());
        } else if !matches!(
            task,
            PickerTask::Deliver { .. } | PickerTask::Away {} | PickerTask::Close {}
        ) && self.extra_copy.as_ref() != Some(&id)
            && self.save.as_ref().is_none_or(|save| save.id != id)
        {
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

fn destination(target: Option<&ibis_core::destination::AppId>) -> Option<ibis_core::contract::Fingerprint> {
    let target = serde_json::to_vec(target?).ok()?;
    Some(ibis_core::contract::Fingerprint::of_bytes(&target))
}

fn task_id() -> Result<DeliveryId, EngineError> {
    crate::library::identity::random_id()?
        .try_into()
        .map_err(|_| ErrorCode::Internal.into())
}

impl Connection<'_> {
    fn refused(&self, error: EngineError) -> String {
        crate::write::said(self.language, &error.into())
    }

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
        if opening.practice_words.is_none() {
            history.picked.library(self.citing.as_ref());
        }
        let app = self.target.as_ref().map(AppId::normalized);
        let recent = if opening.practice_words.is_some() {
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
            _ if opening.practice_words.is_some() => None,
            WriterBinding::Unverified => Some((PickerDocument::Unavailable {}, true)),
            WriterBinding::Verified {
                correction: Some(asked),
                ..
            } => Some((
                PickerDocument::Word {
                    undo: None,
                    style: asked.style.clone(),
                    citation: Some(serde_json::to_string(asked).unwrap_or_default()),
                },
                true,
            )),
            _ => presentation.document.map(|d| (d, false)),
        };
        if !pane
            && opening.practice_words.is_none()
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
            label: presentation
                .target_name
                .or_else(|| {
                    // A verified Writer opening can lack a desktop file and a paste route.
                    self.writer_id.as_ref()?;
                    ibis_core::destination::lookup(self.target.as_ref()?).map(|app| app.name.to_owned())
                })
                .or_else(|| {
                    (crate::SYSTEM == ibis_core::destination::System::Linux
                        && presentation.paste_ready
                        && !pane
                        && self.editor.is_none())
                    .then(|| crate::catalogue::say(self.language, "picker-native-linux-paste-destination", &[]))
                }),
            refusal: refusal.filter(|_| !pane && self.editor.is_none()),
            pastes: presentation.paste_ready && !pane,
            fields: choices.word_fields || pane && self.target.is_none(),
            correcting: false,
            pane,
            editor: self.editor.is_some(),
            form: self.editor.as_ref().map(|e| e.form).unwrap_or_default(),
            writer: !pane
                && saved
                    .cites()
                    .is_ok_and(|s| delivery::writer_ready(self.target.as_ref(), s.portable.paste)),
            format,
            locale: choices.citation_locale.clone(),
        };
        let mut session = citing::Session::new(result.revision, opening.language, recent);
        session.alongside = result.preview_panel;
        session.copy_file = presentation.copy_file || crate::SYSTEM == ibis_core::destination::System::Macos;
        session.share_file = presentation.share_file || crate::SYSTEM == ibis_core::destination::System::Macos;
        session.practice_words = opening.practice_words.clone();
        session.choose = opening.choose;
        session.step(Input::Front(front));
        session.manuscript = opening.suggested.clone();
        session.can_choose_document = session.desktop()
            && self.site.is_none()
            && self.writer_binding.token().is_none()
            && opening.manuscript.is_none()
            && result.format_scope.project.is_none()
            && saved.cites().is_ok_and(|saved| saved.chosen() == self.citing.as_ref())
            && (self.citing.is_none() || history.enabled(&self.settings));
        session.scope = Some(result.format_scope.clone());
        if opening.manuscript.is_some() {
            session.why = Some(crate::catalogue::say(
                self.language,
                "picker-why-manuscript",
                &[("format", &name)],
            ));
        } else if let Some(earlier) = self.runner.as_ref()
            && let Some(doc) = &earlier.manuscript
            && !earlier.session.person.draft.is_empty()
        {
            session.notice = Some(doc.parked(self.language));
        }
        let library_undo = (session.desktop() && opening.reload)
            .then(|| self.owner().library_undo(saved.cites().ok()?))
            .flatten();
        session.library_undo = library_undo.map(|undo| undo.token);
        session.controls = choices;
        session.fixed_style = pane || self.editor.is_some() || self.writer_style.is_some();
        let status = result.status.clone();
        let mut resumed = None;
        let mut sent = None;
        let mut at_work = None;
        if let Some(earlier) = &mut self.runner {
            sent = earlier.sent.take();
            at_work = earlier.at_work.take();
            if !opening.continuing {
                if let Some(sent) = &mut sent {
                    sent.retired = true;
                }
                if let Some(at) = &mut at_work {
                    at.retired = true;
                }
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
            if !opening.reload && earlier.session.correction.is_none() && !earlier.session.person.draft.is_empty() {
                resumed = Some((
                    earlier.active_at.elapsed(),
                    destination(earlier.session.known.front.app.as_ref()),
                ));
            }
            session.resume(&mut earlier.session, opening.same_document && same_app);
            if !opening.reload {
                session.begin_steps();
            }
        } else if session.desktop()
            && opening.restore
            && history.enabled(&self.settings)
            && let Some((draft, age, whereabouts, previous)) = self
                .drafts
                .recover(self.citing.as_ref(), &crate::logbook::Logbook::beside(&self.settings))
        {
            use crate::logbook::delivery::Whereabouts;
            // The logbook records the handover before the shell sees the task.
            // A crash on either side of that boundary leaves the saved draft.
            if whereabouts != Whereabouts::Sent {
                session.step(Input::Restore(draft));
                resumed = Some((age, previous));
            }
            if whereabouts != Whereabouts::NotSent {
                session.notice = Some(crate::catalogue::say(self.language, "picker-delivery-no-answer", &[]));
            }
        }
        if let Some((age, previous)) = resumed {
            let minutes = (age.as_secs() / 60) as usize;
            let mut lines = Vec::new();
            if previous.is_some() && self.target.is_some() && previous != destination(self.target.as_ref()) {
                lines.push(crate::catalogue::say(
                    self.language,
                    "picker-native-resumed-other-app",
                    &[],
                ));
            }
            if minutes == 0 {
                lines.push(crate::catalogue::say(self.language, "picker-native-resumed-now", &[]));
            } else if let Some(text) =
                crate::catalogue::count_in(self.language, "picker-native-resumed-minutes", minutes)
            {
                lines.push(text);
            }
            session.confirmation = Some(lines.join(" "));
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
        // Keep only the person's own search, in this picker, across completed
        // citations. Never replace an unfinished draft or a document edit.
        if !session.controls.remember_search {
            self.last_search.clear();
        }
        let recall = opening.summoned
            && !self.last_search.is_empty()
            && session.desktop()
            && document.is_none()
            && session.person.field.is_empty()
            && session.person.draft.is_empty()
            && session.correction.is_none()
            && sent.is_none();
        if recall {
            session.person.field.retype(&self.last_search, 0, opening.language);
        }
        // The picker can be reopened before the app draws the field a finished citation emptied.
        // Say so again, or the app takes its old words for a search this engine never had.
        let emptied = (self.runner.as_ref()).is_some_and(|r| {
            r.session.person.field.is_empty() && r.set.as_ref().is_some_and(|set| set.text.is_empty())
        });
        let set =
            (opening.returning || opening.practice_words.is_some() || emptied || !session.person.field.is_empty())
                .then(|| PickerSetText {
                    id: crate::picker::next_offer(),
                    after: 0,
                    text: session.person.field.text().to_owned(),
                    selected: recall,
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
        let remember = session.desktop() && history.enabled(&self.settings);
        let list = opening.app_run.as_deref().filter(|_| remember).and_then(|run| {
            history
                .app_runs
                .open(run, self.target.as_ref(), self.writer_id.as_ref())
        });
        if remember {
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
            library_until: library_undo.map(|undo| undo.until),
            notify_on_open: opening
                .summoned
                .then(|| opening.presentation.clone().unwrap_or_default()),
            notice: None,
            removal_until: None,
            paused: None,
            active_at: Instant::now(),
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
            away: None,
            extra_copy: None,
            word_command: None,
            actions: VecDeque::new(),
            save: None,
            exporting: None,
            choosing: None,
            capture: None,
            sent,
            at_work,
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
                && r.session.desktop();
            r.session.output = if writable {
                crate::picker::assistant::describe(&self.engine, &self.settings, self.language)
            } else {
                None
            };
            r.session.zotero = writable && matches!(self.source(), Some(settings::LibrarySetting::Zotero(_)));
            if ready && !r.session.zotero && matches!(r.session.fact, Some(known::Fact::Zotero(_))) {
                r.session.fact = None;
            }
            if r.session.zotero && self.target.as_ref().is_some_and(ibis_core::destination::finds_in_app) {
                r.session.offer_selection(vec![]);
            }
            r.session.save_entry = writable
                && (matches!(self.source(), Some(settings::LibrarySetting::Bibtex(_)))
                    || (r.session.zotero && self.engine.default_add_library().is_some()));
            r.session.online = r.session.save_entry
                && settings::load(&self.settings)
                    .cites()
                    .is_ok_and(|s| s.portable.online_actions());
            if writable
                && let Some(facts) = r.notify_on_open.take()
                && r.session.reviews_output()
                && r.session.output.is_none()
                && r.session.fact.is_none()
                && r.session.project_problem.is_none()
            {
                r.notice = notices::Notice::choose(self, &r.session, &facts);
            }
            r.session.repeats = if ready { self.repeats(&r.session) } else { vec![] };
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
        if r.removal_until.is_some_and(|(_, until)| Instant::now() >= until) {
            r.removal_until = None;
            r.session.removed = None;
            r.draw();
        }
        if r.library_until.is_some_and(|until| Instant::now() >= until) {
            r.library_until = None;
            r.session.library_undo = None;
            r.draw();
        }
        if r.session.desktop() && r.session.correction.is_none() {
            let problem = r
                .project
                .as_ref()
                .and_then(|p| self.owner().additions.problem_for(&p.name));
            if problem != r.session.project_problem {
                r.session.project_problem = problem;
                r.draw();
            }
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
            let returned = Instant::now();
            if let Some(id) = r.step_away(self, &order) {
                let until = returned + AWAY;
                r.away = Some(Away {
                    id,
                    order,
                    returned,
                    until,
                    gone: None,
                });
            } else {
                let number = order.id;
                if r.hand_over(self, order, returned).is_none() {
                    r.receipt(self, number, r.stopped("picker-delivery-stopped"));
                }
            }
        }
        if let Some(away) = r
            .away
            .take_if(|away| away.gone.is_some() || Instant::now() >= away.until)
        {
            let number = away.order.id;
            if away.gone != Some(true) || r.hand_over(self, away.order, away.returned).is_none() {
                r.receipt(self, number, r.stopped("picker-delivery-stopped"));
            }
            let closes =
                |event: &Event| matches!(event, Event::Task { task } if matches!(task.task, PickerTask::Close {}));
            // While Writer still works, its answer brings the picker back.
            if r.at_work.is_none() && !r.news.iter().any(closes) {
                r.back();
            }
        }
        r.ask_writer(self);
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
        if r.session.practice_words.is_none()
            && let Some(Event::Scene { scene }) = r.news.iter().rev().find(|e| matches!(e, Event::Scene { .. }))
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
                    .filter_map(|i| r.session.shelf_row(i))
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
                r.status.retain(|s| {
                    !matches!(
                        s.cause,
                        PickerProblemKind::LibraryRefreshFailed | PickerProblemKind::LibraryMissing
                    )
                });
                if let Some(lib) = &mut r.session.source
                    && lib.file.is_some()
                {
                    lib.condition = if self.file_missing() {
                        PickerLibraryCondition::Missing
                    } else {
                        PickerLibraryCondition::Ready
                    };
                }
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
            r.session.entry_undo = None;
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
            if r.session.controls.remember_search
                && r.session.desktop()
                && r.session.correction.is_none()
                && typed.number > r.session.person.field.number()
            {
                self.last_search.clone_from(&typed.text);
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
        if let PickerTouch::PauseNotice { say, paused } = &press.what {
            if let Some(r) = self.runner.as_mut().filter(|r| r.session.opening == press.opening) {
                let until = if r.session.removed.as_ref().is_some_and(|(id, _)| id == say) {
                    r.removal_until.as_mut().map(|(_, until)| until)
                } else if r.session.library_undo.is_some()
                    && *say
                        == crate::picker::citing::notice_id(&crate::catalogue::say(
                            self.language,
                            "settings-library-switched",
                            &[],
                        ))
                {
                    r.library_until.as_mut()
                } else {
                    None
                };
                if let Some(until) = until {
                    let now = Instant::now();
                    if *paused && r.paused.is_none() && *until > now {
                        // The settings receipt is actionable for one minute, including its six visible seconds.
                        r.paused = Some((*say, until.saturating_duration_since(now)));
                        *until += std::time::Duration::from_secs(54);
                    } else if !*paused && let Some((_, left)) = r.paused.take_if(|(id, _)| *id == *say) {
                        *until = now + left;
                    }
                }
            }
            return Ok(PickerHeard::default());
        }
        if matches!(&press.what, PickerTouch::Shown { .. } | PickerTouch::Used { .. })
            || matches!(&press.what, PickerTouch::Button{id,..} if id.starts_with("notice-"))
        {
            let owner = self.owner();
            if let Some(r) = &mut self.runner
                && r.observation(&owner, &press)
            {
                return Ok(r.heard());
            }
        }
        // Observations about the shell are not input from the person.
        if let PickerTouch::Manager {
            zotero: ibis_core::contract::settings::ZoteroPresence::Available,
            ..
        }
        | PickerTouch::ZoteroRows { .. } = &press.what
        {
            if let Some(mut r) = self.runner.take() {
                if r.session.opening == press.opening {
                    let titles = match press.what {
                        PickerTouch::ZoteroRows { titles } => titles,
                        _ => vec![],
                    };
                    r.session.offer_selection(titles);
                    let mut out = Vec::new();
                    r.session.ask(&mut out);
                    r.run(self, out);
                    r.draw();
                }
                self.runner = Some(r);
            }
            return Ok(PickerHeard::default());
        }
        if matches!(
            press.what,
            PickerTouch::Manager { .. } | PickerTouch::Shown { .. } | PickerTouch::Used { .. }
        ) {
            return Ok(PickerHeard::default());
        }
        let mut r = self.runner.take().ok_or(ErrorCode::BadInput)?;
        if press.opening == r.session.opening {
            if let PickerTouch::Drag { provider, .. } | PickerTouch::DragFile { provider, .. } = &press.what {
                r.step(self, Input::Drag);
                if r.session.desktop()
                    && provider.len() <= 128
                    && let Some(content) = (match &press.what {
                        PickerTouch::Drag { row, .. } => r.drag(self, press.scene, *row),
                        PickerTouch::DragFile { row, .. } => r.drag_file(self, press.scene, *row),
                        _ => None,
                    })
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
                } else if r.session.delivers() {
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
            if r.session.desktop() {
                let fact = match &press.what {
                    PickerTouch::Cursor { before, after } => Some(PickerDocument::Text {
                        before: before.clone(),
                        after: after.clone(),
                        selected: None,
                    }),
                    PickerTouch::CitationHere { citation } => Some(PickerDocument::Word {
                        undo: None,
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
            let dismiss = leave || matches!(press.what, PickerTouch::Composing {});
            let cancel = dismiss
                || matches!(
                    press.what,
                    PickerTouch::Front { .. } | PickerTouch::DocumentStyle { .. }
                );
            let what = if r.session.practice_words.is_some()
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
            if matches!(what, Press::Reopen(_) | Press::SendList(..)) && r.session.correction.is_none() {
                r.session.last = self.history().last(&self.settings).map(Arc::new);
                r.session.repeats = self.repeats(&r.session);
                r.read_list(self);
            }
            if leave && self.editor.is_some() {
                self.leave_editor();
            }
            // A stale button or an observation about the destination is not a
            // dismissal of the saved entry. Leaving or composing still cancels.
            if dismiss
                || !matches!(
                    what,
                    Press::Cancel | Press::Rejected | Press::Recover(citing::Recovery::Addition(_))
                )
            {
                r.session.entry_undo = None;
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
        if let Some(save) = r.save.take_if(|save| save.id == done.id) {
            r.save_choice(self, save, done.outcome);
        } else if let Some(away) = r.away.as_mut().filter(|away| away.id == done.id) {
            away.gone = Some(matches!(done.outcome, PickerOutcome::Done {}));
        } else if r.word_command.as_ref() == Some(&done.id) {
            // A document command has its own helper and no citation grant.
            // Its exit acknowledges this opening only. A lost reply proves
            // neither that Word refused the change nor that it is safe to retry.
            r.word_command = None;
            // A command that refused says why, and the picker comes back with it.
            let (notice, next) = match done.outcome {
                PickerOutcome::Done {} => (None, Some(PickerTask::Close {})),
                PickerOutcome::Text { text } => (Some(text), Some(PickerTask::Back {})),
                _ => (
                    Some(crate::catalogue::say(self.language, "claim-word-unknown", &[])),
                    None,
                ),
            };
            if notice.is_some() {
                r.session.notice = notice;
            }
            r.draw();
            if let Some(next) = next
                && let Ok(id) = task_id()
            {
                r.task(id, next);
            }
        } else if let Some(at) = r.actions.iter().position(|id| *id == done.id) {
            r.actions.remove(at);
            if let Some((_, id)) = r.exporting.take_if(|(id, _)| id == &done.id) {
                if let PickerOutcome::Chosen { path: Some(path) } = done.outcome
                    && r.session.reviews_output()
                    && r.session.output.as_ref().is_some_and(|p| p.0 == id)
                {
                    r.decide_output(self, &id, PickerOutputDecision::Review, Some(path));
                }
                r.draw();
            } else if let Some((_, typed, source)) = r.capture.take_if(|(id, _, _)| id == &done.id) {
                if typed == r.session.person.field.number() && r.session.desktop() && r.session.correction.is_none() {
                    match (source, done.outcome) {
                        (PickerCapture::Screen | PickerCapture::Screenshot | PickerCapture::Photo, outcome) => {
                            let out = r.session.captured_image(source, outcome);
                            r.run(self, out);
                        }
                        (
                            source @ (PickerCapture::Clipboard | PickerCapture::ClipboardMatch),
                            PickerOutcome::Text { text },
                        ) if !text.trim().is_empty() && text.len() <= crate::MAX_VERIFY_BYTES => {
                            r.session.fact = Some(if source == PickerCapture::ClipboardMatch {
                                known::Fact::Clipboard(text.into())
                            } else {
                                known::Fact::Check(text.into())
                            });
                            let mut out = Vec::new();
                            r.session.ask(&mut out);
                            r.run(self, out);
                        }
                        _ => {
                            r.session.notice = Some(crate::catalogue::say(self.language, "verify-empty-clipboard", &[]))
                        }
                    }
                    r.draw();
                }
            } else if let Some((_, typed, review)) = r.choosing.take_if(|(id, ..)| id == &done.id) {
                if let Some(token) = review {
                    if let PickerOutcome::Chosen { path: Some(path) } = done.outcome
                        && typed == r.session.person.field.number()
                        && r.session.save_entry
                        && let Some(review) = r.session.review.take_if(|r| r.preview.changes.confirm == token)
                    {
                        r.run(
                            self,
                            vec![Out::SaveEntry(
                                review.record,
                                None,
                                review.pdf,
                                false,
                                Some(PathBuf::from(path)),
                            )],
                        );
                    }
                    r.draw();
                } else if let PickerOutcome::Chosen { path: Some(path) } = done.outcome
                    && typed == r.session.person.field.number()
                    && r.session.person.field.is_empty()
                    && r.session.correction.is_none()
                    && r.session.can_choose_document
                {
                    let saved = settings::load_at_once(&self.settings);
                    r.session.manuscript = saved
                        .cites()
                        .ok()
                        .and_then(|s| document::Manuscript::chosen(Path::new(&path), s));
                    if r.session.manuscript.is_none() {
                        r.session.notice = Some(crate::catalogue::say(self.language, "picker-manuscript-missing", &[]));
                    }
                    r.draw();
                }
            } else if !matches!(done.outcome, PickerOutcome::Done {}) {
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
                PickerOutcome::Delivered { word: Some(answer), .. } if sent.field => {
                    let effect = match answer {
                        WordInsertion::Written { .. } | WordInsertion::WrittenWithWarning { .. } => {
                            DeliveryEffect::WordInserted {}
                        }
                        WordInsertion::Unconfirmed {} | WordInsertion::TrackingOff {} => DeliveryEffect::Unknown {
                            uncertainty: PasteUncertainty::WordField,
                        },
                        WordInsertion::Damaged { .. } | WordInsertion::Refused { .. } => DeliveryEffect::WriteFailed {},
                    };
                    (effect, Some(answer))
                }
                PickerOutcome::Delivered { effect, word }
                    if match effect {
                        DeliveryEffect::WordInserted {} => sent.field,
                        DeliveryEffect::PasteSent {} => {
                            !sent.field && (sent.action == DeliveryAction::Paste || r.session.embedded())
                        }
                        DeliveryEffect::Copied { .. } => !r.session.embedded() && !sent.correcting && !sent.field,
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
            let record = crate::logbook::Logbook::beside(&self.settings).finish(&done.id, effect);
            let (text, fix) = delivery::receipt(
                effect,
                self.language,
                sent.delivered.name.as_deref(),
                sent.action == DeliveryAction::Paste,
                word,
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
                            let mut status = crate::picker::details::not_taken(&text);
                            if fix.is_some() {
                                status.fix = fix;
                            }
                            Outcome::NotWritten(status)
                        }
                    }
                    _ => {
                        if let Some(owed) = sent.delivered.owed.take() {
                            owed.arrived();
                        }
                        if !sent.retired {
                            r.session.receipt_fix = fix;
                            r.session.copied = matches!(effect, DeliveryEffect::Copied { .. });
                            let preferences = &self.owner().view().settings.portable;
                            r.session.confirmation =
                                delivery::live_receipt(effect, text, sent.receipt_text, preferences);
                        }
                        self.record_delivery(sent.delivered);
                        if !sent.retired && !r.session.embedded() {
                            r.session.last = self.history().last(&self.settings).map(Arc::new);
                            r.session.repeats = self.repeats(&r.session);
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

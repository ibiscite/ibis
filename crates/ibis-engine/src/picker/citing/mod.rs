//! One open picker as one value, and the one function that changes it.
//!
//! [`Person`] is what the person did, [`Known`] what Ibis found out. An answer
//! never changes what the person did, except that a part of the search without a
//! choice takes its first match. A screen is a value that says what each press on
//! it does, and a press names its screen.
//!
//! [`Session::step`] has no thread, clock, file or network. Whoever calls it does
//! what the [`Out`]s ask and brings the answers back.
pub(crate) mod commands;
pub(super) mod copies;
pub(super) mod delivery;
mod draft;
mod field;
pub(super) mod files;
pub(super) mod known;
mod menu;
#[cfg(test)]
mod random;
mod reader;
mod screen_text;
mod shortcuts;
mod suggestions;
#[cfg(test)]
mod tests;
mod view;
mod wire;
use super::connection::document::Manuscript;
use ibis_core::contract::settings::TextSize;
use menu::Menu;
pub(in crate::picker) use wire::{button, notice};

use delivery::{Delivery, Front, Order, Outcome, Way};
use draft::{Draft, Edit, Item};
use field::Field;
use known::{Answer, Known, Question, Standing};
use view::{Offer, Screen, Shown, Token};

use super::draft::{KeptItem, Origin, PickerDraft};
use ibis_core::contract::picker::{PickerDetails, PickerSort};
use ibis_core::contract::{ItemRef, Language};
use std::collections::VecDeque;
use std::sync::Arc;

/// CSL writes entries. A citation-key format needs the records for a .bib.
fn format_for_list(format: &str) -> Option<bool> {
    use ibis_core::contract::{CitationForm, OutputSpec};
    let output = crate::outputs::find(format)?;
    match output.output {
        OutputSpec::Csl { .. } if output.forms.contains(&CitationForm::BibliographyOnly) => Some(false),
        OutputSpec::Key { .. } if !output.exports_records && !output.zotero_items && format != "cayw-json" => {
            Some(true)
        }
        _ => None,
    }
}

pub(in crate::picker) fn notice_id(text: &str) -> u64 {
    // The Word pane round-trips this identifier through a JavaScript Number.
    text.bytes()
        .fold(0u64, |n, c| n.wrapping_mul(31).wrapping_add(c.into()))
        & ((1 << 53) - 1)
}

/// How many earlier screens a press may still name.
const SCREENS: usize = 64;

pub(in crate::picker) struct Review {
    pub record: known::Entry,
    pub preview: crate::online::AdditionPreview,
    pub pdf: Option<known::Dropped>,
    pub file: Option<std::path::PathBuf>,
}

#[derive(Default)]
pub(crate) struct Session {
    pub(super) correction: Option<super::correction::Correction>,
    pub(super) refused: Option<&'static str>,
    pub(in crate::picker) alongside: bool,
    pub(in crate::picker) paper: Option<(
        ibis_core::contract::picker::PickerRow,
        ibis_core::contract::picker::PickerPeek,
    )>,
    pub(in crate::picker) scope: Option<ibis_core::contract::picker::PickerFormatScope>,
    pub(in crate::picker) why: Option<String>,
    pub(in crate::picker) manuscript: Option<Manuscript>,
    pub(in crate::picker) can_choose_document: bool,
    pub(in crate::picker) fact: Option<known::Fact>,
    unsaved_hit: Option<known::Entry>,
    enable: Option<(Press, u64)>,
    publish: Option<(String, u64)>,
    image: Option<screen_text::Prompt>,
    selection: Option<String>,
    pub(in crate::picker) zotero: bool,
    pub(in crate::picker) save_entry: bool,
    pub(in crate::picker) source: Option<ibis_core::contract::picker::PickerLibrary>,
    pub(in crate::picker) references: Option<usize>,
    pub(in crate::picker) online: bool,
    pub(in crate::picker) output: Option<(
        ibis_core::contract::Fingerprint,
        ibis_core::contract::picker::PickerOutputKind,
        String,
    )>,
    pub(in crate::picker) proposals: usize,
    pub(in crate::picker) project_problem: Option<ibis_core::contract::picker::ProjectOpenReference>,
    pub(in crate::picker) removed: Option<(u64, String)>,
    feedback: Vec<String>,
    pub(in crate::picker) library_undo: Option<u64>,
    pub(in crate::picker) word_undo: Option<ibis_core::contract::Fingerprint>,
    pub(in crate::picker) entry_undo: Option<String>,
    pub(in crate::picker) copied: bool,
    pub(in crate::picker) receipt_fix: Option<ibis_core::contract::picker::PickerFix>,
    lookup: Option<(String, String)>,
    pub(in crate::picker) review: Option<Review>,
    pub(in crate::picker) excerpt: Option<Arc<Excerpt>>,
    reader: Option<(ibis_core::contract::picker::PickerRow, PickerDetails)>,
    pub opening: u64,
    language: Language,
    pub(super) person: Person,
    parked: Option<Person>,
    single: Option<u64>,
    pub(super) known: Known,
    screens: VecDeque<Shown>,
    next_screen: u64,
    held: Option<Held>,
    delivery: Delivery,
    last_order: u64,
    menu: Option<Menu>,
    pub(in crate::picker) files: files::Files,
    pub(in crate::picker) copy_file: bool,
    pub(in crate::picker) share_file: bool,
    pub(in crate::picker) reading: Option<(String, Vec<String>)>,
    read_file: Option<(Arc<files::Target>, Arc<crate::service::FileChoice>, usize)>,
    pub(super) last: Option<Arc<PickerDraft>>,
    pub(super) repeats: Vec<(String, Arc<PickerDraft>)>,
    pub(super) list: Option<Arc<PickerDraft>>,
    pub controls: crate::picker::PickerChoices,
    pub(in crate::picker) practice_words: Option<String>,
    pub(in crate::picker) choose: Option<ibis_core::contract::picking::PickerChoose>,
    pub stays: bool,
    pub fixed_style: bool,
    panel: Option<Token>,
    kind: Option<ibis_core::contract::LocatorTerm>,
    pub(in crate::picker) notice: Option<String>,
    pub(in crate::picker) unsaved: bool,
    spoken_notice: Option<u64>,
    shown_format: Option<String>,
    pub(in crate::picker) confirmation: Option<String>,
}

/// Changed by presses and typing.
#[derive(Default)]
pub(super) struct Person {
    pub field: Field,
    focus: Option<Token>,
    proposal: Option<(Token, PickerDetails)>,
    pub draft: Draft,
    pub sort: PickerSort,
    /// What each step back or forward does. An edit names occurrences, never a whole
    /// citation, so it leaves alone what was changed since.
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// How many of the steps back were made in an earlier opening.
    earlier: usize,
}

/// A press that cites, waiting for the match of what was typed after its screen.
struct Held {
    press: Press,
    offer: Option<Offer>,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::picker) struct Excerpt {
    item: ItemRef,
    pub(in crate::picker) cite: ibis_core::contract::Fingerprint,
    attachment: String,
    physical: u32,
    words: String,
    printed: Option<String>,
    quoting: bool,
}

pub(super) enum Input {
    ForgetHistory,
    Drag,
    Reader,
    /// The search field, and the app's number for this typing.
    Typed {
        text: String,
        number: u64,
    },
    Press {
        opening: u64,
        screen: u64,
        what: Press,
    },
    Answer {
        job: u64,
        answer: Box<Answer>,
    },
    /// The library as it is now, or none before one is open.
    Library(Option<known::Library>),
    /// The app the picker is over, or what is possible there, changed.
    Front(Front),
    /// What became of an order.
    Receipt {
        order: u64,
        outcome: Outcome,
    },
    /// The citation that was being made here before.
    Restore(PickerDraft),
}

#[derive(Clone, PartialEq)]
pub(in crate::picker) enum Recovery {
    Library(u64),
    Addition(String),
    Assistant(
        ibis_core::contract::Fingerprint,
        ibis_core::contract::picker::PickerOutputDecision,
    ),
    Project(
        ibis_core::contract::Fingerprint,
        ibis_core::contract::picker::ProjectReferenceDecision,
    ),
}

/// What a press names is on its screen: a row there, or a reference of its citation.
#[derive(Clone, PartialEq)]
pub(super) enum Press {
    Excerpt(Option<Arc<Excerpt>>),
    RetrySave,
    Permission(ibis_core::contract::picking::PickerPermission),
    Recover(Recovery),
    Repeat(u64),
    Replace(u64),
    Read(usize),
    Part(usize),
    File(Arc<files::Target>, files::Action),
    One(Arc<copies::Request>),
    Paper(ItemRef, ibis_core::contract::Fingerprint),
    HidePeek,
    Inspect(Manuscript),
    Fact(known::Fact),
    Selection(String),
    ScreenFix(screen_text::Fix),
    Initial(String),
    Search(String),
    Scope(String),
    Stage(known::Fact, ItemRef, ibis_core::contract::Fingerprint),
    StageSelection(Arc<Vec<ibis_core::contract::picker::PickerRow>>),
    OpenIdentifier(String),
    UseOwnLibrary,
    Share(Vec<ibis_core::contract::picking::PickedWork>),
    DismissClue,
    DismissNotice,
    Enable(u64),
    Lookup(String, String),
    CheckPdf(Box<known::Dropped>),
    ReviewPdf(known::Dropped),
    Review(known::Entry),
    Existing(known::Entry),
    UseHit(known::Entry),
    OpenPdf(String),
    CheckOnline(ibis_core::contract::picker::PickerActionId, String),
    Publish(String, u64),
    Link(String),
    Word(ibis_core::contract::picker::PickerActionId, Option<String>, Box<Front>),
    CopyReport(String),
    Placeholder(String, Box<Front>),
    SaveKeys(ibis_core::contract::Fingerprint),
    ChooseBib(ibis_core::contract::Fingerprint),
    Confirm(ibis_core::contract::Fingerprint),
    SaveAndCite(ibis_core::contract::Fingerprint, Box<Front>, String),
    SendList(Arc<PickerDraft>, Box<Front>, String),
    Move(i32),
    Choose(ItemRef),
    /// Put what the screen offers on the shelf, and search for the next.
    Add,
    /// Put the whole citation in the document, or on the clipboard.
    Cite(Way),
    /// The same with another paper of the list than the marked one.
    CiteRow(usize, Way),
    /// Nobody could tell whether the last citation arrived: put it in again, or it is there.
    Again(bool),
    Remove(Token),
    /// In an empty search: take the last reference out.
    Backspace,
    /// Move a reference this many places. The citation then keeps this order.
    Reorder(u64, i32),
    KeepOrder(bool),
    Style(Option<String>),
    /// The record behind a reference is another one now, and is meant.
    Undo,
    Redo,
    Sort(PickerSort),
    ClearSearch,
    Explain(String),
    Cancel,
    Escape,
    QuickAdd,
    Commands,
    Reopen(Arc<PickerDraft>),
    Open(ItemRef, ibis_core::contract::Fingerprint, Option<std::num::NonZeroU32>),
    Formats(String),
    Filter(String),
    Mark(String),
    ResizeText(TextSize, TextSize),
    ChangeFormat(Box<ibis_core::contract::picker::PickerChangeFormatRequest>),
    StartOver,
    Command(ibis_core::contract::picker::PickerActionId),
    AddRow(usize),
    AcceptRecord(u64, ibis_core::contract::Fingerprint),
    Focus(Token),
    OpenDetails(Token),
    FinishDetails(Token),
    ChangeDetails(
        Token,
        ibis_core::contract::picker::PickerDetailControl,
        ibis_core::contract::LocatorTerm,
        PickerDetails,
    ),
}

/// What the caller does.
pub(super) enum Out {
    Read(
        ItemRef,
        ibis_core::contract::Fingerprint,
        Option<String>,
        Option<String>,
    ),
    File(Arc<files::Target>, files::Action),
    One(Arc<copies::Request>),
    Paper(ItemRef, ibis_core::contract::Fingerprint),
    Inspect(Manuscript),
    Stage(known::Fact, ItemRef, ibis_core::contract::Fingerprint),
    Recover(Recovery),
    Enable(Box<Press>),
    SaveKeys(Vec<crate::write::SuggestedKey>),
    SaveEntry(
        known::Entry,
        Option<ibis_core::contract::Fingerprint>,
        Option<known::Dropped>,
        bool,
        Option<std::path::PathBuf>,
    ),
    Start(u64, Question),
    Open(ItemRef, ibis_core::contract::Fingerprint, Option<std::num::NonZeroU32>),
    Formats(String),
    ResizeText(TextSize, TextSize),
    ChangeFormat(Box<ibis_core::contract::picker::PickerChangeFormatRequest>),
    Task(ibis_core::contract::picking::PickerTask),
    Stop(u64),
    /// Keep the citation for the next start of Ibis, or forget it when it is empty.
    Save(PickerDraft),
    /// Hand this citation over. A [`Input::Receipt`] says what became of it.
    Deliver(Order),
    /// Set the search field, unless the person typed since the typing it names.
    SetField {
        text: String,
        replaces: u64,
    },
}

impl Session {
    pub fn new(opening: u64, language: Language, recent: Vec<ItemRef>) -> Self {
        Self {
            opening,
            language,
            known: Known::new(recent),
            next_screen: 1,
            ..Self::default()
        }
    }

    pub(in crate::picker) fn embedded(&self) -> bool {
        self.known.front.pane || self.known.front.editor
    }

    pub(in crate::picker) fn can_open_files(&self) -> bool {
        !self.embedded() && self.practice_words.is_none()
    }

    /// Only a desktop citation owns a persistent draft and the library.
    pub(in crate::picker) fn desktop(&self) -> bool {
        self.can_open_files() && self.choose.is_none()
    }

    pub(in crate::picker) fn delivers(&self) -> bool {
        self.practice_words.is_none() && self.choose.is_none()
    }

    fn unobstructed(&self) -> bool {
        self.panel.is_none()
            && self.menu.is_none()
            && self.paper.is_none()
            && self.reading.is_none()
            && self.review.is_none()
    }

    /// A typed result, even the marked one, has not been put on the shelf.
    fn staged_for_share(&self, shown: &Shown) -> Option<Vec<ibis_core::contract::picking::PickedWork>> {
        if !self.desktop()
            || self.correction.is_some()
            || self.refused.is_some()
            || self.person.draft.is_empty()
            || self.sent().is_some()
            || self.unknown().is_some()
            || self.known.searching(&self.person, self.language)
        {
            return None;
        }
        let mut works = Vec::with_capacity(shown.added.len());
        for token in &shown.tokens {
            let Token::Added(id) = token else { continue };
            let Standing::Same(row) = self.known.standing_of(*id)? else {
                return None;
            };
            works.push(ibis_core::contract::picking::PickedWork {
                item: row.id.clone(),
                cite: row.cite.clone(),
            });
        }
        (works.len() == shown.added.len()).then_some(works)
    }

    pub(in crate::picker) fn picked(&self) -> Vec<ibis_core::contract::picking::PickedWork> {
        self.citation()
            .iter()
            .map(|c| ibis_core::contract::picking::PickedWork {
                item: c.row.id.clone(),
                cite: c.row.cite.clone(),
            })
            .collect()
    }

    pub(in crate::picker) fn delivery_draft(&self) -> PickerDraft {
        let mut draft = self.person.draft.kept();
        draft.held = self.held_style().map(str::to_owned);
        draft.items = self
            .citation()
            .iter()
            .map(|c| KeptItem::new(&c.row, &c.details, c.page_proposed))
            .collect();
        draft
    }

    pub(in crate::picker) fn resume(&mut self, earlier: &mut Self, reload: bool) {
        if reload && earlier.correction.is_some() {
            self.correction = earlier.correction.take();
            self.parked = earlier.parked.take();
            self.single = earlier.single;
            self.refused = earlier.refused;
            self.fixed_style = true;
            self.known.front.correcting = true;
            self.known.front.format = earlier.known.front.format.take();
        } else if earlier.correction.is_some() {
            self.person = earlier.parked.take().unwrap_or_default();
            self.person.field.restart();
            return;
        }
        self.person = std::mem::take(&mut earlier.person);
        self.person.field.restart();
        self.unsaved = earlier.unsaved;
        self.last_order = earlier.last_order;
        self.delivery = std::mem::take(&mut earlier.delivery);
        self.known.spent = earlier.known.spent;
    }

    /// The steps back so far belong to an earlier opening.
    pub(in crate::picker) fn begin_steps(&mut self) {
        self.person.earlier = self.person.undo.len();
    }

    pub(super) fn accepts_document(&self, scene: u64) -> bool {
        self.screens.iter().any(|s| s.number == scene)
            && self.correction.is_none()
            && self.refused.is_none()
            && self.sent().is_none()
            && self.unknown().is_none()
    }

    /// Keep a warm citation separate from a correction. Only typing in this opening can join it.
    pub(super) fn restore_correction(&mut self, draft: PickerDraft) {
        let mut earlier = std::mem::take(&mut self.person);
        if earlier.field.number() != 0 {
            self.person.field = std::mem::take(&mut earlier.field);
        }
        self.parked = Some(earlier);
        self.person.draft.restore(draft);
        if let [one] = self.person.draft.items.as_slice() {
            self.single = Some(one.occurrence);
        }
        self.known.front.correcting = true;
        self.held = None;
        self.panel = None;
        self.menu = None;
    }

    pub(super) fn step(&mut self, input: Input) -> Vec<Out> {
        let mut out = Vec::new();
        let cancelled = self.held.is_some()
            && matches!(
                input,
                Input::Press {
                    what: Press::Escape,
                    ..
                }
            );
        let opening_answer = self.known.library.is_none() && matches!(input, Input::Library(Some(_)));
        if !opening_answer && !matches!(input, Input::Answer { .. }) {
            self.held = None;
        }
        match input {
            Input::Typed { text, number } => {
                if number > self.person.field.number() {
                    self.dismiss();
                    self.removed = None;
                    self.enable = None;
                    self.publish = None;
                    self.excerpt = None;
                    self.reading = None;
                    self.read_file = None;
                    self.paper = None;
                    self.manuscript = None;
                    self.fact = None;
                    self.selection = None;
                    self.unsaved_hit = None;
                    self.lookup = None;
                    self.review = None;
                    self.menu = None;
                    self.panel = None;
                    self.person.proposal = None;
                    self.person.focus = None;
                    self.person.field.retype(&text, number, self.language);
                }
            }
            Input::Press { opening, screen, what } => {
                if !matches!(what, Press::Focus(_) | Press::Cancel | Press::Explain(_)) {
                    self.removed = None;
                    self.dismiss();
                }
                let screen = self.screens.iter().find(|shown| shown.number == screen).cloned();
                if let Some(screen) = screen.filter(|_| opening == self.opening) {
                    if !cancelled {
                        self.press(&screen, what, &mut out);
                    } else {
                        self.notice = Some(crate::catalogue::say(self.language, "picker-delivery-stopped", &[]));
                    }
                }
            }
            Input::Answer { job, answer } => {
                if self.known.take(job, *answer) {
                    self.choose_first();
                }
            }
            Input::ForgetHistory => {
                self.known.recent = Arc::default();
                self.list = None;
                self.last = None;
                self.repeats.clear();
                self.restrict_repeats(None, None);
            }
            Input::Drag => (),
            Input::Reader => self.add_reader(&mut out),
            Input::Library(library) => {
                if matches!(self.menu, Some(Menu::Files(..))) {
                    self.menu = None;
                }
                self.enable = None;
                self.publish = None;
                if matches!(self.fact, Some(known::Fact::Online(..) | known::Fact::CheckPdf(_))) {
                    self.fact = None;
                }
                self.excerpt = None;
                self.reading = None;
                self.read_file = None;
                self.paper = None;
                self.unsaved_hit = None;
                self.lookup = None;
                self.review = None;
                self.known.library = library
            }
            Input::Front(front) => {
                // A press meant for one app never reaches another.
                if front != self.known.front {
                    self.held = None;
                    self.known.front = front;
                }
            }
            Input::Receipt { order, outcome } => self.receipt(order, outcome, &mut out),
            Input::Restore(kept) => {
                if self.person.draft.is_empty() {
                    self.person.draft.restore(kept);
                }
            }
        }
        if self
            .panel
            .as_ref()
            .is_some_and(|token| !self.citation().iter().any(|c| c.token == *token))
        {
            self.panel = None;
        }
        self.ask(&mut out);
        self.release(&mut out);
        out
    }

    /// The only place where an answer reaches what the person did: a part of the search
    /// nobody chose a paper for takes its first match, and keeps it over a reload.
    fn choose_first(&mut self) {
        if let Some(rows) = self.known.rows_now(&self.person) {
            self.person.field.choose_first(rows);
        }
    }

    pub(super) fn ask(&mut self, out: &mut Vec<Out>) {
        let rows = self.known.rows_asked(&self.person, self.language);
        let works = self.known.works_asked(&self.person, self.language);
        self.known.want(rows, works, out);
        if self.person.field.is_empty() {
            self.lookup = None;
            self.unsaved_hit = None;
        }
        self.known.lookup(self.lookup.clone(), self.language, out);
        self.known.want_clue(self.fact.clone(), self.language, out);
        // The citation is written for settled papers only.
        let settled = !self.known.searching(&self.person, self.language) && !self.blocked();
        let citation = settled.then(|| self.citation_asked(self.citation())).flatten();
        self.known.want_citation(citation, out);
        self.known.want_repeats(self.repeat_question(), out);
        self.ask_panels(out);
    }

    fn idle_citation(&self) -> bool {
        self.correction.is_none()
            && self.refused.is_none()
            && self.sent().is_none()
            && self.person.field.is_empty()
            && self.person.draft.is_empty()
    }

    pub(in crate::picker) fn reviews_output(&self) -> bool {
        self.desktop()
            && self.idle_citation()
            && self.manuscript.is_none()
            && self.menu.is_none()
            && self.paper.is_none()
            && self.review.is_none()
    }

    pub(in crate::picker) fn stage_output(&mut self, items: Vec<KeptItem>, out: &mut Vec<Out>) {
        let edit = self.person.draft.insert(items);
        self.edit(edit, out);
        self.ask(out);
    }

    fn repeat_question(&self) -> Option<known::Repeats> {
        if self.repeats.is_empty()
            || !self.idle_citation()
            || self.menu.is_some()
            || self.unknown().is_some()
            || self.review.is_some()
            || self.paper.is_some()
        {
            return None;
        }
        Some((
            self.repeats.iter().map(|(_, draft)| draft.clone()).collect(),
            self.current_style()?.to_owned(),
            self.known.front.locale.clone(),
            self.language,
            self.known.library?,
        ))
    }

    fn can_send_list(&self) -> bool {
        self.list.is_some()
            && self.desktop()
            && self.idle_citation()
            && self.manuscript.is_none()
            && self.current_style().and_then(format_for_list).is_some()
    }

    // Both actions name the exact works before asking for their preview. A change of
    // window, typing or any other press cancels the wait just like a held Return.
    pub(in crate::picker) fn prepare(&mut self, draft: PickerDraft, out: &mut Vec<Out>) {
        let Some(style) = draft
            .held
            .as_deref()
            .or_else(|| self.current_style())
            .map(str::to_owned)
        else {
            return;
        };
        if self.sent().is_some() || !self.person.draft.is_empty() || draft.items.is_empty() {
            return;
        }
        self.clear_search(out);
        let edit = self.person.draft.insert(draft.items.iter().cloned());
        self.edit(Edit::Recall(Box::new(edit), false, draft.held.clone()), out);
        self.held = Some(Held {
            press: Press::SendList(Arc::new(draft), Box::new(self.known.front.clone()), style),
            offer: None,
        });
    }

    /// The next thing the person does ends a waiting press and what was said about the last.
    fn dismiss(&mut self) {
        self.image = None;
        self.held = None;
        self.notice = None;
        self.confirmation = None;
        self.copied = false;
        self.receipt_fix = None;
        if self.failure().is_some() {
            self.delivery = Delivery::Idle;
        }
    }

    fn hold(&mut self, press: Press, offer: Offer) {
        self.held = Some(Held {
            press,
            offer: Some(offer),
        });
    }

    /// Whether an answer this press depends on is still on its way.
    fn waits(&self, press: &Press) -> bool {
        self.known.searching(&self.person, self.language)
            || matches!(press, Press::Cite(_) | Press::Add | Press::SendList(..)) && self.writing()
    }

    /// Whether what was offered then is offered now. Putting papers on the shelf sends
    /// nothing, so only a press that does asks what would arrive. A page typed right before
    /// Return is the person's own, and so is what it changes in the citation.
    fn stands(&self, press: &Press, offer: &Offer) -> bool {
        self.offer().is_some_and(|mut now| {
            if matches!(press, Press::Cite(_)) && now.arrives.is_none() {
                return false;
            }
            if matches!(press, Press::Cite(_) | Press::QuickAdd) {
                let mut paged = false;
                let typed = now
                    .works
                    .iter_mut()
                    .zip(&offer.works)
                    .filter(|(w, _)| w.occurrence.is_none());
                for (work, then) in typed {
                    paged |= work.details.locator != then.details.locator;
                    work.details.locator.clone_from(&then.details.locator);
                }
                if paged {
                    now.arrives.clone_from(&offer.arrives);
                }
            }
            if offer.arrives.is_none() {
                now.arrives = None;
            }
            now == *offer
        })
    }

    /// A held press goes once its rows are there, if they offer what its screen offered.
    fn release(&mut self, out: &mut Vec<Out>) {
        if self.held.as_ref().is_none_or(|held| self.waits(&held.press)) {
            return;
        }
        let Some(Held { press, offer }) = self.held.take() else {
            return;
        };
        if let Press::OpenDetails(token) = press {
            if self.unsaved_row().is_none()
                && self.offer().is_some()
                && self.citation().last().is_some_and(|cite| cite.token == token)
            {
                self.open_details(token);
            }
            return;
        }
        if let Some(offer) = offer {
            let stands = self.stands(&press, &offer);
            if stands {
                self.cite(&press, out);
                self.ask(out);
            }
            if stands || press != Press::QuickAdd {
                return;
            }
        }
        if let Press::SendList(draft, front, style) = press {
            if self.known.front == *front
                && self.current_style() == Some(&style)
                && self.person.draft.kept() == *draft
                && self.person.field.is_empty()
                && self
                    .offer()
                    .is_some_and(|o| o.arrives.is_some() && o.works.len() == draft.items.len())
            {
                self.send(Way::Main, out);
            }
            return;
        }
        // Only Shift+Return can take a match that no screen had. Nothing
        // except answers can intervene, even typing the same words again.
        let clear = !self.person.field.is_empty()
            && self.person.field.parts().len() == 1
            && self
                .known
                .rows_now(&self.person)
                .is_some_and(|rows| rows.picks.len() == 1 && rows.first().is_some())
            && self.offer().is_some()
            && self.citation().iter().any(|cite| cite.occurrence().is_none());
        if clear {
            self.add(out);
            self.ask(out);
        } else {
            self.notice = Some(crate::catalogue::say(
                self.language,
                "picker-not-added",
                &[("words", self.person.field.text())],
            ));
        }
    }

    /// One rule for every press that takes a reference: its screen made the offer, and it
    /// still stands. A press on a screen without one only lets the match be seen.
    fn take(&mut self, screen: &Shown, press: Press, out: &mut Vec<Out>) {
        if screen.spent != self.known.spent || matches!(press, Press::Cite(_)) && self.sent().is_some() {
            return;
        }
        let Some(offer) = &screen.offer else { return };
        // The match stood there, only its citation was still being written.
        if matches!(press, Press::Cite(_)) && offer.arrives.is_none() && !screen.writing {
            return;
        }
        if self.waits(&press) {
            self.hold(press, offer.clone());
        } else if self.stands(&press, offer) {
            self.cite(&press, out);
        }
    }

    fn cite(&mut self, press: &Press, out: &mut Vec<Out>) {
        match press {
            Press::Cite(way) => self.send(*way, out),
            _ => self.add(out),
        }
    }

    pub(in crate::picker) fn restrict_repeats(
        &mut self,
        generation: Option<u64>,
        doc: Option<&crate::recents::DocumentScope>,
    ) {
        use crate::picker::draft::RepeatOf;
        let stale = |item: &KeptItem| {
            item.origin.repeat.is_some()
                && (item.origin.repeat != generation
                    || match &item.origin.of {
                        Some(RepeatOf::Document(scope)) => Some(scope) != doc,
                        Some(RepeatOf::Last) => false,
                        None => true,
                    })
        };
        for person in std::iter::once(&mut self.person).chain(self.parked.iter_mut()) {
            let n = person.draft.items.len();
            person.draft.items.retain(|i| !stale(&i.kept));
            if person.draft.items.len() != n || person.undo.iter().chain(&person.redo).any(|edit| edit.restores(&stale))
            {
                person.undo.clear();
                person.redo.clear();
                if person.draft.is_empty() {
                    person.draft.keep_order = false;
                }
            }
        }
    }

    fn suggested_document(&self) -> Option<&Manuscript> {
        self.manuscript.as_ref().filter(|doc| {
            self.person.field.is_empty()
                && (self.person.draft.is_empty() || doc.chosen)
                && self.selection.is_none()
                && self.fact.is_none()
                && self.correction.is_none()
                && self.review.is_none()
                && self.menu.is_none()
                && self.panel.is_none()
                && self.refused.is_none()
                && self.sent().is_none()
                && self.unknown().is_none()
        })
    }

    pub(in crate::picker) fn enabled(&mut self, request: Press, out: &mut Vec<Out>) {
        self.online = true;
        match request {
            Press::Lookup(query, token) => {
                self.known.forget_failed_lookup();
                self.lookup = Some((query, token));
            }
            Press::CheckPdf(pdf) => self.fact = Some(known::Fact::CheckPdf(pdf)),
            _ => return,
        }
        self.ask(out);
    }

    fn unsaved_row(&self) -> Option<&ibis_core::contract::picker::PickerRow> {
        let record = self.unsaved_hit.as_ref()?;
        self.known
            .results(self.lookup.as_ref()?)?
            .as_ref()
            .ok()?
            .iter()
            .find(|h| &h.record == record)?
            .lookup
            .as_ref()
    }

    fn key_offer(&self) -> Option<ibis_core::contract::Fingerprint> {
        if !self.zotero
            || self.known.keys.is_empty()
            || self.menu.is_some()
            || self.panel.is_some()
            || self.sent().is_some()
            || self.unknown().is_some()
            || self.blocked()
        {
            return None;
        }
        let asked = self.citation_asked(self.citation())?;
        self.known.citation_for(&asked)?.as_ref().err()?;
        Some(crate::write::key_offer(&self.known.keys))
    }

    fn disclosure(&self, request: &Press) -> Option<String> {
        match request {
            Press::Lookup(query, token) => {
                let (q, d) = self.known.rows_now(&self.person)?.disclosure.as_ref()?;
                (q == query && d.token() == *token).then(|| d.say(self.language, "picker-online-confirm-sends", &[]))
            }
            Press::CheckPdf(pdf) if self.person.field.is_empty() => {
                let known::Hint::NewPdf(current) = self.known.hint(self.fact.as_ref()?, self.language)? else {
                    return None;
                };
                (current == pdf.as_ref())
                    .then(|| current.sends.as_ref().map(|(_, s)| s.clone()))
                    .flatten()
            }
            _ => None,
        }
    }

    fn open_details(&mut self, token: Token) {
        self.person.focus = Some(token.clone());
        self.panel = Some(token);
        self.kind = None;
    }

    fn press(&mut self, screen: &Shown, press: Press, out: &mut Vec<Out>) {
        if let Press::Explain(why) = press {
            self.notice = Some(why);
            return;
        }
        if matches!(press, Press::Cancel) {
            return;
        }
        if matches!(press, Press::Move(_) | Press::Choose(_)) {
            self.person.focus = None;
        }
        if !matches!(press, Press::Cite(_) | Press::Again(_) | Press::Focus(_)) {
            self.excerpt = None;
        }
        if let Some((request, question)) = self.enable.take() {
            if screen.typing == self.person.field.number()
                && self.save_entry
                && !self.online
                && press == Press::Enable(question)
                && self.disclosure(&request).is_some()
            {
                out.push(Out::Enable(Box::new(request)));
            }
            return;
        }
        if let Some((url, question)) = self.publish.take() {
            if press == Press::Publish(url.clone(), question)
                && self.online
                && screen.typing == self.person.field.number()
            {
                self.fact = Some(known::Fact::Online(
                    ibis_core::contract::picker::PickerActionId::SaveArchiveLink,
                    url,
                    screen.number,
                ));
            }
            return;
        }
        if self.reading.is_some() {
            if let Press::Part(at) = press {
                if let Some((_, _, current)) = &mut self.read_file {
                    *current = at;
                }
                return;
            }
            self.reading = None;
            self.read_file = None;
            if !matches!(press, Press::File(..)) {
                return;
            }
        }
        if let Some((row, _)) = &self.paper
            && !matches!(&press, Press::One(request) if request.kind == copies::Kind::Key
                && request.item == row.id && request.cite == row.cite)
        {
            self.paper = None;
            return;
        }
        if let Press::ChooseBib(token) = &press {
            if self
                .review
                .as_ref()
                .is_some_and(|review| review.preview.changes.confirm == *token)
            {
                out.push(Out::Task(ibis_core::contract::picking::PickerTask::ChooseFile {
                    title: crate::catalogue::say(self.language, "picker-online-choose-bibtex", &[]),
                    extensions: vec!["bib".into()],
                }));
            }
            return;
        }
        if let Some(Review {
            record,
            preview,
            pdf,
            file,
        }) = self.review.take()
        {
            let (token, send) = match press {
                Press::Confirm(token) => (token, false),
                Press::SaveAndCite(token, front, format)
                    if *front == self.known.front
                        && self.current_style() == Some(&format)
                        && screen.typing == self.person.field.number()
                        && self.sent().is_none()
                        && self.person.draft.is_empty()
                        && self.lookup.is_some() =>
                {
                    (token, true)
                }
                _ => return,
            };
            if token == preview.changes.confirm {
                if pdf.is_some() {
                    self.fact = None;
                }
                out.push(Out::SaveEntry(record, Some(token), pdf, send, file));
            }
            return;
        }
        if !matches!(
            press,
            Press::Filter(_)
                | Press::Mark(_)
                // What the shell reads by itself, late, is not the person leaving the commands.
                | Press::Initial(_)
                | Press::Fact(known::Fact::Browser(_) | known::Fact::Page(_))
                | Press::Command(ibis_core::contract::picker::PickerActionId::KeyboardHelp)
        ) && let Some(open) = self.menu.take()
            // The key that opened the commands closes them, and the search is as it was.
            && (press == Press::Escape || press == Press::Commands && matches!(open, Menu::Commands(..)))
        {
            return;
        }
        // Each search answer owns one shared list of picks. The previous
        // list stays visible while newer words or a new part are read.
        if matches!(
            press,
            Press::Move(_) | Press::Choose(_) | Press::AddRow(_) | Press::CiteRow(..)
        ) && !self
            .known
            .rows_now(&self.person)
            .is_some_and(|rows| Arc::ptr_eq(&rows.picks, &screen.picks))
        {
            return;
        }
        match press {
            Press::Excerpt(excerpt) => {
                if let Some(passage) = &excerpt
                    && let Some(page) = passage.printed.as_deref()
                    && self.citation().iter().any(|c| {
                        c.row.id == passage.item
                            && !c.page_proposed
                            && c.details.locator.is_some()
                            && c.details.locator != crate::picker::page_locator(page)
                    })
                {
                    self.notice = Some(crate::catalogue::say(self.language, "word-pane-already-added", &[]));
                    return;
                }
                self.excerpt = excerpt;
                if self.excerpt.is_none() {
                    self.notice = Some(crate::catalogue::say(self.language, "word-pane-passage-moved", &[]));
                }
            }
            Press::Replace(id) => {
                if self.correction.is_none()
                    || screen.spent != self.known.spent
                    || self.sent().is_some()
                    || !screen
                        .offer
                        .as_ref()
                        .is_some_and(|offer| self.stands(&Press::Add, offer))
                {
                    return;
                }
                let Some(at) = self.person.draft.items.iter().position(|item| item.occurrence == id) else {
                    return;
                };
                let mut typed = self.citation().into_iter().filter(|c| c.occurrence().is_none());
                let (Some(mut new), None) = (typed.next(), typed.next()) else {
                    return;
                };
                let old = &self.person.draft.items[at].kept;
                new.replacing(self, &old.item, old.details.clone());
                let item = Item {
                    occurrence: self.person.draft.next_occurrence(),
                    kept: KeptItem::new(&new.row, &new.details, false),
                    row: Some(new.row),
                };
                self.edit(Edit::Replace(vec![id], Box::new(Edit::Insert(vec![(at, item)]))), out);
                self.clear_search(out);
            }
            Press::Repeat(id) => {
                if screen.added.contains(&id)
                    && screen.offer.as_ref().is_some_and(|o| self.stands(&Press::Add, o))
                    && let Some(mut item) = self.person.draft.items.iter().find(|i| i.occurrence == id).cloned()
                {
                    item.occurrence = self.person.draft.next_occurrence();
                    let reading = self.reading();
                    let typed = reading.count == 1
                        && screen.typing == self.person.field.number()
                        && screen
                            .marked
                            .is_some_and(|at| screen.picks[at].row.id == item.kept.item);
                    item.kept.details = reading.first.filter(|_| typed).unwrap_or_default();
                    item.kept.page_proposed = false;
                    self.edit(Edit::Insert(vec![(self.person.draft.items.len(), item)]), out);
                    if typed {
                        self.clear_search(out);
                    }
                }
            }
            Press::Read(at) => {
                if screen.typing != self.person.field.number() || self.known.front.pane || self.known.front.editor {
                    return;
                }
                let Some(pick) = screen.picks.get(at) else { return };
                let Some(rows) = self.known.rows_now(&self.person) else {
                    return;
                };
                if !rows
                    .picks
                    .iter()
                    .any(|p| view::Work::of(&p.row) == view::Work::of(&pick.row))
                {
                    return;
                }
                let cites = self.citation();
                let mut matches = cites.iter().filter(|c| c.row.id == pick.row.id);
                let printed = match (matches.next(), matches.next()) {
                    (Some(c), None) => c
                        .details
                        .locator
                        .as_ref()
                        .filter(|l| l.term == ibis_core::contract::LocatorTerm::Page)
                        .map(|l| l.value.clone()),
                    _ => None,
                };
                let words = (printed.is_none() && pick.row.sentence.is_some()).then(|| screen.words.clone());
                out.push(Out::Read(pick.row.id.clone(), pick.row.cite.clone(), printed, words));
            }
            Press::Part(_) => (),
            Press::One(request) => {
                if screen.typing == self.person.field.number() && self.sent().is_none() && self.unknown().is_none() {
                    out.push(Out::One(request));
                }
            }
            Press::File(target, action) => {
                if screen.typing == self.person.field.number()
                    && self.known.library == Some(target.library)
                    && !self.known.front.pane
                    && !self.known.front.editor
                    && self.sent().is_none()
                    && self.unknown().is_none()
                {
                    out.push(Out::File(target, action));
                }
            }
            Press::Paper(item, cite) => out.push(Out::Paper(item, cite)),
            Press::HidePeek => self.alongside = false,
            Press::Fact(fact) => {
                if screen.typing == self.person.field.number() && self.person.field.is_empty() {
                    self.fact = Some(fact);
                }
            }
            Press::Initial(text) => {
                if self.person.field.number() == 0 && self.person.field.is_empty() && self.person.draft.is_empty() {
                    self.person.field.retype(&text, 0, self.language);
                    out.push(Out::SetField { text, replaces: 0 });
                }
            }
            Press::ScreenFix(fix) => self.screen_fix(fix, out),
            Press::Selection(text) => {
                if screen.typing == self.person.field.number() && self.person.field.is_empty() {
                    self.selection = Some(text);
                }
            }
            Press::StageSelection(rows) => self.stage_selection(screen, rows, out),
            Press::Share(works) => {
                if screen.typing == self.person.field.number()
                    && screen.added == self.person.draft.order()
                    && self.staged_for_share(screen).as_ref() == Some(&works)
                {
                    out.push(Out::Task(ibis_core::contract::picking::PickerTask::Share { works }));
                }
            }
            Press::UseOwnLibrary => {
                if self.practice_words.is_some()
                    && screen.typing == self.person.field.number()
                    && screen.added == self.person.draft.order()
                    && self.sent().is_none()
                {
                    out.push(Out::Task(ibis_core::contract::picking::PickerTask::UseOwnLibrary {}));
                }
            }
            Press::OpenIdentifier(uri) => {
                let hint = self.fact.as_ref().and_then(|fact| self.known.hint(fact, self.language));
                if screen.typing == self.person.field.number()
                    && (matches!(hint, Some(known::Hint::Identifier(link)) if link == &uri)
                        || self.typed_link().as_ref() == Some(&uri))
                {
                    out.push(Out::Task(ibis_core::contract::picking::PickerTask::Open {
                        uri,
                        page: None,
                    }));
                }
            }
            Press::Stage(fact, item, cite) => {
                if screen.typing == self.person.field.number()
                    && self.fact.as_ref() == Some(&fact)
                    && self
                        .known
                        .clue(&fact, self.language)
                        .is_some_and(|r| r.id == item && r.cite == cite)
                {
                    self.fact = None;
                    out.push(Out::Stage(fact, item, cite));
                }
            }
            Press::Scope(text) => {
                let replaces = self.person.field.number();
                if screen.typing == replaces
                    && self.known.rows_now(&self.person).is_some_and(|rows| {
                        rows.filters.iter().chain(&rows.scopes).any(|(_, q)| *q == text)
                            || rows.hidden.as_ref().is_some_and(|h| h.query == text)
                    })
                {
                    self.person.field.retype(&text, replaces, self.language);
                    self.lookup = None;
                    self.unsaved_hit = None;
                    out.push(Out::SetField { text, replaces });
                }
            }
            Press::Search(text) => {
                let replaces = self.person.field.number();
                if screen.typing == replaces && self.selection.as_ref() == Some(&text) {
                    self.selection = None;
                    self.fact = None;
                    self.person.field.retype(&text, replaces, self.language);
                    out.push(Out::SetField { text, replaces });
                }
            }
            Press::Inspect(offer) => {
                if screen.typing == self.person.field.number() && self.suggested_document() == Some(&offer) {
                    self.manuscript = None;
                    out.push(Out::Inspect(offer));
                }
            }
            Press::DismissNotice => {
                self.library_undo = None;
                self.entry_undo = None;
                self.feedback
                    .push(crate::catalogue::say(self.language, "palette-dismissed", &[]));
            }
            Press::DismissClue => {
                self.manuscript = None;
                self.selection = None;
                self.fact = None;
            }
            Press::Enable(..) => (),
            Press::CheckPdf(_) | Press::Lookup(..) => {
                let failed = |query| self.known.results(query).is_some_and(|results| results.is_err());
                if self.save_entry
                    && self.lookup.as_ref().is_none_or(failed)
                    && screen.typing == self.person.field.number()
                    && self.disclosure(&press).is_some()
                {
                    if self.online {
                        self.enabled(press, out);
                    } else {
                        self.enable = Some((press, screen.number));
                    }
                }
            }
            Press::SaveKeys(token) => {
                if screen.typing == self.person.field.number() && self.key_offer() == Some(token) {
                    out.push(Out::SaveKeys(self.known.keys.clone()));
                }
            }
            Press::ReviewPdf(pdf) => {
                if self.save_entry
                    && self.person.field.is_empty()
                    && screen.typing == self.person.field.number()
                    && let Some(fact) = &self.fact
                    && matches!(self.known.hint(fact,self.language),Some(known::Hint::NewPdf(now)) if *now==pdf)
                {
                    out.push(Out::SaveEntry(pdf.record.clone(), None, Some(pdf), false, None));
                }
            }
            Press::UseHit(record) => {
                if screen.typing == self.person.field.number()
                    && self.person.draft.is_empty()
                    && self.sent().is_none()
                    && self
                        .lookup
                        .as_ref()
                        .and_then(|q| self.known.results(q)?.as_ref().ok())
                        .is_some_and(|hits| hits.iter().any(|h| h.record == record && h.lookup.is_some()))
                {
                    self.unsaved_hit = Some(record);
                }
            }
            Press::Existing(record) => {
                if self.unsaved_row().is_some() {
                    return;
                }
                if screen.typing == self.person.field.number()
                    && let Some(row) = self
                        .lookup
                        .as_ref()
                        .and_then(|q| self.known.results(q)?.as_ref().ok())
                        .and_then(|hits| hits.iter().find(|h| h.record == record)?.held.as_ref())
                        .cloned()
                    && !self.person.draft.items.iter().any(|i| i.kept.item == row.id)
                {
                    let item = Item {
                        occurrence: self.person.draft.next_occurrence(),
                        kept: KeptItem::new(&row, &Default::default(), false),
                        row: Some(row),
                    };
                    self.edit(Edit::Insert(vec![(self.person.draft.items.len(), item)]), out);
                    self.lookup = None;
                    self.clear_search(out);
                }
            }
            Press::Publish(..) => (),
            Press::CheckOnline(id, value) => {
                if self.online
                    && screen.typing == self.person.field.number()
                    && self.online_target(screen, id).as_ref() == Some(&value)
                {
                    if id == ibis_core::contract::picker::PickerActionId::SaveArchiveLink {
                        self.publish = Some((value, screen.number));
                    } else {
                        self.fact = Some(known::Fact::Online(id, value, screen.number));
                    }
                }
            }
            Press::Link(uri) => {
                if screen.typing == self.person.field.number() && crate::online::public_link(&uri).is_some() {
                    out.push(Out::Task(ibis_core::contract::picking::PickerTask::Open {
                        uri,
                        page: None,
                    }));
                }
            }
            Press::Placeholder(mark, front) => {
                if screen.typing == self.person.field.number() {
                    self.send_placeholder(mark, *front, out);
                }
            }
            Press::Word(command, format, front) => {
                if self.known.front == *front && self.word_format(command) == Some(format.clone()) {
                    out.push(Out::Task(ibis_core::contract::picking::PickerTask::Word {
                        change: if command == ibis_core::contract::picker::PickerActionId::Undo {
                            self.word_undo.take()
                        } else {
                            None
                        },
                        command,
                        format,
                    }));
                }
            }
            Press::CopyReport(text) => {
                if self
                    .fact
                    .as_ref()
                    .and_then(|fact| self.known.hint(fact, self.language))
                    .is_some_and(|h| matches!(h,known::Hint::Report(report,_) if *report == text))
                {
                    out.push(Out::Task(ibis_core::contract::picking::PickerTask::Copy {
                        text,
                        html: None,
                        rtf: None,
                    }));
                }
            }
            Press::OpenPdf(uri) => {
                if screen.typing == self.person.field.number()
                    && self
                        .lookup
                        .as_ref()
                        .and_then(|q| self.known.results(q)?.as_ref().ok())
                        .is_some_and(|hits| hits.iter().any(|h| h.pdf.as_ref() == Some(&uri)))
                {
                    out.push(Out::Task(ibis_core::contract::picking::PickerTask::Open {
                        uri,
                        page: None,
                    }));
                }
            }
            Press::Review(record) => {
                if self.save_entry
                    && screen.typing == self.person.field.number()
                    && (self.known.rows_now(&self.person).and_then(|r| r.entry.as_ref()) == Some(&record)
                        || self
                            .lookup
                            .as_ref()
                            .and_then(|q| self.known.results(q))
                            .is_some_and(|r| {
                                r.as_ref()
                                    .is_ok_and(|v| v.iter().any(|h| h.held.is_none() && h.record == record))
                            }))
                {
                    out.push(Out::SaveEntry(record, None, None, false, None));
                }
            }
            Press::Confirm(_) | Press::ChooseBib(_) | Press::SaveAndCite(..) => (),
            Press::SendList(draft, front, format) => {
                if self.can_send_list()
                    && self.list.as_ref() == Some(&draft)
                    && self.current_style() == Some(&format)
                    && self.known.front == *front
                    && screen.typing == self.person.field.number()
                {
                    let mut prepared = (*draft).clone();
                    if format_for_list(&format) == Some(true) {
                        prepared.held = Some("bibtex".into());
                    } else {
                        for kept in &mut prepared.items {
                            kept.details.form = Some(ibis_core::contract::CitationForm::BibliographyOnly);
                        }
                    }
                    self.prepare(prepared, out);
                }
            }
            Press::Open(item, cite, page) => out.push(Out::Open(item, cite, page)),
            Press::Reopen(draft) => {
                let empty = self.person.draft.is_empty() && self.person.field.is_empty();
                let replace = self.last.as_ref() == Some(&draft)
                    && self.sent().is_none()
                    && screen.added == self.person.draft.order()
                    && screen
                        .offer
                        .as_ref()
                        .is_some_and(|offer| self.stands(&Press::Add, offer))
                    && !self.reading().conflict;
                if (empty || replace)
                    && screen.typing == self.person.field.number()
                    && self.correction.is_none()
                    && self.refused.is_none()
                    && (self.last.as_ref() == Some(&draft)
                        || self.list.as_ref() == Some(&draft)
                        || self.repeats.iter().any(|(_, present)| present == &draft))
                {
                    // Materialize what would be discarded so one Undo brings it
                    // back, including the page or signal supplied by the search.
                    if !empty && !self.person.field.is_empty() {
                        self.add(out);
                        if !self.person.field.is_empty() {
                            return;
                        }
                    }
                    let mut edit = self.person.draft.insert(draft.items.iter().cloned());
                    if !self.person.draft.is_empty() {
                        edit = Edit::Replace(self.person.draft.order(), Box::new(edit));
                    }
                    self.edit(Edit::Recall(Box::new(edit), draft.keep_order, draft.held.clone()), out);
                }
            }
            Press::StartOver => {
                if screen.typing == self.person.field.number() {
                    self.feedback
                        .push(crate::catalogue::say(self.language, "palette-started-over", &[]));
                    for cite in self.citation() {
                        if let Some(id) = cite.occurrence() {
                            self.person.draft.set_typed(id, &cite);
                        }
                    }
                }
                self.edit(Edit::Take(screen.added.clone()), out);
                if screen.typing == self.person.field.number() {
                    self.clear_search(out);
                }
            }
            Press::Formats(query) => out.push(Out::Formats(query)),
            Press::Commands => self.menu = Some(Menu::Commands(String::new(), None)),
            Press::Filter(query) => match &mut self.menu {
                Some(Menu::Commands(filter, marked) | Menu::Files(_, filter, marked)) => {
                    *filter = query;
                    *marked = None;
                }
                Some(Menu::Formats(..)) => out.push(Out::Formats(query)),
                None => (),
            },
            Press::Mark(id) => {
                if let Some(Menu::Commands(_, marked) | Menu::Files(_, _, marked)) = &mut self.menu {
                    *marked = Some(id.clone());
                }
                if let Some(Menu::Formats(menu, _, control)) = &mut self.menu {
                    if let Some(style) = id.strip_prefix("style-") {
                        menu.preferred_selection = Some(style.to_owned());
                        *control = None;
                    } else {
                        *control = Some(id);
                    }
                }
            }
            Press::ResizeText(from, to) => out.push(Out::ResizeText(from, to)),
            Press::ChangeFormat(request) => out.push(Out::ChangeFormat(request)),
            Press::Command(id) => (commands::command(id).run)(self, out),
            Press::Add | Press::Cite(_) => self.take(screen, press, out),
            Press::QuickAdd if screen.typing == self.person.field.number() && screen.offer.is_some() => {
                self.take(screen, Press::Add, out)
            }
            Press::QuickAdd => {
                let offer = screen.offer.clone().filter(|_| screen.spent == self.known.spent);
                self.held = Some(Held { press, offer });
            }
            Press::Permission(permission) => {
                out.push(Out::Task(ibis_core::contract::picking::PickerTask::Permission {
                    permission,
                }))
            }
            Press::Recover(action) => out.push(Out::Recover(action)),
            Press::RetrySave => {
                if self.unsaved {
                    self.save(out);
                }
            }
            Press::Cancel | Press::Explain(_) => (),
            Press::AddRow(at) => {
                if let Some(pick) = screen.picks.get(at)
                    && screen.spent == self.known.spent
                    && screen.offer.as_ref().map_or_else(
                        || screen.tokens.is_empty() && self.citation().is_empty(),
                        |offer| self.stands(&Press::Add, offer),
                    )
                    && screen.typing == self.person.field.number()
                    && !self.known.searching(&self.person, self.language)
                    && self.person.draft.order() == screen.added
                {
                    self.person.field.choose(pick, &screen.words, Some((screen.number, at)));
                    if self.offer().is_some() && self.citation().iter().any(|cite| cite.row.id == pick.row.id) {
                        self.add(out);
                    }
                }
            }
            Press::AcceptRecord(id, print) => {
                if let Some(Standing::Changed(row)) = self.known.standing_of(id)
                    && row.cite == print
                    && self.person.draft.accept(id, &row.clone())
                {
                    self.save(out);
                }
            }
            Press::Escape => {
                if self.unsaved_hit.take().is_some() {
                    return;
                }
                if self.panel.take().is_some() {
                    return;
                }
                if self.sent().is_some() || screen.spent != self.known.spent {
                    self.notice = Some(crate::catalogue::say(self.language, "picker-delivery-too-late", &[]));
                } else if screen.typing == self.person.field.number() {
                    self.clear_search(out);
                }
            }
            Press::Focus(token) => {
                if screen.typing == self.person.field.number() && self.citation().iter().any(|c| c.token == token) {
                    self.person.focus = Some(token);
                }
            }
            Press::OpenDetails(token) => {
                if self.unsaved_row().is_some() || screen.typing != self.person.field.number() {
                    return;
                }
                if screen.offer.is_none() && matches!(token, Token::Typed(_)) && screen.target.as_ref() == Some(&token)
                {
                    // Only open an editor. Add and Return still need their own offer.
                    self.held = Some(Held {
                        press: Press::OpenDetails(token),
                        offer: None,
                    });
                } else if self.citation().iter().any(|c| c.token == token)
                    && (matches!(token, Token::Added(_))
                        || screen.offer.as_ref().is_some_and(|o| self.stands(&Press::Add, o)))
                {
                    self.open_details(token);
                }
            }
            Press::FinishDetails(token) => {
                if self.panel.as_ref() == Some(&token) && screen.typing == self.person.field.number() {
                    if matches!(token, Token::Typed(_)) {
                        if !screen.offer.as_ref().is_some_and(|o| self.stands(&Press::Add, o))
                            || self.reading().conflict
                        {
                            return;
                        }
                        self.add(out);
                    }
                    self.panel = None;
                }
            }
            Press::ChangeDetails(token, control, kind, details) => {
                use ibis_core::contract::picker::PickerDetailControl::*;
                if self.panel.as_ref() != Some(&token) {
                    return;
                }
                let Some(cite) = self.citation().into_iter().find(|c| c.token == token) else {
                    return;
                };
                let mut changed = cite.details;
                match control {
                    LocatorKind => {
                        self.kind = Some(kind);
                        if let Some(l) = &mut changed.locator {
                            l.term = kind;
                        }
                    }
                    LocatorValue => {
                        changed.locator = details.locator;
                        if let Some(l) = &mut changed.locator {
                            l.term = self.kind.unwrap_or(kind);
                        }
                    }
                    Prefix => changed.prefix = details.prefix,
                    Suffix => changed.suffix = details.suffix,
                    ShowAs => changed.form = details.form,
                }
                match token {
                    Token::Added(id) => {
                        self.person.field.edited(id);
                        if self.person.draft.set_details(id, changed) {
                            self.save(out);
                        }
                    }
                    Token::Typed(_) => self.person.proposal = Some((token, crate::picker::details::tidy(changed))),
                }
            }
            Press::CiteRow(at, way) => {
                if screen.spent == self.known.spent
                    && screen.typing == self.person.field.number()
                    && self.sent().is_none()
                    && at < screen.picks.len()
                    && screen
                        .offer
                        .as_ref()
                        .is_some_and(|shown| self.stands(&Press::Cite(way), shown))
                {
                    self.cite_row(screen, at, way, out);
                }
            }
            Press::Again(again) => self.settle_unknown(again, screen, out),
            Press::Move(steps) => {
                let now = self.person.field.chosen_on(screen.number).or(screen.marked);
                let last = screen.picks.len().checked_sub(1);
                if let Some(last) = last {
                    let to = match now {
                        Some(at) => at.saturating_add_signed(steps as isize).min(last),
                        None if steps < 0 => last,
                        None => (steps.unsigned_abs() as usize).saturating_sub(1).min(last),
                    };
                    self.person
                        .field
                        .choose(&screen.picks[to], &screen.words, Some((screen.number, to)));
                }
            }
            Press::Choose(item) => {
                if let Some(at) = screen.picks.iter().position(|pick| pick.row.id == item) {
                    self.person
                        .field
                        .choose(&screen.picks[at], &screen.words, Some((screen.number, at)));
                }
            }
            Press::Remove(token) => match token {
                Token::Added(occurrence) => self.remove_added(occurrence, screen.number, out),
                Token::Typed(work) => self.person.field.remove(&work.item, screen.typing),
            },
            Press::Backspace => {
                if self.person.field.is_empty()
                    && let Some(Token::Added(occurrence)) = screen.tokens.last()
                {
                    self.remove_added(*occurrence, screen.number, out);
                }
            }
            Press::Reorder(occurrence, steps) => {
                if screen.typing == self.person.field.number()
                    && screen.added == self.person.draft.order()
                    && let Some(order) = screen.moved(occurrence, steps)
                {
                    self.person.focus = Some(Token::Added(occurrence));
                    self.edit(Edit::Order { order, keep: true }, out);
                }
            }
            Press::KeepOrder(keep) => {
                let order = self.person.draft.order();
                self.edit(Edit::Order { order, keep }, out);
            }
            Press::Style(style) => {
                if !self.fixed_style {
                    self.edit(Edit::Style(style), out)
                } else if self.restyles()
                    && let Some(style) = style
                    && crate::outputs::find(&style)
                        .is_some_and(|f| matches!(f.output, ibis_core::contract::OutputSpec::Csl { .. }))
                {
                    out.push(Out::Task(ibis_core::contract::picking::PickerTask::Word {
                        change: None,
                        command: ibis_core::contract::picker::PickerActionId::WordRestyle,
                        format: Some(style),
                    }));
                }
            }
            Press::Undo => {
                if let Some(edit) = self.person.undo.pop()
                    && let Some(back) = self.person.draft.apply(edit)
                {
                    self.feedback
                        .push(crate::catalogue::say(self.language, "claim-draft-undo", &[]));
                    self.person.redo.push(back);
                    self.save(out);
                }
            }
            Press::Redo => {
                if let Some(edit) = self.person.redo.pop()
                    && let Some(back) = self.person.draft.apply(edit)
                {
                    self.feedback
                        .push(crate::catalogue::say(self.language, "claim-draft-redo", &[]));
                    self.person.undo.push(back);
                    self.save(out);
                }
            }
            Press::Sort(sort) => self.person.sort = sort,
            Press::ClearSearch => {
                if screen.typing == self.person.field.number() {
                    self.clear_search(out);
                    self.feedback
                        .push(crate::catalogue::say(self.language, "palette-cleared", &[]));
                }
            }
        }
    }

    fn remove_added(&mut self, occurrence: u64, screen: u64, out: &mut Vec<Out>) {
        let Some(item) = self.person.draft.items.iter().find(|i| i.occurrence == occurrence) else {
            return;
        };
        let text = self
            .shelf_row(item)
            .map(|row| {
                crate::catalogue::left(
                    Some(self.language),
                    &[],
                    &[ibis_core::contract::write::Became::TakenBack.at(&row.title)],
                )
                .unwrap_or_default()
            })
            .unwrap_or_else(|| crate::catalogue::say(self.language, "palette-removed", &[]));
        self.edit(Edit::Take(vec![occurrence]), out);
        self.removed = Some((screen, text));
    }

    fn edit(&mut self, edit: Edit, out: &mut Vec<Out>) {
        if let Edit::Order { keep, .. } = &edit {
            self.feedback.push(crate::catalogue::say(
                self.language,
                if *keep {
                    "palette-your-order"
                } else {
                    "palette-style-order"
                },
                &[],
            ));
        }
        if let Some(back) = self.person.draft.apply(edit) {
            self.person.undo.push(back);
            self.person.redo.clear();
            self.save(out);
        }
    }

    /// Everything typed that names a paper goes on the shelf, as one step.
    fn add(&mut self, out: &mut Vec<Out>) {
        if self.unsaved_row().is_some() {
            self.notice = Some(crate::catalogue::say(self.language, "picker-online-save-to-stage", &[]));
            return;
        }
        let reading = self.reading();
        if reading.conflict {
            return;
        }
        let mut new = Vec::new();
        let mut changed = false;
        for cite in self.citation() {
            match cite.token {
                // The page typed for a reference that is there already is its page now.
                Token::Added(occurrence) => changed |= self.person.draft.set_typed(occurrence, &cite),
                Token::Typed(_) => {
                    let occurrence = self.person.draft.next_occurrence();
                    let kept = KeptItem::new(&cite.row, &cite.details, cite.page_proposed);
                    new.push(Item {
                        occurrence,
                        kept: KeptItem {
                            origin: Origin::default(),
                            ..kept
                        },
                        row: Some(cite.row),
                    });
                }
            }
        }
        if !new.is_empty() {
            let at = self.person.draft.items.len();
            let insert = Edit::Insert(new.into_iter().map(|item| (at, item)).collect());
            let edit = match self.single {
                Some(id) if self.person.draft.order() == [id] => Edit::Replace(vec![id], Box::new(insert)),
                _ => insert,
            };
            self.edit(edit, out);
        } else if changed {
            self.save(out);
        } else if reading.duplicate {
            self.notice = Some(crate::catalogue::say(
                self.language,
                "picker-reference-already-added",
                &[],
            ));
            return;
        }
        self.clear_search(out);
    }

    fn clear_search(&mut self, out: &mut Vec<Out>) {
        if self.person.field.is_empty() {
            return;
        }
        self.person.proposal = None;
        let replaces = self.person.field.number();
        self.person.field.clear();
        out.push(Out::SetField {
            text: String::new(),
            replaces,
        });
    }

    fn save(&self, out: &mut Vec<Out>) {
        out.push(Out::Save(self.person.draft.kept()));
    }

    fn view(&self) -> Screen {
        let mut screen = self.screen(self.next_screen);
        screen.arrange(self.screens.back());
        screen
    }

    /// A press can name a drawing only after its buttons and their meanings agree.
    fn remember(&mut self, shown: Shown) {
        self.next_screen += 1;
        if self.screens.len() == SCREENS {
            self.screens.pop_front();
        }
        self.screens.push_back(shown);
    }
}

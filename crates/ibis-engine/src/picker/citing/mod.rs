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
mod composing;
pub(super) mod copies;
pub(super) mod delivery;
mod draft;
mod field;
pub(super) mod files;
pub(super) mod known;
mod menu;
mod press;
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
use ibis_core::contract::picker::{
    PickerActionId, PickerChangeFormatRequest, PickerDetailControl, PickerDetails, PickerRow, PickerSort,
};
use ibis_core::contract::picking::{PickedWork, PickerPermission, PickerTask};
use ibis_core::contract::{CitationForm, Fingerprint, ItemRef, Language, LocatorTerm, OutputSpec};
use std::collections::VecDeque;
use std::sync::Arc;

/// CSL writes entries. A citation-key format needs the records for a .bib.
fn format_for_list(format: &str) -> Option<bool> {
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
    pub(in crate::picker) paper: Option<(PickerRow, ibis_core::contract::picker::PickerPeek)>,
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
    pub(in crate::picker) output: Option<(Fingerprint, ibis_core::contract::picker::PickerOutputKind, String)>,
    pub(in crate::picker) proposals: usize,
    pub(in crate::picker) project_problem: Option<ibis_core::contract::picker::ProjectOpenReference>,
    pub(in crate::picker) removed: Option<(u64, String)>,
    feedback: Vec<String>,
    pub(in crate::picker) library_undo: Option<u64>,
    pub(in crate::picker) word_undo: Option<Fingerprint>,
    pub(in crate::picker) entry_undo: Option<String>,
    pub(in crate::picker) copied: bool,
    pub(in crate::picker) receipt_fix: Option<ibis_core::contract::picker::PickerFix>,
    lookup: Option<(String, String)>,
    pub(in crate::picker) review: Option<Review>,
    pub(in crate::picker) excerpt: Option<Arc<Excerpt>>,
    reader: Option<(PickerRow, PickerDetails)>,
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
    /// Word's document couldn't be read for want of a permission, so a citation is only copied.
    pub(in crate::picker) unread: bool,
    panel: Option<Token>,
    kind: Option<LocatorTerm>,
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
    pub(in crate::picker) cite: Fingerprint,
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
    Assistant(Fingerprint, ibis_core::contract::picker::PickerOutputDecision),
    Project(Fingerprint, ibis_core::contract::picker::ProjectReferenceDecision),
}

/// What a press names is on its screen: a row there, or a reference of its citation.
#[derive(Clone, PartialEq)]
pub(super) enum Press {
    Excerpt(Option<Arc<Excerpt>>),
    RetrySave,
    Permission(PickerPermission),
    Recover(Recovery),
    Repeat(u64),
    Replace(u64),
    Read(usize),
    Part(usize),
    File(Arc<files::Target>, files::Action),
    One(Arc<copies::Request>),
    Paper(ItemRef, Fingerprint),
    HidePeek,
    Inspect(Manuscript),
    Fact(known::Fact),
    Selection(String),
    ScreenFix(screen_text::Fix),
    Initial(String),
    Search(String),
    Scope(String),
    Stage(known::Fact, ItemRef, Fingerprint),
    StageSelection(Arc<Vec<PickerRow>>),
    OpenIdentifier(String),
    UseOwnLibrary,
    Share(Vec<PickedWork>),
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
    CheckOnline(PickerActionId, String),
    Publish(String, u64),
    Link(String),
    Word(PickerActionId, Option<String>, Box<Front>),
    CopyReport(String),
    Placeholder(String, Box<Front>),
    SaveKeys(Fingerprint),
    ChooseBib(Fingerprint),
    Confirm(Fingerprint),
    SaveAndCite(Fingerprint, Box<Front>, String),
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
    /// Obsolete input ends a pending delivery without dismissing Undo.
    Rejected,
    Cancel,
    Escape,
    QuickAdd,
    Commands,
    Reopen(Arc<PickerDraft>),
    Open(ItemRef, Fingerprint, Option<std::num::NonZeroU32>),
    Formats(String),
    Filter(String),
    Mark(String),
    ResizeText(TextSize, TextSize),
    ChangeFormat(Box<PickerChangeFormatRequest>),
    StartOver,
    Command(PickerActionId),
    AddRow(usize),
    AcceptRecord(u64, Fingerprint),
    Focus(Token),
    OpenDetails(Token),
    FinishDetails(Token),
    ChangeDetails(Token, PickerDetailControl, LocatorTerm, PickerDetails),
}

/// What the caller does.
pub(super) enum Out {
    Read(ItemRef, Fingerprint, Option<String>, Option<String>),
    File(Arc<files::Target>, files::Action),
    One(Arc<copies::Request>),
    Paper(ItemRef, Fingerprint),
    Inspect(Manuscript),
    Stage(known::Fact, ItemRef, Fingerprint),
    Recover(Recovery),
    Enable(Box<Press>),
    SaveKeys(Vec<crate::write::SuggestedKey>),
    SaveEntry(
        known::Entry,
        Option<Fingerprint>,
        Option<known::Dropped>,
        bool,
        Option<std::path::PathBuf>,
    ),
    Start(u64, Question),
    Open(ItemRef, Fingerprint, Option<std::num::NonZeroU32>),
    Formats(String),
    ResizeText(TextSize, TextSize),
    ChangeFormat(Box<PickerChangeFormatRequest>),
    Task(PickerTask),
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
    fn staged_for_share(&self, shown: &Shown) -> Option<Vec<PickedWork>> {
        if !self.desktop()
            || self.correction.is_some()
            || self.refused.is_some()
            || self.person.draft.is_empty()
            || !self.settled()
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
            works.push(PickedWork {
                item: row.id.clone(),
                cite: row.cite.clone(),
            });
        }
        (works.len() == shown.added.len()).then_some(works)
    }

    pub(in crate::picker) fn picked(&self) -> Vec<PickedWork> {
        self.citation()
            .iter()
            .map(|c| PickedWork {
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
            && self.settled()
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
                    self.close();
                    self.manuscript = None;
                    self.fact = None;
                    self.selection = None;
                    self.menu = None;
                    self.panel = None;
                    self.person.proposal = None;
                    self.person.focus = None;
                    self.person.field.retype(&text, number, self.language);
                }
            }
            Input::Press { opening, screen, what } => {
                if !matches!(
                    what,
                    Press::Focus(_) | Press::Rejected | Press::Cancel | Press::Explain(_)
                ) {
                    self.removed = None;
                    self.dismiss();
                }
                let screen = self.screens.iter().find(|shown| shown.number == screen).cloned();
                if let Some(screen) = screen.filter(|_| opening == self.opening) {
                    if !cancelled {
                        self.press(&screen, what, &mut out);
                    } else {
                        self.notice = Some(self.say("picker-delivery-stopped"));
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
                self.close();
                if matches!(self.fact, Some(known::Fact::Online(..) | known::Fact::CheckPdf(_))) {
                    self.fact = None;
                }
                self.known.library = library
            }
            Input::Front(front) => {
                // A press meant for one app never reaches another.
                if front != self.known.front {
                    self.held = None;
                    self.known.front = front;
                    self.paste_allowed();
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
        self.known.opens = self.return_may_open();
        self.known.details = self.controls.details;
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
        self.edit(Edit::Recall(Some(Box::new(edit)), false, draft.held.clone()), out);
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
            if self.take_offer(&press, &offer, out) {
                self.ask(out);
                return;
            }
            if press != Press::QuickAdd {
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
        } else {
            self.take_offer(&press, offer, out);
        }
    }

    fn take_offer(&mut self, press: &Press, offer: &Offer, out: &mut Vec<Out>) -> bool {
        if !self.stands(press, offer) {
            if matches!(press, Press::Cite(_)) {
                self.notice = Some(self.say("picker-offer-changed"));
            }
            return false;
        }
        match press {
            Press::Cite(way) => self.send(*way, out),
            _ => self.add(out),
        }
        true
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
                && self.settled()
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

    fn unsaved_row(&self) -> Option<&PickerRow> {
        let record = self.unsaved_hit.as_ref()?;
        self.hits()?.iter().find(|h| &h.record == record)?.lookup.as_ref()
    }

    fn key_offer(&self) -> Option<Fingerprint> {
        if !self.zotero
            || self.known.keys.is_empty()
            || self.menu.is_some()
            || self.panel.is_some()
            || !self.settled()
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
            .unwrap_or_else(|| self.say("palette-removed"));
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
            self.notice = Some(self.say("picker-online-save-to-stage"));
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
            self.notice = Some(self.say("picker-reference-already-added"));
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

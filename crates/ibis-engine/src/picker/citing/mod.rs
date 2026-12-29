//! One open picker as one value, and the one function that changes it.
//!
//! [`Person`] is what the person did, [`Known`] what Ibis found out. An answer
//! never changes what the person did, except that a part of the search without a
//! choice takes its first match. A screen is a value that says what each press on
//! it does, and a press names its screen.
//!
//! [`Session::step`] has no thread, clock, file or network. Whoever calls it does
//! what the [`Out`]s ask and brings the answers back.
pub(super) mod delivery;
mod draft;
mod field;
pub(super) mod known;
mod menu;
#[cfg(test)]
mod random;
mod reader;
#[cfg(test)]
mod tests;
mod view;
mod wire;
use super::connection::document::Manuscript;
use menu::Menu;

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

/// How many earlier screens a press may still name.
const SCREENS: usize = 64;

pub(crate) struct Session {
    pub(super) correction: Option<super::correction::Correction>,
    pub(super) refused: Option<&'static str>,
    pub(in crate::picker) paper: Option<(ItemRef, ibis_core::contract::picker::PickerPeek)>,
    pub(in crate::picker) why: Option<String>,
    pub(in crate::picker) manuscript: Option<Manuscript>,
    fact: Option<known::Fact>,
    selection: Option<String>,
    pub(in crate::picker) zotero: bool,
    pub(in crate::picker) save_entry: bool,
    pub(in crate::picker) online: bool,
    pub(in crate::picker) proposals: usize,
    lookup: Option<(String, String)>,
    pub(in crate::picker) review: Option<(known::Entry, crate::online::AdditionPreview, Option<known::Dropped>)>,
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
    pub(super) last: Option<Arc<PickerDraft>>,
    pub(super) repeats: Vec<(String, Arc<PickerDraft>)>,
    pub(super) list: Option<Arc<PickerDraft>>,
    pub controls: crate::picker::PickerChoices,
    pub stays: bool,
    pub fixed_style: bool,
    panel: Option<u64>,
    kind: Option<ibis_core::contract::LocatorTerm>,
    pub(in crate::picker) notice: Option<String>,
    pub(in crate::picker) unsaved: bool,
    spoken_notice: Option<u64>,
    pub(in crate::picker) confirmation: Option<String>,
}

/// Changed by presses and typing.
#[derive(Default)]
pub(super) struct Person {
    pub field: Field,
    pub draft: Draft,
    pub sort: PickerSort,
    /// What each step back or forward does. An edit names occurrences, never a whole
    /// citation, so it leaves alone what was changed since.
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

/// A press that cites, waiting for the match of what was typed after its screen.
struct Held {
    press: Press,
    offer: Option<Offer>,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::picker) struct Excerpt {
    item: ItemRef,
    cite: ibis_core::contract::Fingerprint,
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

/// What a press names is on its screen: a row there, or a reference of its citation.
#[derive(Clone, PartialEq)]
pub(super) enum Press {
    Excerpt(Option<Arc<Excerpt>>),
    RetrySave,
    Repeat(u64),
    Replace(u64),
    Read(usize),
    Paper(ItemRef, ibis_core::contract::Fingerprint),
    Inspect(Manuscript),
    Fact(known::Fact),
    Selection(String),
    Initial(String),
    Search(String),
    Stage(known::Fact, ItemRef, ibis_core::contract::Fingerprint),
    DismissClue,
    Lookup(String, String),
    ReviewPdf(known::Dropped),
    Review(known::Entry),
    SaveKeys(ibis_core::contract::Fingerprint),
    Confirm(ibis_core::contract::Fingerprint),
    Move(i32),
    Choose(ItemRef),
    /// Put what the screen offers on the shelf, and search for the next.
    Add,
    /// Put the whole citation in the document, or on the clipboard.
    Cite(Way),
    /// The same with another paper of the list than the marked one.
    CiteRow(ItemRef, Way),
    /// Nobody could tell whether the last citation arrived: put it in again, or it is there.
    Again(bool),
    Remove(Token),
    /// In an empty search: take the last reference out.
    Backspace,
    /// Move a reference this many places. The citation then keeps this order.
    Reorder(u64, i32),
    Details(Token, PickerDetails),
    KeepOrder(bool),
    Style(Option<String>),
    /// The record behind a reference is another one now, and is meant.
    Undo,
    Redo,
    Sort(PickerSort),
    ClearSearch,
    Cancel,
    Escape,
    QuickAdd,
    Commands,
    Reopen(Arc<PickerDraft>),
    Open(ItemRef, ibis_core::contract::Fingerprint, Option<std::num::NonZeroU32>),
    Formats(String),
    Filter(String),
    Mark(String),
    Remember(String),
    StartOver,
    Command(ibis_core::contract::picker::PickerActionId),
    AddRow(usize),
    AcceptRecord(u64, ibis_core::contract::Fingerprint),
    OpenDetails(Token),
    ChangeDetails(
        u64,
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
    Paper(ItemRef, ibis_core::contract::Fingerprint),
    Inspect(Manuscript),
    Stage(known::Fact, ItemRef, ibis_core::contract::Fingerprint),
    SaveKeys(Vec<crate::write::SuggestedKey>),
    SaveEntry(
        known::Entry,
        Option<ibis_core::contract::Fingerprint>,
        Option<known::Dropped>,
    ),
    Start(u64, Question),
    Open(ItemRef, ibis_core::contract::Fingerprint, Option<std::num::NonZeroU32>),
    Formats(String),
    Remember(String),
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
            correction: None,
            parked: None,
            single: None,
            refused: None,
            person: Person::default(),
            known: Known::new(recent),
            screens: VecDeque::new(),
            next_screen: 1,
            held: None,
            delivery: Delivery::Idle,
            paper: None,
            why: None,
            manuscript: None,
            fact: None,
            selection: None,
            reader: None,
            excerpt: None,
            zotero: false,
            save_entry: false,
            online: false,
            proposals: 0,
            lookup: None,
            review: None,
            last_order: 0,
            menu: None,
            last: None,
            repeats: vec![],
            list: None,
            controls: Default::default(),
            stays: false,
            fixed_style: false,
            panel: None,
            kind: None,
            notice: None,
            unsaved: false,
            spoken_notice: None,
            confirmation: None,
        }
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
                    self.excerpt = None;
                    self.paper = None;
                    self.manuscript = None;
                    self.fact = None;
                    self.selection = None;
                    self.lookup = None;
                    self.review = None;
                    self.menu = None;
                    self.panel = None;
                    self.person.field.retype(&text, number, self.language);
                }
            }
            Input::Press { opening, screen, what } => {
                self.dismiss();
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
                self.excerpt = None;
                self.paper = None;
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
            .is_some_and(|id| !self.person.draft.items.iter().any(|i| i.occurrence == id))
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

    fn ask(&mut self, out: &mut Vec<Out>) {
        let rows = self.known.rows_asked(&self.person, self.language);
        let works = self.known.works_asked(&self.person, self.language);
        self.known.want(rows, works, out);
        if self.person.field.is_empty() {
            self.lookup = None;
        }
        self.known.lookup(self.lookup.clone(), out);
        self.known.want_clue(self.fact.clone(), self.language, out);
        // The citation is written for settled papers only.
        let settled = !self.known.searching(&self.person, self.language) && !self.blocked();
        let citation = settled.then(|| self.citation_asked(self.citation())).flatten();
        self.known.want_citation(citation, out);
        self.ask_panels(out);
    }

    /// The next thing the person does ends a waiting press and what was said about the last.
    fn dismiss(&mut self) {
        self.held = None;
        self.notice = None;
        self.confirmation = None;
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
            || matches!(press, Press::Cite(_) | Press::Add) && self.writing()
    }

    /// Whether what was offered then is offered now. Putting papers on the shelf sends
    /// nothing, so only a press that does asks what would arrive.
    fn stands(&self, press: &Press, offer: &Offer) -> bool {
        self.offer().is_some_and(|now| match press {
            Press::Cite(_) => now == *offer && now.arrives.is_some(),
            _ => {
                now.excerpt == offer.excerpt
                    && now.works == offer.works
                    && now.front == offer.front
                    && now.style == offer.style
                    && now.keep_order == offer.keep_order
                    && (offer.arrives.is_none() || now.arrives == offer.arrives)
            }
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
        if let Some(offer) = offer {
            if self.stands(&press, &offer) {
                self.cite(&press, out);
                self.ask(out);
            }
            return;
        }
        // Only Shift+Return can take a match before it was drawn. Nothing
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
        if matches!(press, Press::Cite(_)) && offer.arrives.is_none() {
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
        self.manuscript.as_ref().filter(|_| {
            self.person.field.is_empty()
                && self.person.draft.is_empty()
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

    fn press(&mut self, screen: &Shown, press: Press, out: &mut Vec<Out>) {
        if matches!(press, Press::Cancel) {
            return;
        }
        if !matches!(press, Press::Cite(_) | Press::Again(_)) {
            self.excerpt = None;
        }
        if self.paper.take().is_some() {
            return;
        }
        if let Some((record, preview, pdf)) = self.review.take() {
            if let Press::Confirm(token) = press
                && token == preview.changes.confirm
            {
                if pdf.is_some() {
                    self.fact = None;
                }
                out.push(Out::SaveEntry(record, Some(token), pdf));
            }
            return;
        }
        if !matches!(press, Press::Filter(_) | Press::Mark(_)) && self.menu.take().is_some() && press == Press::Escape {
            return;
        }
        match press {
            Press::Excerpt(excerpt) => {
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
                new.replacing(self.person.draft.items[at].kept.details.clone());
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
                    item.kept.details = PickerDetails::default();
                    item.kept.page_proposed = false;
                    self.edit(Edit::Insert(vec![(self.person.draft.items.len(), item)]), out);
                }
            }
            Press::Read(at) => {
                if screen.typing != self.person.field.number()
                    || self.known.front.pane
                    || self.known.front.editor.is_some()
                {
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
            Press::Paper(item, cite) => out.push(Out::Paper(item, cite)),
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
            Press::Selection(text) => {
                if screen.typing == self.person.field.number() && self.person.field.is_empty() {
                    self.selection = Some(text);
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
            Press::DismissClue => {
                self.manuscript = None;
                self.selection = None;
                self.fact = None;
            }
            Press::Lookup(query, token) => {
                if self.online
                    && self.lookup.is_none()
                    && screen.typing == self.person.field.number()
                    && self
                        .known
                        .rows_now(&self.person)
                        .and_then(|r| r.disclosure.as_ref())
                        .is_some_and(|(q, t, _)| q == &query && t == &token)
                {
                    self.lookup = Some((query, token));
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
                    out.push(Out::SaveEntry(pdf.record.clone(), None, Some(pdf)));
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
                            .is_some_and(|r| r.as_ref().is_ok_and(|v| v.contains(&record))))
                {
                    out.push(Out::SaveEntry(record, None, None));
                }
            }
            Press::Confirm(_) => (),
            Press::Open(item, cite, page) => out.push(Out::Open(item, cite, page)),
            Press::Reopen(draft) => {
                if self.person.draft.is_empty()
                    && self.person.field.is_empty()
                    && screen.typing == self.person.field.number()
                    && self.correction.is_none()
                    && self.refused.is_none()
                    && (self.last.as_ref() == Some(&draft)
                        || self.list.as_ref() == Some(&draft)
                        || self.repeats.iter().any(|(_, present)| present == &draft))
                {
                    let items = draft
                        .items
                        .iter()
                        .cloned()
                        .map(|kept| {
                            (
                                0,
                                Item {
                                    occurrence: self.person.draft.next_occurrence(),
                                    kept,
                                    row: None,
                                },
                            )
                        })
                        .collect();
                    self.edit(Edit::Recall(Box::new(Edit::Insert(items)), draft.keep_order), out);
                }
            }
            Press::StartOver => {
                self.edit(Edit::Take(screen.added.clone()), out);
                if screen.typing == self.person.field.number() {
                    self.clear_search(out);
                }
            }
            Press::Formats(query) => out.push(Out::Formats(query)),
            Press::Commands => self.menu = Some(Menu::Commands(String::new(), None)),
            Press::Filter(query) => match &mut self.menu {
                Some(Menu::Commands(filter, marked)) => {
                    *filter = query;
                    *marked = None;
                }
                Some(Menu::Formats(_, _)) => out.push(Out::Formats(query)),
                None => (),
            },
            Press::Mark(id) => {
                if let Some(Menu::Commands(_, marked)) = &mut self.menu {
                    *marked = Some(id.clone());
                }
                if let Some(Menu::Formats(menu, _)) = &mut self.menu {
                    menu.preferred_selection = id.strip_prefix("style-").map(str::to_owned);
                }
            }
            Press::Remember(id) => out.push(Out::Remember(id)),
            Press::Command(id) => self.run_command(id, out),
            Press::Add | Press::Cite(_) => self.take(screen, press, out),
            Press::QuickAdd if screen.typing == self.person.field.number() && screen.offer.is_some() => {
                self.take(screen, Press::Add, out)
            }
            Press::QuickAdd => self.held = Some(Held { press, offer: None }),
            Press::RetrySave => {
                if self.unsaved {
                    self.save(out);
                }
            }
            Press::Cancel => (),
            Press::AddRow(at) => {
                if let Some(pick) = screen.picks.get(at)
                    && screen.spent == self.known.spent
                    && screen.offer.as_ref().map_or_else(
                        || screen.tokens.is_empty() && self.citation().is_empty(),
                        |offer| self.stands(&Press::Add, offer),
                    )
                    && screen.typing == self.person.field.number()
                    && !self.known.searching(&self.person, self.language)
                    && self
                        .known
                        .rows_now(&self.person)
                        .is_some_and(|r| r.picks.contains(pick))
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
                if self.panel.take().is_some() {
                    return;
                }
                if self.sent().is_some() || screen.spent != self.known.spent {
                    self.notice = Some(crate::catalogue::say(self.language, "picker-delivery-too-late", &[]));
                } else if screen.typing == self.person.field.number() {
                    self.clear_search(out);
                }
            }
            Press::OpenDetails(token) => {
                let id = match token {
                    Token::Added(id) => Some(id),
                    Token::Typed(_) => {
                        if !screen
                            .offer
                            .as_ref()
                            .is_some_and(|offer| self.stands(&Press::Add, offer))
                        {
                            return;
                        }
                        let Some(at) = screen.tokens.iter().position(|t| *t == token) else {
                            return;
                        };
                        self.add(out);
                        self.person.draft.items.get(at).map(|i| i.occurrence)
                    }
                };
                self.panel = id;
                self.kind = None;
            }
            Press::ChangeDetails(id, control, kind, details) => {
                use ibis_core::contract::picker::PickerDetailControl::*;
                if self.panel != Some(id) {
                    return;
                }
                let Some(item) = self.person.draft.items.iter().find(|i| i.occurrence == id) else {
                    return;
                };
                let mut changed = item.kept.details.clone();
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
                self.press(screen, Press::Details(Token::Added(id), changed), out);
            }
            Press::CiteRow(item, way) => {
                if screen.spent == self.known.spent
                    && self.sent().is_none()
                    && let Some(at) = screen.picks.iter().position(|pick| pick.row.id == item)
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
                Token::Added(occurrence) => self.edit(Edit::Take(vec![occurrence]), out),
                Token::Typed(work) => self.person.field.remove(&work.item, screen.typing),
            },
            Press::Backspace => {
                if self.person.field.is_empty()
                    && let Some(occurrence) = screen.added.last()
                {
                    self.edit(Edit::Take(vec![*occurrence]), out);
                }
            }
            Press::Reorder(occurrence, steps) => {
                if let Some(order) = self.person.draft.moved(occurrence, steps) {
                    self.edit(Edit::Order { order, keep: true }, out);
                }
            }
            Press::Details(Token::Added(occurrence), details) => {
                if self.person.draft.set_details(occurrence, details) {
                    self.save(out);
                }
            }
            // A page given to a match by hand is a decision to cite it.
            Press::Details(Token::Typed(work), details) => {
                if !screen
                    .offer
                    .as_ref()
                    .is_some_and(|offer| self.stands(&Press::Add, offer))
                {
                    return;
                }
                let at = self
                    .citation()
                    .into_iter()
                    .position(|cite| cite.token == Token::Typed(work.clone()));
                if let Some(at) = at {
                    self.add(out);
                    if let Some(occurrence) = self.person.draft.items.get(at).map(|item| item.occurrence)
                        && self.person.draft.set_details(occurrence, details)
                    {
                        self.save(out);
                    }
                }
            }
            Press::KeepOrder(keep) => {
                let order = self.person.draft.order();
                self.edit(Edit::Order { order, keep }, out);
            }
            Press::Style(style) => {
                if !self.fixed_style {
                    self.edit(Edit::Style(style), out)
                }
            }
            Press::Undo => {
                if let Some(edit) = self.person.undo.pop()
                    && let Some(back) = self.person.draft.apply(edit)
                {
                    self.person.redo.push(back);
                    self.save(out);
                }
            }
            Press::Redo => {
                if let Some(edit) = self.person.redo.pop()
                    && let Some(back) = self.person.draft.apply(edit)
                {
                    self.person.undo.push(back);
                    self.save(out);
                }
            }
            Press::Sort(sort) => self.person.sort = sort,
            Press::ClearSearch => self.clear_search(out),
        }
    }

    fn edit(&mut self, edit: Edit, out: &mut Vec<Out>) {
        if let Some(back) = self.person.draft.apply(edit) {
            self.person.undo.push(back);
            self.person.redo.clear();
            self.save(out);
        }
    }

    /// Everything typed that names a paper goes on the shelf, as one step.
    fn add(&mut self, out: &mut Vec<Out>) {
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
        }
        self.clear_search(out);
    }

    fn clear_search(&mut self, out: &mut Vec<Out>) {
        if self.person.field.is_empty() {
            return;
        }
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

    /// The screen as it is now. A press can name it from here on.
    pub(super) fn view(&mut self) -> Arc<Screen> {
        let screen = Arc::new(self.screen(self.next_screen));
        self.next_screen += 1;
        if self.screens.len() == SCREENS {
            self.screens.pop_front();
        }
        self.screens.push_back(screen.shown.clone());
        screen
    }
}

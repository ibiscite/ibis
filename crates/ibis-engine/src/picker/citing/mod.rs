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
#[cfg(test)]
mod random;
#[cfg(test)]
mod tests;
mod view;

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

pub(super) struct Session {
    pub opening: u64,
    language: Language,
    pub person: Person,
    pub known: Known,
    screens: VecDeque<Shown>,
    next_screen: u64,
    held: Option<Held>,
    delivery: Delivery,
    last_order: u64,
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
    offer: Offer,
}

pub(super) enum Input {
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
        answer: Answer,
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
    AcceptChanged(u64),
    Undo,
    Redo,
    Sort(PickerSort),
    ClearSearch,
}

/// What the caller does.
pub(super) enum Out {
    Start(u64, Question),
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
            person: Person::default(),
            known: Known::new(recent),
            screens: VecDeque::new(),
            next_screen: 1,
            held: None,
            delivery: Delivery::Idle,
            last_order: 0,
        }
    }

    pub fn step(&mut self, input: Input) -> Vec<Out> {
        let mut out = Vec::new();
        match input {
            Input::Typed { text, number } => {
                if number > self.person.field.number() {
                    self.dismiss();
                    self.person.field.retype(&text, number, self.language);
                }
            }
            Input::Press { opening, screen, what } => {
                self.dismiss();
                let screen = self.screens.iter().find(|shown| shown.number == screen).cloned();
                if let Some(screen) = screen.filter(|_| opening == self.opening) {
                    self.press(&screen, what, &mut out);
                }
            }
            Input::Answer { job, answer } => {
                if self.known.take(job, answer) {
                    self.choose_first();
                }
            }
            Input::Library(library) => self.known.library = library,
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
        // The citation is written for settled papers only.
        let settled = !self.known.searching(&self.person, self.language) && !self.blocked();
        let citation = settled.then(|| self.citation_asked(self.citation())).flatten();
        if settled {
            self.known.want_citation(citation, out);
        }
    }

    /// The next thing the person does ends a waiting press and what was said about the last.
    fn dismiss(&mut self) {
        self.held = None;
        if self.failure().is_some() {
            self.delivery = Delivery::Idle;
        }
    }

    fn hold(&mut self, press: Press, offer: Offer) {
        self.held = Some(Held { press, offer });
    }

    /// Whether an answer this press depends on is still on its way.
    fn waits(&self, press: &Press) -> bool {
        self.known.searching(&self.person, self.language) || matches!(press, Press::Cite(_)) && self.writing()
    }

    /// Whether what was offered then is offered now. Putting papers on the shelf sends
    /// nothing, so only a press that does asks what would arrive.
    fn stands(&self, press: &Press, offer: &Offer) -> bool {
        self.offer().is_some_and(|now| match press {
            Press::Cite(_) => now == *offer && now.arrives.is_some(),
            _ => now.works == offer.works,
        })
    }

    /// A held press goes once its rows are there, if they offer what its screen offered.
    fn release(&mut self, out: &mut Vec<Out>) {
        if self.held.as_ref().is_none_or(|held| self.waits(&held.press)) {
            return;
        }
        if let Some(Held { press, offer }) = self.held.take()
            && self.stands(&press, &offer)
        {
            self.cite(&press, out);
            self.ask(out);
        }
    }

    /// One rule for every press that takes a reference: its screen made the offer, and it
    /// still stands. A press on a screen without one only lets the match be seen.
    fn take(&mut self, screen: &Shown, press: Press, out: &mut Vec<Out>) {
        let Some(offer) = &screen.offer else { return };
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

    fn press(&mut self, screen: &Shown, press: Press, out: &mut Vec<Out>) {
        match press {
            Press::Add | Press::Cite(_) => self.take(screen, press, out),
            Press::CiteRow(item, way) => {
                if let Some(at) = screen.picks.iter().position(|pick| pick.row.id == item) {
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
            Press::Style(style) => self.edit(Edit::Style(style), out),
            Press::AcceptChanged(occurrence) => {
                if let Some(Standing::Changed(row)) = self.known.standing_of(occurrence)
                    && self.person.draft.accept(occurrence, &row.clone())
                {
                    self.save(out);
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
            self.edit(Edit::Insert(new.into_iter().map(|item| (at, item)).collect()), out);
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
    pub fn view(&mut self) -> Arc<Screen> {
        let screen = Arc::new(self.screen(self.next_screen));
        self.next_screen += 1;
        if self.screens.len() == SCREENS {
            self.screens.pop_front();
        }
        self.screens.push_back(screen.shown.clone());
        screen
    }
}

//! The screen: what the person did together with what Ibis knows, and what a press on it does.
use super::Session;
use super::delivery::Arrives;
use super::field::{Choice, Pick};
use super::known::{Asked, CitationAsked, Found, Rows, Standing};
use ibis_core::contract::picker::{PickerDetails, PickerPreviewResult, PickerRow, PickerSection, PickerStatus};
use ibis_core::contract::{Fingerprint, ItemRef};
use std::sync::Arc;

pub(in crate::picker) struct Screen {
    pub shown: Shown,
    #[cfg(test)]
    pub text: String,
    pub sections: Vec<PickerSection>,
    #[cfg(test)]
    pub marked: Option<ItemRef>,
    /// The citation as it would be made, the shelf first.
    pub citation: Vec<Cite>,
    /// How it reads. The one before stays until this one is written.
    pub written: Option<PickerPreviewResult>,
    pub writing: bool,
    pub status: Vec<PickerStatus>,
    pub count_label: Option<String>,
    pub empty: Option<String>,
    pub hint: Option<String>,
    /// The rows are for an earlier search.
    pub searching: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub keep_order: bool,
}

/// What a press on a screen needs to know about it.
#[derive(Clone)]
pub(in crate::picker) struct Shown {
    pub number: u64,
    /// The typing it was drawn for.
    pub typing: u64,
    /// The words that found its papers.
    pub words: String,
    pub picks: Arc<Vec<Arc<Pick>>>,
    pub marked: Option<usize>,
    /// The marked paper is only typed, and stands last in the citation.
    pub marked_typed: bool,
    /// An order that may have arrived.
    pub unknown: Option<u64>,
    pub added: Vec<u64>,
    pub offer: Option<Offer>,
    pub spent: u64,
    pub(super) bindings: Vec<super::wire::Binding>,
    pub tokens: Vec<Token>,
    pub rows: Vec<Option<usize>>,
    pub panel: Option<u64>,
    pub filter: Option<String>,
}

/// What a press that cites would take, including the details as shown after
/// combining shelf edits with the pages and signals in the search.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::picker) struct Offer {
    pub excerpt: Option<Arc<super::Excerpt>>,
    pub works: Vec<Work>,
    pub front: super::Front,
    pub style: Option<String>,
    pub keep_order: bool,
    /// None while it isn't written yet, or can't be. It can be put on the shelf even so.
    pub arrives: Option<Arrives>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::picker) struct Work {
    pub item: ItemRef,
    pub cite: Fingerprint,
    kind: u8,
    passage: Option<(String, Vec<String>)>,
    pub proposed: Option<ibis_core::contract::Locator>,
    occurrence: Option<u64>,
    pub details: PickerDetails,
}

impl Work {
    pub fn of(row: &PickerRow) -> Self {
        Self {
            item: row.id.clone(),
            cite: row.cite.clone(),
            kind: row.kind as u8,
            passage: row
                .sentence
                .as_ref()
                .map(|s| (s.place.clone(), s.words.iter().map(|w| w.text.clone()).collect())),
            proposed: None,
            occurrence: None,
            details: PickerDetails::default(),
        }
    }
}

/// A reference of the citation: one on the shelf, or one that is only typed.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::picker) enum Token {
    Added(u64),
    Typed(Arc<Work>),
}

#[derive(Clone)]
pub(in crate::picker) struct Cite {
    pub token: Token,
    pub row: PickerRow,
    pub details: PickerDetails,
    /// Ibis read the page from a highlight, and nobody typed one.
    pub page_proposed: bool,
}

impl Cite {
    /// The words belong to the citation. The page belongs to the work.
    pub(super) fn replacing(&mut self, session: &Session, old: &ItemRef, previous: PickerDetails) {
        if self.details.locator.is_none() || self.page_proposed {
            self.details.locator = previous.locator.filter(|_| session.same_work(old, &self.row));
            self.page_proposed = false;
        }
        if self.details.prefix.is_none() {
            self.details.prefix = previous.prefix;
        }
        self.details.suffix = previous.suffix;
        self.details.form = previous.form;
    }

    pub fn occurrence(&self) -> Option<u64> {
        match self.token {
            Token::Added(occurrence) => Some(occurrence),
            Token::Typed(_) => None,
        }
    }
}

impl Session {
    fn same_work(&self, old: &ItemRef, new: &PickerRow) -> bool {
        if old == &new.id {
            return true;
        }
        let Some(crate::picker::correction::Correction::Field { snapshot, .. }) = &self.correction else {
            return false;
        };
        let Some(original) = snapshot.get(old).and_then(|o| o.object.as_record()) else {
            return false;
        };
        self.known
            .rows_now(&self.person)
            .and_then(|rows| rows.source.as_ref()?.get(&new.id))
            .filter(|o| o.fingerprints.cite == new.cite)
            .and_then(|o| o.object.as_record())
            .is_some_and(|record| crate::service::verification::ConfirmedWork::read(original).described(record))
    }

    /// The paper marked in the list: the chosen one while the list has it. When the person
    /// typed on and it is gone, the first match; when only the library changed, none.
    fn marked(&self, rows: &Rows) -> Option<usize> {
        let field = &self.person.field;
        let part = field.parts().last()?;
        let place = |pick: &Pick| rows.picks.iter().position(|row| row.row.id == pick.row.id);
        match &part.choice {
            // The recent papers of an empty search wait to be pointed at.
            None => rows
                .first()
                .filter(|_| !part.text.trim().is_empty() || self.known.front.pane && field.parts().len() > 1)
                .map(|_| 0),
            Some(choice) => {
                let moved_on = matches!(choice, Choice::Chosen { words, .. } if *words != rows.words);
                place(choice.pick()).or_else(|| rows.first().filter(|_| moved_on).map(|_| 0))
            }
        }
    }

    pub(super) fn shelf_row<'a>(&'a self, item: &'a super::Item) -> Option<&'a PickerRow> {
        match self.known.standing_of(item.occurrence) {
            Some(Standing::Same(row)) => Some(row),
            Some(Standing::Changed(row)) => item.row.as_ref().or(Some(row)),
            _ => item.row.as_ref(),
        }
    }

    /// The citation: the shelf, then what each finished part of the search names, then
    /// the marked paper of the last part.
    pub(in crate::picker) fn citation(&self) -> Vec<Cite> {
        let person = &self.person;
        let mut cites: Vec<Cite> = Vec::new();
        for item in &person.draft.items {
            if let Some(row) = self.shelf_row(item) {
                cites.push(Cite {
                    token: Token::Added(item.occurrence),
                    row: row.clone(),
                    details: item.kept.details.clone(),
                    page_proposed: item.kept.page_proposed,
                });
            }
        }
        let Some(rows) = self.known.rows_now(person) else {
            return cites;
        };
        let parts = person.field.parts();
        let nothing = Found::default();
        for (at, part) in parts.iter().enumerate() {
            let found = rows.part(at).unwrap_or(&nothing);
            if let Some(list) = &found.list {
                for pick in list.iter().filter(|pick| !part.removed.contains(&pick.row.id)) {
                    typed(&mut cites, pick, found, true);
                }
                continue;
            }
            let marked = || Some(&rows.picks[self.marked(rows)?]);
            let pick = if at + 1 == parts.len() {
                // A recent paper offered after a separator joins only on an explicit choice.
                if part.text.trim().is_empty() && part.choice.is_none() && self.excerpt.is_none() {
                    continue;
                }
                marked()
            } else {
                part.choice.as_ref().map(Choice::pick)
            };
            if let Some(pick) = pick.filter(|pick| !part.removed.contains(&pick.row.id)) {
                let own = part.page_for.as_ref().is_none_or(|owner| *owner == pick.row.id);
                typed(&mut cites, pick, found, own);
            }
        }
        // Typing over a single work changes that work. An explicit page wins
        // over the original, but a suggested page never does.
        if let Some(id) = self.single
            && cites.len() > 1
            && cites[0].occurrence() == Some(id)
            && cites[1].occurrence().is_none()
        {
            let original = cites.remove(0);
            cites[0].replacing(self, &original.row.id, original.details);
        }
        if let Some(for_page) = &self.excerpt
            && let Some(label) = for_page.printed.as_deref()
            && let Some(cite) = cites
                .iter_mut()
                .find(|c| c.row.id == for_page.item && c.row.cite == for_page.cite)
        {
            cite.details.locator = crate::picker::page_locator(label);
            cite.page_proposed = false;
        }
        cites
    }

    /// Why nothing can be cited now although something is typed or on the shelf.
    pub(super) fn blocked(&self) -> bool {
        if self.refused.is_some() {
            return true;
        }
        let person = &self.person;
        let shelf = person
            .draft
            .items
            .iter()
            .any(|item| !matches!(self.known.standing_of(item.occurrence), Some(Standing::Same(_))));
        let Some(rows) = self.known.rows_now(person) else {
            return true;
        };
        let parts = person.field.parts();
        shelf
            || rows.entry.is_some()
            || parts.iter().enumerate().any(|(at, part)| {
                let last = at + 1 == parts.len();
                // A finished part that is empty names nothing, and asks for nothing.
                !part.text.trim().is_empty()
                    && rows.part(at).is_none_or(|found| {
                        found.unresolved && (last || part.choice.is_none())
                            || last && found.list.is_none() && self.marked(rows).is_none()
                    })
            })
    }

    /// What a press that cites would take now. None while it isn't settled or there is nothing.
    pub(super) fn offer(&self) -> Option<Offer> {
        let mut offer = self.delivery_offer()?;
        if self.sent().is_some() {
            offer.arrives = None;
        }
        Some(offer)
    }

    pub(super) fn delivery_offer(&self) -> Option<Offer> {
        if self.known.searching(&self.person, self.language) || self.blocked() {
            return None;
        }
        let cites = self.citation();
        let works: Vec<_> = cites
            .iter()
            .map(|cite| {
                let mut work = Work::of(&cite.row);
                work.occurrence = cite.occurrence();
                work.details = cite.details.clone();
                if cite.page_proposed {
                    work.proposed = work.details.locator.take();
                }
                work
            })
            .collect();
        if let Some(quote) = &self.excerpt
            && works
                .iter()
                .filter(|w| w.item == quote.item && w.cite == quote.cite)
                .count()
                != 1
        {
            return None;
        }
        (!works.is_empty()).then(|| Offer {
            excerpt: self.excerpt.clone(),
            works,
            front: self.known.front.clone(),
            keep_order: self.person.draft.keep_order,
            style: self.held_style().map(str::to_owned),
            arrives: self.arrives(cites),
        })
    }

    /// The question for the citation as it stands, once its papers are settled.
    pub(super) fn citation_asked(&self, cites: Vec<Cite>) -> Option<CitationAsked> {
        let draft = &self.person.draft;
        let front = &self.known.front;
        Some(CitationAsked {
            cites: cites.into_iter().map(Asked).collect(),
            format: self.current_style()?.to_owned(),
            form: front.form,
            locale: front.locale.clone(),
            keep_order: draft.keep_order,
            language: self.language,
            library: self.known.library?,
            spent: self.known.spent,
        })
        .filter(|asked| !asked.cites.is_empty())
    }

    /// Nothing goes out while an order is on its way, or may have arrived.
    fn arrives(&self, cites: Vec<Cite>) -> Option<Arrives> {
        let asked = self.citation_asked(cites)?;
        let citation = self.known.citation_for(&asked)?.as_ref().ok()?;
        let shares = crate::outputs::find(&asked.format).is_some_and(|output| output.exports_records);
        let (plan, live) = self.known.front.plan(self.language, citation.editable, shares);
        if self
            .correction
            .as_ref()
            .is_some_and(|change| !change.permits(plan.action, live))
        {
            return None;
        }
        Some(Arrives {
            format: asked.format,
            app: plan.target_label,
            action: plan.action,
            reason: plan.reason,
            live,
            left_out: citation.left_out(live).cloned(),
        })
    }

    /// Whether the citation for the papers there are now is still being written.
    pub(super) fn writing(&self) -> bool {
        let settled = !self.known.searching(&self.person, self.language) && !self.blocked();
        settled
            && self
                .citation_asked(self.citation())
                .is_some_and(|asked| self.known.citation_for(&asked).is_none())
    }

    pub(super) fn screen(&self, number: u64) -> Screen {
        let person = &self.person;
        let shown = self.known.rows_shown().and_then(|rows| rows.as_ref().ok());
        let marked = shown.and_then(|rows| self.marked(rows));
        let picks = shown.map(|rows| rows.picks.clone()).unwrap_or_default();
        let citation = self.citation();
        let marked_typed = marked.is_some_and(|at| {
            let typed = Token::Typed(Arc::new(Work::of(&picks[at].row)));
            citation.last().is_some_and(|cite| cite.token == typed)
        });
        let written = (!citation.is_empty()).then(|| self.known.citation_now()).flatten();
        let refused = self
            .citation_asked(citation.clone())
            .and_then(|asked| self.known.citation_for(&asked)?.as_ref().err());
        let status = self.failure().into_iter().chain(refused);
        let offer = self.offer();
        // Search cannot see a choice already made for a finished part.
        // Once every part is accounted for, don't ask for it again.
        let messages = shown.into_iter().flat_map(|rows| &rows.status).filter(|status| {
            offer.is_none() || status.cause != ibis_core::contract::picker::PickerProblemKind::UnmatchedReference
        });
        Screen {
            #[cfg(test)]
            text: person.field.text().to_owned(),
            sections: shown.map(|rows| rows.sections.clone()).unwrap_or_default(),
            #[cfg(test)]
            marked: marked.map(|at| picks[at].row.id.clone()),
            written: written.map(|written| written.shown.clone()),
            writing: self.writing(),
            status: status.chain(messages).cloned().collect(),
            count_label: shown.and_then(|rows| rows.count_label.clone()),
            empty: shown.and_then(|rows| rows.empty.clone()),
            hint: shown.and_then(|rows| rows.hint.clone()),
            searching: self.known.searching(person, self.language),
            can_undo: !person.undo.is_empty(),
            can_redo: !person.redo.is_empty(),
            keep_order: person.draft.keep_order,
            shown: Shown {
                number,
                typing: person.field.number(),
                words: shown.map(|rows| rows.words.clone()).unwrap_or_default(),
                picks,
                marked,
                marked_typed,
                unknown: self.unknown(),
                added: person.draft.order(),
                offer,
                spent: self.known.spent,
                tokens: citation.iter().map(|cite| cite.token.clone()).collect(),
                bindings: Vec::new(),
                panel: self.panel,
                filter: self.menu.as_ref().map(|menu| menu.filter().to_owned()),
                rows: shown
                    .into_iter()
                    .flat_map(|r| &r.sections)
                    .flat_map(|s| &s.rows)
                    .scan(0usize, |index, row| {
                        Some(super::known::paper(row).then(|| {
                            let place = *index;
                            *index += 1;
                            place
                        }))
                    })
                    .collect(),
            },
            citation,
        }
    }
}

/// Put a typed paper in the citation. One that is there already takes the page typed for
/// it, where it has none of its own and stands there once.
fn typed(cites: &mut Vec<Cite>, pick: &Pick, found: &Found, own: bool) {
    let locator = found.locator.clone().filter(|_| own);
    let prefix = found.prefix.clone().filter(|_| own);
    let mut there = cites.iter_mut().filter(|cite| cite.row.id == pick.row.id);
    if let Some(cite) = there.next() {
        if there.next().is_none() {
            if locator.is_some() && (cite.details.locator.is_none() || cite.page_proposed) {
                cite.details.locator = locator;
                cite.page_proposed = false;
            }
            if cite.details.prefix.is_none() {
                cite.details.prefix = prefix;
            }
        }
        return;
    }
    let page_proposed = locator.is_none() && pick.page.is_some();
    cites.push(Cite {
        token: Token::Typed(Arc::new(Work::of(&pick.row))),
        row: pick.row.clone(),
        details: PickerDetails {
            locator: locator.or_else(|| pick.page.clone()),
            prefix,
            ..PickerDetails::default()
        },
        page_proposed,
    });
}

//! The search field and its parts: `vale 2021, p. 4; okafor` names two papers, and
//! each part keeps its own choice.
use super::known::Rows;
use crate::picker::pieces;
use ibis_core::contract::picker::PickerRow;
use ibis_core::contract::{ItemRef, Language, Locator};
use ibis_core::locator;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Default)]
pub(in crate::picker) struct Field {
    text: String,
    /// The app's number for this typing.
    number: u64,
    /// One for each piece between semicolons, the last being the one typed now.
    parts: Vec<Part>,
}

#[derive(Clone, Default)]
pub(in crate::picker) struct Part {
    pub text: String,
    /// `text` without its page and signal.
    pub words: String,
    pub choice: Option<Choice>,
    /// Papers taken out of the citation that this part still names.
    pub removed: BTreeSet<ItemRef>,
    /// The page typed here was for this paper, which was taken out.
    pub page_for: Option<ItemRef>,
    /// References on the shelf whose details were changed by hand since this was typed:
    /// its page and signal no longer count for them.
    pub edited: BTreeSet<u64>,
}

#[derive(Clone)]
pub(in crate::picker) enum Choice {
    /// The first match, which nobody pointed at.
    Automatic(Arc<Pick>),
    Chosen {
        pick: Arc<Pick>,
        /// The words that listed it.
        words: String,
        /// The screen it was chosen on and its place there, for the next arrow.
        at: Option<(u64, usize)>,
    },
}

impl Choice {
    pub fn pick(&self) -> &Arc<Pick> {
        match self {
            Self::Automatic(pick) | Self::Chosen { pick, .. } => pick,
        }
    }
}

/// A paper of the list, with the page its highlight gives.
#[derive(PartialEq)]
pub(in crate::picker) struct Pick {
    pub row: PickerRow,
    pub passage: Option<ibis_core::search::Passage>,
    pub page: Option<Locator>,
}

fn search_words(text: &str, language: Language) -> String {
    let labels = crate::picker::locator_labels(language);
    crate::picker::details::detail_words(text, &labels).trim().to_owned()
}

impl Field {
    pub fn restart(&mut self) {
        self.number = 0;
        for part in &mut self.parts {
            if let Some(Choice::Chosen { at, .. }) = &mut part.choice {
                *at = None;
            }
        }
    }

    pub fn number(&self) -> u64 {
        self.number
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// What to search for in each part. A page still being typed after a chosen paper's
    /// words is left out: `lantern, p` would list other papers than `lantern, p. 23`.
    pub fn asked(&self) -> String {
        let mut asked = Vec::new();
        for part in &self.parts {
            let head = matches!(part.choice, Some(Choice::Chosen { .. }))
                .then(|| part.text.rsplit_once(','))
                .flatten()
                .and_then(|(head, tail)| locator::settled(tail)?.is_empty().then_some(head));
            asked.push(head.unwrap_or(&part.text));
        }
        asked.join(";")
    }

    /// Match the parts with those before, so that each keeps its choice. Typing other words
    /// in a part ends an automatic one; a paper the person chose stays while its words do.
    pub fn retype(&mut self, text: &str, number: u64, language: Language) {
        self.number = number;
        self.text = text.to_owned();
        let texts = pieces(text);
        let mut before = std::mem::take(&mut self.parts);
        let start = before
            .iter()
            .zip(&texts)
            .take_while(|(part, text)| part.text == **text)
            .count();
        let left = before.len().min(texts.len()) - start;
        let ends = before.iter().rev().zip(texts.iter().rev()).take(left);
        let end = ends.take_while(|(part, text)| part.text == **text).count();
        let after = before.split_off(before.len() - end);
        let mut edited = before.split_off(start);
        self.parts = before;
        for text in &texts[start..texts.len() - end] {
            let words = search_words(text, language);
            let from = edited
                .iter()
                .position(|part| part.words == words)
                .or_else(|| edited.iter().position(|part| part.keeps(text)));
            let old = from.and_then(|from| edited.drain(..=from).next_back());
            let same = old.as_ref().is_some_and(|old| old.words == words && !words.is_empty());
            let old = old.unwrap_or_default();
            self.parts.push(Part {
                text: (*text).to_owned(),
                choice: old.choice.clone().filter(|_| same || old.keeps(text)),
                removed: if same { old.removed } else { BTreeSet::new() },
                page_for: old.page_for.filter(|_| same),
                edited: BTreeSet::new(),
                words,
            });
        }
        self.parts.extend(after);
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.parts.clear();
    }

    /// The person moved to this paper in the last part.
    pub fn choose(&mut self, pick: &Arc<Pick>, words: &str, at: Option<(u64, usize)>) {
        for part in &mut self.parts {
            part.removed.remove(&pick.row.id);
        }
        let choice = Some(Choice::Chosen {
            pick: pick.clone(),
            words: words.to_owned(),
            at,
        });
        if let Some(part) = self.parts.last_mut() {
            part.page_for = None;
            part.choice = choice;
        } else {
            self.parts.push(Part {
                choice,
                ..Part::default()
            });
        }
    }

    /// The place of the paper chosen on this very screen, for arrows pressed before a redraw.
    pub fn chosen_on(&self, screen: u64) -> Option<usize> {
        match self.parts.last()?.choice.as_ref()? {
            Choice::Chosen {
                at: Some((chosen_on, place)),
                ..
            } if *chosen_on == screen => Some(*place),
            _ => None,
        }
    }

    pub fn choose_first(&mut self, rows: &Rows) {
        let last = self.parts.len().saturating_sub(1);
        for (at, part) in self
            .parts
            .iter_mut()
            .enumerate()
            .filter(|(_, part)| part.asks_for_first())
        {
            let first = if at < last {
                rows.part(at).and_then(|found| found.best.clone())
            } else {
                rows.first().cloned()
            };
            part.choice = first.map(Choice::Automatic);
        }
    }

    /// The details of this reference on the shelf are what the person made them.
    pub fn edited(&mut self, occurrence: u64) {
        for part in &mut self.parts {
            part.edited.insert(occurrence);
        }
    }

    /// Take a paper that is only typed out of the citation. The words stay to be edited.
    pub fn remove(&mut self, item: &ItemRef, typing: u64) {
        if typing != self.number {
            return;
        }
        for part in &mut self.parts {
            if part.choice.as_ref().is_some_and(|choice| &choice.pick().row.id == item) {
                part.page_for.get_or_insert_with(|| item.clone());
            }
            part.removed.insert(item.clone());
        }
    }
}

impl Part {
    fn asks_for_first(&self) -> bool {
        self.choice.is_none() && !self.text.trim().is_empty()
    }

    /// Whether the person's own choice goes with this text: it still has the words that listed it.
    fn keeps(&self, text: &str) -> bool {
        matches!(&self.choice, Some(Choice::Chosen { words, .. }) if !words.is_empty() && text.contains(words.as_str()))
    }
}

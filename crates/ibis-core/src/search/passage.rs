//! Locate the words in one indexed PDF page, then find them again in the
//! Reader by the same rules: folded letters, each word from its start.

use std::ops::Range;

use super::{
    MatchField, Query, SearchContent, SnapshotIndex, Term, TextAccess, best_in, in_text, is_cjk_char, is_optional_mark,
    normalize, occurrences, query::ParsedQuery,
};
use crate::{
    contract::{Fingerprint, ItemRef},
    model::reading_text,
};
use unicode_normalization::char::is_combining_mark;

/// One attachment of one reference, the same across openings and library edits.
pub fn pdf_key(item: &ItemRef, attachment: &str) -> Fingerprint {
    Fingerprint::of_bytes(format!("ibis pdf place\0{}\0{}\0{attachment}", item.library.as_str(), item.key).as_bytes())
}

/// The words of a search that only the text of a reference's PDF has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passage {
    /// Stable attachment identity and physical page, independent of printed labels.
    pub source: Option<(Fingerprint, Option<u32>)>,
    /// Every word as typed, also those the title or another field has.
    typed: Vec<String>,
    /// What the page must have. A quoted phrase is one entry of several words.
    wanted: Vec<Vec<String>>,
}

/// How well a page holds the words, best last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PassageFit {
    /// All on the page, but apart.
    Apart,
    /// Next to each other, without the words that another field has.
    Together,
    /// Exactly as typed.
    Typed,
}

/// Where one page has the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassagePlace {
    pub fit: PassageFit,
    /// How many words the place covers. Fewer is closer together.
    pub spread: usize,
    /// The found words, as characters of the page's text, in reading order.
    pub found: Vec<Range<usize>>,
}

impl PassagePlace {
    /// Whether this place answers the search better than `other` does.
    pub fn beats(&self, other: &Self) -> bool {
        self.fit > other.fit || self.fit == other.fit && self.fit == PassageFit::Apart && self.spread < other.spread
    }
}

impl SnapshotIndex {
    /// The words of `search` to look for in the PDF of `item`, when only its
    /// PDF explains why the search found it.
    pub fn passage(
        &self,
        search: &str,
        item: &ItemRef,
        content: &SearchContent,
        stop: &dyn Fn() -> bool,
    ) -> Option<Passage> {
        let parsed = ParsedQuery::parse(search, stop)?;
        let query = Query::compile(&parsed, TextAccess::default(), stop)?;
        let n = self.entry_of(item)?;
        let text = content.document(item)?.words(MatchField::Attachment)?;
        let wanted = self.unexplained(&query, n, true, stop)?;
        if wanted
            .iter()
            .any(|term| term.fields & MatchField::Attachment.bit() == 0)
        {
            return None;
        }
        let mut passage = Passage::new(&parsed, &wanted)?;
        let near = passage
            .excerpts(text, &wanted, stop)
            .filter_map(|(text, source)| source.map(|source| (text, source)));
        let (_, (attachment, page), _) = passage.best(near)?;
        if !attachment.is_empty() {
            passage.source = Some((pdf_key(item, attachment), *page));
        }
        Some(passage)
    }

    /// For each result that was found by what it says rather than by its title, people or dates,
    /// the text around those words and what to look for in it. Nothing where the words are too far
    /// apart to be one thought, or where another field explains them.
    pub fn said<'a>(
        &self,
        parsed: &ParsedQuery<'_>,
        results: impl IntoIterator<Item = (&'a ItemRef, &'a [MatchField])>,
        content: Option<&SearchContent>,
        stop: &dyn Fn() -> bool,
    ) -> Vec<Option<Said>> {
        let query = Query::compile(parsed, TextAccess::default(), stop);
        let said = |(item, matched): (&ItemRef, &[MatchField])| {
            [
                MatchField::Highlight,
                MatchField::Note,
                MatchField::Abstract,
                MatchField::Attachment,
            ]
            .into_iter()
            .filter(|field| matched.contains(field))
            .find_map(|field| self.said_in(field, parsed, query.as_ref()?, item, content, stop))
        };
        results.into_iter().map(said).collect()
    }

    fn said_in(
        &self,
        field: MatchField,
        parsed: &ParsedQuery<'_>,
        query: &Query,
        item: &ItemRef,
        content: Option<&SearchContent>,
        stop: &dyn Fn() -> bool,
    ) -> Option<Said> {
        let n = self.entry_of(item)?;
        let wanted = self.unexplained(query, n, field != MatchField::Abstract, stop)?;
        if wanted.iter().any(|term| term.fields & field.bit() == 0) || !wanted.iter().any(|term| telling(term, parsed))
        {
            return None;
        }
        let passage = Passage::new(parsed, &wanted)?;
        match field {
            MatchField::Abstract => {
                let record = self.snapshot().get(item)?.object.as_record()?;
                let text = reading_text(record.csl.get("abstract")?.as_str()?);
                passage.said(field, [(text.as_str(), None)])
            }
            MatchField::Highlight => {
                let marks = &content?.marks_of(item)?.list;
                let near = marks
                    .iter()
                    .filter(|mark| wanted.iter().all(|term| in_text(term, &mark.text)));
                passage.said(field, near.map(|mark| (mark.read.as_str(), mark.page.as_deref())))
            }
            _ => {
                let text = content?.document(item)?.words(field)?;
                passage.said(
                    field,
                    passage.excerpts(text, &wanted, stop).map(|(text, _)| (text, None)),
                )
            }
        }
    }

    fn entry_of(&self, item: &ItemRef) -> Option<usize> {
        self.entries.binary_search_by(|entry| entry.identity().cmp(item)).ok()
    }

    /// The terms that no field of record `n` has.
    fn unexplained<'q>(
        &self,
        query: &'q Query,
        n: usize,
        abstracts: bool,
        stop: &dyn Fn() -> bool,
    ) -> Option<Vec<&'q Term>> {
        let mut wanted = Vec::new();
        for term in &query.terms {
            if best_in(term, &self.texts, n, abstracts, stop)? == 0 {
                wanted.push(term);
            }
        }
        Some(wanted)
    }
}

/// Whether finding `term` says something about a paper. "the" and "for" are in most of them; a
/// short name written as one, "HIV" or "p53", is not.
fn telling(term: &Term, parsed: &ParsedQuery<'_>) -> bool {
    let name = |text: &str| text.contains(|c: char| c.is_numeric()) || !text.contains(char::is_lowercase);
    term.chars.len() > 3
        || term.chars.iter().copied().any(is_cjk_char)
        || parsed
            .words
            .iter()
            .any(|word| normalize(&word.text) == *term.text && name(&word.text))
}

/// How many places of a long text are read for the words of a search.
const PLACES: usize = 24;

fn starts_word(text: &str, at: usize) -> bool {
    at == 0 || text.as_bytes()[at - 1] == b' '
}

/// Where words of `text` begin with `term`.
fn starts<'a>(term: &'a Term, text: &'a str) -> impl Iterator<Item = usize> + 'a {
    occurrences(&term.finder, text.as_bytes()).filter(|at| starts_word(text, *at))
}

/// Text that has the words of a search, and where in it they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub field: MatchField,
    /// The page of a highlight, as the PDF or the person numbers it.
    pub page: Option<String>,
    pub text: String,
    pub place: PassagePlace,
    /// See [`Passage::mentions`].
    pub mentions: Vec<Range<usize>>,
}

impl Passage {
    fn new(parsed: &ParsedQuery<'_>, wanted: &[&Term]) -> Option<Self> {
        let wanted: Vec<_> = wanted.iter().map(|term| term.text.as_str()).collect();
        let split = |text: &str| text.split(' ').map(String::from).collect::<Vec<_>>();
        let mut typed = Vec::new();
        let mut ordered = Vec::new();
        for term in parsed.words.iter().filter(|term| !term.negated) {
            let text = normalize(&term.text);
            if text.is_empty() {
                continue;
            }
            typed.extend(split(&text));
            let pieces = if term.phrase {
                vec![text.as_str()]
            } else {
                text.split(' ').collect()
            };
            for piece in pieces {
                let piece = wanted.contains(&piece).then(|| split(piece));
                ordered.extend(piece.filter(|piece| !ordered.contains(piece)));
            }
        }
        (!ordered.is_empty()).then_some(Passage {
            source: None,
            typed,
            wanted: ordered,
        })
    }

    fn excerpts<'a>(
        &self,
        text: &'a super::content::Text,
        wanted: &'a [&Term],
        stop: &'a dyn Fn() -> bool,
    ) -> impl Iterator<Item = (&'a str, Option<&'a super::content::PdfSource>)> {
        // The words side by side, else wherever the longest of them is.
        let folded = text.folded();
        let anchor = wanted.iter().copied().max_by_key(|term| term.text.len());
        let together = [self.typed.join(" "), self.wanted.concat().join(" ")]
            .into_iter()
            .filter_map(move |words| {
                let mut found = folded.match_indices(words.as_str()).map(|(at, _)| at);
                found.find(|at| starts_word(folded, *at))
            });
        let mut last = std::ptr::null();
        // Words apart in a long text are in many places; the first few that have them all do.
        together
            .chain(anchor.into_iter().flat_map(move |term| starts(term, folded)))
            .take_while(move |_| !stop())
            .map(move |at| text.around(at))
            .filter(move |(text, _)| std::mem::replace(&mut last, text.as_ptr()) != text.as_ptr())
            .take(PLACES)
    }

    /// The first text that answers the search best.
    fn best<'t, T>(&self, texts: impl IntoIterator<Item = (&'t str, T)>) -> Option<(&'t str, T, PassagePlace)> {
        let mut best: Option<(&str, T, PassagePlace)> = None;
        for (text, page) in texts {
            let Some(place) = self.place(text) else { continue };
            if best.as_ref().is_none_or(|(_, _, best)| place.beats(best)) {
                let typed = place.fit == PassageFit::Typed || self.wanted.len() == 1;
                best = Some((text, page, place));
                if typed {
                    break;
                }
            }
        }
        best
    }

    fn said<'t>(&self, field: MatchField, texts: impl IntoIterator<Item = (&'t str, Option<&'t str>)>) -> Option<Said> {
        let (text, page, place) = self.best(texts)?;
        Some(Said {
            field,
            page: page.map(str::to_owned),
            mentions: self.mentions(text),
            text: text.into(),
            place,
        })
    }
}

/// One word of a page, folded as the search folds it.
struct Word {
    text: String,
    at: Range<usize>,
    /// This word and the next, which a line break divided.
    joined: Option<String>,
}

/// The search for the best page, one page after the other.
#[derive(Debug)]
pub struct PassageSearch<'a> {
    passage: &'a Passage,
    /// How many pages answer the search equally well.
    pages: u32,
    /// Whether every page was read.
    whole: bool,
    best: Option<(u32, PassagePlace)>,
}

impl<'a> PassageSearch<'a> {
    pub fn new(passage: &'a Passage) -> Self {
        Self {
            passage,
            pages: 0,
            whole: true,
            best: None,
        }
    }

    /// Of pages that answer the search equally well the first read is kept.
    pub fn read(&mut self, page: u32, text: &str) {
        let Some(place) = self.passage.place(text) else {
            return;
        };
        let same = self.best.as_ref().is_some_and(|(_, best)| best.fit == place.fit);
        if self.best.as_ref().is_none_or(|(_, best)| place.beats(best)) {
            self.pages = if same { self.pages + 1 } else { 1 };
            self.best = Some((page, place));
        } else if same {
            self.pages += 1;
        }
    }

    /// Some page was not read.
    pub fn miss(&mut self) {
        self.whole = false;
    }

    /// The page to show, how many answer equally well, and whether all were
    /// read. Words that are apart prove nothing while a page that was not read
    /// may have them together.
    pub fn end(self) -> (Option<u32>, u32, bool) {
        match self.best {
            Some((page, place)) if self.whole || place.fit > PassageFit::Apart => (Some(page), self.pages, self.whole),
            _ => (None, 0, self.whole),
        }
    }
}

impl Passage {
    /// A sentence chosen from a PDF stays one phrase even if the abstract
    /// also contains it or the search index has since been replaced.
    pub fn sentence(text: &str) -> Option<Self> {
        let typed: Vec<_> = normalize(text).split_ascii_whitespace().map(String::from).collect();
        (!typed.is_empty()).then(|| Self {
            source: None,
            wanted: vec![typed.clone()],
            typed,
        })
    }

    /// The best place for the words on a page with this text.
    pub fn place(&self, text: &str) -> Option<PassagePlace> {
        let words = words(text);
        let phrase = |phrase: &[String], fit| {
            (phrase.len() > 1)
                .then(|| (0..words.len()).find_map(|from| run(&words, from, phrase)))
                .flatten()
                .map(|run| PassagePlace {
                    fit,
                    spread: run.len(),
                    found: std::iter::once(words[run.start].at.start..words[run.end - 1].at.end).collect(),
                })
        };
        let together: Vec<String> = self.wanted.concat();
        phrase(&self.typed, PassageFit::Typed)
            .or_else(|| phrase(&together, PassageFit::Together))
            .or_else(|| self.apart(&words))
    }

    /// Every word of the page that was typed, also those that another field explains.
    pub fn mentions(&self, text: &str) -> Vec<Range<usize>> {
        let words = words(text);
        (0..words.len())
            .filter_map(|from| {
                self.typed
                    .iter()
                    .filter(|typed| typed.chars().count() > 1)
                    .find_map(|typed| run(&words, from, std::slice::from_ref(typed)))
            })
            .map(|run| words[run.start].at.start..words[run.end - 1].at.end)
            .collect()
    }

    /// The smallest stretch of the page that holds every wanted entry.
    fn apart(&self, words: &[Word]) -> Option<PassagePlace> {
        let mut last: Vec<Option<Range<usize>>> = vec![None; self.wanted.len()];
        let mut best: Option<(usize, Vec<Range<usize>>)> = None;
        for from in 0..words.len() {
            let mut moved = false;
            for (entry, last) in self.wanted.iter().zip(&mut last) {
                if let Some(run) = run(words, from, entry) {
                    *last = Some(run);
                    moved = true;
                }
            }
            if !moved {
                continue;
            }
            let Some(runs) = last.iter().cloned().collect::<Option<Vec<_>>>() else {
                continue;
            };
            let start = runs.iter().map(|run| run.start).min()?;
            let end = runs.iter().map(|run| run.end).max()?;
            if best.as_ref().is_none_or(|(spread, _)| end - start < *spread) {
                best = Some((end - start, runs));
            }
        }
        let (spread, mut runs) = best?;
        runs.sort_by_key(|run| run.start);
        Some(PassagePlace {
            // One word or one quoted phrase is where it is, not near something.
            fit: if self.wanted.len() == 1 {
                PassageFit::Together
            } else {
                PassageFit::Apart
            },
            spread,
            found: runs
                .into_iter()
                .map(|run| words[run.start].at.start..words[run.end - 1].at.end)
                .collect(),
        })
    }
}

/// The words from `from` on that begin with `phrase`, word by word.
fn run(words: &[Word], from: usize, phrase: &[String]) -> Option<Range<usize>> {
    let mut at = from;
    for wanted in phrase {
        let word = words.get(at)?;
        at += if super::needs_whole_word(wanted) {
            if word.text != *wanted || word.joined.is_some() {
                return None;
            }
            1
        } else if word.text.starts_with(wanted.as_str()) {
            1
        } else if word.joined.as_ref()?.starts_with(wanted.as_str()) {
            2
        } else {
            return None;
        };
    }
    Some(from..at)
}

fn words(text: &str) -> Vec<Word> {
    let page = super::PageWords::new(text);
    let mut words: Vec<Word> = vec![];
    let divides = |c: char| !(c.is_alphanumeric() || is_combining_mark(c) || is_optional_mark(c) || c == '\u{0640}');
    let mut start = 0;
    for part in page.text.split_inclusive(divides) {
        let body = part.trim_end_matches(divides);
        let at = start..start + body.len();
        for word in normalize(body).split_whitespace() {
            if let Some((gap, _)) = page.text[..start].char_indices().next_back()
                && page.broken(gap)
                && let Some(last) = words.last_mut()
            {
                last.joined = Some(format!("{}{word}", last.text));
            }
            words.push(Word {
                text: word.into(),
                at: page.source(at.clone()),
                joined: None,
            });
        }
        start += part.len();
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passage(typed: &str, wanted: &[&str]) -> Passage {
        let split = |text: &str| text.split(' ').map(String::from).collect::<Vec<_>>();
        Passage {
            source: None,
            typed: split(typed),
            wanted: wanted.iter().map(|text| split(text)).collect(),
        }
    }

    fn shown(text: &str, place: &PassagePlace) -> Vec<String> {
        let piece = |at: &Range<usize>| text.chars().skip(at.start).take(at.len()).collect();
        place.found.iter().map(piece).collect()
    }

    #[test]
    fn words_are_found_across_lines_hyphens_ligatures_and_accents() {
        let shallow = passage("shallow ridges", &["shallow", "ridges"]);
        for text in [
            "Long. Shallow\nridges form",
            "Long. Shal-\nlow ridges form",
            "Long. Shal\u{2}\r\nlow ridges form",
            "Long. Shal\u{AD}low  “ridges” form",
            "Long. SHÁLLOW — ridges form",
        ] {
            let place = shallow.place(text).unwrap();
            assert_eq!(place.fit, PassageFit::Typed, "{text}");
            let found = shown(text, &place).remove(0);
            assert!(
                found.to_lowercase().starts_with("sh") && found.contains("ridges"),
                "{found}"
            );
        }
        // A real hyphen inside a line joins nothing.
        assert_eq!(shallow.place("shal-low ridges"), None);
        let flow = passage("flow", &["flow"]);
        let text = "The outﬂow and the ﬂow.";
        assert_eq!(shown(text, &flow.place(text).unwrap()), ["ﬂow"]);
    }

    #[test]
    fn the_words_as_typed_beat_words_apart_and_the_closest_words_win() {
        let shallow = passage("shallow ridges", &["shallow", "ridges"]);
        let typed = shallow.place("ridges, then shallow ridges").unwrap();
        let near = shallow.place("shallow a b c d ridges x shallow old ridges").unwrap();
        let far = shallow.place("ridges a b c d e shallow").unwrap();
        assert_eq!((near.fit, near.spread), (PassageFit::Apart, 3));
        assert_eq!(near.found.len(), 2);
        assert!(typed.beats(&near) && near.beats(&far) && !far.beats(&near));
        // Two pages that have the words as typed answer equally well.
        assert!(!typed.beats(&typed.clone()));
        assert_eq!(shallow.place("only shallow water"), None);
        assert_eq!(shallow.place(""), None);
    }

    #[test]
    fn a_single_letter_or_digit_must_be_a_word_on_the_chosen_page() {
        for (query, misleading) in [
            ("lantern 3", "lantern 30"),
            ("a harbour", "another harbour"),
            ("a harbour", "a-\nnother harbour"),
            ("a harbour", "a-\nNother harbour"),
        ] {
            let passage = passage(query, &query.split_whitespace().collect::<Vec<_>>());
            let mut search = PassageSearch::new(&passage);
            search.read(1, misleading);
            search.read(2, query);
            assert_eq!(search.end(), (Some(2), 1, true), "{misleading}");
        }
    }

    #[test]
    fn a_search_cut_short_shows_no_page_with_the_words_apart() {
        let shallow = passage("shallow ridges", &["shallow", "ridges"]);
        let apart = "shallow water under old ridges";
        let look = |pages: &[&str], missed: bool| {
            let mut search = PassageSearch::new(&shallow);
            for (page, text) in (1..).zip(pages) {
                search.read(page, text);
            }
            if missed {
                search.miss();
            }
            search.end()
        };
        // The page that has them together may be one that was not read.
        assert_eq!(look(&["", apart], true), (None, 0, false));
        assert_eq!(look(&["", apart], false), (Some(2), 1, true));
        assert_eq!(look(&["", apart, "shallow ridges"], false), (Some(3), 1, true));
        assert_eq!(look(&[apart, "shallow ridges"], true), (Some(2), 1, false));
        assert_eq!(
            look(&["shallow ridges", apart, "shallow ridges"], false),
            (Some(1), 2, true)
        );
        assert_eq!(look(&["", ""], true), (None, 0, false));
    }

    #[test]
    fn a_word_the_title_has_need_not_be_on_the_page() {
        let vale = passage("vale shallow ridges", &["shallow", "ridges"]);
        assert_eq!(vale.place("shallow ridges").unwrap().fit, PassageFit::Together);
        assert_eq!(vale.place("Vale: shallow ridges").unwrap().fit, PassageFit::Typed);
        let quoted = passage("shallow ridges", &["shallow ridges"]);
        assert_eq!(quoted.place("shallow old ridges"), None);
        assert_eq!(quoted.place("a shallow ridges").unwrap().found.first(), Some(&(2..16)));
    }
}

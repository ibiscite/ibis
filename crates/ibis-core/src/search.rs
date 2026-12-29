//! Ranked search over a prepared library snapshot. Literal metadata, spelling,
//! notes and abstracts, and attachment text are searched in that order.
//! Normalization, query interpretation and ranking are shared by every client.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::Arc,
};

use memchr::memmem::Finder;
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::identifier::{self, Identifier};
use crate::model::{Name, is_cjk_char};

mod content;
mod page;
pub use page::{PageWords, QuoteCandidate};
mod passage;
mod pasted;
pub mod query;
mod readings;
mod snapshot;
pub use content::{ClosestPassage, HighlightPages, PassageQuery, SearchContent, TextAccess};
use content::{Mark, Marks};
pub use passage::{Passage, PassageFit, PassagePlace, PassageSearch, Said, pdf_key};
pub use query::year_letter;
use query::{ParsedQuery, Sort, TextTerm, Years};
use snapshot::Entry;
pub use snapshot::{PastedList, RecordHit, SearchScope, SnapshotIndex};

/// The most text, in UTF-16 units as the systems count it, that can become the search.
pub const SHORT_SELECTION: usize = 120;

/// The words an app's selection searches for: one short line, or nothing.
pub fn selected_words(text: &str) -> Option<&str> {
    let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
    let words = text.trim();
    (!words.is_empty() && text.encode_utf16().count() <= SHORT_SELECTION && !text.contains(breaks)).then_some(words)
}

/// Which part of a record matched a query term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MatchField {
    Citekey,
    Title,
    Author,
    Year,
    Doi,
    Keyword,
    Container,
    Identifier,
    Publisher,
    Collection,
    ItemType,
    Note,
    Abstract,
    Attachment,
    Highlight,
}

type Fields = u16;
const METADATA: usize = MatchField::Note as usize;
const INDEXED: usize = MatchField::Attachment as usize;

impl MatchField {
    const ALL: [Self; INDEXED + 2] = [
        Self::Citekey,
        Self::Title,
        Self::Author,
        Self::Year,
        Self::Doi,
        Self::Keyword,
        Self::Container,
        Self::Identifier,
        Self::Publisher,
        Self::Collection,
        Self::ItemType,
        Self::Note,
        Self::Abstract,
        Self::Attachment,
        Self::Highlight,
    ];

    fn weight(self) -> u32 {
        match self {
            Self::Citekey => 11,
            Self::Title => 12,
            Self::Author => 10,
            Self::Year => 13,
            Self::Doi | Self::Identifier => 9,
            Self::Keyword | Self::Collection | Self::ItemType => 6,
            Self::Container => 5,
            Self::Publisher => 4,
            Self::Note | Self::Highlight => 2,
            Self::Abstract | Self::Attachment => 1,
        }
    }

    const fn bit(self) -> Fields {
        1 << self as u8
    }
}

/// How well a term matched, multiplied by the field's weight.
const WHOLE_WORD: u32 = 4;
const WORD_START: u32 = 3;
/// "Sea" stands inside "research" by chance, so a find there never outranks a
/// word of a keyword, whatever its field.
const INSIDE_WORD: u32 = 1;

/// Fields a plain term may match, and those a typo may match (titles, people
/// and journals): keys, identifiers, years and tags are too exact to guess
/// at, abstracts too long.
const ANY_FIELD: Fields = Fields::MAX;
/// Longer words and queries are pasted, not typed, and get no typo allowance.
const MAX_TYPO_TERM: usize = 32;
const MAX_TYPO_QUERY_TERMS: usize = 8;
const TYPO_FIELDS: Fields = MatchField::Title.bit()
    | MatchField::Author.bit()
    | MatchField::Container.bit()
    | MatchField::Publisher.bit()
    | MatchField::Collection.bit();

/// One search result.
struct Hit<'a> {
    pub reference: &'a Entry,
    pub score: u32,
    /// Fields that matched, strongest first, so the UI can say why.
    pub matched: Vec<MatchField>,
    /// Some term matched only with one typo, so the UI can say "close match".
    pub typo: bool,
    /// Some terms did not match at all: one of the closest matches, given
    /// only when nothing matches every term.
    pub partial: bool,
    clues: Vec<Clue>,
    /// Pages of matching highlights, even when the title matched too.
    pub highlight: Option<HighlightPages>,
    attachments: Vec<Arc<str>>,
}

/// One word or quoted phrase of the search, beside a record that matches only some of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clue {
    /// As it was typed, without the punctuation around it.
    pub text: String,
    /// Whether the record has it anywhere this search may look, also in another form or misspelt.
    pub matched: bool,
    /// A word or a year. An initial, "of" or another number says little about a record.
    pub telling: bool,
}

fn lower(c: char) -> impl Iterator<Item = char> {
    c.to_lowercase().map(|c| if c == 'ς' { 'σ' } else { c })
}
/// Store normalized text in contiguous buffers so a term can scan all
/// metadata in one pass. The larger notes and abstracts are scanned only
/// when higher-ranked fields leave room in the results.
#[derive(Default)]
struct Texts {
    meta: String,
    secondary: String,
    records: Vec<Bounds>,
}

#[derive(Clone, Copy)]
struct Bounds {
    ends: [u32; INDEXED],
    title_end: u32,
    surnames_end: u32,
}

impl Texts {
    fn push(&mut self, mut fields: [String; INDEXED], surnames_len: usize, extras: &[(MatchField, &str)]) {
        let title_len = fields[MatchField::Title as usize].len();
        for &(field, extra) in extras {
            let field = &mut fields[field as usize];
            for extra in [normalize(extra), spelling_aliases(extra)] {
                if !extra.is_empty()
                    && !field.match_indices(&extra).any(|(at, _)| {
                        (at == 0 || field.as_bytes()[at - 1] == b' ')
                            && field
                                .as_bytes()
                                .get(at + extra.len())
                                .is_none_or(|&after| after == b' ')
                    })
                {
                    push_apart(field, &extra);
                }
            }
        }
        self.push_prepared(fields.each_ref().map(String::as_str), title_len, surnames_len);
    }

    fn copy_record(&mut self, previous: &Self, n: usize) {
        self.push_prepared(
            std::array::from_fn(|field| previous.field(n, field)),
            previous.title_proper(n).len(),
            previous.records[n].surnames_end as usize - previous.span(n, MatchField::Author as usize).0,
        );
    }

    fn push_prepared(&mut self, fields: [&str; INDEXED], title_len: usize, surnames_len: usize) {
        let mut ends = [0; INDEXED];
        for (field, text) in fields.into_iter().enumerate() {
            let buffer = if field < METADATA {
                &mut self.meta
            } else {
                &mut self.secondary
            };
            // The separating space makes both word edges checkable in the scan.
            if u32::try_from(buffer.len() + text.len() + 1).is_ok() {
                buffer.push(' ');
                buffer.push_str(text);
            }
            ends[field] = buffer.len() as u32;
        }
        let end_of = |field: MatchField, len: usize| {
            let i = field as usize;
            (ends[i - 1] as usize + 1 + len).min(ends[i] as usize) as u32
        };
        self.records.push(Bounds {
            ends,
            title_end: end_of(MatchField::Title, title_len),
            surnames_end: end_of(MatchField::Author, surnames_len),
        });
    }

    fn shrink(mut self) -> Self {
        self.meta.shrink_to_fit();
        self.secondary.shrink_to_fit();
        self.records.shrink_to_fit();
        self
    }

    fn end(&self, n: usize, secondary: bool) -> usize {
        self.records[n].ends[if secondary { INDEXED - 1 } else { METADATA - 1 }] as usize
    }

    fn start(&self, n: usize, secondary: bool) -> usize {
        n.checked_sub(1).map_or(0, |n| self.end(n, secondary))
    }

    fn span(&self, n: usize, field: usize) -> (usize, usize) {
        let end = self.records[n].ends[field] as usize;
        let before = if field == 0 || field == METADATA {
            self.start(n, field == METADATA)
        } else {
            self.records[n].ends[field - 1] as usize
        };
        ((before + 1).min(end), end)
    }

    fn field(&self, n: usize, field: usize) -> &str {
        let (start, end) = self.span(n, field);
        let buffer = if field < METADATA { &self.meta } else { &self.secondary };
        &buffer[start..end]
    }

    fn title_proper(&self, n: usize) -> &str {
        let (start, _) = self.span(n, MatchField::Title as usize);
        &self.meta[start..self.records[n].title_end as usize]
    }
}

/// Add `words` to `text` two spaces apart, so no phrase spans the two.
fn push_apart(text: &mut String, words: &str) {
    if !words.is_empty() {
        text.push_str("  ");
        text.push_str(words);
    }
}

/// Every name, normalised, followed by its given-name initials when there
/// are several ("jrr" for J. R. R. or John Ronald Reuel), so `jrr tolkien`
/// finds it as well as `j tolkien`.
fn name_text<'a>(names: impl Iterator<Item = &'a Name>) -> String {
    let mut text = String::new();
    // Other spellings go after every name, apart, so no phrase spans names.
    let mut aliases = String::new();
    for name in names {
        let raw = name.display();
        let display = normalize(&raw);
        push_apart(&mut text, &display);
        push_apart(&mut aliases, &spelling_aliases(&raw));
        if let Some(reading) = readings::alias(name) {
            push_apart(&mut aliases, &reading);
        }
        // "山田 太郎" is also written without the space.
        if display.contains(' ') && display.chars().any(is_cjk_char) {
            push_apart(&mut text, &display.replace(' ', ""));
        }
        let given = normalize(name.given.as_deref().unwrap_or(""));
        let initials: String = given.split(' ').filter_map(|word| word.chars().next()).collect();
        if !initials.is_empty() && !initials.chars().any(is_cjk_char) {
            if initials.len() > 1 {
                push_apart(&mut text, &initials);
            }
            if let Some(surname) = name
                .family
                .as_deref()
                .and_then(|family| normalize(family).chars().next())
            {
                let mut full_initials = initials;
                full_initials.push(surname);
                push_apart(&mut text, &full_initials);
            }
        }
    }
    text.push_str(&aliases);
    text
}

/// The words of `text` that are also spelt another way, spelt that way and
/// normalised, two spaces apart: German and Nordic letters as written
/// without them (Müller as mueller, Ångström as aangstroem) and Greek letters
/// used as symbols by their names (β-amyloid as beta amyloid, NF-κB as nf
/// kappab, "α and β" as alpha and beta). Accents are already folded by
/// [`normalize`], so "muller" finds Müller without this. Greek words are left
/// Greek, and μ before another letter is a unit (μm), not mu. Empty for most
/// text.
fn spelling_aliases(text: &str) -> String {
    if text.is_ascii() {
        return String::new();
    }
    let greek = |c: char| matches!(c, '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}' | 'µ');
    let chars: Vec<char> = text.nfc().collect();
    let words: Vec<&[char]> = chars
        .split(|c| c.is_whitespace())
        .filter(|word| !word.is_empty())
        .collect();
    // Letters and digits between punctuation, so α/β is two symbols.
    let pieces = |word: &'_ [char]| -> Vec<(usize, usize)> {
        let mut start = 0;
        word.split(|c| !c.is_alphanumeric())
            .map(|piece| {
                let span = (start, start + piece.len());
                start = span.1 + 1;
                span
            })
            .collect()
    };
    let greek_count = |piece: &[char]| piece.iter().filter(|&&c| greek(c)).count();
    let only_greek = |piece: &[char]| piece.iter().all(|&c| greek(c));
    // A piece of two or more Greek letters and nothing else makes the text
    // Greek, so its one-letter words are Greek words too (Η γη), not symbols.
    let greek_text = words.iter().any(|word| {
        pieces(word)
            .into_iter()
            .any(|(start, end)| only_greek(&word[start..end]) && greek_count(&word[start..end]) > 1)
    });
    let greek_word = |c: char| matches!(c.to_lowercase().next(), Some('ο' | 'η' | 'ω'));
    let mut aliases = String::new();
    for word in words {
        // A lone Greek letter is a symbol, except the one-letter Greek words
        // (ο, η, ω) in Greek text; so is any in a piece with other letters.
        let mut symbols = vec![false; word.len()];
        for (start, end) in pieces(word) {
            let piece = &word[start..end];
            symbols[start..end]
                .fill(!only_greek(piece) || greek_count(piece) == 1 && !(greek_text && greek_word(piece[0])));
        }
        let mut alias = String::new();
        let mut changed = false;
        for (i, &c) in word.iter().enumerate() {
            let next = word.get(i + 1).copied();
            let beside_greek = i > 0 && greek(word[i - 1]) || next.is_some_and(greek);
            let unit = matches!(c, 'μ' | 'µ') && next.is_some_and(char::is_alphabetic);
            let symbol = symbols[i] && !beside_greek && !unit;
            let spelt = match c.to_lowercase().next().unwrap_or(c) {
                'ä' => "ae",
                'ö' | 'ø' => "oe",
                'ü' => "ue",
                'å' => "aa",
                c if !symbol => {
                    alias.push(c);
                    continue;
                }
                'α' => "alpha",
                'β' => "beta",
                'γ' => "gamma",
                'δ' => "delta",
                'ε' | 'ϵ' => "epsilon",
                'ζ' => "zeta",
                'η' => "eta",
                'θ' | 'ϑ' => "theta",
                'ι' => "iota",
                'κ' => "kappa",
                'λ' => "lambda",
                'μ' | 'µ' => "mu",
                'ν' => "nu",
                'ξ' => "xi",
                'ο' => "omicron",
                'π' => "pi",
                'ρ' => "rho",
                'σ' | 'ς' => "sigma",
                'τ' => "tau",
                'υ' => "upsilon",
                'φ' | 'ϕ' => "phi",
                'χ' => "chi",
                'ψ' => "psi",
                'ω' => "omega",
                c => {
                    alias.push(c);
                    continue;
                }
            };
            alias.push_str(spelt);
            changed = true;
        }
        if changed {
            push_apart(&mut aliases, &normalize(&alias));
        }
    }
    aliases.trim_start().to_owned()
}

/// When the whole query is a DOI, ISBN, PubMed ID or arXiv ID that some
/// records in scope carry, those records, newest first. `Some(None)` falls
/// back to ordinary search; `None` means cancellation.
type Ranked<'a> = (Vec<Hit<'a>>, usize);

fn by_identifier<'r, 'i>(
    docs: impl Iterator<Item = (&'r Entry, &'i [Identifier])>,
    query: &str,
    limit: usize,
    allowed: &impl Fn(&Entry) -> bool,
    stop: &dyn Fn() -> bool,
) -> Option<Option<Ranked<'r>>> {
    if stop() {
        return None;
    }
    let digits = query.trim();
    let Some(wanted) = identifier::parse_query(query).or_else(|| {
        (digits.len() >= 5 && digits.bytes().all(|digit| digit.is_ascii_digit()))
            .then(|| identifier::parse_lookup(digits))
            .flatten()
    }) else {
        return Some(None);
    };
    let field = if wanted.kind == "doi" {
        MatchField::Doi
    } else {
        MatchField::Identifier
    };
    let mut hits = Vec::new();
    for (n, (reference, ids)) in docs.enumerate() {
        if n % STOP_CHECK_INTERVAL == 0 && stop() {
            return None;
        }
        if allowed(reference) && ids.contains(&wanted) {
            hits.push(Hit {
                reference,
                score: 3000,
                matched: vec![field],
                typo: false,
                partial: false,
                clues: vec![],
                highlight: None,
                attachments: vec![],
            });
        }
    }
    if hits.is_empty() {
        return Some(None);
    }
    hits.sort_by(|a, b| {
        b.reference
            .year()
            .cmp(&a.reference.year())
            .then_with(|| a.reference.identity().cmp(b.reference.identity()))
    });
    let total = hits.len();
    hits.truncate(limit);
    Some(Some((hits, total)))
}

const STOP_CHECK_INTERVAL: usize = 4096;
const TERM_CHECK_INTERVAL: usize = 64;

/// When one typo is forgiven for a term.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Typo {
    Never,
    /// The term must be one edit away from a whole word.
    Word,
    /// The last term, still being typed: one edit away from a word's start.
    WordStart,
}

struct Term {
    text: String,
    chars: Vec<char>,
    finder: Finder<'static>,
    /// How often the term was typed; each occurrence counts.
    count: u32,
    /// [`MatchField::bit`]s of the fields the term may match.
    fields: Fields,
    /// Short Latin-script terms match only at the start of a word, so `j`
    /// in `j smith` is an initial, not any word containing a j.
    starts_only: bool,
    /// A `#tag` names a whole tag word once it is typed out.
    whole_only: bool,
    typo: Typo,
    /// How it sounds, with every ph an f, where a typo is forgiven.
    sound: Option<String>,
    /// A kana or Hangul reading, matched in author names in both directions.
    reading: Option<Box<Term>>,
    /// The numbers it was typed in, such as `3 4` for `3.4`. In the words of a
    /// PDF they count only whole, not as a 3 and a 4 apart.
    numbers: Vec<String>,
}

impl Term {
    fn new(text: String, fields: Fields, tag: bool, whole_only: bool, typo: Typo) -> Term {
        let chars: Vec<char> = text.chars().collect();
        let names = fields & MatchField::Author.bit();
        let reading = (names != 0)
            .then(|| readings::reading(text.chars()))
            .flatten()
            .map(|reading| Box::new(Term::new(reading, names, false, false, Typo::Never)));
        Term {
            sound: (typo != Typo::Never && (text.contains('f') || text.contains("ph")))
                .then(|| text.replace("ph", "f")),
            finder: Finder::new(text.as_bytes()).into_owned(),
            // Tags are matched from their start, like short words.
            starts_only: tag || chars.len() < 3 && !chars.iter().copied().any(is_cjk_char),
            whole_only,
            chars,
            text,
            count: 1,
            fields,
            typo,
            reading,
            numbers: Vec::new(),
        }
    }
}

struct Query {
    terms: Vec<Term>,
    excluded: Vec<Term>,
    years: Vec<(Years, bool)>,
    plain: String,
    phrase: Option<Finder<'static>>,
    names: bool,
}

impl Query {
    fn compile(parsed: &ParsedQuery<'_>, access: TextAccess<'_>, stop: &dyn Fn() -> bool) -> Option<Self> {
        let notes = if access.notes() {
            ANY_FIELD
        } else {
            ANY_FIELD & !MatchField::Note.bit() & !MatchField::Highlight.bit()
        };
        let mut words = Vec::new();
        let mut excluded = Vec::new();
        let mut numbers = Vec::new();
        for (
            n,
            TextTerm {
                text,
                field,
                phrase: quoted,
                typing,
                negated,
            },
        ) in parsed.words.iter().enumerate()
        {
            if n % TERM_CHECK_INTERVAL == 0 && stop() {
                return None;
            }
            let fields = field.map_or(ANY_FIELD, MatchField::bit);
            numbers.extend(numbers_in(text));
            let text = normalize(text);
            let mut push = |word: &str, typing| {
                if word.is_empty() {
                    return;
                }
                if *negated {
                    let tag = *field == Some(MatchField::Keyword);
                    excluded.push(Term::new(word.to_owned(), fields & notes, tag, tag, Typo::Never));
                } else {
                    words.push((word.to_owned(), fields, *quoted, typing));
                }
            };
            if *quoted || *field == Some(MatchField::Keyword) {
                push(&text, *typing);
            } else {
                let last = text.split(' ').count() - 1;
                for (n, word) in text.split(' ').enumerate() {
                    push(word, *typing && n == last);
                }
            }
        }
        // "et al." and "and" between names say nothing about a record.
        let kept: Vec<_> = words
            .iter()
            .enumerate()
            .filter(|(n, (word, fields, quoted, _))| {
                let next = words.get(n + 1).map(|(word, ..)| word.as_str());
                let previous = n.checked_sub(1).map(|n| words[n].0.as_str());
                let plain = |n: usize| {
                    words
                        .get(n)
                        .is_some_and(|(_, fields, quoted, _)| *fields == ANY_FIELD && !quoted)
                };
                let between = *n > 0 && plain(n - 1) && plain(n + 1);
                *fields != ANY_FIELD
                    || *quoted
                    || !(word == "and" && between
                        || word == "et" && next == Some("al")
                        || word == "al" && previous == Some("et"))
            })
            .map(|(_, word)| word.clone())
            .collect();
        let names = kept.len() < words.len();
        if !kept.is_empty() || parsed.fielded {
            words = kept;
        }
        let phrase = (2..=MAX_TYPO_QUERY_TERMS)
            .contains(&words.len())
            .then(|| {
                words
                    .iter()
                    .map(|(word, ..)| word.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .map(|words| Finder::new(words.as_bytes()).into_owned());
        let mut terms: Vec<Term> = Vec::new();
        let mut seen = BTreeMap::new();
        for (n, (text, fields, quoted, typing)) in words.into_iter().enumerate() {
            if n % TERM_CHECK_INTERVAL == 0 && stop() {
                return None;
            }
            let chars: Vec<char> = text.chars().collect();
            let tag = fields == MatchField::Keyword.bit();
            let typo = if tag
                || quoted
                || !(5..=MAX_TYPO_TERM).contains(&chars.len())
                || !chars.iter().all(|c| c.is_alphabetic() && (*c as u32) < 0x0530)
            {
                Typo::Never
            } else if typing {
                Typo::WordStart
            } else {
                Typo::Word
            };
            let whole_only = tag && !typing;
            match seen.entry((text.clone(), fields, typo as u8, whole_only)) {
                std::collections::btree_map::Entry::Occupied(same) => {
                    let same: &mut Term = &mut terms[*same.get()];
                    same.count = same.count.wrapping_add(1);
                    continue;
                }
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert(terms.len());
                }
            }
            terms.push(Term::new(text, fields & notes, tag, whole_only, typo));
        }
        for term in &mut terms {
            let part = |number: &&String| number.split(' ').any(|part| part == term.text);
            term.numbers = numbers.iter().filter(part).cloned().collect();
        }
        // Longer terms are rarer, so records fail sooner on them.
        terms.sort_by_key(|term| std::cmp::Reverse(term.text.len()));
        Some(Query {
            terms,
            excluded,
            years: parsed.years.clone(),
            plain: if parsed.fielded {
                String::new()
            } else {
                normalize(parsed.raw)
            },
            phrase,
            names,
        })
    }

    fn has_positive_year(&self) -> bool {
        self.years.iter().any(|(_, negated)| !negated)
    }
}

struct Candidate<'r> {
    /// 3 for an exact citation key, 2 for a query equal to the key field,
    /// 1 for an exact title, otherwise 0.
    exact: u8,
    pass: Pass,
    /// How many query terms matched; all of them except in [`Pass::Closest`],
    /// which counts only words and years.
    terms: usize,
    /// In [`Pass::Closest`], a bit for each of the query's terms the record has.
    held: u32,
    score: u32,
    matched: Fields,
    personal: u32,
    /// How many terms are the first author's name, or a word of the title
    /// itself, in singular or plural.
    near: usize,
    number: usize,
    reference: &'r Entry,
    highlight: Option<HighlightPages>,
    attachments: Vec<Arc<str>>,
}

/// The passes that look for matches, cheapest and most certain first. A later
/// pass runs only when the earlier ones found fewer than `limit` records, and
/// what it adds ranks below everything they found, so a smaller limit always
/// gives the start of a larger one (as Typesense tries typos only when needed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Pass {
    /// Every term as typed, in keys, titles, names, years, identifiers, tags
    /// and journals; also every exact citation key.
    Exact,
    /// The same fields, with a word in its plural or singular: no misspelling.
    Plural,
    /// The same fields, with one typo in one term.
    Typo,
    /// The same fields, with one typo in each of two or more terms.
    Typos,
    /// Abstracts too, every term as typed.
    Abstract,
    /// One highlight and the fields before, every term as typed.
    Highlight,
    Attachment,
    /// Only when nothing else matched: records matching at least half the
    /// words (terms that are not numbers) as typed, most words first, as
    /// Meilisearch drops query words when nothing matches them all.
    Closest,
}

/// A record's match so far: its number, score and matched field bits.
type Partial = (usize, u32, Fields);
type ContentMatch = (Partial, Vec<Arc<str>>);

/// Scores for one term across the snapshot, independent of scope and ranking.
struct TermMatches {
    text: String,
    fields: Fields,
    starts_only: bool,
    whole_only: bool,
    scores: Vec<u16>,
    count: usize,
}

impl TermMatches {
    fn same_fields(&self, term: &Term) -> bool {
        self.fields == term.fields && self.starts_only == term.starts_only && self.whole_only == term.whole_only
    }

    fn read(texts: &Texts, term: &Term, previous: &[Arc<Self>], stop: &dyn Fn() -> bool) -> Option<Arc<Self>> {
        let compatible = |hit: &&Arc<Self>| hit.same_fields(term);
        if let Some(exact) = previous.iter().filter(compatible).find(|hit| hit.text == term.text) {
            return Some(exact.clone());
        }
        // A literal extension can only occur in records that matched the
        // shorter term. Script readings may change the beginning of a word.
        let shorter = (!term.whole_only && term.text.is_ascii() && term.reading.is_none())
            .then(|| {
                previous
                    .iter()
                    .filter(compatible)
                    .filter(|hit| term.text.starts_with(&hit.text) && hit.count * 8 <= texts.records.len())
                    .max_by_key(|hit| hit.text.len())
            })
            .flatten();
        let mut scores = Vec::new();
        if let Some(shorter) = shorter {
            scores.resize(texts.records.len(), 0);
            for (n, &was) in shorter.scores.iter().enumerate() {
                if n % STOP_CHECK_INTERVAL == 0 && stop() {
                    return None;
                }
                if was != 0 {
                    scores[n] = best_in(term, texts, n, false, stop)?;
                }
            }
        } else {
            scan(term, texts, false, &mut scores, stop)?;
        }
        let count = scores.iter().filter(|&&best| best != 0).count();
        Some(Arc::new(Self {
            text: term.text.clone(),
            fields: term.fields,
            starts_only: term.starts_only,
            whole_only: term.whole_only,
            count,
            scores,
        }))
    }

    fn rarity(&self, records: usize) -> u32 {
        // A damped inverse document frequency. Every record counts once,
        // even when its title or abstract repeats the same word.
        16 + (6.0 * ((records as f64 + 1.0) / (self.count as f64 + 1.0)).ln()).min(32.0) as u32
    }
}

#[derive(Default)]
struct ScanCache {
    /// Only short typed queries share scans between keystrokes.
    previous: Vec<Arc<TermMatches>>,
    meta: Vec<Arc<TermMatches>>,
    scratch: Vec<u16>,
}
impl ScanCache {
    fn prepare(&mut self, query: &Query, texts: &Texts, stop: &dyn Fn() -> bool) -> Option<()> {
        if query.terms.len() <= MAX_TYPO_QUERY_TERMS {
            for term in &query.terms {
                self.meta.push(TermMatches::read(texts, term, &self.previous, stop)?);
            }
        }
        Some(())
    }

    fn count(&self, term: usize) -> usize {
        self.meta.get(term).map_or(usize::MAX, |matches| matches.count)
    }

    fn rarity(&self, term: usize, records: usize) -> u32 {
        self.meta.get(term).map_or(16, |matches| matches.rarity(records))
    }

    fn scores<'a>(
        &'a mut self,
        query: &Query,
        term: usize,
        texts: &Texts,
        secondary: bool,
        stop: &dyn Fn() -> bool,
    ) -> Option<&'a [u16]> {
        if stop() {
            return None;
        }
        if !secondary && let Some(matches) = self.meta.get(term) {
            return Some(&matches.scores);
        }
        scan(&query.terms[term], texts, secondary, &mut self.scratch, stop)?;
        Some(&self.scratch)
    }
}

/// Extra evidence changes the ordering of equally strong text matches. It
/// never makes a query safe for automatic delivery by itself.
pub type Affinities = BTreeMap<crate::contract::ItemRef, u32>;

#[derive(Clone, Copy, Default)]
pub struct SearchOptions<'a> {
    pub affinities: Option<&'a Affinities>,
    pub content: Option<&'a SearchContent>,
    pub access: TextAccess<'a>,
    /// An attachment can also decide the result by suppressing a candidate.
    pub excluded: Option<&'a std::cell::RefCell<BTreeSet<crate::contract::ItemRef>>>,
}

struct Ranking<'a> {
    exact_keys: &'a [usize],
    options: SearchOptions<'a>,
    scans: &'a std::sync::Mutex<Vec<Arc<TermMatches>>>,
}

/// Rank `docs`, whose text is `texts`, with the passes of [`Pass`].
#[allow(clippy::too_many_arguments)]
fn rank<'r>(
    docs: &'r [Entry],
    texts: &Texts,
    parsed: &ParsedQuery<'_>,
    limit: usize,
    scope: SearchScope<'_>,
    ranking: Ranking<'_>,
    allowed: &impl Fn(&Entry) -> bool,
    stop: &dyn Fn() -> bool,
) -> Option<Ranked<'r>> {
    let raw = parsed.raw;
    let query = Query::compile(parsed, ranking.options.access, stop)?;
    if limit == 0 {
        return Some((Vec::new(), 0));
    }
    let mut found = vec![false; docs.len()];
    for term in &query.excluded {
        let mut scores = Vec::new();
        scan(term, texts, true, &mut scores, stop)?;
        for (excluded, score) in found.iter_mut().zip(scores) {
            *excluded |= score != 0;
        }
    }
    let mut candidates: Vec<Candidate<'r>> = Vec::new();
    let mut packed = ScanCache {
        previous: ranking
            .scans
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone(),
        ..ScanCache::default()
    };
    packed.prepare(&query, texts, stop)?;
    let build_candidate = |n: usize, pass, score: u32, matched| {
        let reference = &docs[n];
        let plain = !query.plain.is_empty();
        let exact = if pass == Pass::Exact && ranking.exact_keys.binary_search(&n).is_ok() {
            3
        } else if plain && texts.field(n, MatchField::Citekey as usize) == query.plain {
            2
        } else {
            u8::from(plain && texts.title_proper(n) == query.plain)
        };
        let bonus = if pass == Pass::Exact && exact == 0 {
            proximity(&query, texts, n, matched)
        } else {
            0
        };
        let personal = ranking
            .options
            .affinities
            .and_then(|signals| signals.get(reference.identity()))
            .copied()
            .unwrap_or(0);
        let near = if pass <= Pass::Plural {
            let author = reference.sort_text(Sort::Author).unwrap_or_default();
            let title = texts.title_proper(n);
            let named = |term: &Term| author.split(' ').any(|word| word.starts_with(&term.text));
            let titled = |term: &Term| {
                title
                    .split(' ')
                    .any(|word| word == term.text || plural(word, &term.text))
            };
            let near = |term: &&Term| named(term) || titled(term);
            query.terms.iter().filter(near).count()
        } else {
            0
        };
        Candidate {
            exact,
            pass,
            terms: query.terms.len(),
            held: 0,
            score: score
                .saturating_add([0, 10_000, 20_000, 30_000][usize::from(exact)])
                .saturating_add(bonus),
            personal,
            near,
            number: n,
            highlight: None,
            attachments: vec![],
            matched: matched | if exact == 3 { MatchField::Citekey.bit() } else { 0 },
            reference,
        }
    };
    let all: Vec<usize> = (0..query.terms.len()).collect();
    // A query of only unfinished or invalid hints searches nothing but keys.
    let sorted = parsed.sort != Sort::Relevance;
    let searches = !query.terms.is_empty()
        || !query.years.is_empty()
        || !query.excluded.is_empty()
        || !parsed.filters.is_empty()
        || sorted
        || (scope.items.is_some() && raw.trim().is_empty());

    let exact = if searches {
        matching(&query, docs, texts, &all, false, allowed, &found, &mut packed, stop)?
    } else {
        Vec::new()
    };
    for (n, score, matched) in exact {
        found[n] = true;
        candidates.push(build_candidate(n, Pass::Exact, score, matched));
    }
    // Without a filter, an exact key wins even when a hint would misread it.
    for &n in ranking.exact_keys {
        if !found[n] && allowed(&docs[n]) {
            found[n] = true;
            candidates.push(build_candidate(n, Pass::Exact, 0, MatchField::Citekey.bit()));
        }
    }

    // One typo in one term, tried only in records that match every other term.
    // Every term is tried once this pass starts, so its results rank alike
    // whatever the limit.
    // Long pasted queries are not typed by hand and get no typo allowance,
    // which also bounds this pass to a few scans.
    let mut word = Vec::new();
    // Repeated words count each time, so a long pasted text of a few words
    // repeated is still long.
    let typed_words = query
        .terms
        .iter()
        .fold(0_usize, |sum, term| sum.saturating_add(term.count as usize));
    let short_query = typed_words <= MAX_TYPO_QUERY_TERMS;
    let typos = (sorted || candidates.len() < limit) && short_query;
    for (t, term) in query.terms.iter().enumerate() {
        if !typos || term.typo == Typo::Never {
            continue;
        }
        let others: Vec<usize> = all.iter().copied().filter(|&other| other != t).collect();
        let near = matching(&query, docs, texts, &others, false, allowed, &found, &mut packed, stop)?;
        for (i, (n, score, matched)) in near.into_iter().enumerate() {
            if i % STOP_CHECK_INTERVAL == 0 && stop() {
                return None;
            }
            if let Some((bit, weight, edits)) = best_typo(term, texts, n, &mut word, stop)? {
                found[n] = true;
                let score = weighted_score(score, weight * packed.rarity(t, docs.len()) / 16, term.count);
                let pass = if edits == 0 { Pass::Plural } else { Pass::Typo };
                candidates.push(build_candidate(n, pass, score, matched | 1 << bit));
            }
        }
    }
    // Each word may carry its own typo: what is left must match every term,
    // as typed or with one typo, so it has two or more. Terms that are never
    // guessed narrow the records first; each guessed term narrows them further.
    let guessed: Vec<usize> = all
        .iter()
        .copied()
        .filter(|&t| query.terms[t].typo != Typo::Never)
        .collect();
    if typos && guessed.len() > 1 {
        let exact: Vec<usize> = all.iter().copied().filter(|t| !guessed.contains(t)).collect();
        let mut records = matching(&query, docs, texts, &exact, false, allowed, &found, &mut packed, stop)?;
        let mut misspelled = BTreeSet::new();
        for &t in &guessed {
            let term = &query.terms[t];
            let rarity = packed.rarity(t, docs.len());
            let scores = packed.scores(&query, t, texts, false, stop)?;
            let mut kept = 0;
            for i in 0..records.len() {
                if i % STOP_CHECK_INTERVAL == 0 && stop() {
                    return None;
                }
                let (n, score, matched) = records[i];
                let (weight, bit) = if scores[n] != 0 {
                    unpack(scores[n])
                } else if let Some((bit, weight, edits)) = best_typo(term, texts, n, &mut word, stop)? {
                    if edits > 0 {
                        misspelled.insert(n);
                    }
                    (weight, bit)
                } else {
                    continue;
                };
                records[kept] = (
                    n,
                    weighted_score(score, weight * rarity / 16, term.count),
                    matched | 1 << bit,
                );
                kept += 1;
            }
            records.truncate(kept);
        }
        for (n, score, matched) in records {
            found[n] = true;
            let pass = if misspelled.contains(&n) {
                Pass::Typos
            } else {
                Pass::Plural
            };
            candidates.push(build_candidate(n, pass, score, matched));
        }
    }

    // A later tier cannot outrank an earlier one. Finish the whole tier
    // where the limit falls so small pages retain the same order.
    if (sorted || candidates.len() < limit) && !query.terms.is_empty() {
        let secondary = if texts.secondary.bytes().any(|byte| byte != b' ') {
            matching(&query, docs, texts, &all, true, allowed, &found, &mut packed, stop)?
        } else {
            Vec::new()
        };
        for (n, score, matched) in secondary {
            found[n] = true;
            candidates.push(build_candidate(n, Pass::Abstract, score, matched));
        }
        if ranking.options.access.notes()
            && let Some(content) = ranking.options.content
        {
            for ((n, score, matched), _) in matching_content(
                &query,
                docs,
                texts,
                content,
                MatchField::Note,
                &found,
                allowed,
                ranking.options,
                &packed,
                stop,
            )? {
                found[n] = true;
                candidates.push(build_candidate(n, Pass::Abstract, score, matched));
            }
        }
    }
    if (sorted || candidates.len() < limit)
        && !query.terms.is_empty()
        && ranking.options.access.notes()
        && let Some(content) = ranking.options.content
    {
        let marked = matching_highlights(&query, docs, texts, content, &found, allowed, &packed, stop)?;
        for ((n, score, matched), pages) in marked {
            found[n] = true;
            let mut candidate = build_candidate(n, Pass::Highlight, score, matched);
            candidate.highlight = Some(pages);
            candidates.push(candidate);
        }
    }
    if (sorted || candidates.len() < limit)
        && !query.terms.is_empty()
        && let Some(content) = ranking.options.content
    {
        for ((n, score, matched), attachments) in matching_content(
            &query,
            docs,
            texts,
            content,
            MatchField::Attachment,
            &found,
            allowed,
            ranking.options,
            &packed,
            stop,
        )? {
            let mut candidate = build_candidate(n, Pass::Attachment, score, matched);
            candidate.attachments = attachments;
            candidates.push(candidate);
        }
    }

    // Nothing matched every term: the records matching the most of its
    // words. Hinted terms (`a:`, `#tag`…) must still match. Numbers and one-
    // or two-letter words are not counted, so a missing page is not matched by
    // its digits, and a DOI or other identifier nobody carries gets no closest
    // matches. Whether this pass runs does not depend on the limit, since
    // every earlier pass runs in full when nothing has been found. Long pasted
    // queries are left out, as for typos.
    let (hinted, words): (Vec<usize>, Vec<usize>) = all.iter().partition(|&&t| query.terms[t].fields.count_ones() == 1);
    // Each counted word, weighted by how many times it was typed: a word typed
    // twice counts twice, the same whether or not it is still being typed.
    let words: Vec<usize> = words
        .into_iter()
        .filter(|&t| !query.terms[t].starts_only && query.terms[t].text.chars().any(char::is_alphabetic))
        .collect();
    let distinct = words
        .iter()
        .map(|&t| query.terms[t].text.as_str())
        .collect::<BTreeSet<_>>()
        .len();
    // A word longer than any a person types also marks pasted text.
    let typed = raw.len() <= 512 && query.terms.iter().all(|term| term.chars.len() <= MAX_TYPO_TERM);
    // A name with a year nothing has is still that name.
    let dated = query.terms.iter().any(is_year);
    if candidates.is_empty()
        && short_query
        && typed
        && distinct + usize::from(distinct == 1 && dated) >= 2
        && identifier::parse_query(raw).is_none()
    {
        // Each record's words matched, score, fields and terms held; `None` when the hints leave it out.
        let mut partial: Vec<Option<(usize, u32, Fields, u32)>> =
            vec![hinted.is_empty().then_some((0, 0, 0, 0)); docs.len()];
        if !hinted.is_empty() {
            for (n, score, matched) in
                matching(&query, docs, texts, &hinted, false, allowed, &found, &mut packed, stop)?
            {
                partial[n] = Some((0, score, matched, 0));
            }
        }
        // Each word's match includes the year's score; count it once per record.
        let year_score = if query.has_positive_year() {
            MatchField::Year.weight() * WHOLE_WORD
        } else {
            0
        };
        for &t in &words {
            let typed = query.terms[t].count as usize;
            for (n, score, matched) in matching(&query, docs, texts, &[t], false, allowed, &found, &mut packed, stop)? {
                if let Some(record) = &mut partial[n] {
                    let score = score.wrapping_sub(year_score);
                    *record = (
                        record.0.saturating_add(typed),
                        weighted_score(record.1, score, 1),
                        record.2 | matched,
                        record.3 | 1 << t,
                    );
                }
            }
        }
        // At least half the words typed, repeats included.
        let needed = words
            .iter()
            .fold(0_usize, |sum, &t| sum.saturating_add(query.terms[t].count as usize))
            .div_ceil(2);
        for (n, record) in partial.into_iter().enumerate() {
            if n % STOP_CHECK_INTERVAL == 0 && stop() {
                return None;
            }
            // One word as typed makes a record a guess. Its other words then count
            // in another form, misspelt or in the abstract, as they do in a whole match.
            let Some((mut terms, mut score, mut matched, mut held)) = record.filter(|record| record.0 > 0) else {
                continue;
            };
            let mut years = 0;
            for (t, term) in query.terms.iter().enumerate() {
                if held & 1 << t != 0 || hinted.contains(&t) {
                    continue;
                }
                let best = best_in(term, texts, n, true, stop)?;
                let (weight, bit) = if best != 0 {
                    unpack(best)
                } else if term.typo != Typo::Never
                    && let Some((bit, weight, _)) = best_typo(term, texts, n, &mut word, stop)?
                {
                    (weight, bit)
                } else if let Some(field) = best_form(term, texts, n) {
                    (field.weight(), field as usize)
                } else {
                    continue;
                };
                held |= 1 << t;
                let count = term.count as usize;
                if words.contains(&t) {
                    terms = terms.saturating_add(count);
                } else if is_year(term) && matches!(MatchField::ALL[bit], MatchField::Year | MatchField::Title) {
                    // A right year ranks a record higher but does not make it a guess.
                    years += count;
                } else {
                    continue;
                }
                score = weighted_score(score, weight * packed.rarity(t, docs.len()) / 16, term.count);
                matched |= 1 << bit;
            }
            if terms >= needed {
                let mut closest = build_candidate(n, Pass::Closest, score, matched);
                closest.terms = terms.saturating_add(years);
                closest.held = held;
                candidates.push(closest);
            }
        }
    }

    // Ordered rules, each breaking the ties of the one before, as Meilisearch
    // and Algolia rank: an exact key or title, then the pass that found the
    // record (as typed, one typo, abstract), then the field-weighted score
    // (better fields and whole words first), then what the person cites, then the
    // first author and the closer word, then the newest, then a stable order.
    let order = |a: &Candidate<'_>, b: &Candidate<'_>| {
        let chosen = match parsed.sort {
            Sort::Relevance => std::cmp::Ordering::Equal,
            Sort::Year => missing_last(a.reference.year(), b.reference.year(), false),
            Sort::NewestYear => missing_last(a.reference.year(), b.reference.year(), true),
            Sort::Title => {
                let title = |number| Some(texts.title_proper(number)).filter(|text| !text.is_empty());
                missing_last(title(a.number), title(b.number), false)
            }
            sort => missing_last(
                a.reference.sort_text(sort),
                b.reference.sort_text(sort),
                sort == Sort::Added,
            ),
        };
        // A sort never promotes a spelling suggestion over a match as typed.
        let spelling = |hit: &Candidate<'_>| matches!(hit.pass, Pass::Typo | Pass::Typos);
        // Nor does it promote a closest match over one with more of the words.
        // Every other pass matches all of them.
        spelling(a)
            .cmp(&spelling(b))
            .then(b.terms.cmp(&a.terms))
            .then(chosen)
            .then(b.exact.cmp(&a.exact))
            .then(a.pass.cmp(&b.pass))
            .then(b.score.cmp(&a.score))
            .then(b.personal.cmp(&a.personal))
            .then(b.near.cmp(&a.near))
            .then_with(|| {
                let sort = Sort::Added;
                missing_last(a.reference.sort_text(sort), b.reference.sort_text(sort), true)
            })
            .then_with(|| b.reference.year().cmp(&a.reference.year()))
            .then_with(|| a.reference.identity().cmp(b.reference.identity()))
    };
    let total = candidates.len();
    // Count before truncating. Looking up a chosen row alone cannot rule
    // out another edition or an exact key outside that scope.
    let unique_exact = scope.items.is_none()
        && scope.libraries.is_none()
        && ranking.options.access.notes()
        && ranking.options.content.is_some()
        && !parsed.has_filters()
        && query.plain.contains(' ')
        && candidates.iter().filter(|hit| hit.exact != 0).take(2).count() == 1;
    if total > limit {
        candidates.select_nth_unstable_by(limit - 1, order);
        candidates.truncate(limit);
    }
    candidates.sort_unstable_by(order);
    if ranking.options.access.notes()
        && (unique_exact || tells_texts_apart(&query))
        && let Some(content) = ranking.options.content
    {
        for candidate in &mut candidates {
            if stop() {
                return None;
            }
            if candidate.highlight.is_none()
                && !matches!(candidate.pass, Pass::Typo | Pass::Typos | Pass::Closest)
                && let Some(marks) = content.marks_of(candidate.reference.identity())
            {
                let title = unique_exact && candidate.exact == 1 && candidate.matched == MatchField::Title.bit();
                candidate.highlight = also_marked(&query, texts, candidate.number, marks, title, stop)?;
            }
        }
    }
    if let Some(content) = ranking.options.content {
        for closest in candidates.iter_mut().filter(|hit| hit.pass == Pass::Closest) {
            if stop() {
                return None;
            }
            hold_content(&query, content, ranking.options, closest);
        }
    }
    if stop() {
        return None;
    }
    if !packed.meta.is_empty() {
        *ranking.scans.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = packed.meta;
    }
    Some((
        candidates
            .into_iter()
            .map(|candidate| Hit {
                reference: candidate.reference,
                score: candidate.score,
                matched: {
                    let mut fields: Vec<_> = MatchField::ALL
                        .iter()
                        .copied()
                        .filter(|field| candidate.matched & field.bit() != 0)
                        .collect();
                    fields.sort_by_key(|field| std::cmp::Reverse(field.weight()));
                    if candidate.exact == 3 {
                        fields.retain(|field| *field != MatchField::Citekey);
                        fields.insert(0, MatchField::Citekey);
                    }
                    fields
                },
                typo: matches!(candidate.pass, Pass::Typo | Pass::Typos),
                partial: candidate.pass == Pass::Closest,
                clues: if candidate.pass == Pass::Closest {
                    clues(parsed, &query, candidate.held)
                } else {
                    Vec::new()
                },
                highlight: candidate.highlight,
                attachments: candidate.attachments,
            })
            .collect(),
        total,
    ))
}

fn is_year(term: &Term) -> bool {
    term.text.len() == 4 && term.text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Adds the terms a closest match has only in its notes, highlights or files, so that none of
/// them is called missing. It looks only where `options` lets this search look.
fn hold_content(query: &Query, content: &SearchContent, options: SearchOptions<'_>, closest: &mut Candidate<'_>) {
    let reference = closest.reference;
    let id = reference.identity();
    let access = options.access;
    let tracked = options.excluded.is_some() || matches!(access, TextAccess::Agent(_));
    let marks = content.marks_of(id).filter(|_| access.notes());
    for (t, term) in query.terms.iter().enumerate() {
        if closest.held & 1 << t != 0 || term.fields.count_ones() == 1 {
            continue;
        }
        let marked = marks.is_some_and(|marks| {
            let has = |mark: &Mark| mark_has(mark, term) || form_in(term, &mark.text).is_some();
            marks.list.iter().any(has)
        });
        let written = || {
            let document = content.document(id)?;
            [MatchField::Note, MatchField::Attachment]
                .into_iter()
                .find_map(|field| {
                    let text = document.text(field);
                    if text.is_empty() || term.fields & field.bit() == 0 || !access.permits(field, &id.library) {
                        return None;
                    }
                    let mut places = Vec::new();
                    if !in_text_at(term, text, |at| places.push(at)) {
                        places = vec![form_in(term, text)?];
                    }
                    // An agent's answer names every file it rests on.
                    let files = field == MatchField::Attachment && tracked;
                    Some(if files {
                        places.into_iter().map(|at| document.source(at).clone()).collect()
                    } else {
                        Vec::new()
                    })
                })
        };
        if marked {
            closest.held |= 1 << t;
        } else if let Some(files) = written() {
            closest.held |= 1 << t;
            for file in files {
                if !closest.attachments.contains(&file) {
                    closest.attachments.push(file);
                }
            }
        }
    }
}

/// The free words of the search in typed order, and whether `held` has each. Filters, years said
/// in words and excluded words are left out: every result already satisfies them.
fn clues(parsed: &ParsedQuery<'_>, query: &Query, held: u32) -> Vec<Clue> {
    let mut clues = Vec::new();
    let mut seen = HashSet::new();
    for typed in parsed
        .words
        .iter()
        .filter(|typed| typed.field.is_none() && !typed.negated)
    {
        let text = normalize(&typed.text);
        let parts: Vec<_> = if typed.phrase {
            vec![text.as_str()]
        } else {
            text.split(' ').collect()
        };
        // "et al." is no term, so it is no clue either.
        let found: Vec<_> = parts
            .into_iter()
            .filter_map(|part| {
                // The last word is a term of its own when it repeats an earlier one.
                let same: Vec<(usize, &Term)> = (query.terms.iter().enumerate())
                    .filter(|(_, term)| term.fields.count_ones() > 1 && term.text == part)
                    .collect();
                let (_, term) = *same.first()?;
                let telling = is_year(term) || !term.starts_only && term.text.chars().any(char::is_alphabetic);
                Some((part, same.iter().any(|(t, _)| held & 1 << t != 0), telling))
            })
            .collect();
        let Some(&(_, first, _)) = found.first() else { continue };
        if found.iter().all(|(_, matched, _)| *matched == first) {
            if seen.insert(text.clone()) {
                let shown = typed
                    .text
                    .trim_matches(|c: char| !c.is_alphanumeric() && !is_combining_mark(c));
                clues.push(Clue {
                    text: shown.to_owned(),
                    matched: first,
                    telling: found.iter().any(|(.., telling)| *telling),
                });
            }
            continue;
        }
        // Only a part of "covid-19" is there: name each part by itself.
        for (part, matched, telling) in found {
            if seen.insert(part.to_owned()) {
                clues.push(Clue {
                    text: part.to_owned(),
                    matched,
                    telling,
                });
            }
        }
    }
    clues
}

fn missing_last<T: Ord>(a: Option<T>, b: Option<T>, reverse: bool) -> std::cmp::Ordering {
    match (a, b) {
        (Some(a), Some(b)) if reverse => b.cmp(&a),
        (Some(a), Some(b)) => a.cmp(&b),
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

/// Reward consecutive words first, then compact groups in either order.
fn proximity(query: &Query, texts: &Texts, n: usize, matched: Fields) -> u32 {
    let Some(phrase) = &query.phrase else { return 0 };
    let mut best = 0;
    for field in [
        MatchField::Title,
        MatchField::Author,
        MatchField::Container,
        MatchField::Collection,
        MatchField::Doi,
    ] {
        if matched & field.bit() == 0 {
            continue;
        }
        for text in texts.field(n, field as usize).split("  ") {
            if occurrences(phrase, text.as_bytes()).any(|at| at == 0 || text.as_bytes()[at - 1] == b' ') {
                best = best.max(field.weight() * 3);
                break;
            }
            let mut first = usize::MAX;
            let mut last = 0;
            let mut occupied = 0;
            for term in &query.terms {
                if term.fields & field.bit() == 0 {
                    break;
                }
                let Some(at) =
                    occurrences(&term.finder, text.as_bytes()).find(|&at| at == 0 || text.as_bytes()[at - 1] == b' ')
                else {
                    break;
                };
                first = first.min(at);
                last = last.max(at + term.text.len());
                occupied += term.text.len().saturating_mul(term.count as usize);
            }
            let required: usize = query
                .terms
                .iter()
                .map(|term| term.text.len() * term.count as usize)
                .sum();
            if occupied == required {
                let gap = (last - first).saturating_sub(occupied);
                best = best.max((field.weight() * 2).saturating_sub(gap.min(24) as u32));
            }
        }
    }
    if query.names && matched & MatchField::Author.bit() != 0 {
        let people = texts.field(n, MatchField::Author as usize);
        if query
            .terms
            .iter()
            .filter(|term| term.chars.iter().any(|ch| ch.is_alphabetic()))
            .all(|term| {
                occurrences(&term.finder, people.as_bytes()).any(|at| at == 0 || people.as_bytes()[at - 1] == b' ')
            })
        {
            best += 18;
        }
    }
    best
}

/// The records in scope, within the query's years and not yet `found`, that
/// match every term in `terms` as typed, in record order. The first term is
/// found in every record with one scan; the rest are looked for only in the
/// records left, unless most records are still left. `None` means cancellation.
#[allow(clippy::too_many_arguments)]
fn matching(
    query: &Query,
    docs: &[Entry],
    texts: &Texts,
    terms: &[usize],
    abstracts: bool,
    allowed: &impl Fn(&Entry) -> bool,
    found: &[bool],
    packed: &mut ScanCache,
    stop: &dyn Fn() -> bool,
) -> Option<Vec<Partial>> {
    let (year_score, year_bit) = if query.has_positive_year() {
        (MatchField::Year.weight() * WHOLE_WORD, MatchField::Year.bit())
    } else {
        (0, 0)
    };
    let usable = |n: usize| {
        !found[n]
            && allowed(&docs[n])
            && query
                .years
                .iter()
                .all(|(years, negated)| years.admit(docs[n].year(), texts.title_proper(n)) != *negated)
    };
    let mut records: Vec<Partial> = Vec::new();
    // On a fallback pass, start from the rarest scan we already have rather
    // than rebuilding a full-library candidate list before intersecting it.
    let first = if abstracts {
        terms.first().copied()
    } else {
        terms.iter().copied().min_by_key(|&t| packed.count(t))
    };
    let Some(first) = first else {
        for n in 0..docs.len() {
            if n % STOP_CHECK_INTERVAL == 0 && stop() {
                return None;
            }
            if usable(n) {
                records.push((n, year_score, year_bit));
            }
        }
        return Some(records);
    };
    let rarity = packed.rarity(first, docs.len());
    for (n, &best) in packed.scores(query, first, texts, abstracts, stop)?.iter().enumerate() {
        if best != 0 && usable(n) {
            let (weight, bit) = unpack(best);
            records.push((
                n,
                weighted_score(year_score, weight * rarity / 16, query.terms[first].count),
                year_bit | 1 << bit,
            ));
        }
    }
    for &t in terms.iter().filter(|&&t| t != first) {
        if records.is_empty() {
            break;
        }
        if stop() {
            return None;
        }
        let term = &query.terms[t];
        let rarity = packed.rarity(t, docs.len());
        let global = records.len() * 8 > docs.len();
        let scores = if global {
            Some(packed.scores(query, t, texts, abstracts, stop)?)
        } else {
            None
        };
        let mut kept = 0;
        for i in 0..records.len() {
            if i % STOP_CHECK_INTERVAL == 0 && stop() {
                return None;
            }
            let (n, score, matched) = records[i];
            let best = if let Some(scores) = scores {
                scores[n]
            } else {
                best_in(term, texts, n, abstracts, stop)?
            };
            if best != 0 {
                let (weight, bit) = unpack(best);
                records[kept] = (
                    n,
                    weighted_score(score, weight * rarity / 16, term.count),
                    matched | 1 << bit,
                );
                kept += 1;
            }
        }
        records.truncate(kept);
    }
    Some(records)
}

fn needs_whole_word(word: &str) -> bool {
    word.chars().nth(1).is_none() && !word.starts_with(is_cjk_char)
}

/// Whether the words of a note, a highlight or a PDF hold `term`: at the start
/// of a word, or for one letter or digit as a whole word, so a sentence copied
/// from a PDF is found with its "a" and its "3.4". Chinese, Japanese and Korean
/// have no spaces between words.
fn in_text(term: &Term, text: &str) -> bool {
    in_text_at(term, text, |_| {})
}

// One witness per required word or decimal is enough. A parent can have
// several attachments, and different words can be in different files.
fn in_text_at(term: &Term, text: &str, mut found: impl FnMut(usize)) -> bool {
    let bytes = text.as_bytes();
    if !term.numbers.is_empty() {
        return term.numbers.iter().all(|number| {
            text.match_indices(number.as_str()).any(|(at, _)| {
                let matched =
                    (at == 0 || bytes[at - 1] == b' ') && bytes.get(at + number.len()).is_none_or(|&next| next == b' ');
                if matched {
                    found(at);
                }
                matched
            })
        });
    }
    let cjk = term.chars.first().copied().is_some_and(is_cjk_char);
    let whole = needs_whole_word(&term.text);
    occurrences(&term.finder, bytes).any(|at| {
        let starts = at == 0 || bytes[at - 1] == b' ';
        let ends = || bytes.get(at + term.text.len()).is_none_or(|&next| next == b' ');
        let matched = cjk || starts && (!whole || ends());
        if matched {
            found(at);
        }
        matched
    })
}

/// The numbers with a point or a comma in `text`, as [`normalize`] writes them.
fn numbers_in(text: &str) -> impl Iterator<Item = String> {
    text.split(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ','))
        .map(|run| run.trim_matches(['.', ',']))
        .filter(|run| run.contains(['.', ',']))
        .map(normalize)
}

/// One letter alone is in nearly every PDF.
fn tells_texts_apart(query: &Query) -> bool {
    let tells = |term: &Term| term.chars.len() > 1 || term.chars.first().copied().is_some_and(is_cjk_char);
    query.terms.iter().any(tells)
}

#[allow(clippy::too_many_arguments)]
fn matching_content(
    query: &Query,
    docs: &[Entry],
    texts: &Texts,
    content: &SearchContent,
    field: MatchField,
    found: &[bool],
    allowed: &impl Fn(&Entry) -> bool,
    options: SearchOptions<'_>,
    scans: &ScanCache,
    stop: &dyn Fn() -> bool,
) -> Option<Vec<ContentMatch>> {
    let access = options.access;
    let mut matches = Vec::new();
    if !tells_texts_apart(query) {
        return Some(matches);
    }
    for (id, document) in content.documents() {
        if stop() {
            return None;
        }
        let text = document.text(field);
        if text.is_empty() || !access.permits(field, &id.library) {
            continue;
        }
        let Ok(n) = docs.binary_search_by(|doc| doc.identity().cmp(id)) else {
            continue;
        };
        if found[n]
            || !allowed(&docs[n])
            || query
                .years
                .iter()
                .any(|(years, negated)| years.admit(docs[n].year(), texts.title_proper(n)) == *negated)
        {
            continue;
        }
        let mut attachments = Vec::new();
        let mut remember = |at| {
            if field == MatchField::Attachment && (options.excluded.is_some() || matches!(access, TextAccess::Agent(_)))
            {
                let key = document.source(at);
                if !attachments.contains(key) {
                    attachments.push(key.clone());
                }
            }
        };
        let mut score = 0;
        let mut fields = 0;
        for (t, term) in query.terms.iter().enumerate() {
            let best = best_in(term, texts, n, true, stop)?;
            let (weight, bit) = if best != 0 {
                unpack(best)
            } else if term.fields & field.bit() != 0 && in_text_at(term, text, &mut remember) {
                (field.weight() * WORD_START, field as usize)
            } else {
                fields = 0;
                break;
            };
            fields |= 1 << bit;
            score = weighted_score(score, weight * scans.rarity(t, docs.len()) / 16, term.count);
        }
        if fields & field.bit() == 0 {
            continue;
        }
        if let Some(at) = query
            .excluded
            .iter()
            .filter(|term| term.fields & field.bit() != 0)
            .find_map(|term| term.finder.find(text.as_bytes()))
        {
            if field == MatchField::Attachment
                && let Some(excluded) = options.excluded
            {
                excluded.borrow_mut().insert(crate::contract::ItemRef {
                    library: id.library.clone(),
                    key: document.source(at).to_string(),
                });
            }
        } else {
            matches.push(((n, score, fields), attachments));
        }
    }
    Some(matches)
}

/// Whether the marked words or the comment have `term` at the start of a word.
fn mark_has(mark: &Mark, term: &Term) -> bool {
    term.fields & MatchField::Highlight.bit() != 0 && in_text(term, &mark.text)
}

/// Metadata hits keep their rank. An author, year or key can identify the
/// work outside the passage, but only the full title can propose a page.
fn also_marked(
    query: &Query,
    texts: &Texts,
    n: usize,
    marks: &Marks,
    exact_title: bool,
    stop: &dyn Fn() -> bool,
) -> Option<Option<HighlightPages>> {
    const OUTSIDE: Fields = MatchField::Author.bit() | MatchField::Year.bit() | MatchField::Citekey.bit();
    let mut needed = Vec::new();
    let mut words = BTreeSet::new();
    for term in &query.terms {
        let own = best_in(term, texts, n, true, stop)?;
        if own != 0 && 1 << unpack(own).1 & OUTSIDE != 0 {
            continue;
        }
        needed.push(term);
        words.extend(term.text.split_whitespace().filter(|word| word.chars().count() > 3));
    }
    let show_hints = words.len() >= 2 || words.iter().any(|word| word.contains(is_cjk_char));
    if !show_hints && !exact_title {
        return Some(None);
    }
    let quotes_title = |mark: &Mark| exact_title && mark.quotes(&query.plain);
    let pages = highlight_pages(marks, query, &needed, quotes_title, stop)?;
    Some(pages.filter(|found| !found.known.is_empty() && (show_hints || found.certain.is_some())))
}

/// Papers one of whose highlights, alone or with the paper's own fields, has
/// every term. The pages are those of all such highlights.
#[allow(clippy::too_many_arguments)]
fn matching_highlights(
    query: &Query,
    docs: &[Entry],
    texts: &Texts,
    content: &SearchContent,
    found: &[bool],
    allowed: &impl Fn(&Entry) -> bool,
    scans: &ScanCache,
    stop: &dyn Fn() -> bool,
) -> Option<Vec<(Partial, HighlightPages)>> {
    const FIELD: MatchField = MatchField::Highlight;
    let mut matches = Vec::new();
    if !tells_texts_apart(query) || !query.terms.iter().any(|term| term.fields & FIELD.bit() != 0) {
        return Some(matches);
    }
    for (id, marks) in content.marks() {
        if stop() {
            return None;
        }
        let Ok(n) = docs.binary_search_by(|doc| doc.identity().cmp(id)) else {
            continue;
        };
        let years = |(years, negated): &(Years, bool)| years.admit(docs[n].year(), texts.title_proper(n)) == *negated;
        if found[n] || !allowed(&docs[n]) || query.years.iter().any(years) {
            continue;
        }
        // Check only the terms the paper itself doesn't supply. All of
        // them must be together in one highlight.
        let mut needed = Vec::new();
        let mut score = 0;
        let mut fields = 0;
        for (t, term) in query.terms.iter().enumerate() {
            let own = best_in(term, texts, n, true, stop)?;
            let (weight, bit) = if own != 0 {
                unpack(own)
            } else {
                needed.push(term);
                (FIELD.weight() * WORD_START, FIELD as usize)
            };
            fields |= 1 << bit;
            score = weighted_score(score, weight * scans.rarity(t, docs.len()) / 16, term.count);
        }
        if !needed.is_empty()
            && let Some(pages) = highlight_pages(marks, query, &needed, |_| true, stop)?
        {
            matches.push(((n, score, fields), pages));
        }
    }
    Some(matches)
}

/// None means cancelled. A completed search may have no matching mark.
fn highlight_pages(
    marks: &Marks,
    query: &Query,
    needed: &[&Term],
    can_propose: impl Fn(&Mark) -> bool,
    stop: &dyn Fn() -> bool,
) -> Option<Option<HighlightPages>> {
    let mut pages = HighlightPages::default();
    let mut seen = HashSet::new();
    let mut unnumbered = false;
    let mut proposed = false;
    for (i, mark) in marks.list.iter().enumerate() {
        if i % 128 == 0 && stop() {
            return None;
        }
        if !needed.iter().all(|term| mark_has(mark, term)) || query.excluded.iter().any(|term| mark_has(mark, term)) {
            continue;
        }
        if let Some(page) = &mark.page {
            // All matching marks still count against certainty, including comments.
            proposed = proposed || can_propose(mark);
            if seen.insert(page) {
                pages.known.push(page.clone());
            }
        } else {
            unnumbered = true;
        }
    }
    if !unnumbered && pages.known.is_empty() {
        return Some(None);
    }
    if proposed && !marks.incomplete && !unnumbered && pages.known.len() == 1 {
        pages.certain = Some(pages.known[0].clone());
    }
    Some(Some(pages))
}

/// A match's weight and field bit in one number that orders like the pair:
/// the higher weight wins and, on a tie, the later field. Zero is no match.
fn pack(weight: u32, bit: usize) -> u16 {
    (weight << 4 | bit as u32) as u16
}
fn unpack(packed: u16) -> (u32, usize) {
    (u32::from(packed >> 4), usize::from(packed & 15))
}

/// Set `packed[n]` to the best match of `term` in record `n`, for every
/// record, scanning each buffer once. `None` means cancellation.
fn scan(term: &Term, texts: &Texts, abstracts: bool, packed: &mut Vec<u16>, stop: &dyn Fn() -> bool) -> Option<()> {
    packed.clear();
    packed.resize(texts.records.len(), 0);
    scan_into(term, texts, abstracts, packed, stop)?;
    match &term.reading {
        Some(reading) => scan_into(reading, texts, false, packed, stop),
        None => Some(()),
    }
}

/// Raise `packed[n]` to the best match of `term` alone in record `n`.
fn scan_into(term: &Term, texts: &Texts, abstracts: bool, packed: &mut [u16], stop: &dyn Fn() -> bool) -> Option<()> {
    for (secondary, buffer) in [(false, &texts.meta), (true, &texts.secondary)]
        .into_iter()
        .take(1 + usize::from(abstracts))
    {
        let bytes = buffer.as_bytes();
        let mut n = 0;
        for (count, at) in occurrences(&term.finder, bytes).enumerate() {
            if (count + 1) % STOP_CHECK_INTERVAL == 0 && stop() {
                return None;
            }
            while texts.end(n, secondary) <= at {
                n += 1;
            }
            let rated = rate(term, texts, n, secondary, bytes, at);
            packed[n] = packed[n].max(rated);
        }
    }
    Some(())
}

/// Every place `finder` occurs in `bytes`, overlapping ones included, so an
/// occurrence that does not count cannot hide one that does.
fn occurrences<'a>(finder: &'a Finder<'static>, bytes: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    let mut from = 0;
    std::iter::from_fn(move || {
        let at = from + finder.find(bytes.get(from..)?)?;
        from = at + 1;
        Some(at)
    })
}

/// The best match of `term` in record `n` alone, packed. `None` means cancellation.
fn best_in(term: &Term, texts: &Texts, n: usize, abstracts: bool, stop: &dyn Fn() -> bool) -> Option<u16> {
    let best = best_alone(term, texts, n, abstracts, stop)?;
    match &term.reading {
        Some(reading) => Some(best.max(best_alone(reading, texts, n, false, stop)?)),
        None => Some(best),
    }
}

fn best_alone(term: &Term, texts: &Texts, n: usize, abstracts: bool, stop: &dyn Fn() -> bool) -> Option<u16> {
    let mut best = 0;
    for (secondary, buffer) in [(false, &texts.meta), (true, &texts.secondary)]
        .into_iter()
        .take(1 + usize::from(abstracts))
    {
        let bytes = buffer.as_bytes();
        let start = texts.start(n, secondary);
        let end = texts.end(n, secondary);
        for (count, at) in occurrences(&term.finder, &bytes[start..end]).enumerate() {
            if (count + 1) % STOP_CHECK_INTERVAL == 0 && stop() {
                return None;
            }
            best = best.max(rate(term, texts, n, secondary, bytes, start + at));
        }
    }
    Some(best)
}

/// How the occurrence of `term` at `at` of record `n` counts, packed: a whole
/// word, the start of a word or inside one, times the weight of the field it
/// falls in. Zero when it does not count.
fn rate(term: &Term, texts: &Texts, n: usize, secondary: bool, bytes: &[u8], at: usize) -> u16 {
    let after = at + term.text.len();
    // Every field has a space before it and a space or the buffer's end after.
    let starts = at.checked_sub(1).is_none_or(|before| bytes[before] == b' ');
    let ends = bytes.get(after).is_none_or(|&next| next == b' ');
    if !starts && (term.starts_only || term.whole_only) || !ends && term.whole_only {
        return 0;
    }
    let range = if secondary { METADATA..INDEXED } else { 0..METADATA };
    let bit = range.start + texts.records[n].ends[range].partition_point(|&end| end as usize <= at);
    let field = MatchField::ALL[bit];
    if term.fields & field.bit() == 0 || after > texts.span(n, bit).1 {
        return 0;
    }
    if term.chars.len() == 1 && field == MatchField::ItemType {
        return 0;
    }
    let tier = match field {
        // A year is matched only as a whole.
        MatchField::Year if starts && ends => WHOLE_WORD,
        MatchField::Year => return 0,
        _ if starts && ends => WHOLE_WORD,
        _ if starts => WORD_START,
        _ => INSIDE_WORD,
    };
    let surname = field == MatchField::Author && after <= texts.records[n].surnames_end as usize;
    pack((field.weight() + 5 * u32::from(surname)) * tier, bit)
}

/// The best field and weight of a misspelling of one term, and its edits:
/// none for a plural or singular.
fn best_typo(
    term: &Term,
    texts: &Texts,
    n: usize,
    word: &mut Vec<char>,
    stop: &dyn Fn() -> bool,
) -> Option<Option<(usize, u32, u8)>> {
    let mut best = None;
    for (bit, field) in MatchField::ALL[..METADATA].iter().enumerate() {
        if term.fields & TYPO_FIELDS & field.bit() != 0
            && let Some(edits) = typo_in(texts.field(n, bit), term, word, stop)?
        {
            let weight = field.weight() * (3 - u32::from(edits));
            if best.is_none_or(|(_, previous, _)| weight >= previous) {
                best = Some((bit, weight, edits));
            }
        }
    }
    Some(best)
}

/// Whether one word is the other's plain English plural.
fn plural(a: &str, b: &str) -> bool {
    let (one, many) = if a.len() < b.len() { (a, b) } else { (b, a) };
    one.len() > 3 && (many.strip_prefix(one)).is_some_and(|ending| matches!(ending, "s" | "es"))
}

/// What an English word may be a form of, itself included: "studies" of "study",
/// "modelling" of "model".
fn bases(word: &str) -> Vec<String> {
    let mut bases = vec![word.to_owned()];
    for ending in ["s", "es", "ing", "ed"] {
        let Some(rest) = word.strip_suffix(ending) else {
            continue;
        };
        bases.push(rest.to_owned());
        if matches!(ending, "ing" | "ed") {
            bases.push(format!("{rest}e"));
            let letters = rest.as_bytes();
            if let [.., a, b] = letters
                && a == b
            {
                bases.push(rest[..rest.len() - 1].to_owned());
            }
        }
    }
    if let Some(rest) = word.strip_suffix("ies").or_else(|| word.strip_suffix("ied")) {
        bases.push(format!("{rest}y"));
    }
    bases.retain(|base| base.len() >= 3);
    bases
}

/// Where normalized `text` has another form of an English word. Only a closest match asks, so
/// that "studies" is not called missing beside "study".
fn form_in(term: &Term, text: &str) -> Option<usize> {
    let start = term.text.as_bytes().get(..3)?;
    if !term.text.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return None;
    }
    let wanted = bases(&term.text);
    let mut at = 0;
    text.split(' ').find_map(|word| {
        let here = at;
        at += word.len() + 1;
        (word.as_bytes().starts_with(start) && word.is_ascii() && bases(word).iter().any(|base| wanted.contains(base)))
            .then_some(here)
    })
}

/// The strongest field of record `n` that has another form of `term`.
fn best_form(term: &Term, texts: &Texts, n: usize) -> Option<MatchField> {
    use MatchField::{Abstract, Collection, Container, Keyword, Title};
    [Title, Keyword, Collection, Container, Abstract]
        .into_iter()
        .find(|field| term.fields & field.bit() != 0 && form_in(term, texts.field(n, *field as usize)).is_some())
}

/// Compare words starting with the same letter. The first letter constraint
/// keeps common surnames from becoming interchangeable.
fn typo_in(text: &str, term: &Term, word: &mut Vec<char>, stop: &dyn Fn() -> bool) -> Option<Option<u8>> {
    let bytes = text.as_bytes();
    let prefix = term.typo == Typo::WordStart;
    let ascii = term.text.is_ascii();
    let limit = if term.chars.len() < 9 { 1 } else { 2 };
    let reach = term.chars.len() + usize::from(limit) + 1;
    let mut best = None;
    for (count, at) in memchr::memchr_iter(term.text.as_bytes()[0], bytes).enumerate() {
        if (count + 1) % STOP_CHECK_INTERVAL == 0 && stop() {
            return None;
        }
        if at > 0 && bytes[at - 1] != b' ' {
            continue;
        }
        let end = memchr::memchr(b' ', &bytes[at..]).map_or(bytes.len(), |end| at + end);
        if plural(&term.text, &text[at..end]) {
            return Some(Some(0));
        }
        let distance = if ascii && bytes[at..end.min(at + reach)].is_ascii() {
            edit_distance(term.text.as_bytes(), &bytes[at..end.min(at + reach)], prefix, limit)
        } else {
            word.clear();
            word.extend(text[at..end].chars().take(reach));
            edit_distance(&term.chars, word, prefix, limit)
        };
        match distance {
            Some(1) => return Some(Some(1)),
            Some(2) => best = Some(2),
            // "alfafold" for "alphafold" is one slip, though it changes two letters.
            _ => {
                if let Some(sound) = &term.sound
                    && (sound.len() < term.text.len() || text[at..end].contains("ph"))
                {
                    let word = text[at..end].replace("ph", "f");
                    if word == *sound || prefix && word.starts_with(sound) {
                        return Some(Some(1));
                    }
                }
            }
        }
    }
    Some(best)
}

/// Bounded Damerau-style distance. Skip the common prefix and branch only at
/// a mismatch. Recursion is at most two edits deep.
fn edit_distance<T: PartialEq>(term: &[T], word: &[T], prefix: bool, limit: u8) -> Option<u8> {
    let same = term.iter().zip(word).take_while(|(a, b)| a == b).count();
    let (term, word) = (&term[same..], &word[same..]);
    if term.is_empty() {
        let extra = if prefix { 0 } else { word.len() };
        return (extra <= usize::from(limit)).then_some(extra as u8);
    }
    if word.is_empty() {
        return (term.len() <= usize::from(limit)).then_some(term.len() as u8);
    }
    if limit == 0 {
        return None;
    }
    let mut best = None;
    let mut try_edit = |term: &[T], word: &[T]| {
        let remaining = best.map_or(limit - 1, |edits: u8| edits.saturating_sub(2));
        if let Some(edits) = edit_distance(term, word, prefix, remaining) {
            best = Some(edits + 1);
        }
    };
    if term.len() > 1 && word.len() > 1 && term[0] == word[1] && term[1] == word[0] {
        try_edit(&term[2..], &word[2..]);
    }
    try_edit(&term[1..], &word[1..]);
    try_edit(term, &word[1..]);
    try_edit(&term[1..], word);
    best
}

fn weighted_score(score: u32, weight: u32, count: u32) -> u32 {
    score.saturating_add(weight.saturating_mul(count))
}

/// Lowercase, strip accents, fold letter variants and turn punctuation into spaces.
///
/// Accents are removed only where they are optional in practice: Latin,
/// Greek and Cyrillic diacritics, Arabic vowel signs and Hebrew points. Marks
/// that make a different letter in other scripts, such as Japanese voicing
/// marks and Indic vowel signs, are kept, so が does not match か.
///
/// Folding covers letters whose lowercase form depends on position or that
/// have common alternative spellings: Greek final sigma (ς → σ), German
/// sharp s (ß → ss), long s (ſ → s), Latin letters that do not decompose
/// (ł, ø, æ, œ, đ, dotless ı), Persian and Arabic forms of kaf and yeh,
/// the Arabic tatweel used for stretching words, and katakana to hiragana.
pub fn normalize(text: &str) -> String {
    // Most text is ASCII, which needs neither decomposition nor folding.
    if text.is_ascii() {
        let mut out = String::with_capacity(text.len());
        for word in text
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
        {
            if !out.is_empty() {
                out.push(' ');
            }
            out.extend(word.chars().map(|c| c.to_ascii_lowercase()));
        }
        return out;
    }
    let folded: String = text
        .nfkd()
        .filter(|c| !is_optional_mark(*c))
        .flat_map(char::to_lowercase)
        .flat_map(|c| match c {
            'ς' => ['σ', '\0'],
            'ß' => ['s', 's'],
            'ſ' => ['s', '\0'],
            'ł' => ['l', '\0'],
            'ø' => ['o', '\0'],
            'æ' => ['a', 'e'],
            'œ' => ['o', 'e'],
            'đ' => ['d', '\0'],
            'ı' => ['i', '\0'],
            '\u{06A9}' => ['\u{0643}', '\0'],
            '\u{06CC}' | '\u{0649}' => ['\u{064A}', '\0'],
            '\u{0640}' => ['\0', '\0'],
            '\u{30A1}'..='\u{30F6}' => [char::from_u32(c as u32 - 0x60).unwrap_or(c), '\0'],
            c if c.is_alphanumeric() || is_combining_mark(c) => [c, '\0'],
            _ => [' ', '\0'],
        })
        .filter(|c| *c != '\0')
        .collect();
    // Recompose kept marks and Hangul syllables; most text has neither, so it
    // skips this second pass.
    let folded: String = if folded
        .chars()
        .any(|c| is_combining_mark(c) || ('\u{1100}'..='\u{11FF}').contains(&c))
    {
        folded.nfc().collect()
    } else {
        folded
    };
    // A kept mark left at the start of a word (after punctuation or a spacing
    // mark such as ゛) has no letter to belong to.
    folded
        .split_whitespace()
        .map(|word| word.trim_start_matches(is_combining_mark))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Combining marks that readers treat as optional, so searches ignore them.
fn is_optional_mark(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}'
        | '\u{1AB0}'..='\u{1AFF}'
        | '\u{1DC0}'..='\u{1DFF}'
        | '\u{20D0}'..='\u{20FF}'
        | '\u{FE20}'..='\u{FE2F}'
        | '\u{0483}'..='\u{0489}'
        | '\u{0591}'..='\u{05BD}'
        | '\u{05BF}'
        | '\u{05C1}'..='\u{05C2}'
        | '\u{05C4}'..='\u{05C5}'
        | '\u{05C7}'
        | '\u{0610}'..='\u{061A}'
        | '\u{064B}'..='\u{065F}'
        | '\u{0670}'
        | '\u{06D6}'..='\u{06ED}'
        // Variation selectors pick a glyph, not a different letter.
        | '\u{180B}'..='\u{180D}'
        | '\u{180F}'
        | '\u{FE00}'..='\u{FE0F}'
        | '\u{E0100}'..='\u{E01EF}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{CitationKey, CitationKeySource, ItemRef, LibraryId, LibraryObject, Record, Snapshot};
    use serde_json::json;
    use std::sync::Arc;

    fn library_id(name: &str) -> LibraryId {
        LibraryId::digest(name.as_bytes())
    }

    fn build_index(records: Vec<Record>) -> SnapshotIndex {
        SnapshotIndex::new(Arc::new(
            Snapshot::new(records.into_iter().map(LibraryObject::Record).collect())
                .unwrap_or_else(|error| panic!("{error}")),
        ))
    }

    fn reference(key: &str, title: &str, family: &str, year: i32) -> Record {
        Record {
            added_at: None,
            id: ItemRef {
                library: library_id("t"),
                key: key.into(),
            },
            citation_keys: vec![CitationKey {
                value: key.into(),
                source: CitationKeySource::Bibtex,
            }],
            aliases: vec![],
            warnings: vec![],
            identifiers: vec![],
            csl: serde_json::from_value(json!({
                "type": "article-journal", "title": title,
                "author": [{"family": family}], "issued": {"date-parts": [[year]]}
            }))
            .unwrap_or_else(|error| panic!("{error}")),
        }
    }

    #[test]
    fn only_a_full_title_in_the_marked_words_can_propose_its_page() {
        let paper = reference("vale", "Copper Estuary", "Vale", 2024);
        let item = paper.id.clone();
        let index = build_index(vec![paper]);
        let find = |words: &str, content: &SearchContent| {
            let query = ParsedQuery::parse(words, &|| false).unwrap();
            let options = SearchOptions {
                content: Some(content),
                ..Default::default()
            };
            let (hits, _) = index
                .search_parsed(&query, 1, SearchScope::default(), options, &|| false)
                .unwrap();
            hits[0].highlight.clone().unwrap()
        };
        let words = "copper estuary";
        let mut content = SearchContent::default();
        content.add_highlight(item.clone(), "Copper Estuary near marigold", "", Some("42"), true);
        assert_eq!(find(words, &content).certain.as_deref(), Some("42"));
        for query in [
            "copper estu",
            "estuary copper",
            "vale copper estuary",
            "copper estuary 2024",
        ] {
            let pages = find(query, &content);
            assert_eq!(pages.known, ["42"], "{query}");
            assert_eq!(pages.certain, None, "{query}");
        }
        for (text, comment) in [
            ("Copper Estuaryside", ""),
            ("Estuary copper", ""),
            ("Copper near the estuary", ""),
            ("Copper", "Estuary"),
            ("A map", "Copper Estuary"),
            ("", "Copper Estuary"),
        ] {
            let mut other = SearchContent::default();
            other.add_highlight(item.clone(), text, comment, Some("42"), true);
            let pages = find(words, &other);
            assert_eq!(pages.known, ["42"]);
            assert_eq!(pages.certain, None, "{text} / {comment}");
        }
        for (page, whole, expected) in [
            (Some("42"), true, Some("42")),
            (Some("57"), true, None),
            (None, true, None),
            (Some("42"), false, None),
        ] {
            let mut more = content.clone();
            more.add_highlight(item.clone(), "Copper Estuary near periwinkle", "", page, whole);
            assert_eq!(find(words, &more).certain.as_deref(), expected);
        }
    }

    #[test]
    fn two_editions_with_the_same_title_never_choose_a_page_even_at_limit_one() {
        let mut content = SearchContent::default();
        let books = [("vale", 2024, "42"), ("fen", 2025, "57")].map(|(key, year, page)| {
            let book = reference(key, "Copper Estuary", "Vale", year);
            content.add_highlight(book.id.clone(), "Copper Estuary", "", Some(page), true);
            book
        });
        let index = build_index(books.into());
        let query = ParsedQuery::parse("copper estuary", &|| false).unwrap();
        for limit in [1, 2] {
            let options = SearchOptions {
                content: Some(&content),
                ..Default::default()
            };
            let (hits, total) = index
                .search_parsed(&query, limit, SearchScope::default(), options, &|| false)
                .unwrap();
            assert_eq!(total, 2);
            for hit in hits {
                let pages = hit.highlight.unwrap();
                let page = if hit.item.object.id().key == "vale" { "42" } else { "57" };
                assert_eq!(pages.known, [page]);
                assert_eq!(pages.certain, None);
            }
        }
    }

    #[test]
    fn short_title_words_need_the_whole_marked_phrase_to_propose_a_page() {
        let book = reference("vale", "Red Moon", "Vale", 2024);
        let item = book.id.clone();
        let initials = reference("fen", "A B", "Fen", 2025);
        let mut content = SearchContent::default();
        content.add_highlight(initials.id.clone(), "From A B to Z", "", Some("9"), true);
        let index = build_index(vec![book, initials]);
        let find = |words: &str, content: &SearchContent| {
            let query = ParsedQuery::parse(words, &|| false).unwrap();
            let options = SearchOptions {
                content: Some(content),
                ..Default::default()
            };
            let (hits, _) = index
                .search_parsed(&query, 1, SearchScope::default(), options, &|| false)
                .unwrap();
            hits[0].highlight.clone()
        };
        assert_eq!(find("a b", &content).unwrap().certain.as_deref(), Some("9"));
        content.add_highlight(item.clone(), "A red evening moon", "Red Moon", Some("42"), true);
        assert!(find("red moon", &content).is_none());
        content.add_highlight(item.clone(), "Under the Red Moon", "", Some("42"), true);
        assert_eq!(find("red moon", &content).unwrap().certain.as_deref(), Some("42"));
        for words in [
            "red moo",
            "moon red",
            "vale red moon",
            "red moon 2024",
            "red moon -blue",
        ] {
            assert!(find(words, &content).is_none(), "{words}");
        }
        content.add_highlight(item, "Red Moon", "", Some("57"), true);
        assert!(find("red moon", &content).is_none_or(|pages| pages.certain.is_none()));
    }

    #[test]
    fn looking_up_one_chosen_edition_cannot_make_its_title_unique() {
        let mut books: Vec<_> = (0..51)
            .map(|i| reference(&format!("book{i}"), "Copper Estuary", "Vale", 2025))
            .collect();
        let chosen = reference("early", "Copper Estuary", "Vale", 1990);
        let item = chosen.id.clone();
        books.push(chosen);
        let index = build_index(books);
        let mut content = SearchContent::default();
        content.add_highlight(item.clone(), "Copper Estuary near marigold", "", Some("42"), true);
        let find = |words: &str, scope| {
            let query = ParsedQuery::parse(words, &|| false).unwrap();
            let options = SearchOptions {
                content: Some(&content),
                ..Default::default()
            };
            index.search_parsed(&query, 50, scope, options, &|| false).unwrap().0
        };
        let first = find("copper estuary", SearchScope::default());
        assert_eq!(first.len(), 50);
        assert!(first.iter().all(|hit| hit.item.object.id() != &item));
        let only = HashSet::from([&item]);
        let scope = SearchScope {
            items: Some(&only),
            ..Default::default()
        };
        for (query, expected) in [("copper estuary", None), ("marigold", Some("42"))] {
            let hits = find(query, scope);
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].item.object.id(), &item);
            let pages = hits[0].highlight.as_ref().unwrap();
            assert_eq!(pages.known, ["42"]);
            assert_eq!(pages.certain.as_deref(), expected);
        }
    }

    #[test]
    fn limiting_a_search_to_a_library_cannot_make_a_title_unique() {
        let book = reference("first", "Copper Estuary", "Vale", 2024);
        let mut other = reference("second", "Copper Estuary", "Fen", 2025);
        other.id.library = library_id("other");
        let mut content = SearchContent::default();
        content.add_highlight(book.id.clone(), "Copper Estuary", "", Some("42"), true);
        content.add_highlight(other.id.clone(), "Copper Estuary", "", Some("57"), true);
        let index = build_index(vec![book, other]);
        let libraries = [library_id("t")];
        let scope = SearchScope {
            libraries: Some(&libraries),
            items: None,
        };
        let options = SearchOptions {
            content: Some(&content),
            ..Default::default()
        };
        let query = ParsedQuery::parse("copper estuary", &|| false).unwrap();
        let (hits, _) = index.search_parsed(&query, 10, scope, options, &|| false).unwrap();
        assert_eq!(hits.len(), 1);
        let pages = hits[0].highlight.as_ref().unwrap();
        assert_eq!(pages.known, ["42"]);
        assert!(pages.certain.is_none());
    }

    #[test]
    fn the_first_author_and_the_closer_word_lead_equal_matches() {
        let mut shared = reference("fen", "The sound in Lanterna invicta songs", "Fen", 2021);
        let authors = json!([{"family": "Fen"}, {"family": "Vale"}]);
        shared.csl.insert("author".into(), authors);
        let own = reference("vale", "Lanterns on the northern quay", "Vale", 2020);
        let index = build_index(vec![shared, own]);
        let keys = |query: &str| -> Vec<_> {
            let found = index.search(query, 10, None, &|| false).unwrap_or_default();
            found.iter().map(|hit| hit.item.object.id().key.clone()).collect()
        };
        for query in ["vale lantern", "vale", "lantern"] {
            assert_eq!(keys(query), ["vale", "fen"], "{query}");
        }
        assert_eq!(
            keys("lanter"),
            ["fen", "vale"],
            "nothing tells them apart, so the newer leads"
        );
    }

    #[test]
    fn removing_an_attachment_also_removes_its_excerpt_and_rebases_the_remaining_words() {
        let id = reference("reef", "An invented coast", "Vale", 2026).id;
        let mut content = SearchContent::default();
        for (key, text) in [
            ("first", "Écume at low tide."),
            ("gone", "Hidden in the reeds."),
            ("last", "Gannets nest here."),
            ("gone", "Another hidden sentence."),
        ] {
            content.add_pdf(id.clone(), key, &[text], Some(1), None);
        }
        content.remove_attachment(&id, "gone");
        let doc = content.document(&id).unwrap();
        let words = doc.words(MatchField::Attachment).unwrap();
        assert!(!words.folded().contains("hidden"));
        for (word, key) in [("tide", "first"), ("gannets", "last")] {
            let at = words.folded().find(word).unwrap();
            assert_eq!(doc.source(at).as_ref(), key);
            let (excerpt, source) = words.around(at);
            assert_eq!(source.unwrap().0.as_ref(), key);
            assert!(excerpt.to_lowercase().contains(word));
            assert!(!excerpt.to_lowercase().contains("hidden"));
        }
    }

    #[test]
    fn an_exact_passage_needs_one_pdf_page_and_keeps_its_source() {
        let paper = reference("coast", "Invented coast", "Vale", 2026);
        let id = paper.id.clone();
        let index = build_index(vec![paper]);
        for continuous in [false, true] {
            let mut content = SearchContent::default();
            let pages = ["Amber", "", "Nesting gulls shelter from winter storms."];
            let text = pages.join("\u{c}");
            content.add_other_attachment(id.clone(), "notes", "Nesting gulls shelter from winter storms.");
            content.add_pdf(id.clone(), "first", &["Shale"], Some(1), None);
            content.add_pdf(id.clone(), "second", &pages, Some(1), continuous.then_some(&text));
            let find = |query| index.passage(query, &id, &content, &|| false);
            let passage = find("nesting gulls shelter from winter storms").unwrap();
            assert_eq!(passage.source, Some((pdf_key(&id, "second"), Some(3))));
            for split in ["shale amber", "amber nesting"] {
                assert!(find(split).is_none());
                let parsed = ParsedQuery::parse(split, &|| false).unwrap();
                let fields = [MatchField::Attachment];
                assert!(index.said(&parsed, [(&id, &fields[..])], Some(&content), &|| false)[0].is_none());
            }
        }
    }

    #[test]
    fn closest_passages_need_shared_words_in_one_window_and_an_attachment_grant() {
        let paper = reference("reef", "An invented coast", "Vale", 2026);
        let id = paper.id.clone();
        let other = reference("fish", "Fish", "Lee", 2024);
        let mut pdf = SearchContent::default();
        pdf.add_pdf(
            id.clone(),
            "supplement",
            &[
                "A study of tides and the shore at high water.",
                "On the coast. Nesting gulls shelter from\nwinter storms. A dry day.",
                "References\nOrchids bloom among forest palms.",
            ],
            Some(1),
            None,
        );
        pdf.add_attachment(other.id.clone(), &format!("Gulls. {} Winter.", "Fish. ".repeat(180)));
        let index = build_index(vec![paper, other]);
        let find = |words: &str, access: TextAccess<'_>| {
            let query = PassageQuery::new(words, false).unwrap();
            index
                .closest_passages(&query, &pdf, SearchScope::default(), access, &|| false)
                .unwrap()
        };
        let query = "The gull nests were sheltered during the winter gales";
        let found = find(query, TextAccess::Local);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].item, id);
        assert_eq!(found[0].near_page, Some(2));
        assert_eq!(found[0].attachment.as_ref(), "supplement");
        assert_eq!(found[0].sentence, "Nesting gulls shelter from winter storms.");
        assert!(find(query, TextAccess::Agent(&BTreeSet::new())).is_empty());
        assert_eq!(find(query, TextAccess::Agent(&BTreeSet::from([id.library]))).len(), 1);
        for words in [
            "Can distant galaxies contain frozen helium clouds",
            "Winter storms in distant galaxies produce helium clouds",
            "Orchids bloom among forest palms",
            "Fish fish fish blue red",
        ] {
            assert!(find(words, TextAccess::Local).is_empty(), "{words}");
        }
        assert!(
            index
                .closest_passages(
                    &PassageQuery::new(query, false).unwrap(),
                    &pdf,
                    Default::default(),
                    TextAccess::Local,
                    &|| true
                )
                .is_none()
        );
    }

    #[test]
    fn rare_passage_words_outweigh_a_long_paraphrase_but_common_words_do_not() {
        let mut content = SearchContent::default();
        let mut papers = Vec::new();
        for i in 0..10 {
            let paper = reference(&format!("paper{i}"), "A field report", "Vale", 2026);
            let line = if i == 0 {
                "Field notes on measuring glaciers."
            } else {
                "Field notes on daily life."
            };
            content.add_attachment(paper.id.clone(), line);
            papers.push(paper);
        }
        let index = build_index(papers);
        let find = |words| {
            index
                .closest_passages(
                    &PassageQuery::new(words, false).unwrap(),
                    &content,
                    Default::default(),
                    TextAccess::Local,
                    &|| false,
                )
                .unwrap()
        };
        // Two rare stems still aren't enough evidence for a long query.
        assert!(find("Researchers measured glacier retreat using photographs taken annually").is_empty());
        let found = find("Researchers measured glacier retreat");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].sentence, "Field notes on measuring glaciers.");
        assert!(find("daily field notes").is_empty());
    }

    #[test]
    fn passage_queries_are_plain_words_only() {
        let plain = |text, guesses| PassageQuery::new(text, guesses).is_some();
        for words in [
            "@gull-winter-storm",
            "10.1234/gull.winter.storm",
            "https://example.org/gull-winter",
            "gull winter storm, p. 7",
            "gull winter storm 72",
            "gull winter storm y:2001",
            "gull winter \"storm\"",
            ">gull winter storm",
            "the gull in the winter",
            "el invierno en la costa",
            "東京 の 海 と 冬",
            "الشتاء في البحر ไทย",
        ] {
            assert!(!plain(words, false), "{words}");
        }
        assert!(plain("gulls in winter storms", false));
        assert!(!plain("gulls in winter storms", true));
        assert!(plain("the gulls flew away during the winter storms", true));
    }

    #[test]
    fn passage_words_must_survive_on_the_same_printed_sentence() {
        let paper = reference("coast", "Invented coast", "Vale", 2026);
        let id = paper.id.clone();
        let index = build_index(vec![paper]);
        let find = |query: &str, pages: &[&str]| {
            let mut content = SearchContent::default();
            let text = pages.join("\u{c}");
            content.add_pdf(id.clone(), "second", pages, Some(1), Some(&text));
            index
                .closest_passages(
                    &PassageQuery::new(query, false).unwrap(),
                    &content,
                    Default::default(),
                    TextAccess::Local,
                    &|| false,
                )
                .unwrap()
        };
        assert!(find("art artery cobalt nebula quartz", &["An artery was examined."]).is_empty());
        assert!(find("studies studio quartz", &["A student in the studio."]).is_empty());
        assert!(find("winter storm quartz", &["It was winter. A storm came."]).is_empty());
        let sentence = "J. Vale et al. found running studies in sheltered bays.";
        assert_eq!(
            find("study run shelter", &[&sentence.replace("J. ", "J.\n")])[0].sentence,
            sentence
        );
        assert!(
            find(
                "winter storms quartz",
                &["WINTER STORMS\nBlue.", "WINTER STORMS\nGreen."]
            )
            .is_empty()
        );
        let long = format!("{}shal-\nlow ridges in water.", "Invented words ".repeat(20));
        let got = find("shallow ridges quartz", &[&long]);
        assert!(got[0].sentence.contains("shallow ridges"));
        assert!(got[0].sentence.starts_with('…'));
        for heading in [
            "References",
            "Referencias",
            "Bibliographie",
            "Literaturverzeichnis",
            "Referências",
            "المراجع",
        ] {
            let body = format!("{} {heading} Winter storms.", "A quiet day. ".repeat(18));
            assert!(find("winter storms quartz", &[&body]).is_empty(), "{heading}");
        }
        assert_eq!(
            find(
                "winter storm quartz",
                &["References are discussed. Winter storms happen."]
            )[0]
            .sentence,
            "Winter storms happen."
        );
        assert_eq!(
            find("estudios marinos de invierno", &["Estudios marinos en las islas."]).len(),
            1
        );
        assert_eq!(find("عواصف الشتاء الساحل", &["عَوَاصِف الشتاء."]).len(), 1);
    }

    #[test]
    #[ignore = "measure in a release build with output enabled"]
    fn time_closest_passages() {
        let query = PassageQuery::new(
            "Gulls sheltered in the harbour when the winter storms reached shore",
            false,
        )
        .unwrap();
        for references in [1500, 20000] {
            let records: Vec<_> = (0..references)
                .map(|n| reference(&format!("paper{n}"), "Coastal birds", "Vale", 2026))
                .collect();
            let mut content = SearchContent::default();
            let pages: Vec<_> = (0..10)
                .map(|n| {
                    format!(
                        "{n} {}",
                        "The winter gulls sheltered near the empty fishing boats. ".repeat(99)
                            + "Winter gulls sheltered near the empty fishing boats."
                    )
                })
                .collect();
            let pages: Vec<_> = pages.iter().map(String::as_str).collect();
            let mut admitted = 0;
            for record in records.iter().take(1000) {
                if !content.add_pdf(record.id.clone(), "paper", &pages, Some(1), None) {
                    break;
                }
                admitted += 1;
            }
            let index = build_index(records);
            let start = std::time::Instant::now();
            let found = index
                .closest_passages(&query, &content, Default::default(), TextAccess::Local, &|| false)
                .unwrap();
            eprintln!(
                "{references} references, {admitted} complete PDFs of 1000 offered (9000 words each): {:?}, {} results",
                start.elapsed(),
                found.len()
            );
        }
    }

    #[test]
    fn a_sentence_copied_from_a_pdf_is_found_with_its_shortest_words() {
        let index = build_index(vec![reference("vale", "Invented atlas", "Vale", 2024)]);
        let id = || ItemRef {
            library: library_id("t"),
            key: "vale".into(),
        };
        let mut pdf = SearchContent::default();
        pdf.add_attachment(
            id(),
            "The archive repeats a difference of 3.4 cm at low water.\n研究用の青い灯台",
        );
        let mut mark = SearchContent::default();
        mark.add_highlight(id(), "The archive repeats a difference of 3.4 cm", "", Some("5"), true);
        mark.add_highlight(id(), "研究用の青い灯台", "", Some("5"), true);
        for content in [&pdf, &mark] {
            let found = |query: &str| {
                let options = SearchOptions {
                    content: Some(content),
                    ..SearchOptions::default()
                };
                let query = ParsedQuery::parse(query, &|| false).unwrap();
                let (hits, _) = index
                    .search_parsed(&query, 10, SearchScope::default(), options, &|| false)
                    .unwrap();
                hits.iter().any(|hit| !hit.partial)
            };
            for query in ["The archive repeats a difference of 3.4 cm", "a difference", "青い灯台"] {
                assert!(found(query), "{query}");
            }
            // A short word counts only whole, and says nothing alone.
            for query in ["difference 5", "difference t", "3", "a difference of 4.3 cm"] {
                assert!(!found(query), "{query}");
            }
        }
    }

    #[test]
    fn excluding_ox_keeps_fox_when_counting_highlight_pages() {
        for title in ["Coastal Atlas", "Maps"] {
            let paper = reference("vale", title, "Vale", 2024);
            let item = paper.id.clone();
            let index = build_index(vec![paper]);
            let query = ParsedQuery::parse("coastal atlas -ox", &|| false).unwrap();
            for (animal, certain) in [("fox", None), ("ox", Some("37"))] {
                let mut content = SearchContent::default();
                content.add_highlight(
                    item.clone(),
                    &format!("Coastal Atlas of the {animal}"),
                    "",
                    Some("12"),
                    true,
                );
                content.add_highlight(item.clone(), "Coastal Atlas of the coast", "", Some("37"), true);
                let options = SearchOptions {
                    content: Some(&content),
                    ..Default::default()
                };
                let (hits, _) = index
                    .search_parsed(&query, 1, SearchScope::default(), options, &|| false)
                    .unwrap();
                let pages = hits[0].highlight.as_ref().unwrap();
                assert_eq!(
                    pages.certain.as_deref(),
                    certain.filter(|_| title == "Maps"),
                    "{title} {animal}"
                );
                if animal == "fox" {
                    assert_eq!(pages.known, ["12", "37"]);
                } else {
                    assert_eq!(pages.known, ["37"]);
                }
            }
        }
    }

    #[test]
    fn long_highlight_lists_keep_reading_order_and_can_stop_mid_paper() {
        use std::cell::Cell;
        let paper = reference("vale", "Coastal atlas", "Vale", 2024);
        let mut content = SearchContent::default();
        for n in (1..=5000).rev().chain([8, 3, 8]) {
            content.add_highlight(
                paper.id.clone(),
                "Coastal atlas of the harbour",
                "",
                Some(&n.to_string()),
                true,
            );
        }
        let index = build_index(vec![paper]);
        for words in ["coastal atlas", "harbour"] {
            let query = ParsedQuery::parse(words, &|| false).unwrap();
            let search = |stop: &dyn Fn() -> bool| {
                let options = SearchOptions {
                    content: Some(&content),
                    ..Default::default()
                };
                index.search_parsed(&query, 1, SearchScope::default(), options, stop)
            };
            let (hits, _) = search(&|| false).unwrap();
            let pages = hits[0].highlight.as_ref().unwrap();
            assert_eq!(pages.known.len(), 5000);
            assert_eq!(pages.known[0], "5000");
            assert_eq!(pages.known[4999], "1");
            assert_eq!(pages.certain, None);

            // One paper and one term. Only a scan inside the list takes this many checks.
            let checks = Cell::new(0);
            assert!(
                search(&|| {
                    checks.set(checks.get() + 1);
                    checks.get() >= 32
                })
                .is_none()
            );
        }
    }

    #[test]
    fn ordinary_pdf_search_joins_line_end_words_before_and_after_a_passage_search() {
        let paper = reference("vale", "Invented atlas", "Vale", 2024);
        let mut content = SearchContent::default();
        content.add_pdf(
            paper.id.clone(),
            "body",
            &["Winter rain-\nfall flooded the marshes."],
            Some(1),
            None,
        );
        let index = build_index(vec![paper]);
        let ordinary = || {
            let options = SearchOptions {
                content: Some(&content),
                ..Default::default()
            };
            let query = ParsedQuery::parse("rainfall", &|| false).unwrap();
            let (hits, _) = index
                .search_parsed(&query, 1, Default::default(), options, &|| false)
                .unwrap();
            assert_eq!(hits[0].matched, [MatchField::Attachment]);
        };
        ordinary();
        let query = PassageQuery::new("winter rainfall flooded marshes", false).unwrap();
        let found = index
            .closest_passages(&query, &content, Default::default(), TextAccess::Local, &|| false)
            .unwrap();
        assert!(found[0].sentence.contains("rainfall"));
        ordinary();
    }

    #[test]
    fn agent_hits_keep_only_the_files_that_supply_the_words() {
        let paper = reference("vale", "Invented atlas", "Vale", 2024);
        let item = paper.id.clone();
        let index = build_index(vec![paper]);
        let mut content = SearchContent::default();
        content.add_pdf(item.clone(), "body", &["Estuary", "Gulls in winter"], Some(1), None);
        content.add_pdf(item.clone(), "extra", &["Dunes near the shore"], Some(1), None);
        content.add_other_attachment(item.clone(), "data", "Harbour counts");
        let libraries = BTreeSet::from([item.library]);
        let files = |words: &str| {
            let query = ParsedQuery::parse(words, &|| false).unwrap();
            let options = SearchOptions {
                content: Some(&content),
                access: TextAccess::Agent(&libraries),
                ..Default::default()
            };
            let (hits, _) = index
                .search_parsed(&query, 1, SearchScope::default(), options, &|| false)
                .unwrap();
            hits[0]
                .attachments
                .iter()
                .map(|key| key.to_string())
                .collect::<BTreeSet<_>>()
        };
        assert!(files("Invented atlas").is_empty());
        assert_eq!(files("atlas gulls winter"), BTreeSet::from(["body".into()]));
        assert_eq!(files("dunes shore"), BTreeSet::from(["extra".into()]));
        assert_eq!(files("gulls dunes"), BTreeSet::from(["body".into(), "extra".into()]));
        assert_eq!(files("harbour counts"), BTreeSet::from(["data".into()]));
    }

    #[test]
    fn title_hits_keep_their_rank_and_get_only_pages_matching_all_the_words() {
        let paper = reference("vale", "Invented atlas", "Vale", 2024);
        let item = paper.id.clone();
        let index = build_index(vec![paper]);
        let mut content = SearchContent::default();
        let libraries = BTreeSet::from([item.library.clone()]);
        let find = |words: &str, content: &SearchContent, access| {
            let query = ParsedQuery::parse(words, &|| false).unwrap();
            let options = SearchOptions {
                content: Some(content),
                access,
                ..Default::default()
            };
            let (hits, total) = index
                .search_parsed(&query, 1, SearchScope::default(), options, &|| false)
                .unwrap();
            assert_eq!((hits.len(), total), (1, 1));
            assert!(hits[0].matched.contains(&MatchField::Title));
            (hits[0].score, hits[0].highlight.clone())
        };
        let words = "invented atlas";
        let plain = find(words, &content, TextAccess::Local);
        content.add_highlight(item.clone(), "An invented map", "", Some("12"), true);
        assert_eq!(find(words, &content, TextAccess::Local), plain);
        content.add_highlight(item.clone(), "The invented atlas", "", Some("42"), true);
        let (score, pages) = find(words, &content, TextAccess::Local);
        assert_eq!(score, plain.0);
        let pages = pages.unwrap();
        assert_eq!(pages.known, ["42"]);
        assert_eq!(pages.certain.as_deref(), Some("42"));
        assert_eq!(find(words, &content, TextAccess::Agent(&libraries)), plain);
        content.add_highlight(item, "Another map", "Invented atlas", Some("57"), true);
        for query in [words, r#""invented atlas""#] {
            let pages = find(query, &content, TextAccess::Local).1.unwrap();
            assert_eq!(pages.known, ["42", "57"]);
            assert_eq!(pages.certain, None);
        }
    }

    #[test]
    fn a_paper_found_by_what_it_says_gives_the_text_around_the_words() {
        let mut vale = reference("vale", "Invented atlas", "Vale", 2024);
        let text = "Two harbours. <i>Pewter</i> gulls nest late for the HIV p53 trial.";
        vale.csl.insert("abstract".into(), json!(text));
        let index = build_index(vec![vale]);
        let id = || ItemRef {
            library: library_id("t"),
            key: "vale".into(),
        };
        let filler = "An invented line about other harbours. ".repeat(400);
        let mut content = SearchContent::default();
        content.add_note(id(), "<p>Ask Marsh about the <b>Tin</b> kettle.</p>");
        content.add_highlight(id(), "Zinc roofs hum", "", Some("5"), true);
        content.add_highlight(id(), "Zinc roofs, old and new, sing.", "Use it!", Some("9"), true);
        // Pages one after the other, with the words of the search far apart, near and side by side.
        content.add_attachment(id(), &format!("Shallow {filler} ridges"));
        content.add_attachment(id(), &format!("{filler}In SHÁLLOW water, the ridges form. {filler}"));
        content.add_attachment(id(), &format!("{filler}Here “shallow\nridges” last."));
        content.add_attachment(id(), &format!("Cobalt {filler} umbra"));
        let said = |query: &str| {
            let options = SearchOptions {
                content: Some(&content),
                ..SearchOptions::default()
            };
            let query = ParsedQuery::parse(query, &|| false).unwrap();
            let (hits, _) = index
                .search_parsed(&query, 10, SearchScope::default(), options, &|| false)
                .unwrap();
            assert_eq!(hits.len(), 1);
            let found = hits.iter().map(|hit| (hit.item.object.id(), &hit.matched[..]));
            let said = index.said(&query, found, Some(&content), &|| false).remove(0)?;
            assert!(said.text.len() < 4000, "only what is around the words is read");
            let piece =
                |at: &std::ops::Range<usize>| said.text.chars().skip(at.start).take(at.len()).collect::<String>();
            Some(said.place.found.iter().map(piece).collect::<Vec<_>>().join("+"))
        };
        for (query, words) in [
            ("shallow ridges", Some("shallow\nridges")),
            // The closest the words are anywhere.
            ("ridges shallow", Some("shallow+ridges")),
            ("water shallow", Some("SHÁLLOW+water")),
            // The author's name is not looked for.
            ("vale umbra", Some("umbra")),
            ("pewter gulls", Some("Pewter gulls")),
            ("tin kettle", Some("Tin kettle")),
            ("zinc sing", Some("Zinc+sing")),
            ("zinc use", Some("Zinc+Use")),
            // Too far apart to be one thought, or in the title.
            ("cobalt umbra", None),
            ("atlas", None),
            // Words that are everywhere say nothing about this paper. A short name does.
            ("the atlas", None),
            ("for", None),
            ("HIV", Some("HIV")),
            ("atlas p53", Some("p53")),
        ] {
            assert_eq!(said(query).as_deref(), words, "{query}");
        }
    }

    #[test]
    fn a_highlight_gives_a_page_only_when_no_other_is_possible() {
        let index = build_index(vec![
            reference("vale", "Invented atlas", "Vale", 2024),
            reference("fen", "Invented bridges", "Fen", 2025),
            reference("moor", "A catalogue of the silver compass", "Moor", 2023),
        ]);
        let of = |key: &str| ItemRef {
            library: library_id("t"),
            key: key.into(),
        };
        let mut content = SearchContent::default();
        for (text, comment, page) in [
            ("Brass lantern in the harbour", "", Some("12")),
            ("Copper kettle in the harbour", "my key claim", Some("37")),
            ("Unnumbered weir", "", None),
            ("Weir at dawn", "", Some("xxiv")),
            ("研究用の青い灯台", "", Some("5")),
        ] {
            content.add_highlight(of("vale"), text, comment, page, true);
        }
        content.add_highlight(of("fen"), "Copper kettle", "", Some("9"), true);
        content.add_highlight(of("moor"), "The silver compass points south", "", Some("44"), true);
        let search = |content: &SearchContent, query: &str, access| {
            let options = SearchOptions {
                content: Some(content),
                access,
                ..SearchOptions::default()
            };
            let query = ParsedQuery::parse(query, &|| false);
            let found = query.and_then(|query| {
                let (hits, _) = index.search_parsed(&query, 10, SearchScope::default(), options, &|| false)?;
                let hits = hits.into_iter().filter(|hit| !hit.partial);
                let pages = hits.map(|hit| (hit.item.object.id().key.clone(), hit.highlight.unwrap_or_default()));
                Some(pages.collect::<Vec<_>>())
            });
            found.unwrap_or_else(|| panic!("stopped"))
        };
        let hit = |key: &str, known: &[&str], certain: Option<&str>| {
            let pages = HighlightPages {
                known: known.iter().map(|&page| page.to_owned()).collect(),
                certain: certain.map(str::to_owned),
            };
            (key.to_owned(), pages)
        };
        for (query, expected) in [
            ("brass lantern", vec![hit("vale", &["12"], Some("12"))]),
            ("lantern harb", vec![hit("vale", &["12"], Some("12"))]),
            ("atlas harbour", vec![hit("vale", &["12", "37"], None)]),
            ("claim kettle", vec![hit("vale", &["37"], Some("37"))]),
            ("copper vale", vec![hit("vale", &["37"], Some("37"))]),
            (
                "copper",
                vec![hit("fen", &["9"], Some("9")), hit("vale", &["37"], Some("37"))],
            ),
            // One word from each highlight is no match.
            ("brass kettle", vec![]),
            ("dawn", vec![hit("vale", &["xxiv"], Some("xxiv"))]),
            // One of the two has no page number.
            ("weir", vec![hit("vale", &["xxiv"], None)]),
            ("harbour -brass", vec![hit("vale", &["37"], Some("37"))]),
            ("青い灯台", vec![hit("vale", &["5"], Some("5"))]),
            // Found by its title, whatever is marked in it.
            ("invented atlas", vec![hit("vale", &[], None)]),
            // The title has the words too: the page is named, never certain.
            ("silver compass", vec![hit("moor", &["44"], None)]),
            ("compass moor silver", vec![hit("moor", &["44"], None)]),
            // One word, or words that only the title has, name no page.
            ("compass", vec![hit("moor", &[], None)]),
            ("silver compass catalogue", vec![hit("moor", &[], None)]),
        ] {
            assert_eq!(search(&content, query, TextAccess::Local), expected, "{query}");
        }
        let all = BTreeSet::from([library_id("t")]);
        for query in ["brass lantern", "copper vale"] {
            assert!(search(&content, query, TextAccess::Agent(&all)).is_empty(), "{query}");
        }
        assert_eq!(
            search(&content, "silver compass", TextAccess::Agent(&all)),
            [hit("moor", &[], None)]
        );
        // A highlight that could not be read whole could match on another page.
        content.add_highlight(of("vale"), "", "", Some("80"), false);
        assert_eq!(
            search(&content, "brass lantern", TextAccess::Local),
            [hit("vale", &["12"], None)]
        );
    }

    #[test]
    fn source_scopes_filter_before_limits_for_words_unicode_and_identifiers() {
        let mut first = reference("same", "García 研究", "Example", 2026);
        first.id.library = library_id("zotero:user");
        for (name, value) in [
            ("DOI", json!("10.1000/scope")),
            ("ISBN", json!("0-306-40615-2")),
            ("PMID", json!("12345")),
        ] {
            first.csl.insert(name.into(), value);
        }
        first.identifiers.push(Identifier::new("arxiv", "2101.00001".into()));
        let mut refs = vec![first];
        for n in 0..3 {
            let mut r = refs[0].clone();
            r.id.library = library_id("zotero:group:7");
            r.id.key = format!("group{n}");
            r.csl.insert("issued".into(), json!({"date-parts": [[2020 + n]]}));
            refs.push(r);
        }
        let owned = build_index(refs.clone());
        let group = vec![library_id("zotero:group:7")];
        let all = vec![library_id("zotero:user"), library_id("zotero:group:7")];
        for query in [
            "garcia",
            "研究",
            "10.1000/scope",
            "978-0-306-40615-7",
            "PMID:12345",
            "arXiv:2101.00001",
        ] {
            for scope in [
                None,
                Some(all.as_slice()),
                Some(group.as_slice()),
                Some(&[]),
                Some(&[library_id("missing")][..]),
            ] {
                let expected: Vec<_> = owned
                    .search(query, 10, None, &|| false)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|h| scope.is_none_or(|s| s.contains(&h.item.object.id().library)))
                    .take(2)
                    .map(|h| h.item.object.id().clone())
                    .collect();
                let hits = owned.search(query, 2, scope, &|| false).unwrap_or_default();
                assert_eq!(
                    hits.iter().map(|h| h.item.object.id().clone()).collect::<Vec<_>>(),
                    expected
                );
            }
            assert!(
                owned
                    .search(query, 0, Some(&group), &|| false)
                    .unwrap_or_default()
                    .is_empty()
            );
            assert!(owned.search(query, 2, Some(&group), &|| true).is_none());
        }
        assert!(
            owned
                .search("", 2, Some(&group), &|| false)
                .unwrap_or_default()
                .is_empty()
        );
        // An identifier outside this scope must not suppress an ordinary match inside it.
        let mut fallback = reference("fallback", "10.1000/scope", "Example", 2020);
        fallback.id.library = library_id("file");
        refs.push(fallback);
        let owned = build_index(refs);
        let hits = owned
            .search("10.1000/scope", 1, Some(&[library_id("file")]), &|| false)
            .unwrap_or_default();
        assert_eq!(hits[0].item.object.id().key, "fallback");
        assert_eq!(hits[0].matched, [MatchField::Title]);
    }

    #[test]
    fn exact_key_ranks_first_and_year_matches_whole_number() {
        let refs = [
            reference("smith2020", "On smith2020 data", "Other", 2019),
            reference("smith2020x", "Unrelated", "Smith", 2020),
        ];
        let index = build_index(refs.into());
        assert_eq!(
            index.search("smith2020", 10, None, &|| false).unwrap_or_default()[0]
                .item
                .object
                .id()
                .key,
            "smith2020"
        );
        assert!(
            index
                .search("202", 10, None, &|| false)
                .unwrap_or_default()
                .iter()
                .all(|h| !h.matched.contains(&MatchField::Year))
        );
    }

    #[test]
    fn a_stopped_search_returns_nothing_and_limits_keep_the_best() {
        let refs: Vec<_> = (0..10_000)
            .map(|n| reference(&format!("k{n}"), "Sleep study", "Smith", 2000 + (n % 20)))
            .collect();
        let index = build_index(refs);
        assert!(index.search("sleep", 10, None, &|| true).is_none());
        assert!(index.search("sleep", 0, None, &|| false).unwrap_or_default().is_empty());
        let top = index.search("sleep", 5, None, &|| false).unwrap_or_default();
        let all = index.search("sleep", 10_000, None, &|| false).unwrap_or_default();
        assert_eq!(all.len(), 10_000);
        let ids = |hits: &[RecordHit<'_>]| hits.iter().map(|h| h.item.object.id().clone()).collect::<Vec<_>>();
        assert_eq!(ids(&top), ids(&all[..5]));
        assert_eq!(top[0].matched, [MatchField::Title]);
    }

    #[test]
    fn word_start_matches_score_higher_than_inner_matches() {
        let refs = [
            reference("a", "Insomnia", "X", 2020),
            reference("b", "The somnia", "Y", 2020),
        ];
        let index = build_index(refs.into());
        let hits = index.search("somnia", 10, None, &|| false).unwrap_or_default();
        assert_eq!(hits[0].item.object.id().key, "b");
        assert_eq!(hits[0].score, 4 * hits[1].score);
    }

    #[test]
    fn a_word_inside_a_title_word_never_outranks_a_keyword() {
        let mut keyword = reference("a", "Arctic drift", "X", 2020);
        keyword.csl.insert("keyword".into(), json!("seals"));
        let refs = [reference("b", "Research", "Y", 2020), keyword];
        let index = build_index(refs.into());
        assert_eq!(keys(&index, "sea", 10), ["a", "b"]);
    }

    #[test]
    fn a_pasted_identifier_finds_the_record_that_carries_it() {
        let mut doi = reference("doi1", "Sleep", "Example", 2020);
        doi.csl.insert("DOI".into(), json!("10.1000/ABC.1"));
        let mut isbn = reference("isbn1", "Memory", "Example", 2019);
        isbn.csl.insert("ISBN".into(), json!("0-306-40615-2"));
        let mut arxiv = reference("arx", "Dreams", "Example", 2021);
        arxiv
            .csl
            .insert("URL".into(), json!("https://arxiv.org/abs/2101.00001v2"));
        let mut pmid = reference("pm", "Naps", "Example", 2022);
        pmid.csl
            .insert("URL".into(), json!("https://pubmed.ncbi.nlm.nih.gov/12345/"));
        let mut old = reference("old", "Strings", "Example", 1997);
        old.identifiers.push(Identifier::new("arxiv", "hep-th/9711200".into()));
        let refs = vec![
            doi,
            isbn,
            arxiv,
            pmid,
            old,
            reference("other", "Mentions 10.1000/abc.1 in passing", "Example", 2023),
        ];
        let owned = build_index(refs);
        for (query, key, field) in [
            ("https://doi.org/10.1000/abc.1", "doi1", MatchField::Doi),
            ("978-0-306-40615-7", "isbn1", MatchField::Identifier),
            ("arXiv:2101.00001", "arx", MatchField::Identifier),
            ("PMID:12345", "pm", MatchField::Identifier),
            ("hep-th/9711200", "old", MatchField::Identifier),
            ("arXiv:hep-th/9711200", "old", MatchField::Identifier),
            ("https://arxiv.org/abs/hep-th/9711200", "old", MatchField::Identifier),
        ] {
            let hits = owned.search(query, 10, None, &|| false).unwrap_or_default();
            assert_eq!(hits.len(), 1, "{query}");
            assert_eq!(hits[0].item.object.id().key, key, "{query}");
            assert_eq!(hits[0].matched, [field], "{query}");
        }
        // An identifier nobody carries falls back to ordinary search.
        assert_eq!(
            owned
                .search("10.1000/zzz", 10, None, &|| false)
                .unwrap_or_default()
                .len(),
            0
        );
        assert_eq!(
            owned.search("passing", 10, None, &|| false).unwrap_or_default()[0]
                .item
                .object
                .id()
                .key,
            "other"
        );
    }

    /// A small synthetic library for the forgiving-search rules below.
    fn library() -> SnapshotIndex {
        let mut refs = vec![
            reference("smith2020", "Sleep and memory consolidation", "Smith", 2020),
            reference("smyth2019", "Dreams in the laboratory", "Smyth", 2019),
            reference("major2018", "A major review", "Ali", 2018),
            reference("li2021", "Neuroscience of attention", "Li", 2021),
            reference("lily2017", "Gardens", "Lily", 2017),
            reference("trial2016", "A randomised trial", "Jones", 2016),
            reference("trail2015", "The mountain trail", "Brown", 2015),
            reference("orwell1949", "1984", "Orwell", 1949),
            reference("tolkien1954", "The fellowship", "Tolkien", 1954),
            reference("yamada2022", "研究", "山田 太郎", 2022),
            reference("plain2014", "Unrelated title", "Plain", 2014),
        ];
        refs[0].csl.insert(
            "author".into(),
            json!([{"family":"Smith","given":"John"},{"family":"Jones","given":"Ann"}]),
        );
        refs[0].csl.insert("keyword".into(), json!("sleep, memory"));
        refs[0]
            .csl
            .insert("container-title".into(), json!("Journal of Sleep Research"));
        refs[0].csl.insert("container-title-short".into(), json!("J Sleep Res"));
        refs[1].csl.insert("keyword".into(), json!("sleepiness"));
        refs[8]
            .csl
            .insert("author".into(), json!([{"family":"Tolkien","given":"J. R. R."}]));
        refs[9].csl.insert("author".into(), json!([{"literal":"山田 太郎"}]));
        refs[10]
            .csl
            .insert("abstract".into(), json!("A study of sleep and memory in rats"));
        build_index(refs)
    }

    fn keys(index: &SnapshotIndex, query: &str, limit: usize) -> Vec<String> {
        index
            .search(query, limit, None, &|| false)
            .unwrap_or_default()
            .iter()
            .map(|hit| hit.item.object.id().key.clone())
            .collect()
    }

    #[test]
    fn one_typo_is_forgiven_after_every_exact_match() {
        let index = library();
        // Completed words: one letter swapped, changed, missing or extra.
        for query in ["smtih ", "smiht ", "smitj ", "smithh ", "consolidaton "] {
            assert_eq!(keys(&index, query, 10), ["smith2020"], "{query:?}");
            assert!(
                index.search(query, 10, None, &|| false).unwrap_or_default()[0].typo,
                "{query:?}"
            );
        }
        // A word still being typed may be a misspelt start of a word.
        assert_eq!(keys(&index, "nueros", 10), ["li2021"]);
        assert!(keys(&index, "nueros ", 10).is_empty());
        // Exact matches come first; a close match only follows them.
        assert_eq!(keys(&index, "trial ", 10), ["trial2016", "trail2015"]);
        assert_eq!(keys(&index, "trial ", 1), ["trial2016"]);
        assert!(!index.search("trial ", 1, None, &|| false).unwrap_or_default()[0].typo);
        assert_eq!(keys(&index, "smith ", 10), ["smith2020", "smyth2019"]);
    }

    #[test]
    fn each_word_may_carry_its_own_typo() {
        let index = library();
        // Two misspelt words find the record holding both, as each alone would.
        for query in [
            "smtih slepe ",
            "slepe smtih ",
            "smtih slepe 2020 ",
            "consolidaton memroy ",
        ] {
            let hits = index.search(query, 10, None, &|| false).unwrap_or_default();
            assert_eq!(keys(&index, query, 10), ["smith2020"], "{query:?}");
            assert!(hits[0].typo && !hits[0].partial, "{query:?}");
        }
        // Every word must still match: a record with only one of them is no match.
        assert!(keys(&index, "smtih gardnes ", 10).is_empty());
        assert!(keys(&index, "smtih slepe 2019 ", 10).is_empty());
    }

    #[test]
    fn typos_are_not_forgiven_where_they_would_mislead() {
        let index = library();
        // The first letter must be right.
        assert!(keys(&index, "msith ", 10).is_empty());
        // Short words, years and numbers are never guessed.
        assert!(keys(&index, "smih ", 10).is_empty());
        assert!(keys(&index, "lyli ", 10).is_empty());
        assert_eq!(keys(&index, "2021 ", 10), ["li2021"]);
        assert!(keys(&index, "1985 ", 10).is_empty());
    }

    #[test]
    fn short_terms_match_word_starts_and_initials() {
        let index = library();
        // "j" is an initial, not any word containing a j; "li" is a name or
        // the start of one, not the inside of "Ali".
        assert_eq!(keys(&index, "j smith", 10), ["smith2020"]);
        assert_eq!(keys(&index, "li", 10), ["li2021", "lily2017"]);
        assert!(!keys(&index, "ali", 10).contains(&"li2021".to_string()));
        assert_eq!(keys(&index, "jrr tolkien", 10), ["tolkien1954"]);
        assert_eq!(keys(&index, "j r r tolkien", 10), ["tolkien1954"]);
        // Chinese, Japanese and Korean have no spaces between words.
        assert_eq!(keys(&index, "山田太郎", 10), ["yamada2022"]);
        assert_eq!(keys(&index, "田", 10), ["yamada2022"]);
    }

    #[test]
    fn citation_like_queries_ignore_et_al_and_and() {
        let index = library();
        assert_eq!(keys(&index, "Smith et al., 2020", 10)[0], "smith2020");
        assert_eq!(keys(&index, "smith and jones", 10), ["smith2020"]);
        // A bare number is searched everywhere, not only as a year.
        assert_eq!(keys(&index, "1984", 10), ["orwell1949"]);
        assert_eq!(keys(&index, "smith 2020", 10), ["smith2020"]);
    }

    #[test]
    fn field_hints_limit_terms_to_one_field() {
        let index = library();
        assert_eq!(
            keys(&index, "a:jones", 10),
            ["trial2016", "smith2020"],
            "the first author leads"
        );
        assert!(keys(&index, "t:jones", 10).is_empty());
        assert_eq!(keys(&index, "t:trial", 10), ["trial2016", "trail2015"]);
        assert_eq!(keys(&index, "j:sleep", 10), ["smith2020"]);
        assert_eq!(keys(&index, "j:res", 10), ["smith2020"], "journal abbreviation");
        assert_eq!(keys(&index, "y:2019-2020", 10), ["smith2020", "smyth2019"]);
        assert_eq!(keys(&index, "y:-1950", 10), ["orwell1949"]);
        assert_eq!(keys(&index, "y:2015-", 10).len(), 8);
        assert_eq!(keys(&index, "y:194", 10), ["orwell1949"], "a year still being typed");
        assert_eq!(
            keys(&index, "smith y:2020,", 10),
            ["smith2020"],
            "before a typed locator"
        );
        assert!(keys(&index, "smith y:2018", 10).is_empty());
        // A tag is a whole word once typed out, and its start while typing.
        assert_eq!(keys(&index, "#sleep ", 10), ["smith2020"]);
        assert_eq!(keys(&index, "#sleep", 10), ["smith2020", "smyth2019"]);
        // An unfinished hint searches nothing yet; an unknown one is text.
        assert!(keys(&index, "a:", 10).is_empty());
        assert_eq!(keys(&index, "Sleep: and memory", 10)[0], "smith2020");
    }

    #[test]
    fn years_can_be_said_in_words() {
        let this_year = i32::from(jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::UTC).year());
        let index = build_index(vec![
            reference("old", "Tides and lanterns", "Moss", 1990),
            reference("mid", "Lanterns at sea", "Fen", 2014),
            reference("late", "Harbour lanterns", "Vale", 2016),
            reference("now", "Lanterns again", "Quill", this_year),
            reference("named", "Lanterns before 1900", "Okafor", 2001),
        ]);
        let found = |query: &str| {
            let mut found = keys(&index, query, 10);
            found.sort();
            found
        };
        for (query, expected) in [
            ("lanterns since 2015", vec!["late", "now"]),
            ("since 2015 lanterns", vec!["late", "now"]),
            ("lanterns after 2016", vec!["now"]),
            ("lanterns Before 2000", vec!["old"]),
            ("lanterns until 2001", vec!["named", "old"]),
            ("lanterns between 2010 and 2016", vec!["late", "mid"]),
            ("lanterns from 2010 to 2015", vec!["mid"]),
            ("lanterns last 5 years", vec!["now"]),
            // A title that says it is meant too.
            ("lanterns before 1900", vec!["named"]),
        ] {
            assert_eq!(found(query), expected, "{query}");
        }
        assert_eq!(keys(&index, "since 2015", 10).len(), 2);
        // Nothing of that year: the nearest come, and say they are only near.
        let hits = index.search("okafor 2031", 10, None, &|| false).unwrap();
        assert_eq!((hits.len(), hits[0].partial), (1, true));
        assert_eq!(keys(&index, "okafor 2031", 10), ["named"]);
    }

    #[test]
    fn an_f_for_a_ph_is_forgiven_and_the_right_spelling_comes_first() {
        let index = build_index(vec![
            reference("alpha", "Folding with Alphafold", "Moss", 2021),
            reference("typed", "Folding with Alfafold", "Fen", 2001),
        ]);
        assert_eq!(keys(&index, "alfafold", 10), ["typed", "alpha"]);
        assert_eq!(keys(&index, "alphafold ", 10), ["alpha", "typed"]);
        assert_eq!(keys(&index, "alfafo", 10), ["typed", "alpha"], "while typing");
    }

    #[test]
    fn quotes_keep_a_phrase_together() {
        let index = library();
        assert_eq!(keys(&index, "\"memory consolidation\"", 10), ["smith2020"]);
        assert!(keys(&index, "\"consolidation memory\"", 10).is_empty());
        assert_eq!(keys(&index, "t:\"randomised trial\"", 10), ["trial2016"]);
        assert_eq!(keys(&index, "“mountain trail”", 10), ["trail2015"]);
    }

    #[test]
    fn hostile_queries_do_bounded_work_and_typos_poll_cancellation() {
        use std::cell::Cell;
        let index = build_index(
            (0..10)
                .map(|n| reference(&format!("k{n}"), "Title", "Example", 2020))
                .collect(),
        );
        let words: String = (0..9_000u32)
            .map(|n| {
                let letters: String = (0..5)
                    .map(|i| char::from(b'a' + ((n / 26u32.pow(i)) % 26) as u8))
                    .collect();
                format!("q{letters} ")
            })
            .collect();
        let checks = Cell::new(0);
        let stop = || {
            checks.set(checks.get() + 1);
            false
        };
        assert!(
            index
                .search(&words, 20, None, &stop)
                .is_some_and(|hits| hits.is_empty())
        );
        // Parsing polls every 64 words; nothing rescans the index per word.
        assert!(checks.get() < 1_000, "{}", checks.get());

        let alphas = vec!["α"; 50_000].join(" ");
        let index = build_index(vec![reference("greek", &alphas, "Example", 2020)]);
        checks.set(0);
        assert!(
            index
                .search("αβγδε ", 20, None, &stop)
                .is_some_and(|hits| hits.is_empty())
        );
        assert!(checks.get() > 10, "the typo pass polls while it scans");
    }
}

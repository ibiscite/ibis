//! Searchable text acquired separately from the immutable library metadata.
//! Sources feed it off the search thread. Only a chosen sentence can leave
//! this index, and only with the attachment grant.
use super::{MatchField, SearchScope, SnapshotIndex, normalize, push_apart};
use crate::{
    contract::{ItemRef, LibraryId},
    model::reading_text,
};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_MARK_BYTES: usize = 16 * 1024 * 1024;
const MAX_DOCUMENT_BYTES: usize = 2 * 1024 * 1024;
/// How much text goes between two places where the folded text and the text as it reads meet.
const PIECE: usize = 600;
/// How much of the text around a piece is read with it, more than a sentence that is shown whole.
const AROUND: usize = 800;

#[derive(Clone, Default)]
pub struct SearchContent {
    pub generation: u64,
    texts: BTreeMap<ItemRef, Document>,
    bytes: usize,
    printed_bytes: usize,
    marks: BTreeMap<ItemRef, Marks>,
    mark_bytes: usize,
}

/// The highlights of one paper, in reading order. Each is searched alone, so
/// words from two of them never add up to a match.
#[derive(Clone, Default)]
pub(super) struct Marks {
    pub list: Vec<Mark>,
    /// Some highlight, or part of one, is not here.
    pub incomplete: bool,
}

#[derive(Clone)]
pub(super) struct Mark {
    /// The marked words, then the comment, two spaces apart.
    pub text: String,
    /// The same as they read, a line each.
    pub read: String,
    /// The page as the PDF or the person numbers it.
    pub page: Option<String>,
}

impl Mark {
    /// A complete phrase in the marked words alone. Only push_apart puts
    /// two spaces in the normalized text, even when there is only a comment.
    pub(super) fn quotes(&self, phrase: &str) -> bool {
        let text = self.text.split("  ").next().unwrap_or_default();
        let bytes = text.as_bytes();
        text.match_indices(phrase).any(|(at, _)| {
            (at == 0 || bytes[at - 1] == b' ') && bytes.get(at + phrase.len()).is_none_or(|&next| next == b' ')
        })
    }
}

/// The pages of the highlights that match a search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HighlightPages {
    /// Each page once, in reading order; unnumbered ones are left out.
    pub known: Vec<String>,
    /// The page of every match, when no other is possible. A metadata hit
    /// needs a unique full title repeated in the marked words to propose it.
    pub certain: Option<String>,
}

#[derive(Clone, Default)]
pub(super) struct Document {
    notes: Text,
    attachments: Text,
    // End offsets in the folded and readable text, in append order.
    sources: Vec<(usize, usize, Arc<str>)>,
    pdfs: Vec<Arc<PassagePdf>>,
}

/// Text folded for the search, and as it reads, to show a sentence of it.
#[derive(Clone, Default)]
pub(super) struct Text {
    folded: String,
    read: String,
    /// Where each piece begins in both.
    pieces: Vec<(usize, usize)>,
    /// Ends in the readable text. Even unnumbered pages and non-PDF files
    /// separate excerpts. Ordinary search still sees the continuous text.
    sections: Vec<(usize, Option<PdfSource>)>,
}

pub(super) type PdfSource = (Arc<str>, Option<u32>);

impl Text {
    /// Add one text, apart from those before it, as far as there is room for its folded words. The
    /// room it took, and whether all of it is here.
    fn add(&mut self, text: &str, room: usize) -> (usize, bool) {
        let before = self.folded.len();
        let mut apart = "  ";
        let mut rest = text;
        while !rest.is_empty() {
            let from = fit(rest, PIECE.min(rest.len())).len();
            let divides = |c: char| c.is_whitespace() || matches!(c, '。' | '、' | '，');
            // A Zotero page break starts a new excerpt piece but leaves the
            // same single space between words in the ordinary search.
            let end = rest[..from].find('\u{c}').map_or_else(
                || {
                    rest[from..]
                        .char_indices()
                        .find(|(_, c)| divides(*c))
                        .map_or(rest.len(), |(at, c)| from + at + c.len_utf8())
                },
                |at| at + 1,
            );
            let (piece, after) = rest.split_at(end);
            rest = after;
            let folded = normalize(piece);
            if folded.is_empty() {
                self.read.push_str(piece);
                continue;
            }
            let left = (before + room).saturating_sub(self.folded.len() + apart.len());
            let kept = fit(&folded, left.min(folded.len()));
            if kept.is_empty() {
                return (self.folded.len() - before, false);
            }
            self.folded.push_str(apart);
            if apart == "  " {
                self.read.push_str("\n\n");
            }
            self.pieces.push((self.folded.len(), self.read.len()));
            self.folded.push_str(kept);
            self.read.push_str(piece);
            if kept.len() < folded.len() {
                return (self.folded.len() - before, false);
            }
            apart = " ";
        }
        (self.folded.len() - before, true)
    }

    /// The text around the piece that has the folded word at `at`, as it reads.
    pub fn around(&self, at: usize) -> (&str, Option<&PdfSource>) {
        let piece = self
            .pieces
            .partition_point(|(folded, _)| *folded <= at)
            .saturating_sub(1);
        let start = |piece: usize| self.pieces.get(piece).map_or(self.read.len(), |(_, read)| *read);
        let from = fit(&self.read, start(piece).saturating_sub(AROUND)).len();
        let to = fit(&self.read, (start(piece + 1) + AROUND).min(self.read.len())).len();
        let section = self.sections.partition_point(|(end, _)| *end <= start(piece));
        let Some((end, source)) = self.sections.get(section) else {
            return (&self.read[from..to], None);
        };
        let begin = if section == 0 { 0 } else { self.sections[section - 1].0 };
        (&self.read[from.max(begin)..to.min(*end)], source.as_ref())
    }

    pub fn folded(&self) -> &str {
        &self.folded
    }
}

// The indexing worker joins the pages. Publications share the joined
// text and build the sorted stems only on the first passage search.
struct PassagePdf {
    printed_bytes: usize,
    attachment: Arc<str>,
    first: Option<u32>,
    joined: Vec<Arc<str>>,
    pages: std::sync::OnceLock<Vec<Printed>>,
}

#[derive(Clone)]
struct Printed {
    page: Option<u32>,
    text: Arc<str>,
    attachment: Arc<str>,
    folded: Arc<str>,
    // Sorted ranges of stems in the folded text. Built once off the search thread.
    sorted: Arc<[(u32, u32)]>,
}

// Detect repeated lines and the bibliography before joining erases
// physical line breaks. Borrow the full page when nothing was removed.
fn passage_bodies<'a>(pages: &[&'a str]) -> Vec<Cow<'a, str>> {
    let mut bodies = Vec::with_capacity(pages.len());
    let mut headers = BTreeMap::new();
    if pages.len() > 1 {
        for (n, text) in pages.iter().enumerate() {
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let seen = headers.entry(line).or_insert(n);
                if *seen != n {
                    *seen = usize::MAX;
                }
            }
        }
    }
    headers.retain(|_, n| *n == usize::MAX);
    let total = pages.iter().map(|p| p.chars().count()).sum::<usize>();
    let mut offset = 0;
    let mut references = false;
    for &raw in pages {
        if references || raw.is_empty() {
            bodies.push(Cow::Borrowed(""));
            continue;
        }
        let mut body = raw;
        let skip = offset;
        offset += raw.chars().count();
        if offset * 3 >= total * 2 {
            let start = body
                .char_indices()
                .nth((total * 2 / 3).saturating_sub(skip))
                .map_or(body.len(), |(i, _)| i);
            if let Some(end) = references_at(body, start) {
                references = true;
                body = &body[..end];
            }
        }
        if !headers.is_empty() && body.lines().any(|l| headers.contains_key(l.trim())) {
            let clean = body
                .lines()
                .map(|l| if headers.contains_key(l.trim()) { "" } else { l })
                .collect::<Vec<_>>()
                .join("\n");
            bodies.push(Cow::Owned(clean));
        } else {
            bodies.push(Cow::Borrowed(body));
        }
    }
    bodies
}

impl PassagePdf {
    fn prepare(&self) -> Vec<Printed> {
        let mut printed = Vec::new();
        for (n, text) in self.joined.iter().enumerate() {
            let folded = normalize(text);
            if folded.is_empty() {
                continue;
            }
            let mut sorted = Vec::new();
            let mut at = 0;
            for word in folded.split_ascii_whitespace() {
                sorted.push((at as u32, (at + stem(word).len()) as u32));
                at += word.len() + 1;
            }
            sorted.sort_unstable_by_key(|&(a, b)| &folded[a as usize..b as usize]);
            printed.push(Printed {
                attachment: self.attachment.clone(),
                page: self.first.map(|page| page + n as u32),
                text: text.clone(),
                folded: folded.into(),
                sorted: sorted.into(),
            });
        }
        printed
    }
}

impl Printed {
    fn count(&self, term: &str) -> usize {
        let word = |&(a, b): &(u32, u32)| &self.folded[a as usize..b as usize];
        self.sorted.partition_point(|r| word(r) <= term) - self.sorted.partition_point(|r| word(r) < term)
    }
}

impl Document {
    fn pages(&self) -> impl Iterator<Item = &Printed> {
        self.pdfs.iter().flat_map(|pdf| pdf.pages.get_or_init(|| pdf.prepare()))
    }

    pub(super) fn source(&self, at: usize) -> &Arc<str> {
        &self.sources[self.sources.partition_point(|(end, _, _)| *end <= at)].2
    }

    pub fn text(&self, field: MatchField) -> &str {
        self.words(field).map_or("", Text::folded)
    }

    pub fn words(&self, field: MatchField) -> Option<&Text> {
        match field {
            MatchField::Note => Some(&self.notes),
            MatchField::Attachment => Some(&self.attachments),
            _ => None,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub enum TextAccess<'a> {
    #[default]
    Local,
    /// Connected agents cannot search notes or highlights. They can search attachment text
    /// only in libraries whose existing attachment grant allows it.
    Agent(&'a BTreeSet<LibraryId>),
}

impl TextAccess<'_> {
    pub(super) fn notes(self) -> bool {
        matches!(self, Self::Local)
    }

    pub(super) fn permits(self, field: MatchField, library: &LibraryId) -> bool {
        match self {
            Self::Local => true,
            Self::Agent(libraries) => field == MatchField::Attachment && libraries.contains(library),
        }
    }
}

enum Input {
    Note,
    Attachment(Arc<str>),
    Pdf(Arc<str>, Option<u32>),
}

impl SearchContent {
    pub fn add_note(&mut self, parent: ItemRef, text: &str) {
        self.add(parent, Input::Note, &reading_text(text));
    }

    /// Other indexed files participate in normal search but never supply PDF passages.
    pub fn add_other_attachment(&mut self, parent: ItemRef, key: &str, text: &str) -> bool {
        self.add(parent, Input::Attachment(key.into()), text)
    }

    pub fn add_attachment(&mut self, parent: ItemRef, text: &str) -> bool {
        self.add_pdf(parent, "", &[text], None, Some(text))
    }

    pub fn add_page(&mut self, parent: ItemRef, page: u32, text: &str) -> bool {
        self.add_pdf(parent, "", &[text], Some(page), None)
    }

    /// Ordinary search uses Zotero's continuous text or each joined file page.
    pub fn add_pdf(
        &mut self,
        parent: ItemRef,
        attachment: &str,
        pages: &[&str],
        first: Option<u32>,
        continuous: Option<&str>,
    ) -> bool {
        let attachment: Arc<str> = attachment.into();
        let mut complete =
            continuous.is_none_or(|text| self.add(parent.clone(), Input::Pdf(attachment.clone(), first), text));
        let before = self.printed_bytes;
        let mut joined = Vec::with_capacity(pages.len());
        for (&page, body) in pages.iter().zip(passage_bodies(pages)) {
            let ordinary = continuous.is_none().then(|| super::PageWords::new(page).text);
            if let Some(text) = &ordinary {
                let number = first.map(|n| n + joined.len() as u32);
                complete &= self.add(parent.clone(), Input::Pdf(attachment.clone(), number), text);
            }
            if body.is_empty() || self.printed_bytes + body.len() > MAX_BYTES * 2 {
                // Keep physical page numbers even when a page does not fit.
                joined.push(Arc::from(""));
                continue;
            }
            self.printed_bytes += body.len();
            let text = match ordinary {
                Some(text) if body == page => text,
                _ => super::PageWords::new(&body).text,
            };
            joined.push(Arc::<str>::from(text));
        }
        if joined.iter().any(|p| !p.is_empty()) {
            self.texts.entry(parent).or_default().pdfs.push(Arc::new(PassagePdf {
                printed_bytes: self.printed_bytes - before,
                attachment,
                first,
                joined,
                pages: Default::default(),
            }));
        }
        complete
    }

    /// Add a highlight of `parent`, in reading order. `whole` is false when some of it is missing.
    pub fn add_highlight(&mut self, parent: ItemRef, text: &str, comment: &str, page: Option<&str>, whole: bool) {
        let marks = self.marks.entry(parent).or_default();
        marks.incomplete |= !whole;
        let mut words = normalize(text);
        push_apart(&mut words, &normalize(comment));
        if words.is_empty() {
            return;
        }
        let bytes = words.len() + page.map_or(0, str::len);
        if self.mark_bytes + bytes > MAX_MARK_BYTES {
            marks.incomplete = true;
            return;
        }
        self.mark_bytes += bytes;
        marks.list.push(Mark {
            text: words,
            read: [text.trim(), comment.trim()].join("\n").trim().into(),
            page: page.map(str::to_owned),
        });
    }

    pub(super) fn marks(&self) -> impl Iterator<Item = (&ItemRef, &Marks)> {
        self.marks.iter()
    }

    pub(super) fn marks_of(&self, id: &ItemRef) -> Option<&Marks> {
        self.marks.get(id)
    }

    /// Remove the ordinary words and the passage pages together, returning
    /// the space they used to the same search budgets.
    pub fn remove_attachment(&mut self, parent: &ItemRef, key: &str) {
        let Some(doc) = self.texts.get_mut(parent) else { return };
        let mut start = (0, 0);
        let mut removed = (0, 0);
        let words = &mut doc.attachments;
        doc.sources.retain_mut(|(end, shown, source)| {
            let before = start;
            start = (*end, *shown);
            if source.as_ref() != key {
                *end -= removed.0;
                *shown -= removed.1;
                return true;
            }
            // Remove the excerpt and its piece offsets along with the searchable words.
            let folded = before.0 - removed.0..*end - removed.0;
            let read = before.1 - removed.1..*shown - removed.1;
            words.pieces.retain_mut(|(at, visible)| {
                if *at >= folded.end {
                    *at -= folded.len();
                    *visible -= read.len();
                } else if folded.contains(at) {
                    return false;
                }
                true
            });
            words.sections.retain_mut(|(end, _)| {
                if *end > read.end {
                    *end -= read.len();
                    true
                } else {
                    *end <= read.start
                }
            });
            removed.0 += folded.len();
            removed.1 += read.len();
            words.folded.drain(folded);
            words.read.drain(read);
            false
        });
        self.bytes -= removed.0;
        doc.pdfs.retain(|pdf| {
            if pdf.attachment.as_ref() != key {
                return true;
            }
            self.printed_bytes -= pdf.printed_bytes;
            false
        });
    }

    pub fn omit_attachments(&mut self, rejected: &BTreeSet<ItemRef>) {
        let mut remove = Vec::new();
        for (parent, doc) in &self.texts {
            for key in doc
                .sources
                .iter()
                .map(|(_, _, key)| key)
                .chain(doc.pdfs.iter().map(|pdf| &pdf.attachment))
            {
                if rejected.contains(&ItemRef {
                    library: parent.library.clone(),
                    key: key.to_string(),
                }) {
                    remove.push((parent.clone(), key.clone()));
                }
            }
        }
        for (parent, key) in remove {
            self.remove_attachment(&parent, &key);
        }
    }

    pub fn has_room(&self) -> bool {
        self.bytes < MAX_BYTES - 2
    }

    fn add(&mut self, parent: ItemRef, input: Input, text: &str) -> bool {
        let room = MAX_BYTES.saturating_sub(self.bytes + 2);
        if room == 0 {
            return text.is_empty();
        }
        let max = MAX_DOCUMENT_BYTES.min(text.len());
        let document = self.texts.entry(parent).or_default();
        let words = if matches!(input, Input::Note) {
            &mut document.notes
        } else {
            &mut document.attachments
        };
        let before = words.read.len();
        let (bytes, complete) = words.add(fit(text, max), room + 2);
        self.bytes += bytes;
        if let Input::Pdf(key, first) = &input {
            let mut end = before;
            for (n, page) in words.read[before..].split_inclusive('\u{c}').enumerate() {
                end += page.len();
                words
                    .sections
                    .push((end, Some((key.clone(), first.map(|p| p + n as u32)))));
            }
        } else if matches!(input, Input::Attachment(_)) && words.read.len() > before {
            words.sections.push((words.read.len(), None));
        }
        if let Input::Attachment(key) | Input::Pdf(key, _) = input {
            let folded = words.folded.len();
            let read = words.read.len();
            match document.sources.last_mut() {
                Some((end, shown, last)) if *last == key => (*end, *shown) = (folded, read),
                _ => document.sources.push((folded, read, key)),
            }
        }
        complete && max == text.len()
    }

    pub(super) fn document(&self, id: &ItemRef) -> Option<&Document> {
        self.texts.get(id)
    }

    pub(super) fn documents(&self) -> impl Iterator<Item = (&ItemRef, &Document)> {
        self.texts.iter()
    }
}

fn fit(text: &str, mut end: usize) -> &str {
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

// A heading can be followed immediately by an entry on a flattened page.
fn references_at(text: &str, from: usize) -> Option<usize> {
    let mut offset = 0;
    for word in text.split_whitespace() {
        let start = offset + text[offset..].find(word)?;
        offset = start + word.len();
        if start < from {
            continue;
        }
        let name = word.trim_matches(|c: char| !c.is_alphabetic());
        if !name.starts_with(char::is_uppercase)
            && !text[..start].trim_end_matches([' ', '\t']).ends_with('\n')
            && start > 0
            && !name.starts_with('ا')
        {
            continue;
        }
        let key = normalize(name);
        if matches!(
            key.as_str(),
            "references"
                | "bibliography"
                | "referencias"
                | "bibliografia"
                | "bibliographie"
                | "literaturverzeichnis"
                | "literatur"
                | "المراجع"
                | "المصادر"
        ) || matches!(key.as_str(), "works" | "literature")
            && text[offset..]
                .trim_start()
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("cited"))
        {
            return Some(start);
        }
    }
    None
}

#[derive(Clone)]
pub struct PassageQuery {
    listed: BTreeSet<ItemRef>,
    stems: Vec<String>,
}

pub struct ClosestPassage {
    pub attachment: Arc<str>,
    pub item: ItemRef,
    pub near_page: Option<u32>,
    pub sentence: String,
}

fn stem(word: &str) -> &str {
    if word.len() < 4 || !word.bytes().all(|c| c.is_ascii_alphabetic()) {
        return word;
    }
    if let Some(root) = word
        .strip_suffix("ies")
        .or_else(|| word.strip_suffix('y').filter(|_| !word.ends_with("ly")))
        && root.len() >= 3
        && !root.ends_with(['a', 'e', 'i', 'o', 'u'])
    {
        return root;
    }
    let mut base = word;
    for suffix in [
        "ations", "ation", "ments", "ment", "ingly", "ings", "ing", "edly", "ed", "ly", "es", "s",
    ] {
        let Some(root) = word.strip_suffix(suffix) else {
            continue;
        };
        if root.len() < 3 {
            continue;
        }
        if suffix == "s" && word.ends_with("ss") {
            continue;
        }
        if suffix == "es" && !(root.ends_with(['s', 'x', 'z']) || root.ends_with("ch") || root.ends_with("sh")) {
            continue;
        }
        if matches!(suffix, "ing" | "ings" | "ed" | "edly" | "ingly")
            && root.len() > 3
            && root.ends_with(['b', 'd', 'g', 'm', 'n', 'p', 'r', 't'])
            && root.as_bytes()[root.len() - 1] == root.as_bytes()[root.len() - 2]
        {
            return &root[..root.len() - 1];
        }
        base = root;
        break;
    }
    // Keep the stem a prefix so the page index can borrow it (e.g.
    // measure, measurements, measured and measuring all share "measur").
    base.strip_suffix("er")
        .or_else(|| base.strip_suffix('e'))
        .filter(|r| r.len() >= 4)
        .unwrap_or(base)
}

impl PassageQuery {
    pub fn new(query: &str, guesses: bool) -> Option<Self> {
        let query = query.trim();
        if query.chars().any(|c| {
            crate::model::is_cjk_char(c)
                || matches!(c,'\u{e00}'..='\u{eff}'|'\u{1000}'..='\u{109f}'|'\u{1780}'..='\u{17ff}')
        }) || query.split_whitespace().count() < if guesses { 8 } else { 3 }
            || query.contains(['@', '/', ':', '#', ';', '\\', '>', '<', '"', '“', '”', '='])
            || crate::identifier::parse_query(query).is_some()
            || super::query::ParsedQuery::parse(query, &|| false)?.has_filters()
            || query.split_whitespace().any(|w| {
                w.starts_with('-')
                    || w.split_once('.')
                        .is_some_and(|(a, b)| !a.is_empty() && b.starts_with(char::is_alphabetic))
            })
            || crate::shorthand::read_with_labels_from(query, &[], 0, false).is_some()
            || crate::shorthand::read_media(query).is_some()
        {
            return None;
        }
        let small = "a about after an and are as at be been before between but by can did do does during each for from had has have he how if in into is it its may more no not of on one only or our over same she such than that the their then there these they this those to under was we were what when where which while who with would al con de del el en es esta la las los o para por que se sin su un una y";
        let mut stems = BTreeSet::new();
        for word in normalize(query).split_whitespace() {
            if !small.split_whitespace().any(|w| w == word) {
                stems.insert(stem(word).to_owned());
                // Bound the cost of an accidental book-length paste.
                if stems.len() > 64 {
                    return None;
                }
            }
        }
        (stems.len() >= 3).then(|| Self {
            listed: BTreeSet::new(),
            stems: stems.into_iter().collect(),
        })
    }

    pub fn excluding(mut self, listed: BTreeSet<ItemRef>) -> Self {
        self.listed = listed;
        self
    }

    fn term(&self, word: &str) -> Option<usize> {
        let root = stem(word);
        self.stems.binary_search_by(|s| s.as_str().cmp(root)).ok()
    }
}

fn bm25(counts: &[usize], rarity: &[f64], length: usize, average: f64) -> f64 {
    let k = 1.2 * (0.25 + 0.75 * length as f64 / average);
    counts
        .iter()
        .zip(rarity)
        .map(|(&n, weight)| weight * 2.2 * n as f64 / (k + n as f64))
        .sum()
}

struct Paper<'a> {
    item: &'a ItemRef,
    document: &'a Document,
    counts: Vec<usize>,
    length: usize,
    score: f64,
}

impl SnapshotIndex {
    /// Count whole stems in sorted page indexes. Only the twenty best papers
    /// need word positions, and only a winning window needs printed text.
    pub fn closest_passages(
        &self,
        query: &PassageQuery,
        content: &SearchContent,
        scope: SearchScope<'_>,
        access: TextAccess<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Option<Vec<ClosestPassage>> {
        let mut papers = Vec::new();
        let mut frequency = vec![0usize; query.stems.len()];
        let mut total = 0;
        let mut population = 0;
        for (item, document) in content.documents() {
            if stop() {
                return None;
            }
            if !access.permits(MatchField::Attachment, &item.library)
                || scope
                    .libraries
                    .is_some_and(|libraries| !libraries.contains(&item.library))
                || scope.items.is_some_and(|items| !items.contains(item))
                || document.pdfs.is_empty()
                || query.listed.contains(item)
            {
                continue;
            }
            let Ok(n) = self.entries.binary_search_by(|entry| entry.identity().cmp(item)) else {
                continue;
            };
            let mut counts = vec![0; query.stems.len()];
            let mut length = 0;
            for page in document.pages() {
                if stop() {
                    return None;
                }
                length += page.sorted.len();
                for (count, term) in counts.iter_mut().zip(&query.stems) {
                    *count += page.count(term);
                }
            }
            if length == 0 {
                continue;
            }
            for text in [
                self.texts.title_proper(n),
                self.texts.field(n, MatchField::Abstract as usize),
            ] {
                for word in text.split_ascii_whitespace() {
                    length += 1;
                    if let Some(i) = query.term(word) {
                        counts[i] += 1;
                    }
                }
            }
            total += length;
            population += 1;
            for (df, &count) in frequency.iter_mut().zip(&counts) {
                *df += usize::from(count > 0);
            }
            if counts.iter().filter(|&&n| n > 0).count() >= 2 {
                papers.push(Paper {
                    item,
                    document,
                    counts,
                    length,
                    score: 0.0,
                });
            }
        }
        if population == 0 {
            return Some(vec![]);
        }
        let average = total as f64 / population as f64;
        let rarity: Vec<_> = frequency
            .iter()
            .map(|&df| ((population as f64 + 1.0) / (df as f64 + 0.5)).ln())
            .collect();
        for paper in &mut papers {
            paper.score = bm25(&paper.counts, &rarity, paper.length, average);
        }
        papers.sort_by(|a, b| b.score.total_cmp(&a.score));
        // Compare against one occurrence of each distinct query stem in
        // an average window. An absent word shouldn't count more here than
        // the rarest observable word, especially in a one-paper library.
        let singleton = ((population as f64 + 1.0) / 1.5).ln();
        let query_weight = rarity.iter().map(|idf| idf.min(singleton)).sum::<f64>();
        // Two common words alone can account for most of a weak query.
        let minimum_score = (0.9 * query_weight).max(2.0 * singleton);
        let mut best = Vec::new();
        for paper in papers.iter().take(20) {
            if let Some((score, window)) = paper.window(query, &rarity, stop)? {
                let combined = score + 0.5 * paper.score;
                if combined >= minimum_score {
                    best.push((combined, paper, window));
                }
            }
        }
        best.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut results = Vec::new();
        for (_, paper, window) in best {
            if let Some(passage) = paper.sentence(query, window, stop)? {
                results.push(passage);
                if results.len() == 3 {
                    break;
                }
            }
        }
        Some(results)
    }
}

impl Paper<'_> {
    fn window(
        &self,
        query: &PassageQuery,
        rarity: &[f64],
        stop: &dyn Fn() -> bool,
    ) -> Option<Option<(f64, std::ops::Range<usize>)>> {
        let mut best = None;
        let minimum_weight = 0.15 * rarity.iter().sum::<f64>();
        let mut previous = vec![0; rarity.len()];
        let mut half = vec![0; rarity.len()];
        let mut at = 0;
        let mut start = 0;
        let mut previous_len = 0;
        let mut pages = self.document.pages().peekable();
        while let Some(page) = pages.next() {
            let last = pages
                .peek()
                .is_none_or(|p| p.attachment != page.attachment || p.page == Some(1));
            for (i, word) in page.folded.split_ascii_whitespace().enumerate() {
                if let Some(term) = query.term(word) {
                    half[term] += 1;
                }
                at += 1;
                let end = last && i + 1 == page.sorted.len();
                if at - start == 60 || end {
                    if stop() {
                        return None;
                    }
                    let from = start - previous_len;
                    // Each distinct stem contributes its rarity once, even
                    // when repeated across both halves of the window.
                    let mut shared = 0;
                    let mut weight = 0.0;
                    for ((n, &count), &idf) in previous.iter_mut().zip(&half).zip(rarity) {
                        *n += count;
                        if *n > 0 {
                            shared += 1;
                            weight += idf;
                        }
                    }
                    if (end || previous_len != 0) && shared >= 2 && weight >= minimum_weight {
                        let score = bm25(&previous, rarity, at - from, 120.0);
                        if best.as_ref().is_none_or(|(high, _)| score > *high) {
                            best = Some((score, from..at));
                        }
                    }
                    std::mem::swap(&mut previous, &mut half);
                    half.fill(0);
                    previous_len = if end { 0 } else { at - start };
                    if end {
                        previous.fill(0);
                    }
                    start = at;
                }
            }
        }
        Some(best)
    }

    fn sentence(
        &self,
        query: &PassageQuery,
        window: std::ops::Range<usize>,
        stop: &dyn Fn() -> bool,
    ) -> Option<Option<ClosestPassage>> {
        let mut start = 0;
        let mut best = None;
        let mut most = 1;
        for page in self.document.pages() {
            let mut at = start;
            start += page.sorted.len();
            if start <= window.start {
                continue;
            }
            if at >= window.end {
                break;
            }
            let mut tail = page.text.as_ref();
            while !tail.is_empty() && at < window.end {
                if stop() {
                    return None;
                }
                let end = sentence_end(tail);
                let line = &tail[..end];
                tail = &tail[end..];
                let mut terms = 0u64;
                for word in normalize(line).split_ascii_whitespace() {
                    if window.contains(&at)
                        && let Some(i) = query.term(word)
                    {
                        terms |= 1 << i;
                    }
                    at += 1;
                }
                if terms.count_ones() > most
                    && let Some((sentence, count)) = excerpt(line, query)
                    && count > most
                {
                    most = count;
                    best = Some((page, sentence));
                }
            }
        }
        let Some((source, sentence)) = best else {
            return Some(None);
        };
        Some(Some(ClosestPassage {
            item: self.item.clone(),
            near_page: source.page,
            attachment: source.attachment.clone(),
            sentence,
        }))
    }
}

fn sentence_end(line: &str) -> usize {
    for (i, c) in line.char_indices() {
        let end = i + c.len_utf8();
        if matches!(c, '?' | '!' | '؟') || c == '\n' && line[end..].starts_with('\n') {
            return end;
        }
        if c != '.' || !line[end..].starts_with(char::is_whitespace) {
            continue;
        }
        let word = line[..i]
            .split_whitespace()
            .next_back()
            .unwrap_or("")
            .trim_start_matches(['(', '[']);
        if matches!(
            word.to_ascii_lowercase().as_str(),
            "al" | "e.g" | "i.e" | "fig" | "vol" | "pp"
        ) || word.chars().count() == 1 && word.starts_with(char::is_uppercase)
        {
            continue;
        }
        return end;
    }
    line.len()
}

// Slide a word-bounded excerpt until it contains the most distinct evidence.
fn excerpt(line: &str, query: &PassageQuery) -> Option<(String, u32)> {
    let mut queue = std::collections::VecDeque::new();
    let mut counts = [0usize; 64];
    let (mut size, mut shared, mut high) = (0, 0, 1);
    let mut best = None;
    let mut offset = 0;
    for word in line.split_whitespace() {
        let start = offset + line[offset..].find(word)?;
        offset = start + word.len();
        let length = word.chars().count() + 1;
        let mut terms = 0u64;
        for piece in normalize(word).split_ascii_whitespace() {
            if let Some(i) = query.term(piece)
                && terms & (1 << i) == 0
            {
                terms |= 1 << i;
                shared += u32::from(counts[i] == 0);
                counts[i] += 1;
            }
        }
        size += length;
        queue.push_back((start, length, terms));
        while size > 201 {
            let (_, len, mut mask) = queue.pop_front()?;
            size -= len;
            while mask != 0 {
                let i = mask.trailing_zeros() as usize;
                counts[i] -= 1;
                shared -= u32::from(counts[i] == 0);
                mask &= mask - 1;
            }
        }
        if shared >= high
            && shared >= 2
            && let Some(&(from, _, _)) = queue.front()
            && (shared > high || best.is_some_and(|(a, _)| a == from))
        {
            high = shared;
            best = Some((from, offset));
        }
    }
    let (from, to) = best?;
    let mut text = line[from..to].split_whitespace().collect::<Vec<_>>().join(" ");
    if !line[..from].trim().is_empty() {
        text.insert(0, '…');
    }
    if !line[to..].trim().is_empty() {
        text.push('…');
    }
    Some((text, high))
}

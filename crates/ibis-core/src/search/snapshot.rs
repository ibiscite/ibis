//! Prepared search data over an immutable contract snapshot.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use super::query::{ParsedQuery, Sort};
use super::{
    HighlightPages, MatchField, Ranking, SearchOptions, TermMatches, TextAccess, Texts, by_identifier, lower,
    name_text, normalize, pasted, push_apart, rank,
};
use crate::{
    contract::*,
    identifier,
    model::{Name, strip_markup},
    same_paper::Description,
    scan::{Stopped, Work},
};

pub struct RecordHit<'a> {
    pub item: &'a SnapshotObject,
    pub score: u32,
    pub matched: Vec<MatchField>,
    /// Some term matched only with one typo.
    pub typo: bool,
    /// Some terms did not match: one of the closest matches, given only when
    /// nothing matches every term.
    pub partial: bool,
    /// For a closest match, the words typed and which of them it has.
    pub clues: Vec<super::Clue>,
    /// Pages of matching highlights, even when the title matched too.
    pub highlight: Option<HighlightPages>,
    /// The files whose words support an agent hit.
    pub attachments: Vec<Arc<str>>,
}

/// Exact matches in paste order, with unmatched explicit citation keys.
pub struct PastedList<'a> {
    pub hits: Vec<RecordHit<'a>>,
    /// The hits that are one more copy of the paper an earlier hit of the same
    /// identifier or key stands for.
    pub repeated: Vec<&'a ItemRef>,
    /// Whether the text names one thing only, however many references have it.
    pub alone: bool,
    pub missing: Vec<String>,
    pub public_links: Vec<String>,
}

#[derive(Clone, Copy, Default)]
pub struct SearchScope<'a> {
    pub libraries: Option<&'a [LibraryId]>,
    pub items: Option<&'a std::collections::HashSet<&'a ItemRef>>,
}

impl SearchScope<'_> {
    fn allows(self, entry: &Entry) -> bool {
        self.libraries
            .is_none_or(|libraries| libraries.contains(&entry.identity().library))
            && self.items.is_none_or(|items| items.contains(entry.identity()))
    }
}

pub(super) struct Entry {
    position: usize,
    record: Arc<PreparedRecord>,
}
struct PreparedRecord {
    id: ItemRef,
    year: Option<i32>,
    identifiers: Box<[identifier::Identifier]>,
    addresses: Box<[Fingerprint]>,
    related: Option<Box<Related>>,
    author: String,
    added: Option<String>,
}
#[derive(Default, PartialEq, Eq)]
struct Related {
    tags: String,
    collections: String,
    memberships: Vec<usize>,
    notes: String,
}

impl Entry {
    pub(super) fn identity(&self) -> &ItemRef {
        &self.record.id
    }
    pub(super) fn year(&self) -> Option<i32> {
        self.record.year
    }
    pub(super) fn sort_text(&self, sort: Sort) -> Option<&str> {
        match sort {
            Sort::Author => Some(self.record.author.as_str()).filter(|text| !text.is_empty()),
            Sort::Added => self.record.added.as_deref(),
            _ => None,
        }
    }
}

fn acronym(text: &str) -> Option<String> {
    let mut initials = String::new();
    for word in text.split_whitespace() {
        if matches!(
            word,
            "a" | "an" | "and" | "at" | "de" | "for" | "in" | "of" | "on" | "the" | "to"
        ) {
            continue;
        }
        let initial = word.chars().next().filter(char::is_ascii_alphabetic)?;
        initials.push(initial);
    }
    (2..=10).contains(&initials.len()).then_some(initials)
}

fn dates(record: &Record, year: Option<i32>) -> String {
    let mut dates = year.map(|year| year.to_string()).unwrap_or_default();
    for field in ["issued", "original-date", "accessed"] {
        let Some(date) = record.csl.get(field) else { continue };
        if let Some(literal) = date
            .get("literal")
            .or_else(|| date.get("raw"))
            .or_else(|| date.as_str().map(|_| date))
            .and_then(serde_json::Value::as_str)
        {
            push_apart(&mut dates, &normalize(literal));
        }
        for parts in date
            .get("date-parts")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(parts) = parts.as_array() else { continue };
            let Some(year) = parts.first().and_then(serde_json::Value::as_i64) else {
                continue;
            };
            let Some(month) = parts
                .get(1)
                .and_then(serde_json::Value::as_u64)
                .filter(|m| (1..=12).contains(m))
            else {
                if field != "issued" {
                    push_apart(&mut dates, &year.to_string());
                }
                continue;
            };
            let month_name = crate::citable::MONTHS[month as usize - 1];
            if let Some(day) = parts
                .get(2)
                .and_then(serde_json::Value::as_u64)
                .filter(|d| (1..=31).contains(d))
            {
                push_apart(
                    &mut dates,
                    &format!("{year} {month:02} {day:02}  {month_name} {day} {year}"),
                );
            } else {
                push_apart(&mut dates, &format!("{year} {month:02}  {month_name} {year}"));
            }
        }
    }
    dates
}

struct IndexedCollection {
    position: usize,
    name: String,
    ambiguous: bool,
}

pub struct SnapshotIndex {
    snapshot: Arc<Snapshot>,
    pub(super) entries: Vec<Entry>,
    pub(super) texts: Texts,
    exact_keys: Vec<(Box<str>, usize)>,
    scans: Mutex<Vec<Arc<TermMatches>>>,
    pdfs: Vec<usize>,
    collections: Vec<IndexedCollection>,
}

fn fold_key(key: &str) -> String {
    key.chars().flat_map(lower).collect()
}

impl SnapshotIndex {
    pub fn new(snapshot: Arc<Snapshot>) -> Self {
        Self::build(snapshot, None)
    }

    /// Reuse keys, identifiers and normalized text when complete content matches.
    pub fn updated(snapshot: Arc<Snapshot>, previous: &Self) -> Self {
        Self::build(snapshot, Some(previous))
    }

    fn build(snapshot: Arc<Snapshot>, previous: Option<&Self>) -> Self {
        let mut texts = Texts::default();
        let mut old_entries = previous
            .into_iter()
            .flat_map(|index| index.entries.iter().enumerate())
            .peekable();
        let mut related = BTreeMap::<&ItemRef, Related>::new();
        let mut pdfs = Vec::new();
        let mut collections = Vec::<IndexedCollection>::new();
        let mut names = BTreeMap::new();
        for (position, item) in snapshot.objects().iter().enumerate() {
            match &item.object {
                LibraryObject::Attachment(a) if a.media_type.eq_ignore_ascii_case("application/pdf") => {
                    pdfs.push(position)
                }
                LibraryObject::Tag(tag) => {
                    let name = normalize(&tag.name);
                    for id in &tag.items {
                        related.entry(id).or_default().tags.push_str(&format!(" {name} \u{1} "));
                    }
                }
                LibraryObject::Collection(collection) => {
                    let name = normalize(&collection.name);
                    let index = collections.len();
                    for id in &collection.items {
                        let record = related.entry(id).or_default();
                        push_apart(&mut record.collections, &name);
                        record.memberships.push(index);
                    }
                    let previous = names.insert(name.clone(), index);
                    if let Some(other) = previous {
                        collections[other].ambiguous = true;
                    }
                    collections.push(IndexedCollection {
                        position,
                        name,
                        ambiguous: previous.is_some(),
                    });
                }
                LibraryObject::Note(note) => {
                    if let Some(parent) = &note.parent {
                        push_apart(
                            &mut related.entry(parent).or_default().notes,
                            &normalize(&strip_markup(&note.text)),
                        );
                    }
                }
                _ => {}
            }
        }
        drop(names);
        let entries: Vec<Entry> = snapshot
            .objects()
            .iter()
            .enumerate()
            .filter_map(|(position, item)| {
                let LibraryObject::Record(record) = &item.object else {
                    return None;
                };
                let related = related.remove(&record.id);
                while old_entries.peek().is_some_and(|(_, old)| old.record.id < record.id) {
                    old_entries.next();
                }
                if let Some((n, old)) = old_entries.peek()
                    && old.record.id == record.id
                    && old.record.related.as_deref() == related.as_ref()
                    && let Some(previous) = previous
                    && previous.snapshot.objects()[old.position].fingerprints.full == item.fingerprints.full
                {
                    texts.copy_record(&previous.texts, *n);
                    return Some(Entry {
                        position,
                        record: old.record.clone(),
                    });
                }
                let keys = record.lookup_keys().collect::<Vec<_>>();
                let year = crate::summary::issued_year(record.csl.get("issued"));
                let text = |field: &str| record.csl.get(field).and_then(serde_json::Value::as_str).unwrap_or("");
                // Every name variable, read without building JSON for compact lists.
                let names: Vec<Name> = record
                    .csl
                    .entries()
                    .flat_map(|(_, value)| match value {
                        CslRef::Names(names) => names.iter().map(CompactName::to_name).collect::<Vec<_>>(),
                        CslRef::Json(value) => value
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|value| value.is_object())
                            .map(Name::from_csl)
                            .collect(),
                    })
                    .collect();
                let title = strip_markup(text("title"));
                let container = strip_markup(text("container-title"));
                let title_key = normalize(&title);
                let author = record
                    .summary()
                    .authors
                    .into_iter()
                    .next()
                    .map_or_else(String::new, |name| normalize(&format!("{} {}", name.short, name.name)));
                let keywords = text("keyword")
                    .split([',', ';'])
                    .map(normalize)
                    .chain(related.as_ref().map(|related| related.tags.clone()))
                    .collect::<Vec<_>>()
                    .join(" \u{1} ");
                let mut surnames = String::new();
                let mut families = BTreeSet::new();
                for name in &names {
                    if let Some(family) = name.family.as_deref().filter(|&family| families.insert(family)) {
                        push_apart(&mut surnames, &normalize(family));
                    }
                }
                let surnames_len = surnames.len();
                surnames.push_str(&name_text(names.iter()));
                let mut notes = normalize(&strip_markup(text("note")));
                if let Some(related) = &related {
                    push_apart(&mut notes, &related.notes);
                }
                let identifiers = identifier::of_record(record);
                let mut identifier_words = normalize(text("URL"));
                for identifier in identifiers.iter().filter(|id| id.kind != "doi") {
                    push_apart(&mut identifier_words, &normalize(&identifier.value));
                }
                let title_acronym = acronym(&title_key).unwrap_or_default();
                let title_short = strip_markup(text("title-short"));
                let mut venue = normalize(&container);
                let venue_short = strip_markup(text("container-title-short"));
                if let Some(name) = acronym(&normalize(&venue_short)) {
                    push_apart(&mut venue, &name);
                }
                if let Some(name) = acronym(&normalize(&container)) {
                    push_apart(&mut venue, &name);
                }
                texts.push(
                    [
                        normalize(&keys.join(" ")),
                        title_key,
                        surnames,
                        dates(record, year),
                        normalize(text("DOI")),
                        keywords,
                        venue,
                        identifier_words,
                        normalize(text("publisher")),
                        related
                            .as_ref()
                            .map_or_else(String::new, |related| related.collections.clone()),
                        format!(
                            "{} {}",
                            normalize(text("type")),
                            super::query::type_aliases(text("type"))
                        ),
                        notes,
                        normalize(&strip_markup(text("abstract"))),
                    ],
                    surnames_len,
                    &[
                        (MatchField::Title, &title),
                        (MatchField::Title, &title_short),
                        // Acronyms and alternate spellings follow the title proper.
                        (MatchField::Title, &title_acronym),
                        (MatchField::Keyword, text("keyword")),
                        (MatchField::Container, &container),
                        (MatchField::Container, &venue_short),
                        (MatchField::Container, text("event-title")),
                        (MatchField::Author, text("authority")),
                    ],
                );
                Some(Entry {
                    position,
                    record: Arc::new(PreparedRecord {
                        id: record.id.clone(),
                        year,
                        addresses: identifier::BrowserPage::addresses(&identifiers),
                        identifiers: identifiers.into_boxed_slice(),
                        related: related.map(Box::new),
                        author,
                        added: record.added_at.as_deref().and_then(added_date),
                    }),
                })
            })
            .collect();
        let mut exact_keys = Vec::new();
        for (n, entry) in entries.iter().enumerate() {
            if let LibraryObject::Record(record) = &snapshot.objects()[entry.position].object {
                exact_keys.extend(record.lookup_keys().map(|key| (fold_key(key).into_boxed_str(), n)));
            }
        }
        exact_keys.sort_unstable();
        exact_keys.dedup();
        exact_keys.shrink_to_fit();
        Self {
            snapshot,
            entries,
            texts: texts.shrink(),
            exact_keys,
            scans: Mutex::default(),
            pdfs,
            collections,
        }
    }

    /// The first matching membership in snapshot order, and whether its name needs qualification.
    pub fn matching_collection(&self, id: &ItemRef, words: &[String]) -> Option<(&Collection, bool)> {
        let at = self.entries.binary_search_by(|row| row.identity().cmp(id)).ok()?;
        let related = self.entries[at].record.related.as_ref()?;
        let hit = related
            .memberships
            .iter()
            .map(|&n| &self.collections[n])
            .find(|entry| words.iter().any(|word| entry.name.contains(word)))?;
        let LibraryObject::Collection(collection) = &self.snapshot.objects()[hit.position].object else {
            return None;
        };
        Some((collection, hit.ambiguous))
    }

    /// PDF positions are collected with the other child objects so starting
    /// a search never walks every reference to discover there are none.
    pub fn pdfs(&self) -> impl Iterator<Item = &Attachment> {
        self.pdfs
            .iter()
            .filter_map(|&i| match &self.snapshot.objects()[i].object {
                LibraryObject::Attachment(a) => Some(a),
                _ => None,
            })
    }
    /// Check both identities together: a URL and a DOI pointing to different
    /// records are ambiguous, even if each would have a unique hit on its own.
    pub fn unique_page(&self, page: &identifier::BrowserPage) -> Option<&Arc<SnapshotObject>> {
        let mut hits = self
            .entries
            .iter()
            .filter(|entry| page.matches(&entry.record.addresses, &entry.record.identifiers));
        let only = hits.next()?;
        hits.next().is_none().then_some(&self.snapshot.objects()[only.position])
    }

    pub fn snapshot(&self) -> &Arc<Snapshot> {
        &self.snapshot
    }
    /// `None` means cancellation; `Some(None)` means ordinary search should run.
    pub fn pasted_list_within(
        &self,
        query: &str,
        scope: SearchScope<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Option<Option<PastedList<'_>>> {
        if stop() {
            return None;
        }
        if query.len() > 64 * 1024 {
            return Some(None);
        }
        let mut work = Work::new(query.len(), stop);
        if let Some(value) = identifier::parse_query(query) {
            let isbn = value.kind == "isbn";
            let entry = pasted::Entry::Identifier {
                text: query.trim(),
                value,
            };
            let list = self.resolve_list(pasted::Entries { entries: vec![entry] }, scope, stop, false)?;
            // A number can pass the ISBN checksum by chance. Keep the words
            // when the unlabelled number matches a title and no ISBN in scope.
            if isbn && list.as_ref().is_some_and(|list| list.hits.is_empty()) && identifier::is_bare_isbn(query) {
                let title = normalize(query);
                for (n, entry) in self.entries.iter().enumerate() {
                    if n % super::STOP_CHECK_INTERVAL == 0 && stop() {
                        return None;
                    }
                    if self.texts.field(n, MatchField::Title as usize) == title && scope.allows(entry) {
                        return Some(None);
                    }
                }
            }
            return Some(list);
        }
        let parsed = (|| {
            let known = |key: &str| self.snapshot.has_key(key);
            if let Some(raw) = pasted::raw_entries(query, &mut work, &known)?
                && let Some(list) = self.resolve_list(raw, scope, stop, true).ok_or(Stopped::Cancelled)?
            {
                return Ok(Some(list));
            }
            let Some(parsed) = pasted::entries(query, &mut work)? else {
                return Ok(None);
            };
            self.resolve_list(parsed, scope, stop, false).ok_or(Stopped::Cancelled)
        })();
        match parsed {
            Ok(list) => Some(list),
            Err(Stopped::Cancelled) => None,
            Err(Stopped::Limit) => Some(None),
        }
    }
    fn resolve_list(
        &self,
        mut parsed: pasted::Entries<'_>,
        scope: SearchScope<'_>,
        stop: &dyn Fn() -> bool,
        raw: bool,
    ) -> Option<Option<PastedList<'_>>> {
        let mut keys: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut identifiers: BTreeMap<identifier::Identifier, Vec<usize>> = BTreeMap::new();
        for (n, entry) in parsed.entries.iter().enumerate() {
            match entry {
                pasted::Entry::Key { value, .. } => {
                    keys.entry(value.chars().flat_map(lower).collect()).or_default().push(n)
                }
                pasted::Entry::Identifier { value, .. } => identifiers.entry(value.clone()).or_default().push(n),
            }
        }
        let mut matches: Vec<Vec<(usize, MatchField, bool)>> = vec![Vec::new(); parsed.entries.len()];
        let mut matched = vec![false; parsed.entries.len()];
        let mut spelled = vec![false; parsed.entries.len()];
        // One snapshot pass, independent of the number of pasted entries.
        for (n, record) in self.entries.iter().enumerate() {
            if n % super::STOP_CHECK_INTERVAL == 0 && stop() {
                return None;
            }
            if !scope.allows(record) {
                continue;
            }
            // The first entry that names it, or the first that spells its key exactly.
            let mut first: Option<(usize, MatchField, bool)> = None;
            let mut mark = |entry: usize, field, exact: bool| {
                matched[entry] = true;
                spelled[entry] |= exact;
                if first.is_none_or(|(previous, _, was)| (!exact, entry) < (!was, previous)) {
                    first = Some((entry, field, exact));
                }
            };
            if !keys.is_empty()
                && let LibraryObject::Record(meta) = &self.snapshot.objects()[record.position].object
            {
                for key in meta.lookup_keys() {
                    for &entry in keys.get(fold_key(key).as_str()).into_iter().flatten() {
                        let exact = matches!(&parsed.entries[entry], pasted::Entry::Key { value, .. } if value == key);
                        mark(entry, MatchField::Citekey, exact);
                    }
                }
            }
            for id in record.record.identifiers.iter() {
                for &entry in identifiers.get(id).into_iter().flatten() {
                    mark(
                        entry,
                        if id.kind == "doi" {
                            MatchField::Doi
                        } else {
                            MatchField::Identifier
                        },
                        false,
                    );
                }
            }
            // Retain each record only once, even if every pasted entry names it.
            if let Some((entry, field, exact)) = first {
                matches[entry].push((n, field, exact));
            }
        }
        // `vale2020` is not `Vale2020` where the library has both.
        for (found, spelled) in matches.iter_mut().zip(spelled) {
            found.retain(|(_, _, exact)| *exact || !spelled);
        }
        // Exact raw keys keep their interpretation even when followed by a
        // strict identifier. Only unmatched raw tokens may become identifiers;
        // a key that itself looks like a DOI still wins over the DOI record.
        if raw && matched.iter().any(|matched| !matched) {
            for (entry, matched) in parsed.entries.iter_mut().zip(&matched) {
                if stop() {
                    return None;
                }
                if !matched {
                    let pasted::Entry::Key {
                        value: std::borrow::Cow::Borrowed(text),
                        ..
                    } = entry
                    else {
                        return Some(None);
                    };
                    let Some(value) = identifier::parse_query(text) else {
                        return Some(None);
                    };
                    *entry = pasted::Entry::Identifier { text, value };
                }
            }
            return self.resolve_list(parsed, scope, stop, false);
        }
        let mut hits = Vec::new();
        let mut repeated = Vec::new();
        let mut missing = Vec::new();
        let mut public_links = Vec::new();
        let mut missing_keys = BTreeSet::new();
        let mut missing_identifiers = BTreeSet::new();
        for (position, (entry, found)) in parsed.entries.iter().zip(matches).enumerate() {
            if stop() {
                return None;
            }
            if !matched[position] {
                if !entry.explicit() {
                    return Some(None);
                }
                let first = match entry {
                    pasted::Entry::Key { value, .. } => {
                        missing_keys.insert(value.chars().flat_map(lower).collect::<String>())
                    }
                    pasted::Entry::Identifier { value, .. } => missing_identifiers.insert(value.clone()),
                };
                if first {
                    missing.push(entry.text().to_owned());
                    if let pasted::Entry::Identifier { value, .. } = entry
                        && let Some(link) = value.public_link()
                    {
                        public_links.push(link);
                    }
                }
            }
            repeated.extend(self.repeated(&found));
            for (n, field, _) in found {
                hits.push(RecordHit {
                    item: &self.snapshot.objects()[self.entries[n].position],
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
        Some(Some(PastedList {
            hits,
            repeated,
            alone: parsed.entries.len() == 1,
            missing,
            public_links,
        }))
    }

    /// Of the references one identifier or key names, those that are a paper named before them.
    fn repeated(&self, found: &[(usize, MatchField, bool)]) -> Vec<&ItemRef> {
        let mut papers: Vec<Description> = Vec::new();
        let mut repeated = Vec::new();
        for (n, ..) in found.iter().filter(|_| found.len() > 1) {
            let object = &self.snapshot.objects()[self.entries[*n].position].object;
            let Some(paper) = object.as_record().map(|record| Description::of(&record.csl)) else {
                continue;
            };
            if papers.iter().any(|before| before.likely(&paper)) {
                repeated.push(object.id());
            } else {
                papers.push(paper);
            }
        }
        repeated
    }
    /// Scope and identifiers are applied before limits; cancelled searches return no partial list.
    pub fn search(
        &self,
        query: &str,
        limit: usize,
        scope: Option<&[LibraryId]>,
        stop: &dyn Fn() -> bool,
    ) -> Option<Vec<RecordHit<'_>>> {
        self.search_parsed(
            &ParsedQuery::parse(query, stop)?,
            limit,
            SearchScope {
                libraries: scope,
                items: None,
            },
            SearchOptions::default(),
            stop,
        )
        .map(|(hits, _)| hits)
    }

    /// Rank with local citation evidence. Equal text scores stay equal in
    /// the result so the picker can distinguish preference from certainty.
    pub fn search_parsed(
        &self,
        query: &ParsedQuery<'_>,
        limit: usize,
        scope: SearchScope<'_>,
        options: SearchOptions<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Option<(Vec<RecordHit<'_>>, usize)> {
        self.search_matching(query, limit, scope, |entry| scope.allows(entry), options, stop)
    }

    /// Count the picker's alternatives in one pass. Keep only the few rows it can draw.
    #[allow(clippy::too_many_arguments)]
    pub fn sample_words(
        &self,
        filters: &ParsedQuery<'_>,
        words: &[&str],
        scope: SearchScope<'_>,
        content: Option<&super::SearchContent>,
        sort: picker::PickerSort,
        chosen: Option<&ItemRef>,
        stop: &dyn Fn() -> bool,
    ) -> Option<Vec<(usize, Vec<RecordHit<'_>>)>> {
        use super::{Query, best_in, highlight_pages, in_text, unpack};
        let compile = |parsed: &ParsedQuery<'_>| Query::compile(parsed, TextAccess::Local, stop);
        let filters = compile(filters)?;
        let mut samples = Vec::new();
        for word in words {
            let query = compile(&ParsedQuery::parse(word, stop)?)?;
            samples.push((query, 0, Vec::new()));
        }
        'paper: for (n, entry) in self.entries.iter().enumerate() {
            if stop() {
                return None;
            }
            if !scope.allows(entry)
                || filters
                    .years
                    .iter()
                    .any(|(years, neg)| years.admit(entry.year(), self.texts.title_proper(n)) == *neg)
            {
                continue;
            }
            for term in &filters.terms {
                if best_in(term, &self.texts, n, false, stop)? == 0 {
                    continue 'paper;
                }
            }
            for term in &filters.excluded {
                if best_in(term, &self.texts, n, false, stop)? != 0 {
                    continue 'paper;
                }
            }
            let id = entry.identity();
            let document = content.and_then(|content| content.document(id));
            let marks = content.and_then(|content| content.marks_of(id));
            for (query, count, rows) in &mut samples {
                let [term] = query.terms.as_slice() else { continue };
                let best = best_in(term, &self.texts, n, true, stop)?;
                let (score, field, highlight) = if best != 0 {
                    let (weight, bit) = unpack(best);
                    (weight, MatchField::ALL[bit], None)
                } else if !super::tells_texts_apart(query) {
                    continue;
                } else if let Some(marks) = marks
                    && let Some(pages) = highlight_pages(marks, query, &[term], |_| true, stop)?
                {
                    (0, MatchField::Highlight, Some(pages))
                } else if let Some(doc) = document
                    && let Some(field) = [MatchField::Note, MatchField::Attachment]
                        .into_iter()
                        .find(|&field| in_text(term, doc.text(field)))
                {
                    (0, field, None)
                } else {
                    continue;
                };
                *count += 1;
                let key = match sort {
                    picker::PickerSort::Year => (entry.year(), None, score),
                    picker::PickerSort::DateAdded => (None, entry.sort_text(Sort::Added), score),
                    picker::PickerSort::Relevance => (None, None, score),
                };
                let at = rows.partition_point(|(rank, _)| *rank >= key);
                if at < 4 || chosen == Some(id) {
                    rows.insert(
                        at,
                        (
                            key,
                            RecordHit {
                                item: &self.snapshot.objects()[entry.position],
                                score,
                                matched: vec![field],
                                typo: false,
                                partial: false,
                                clues: vec![],
                                highlight,
                                attachments: vec![],
                            },
                        ),
                    );
                    // Keep a matching choice even below the four best hits.
                    if rows.len() > 4 {
                        let keep_last = chosen == Some(rows[4].1.item.object.id());
                        rows.remove(if keep_last { 3 } else { 4 });
                    }
                }
            }
        }
        Some(
            samples
                .into_iter()
                .map(|(_, count, rows)| (count, rows.into_iter().map(|(_, hit)| hit).collect()))
                .collect(),
        )
    }

    /// An opaque reference or exact citation key takes precedence over a paste.
    pub fn exact_reference_hits(
        &self,
        query: &str,
        scope: SearchScope<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Option<Vec<RecordHit<'_>>> {
        if stop() {
            return None;
        }
        if let Some(item) = self.snapshot.resolve_opaque(query) {
            return Some(
                self.snapshot
                    .get(item)
                    .filter(|object| {
                        object.object.as_record().is_some()
                            && scope
                                .libraries
                                .is_none_or(|libraries| libraries.contains(&item.library))
                            && scope.items.is_none_or(|items| items.contains(item))
                    })
                    .map(|object| RecordHit {
                        item: object,
                        score: 30_000,
                        matched: vec![MatchField::Identifier],
                        typo: false,
                        partial: false,
                        clues: vec![],
                        highlight: None,
                        attachments: vec![],
                    })
                    .into_iter()
                    .collect(),
            );
        }
        Some(
            self.key_entries(query)
                .map(|n| &self.entries[n])
                .filter(|entry| scope.allows(entry))
                .map(|entry| RecordHit {
                    item: &self.snapshot.objects()[entry.position],
                    score: 30_000,
                    matched: vec![MatchField::Citekey],
                    typo: false,
                    partial: false,
                    clues: vec![],
                    highlight: None,
                    attachments: vec![],
                })
                .collect(),
        )
    }

    fn key_entries(&self, query: &str) -> impl Iterator<Item = usize> + '_ {
        let exact = fold_key(query.trim());
        let first = self
            .exact_keys
            .partition_point(|(key, _)| key.as_ref() < exact.as_str());
        self.exact_keys[first..]
            .iter()
            .take_while(move |(key, _)| key.as_ref() == exact)
            .map(|(_, n)| *n)
    }

    /// Rank only records with a playback position for an unlabelled time.
    pub fn search_media(
        &self,
        query: &str,
        limit: usize,
        scope: SearchScope<'_>,
        access: TextAccess<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Option<(Vec<RecordHit<'_>>, usize)> {
        self.search_matching(
            &ParsedQuery::parse(query, stop)?,
            limit,
            SearchScope::default(),
            |entry| {
                scope.allows(entry)
                    && matches!(
                        &self.snapshot.objects()[entry.position].object,
                        LibraryObject::Record(record) if record.has_playback_time()
                    )
            },
            SearchOptions {
                access,
                ..SearchOptions::default()
            },
            stop,
        )
    }

    fn search_matching(
        &self,
        query: &ParsedQuery<'_>,
        limit: usize,
        scope: SearchScope<'_>,
        allowed: impl Fn(&Entry) -> bool,
        options: SearchOptions<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Option<(Vec<RecordHit<'_>>, usize)> {
        let (hits, total) = match by_identifier(
            self.entries
                .iter()
                .map(|entry| (entry, entry.record.identifiers.as_ref())),
            query.raw,
            limit,
            &allowed,
            stop,
        )? {
            Some(hits) => hits,
            None => rank(
                &self.entries,
                &self.texts,
                query,
                limit,
                scope,
                Ranking {
                    exact_keys: &if query.has_filters() {
                        Vec::new()
                    } else {
                        self.key_entries(query.raw).collect()
                    },
                    options,
                    scans: &self.scans,
                },
                &allowed,
                stop,
            )?,
        };
        Some((
            hits.into_iter()
                .map(|hit| RecordHit {
                    item: &self.snapshot.objects()[hit.reference.position],
                    score: hit.score,
                    matched: hit.matched,
                    typo: hit.typo,
                    partial: hit.partial,
                    clues: hit.clues,
                    highlight: hit.highlight,
                    attachments: hit.attachments,
                })
                .collect(),
            total,
        ))
    }
}

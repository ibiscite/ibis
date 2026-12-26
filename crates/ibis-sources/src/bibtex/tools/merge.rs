//! Compare the two copies before adding new entries. Match by entry, since
//! more than one of their entries may describe the same work.

use super::super::{
    Budget, Resolver, convert,
    dates::{DATE_PARTS, simple_date},
    parse_entry,
    project::LINKS,
};
use super::{BibFile, Description, Entry, LibraryId, Part, parse_string, relinked_value, split_blocks};
use biblatex::{Bibliography, ChunksExt};
use ibis_core::identifier::isbn13;
use ibis_core::summary::RecordSummary;
use ibis_os::panic_guard;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Merged {
    pub text: String,
    pub added: Vec<String>,
    pub separate: Vec<Vec<String>>,
    pub duplicates: Vec<(String, String)>,
    /// A duplicate's key that already cites its destination through ids.
    pub retained_aliases: BTreeSet<String>,
    pub renamed: Vec<Renamed>,
    pub differences: Vec<Difference>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Renamed {
    pub key: String,
    pub new_key: String,
    pub reason: RenameReason,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RenameReason {
    Clash(Label, Label),
    MissingTarget(String),
    Reserved,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Label {
    pub text: String,
    pub details: Vec<(String, String)>,
}

/// The other file offers a value for one field on our key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Difference {
    pub key: String,
    pub other_key: String,
    pub field: String,
    pub ours: Option<String>,
    pub theirs: String,
    pub taken: bool,
    /// An unknown abbreviation has no safe literal to write.
    pub resolved: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum MergeProblem {
    StringConflict(String),
    Repeated(String),
    Unreadable,
}

struct Definition<'a> {
    name: String,
    text: &'a str,
    uses: Vec<String>,
    value: Option<String>,
}

/// Walk back from each copied entry to the definitions in scope there.
/// A definition captures earlier abbreviations at its own position.
fn copied(
    ours: &[Definition<'_>],
    theirs: &[Definition<'_>],
    mut adding: Vec<(&Entry<'_>, &Work, String)>,
    strings_only: bool,
    new_key: impl Fn(&str) -> Option<String>,
) -> Result<Vec<String>, MergeProblem> {
    let ours: BTreeMap<_, _> = ours.iter().map(|d| (&d.name, &d.value)).collect();
    let mut needed = BTreeSet::new();
    let mut chunks = Vec::new();
    for epoch in (0..=theirs.len()).rev() {
        while let Some((entry, work, key)) = adding.pop_if(|(_, work, _)| work.epoch == epoch) {
            let mut edits = Vec::new();
            for name in LINKS {
                if let Some(link) = work.fields.get(name) {
                    if !link.resolved {
                        return Err(MergeProblem::Unreadable);
                    }
                    let value = relinked_value(&link.text, &new_key);
                    if value != link.text {
                        edits.push((name, Some(format!("{{{value}}}"))));
                    }
                }
            }
            let aliases: Vec<_> = work.aliases().collect();
            if aliases.iter().any(|alias| new_key(alias).is_some()) {
                let kept = aliases
                    .into_iter()
                    .filter(|alias| new_key(alias).is_none())
                    .collect::<Vec<_>>()
                    .join(", ");
                edits.push(("ids", (!kept.is_empty()).then(|| format!("{{{kept}}}"))));
            }
            needed.extend(entry.abbreviations(&edits).map(str::to_owned));
            let text = if edits.is_empty() {
                entry.text().to_owned()
            } else {
                entry.edited_text(&edits)
            };
            chunks.push(if key == entry.key {
                text
            } else {
                entry.rekeyed(&text, &key)
            });
        }
        if epoch == 0 {
            break;
        }
        let definition = &theirs[epoch - 1];
        if !needed.remove(&definition.name) && !strings_only {
            continue;
        }
        if let Some(value) = ours.get(&definition.name) {
            if value.is_none() || **value != definition.value {
                return Err(MergeProblem::StringConflict(definition.name.clone()));
            }
        } else {
            needed.extend(definition.uses.iter().cloned());
            chunks.push(definition.text.to_owned());
        }
    }
    // An unknown abbreviation could acquire a meaning in the destination.
    if let Some(name) = needed.into_iter().find(|name| ours.contains_key(name)) {
        return Err(MergeProblem::StringConflict(name));
    }
    chunks.reverse();
    Ok(chunks)
}

struct Value {
    text: String,
    plain: String,
    resolved: bool,
}

struct Work {
    invalid_day: bool,
    epoch: usize,
    description: Description,
    label: String,
    fields: BTreeMap<String, Value>,
}

fn local(name: &str) -> bool {
    matches!(
        name,
        "file" | "pdf" | "local-url" | "date-added" | "date-modified" | "timestamp" | "owner" | "groups"
    ) || name.starts_with("bdsk-file-")
}

fn canonical(name: &str) -> &str {
    match name {
        "journaltitle" => "journal",
        _ => name,
    }
}

// Compare TeX accents as letters. Keep groups in math and command
// arguments even when the reader flattens them.
fn tex_grouping(value: &str) -> bool {
    value.contains('$')
        || value.split('\\').skip(1).any(|tail| {
            let mut chars = tail.chars();
            if !matches!(chars.next(), Some('\'' | '"' | '^' | '~' | '=' | '.' | '`')) {
                return true;
            }
            // Only a single letter is unambiguous, as in Caf{\'e} or Caf\'{e}.
            match chars.next() {
                Some('{') => !chars.next().is_some_and(char::is_alphabetic) || chars.next() != Some('}'),
                Some(c) => !c.is_alphabetic(),
                None => true,
            }
        })
}

fn plain(name: &str, value: &str) -> String {
    if tex_grouping(value) {
        return value.nfc().collect();
    }
    let words = value
        .replace(['{', '}'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match name {
        "month" => super::super::dates::month_number(&words).unwrap_or(words),
        "pages" => words
            .replace("--", "-")
            .replace('–', "-")
            .replace(" -", "-")
            .replace("- ", "-"),
        "isbn" => isbn13(&words).unwrap_or(words),
        "doi" => ibis_core::identifier::public_doi(&words)
            .unwrap_or(words)
            .to_lowercase(),
        _ => words.nfc().collect(),
    }
}

/// Use the reader's macro scope and inherited description, but only offer
/// fields actually written on this entry. Keep TeX intact for a chosen value.
fn read<'a>(file: &BibFile<'a>, inherit: bool) -> Result<(Vec<Work>, Vec<Definition<'a>>), MergeProblem> {
    let mut definitions = Vec::new();
    let mut macros = Vec::new();
    let mut entries = Vec::new();
    for block in split_blocks(file.text()).0 {
        match block.kind.as_str() {
            "comment" | "preamble" => (),
            "string" => {
                if let Some((name, parts)) = parse_string(&block) {
                    let uses = parts
                        .iter()
                        .filter_map(|part| match part {
                            Part::Macro(name) => Some(name.clone()),
                            _ => None,
                        })
                        .collect();
                    definitions.push(Definition {
                        name: name.clone(),
                        text: block.text,
                        uses,
                        value: None,
                    });
                    macros.push((name, parts));
                }
            }
            _ => {
                let mut entry = parse_entry(&block).map_err(|_| MergeProblem::Unreadable)?;
                entry.macro_epoch = macros.len();
                entries.push(entry);
            }
        }
    }
    let library = LibraryId::digest(file.text().as_bytes());
    let budget = Budget::for_input(file.text().len());
    let resolver = Resolver::new(macros, &entries, &budget);
    for (i, definition) in definitions.iter_mut().enumerate() {
        let mut problems = Vec::new();
        let value = resolver.expand_raw("", &[Part::Macro(definition.name.clone())], i + 1, &mut problems, true);
        definition.value = problems.is_empty().then_some(value);
    }
    if budget.exhausted() {
        return Err(MergeProblem::Unreadable);
    }
    let mut works = Vec::new();
    for (i, (entry, raw)) in entries.iter().zip(file.entries()).enumerate() {
        let mut fields = BTreeMap::new();
        for (field, (_, written)) in entry.fields.iter().zip(raw.fields()) {
            let name = &field.name;
            if local(name) {
                continue;
            }
            let mut problems = Vec::new();
            let mut text = resolver.expand_raw(name, &field.parts, entry.macro_epoch, &mut problems, true);
            if !problems.is_empty() {
                text = written.to_owned();
            }
            fields.insert(
                name.clone(),
                Value {
                    plain: plain(name, &text),
                    text,
                    resolved: problems.is_empty(),
                },
            );
        }
        let mut resolved = resolver.resolve(i);
        if budget.exhausted() {
            return Err(MergeProblem::Unreadable);
        }
        if inherit {
            for (name, value) in &resolved.fields {
                if name != "ids" && !local(name) && !fields.contains_key(name) {
                    let text = convert::literal_value(value);
                    fields.insert(
                        name.clone(),
                        Value {
                            plain: plain(name, &text),
                            text,
                            resolved: true,
                        },
                    );
                }
            }
        }
        let (description, label) = panic_guard::attempt(|| {
            let bib = Bibliography::parse(&resolved.source).ok()?;
            let parsed = bib.get(&entry.key)?;
            let record = convert::convert(&library, &entry.kind, parsed, &resolved.fields, &mut resolved.problems);
            for (name, value) in &mut fields {
                if !value.resolved || tex_grouping(&value.text) {
                    continue;
                }
                let role = if name == "bookauthor" { "container-author" } else { name };
                if let Some(names) = record.csl.get(role).filter(|v| v.is_array()) {
                    value.plain = names.to_string();
                } else if value.text.contains('\\')
                    && let Some(chunks) = parsed.get(name)
                {
                    value.plain = plain(name, &chunks.format_verbatim());
                }
            }
            let summary = RecordSummary::of(|key| record.csl.get(key));
            let author = summary.authors.first().map(|a| a.name.clone());
            let label = [author, summary.year, summary.title]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", ");
            Some((Description::of(&record.csl), label))
        })
        .ok()
        .flatten()
        .unwrap_or_default();
        works.push(Work {
            invalid_day: resolved
                .problems
                .iter()
                .any(|p| p.field == Some("day") && p.cause == crate::WarningCause::Date),
            epoch: entry.macro_epoch,
            description,
            label,
            fields,
        });
    }
    Ok((works, definitions))
}

/// Check the chosen date parts together, including macro expansion and inheritance.
pub fn invalid_day(
    file: &BibFile<'_>,
    mut selected: impl Iterator<Item = usize>,
) -> Result<Option<usize>, MergeProblem> {
    let (works, _) = read(file, false)?;
    Ok(selected.find(|&i| works.get(i).is_none_or(|work| work.invalid_day)))
}

impl Work {
    fn aliases(&self) -> impl Iterator<Item = &str> {
        self.fields
            .get("ids")
            .into_iter()
            .flat_map(|v| v.text.split(','))
            .map(str::trim)
            .filter(|name| !name.is_empty())
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.fields
            .get(name)
            .map(|field| field.plain.as_str())
            .filter(|v| !v.is_empty())
    }

    fn same(&self, other: &Self, ours: &Entry<'_>, theirs: &Entry<'_>, shared_key: bool) -> bool {
        #[cfg(test)]
        COMPARISONS.set(COMPARISONS.get() + 1);
        if ours.kind != theirs.kind {
            return false;
        }
        let (a, b) = (&self.description, &other.description);
        let same_key = shared_key
            || ours.key.eq_ignore_ascii_case(&theirs.key)
            || self.aliases().any(|alias| {
                alias.eq_ignore_ascii_case(&theirs.key) || other.aliases().any(|name| alias.eq_ignore_ascii_case(name))
            })
            || other.aliases().any(|alias| alias.eq_ignore_ascii_case(&ours.key));
        // Not every part or form has a CSL variable. An explicit part or
        // preprint is unsafe to match to a work with no such marker.
        for name in ["part", "chapter", "entrysubtype", "part-number", "supplement-number"] {
            if self.value(name) != other.value(name) {
                return false;
            }
        }
        if let (Some(one), Some(two)) = (self.value("isbn"), other.value("isbn"))
            && one != two
        {
            return false;
        }
        let isbn = self.value("isbn").and_then(isbn13);
        let same_isbn = isbn.is_some() && isbn == other.value("isbn").and_then(isbn13);
        let same_doi = a.doi().is_some() && a.doi() == b.doi();
        // CSL can fold number into issue or collection-number.
        if !same_doi
            && !same_isbn
            && ["issue", "number"]
                .iter()
                .any(|field| matches!((self.value(field), other.value(field)), (Some(x), Some(y)) if x != y))
        {
            return false;
        }
        if !same_key && (!same_doi || a.title().is_empty() || a.title() != b.title()) {
            return a.likely(b);
        }
        a.same_for_merge(b, same_isbn)
            || ours.text() == theirs.text() && a == b && self.value("title") == other.value("title")
    }

    fn clash(&self, other: &Self, ours: &str, theirs: &str) -> RenameReason {
        let mut details = Vec::new();
        if self.label == other.label {
            let differs = |name: &str| self.value(name) != other.value(name);
            details.extend(
                ["volume", "number", "issue", "pages"]
                    .into_iter()
                    .filter(|name| differs(name)),
            );
            if details.is_empty() {
                // Prefer a field present on both sides. Otherwise show the
                // first extra fact each copy gives.
                if let Some(name) = self
                    .fields
                    .keys()
                    .find(|name| other.fields.contains_key(*name) && differs(name))
                {
                    details.push(name);
                } else {
                    for work in [self, other] {
                        if let Some(name) = work.fields.keys().find(|name| differs(name)) {
                            details.push(name);
                        }
                    }
                }
            }
        }
        let label = |work: &Self| Label {
            text: work.label.clone(),
            details: details
                .iter()
                .filter_map(|&name| Some((name.to_owned(), work.fields.get(name)?.text.clone())))
                .collect(),
        };
        let (mut one, mut two) = (label(self), label(other));
        if one == two && ours != theirs {
            one.details.push(("type".into(), ours.into()));
            two.details.push(("type".into(), theirs.into()));
        }
        RenameReason::Clash(one, two)
    }

    fn has_date_part(&self, name: &str, value: &str) -> bool {
        if !DATE_PARTS.contains(&name) {
            return false;
        }
        let Some((year, month, day)) = self.value("date").and_then(simple_date) else {
            return name == "date" && self.value("year") == Some(value);
        };
        match name {
            "date" => simple_date(value)
                .is_some_and(|(y, m, d)| year == y && (m.is_none() || month == m) && (d.is_none() || day == d)),
            "year" => year == value,
            "month" => month.as_deref() == Some(value),
            _ => day.is_some_and(|day| day.trim_start_matches('0') == value.trim_start_matches('0')),
        }
    }

    fn compare(
        &self,
        other: &Self,
        entry: &Entry<'_>,
        other_key: &str,
        differences: &mut Vec<Difference>,
        new_key: impl Fn(&str) -> Option<String>,
    ) {
        for (name, theirs) in &other.fields {
            let part = matches!(name.as_str(), "year" | "month" | "day");
            // A written date takes precedence over separate parts.
            if part && other.fields.contains_key("date") {
                continue;
            }
            let linked;
            let theirs = if LINKS.contains(&name.as_str()) && theirs.resolved {
                let text = relinked_value(&theirs.text, &new_key);
                linked = Value {
                    plain: plain(name, &text),
                    text,
                    resolved: true,
                };
                &linked
            } else {
                theirs
            };
            let ours = self.fields.get_key_value(name).or_else(|| {
                self.fields
                    .iter()
                    .find(|(field, _)| canonical(field) == canonical(name))
            });
            // The resolver can combine inherited year, month and day into
            // one date. Compare parts without changing which field --take writes.
            if self.has_date_part(name, &theirs.plain) {
                continue;
            }
            if theirs.plain.is_empty() || ours.is_some_and(|(_, ours)| ours.plain == theirs.plain) {
                continue;
            }
            let previous = if name == "date" && !entry.has("date") {
                entry.written_date()
            } else if part && entry.has("date") {
                self.fields.get("date").map(|value| value.text.clone())
            } else {
                None
            };
            differences.push(Difference {
                key: entry.key.clone(),
                other_key: other_key.into(),
                field: ours.map_or(name, |(name, _)| name).clone(),
                ours: previous.or_else(|| ours.map(|(_, value)| value.text.clone())),
                theirs: theirs.text.clone(),
                resolved: theirs.resolved,
                taken: false,
            });
        }
    }
}

#[derive(Default)]
struct Index<'a> {
    keys: BTreeMap<String, Vec<usize>>,
    titles: BTreeMap<&'a [String], Vec<usize>>,
    dois: BTreeMap<&'a str, Vec<usize>>,
}

impl<'a> Index<'a> {
    fn add(&mut self, i: usize, key: &str, work: &'a Work) {
        for name in std::iter::once(key).chain(work.aliases()) {
            self.keys.entry(name.to_lowercase()).or_default().push(i);
        }
        let title = work.description.title();
        if !title.is_empty() {
            self.titles.entry(title).or_default().push(i);
        }
        if let Some(doi) = work.description.doi() {
            self.dois.entry(doi).or_default().push(i);
        }
    }

    fn candidates(&self, (entry, work): Item<'_>) -> impl Iterator<Item = usize> {
        let keys = std::iter::once(entry.key.as_str())
            .chain(work.aliases())
            .filter_map(move |key| self.keys.get(&key.to_lowercase()));
        let doi = work.description.doi().and_then(|doi| self.dois.get(doi));
        let title = self.titles.get(work.description.title());
        keys.chain(doi).chain(title).flatten().copied()
    }
}

// Index the link targets once, including abbreviations and concatenations.
// Like BibFile::key_unused, protect a missing parent from a new entry.
fn targets(works: &[Work]) -> BTreeMap<String, usize> {
    let mut targets = BTreeMap::new();
    for (i, work) in works.iter().enumerate() {
        for field in LINKS.iter().filter_map(|name| work.fields.get(*name)) {
            for key in field.text.split(',') {
                targets.entry(key.trim().to_lowercase()).or_insert(i);
            }
        }
    }
    targets
}

type Item<'a> = (&'a Entry<'a>, &'a Work);

/// Decide which copies agree before omitting any of them. If the first
/// description fits two incompatible works, it cannot identify either one.
fn matches(items: &[Item<'_>], ours: usize) -> (Vec<usize>, Vec<Vec<usize>>) {
    let mut index = Index::default();
    let mut matched: Vec<_> = (0..items.len()).collect();
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    let same = |i: usize, j: usize, shared_key| {
        let (entry, work) = items[i];
        work.same(items[j].1, entry, items[j].0, shared_key)
    };
    for (i, &(entry, work)) in items.iter().enumerate() {
        if i >= ours
            && let Some(found) = index.candidates(items[i]).find(|&j| same(j, i, false))
        {
            matched[i] = found;
            groups.entry(found).or_default().push(i);
            continue;
        }
        index.add(i, &entry.key, work);
    }
    let mut separate = Vec::new();
    for (root, copies) in groups {
        let disagree = copies
            .iter()
            .enumerate()
            .any(|(n, &i)| copies[..n].iter().any(|&j| !same(i, j, true)));
        // The incomplete description may itself be a copy, even one
        // encountered before the second possible match.
        let alternatives: BTreeSet<_> = copies
            .iter()
            .flat_map(|&i| {
                index
                    .candidates(items[i])
                    .filter(move |&j| j != root && same(j, i, false) && !same(root, j, false))
            })
            .collect();
        if disagree || !alternatives.is_empty() {
            for &i in &copies {
                matched[i] = i;
            }
            separate.push(std::iter::once(root).chain(alternatives).chain(copies).collect());
        }
    }
    (matched, separate)
}

/// Reserve our keys first. Decide where each incoming key points before
/// relinking chapters, including those that come before their books.
pub fn merge(into: &BibFile<'_>, other: &BibFile<'_>) -> Result<Merged, MergeProblem> {
    let mut merged = Merged::default();
    let (ours, our_strings) = read(into, true)?;
    let (theirs, their_strings) = read(other, false)?;
    let reserved = targets(&ours);
    let their_targets = targets(&theirs);
    let items: Vec<_> = into
        .entries()
        .iter()
        .zip(&ours)
        .chain(other.entries().iter().zip(&theirs))
        .collect();
    let (matched, separate) = matches(&items, ours.len());
    let mut owners = BTreeMap::new();
    let mut repeated = BTreeSet::new();
    let mut keys: Vec<_> = items.iter().map(|(entry, _)| entry.key.clone()).collect();
    let mut suffixes = BTreeMap::new();
    let mut here = BTreeMap::new();
    let mut adding = Vec::new();
    let mut shared = Vec::new();
    let mut incoming = BTreeMap::new();
    for (i, &(entry, work)) in items.iter().enumerate() {
        for name in std::iter::once(entry.key.as_str()).chain(work.aliases()) {
            let lower = name.to_lowercase();
            if i < ours.len() {
                if owners.insert(lower.clone(), i).is_some_and(|old| old != i) {
                    repeated.insert(lower);
                }
            } else if let Some(old) = incoming.insert(lower, i)
                && old != i
                && !(items[old].0.key.eq_ignore_ascii_case(name) && entry.key.eq_ignore_ascii_case(name))
            {
                return Err(MergeProblem::Repeated(name.into()));
            }
        }
    }
    let clash = |old: usize, i: usize| items[old].1.clash(items[i].1, &items[old].0.kind, &items[i].0.kind);
    for (i, &(entry, work)) in items.iter().enumerate().skip(ours.len()) {
        let lower = entry.key.to_lowercase();
        let old = owners.get(&lower).copied();
        let dest = matched[i];
        if dest != i {
            let key = &keys[dest];
            if repeated.contains(&key.to_lowercase()) || repeated.contains(&lower) {
                return Err(MergeProblem::Repeated(if repeated.contains(&lower) {
                    entry.key.clone()
                } else {
                    key.clone()
                }));
            }
            if dest < ours.len() {
                shared.push((dest, entry, work));
            }
            if let Some(old) = old.filter(|&old| old != dest) {
                merged.renamed.push(Renamed {
                    key: entry.key.clone(),
                    new_key: key.clone(),
                    reason: clash(old, i),
                });
            }
            if old == Some(dest) && entry.key != *key {
                merged.retained_aliases.insert(entry.key.clone());
            }
            merged.duplicates.push((entry.key.clone(), key.clone()));
            here.entry(lower).or_insert_with(|| key.clone());
            continue;
        }
        let taken = |key: &str| owners.contains_key(key) || reserved.contains_key(key) || into.key_taken(key);
        if taken(&lower) {
            let next = suffixes.entry(lower.clone()).or_insert_with(|| {
                ('a'..='z')
                    .map(|letter| letter.to_string())
                    .chain((1..).map(|n| n.to_string()))
            });
            let free = next
                .by_ref()
                .map(|suffix| format!("{}{suffix}", entry.key))
                .find(|candidate| {
                    let folded = candidate.to_lowercase();
                    !taken(&folded)
                        && !incoming.contains_key(&folded)
                        && !their_targets.contains_key(&folded)
                        && !other.key_taken(&folded)
                })
                .ok_or(MergeProblem::Unreadable)?;
            let reason = if let Some(old) = old {
                clash(old, i)
            } else if let Some(&j) = reserved.get(&lower) {
                RenameReason::MissingTarget(items[j].0.key.clone())
            } else {
                RenameReason::Reserved
            };
            merged.renamed.push(Renamed {
                key: entry.key.clone(),
                new_key: free.clone(),
                reason,
            });
            keys[i] = free;
        }
        let key = &keys[i];
        owners.insert(key.to_lowercase(), i);
        here.entry(lower).or_insert_with(|| key.clone());
        merged.added.push(key.clone());
        adding.push((entry, work, key.clone()));
    }
    for (i, &(_, work)) in items.iter().enumerate().skip(ours.len()) {
        let dest = matched[i];
        for alias in work.aliases() {
            let lower = alias.to_lowercase();
            let old = owners.get(&lower).copied();
            if repeated.contains(&lower) && dest != i {
                return Err(MergeProblem::Repeated(alias.into()));
            }
            if old == Some(dest) {
                continue;
            }
            let reason = if let Some(old) = old {
                clash(old, i)
            } else if let Some(&j) = reserved.get(&lower) {
                RenameReason::MissingTarget(items[j].0.key.clone())
            } else if dest == i {
                continue;
            } else {
                // An alias on a skipped entry is left out with it.
                RenameReason::Reserved
            };
            let key = &keys[dest];
            merged.renamed.push(Renamed {
                key: alias.into(),
                new_key: key.clone(),
                reason,
            });
            here.insert(lower, key.clone());
        }
    }
    for key in their_targets.keys() {
        if repeated.contains(key) && here.get(key).is_none_or(|new| new.to_lowercase() == *key) {
            return Err(MergeProblem::Repeated(key.clone()));
        }
    }
    merged.separate = separate
        .into_iter()
        .map(|group| group.into_iter().map(|i| keys[i].clone()).collect())
        .collect();
    // An incomplete expansion can still resolve to a key after appending.
    if !adding.is_empty()
        && ours.iter().any(|work| {
            LINKS
                .iter()
                .any(|name| work.fields.get(*name).is_some_and(|link| !link.resolved))
        })
    {
        return Err(MergeProblem::Unreadable);
    }
    let new_key = |old: &str| {
        here.get(&old.to_lowercase())
            .filter(|key| !key.eq_ignore_ascii_case(old))
            .cloned()
    };
    // The same text in a link can point to two different works. Compare
    // only once the destination of every key is known.
    for (i, entry, work) in shared {
        ours[i].compare(work, &into.entries()[i], &entry.key, &mut merged.differences, new_key);
    }
    let chunks = copied(
        &our_strings,
        &their_strings,
        adding,
        other.entries().is_empty(),
        new_key,
    )?;
    merged.text = if chunks.is_empty() {
        into.text().to_owned()
    } else {
        into.append(&chunks.join("\n\n"))
    };
    Ok(merged)
}

#[cfg(test)]
thread_local! { static COMPARISONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

#[test]
fn merge_only_compares_plausible_candidates() {
    let books = |start| {
        (start..start + 40)
            .map(|i| format!("@book{{k{i},title={{Book {i}}}}}\n"))
            .collect::<String>()
    };
    COMPARISONS.set(0);
    let result = merge(&BibFile::read(&books(0)).unwrap(), &BibFile::read(&books(40)).unwrap()).unwrap();
    assert_eq!(result.added.len(), 40);
    assert_eq!(COMPARISONS.get(), 0);
}

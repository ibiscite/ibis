//! Compare the two copies before adding new entries. Match by entry, since
//! more than one of their entries may describe the same work.

use super::super::{
    Budget, Resolver, attachment_field, convert,
    dates::{DATE_PARTS, simple_date},
    lexer::{Field, RawEntry},
    parse_entry,
    project::LINKS,
};
use super::{
    BibFile, Description, Entry, Finding, FindingCode, LibraryId, Part, parse_string, relinked_value, split_blocks,
};
use crate::file::can_copy_link;
use biblatex::{Bibliography, ChunksExt};
use ibis_core::identifier::isbn13;
use ibis_core::summary::RecordSummary;
use ibis_os::panic_guard;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Merged {
    pub text: String,
    pub added: Vec<NewReference>,
    /// Unreadable entries, with their location in the original file.
    pub unreadable_ours: Vec<Finding>,
    pub unreadable_theirs: Vec<Finding>,
    pub missing_links: Vec<(String, String)>,
    pub only_ours: Vec<(String, String)>,
    pub formatting_only: usize,
    pub separate: Vec<Vec<String>>,
    pub duplicates: Vec<(String, String)>,
    /// A duplicate's key that already cites its destination through ids.
    pub retained_aliases: BTreeSet<String>,
    pub renamed: Vec<Renamed>,
    pub differences: Vec<Difference>,
    linked_additions: BTreeSet<String>,
    // Existing attachments and the intended files of newly linked entries, by final index.
    protected_files: BTreeMap<usize, String>,
    /// Destination names of entries referenced by each incoming paper.
    pub needs: BTreeMap<String, Vec<String>>,
    pub definitions_only: bool,
}

impl Merged {
    /// Check the actual combination of chosen fields, including effects
    /// inherited through more than one parent. Never edit an existing entry
    /// to compensate for a choice on another one.
    pub fn protect_files(&self, text: &mut String, original: usize) -> Result<Option<String>, MergeProblem> {
        if self.protected_files.is_empty() {
            return Ok(None);
        }
        for verify in [false, true] {
            let file = BibFile::read(text).map_err(|_| MergeProblem::Unreadable)?;
            let Parsed { entries, macros, .. } = parse(text)?;
            let budget = Budget::for_input(text.len());
            let resolver = Resolver::new(macros, &entries, &budget);
            let mut changes = Vec::new();
            for (&i, expected) in &self.protected_files {
                let entry = file.entries().get(i).ok_or(MergeProblem::Unreadable)?;
                let actual = attachment_field(&resolver.resolve(i).fields).unwrap_or_default();
                if budget.exhausted() {
                    return Err(MergeProblem::Unreadable);
                }
                if actual == *expected {
                    continue;
                }
                if verify || i < original || !expected.is_empty() {
                    return Ok(Some(entry.key.clone()));
                }
                // A newly added child had no attachment. Block a file
                // introduced by a chosen link, then recheck its descendants.
                changes.push((i, entry.edited_text(&[("file", Some("{}".into()))])));
            }
            if changes.is_empty() {
                break;
            }
            *text = file.with_entries(&changes);
        }
        Ok(None)
    }

    /// Whether a choice can affect other entries, names or parts of a date.
    pub fn needs_plan(&self, key: &str, field: Option<&str>) -> bool {
        match field {
            Some(field) => LINKS.contains(&field) || matches!(field, "ids" | "date" | "year" | "month" | "day"),
            None => self.linked_additions.contains(&key.to_lowercase()),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct NewReference {
    pub omitted_files: Vec<String>,
    pub aliases: Vec<String>,
    pub key: String,
    pub other_key: String,
    pub by: String,
    pub title: String,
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
    pub incoming: bool,
    pub line: usize,
    pub text: String,
    pub details: Vec<(String, String)>,
}

/// The other file offers a value for one field on our key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub index: usize,
    pub repeated: Option<(String, Vec<String>)>,
    pub effects: Vec<LinkEffect>,
    pub by: String,
    pub key: String,
    pub other_key: String,
    pub field: String,
    pub ours: Option<String>,
    pub theirs: String,
    /// An unknown abbreviation has no safe literal to write.
    pub resolved: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum MergeProblem {
    StringConflict(String),
    Repeated(String),
    Unreadable,
}

pub(super) struct Definition<'a> {
    pub name: String,
    pub text: &'a str,
    pub uses: Vec<String>,
    value: Option<String>,
}

struct Addition<'a> {
    entry: &'a Entry<'a>,
    work: &'a Work,
    key: String,
    edits: Vec<(&'a str, Option<String>)>,
}

/// Walk back from each copied entry to the definitions in scope there.
/// A definition captures earlier abbreviations at its own position.
fn copied(
    ours: &[Definition<'_>],
    theirs: &[Definition<'_>],
    mut adding: Vec<Addition<'_>>,
    strings_only: bool,
    new_key: impl Fn(&str) -> Option<String>,
) -> Result<Vec<String>, MergeProblem> {
    let ours: BTreeMap<_, _> = ours.iter().map(|d| (&d.name, &d.value)).collect();
    let mut needed = BTreeSet::new();
    let mut chunks = Vec::new();
    for epoch in (0..=theirs.len()).rev() {
        while let Some(Addition {
            entry,
            work,
            key,
            mut edits,
        }) = adding.pop_if(|a| a.work.epoch == epoch)
        {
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
            needed.extend(entry.abbreviations(&edits).map(str::to_owned));
            let mut text = entry.edited_text(&edits);
            if edits.iter().any(|(name, _)| attachment(name)) && (entry.has("crossref") || entry.has("xdata")) {
                // After removing even repeated fields, one empty value
                // blocks both inherited files and the BibDesk fallback.
                let stripped = BibFile::read(&text).map_err(|_| MergeProblem::Unreadable)?;
                let [clean] = stripped.entries() else {
                    return Err(MergeProblem::Unreadable);
                };
                text = clean.edited_text(&[("file", Some("{}".into()))]);
            }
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

fn unsafe_links(fields: &[String], folders: Option<(&Path, &Path)>) -> Result<Vec<String>, MergeProblem> {
    let Some((ours, theirs)) = folders.filter(|(ours, theirs)| ours != theirs) else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    let mut safe = true;
    for field in fields {
        for token in crate::attachments::all_file_tokens(field).ok_or(MergeProblem::Unreadable)? {
            // As in attachment_path, /papers/item.pdf still takes its drive
            // from the library folder on Windows.
            if let Some(path) = &token.path
                && !Path::new(path).is_absolute()
            {
                safe &= can_copy_link(ours, theirs, path);
            }
            let name = token.path.unwrap_or(token.written);
            if !name.trim().is_empty() {
                names.push(name);
            }
        }
    }
    Ok(if safe { Vec::new() } else { names })
}

/// Replacing a parent can give a chapter another file, even overriding
/// its own BibDesk fields. Compare what the reader opens after relinking.
fn check_inherited_files(
    merged: &mut Merged,
    original: usize,
    children: &BTreeMap<String, &Work>,
    folders: Option<(&Path, &Path)>,
) -> Result<(), MergeProblem> {
    if children.is_empty() {
        return Ok(());
    }
    let file = BibFile::read(&merged.text).map_err(|_| MergeProblem::Unreadable)?;
    let Parsed { entries, macros, .. } = parse(&merged.text)?;
    let budget = Budget::for_input(merged.text.len());
    let resolver = Resolver::new(macros, &entries, &budget);
    let mut changes = Vec::new();
    let mut added = merged
        .added
        .iter_mut()
        .map(|a| (a.key.as_str(), &mut a.omitted_files))
        .collect::<BTreeMap<_, _>>();
    for (i, entry) in file.entries().iter().enumerate().skip(original) {
        let Some(work) = children.get(&entry.key) else { continue };
        if entry.has("file") {
            // An explicit value, including the empty one after an omission, wins.
            continue;
        }
        let after = attachment_field(&resolver.resolve(i).fields);
        if budget.exhausted() {
            return Err(MergeProblem::Unreadable);
        }
        let before = &work.effective_file;
        let unsafe_names = unsafe_links(before.as_slice(), folders)?;
        // Even when they agree now, a later field choice can add a
        // crossref to the parent and hide the child's BibDesk fields.
        if before == &after && unsafe_names.is_empty() && !entry.has("bdsk-file-1") {
            merged.protected_files.insert(i, before.clone().unwrap_or_default());
            continue;
        }
        let omitted = added.get_mut(entry.key.as_str()).ok_or(MergeProblem::Unreadable)?;
        let value = if !unsafe_names.is_empty() {
            **omitted = unsafe_names;
            String::new()
        } else if let Some(path) = before {
            // Never interpolate arbitrary BibDesk data as BibTeX syntax.
            if path.contains(['{', '}']) || path.ends_with('\\') || path.chars().any(char::is_control) {
                omitted.push(path.clone());
                String::new()
            } else {
                path.clone()
            }
        } else {
            String::new()
        };
        changes.push((i, entry.edited_text(&[("file", Some(format!("{{{value}}}")))])));
        merged.protected_files.insert(i, value);
    }
    if !changes.is_empty() {
        merged.text = file.with_entries(&changes);
    }
    Ok(())
}

struct Value {
    text: String,
    plain: String,
    resolved: bool,
}

struct Work {
    unreadable: bool,
    effective_file: Option<String>,
    attachments: Vec<String>,
    invalid_day: bool,
    epoch: usize,
    description: Description,
    line: usize,
    by: String,
    title: String,
    label: String,
    fields: BTreeMap<String, Value>,
}

fn attachment(name: &str) -> bool {
    name == "file" || name.starts_with("bdsk-file-")
}

fn local(name: &str) -> bool {
    attachment(name)
        || matches!(
            name,
            "pdf" | "local-url" | "date-added" | "date-modified" | "timestamp" | "owner" | "groups"
        )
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

pub(super) struct Parsed<'a> {
    pub entries: Vec<RawEntry<'a>>,
    pub macros: Vec<(String, Vec<Part<'a>>)>,
    pub definitions: Vec<Definition<'a>>,
}

pub(super) fn parse(text: &str) -> Result<Parsed<'_>, MergeProblem> {
    let mut definitions = Vec::new();
    let mut macros = Vec::new();
    let mut entries = Vec::new();
    for block in split_blocks(text).0 {
        match block.kind.as_str() {
            "comment" | "preamble" => (),
            "string" => {
                if let Some((name, parts)) = parse_string(&block) {
                    let uses = parts.iter().filter_map(Part::name).map(str::to_owned).collect();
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
    Ok(Parsed {
        entries,
        macros,
        definitions,
    })
}

fn file_field(path: &'static str) -> Field<'static> {
    Field {
        name: "file".into(),
        parts: vec![Part::Text(path.into())],
    }
}

/// Does an entry without a file of its own open the one `entry` writes? None when
/// Ibis can't tell. An explicit file on a child wins, even when it is empty.
pub fn file_is_shared(file: &BibFile<'_>, entry: &Entry<'_>) -> Option<bool> {
    let Parsed { entries, macros, .. } = parse(file.text()).ok()?;
    let budget = Budget::for_input(file.text().len());
    let resolver = Resolver::new(macros, &entries, &budget);
    let selected = resolver.find(&entry.key)?;
    let empty = file_field("");
    for (i, child) in entries.iter().enumerate() {
        if i == selected || child.kind == "xdata" || !child.links() || child.has("file") {
            continue;
        }
        let current = attachment_field(&resolver.resolve(i).fields);
        let cleared = attachment_field(&resolver.resolve_with(i, Some((selected, &empty))).fields);
        if budget.exhausted() {
            return None;
        }
        if current != cleared {
            return Some(true);
        }
    }
    Some(false)
}

/// The places of the entries in which a first `file` field would hide files that
/// open now: the entry's BibDesk files, those of a parent, or those of an entry
/// that would inherit the new field. Where Ibis can't tell, the entry is among them.
/// None when the file can't be read.
pub fn first_file_hides(file: &BibFile<'_>) -> Option<BTreeSet<usize>> {
    let Parsed { entries, macros, .. } = parse(file.text()).ok()?;
    let budget = Budget::for_input(file.text().len());
    let resolver = Resolver::new(macros, &entries, &budget);
    // No library that Ibis changes holds this character, so it is like no file there.
    let first = file_field("\0");
    let mut hides = BTreeSet::new();
    // Trying every parent of an entry may cost half, so that the others are still read.
    let reserve = budget.left() / 2;
    for (i, entry) in entries.iter().enumerate().filter(|(_, entry)| !entry.has("file")) {
        if entry.fields.iter().any(|field| field.name.starts_with("bdsk-file-")) {
            hides.insert(i);
        }
        if !entry.links() {
            continue;
        }
        let resolved = resolver.resolve(i);
        let current = attachment_field(&resolved.fields);
        if current.is_some()
            || resolved
                .problems
                .iter()
                .any(|problem| matches!(problem.field, Some("file" | "crossref" | "xdata")))
        {
            hides.insert(i);
        }
        if current.is_none() || entry.kind == "xdata" {
            continue;
        }
        // Whatever this entry opens, a new field in any entry it inherits from may win.
        let mut above = BTreeSet::from([i]);
        let mut waiting = vec![i];
        while let Some(at) = waiting.pop() {
            for parent in resolver.linked(at, &["crossref", "xdata"]) {
                if above.insert(parent) {
                    waiting.push(parent);
                }
            }
        }
        for parent in above {
            if parent == i || entries[parent].has("file") || hides.contains(&parent) {
                continue;
            }
            let wins = || attachment_field(&resolver.resolve_with(i, Some((parent, &first))).fields) != current;
            if budget.left() < reserve || wins() {
                hides.insert(parent);
            }
        }
        if budget.exhausted() {
            return None;
        }
    }
    (!budget.exhausted()).then_some(hides)
}

/// Use the reader's macro scope and inherited description, but only offer
/// fields actually written on this entry. Keep TeX intact for a chosen value.
fn read<'a>(file: &BibFile<'a>, inherit: bool) -> Result<(Vec<Work>, Vec<Definition<'a>>), MergeProblem> {
    let Parsed {
        entries,
        macros,
        mut definitions,
    } = parse(file.text())?;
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
        let mut attachments = Vec::new();
        for (field, (_, written)) in entry.fields.iter().zip(raw.fields()) {
            let name = &field.name;
            if !inherit && attachment(name) {
                // Resolve each occurrence separately. The effective value
                // alone would hide earlier fields with the same name.
                let value = resolver.expand(name, &field.parts, entry.macro_epoch, &mut Vec::new(), false);
                if name == "file" {
                    attachments.push(convert::literal_value(&value));
                } else if let Some(path) = super::super::bibdesk_file(&value) {
                    attachments.push(path);
                }
            }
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
        let decoded = panic_guard::attempt(|| {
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
            let by = [summary.authors.first().map(|a| a.short.clone()), summary.year.clone()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            let title = summary.title.clone().unwrap_or_default();
            let author = summary.authors.first().map(|a| a.name.clone());
            let label = [author, summary.year, summary.title]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", ");
            Some((Description::of(&record.csl), by, title, label))
        })
        .ok()
        .flatten();
        let unreadable = decoded.is_none();
        let (description, by, title, label) = decoded.unwrap_or_default();
        works.push(Work {
            unreadable,
            effective_file: if !raw.has("file") && (inherit || raw.has("crossref") || raw.has("xdata")) {
                attachment_field(&resolved.fields)
            } else {
                None
            },
            attachments,
            by: if by.is_empty() { entry.key.clone() } else { by },
            title,
            line: entry.line,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkEffect {
    pub key: String,
    pub field: String,
    pub before: String,
    pub after: String,
}

/// Index inheritance once. Resolve just the affected entries, with one
/// offer at a time so another offer cannot hide its effect.
fn effects(merged: &mut Merged, ours: &[Work], linked: &BTreeMap<String, usize>) -> Result<(), MergeProblem> {
    let link = |d: &Difference| matches!(d.field.as_str(), "crossref" | "xdata" | "ids");
    let mut offers = merged
        .differences
        .iter_mut()
        .filter(|d| {
            d.ours.is_none()
                && d.resolved
                && d.repeated.is_none()
                && (link(d) || linked.contains_key(&d.key.to_lowercase()))
        })
        .peekable();
    if offers.peek().is_none() {
        return Ok(());
    }
    let Parsed { entries, macros, .. } = parse(&merged.text)?;
    let budget = Budget::for_input(merged.text.len());
    let resolver = Resolver::new(macros, &entries, &budget);
    let mut children = vec![Vec::new(); entries.len()];
    for (i, work) in ours.iter().enumerate() {
        for parent in work.links().filter_map(|key| resolver.find(key)) {
            children[parent].push(i);
        }
    }
    let mut before = BTreeMap::new();
    for d in offers {
        let field = Field {
            name: d.field.clone(),
            parts: vec![Part::Text(d.theirs.clone().into())],
        };
        let mut pending = vec![d.index];
        let mut seen = BTreeSet::new();
        while let Some(i) = pending.pop() {
            if !seen.insert(i) {
                continue;
            }
            pending.extend(&children[i]);
            if i == d.index && !link(d) {
                continue;
            }
            let old = before.entry(i).or_insert_with(|| resolver.resolve(i).fields);
            let new = resolver.resolve_with(i, Some((d.index, &field))).fields;
            if budget.exhausted() {
                return Err(MergeProblem::Unreadable);
            }
            // A new inherited file takes precedence over an unchanged
            // BibDesk field. Show the effective paths, not the encoded data.
            if let Some(before) = attachment_field(old).filter(|path| !path.is_empty()) {
                let after = attachment_field(&new).unwrap_or_default();
                if before != after {
                    d.effects.push(LinkEffect {
                        key: entries[i].key.clone(),
                        field: "file".into(),
                        before,
                        after,
                    });
                }
            }
            for (name, value) in old.iter() {
                if attachment(name) || new.get(name) == Some(value) {
                    continue;
                }
                let before = convert::literal_value(value);
                let after = new.get(name).map(|v| convert::literal_value(v)).unwrap_or_default();
                if !before.trim().is_empty() && plain(name, &before) != plain(name, &after) {
                    d.effects.push(LinkEffect {
                        key: entries[i].key.clone(),
                        field: name.clone(),
                        before,
                        after,
                    });
                }
            }
        }
        d.effects.sort_by(|a, b| (&a.key, &a.field).cmp(&(&b.key, &b.field)));
    }
    Ok(())
}

/// Check only links this merge writes. A pre-existing broken link is not
/// permission to repair it or a reason to refuse an unrelated change.
pub fn missing_link(
    file: &BibFile<'_>,
    original: usize,
    fields: &BTreeSet<String>,
) -> Result<Option<(String, String)>, MergeProblem> {
    let changed = |i: usize, key: &str, name: &str| {
        LINKS.contains(&name) && (i >= original || fields.contains(&format!("{key}:{name}")))
    };
    if !file
        .entries()
        .iter()
        .enumerate()
        .any(|(i, e)| e.fields().any(|(n, _)| changed(i, &e.key, n)))
    {
        return Ok(None);
    }
    let (works, _) = read(file, false)?;
    let mut names = BTreeMap::new();
    for (entry, work) in file.entries().iter().zip(&works) {
        for key in std::iter::once(entry.key.as_str()).chain(work.aliases()) {
            *names.entry(key.to_lowercase()).or_insert(0usize) += 1;
        }
    }
    for (i, (entry, work)) in file.entries().iter().zip(&works).enumerate() {
        for name in LINKS {
            if !changed(i, &entry.key, name) {
                continue;
            }
            let Some(link) = work.fields.get(name) else { continue };
            if !link.resolved || entry.fields().filter(|(n, _)| *n == name).count() > 1 {
                return Err(MergeProblem::Unreadable);
            }
            for key in link.text.split(',').map(str::trim).filter(|k| !k.is_empty()) {
                if !file.defines(key) && names.get(&key.to_lowercase()) != Some(&1) {
                    let choice = if i >= original {
                        entry.key.clone()
                    } else {
                        format!("{}:{name}", entry.key)
                    };
                    return Ok(Some((choice, key.into())));
                }
            }
        }
    }
    Ok(None)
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
    fn links(&self) -> impl Iterator<Item = &str> {
        LINKS
            .into_iter()
            .filter_map(|name| self.fields.get(name))
            .flat_map(|field| field.text.split(','))
            .map(str::trim)
            .filter(|key| !key.is_empty())
    }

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
            || a == b
                && self.value("title") == other.value("title")
                && (ours.text() == theirs.text()
                    || ours.key == theirs.key
                        && self.value("title").is_some()
                        && self.fields.len() == other.fields.len()
                        && self
                            .fields
                            .iter()
                            .all(|(name, value)| other.fields.get(name).is_some_and(|v| v.plain == value.plain)))
    }

    fn clash(&self, other: &Self, ours: &str, theirs: &str, incoming: bool) -> RenameReason {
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
        let label = |work: &Self, incoming| Label {
            incoming,
            line: work.line,
            text: work.label.clone(),
            details: details
                .iter()
                .filter_map(|&name| Some((name.to_owned(), work.fields.get(name)?.text.clone())))
                .collect(),
        };
        let (mut one, mut two) = (label(self, incoming), label(other, true));
        if one.text == two.text && one.details == two.details && ours != theirs {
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
        index: usize,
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
            let target = ours.map_or(name, |(field, _)| field);
            // Converting between a date and its parts replaces the whole group.
            let group = name == "date" || part && entry.has("date");
            let repeated = std::iter::once(target.as_str())
                .chain(DATE_PARTS.into_iter().filter(|_| group))
                .find_map(|field| {
                    let values: Vec<_> = entry.fields().filter(|(f, _)| *f == field).map(|(_, v)| v).collect();
                    (values.len() > 1).then(|| (field.to_owned(), values.into_iter().map(str::to_owned).collect()))
                });
            if repeated.is_none() && self.has_date_part(name, &theirs.plain) {
                continue;
            }
            if theirs.plain.is_empty() || repeated.is_none() && ours.is_some_and(|(_, ours)| ours.plain == theirs.plain)
            {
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
                index,
                by: self.by.clone(),
                key: entry.key.clone(),
                other_key: other_key.into(),
                field: target.clone(),
                repeated,
                effects: Vec::new(),
                ours: previous.or_else(|| {
                    ours.filter(|(_, value)| !value.plain.is_empty())
                        .map(|(_, value)| value.text.clone())
                }),
                theirs: theirs.text.clone(),
                resolved: theirs.resolved,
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
        if work.unreadable {
            continue;
        }
        if i >= ours
            && let Some(found) = index.candidates(items[i]).find(|&j| {
                // A stopped write may already have copied a sparse entry.
                // Require the collision, a generated suffix and an exact copy.
                let old = items[j].0;
                same(j, i, false)
                    || j < ours
                        && old.key.strip_prefix(entry.key.as_str()).is_some_and(|suffix| {
                            matches!(suffix.as_bytes(), [b'a'..=b'z']) || suffix.parse::<usize>().is_ok_and(|n| n > 0)
                        })
                        && index.keys.contains_key(&entry.key.to_lowercase())
                        && items[j].1.description == work.description
                        && old.text() == entry.rekeyed(entry.text(), &old.key)
            })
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
pub fn merge(
    into: &BibFile<'_>,
    other: &BibFile<'_>,
    folders: Option<(&Path, &Path)>,
    omit: impl FnOnce(&Merged) -> BTreeSet<String>,
) -> Result<Merged, MergeProblem> {
    let mut merged = Merged::default();
    let (ours, our_strings) = read(into, true)?;
    let (theirs, their_strings) = read(other, false)?;
    merged.definitions_only = theirs.is_empty() && !their_strings.is_empty();
    let reserved = &into.links.targets;
    let their_targets = &other.links.targets;
    // Keep our original indexes for every field edit, including after an
    // unreadable entry. Its names still belong to it, but it cannot match.
    let mut items: Vec<_> = into.entries().iter().zip(&ours).collect();
    let mut blocked = BTreeSet::new();
    for (entry, work) in &items {
        if work.unreadable {
            merged
                .unreadable_ours
                .push(Finding::at(FindingCode::Malformed, work.line, Some(&entry.key)));
            blocked.insert(entry.key.to_lowercase());
            blocked.extend(work.aliases().map(str::to_lowercase));
        }
    }
    let incoming = other.entries().iter().zip(&theirs);
    let mut omitted = BTreeSet::new();
    for (i, (entry, work)) in incoming.clone().enumerate() {
        if work.unreadable {
            merged
                .unreadable_theirs
                .push(Finding::at(FindingCode::Malformed, work.line, Some(&entry.key)));
        }
        if work.unreadable || blocked.contains(&entry.key.to_lowercase()) {
            omitted.insert(i);
        }
    }
    // A child must not silently acquire our different parent under a skipped key.
    if !omitted.is_empty() {
        let mut children = BTreeMap::<_, Vec<_>>::new();
        for (i, work) in theirs.iter().enumerate() {
            for link in work.links() {
                children.entry(link.to_lowercase()).or_default().push(i);
            }
        }
        let mut pending: Vec<_> = omitted.iter().copied().collect();
        while let Some(i) = pending.pop() {
            let key = other.entries()[i].key.as_str();
            for name in std::iter::once(key).chain(theirs[i].aliases()) {
                for child in children.remove(&name.to_lowercase()).unwrap_or_default() {
                    if omitted.insert(child) {
                        merged
                            .missing_links
                            .push((other.entries()[child].key.clone(), name.to_owned()));
                        pending.push(child);
                    }
                }
            }
        }
    }
    items.extend(
        incoming
            .enumerate()
            .filter_map(|(i, item)| (!omitted.contains(&i)).then_some(item)),
    );
    let (matched, separate) = matches(&items, ours.len());
    let shared_keys: BTreeSet<_> = matched[ours.len()..].iter().copied().collect();
    merged.only_ours = ours
        .iter()
        .enumerate()
        .filter(|(i, work)| !work.unreadable && !shared_keys.contains(i))
        .map(|(i, work)| (items[i].0.key.clone(), work.by.clone()))
        .collect();
    let mut owners = BTreeMap::new();
    let mut repeated = BTreeSet::new();
    let mut keys: Vec<_> = items.iter().map(|(entry, _)| entry.key.clone()).collect();
    let mut suffixes = BTreeMap::new();
    let mut here = BTreeMap::<String, String>::new();
    let mut ambiguous = BTreeSet::new();
    let mut adding = Vec::new();
    let mut shared = Vec::new();
    let mut incoming = BTreeSet::new();
    let mut exact = BTreeMap::new();
    for (i, &(entry, work)) in items.iter().enumerate() {
        for name in std::iter::once(entry.key.as_str()).chain(work.aliases()) {
            let lower = name.to_lowercase();
            if i < ours.len() {
                if owners.insert(lower.clone(), i).is_some_and(|old| old != i) {
                    repeated.insert(lower);
                }
            } else {
                incoming.insert(lower);
                if let Some(old) = exact.insert(name, i)
                    && old != i
                    && !(items[old].0.key == name && entry.key == name)
                {
                    return Err(MergeProblem::Repeated(name.into()));
                }
            }
        }
    }
    let clash = |old: usize, i: usize| {
        items[old]
            .1
            .clash(items[i].1, &items[old].0.kind, &items[i].0.kind, old >= ours.len())
    };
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
            } else {
                merged.linked_additions.insert(key.to_lowercase());
            }
            if let Some(old) = old.filter(|&old| old != dest) {
                merged.renamed.push(Renamed {
                    key: entry.key.clone(),
                    new_key: key.clone(),
                    reason: clash(old, i),
                });
            }
            if old == Some(dest) && entry.key != *key && items[dest].1.aliases().any(|alias| alias == entry.key) {
                merged.retained_aliases.insert(entry.key.clone());
            }
            merged.duplicates.push((entry.key.clone(), key.clone()));
            if here
                .insert(entry.key.clone(), key.clone())
                .is_some_and(|prev| prev != *key)
            {
                ambiguous.insert(entry.key.clone());
            }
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
                        && !incoming.contains(&folded)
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
        if here
            .insert(entry.key.clone(), key.clone())
            .is_some_and(|prev| prev != *key)
        {
            ambiguous.insert(entry.key.clone());
        }
        // Reserve all destinations before applying choices. Leaving one out
        // must not change another entry's key or copy unused abbreviations.
        let mut edits = Vec::new();
        let omitted_files = unsafe_links(&work.attachments, folders)?;
        if !omitted_files.is_empty() {
            edits.extend(
                entry
                    .fields()
                    .filter(|(name, _)| attachment(name))
                    .map(|(name, _)| (name, None)),
            );
        }
        merged.added.push(NewReference {
            omitted_files,
            aliases: work.aliases().map(str::to_owned).collect(),
            key: key.clone(),
            other_key: entry.key.clone(),
            by: work.by.clone(),
            title: work.title.clone(),
        });
        adding.push(Addition {
            entry,
            work,
            key: key.clone(),
            edits,
        });
    }
    for (i, &(_, work)) in items.iter().enumerate().skip(ours.len()) {
        let dest = matched[i];
        for alias in work.aliases() {
            let lower = alias.to_lowercase();
            let old = owners.get(&lower).copied();
            if repeated.contains(&lower) && dest != i {
                return Err(MergeProblem::Repeated(alias.into()));
            }
            if old == Some(dest) && (keys[dest] == alias || items[dest].1.aliases().any(|name| name == alias)) {
                here.insert(alias.into(), alias.into());
                continue;
            }
            let reason = if old == Some(dest) {
                // The same paper owns a different spelling of this name.
                RenameReason::Reserved
            } else if let Some(old) = old {
                clash(old, i)
            } else if let Some(&j) = reserved.get(&lower) {
                RenameReason::MissingTarget(items[j].0.key.clone())
            } else if dest == i {
                here.insert(alias.into(), alias.into());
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
            here.insert(alias.into(), key.clone());
        }
    }
    // Keep spellings separate for links. Reservation alone folds case.
    let mut folded = BTreeMap::new();
    for (name, key) in &here {
        let value = (!ambiguous.contains(name)).then_some(key);
        folded
            .entry(name.to_lowercase())
            .and_modify(|old| *old = None)
            .or_insert(value);
    }
    let destination = |name: &str| {
        here.get(name)
            .or_else(|| folded.get(&name.to_lowercase()).copied().flatten())
    };
    for &(_, work) in &items[ours.len()..] {
        for name in work.links() {
            let lower = name.to_lowercase();
            let mapped = destination(name);
            if ambiguous.contains(name)
                || folded.contains_key(&lower) && mapped.is_none()
                || repeated.contains(&lower) && mapped.is_none_or(|new| new.to_lowercase() == lower)
            {
                return Err(MergeProblem::Repeated(name.into()));
            }
        }
    }
    merged.separate = separate
        .into_iter()
        .map(|group| group.into_iter().map(|i| keys[i].clone()).collect())
        .collect();
    let new_key = |old: &str| destination(old).filter(|key| key.as_str() != old).cloned();
    // The same text in a link can point to two different works. Compare
    // only once the destination of every key is known.
    for (i, entry, work) in shared {
        let before = merged.differences.len();
        let original = &into.entries()[i];
        ours[i].compare(work, i, original, &entry.key, &mut merged.differences, new_key);
        if before == merged.differences.len()
            && original.key == entry.key
            && original.text() != entry.text()
            && ours[i].fields.iter().all(|(name, value)| {
                value.plain.is_empty()
                    || work
                        .fields
                        .iter()
                        .any(|(field, other)| canonical(field) == canonical(name) && other.plain == value.plain)
                    || work.has_date_part(name, &value.plain)
            })
        {
            merged.formatting_only += 1;
        }
    }
    // Keys are reserved before omissions. Ordinary independent additions
    // can be unticked without planning the file again.
    for (addition, reference) in adding.iter_mut().zip(&mut merged.added) {
        // Use the same surviving aliases for the dependency index and the copy.
        let count = reference.aliases.len();
        reference.aliases.retain(|alias| new_key(alias).is_none());
        if reference.aliases.len() != count {
            let kept = reference.aliases.join(", ");
            let value = (!kept.is_empty()).then(|| format!("{{{kept}}}"));
            addition.edits.push(("ids", value));
        }
        let targets: Vec<_> = addition
            .work
            .links()
            .map(|name| new_key(name).unwrap_or_else(|| name.to_owned()))
            .collect();
        if !targets.is_empty()
            || !reference.aliases.is_empty()
            || their_targets.contains_key(&reference.other_key.to_lowercase())
            || (!their_strings.is_empty() && addition.entry.abbreviations(&addition.edits).next().is_some())
        {
            merged.linked_additions.insert(reference.key.to_lowercase());
        }
        if !targets.is_empty() {
            merged.needs.insert(reference.key.clone(), targets);
        }
    }
    merged
        .linked_additions
        .extend(merged.renamed.iter().map(|r| r.new_key.to_lowercase()));
    for d in &merged.differences {
        if d.field == "ids" {
            merged
                .linked_additions
                .extend(d.theirs.split(',').map(|name| name.trim().to_lowercase()));
        }
    }
    let leave = omit(&merged);
    adding.retain(|a| !leave.contains(&a.key));
    // An incomplete expansion can still resolve to a key after appending.
    if !adding.is_empty() && into.unread_link().is_some() {
        return Err(MergeProblem::Unreadable);
    }
    let children = adding
        .iter()
        .filter(|a| !a.entry.has("file") && (a.entry.has("crossref") || a.entry.has("xdata")))
        .map(|a| (a.key.clone(), a.work))
        .collect();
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
    for (i, work) in ours.iter().enumerate() {
        if let Some(path) = &work.effective_file
            && !path.is_empty()
        {
            merged.protected_files.insert(i, path.clone());
        }
    }
    check_inherited_files(&mut merged, ours.len(), &children, folders)?;
    effects(&mut merged, &ours, reserved)?;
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
    let result = merge(
        &BibFile::read(&books(0)).unwrap(),
        &BibFile::read(&books(40)).unwrap(),
        None,
        |_| BTreeSet::new(),
    )
    .unwrap();
    assert_eq!(result.added.len(), 40);
    assert_eq!(COMPARISONS.get(), 0);
}

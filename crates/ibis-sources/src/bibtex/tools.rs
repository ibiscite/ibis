//! Checks and whole-file changes for a `.bib` file a person keeps by hand.
//! Every change works on entries alone: `@comment` blocks (BibDesk and JabRef
//! groups), `@string`, `@preamble` and the text between blocks keep their
//! bytes and order, and [`keeps_directives`] proves it before anything is
//! written. Nothing here reads or writes a file.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use ibis_core::contract::LibraryId;
use ibis_core::same_paper::{self, Description};

use super::edit::{BibFile, Entry, lacks_key};
use super::lexer::{Part, field_spans, header_key, parse_string, split_blocks};
use super::project::LINKS;

/// Something `check` found, at the entry's line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Finding {
    pub code: FindingCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The field concerned; for a missing field, each name that would do,
    /// joined by “ or ”.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// The other keys a duplicate matches, the words to protect, or the key
    /// the file's pattern would give.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub with: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FindingCode {
    /// Bytes that are not UTF-8; the first is at `line`.
    NotUtf8,
    /// An entry that never closes or whose fields cannot be read.
    Malformed,
    MissingKey,
    DuplicateKey,
    DuplicateDoi,
    /// The same title, year and authors, and nothing that tells them apart.
    DuplicateTitle,
    MissingField,
    /// Capitals a style would lowercase, such as an acronym outside braces.
    UnprotectedCapitals,
    /// A key that does not follow the pattern most of the file's keys follow.
    KeyPattern,
}

impl Finding {
    fn at(code: FindingCode, line: usize, key: Option<&str>) -> Self {
        Self {
            code,
            line: Some(line),
            key: key.map(str::to_owned),
            field: None,
            with: Vec::new(),
        }
    }
}

/// Fields whose words a style may recase, so their capitals need braces.
const TITLE_FIELDS: [&str; 2] = ["title", "booktitle"];

/// The fields each entry type needs; each inner list is alternatives.
fn required(kind: &str) -> &'static [&'static [&'static str]] {
    const YEAR: &[&str] = &["year", "date"];
    match kind {
        "article" => &[&["author"], &["title"], &["journal", "journaltitle"], YEAR],
        "book" => &[&["author", "editor"], &["title"], &["publisher"], YEAR],
        "inproceedings" | "conference" => &[&["author"], &["title"], &["booktitle"], YEAR],
        "incollection" => &[&["author"], &["title"], &["booktitle"], &["publisher"], YEAR],
        "inbook" => &[&["author", "editor"], &["title"], YEAR],
        "phdthesis" | "mastersthesis" | "thesis" => &[&["author"], &["title"], &["school", "institution"], YEAR],
        "techreport" | "report" => &[&["author"], &["title"], &["institution"], YEAR],
        "online" | "electronic" | "www" => &[&["title"], &["url", "doi", "eprint"]],
        "unpublished" => &[&["author"], &["title"]],
        "manual" | "booklet" => &[&["title"]],
        _ => &[],
    }
}

/// The text inside a value's outer delimiters, when it is one literal.
pub fn inner(written: &str) -> Option<&str> {
    let close = match written.as_bytes().first()? {
        b'{' => '}',
        b'"' => '"',
        _ => return None,
    };
    super::lexer::single_literal(written, close)
}

/// A value as plain words: delimiters and braces dropped, parts joined.
fn plain(parts: &[Part<'_>]) -> String {
    parts
        .iter()
        .map(|part| match part {
            Part::Text(text) => text.replace(['{', '}'], ""),
            Part::Number(number) => number.clone(),
            Part::Macro(name) => name.clone(),
        })
        .collect()
}

/// Lowercase letters and digits, one space between words.
fn normal_words(text: &str) -> String {
    let text = text.replace('&', " and ").to_lowercase();
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Scan `inner` at brace depth 0 and call `word` with each word's byte range,
/// skipping command names such as `\LaTeX`.
fn top_level_words(inner: &str, mut word: impl FnMut(std::ops::Range<usize>)) {
    let mut depth = 0usize;
    let mut start: Option<usize> = None;
    let mut command = false;
    let mut previous = '\0';
    for (at, c) in inner.char_indices().chain(std::iter::once((inner.len(), ' '))) {
        let escaped = previous == '\\';
        let letter = c.is_alphanumeric() && at < inner.len();
        if letter && depth == 0 {
            if start.is_none() {
                start = Some(at);
                command = escaped;
            }
        } else if let Some(begun) = start.take()
            && !command
        {
            word(begun..at);
        }
        if !escaped {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        previous = if escaped && c == '\\' { '\0' } else { c };
    }
}

/// A word a style would recase wrongly: a capital after its first letter.
fn needs_braces(word: &str) -> bool {
    word.chars().skip(1).any(char::is_uppercase)
}

/// The words of a title value that need braces.
fn unprotected(inner: &str) -> Vec<String> {
    let mut found = Vec::new();
    top_level_words(inner, |range| {
        if needs_braces(&inner[range.clone()]) {
            found.push(inner[range].to_owned());
        }
    });
    found
}

fn protected(inner: &str) -> String {
    let mut ranges = Vec::new();
    top_level_words(inner, |range| {
        if needs_braces(&inner[range.clone()]) {
            ranges.push(range);
        }
    });
    let mut out = inner.to_owned();
    for range in ranges.into_iter().rev() {
        out.insert(range.end, '}');
        out.insert(range.start, '{');
    }
    out
}

/// What the tolerant scan knows of one entry.
struct Scanned {
    kind: String,
    key: String,
    line: usize,
    /// Lowercased name, plain value and the value as written.
    fields: Vec<(String, String, String)>,
}

impl Scanned {
    fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(field, ..)| field == name)
            .map(|(_, value, _)| value.as_str())
            .filter(|value| !value.trim().is_empty())
    }
}

/// Whether the entry is unreadable, including for lack of a key.
fn malformed(block: &super::lexer::Block<'_>) -> bool {
    !matches!(block.kind.as_str(), "comment" | "preamble" | "string")
        && field_spans(block.body)
            .filter(|_| block.complete && !block.kind.contains('}'))
            .is_none()
}

/// The line where each malformed entry starts.
pub fn malformed_lines(text: &str) -> Vec<usize> {
    split_blocks(text)
        .0
        .iter()
        .filter(|block| malformed(block))
        .map(|block| block.line)
        .collect()
}

/// `text` without its malformed entries, and the line where each one started.
/// Only for a file that is read, never one written back: the reader skips
/// these entries the same way.
pub fn readable(text: &str) -> (Cow<'_, str>, Vec<usize>) {
    let (blocks, _) = split_blocks(text);
    let mut kept = String::new();
    let mut from = 0;
    let mut lines = Vec::new();
    for block in blocks.iter().filter(|block| malformed(block)) {
        let start = block.text.as_ptr() as usize - text.as_ptr() as usize;
        kept.push_str(&text[from..start]);
        // A location shown for a later entry still names its original line.
        kept.extend(block.text.matches('\n'));
        from = start + block.text.len();
        lines.push(block.line);
    }
    if lines.is_empty() {
        return (Cow::Borrowed(text), lines);
    }
    kept.push_str(&text[from..]);
    (Cow::Owned(kept), lines)
}

/// Each missing key's insertion point and the separator to put after it.
fn keyless(text: &str) -> Vec<(usize, &'static str)> {
    let blocks = split_blocks(text).0;
    blocks
        .iter()
        .filter(|block| block.complete && !matches!(block.kind.as_str(), "comment" | "preamble" | "string"))
        .filter(|block| lacks_key(block.body))
        .map(|block| {
            let start = block.body.as_ptr() as usize - text.as_ptr() as usize;
            let blank = block.body.len() - block.body.trim_start().len();
            let (at, after) = match block.body[blank..].starts_with(',') {
                true => (blank, ""),
                false => (0, ","),
            };
            (start + at, after)
        })
        .collect()
}

/// `text` with the key `name` gives, by place in the file, to each entry that
/// lacks nothing else.
pub fn with_keys(text: &str, mut name: impl FnMut(usize) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (index, (at, after)) in keyless(text).into_iter().enumerate() {
        out.push_str(&text[done..at]);
        out.push_str(&name(index));
        out.push_str(after);
        done = at;
    }
    out.push_str(&text[done..]);
    out
}

/// Everything wrong with a file that can be told from its text alone.
pub fn check(bytes: &[u8]) -> Vec<Finding> {
    let mut findings = Vec::new();
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(error) => {
            let line = bytes[..error.valid_up_to()]
                .iter()
                .filter(|byte| **byte == b'\n')
                .count()
                + 1;
            findings.push(Finding::at(FindingCode::NotUtf8, line, None));
            String::from_utf8_lossy(bytes)
        }
    };
    let (blocks, _) = split_blocks(&text);
    let mut entries = Vec::new();
    for block in blocks
        .iter()
        .filter(|block| !matches!(block.kind.as_str(), "comment" | "preamble" | "string"))
    {
        match field_spans(block.body).filter(|_| block.complete && !block.kind.contains('}')) {
            Some((key, fields)) => entries.push(Scanned {
                kind: block.kind.clone(),
                key: block.body[key].to_owned(),
                line: block.line,
                fields: fields
                    .into_iter()
                    .map(|field| {
                        let written = block.body[field.value.clone()].to_owned();
                        (field.name, plain(&field.parts), written)
                    })
                    .collect(),
            }),
            None if block.complete && lacks_key(block.body) => {
                findings.push(Finding::at(FindingCode::MissingKey, block.line, None))
            }
            None => findings.push(Finding::at(FindingCode::Malformed, block.line, header_key(block.body))),
        }
    }
    duplicates(&text, &entries, &mut findings);
    for entry in &entries {
        let inherits = entry.get("crossref").is_some() || entry.get("xdata").is_some();
        for options in required(&entry.kind).iter().filter(|_| !inherits) {
            if options.iter().all(|name| entry.get(name).is_none()) {
                findings.push(Finding {
                    field: Some(options.join(" or ")),
                    ..Finding::at(FindingCode::MissingField, entry.line, Some(&entry.key))
                });
            }
        }
        for (name, _, written) in &entry.fields {
            let Some(inner) = inner(written).filter(|_| TITLE_FIELDS.contains(&name.as_str())) else {
                continue;
            };
            let words = unprotected(inner);
            if !words.is_empty() {
                findings.push(Finding {
                    field: Some(name.clone()),
                    with: words,
                    ..Finding::at(FindingCode::UnprotectedCapitals, entry.line, Some(&entry.key))
                });
            }
        }
    }
    findings.sort_by_key(|finding| (finding.line, finding.code));
    findings
}

fn duplicates(text: &str, entries: &[Scanned], findings: &mut Vec<Finding>) {
    let works = works(text);
    let mut keys: BTreeMap<String, Vec<&Scanned>> = BTreeMap::new();
    for entry in entries {
        keys.entry(entry.key.to_lowercase()).or_default().push(entry);
    }
    let mut dois: BTreeMap<&str, Vec<&Scanned>> = BTreeMap::new();
    let mut described = Vec::new();
    for entry in entries {
        // A repeated key is a finding of its own, and only its first entry is read.
        let key = entry.key.to_lowercase();
        if let Some(work) = works.get(&key).filter(|_| std::ptr::eq(keys[&key][0], entry)) {
            // Chapters that take the DOI of their book are not one work.
            let own = entry.get("doi").or(entry.get("url")).is_some();
            let doi = work.doi().filter(|_| own);
            if let Some(doi) = doi {
                dois.entry(doi).or_default().push(entry);
            }
            described.push(((entry, doi), work.clone()));
        }
    }
    let titles = same_paper::copies(described)
        .into_iter()
        // The same DOI throughout is already a finding.
        .filter(|copies| copies.iter().any(|(_, doi)| doi.is_none()))
        .map(|copies| copies.into_iter().map(|(entry, _)| entry).collect());
    let groups = keys.into_values().map(|group| (FindingCode::DuplicateKey, group));
    let groups = groups.chain(dois.into_values().map(|group| (FindingCode::DuplicateDoi, group)));
    for (code, group) in groups.chain(titles.map(|group| (FindingCode::DuplicateTitle, group))) {
        let [first, rest @ ..] = group.as_slice() else { continue };
        if !rest.is_empty() {
            findings.push(Finding {
                with: rest.iter().map(|entry| entry.key.clone()).collect(),
                ..Finding::at(code, rest[0].line, Some(&first.key))
            });
        }
    }
}

/// The non-entry blocks, `@comment`, `@string` and `@preamble`, in order.
pub fn directives(text: &str) -> Vec<&str> {
    split_blocks(text)
        .0
        .into_iter()
        .filter(|block| matches!(block.kind.as_str(), "comment" | "preamble" | "string"))
        .map(|block| block.text)
        .collect()
}

/// Whether every directive of `before` is in `after`, byte for byte and in
/// the same order. Groups that BibDesk and JabRef keep in `@comment` survive.
pub fn keeps_directives(before: &str, after: &str) -> bool {
    let mut after = directives(after).into_iter();
    directives(before)
        .into_iter()
        .all(|kept| after.by_ref().any(|block| block == kept))
}

fn literal_changes<'a>(
    entry: &Entry<'a>,
    fields: &[&str],
    mut change: impl FnMut(&str, &str) -> Option<String>,
) -> Option<String> {
    let changes: Vec<(&str, Option<String>)> = entry
        .fields()
        .filter(|(name, _)| fields.contains(name))
        .filter_map(|(name, written)| {
            let inner = inner(written)?;
            let new = change(name, inner).filter(|new| new != inner)?;
            let (open, close) = written.split_at(1);
            Some((name, Some(format!("{open}{new}{}", &close[close.len() - 1..]))))
        })
        .collect();
    (!changes.is_empty()).then(|| entry.edited_text(&changes))
}

/// Each name in a BibTeX name list, split on `and` outside braces, as written.
pub fn name_parts(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0usize, 0);
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            // Byte comparison: " and " is ASCII, so this never splits a character.
            byte if depth == 0
                && byte.is_ascii_whitespace()
                && bytes.len() > i + 4
                && bytes[i + 1..i + 4].eq_ignore_ascii_case(b"and")
                && bytes[i + 4].is_ascii_whitespace() =>
            {
                parts.push(value[start..i].trim());
                start = i + 5;
                i = start;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(value[start..].trim());
    parts
}

/// Each title's capitals that need it put in braces: `{DNA}`.
pub fn protect_capitals(file: &BibFile<'_>) -> String {
    let replaced: Vec<_> = file
        .entries()
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            literal_changes(entry, &TITLE_FIELDS, |_, inner| Some(protected(inner))).map(|text| (index, text))
        })
        .collect();
    file.with_entries(&replaced)
}

/// Each literal value of `fields` passed through `change`; `None` keeps it.
pub fn map_fields(file: &BibFile<'_>, fields: &[&str], mut change: impl FnMut(&str, &str) -> Option<String>) -> String {
    map_entry_fields(file, fields, |_, name, value| change(name, value))
}

/// [`map_fields`], also telling `change` each entry's key.
pub fn map_entry_fields(
    file: &BibFile<'_>,
    fields: &[&str],
    mut change: impl FnMut(&str, &str, &str) -> Option<String>,
) -> String {
    let replaced: Vec<_> = file
        .entries()
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            literal_changes(entry, fields, |name, value| change(&entry.key, name, value)).map(|text| (index, text))
        })
        .collect();
    file.with_entries(&replaced)
}

/// Each entry's key and its literal value of `field`, braces or quotes taken off.
pub fn field_values<'f>(file: &'f BibFile<'_>, field: &str) -> Vec<(&'f str, &'f str)> {
    file.entries()
        .iter()
        .flat_map(|entry| {
            entry
                .fields()
                .filter(|(name, _)| *name == field)
                .filter_map(|(_, written)| inner(written))
                .map(|value| (entry.key.as_str(), value))
        })
        .collect()
}

/// The path of every file an entry names, in `file` or as BibDesk keeps it.
/// None when one can't be told, such as a value put together from strings.
pub fn attached_paths(file: &BibFile<'_>) -> Option<Vec<String>> {
    let mut paths = Vec::new();
    for entry in file.entries() {
        if matches!(entry.literal("file"), Some(Err(_))) {
            return None;
        }
        for (name, written) in entry.fields() {
            if name == "file" {
                let tokens = crate::attachments::all_file_tokens(inner(written)?)?;
                paths.extend(tokens.into_iter().filter_map(|token| token.path));
            } else if name.starts_with("bdsk-file-") {
                paths.push(crate::bibdesk::relative_path(inner(written)?)?);
            }
        }
    }
    Some(paths)
}

/// Journal names written several ways take the spelling the file uses most,
/// or first when as often: “J. of Invented Studies” and “J of Invented
/// Studies” become one. Abbreviation lists are not consulted.
pub fn normalize_journals(file: &BibFile<'_>) -> String {
    const FIELDS: [&str; 2] = ["journal", "journaltitle"];
    let mut spellings: BTreeMap<String, Vec<(String, usize)>> = BTreeMap::new();
    for (name, written) in file.entries().iter().flat_map(Entry::fields) {
        let Some(inner) = inner(written).filter(|_| FIELDS.contains(&name)) else {
            continue;
        };
        let seen = spellings.entry(normal_words(inner)).or_default();
        match seen.iter_mut().find(|(spelling, _)| spelling == inner) {
            Some((_, count)) => *count += 1,
            None => seen.push((inner.to_owned(), 1)),
        }
    }
    map_fields(file, &FIELDS, |_, inner| {
        let seen = spellings.get(&normal_words(inner))?;
        let most = seen.iter().map(|(_, count)| *count).max()?;
        seen.iter()
            .find(|(_, count)| *count == most)
            .map(|(spelling, _)| spelling.clone())
    })
}

/// For each entry, how long the longest chain of entries is that inherit through it.
/// `links` names the entries each one inherits from.
fn ranks(links: &[Vec<usize>]) -> Vec<usize> {
    let mut waiting = vec![0; links.len()];
    for &parent in links.iter().flatten() {
        waiting[parent] += 1;
    }
    let mut ready: Vec<usize> = (0..links.len()).filter(|&at| waiting[at] == 0).collect();
    let mut ranks = vec![0; links.len()];
    while let Some(at) = ready.pop() {
        for &parent in &links[at] {
            ranks[parent] = ranks[parent].max(ranks[at] + 1);
            waiting[parent] -= 1;
            if waiting[parent] == 0 {
                ready.push(parent);
            }
        }
    }
    // Entries that inherit from each other in a circle have no order of their own.
    for (rank, _) in ranks.iter_mut().zip(waiting).filter(|(_, waiting)| *waiting > 0) {
        *rank = links.len();
    }
    ranks
}

/// [`ranks`] by the keys that `crossref` and `xdata` name.
fn named_ranks(file: &BibFile<'_>) -> Vec<usize> {
    let entries = file.entries();
    let keys: Vec<String> = entries.iter().map(|entry| entry.key.to_lowercase()).collect();
    let mut first = BTreeMap::new();
    for (at, key) in keys.iter().enumerate() {
        first.entry(key.as_str()).or_insert(at);
    }
    let mut links = vec![Vec::new(); entries.len()];
    for (entry, key) in entries.iter().zip(&keys) {
        let named = entry
            .fields()
            .filter(|(name, _)| matches!(*name, "crossref" | "xdata"))
            .filter_map(|(_, written)| inner(written));
        for parent in named.flat_map(|value| value.split(',')) {
            links[first[key.as_str()]].extend(first.get(parent.trim().to_lowercase().as_str()));
        }
    }
    let ranks = ranks(&links);
    keys.iter().map(|key| ranks[first[key.as_str()]]).collect()
}

/// Entries by key, each after all that inherit from it, as BibTeX needs.
fn order_with_parents<'f>(ranks: &[usize], entries: impl Iterator<Item = (usize, &'f Entry<'f>)>) -> Vec<usize> {
    let mut sorted: Vec<_> = entries.collect();
    sorted.sort_by_cached_key(|(index, entry)| (ranks[*index], entry.key.to_lowercase(), *index));
    sorted.into_iter().map(|(index, _)| index).collect()
}

/// Entries sorted by key within each `@string`-delimited section, in the places
/// entries stood; `@string`, `@comment` and `@preamble` blocks stay where they
/// are, so no entry moves above a macro it uses.
pub fn sorted(file: &BibFile<'_>) -> String {
    let entries = file.entries();
    let ranks = named_ranks(file);
    let base = file.text().as_ptr() as usize;
    let strings: Vec<usize> = split_blocks(file.text())
        .0
        .into_iter()
        .filter(|block| block.kind == "string")
        .map(|block| block.text.as_ptr() as usize - base)
        .collect();
    let epoch = |entry: &Entry<'_>| strings.partition_point(|&at| at < entry.place().start);
    let mut replaced = Vec::with_capacity(entries.len());
    let mut start = 0;
    while start < entries.len() {
        let section = epoch(&entries[start]);
        let mut end = start + 1;
        while end < entries.len() && epoch(&entries[end]) == section {
            end += 1;
        }
        let ordered = order_with_parents(
            &ranks,
            entries[start..end].iter().enumerate().map(|(i, e)| (start + i, e)),
        );
        for (slot, index) in (start..end).zip(ordered) {
            replaced.push((slot, entries[index].text().to_owned()));
        }
        start = end;
    }
    file.with_entries(&replaced)
}

/// `entry`'s text with each key its [`LINKS`] name changed as `new_key` says,
/// or none when it changes none.
fn relinked(entry: &Entry<'_>, new_key: impl Fn(&str) -> Option<String>) -> Option<String> {
    literal_changes(entry, &LINKS, |_, inner| Some(relinked_value(inner, &new_key)))
}

fn relinked_value(inner: &str, new_key: impl Fn(&str) -> Option<String>) -> String {
    inner
        .split(',')
        .map(|written| {
            let key = written.trim();
            new_key(key).map_or_else(|| written.to_owned(), |new| written.replacen(key, &new, 1))
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Keys named by groups or indirect links must stay reserved during a rename.
pub fn protected_keys(file: &BibFile<'_>) -> impl Fn(&str) -> bool {
    fn is_key_char(c: char) -> bool {
        c.is_alphanumeric() || "-_:./".contains(c)
    }
    let comments: Vec<String> = split_blocks(file.text())
        .0
        .into_iter()
        .filter(|block| block.kind == "comment")
        .map(|block| block.text.to_lowercase())
        .collect();
    let tokens: BTreeSet<String> = comments
        .iter()
        .flat_map(|comment| comment.split(|c| !is_key_char(c)))
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect();
    move |key: &str| {
        let needle = key.to_lowercase();
        if file.unread_link().is_some() || file.links.indirect.contains(&needle) {
            return true;
        }
        if needle.is_empty() {
            return false;
        }
        if needle.chars().all(is_key_char) {
            return tokens.contains(&needle);
        }
        let edge = |c: Option<char>| c.is_none_or(|c| !is_key_char(c));
        comments.iter().any(|comment| {
            comment.match_indices(&needle).any(|(at, _)| {
                edge(comment[..at].chars().next_back()) && edge(comment[at + needle.len()..].chars().next())
            })
        })
    }
}

/// Keys renamed, with every field naming them, such as `crossref`. A key that
/// a group or indirect reference names stays put. Returns the text and the
/// keys left as they were.
pub fn rekey(file: &BibFile<'_>, renames: &[(String, String)]) -> (String, Vec<String>) {
    let named = protected_keys(file);
    let (kept, renames): (Vec<_>, Vec<_>) = renames
        .iter()
        .partition(|(old, to)| named(old) || named(to) || file.links.targets.contains_key(&to.to_lowercase()));
    let new_key = |old: &str| {
        let mut matches = file
            .entries()
            .iter()
            .filter(|entry| entry.key.eq_ignore_ascii_case(old));
        let first = matches.next()?;
        let key = if matches.next().is_some() { old } else { &first.key };
        renames.iter().find(|(from, _)| from == key).map(|(_, to)| to.clone())
    };
    let replaced: Vec<_> = file
        .entries()
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let edited = relinked(entry, new_key);
            let renamed = renames.iter().find(|(old, _)| *old == entry.key);
            match (edited, renamed) {
                (None, None) => None,
                (text, Some((_, to))) => Some((
                    index,
                    entry.rekeyed(&text.unwrap_or_else(|| entry.text().to_owned()), to),
                )),
                (Some(text), None) => Some((index, text)),
            }
        })
        .collect();
    (
        file.with_entries(&replaced),
        kept.into_iter().map(|(old, _)| old.clone()).collect(),
    )
}

mod extract;
pub use extract::extract;
mod merge;
pub use merge::{
    Difference, Label, LinkEffect, MergeProblem, Merged, NewReference, RenameReason, Renamed, file_is_shared,
    first_file_hides, invalid_day, merge, missing_link,
};

/// What each entry of a file says of its work, by its lowercase key, with
/// what it takes from `@string` definitions and from a parent.
fn works(text: &str) -> BTreeMap<String, Description> {
    let library = LibraryId::digest(text.as_bytes());
    let budget = super::Budget::for_input(text.len());
    super::load_with_budget(&library, text, budget, None)
        .records
        .iter()
        .filter_map(|record| {
            Some((
                record.citation_key().ok()??.to_lowercase(),
                Description::of(&record.csl),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merge(ours: &BibFile<'_>, theirs: &BibFile<'_>) -> Result<Merged, MergeProblem> {
        super::merge(ours, theirs, None, |_| Default::default())
    }

    fn added(merged: &Merged) -> Vec<&str> {
        merged.added.iter().map(|entry| entry.key.as_str()).collect()
    }

    const FILE: &str = "@comment{jabref-meta: grouping:\n0 AllEntriesGroup:;\n1 StaticGroup:Lamps\\;0\\;vale2024\\;;\n}\n\
        @string{jis = {Journal of Invented Studies}}\n\n\
        @article{vale2024,\n  title = {Lanterns and DNA in the iPhone era},\n  author = {Vale, Mira},\n  journal = {J. of Invented Studies},\n  year = 2024,\n  doi = {10.5555/one},\n}\n\n\
        @article{fen2023,\n  title = {Bridges},\n  author = {Fen, Tavi},\n  journal = {J of Invented Studies},\n  year = 2023,\n}\n\n\
        @article{again2024,\n  title = {Lanterns},\n  author = {Vale, Mira},\n  journal = jis,\n  year = 2024,\n  doi = {https://doi.org/10.5555/ONE},\n}\n\n\
        @book{orphan,\n  title = {Untitled}\n}\n\n\
        @comment{BibDesk Static Groups{\n<string>vale2024</string>\n}}\n";

    fn read(text: &str) -> BibFile<'_> {
        BibFile::read(text).unwrap_or_else(|problem| panic!("{problem:?}"))
    }

    #[test]
    fn check_names_duplicates_missing_fields_capitals_and_damage() {
        let mut bytes = FILE.as_bytes().to_vec();
        bytes.extend_from_slice(b"@misc{latin, note = {caf\xe9}}\n@article{broken, title = {open\n");
        let found: Vec<_> = check(&bytes)
            .into_iter()
            .map(|finding| (finding.code, finding.key, finding.field, finding.with))
            .collect();
        let has = |code, key: &str| found.iter().any(|(c, k, ..)| *c == code && k.as_deref() == Some(key));
        assert!(found.iter().any(|(code, ..)| *code == FindingCode::NotUtf8));
        assert!(has(FindingCode::DuplicateDoi, "vale2024"));
        assert!(has(FindingCode::Malformed, "broken"));
        assert!(found.contains(&(
            FindingCode::MissingField,
            Some("orphan".into()),
            Some("author or editor".into()),
            vec![]
        )));
        assert!(found.contains(&(
            FindingCode::UnprotectedCapitals,
            Some("vale2024".into()),
            Some("title".into()),
            vec!["DNA".into(), "iPhone".into()]
        )));
    }

    #[test]
    fn check_and_merge_agree_on_what_is_one_paper() {
        let paper = |key: &str, title: &str, author: &str, more: &str| {
            format!(
                "@article{{{key}, title = {{{title}}}, author = {{{author}}}, journal = {{Tides}}, year = 2024{more}}}\n"
            )
        };
        let shores = |key: &str, more: &str| paper(key, "Invented Shores", "Vale, Mira", more);
        let titled = |key: &str, title: &str| paper(key, title, "Vale, Mira", "");
        let doi = ", doi = {10.5555/shores_1}";
        for (one, two, same) in [
            (
                shores("a", doi),
                shores("b", ", doi = {doi.org/10.5555/Shores_1}"),
                true,
            ),
            (shores("a", doi), shores("b", ", doi = {10.5555/shores\\_1}"), true),
            (
                shores("a", doi),
                shores("b", ", url = {https://doi.org/10.5555/shores_1}"),
                true,
            ),
            (
                shores("a", doi),
                shores("b", ", url = {https://doi.org/10.5555/two}"),
                false,
            ),
            (shores("a", doi), shores("b", ""), true),
            (titled("a", "Caf{\\'e} Shores"), titled("b", "Café Shores"), true),
            (
                titled("a", "The \\emph{Invented} Shores"),
                titled("b", "The Invented Shores"),
                true,
            ),
            (shores("a", ""), paper("b", "Invented Shores", "Fen, Tavi", ""), false),
            (shores("a", ", volume = 3"), shores("b", ", volume = 4"), false),
        ] {
            let merged = merge(&read(&one), &read(&two)).unwrap();
            assert_eq!(!merged.duplicates.is_empty(), same, "merge {one}{two}");
            let named = check(format!("{one}{two}").as_bytes())
                .iter()
                .any(|finding| matches!(finding.code, FindingCode::DuplicateDoi | FindingCode::DuplicateTitle));
            assert_eq!(named, same, "check {one}{two}");
        }
    }

    #[test]
    fn chapters_that_take_the_doi_of_their_book_are_not_doubles() {
        let chapter = |key: &str, title: &str| format!("@inbook{{{key}, crossref = {{book}}, title = {{{title}}}}}\n");
        let book = "@book{book, title = {Invented Tides}, editor = {Reed, Ana}, publisher = {Shore}, year = 2020, doi = {10.5555/tides}}";
        let doubles = |second: &str| {
            let file = chapter("one", "Low Water") + &chapter("two", second) + book;
            let found = check(file.as_bytes()).into_iter().map(|finding| finding.code);
            found
                .filter(|code| matches!(code, FindingCode::DuplicateDoi | FindingCode::DuplicateTitle))
                .collect::<Vec<_>>()
        };
        assert_eq!(doubles("High Water"), []);
        assert_eq!(doubles("Low Water"), [FindingCode::DuplicateTitle]);
    }

    #[test]
    fn every_change_keeps_comments_strings_and_groups() {
        let file = read(FILE);
        let protected = protect_capitals(&file);
        assert!(protected.contains("title = {Lanterns and {DNA} in the {iPhone} era}"));
        let journals = normalize_journals(&read(&protected));
        assert!(journals.contains("journal = {J. of Invented Studies},\n  year = 2023"));
        let sorted = sorted(&read(&journals));
        let keys: Vec<_> = read(&sorted).entries().iter().map(|entry| entry.key.clone()).collect();
        assert_eq!(keys, ["again2024", "fen2023", "orphan", "vale2024"]);
        let (rekeyed, kept) = rekey(
            &read(&sorted),
            &[
                ("vale2024".into(), "vale2024lanterns".into()),
                ("fen2023".into(), "fen2023bridges".into()),
            ],
        );
        // The groups name vale2024, so renaming it would empty them.
        assert_eq!(kept, ["vale2024"]);
        assert!(rekeyed.contains("@article{fen2023bridges,"));
        for text in [&protected, &journals, &sorted, &rekeyed] {
            assert!(keeps_directives(FILE, text), "{text}");
        }
    }

    #[test]
    fn merge_keeps_distinct_publications_under_a_shared_key() {
        let paper = |more: &str| format!("@article{{v,title={{Editorial}},year=2024,author={{Ada Vale}},{more}}}");
        for field in ["volume", "issue", "number", "pages"] {
            let one = paper(&format!("{field}=1"));
            let two = paper(&format!("{field}=2"));
            let result = merge(&read(&one), &read(&two)).unwrap();
            assert_eq!(added(&result), ["va"], "{field}");
            assert!(matches!(result.renamed[0].reason, RenameReason::Clash(..)));
        }
        let one = paper("pages={1--3}");
        let two = paper("pages={1--5}");
        assert_eq!(merge(&read(&one), &read(&two)).unwrap().differences[0].field, "pages");
    }

    #[test]
    fn merge_offers_the_print_year_of_one_doi_and_title() {
        let paper = |more: &str| format!("@article{{v,title={{Bay}},author={{Ada Vale}},{more}}}");
        let one = paper("doi={10.5555/bay},year=2020");
        let result = merge(&read(&one), &read(&paper("doi={10.5555/bay},year=2021"))).unwrap();
        assert!(result.added.is_empty() && result.renamed.is_empty(), "{result:?}");
        assert_eq!(result.differences[0].field, "year");
        let result = merge(&read(&one), &read(&paper("year=2021"))).unwrap();
        assert_eq!(added(&result), ["va"]);
    }

    #[test]
    fn merge_distinguishes_replaced_coauthors_from_added_ones() {
        let paper = |more: &str| format!("@article{{v,title={{Editorial}},year=2024,author={{Ada Vale and {more}}}}}");
        let one = paper("Ben Lake");
        for (authors, clash) in [
            ("May Fen", true),
            ("May Fen and Ben Lake", false),
            ("Ben Lake and May Fen", false),
        ] {
            let two = paper(authors);
            let result = merge(&read(&one), &read(&two)).unwrap();
            assert_eq!(
                result
                    .renamed
                    .iter()
                    .any(|r| matches!(r.reason, RenameReason::Clash(..))),
                clash,
                "{authors}"
            );
        }
    }

    #[test]
    fn merge_follows_expanded_links_and_refuses_unknown_targets() {
        let ours = read("@string{parent={elsewhere}}\n@book{proc,title={Ours}}");
        for link in ["parent", r#""p" # "roc""#] {
            let theirs = format!(
                "@string{{parent={{proc}}}}\n@inbook{{c,title={{Chapter}},crossref={link}}}\n@book{{proc,title={{Theirs}}}}"
            );
            let result = merge(&ours, &read(&theirs)).unwrap();
            assert!(result.text.contains("crossref={proca}"), "{}", result.text);
        }
        assert!(merge(&ours, &read("@inbook{c,crossref=unknown}")).is_err());
        assert!(merge(&read("@inbook{c,crossref={proc} # unknown}"), &ours).is_err());
    }

    #[test]
    fn merge_reserves_missing_parents_for_keys_and_suffixes() {
        for link in ["{pa}", "parent", r#""p" # "a""#] {
            let definition = if link == "parent" {
                "@string{parent={p} # {a}}\n"
            } else {
                ""
            };
            let ours = format!("{definition}@book{{p,title={{Ours}}}}\n@inbook{{c,crossref={link}}}");
            let result = merge(&read(&ours), &read("@book{p,title={Theirs}}")).unwrap();
            assert_eq!(added(&result), ["pb"], "{link}");
            let result = merge(&read(&ours), &read("@book{pa,title={Theirs}}")).unwrap();
            assert_eq!(added(&result), ["paa"], "{link}");
        }
    }

    #[test]
    fn merge_keeps_strings_in_scope_and_checks_exact_meanings() {
        let theirs =
            "@string{press={North}}\n@book{a,publisher=press}\n@string{press={South}}\n@book{b,publisher=press}";
        let result = merge(&read(""), &read(theirs)).unwrap();
        assert_eq!(
            result.text.split_whitespace().collect::<String>(),
            theirs.split_whitespace().collect::<String>()
        );
        let ours = read("@string{press={A+B}}");
        let theirs = read("@string{press={A-B}}\n@book{c,publisher=press}");
        assert_eq!(merge(&ours, &theirs), Err(MergeProblem::StringConflict("press".into())));
        let same = read("@string{press=\"A\" # {+B}}\n@book{c,publisher=press}");
        assert!(merge(&ours, &same).is_ok());
    }

    #[test]
    fn merge_compares_names_months_and_dates_as_read() {
        let book = |fields: &str| format!("@book{{a,doi={{10.5555/shore}},{fields}}}");
        for (a, b) in [
            ("author={Moss, Ada}", "author={Ada Moss}"),
            ("author={Moss, Ada and others}", "author={Ada Moss and others}"),
            ("month=jan", "month={1}"),
            ("month={1}", "month={January}"),
            ("year=2024", "date={2024}"),
            ("date={2024}", "year=2024"),
        ] {
            let result = merge(&read(&book(a)), &read(&book(b))).unwrap();
            assert!(
                result.differences.is_empty() && result.added.is_empty(),
                "{a} {b} {result:?}"
            );
        }
        let result = merge(&read(&book("year=2024")), &read(&book("date={2024-02}"))).unwrap();
        assert_eq!(result.differences[0].field, "date");
    }

    #[test]
    fn merge_compares_inherited_fields_including_date_parts() {
        let ours =
            "@book{p,title={Ocean},publisher={Green},year=2024,month=jan}\n@inbook{c,crossref={p},doi={10.5555/bay}}";
        let theirs = "@inbook{c,doi={10.5555/bay},publisher={Green},year=2024,month={1}}";
        let result = merge(&read(ours), &read(theirs)).unwrap();
        assert!(result.differences.is_empty(), "{result:?}");
        let result = merge(&read(ours), &read(&theirs.replace("Green", "Blue"))).unwrap();
        assert_eq!(result.differences[0].ours.as_deref(), Some("Green"));
    }

    #[test]
    fn merge_skips_the_same_work_and_carries_strings() {
        let other = "@string{pr = {Invented Press}}\n@article{copy, title = {Lanterns}, doi = {10.5555/one}}\n\
            @book{fen2023, title = {Other bridges}, publisher = pr, year = 2020}\n";
        let merged = merge(&read(FILE), &read(other)).unwrap_or_else(|problem| panic!("{problem:?}"));
        assert_eq!(merged.duplicates, [("copy".to_owned(), "vale2024".to_owned())]);
        assert_eq!(
            merged
                .renamed
                .iter()
                .map(|r| (r.key.as_str(), r.new_key.as_str()))
                .collect::<Vec<_>>(),
            [("fen2023", "fen2023a")]
        );
        assert!(merged.text.starts_with(FILE));
        assert!(
            merged
                .text
                .contains("@string{pr = {Invented Press}}\n\n@book{fen2023a,")
        );
        let clash = "@string{jis = {Another}}\n";
        assert_eq!(
            merge(&read(FILE), &read(clash)),
            Err(MergeProblem::StringConflict("jis".into()))
        );
    }

    #[test]
    fn extract_is_sorted_with_its_strings_and_parents() {
        let text = "@string{pr = {Invented Press}}\n@inproceedings{zed, crossref = {proc}, title = {Z}}\n\
            @proceedings{proc, title = {P}, publisher = pr}\n@misc{alpha, title = {A}}\n@misc{unused, title = {U}}\n";
        let (extracted, missing) = extract(&read(text), &["zed".into(), "alpha".into(), "absent".into()]).unwrap();
        assert_eq!(missing, ["absent"]);
        assert_eq!(
            extracted,
            "@string{pr = {Invented Press}}\n\n@misc{alpha, title = {A}}\n\n\
             @inproceedings{zed, crossref = {proc}, title = {Z}}\n\n@proceedings{proc, title = {P}, publisher = pr}\n"
        );
        assert_eq!(
            extract(&read(text), &["alpha".into(), "zed".into()]).unwrap().0,
            extracted
        );
    }

    #[test]
    fn a_parent_follows_every_entry_that_inherits_through_it() {
        let text = "@book{a, title = {A}}\n@misc{b, title = {B}}\n@inbook{u, crossref = {z}, title = {U}}\n\
            @book{z, crossref = {a}, title = {Z}}\n@misc{x, xdata = {y}}\n@misc{y, xdata = {x}}\n";
        let order = |text: &str| -> String { read(text).entries().iter().map(|entry| entry.key.as_str()).collect() };
        assert_eq!(order(&sorted(&read(text))), "buzaxy");
        // Only the entries that go along count.
        let keys = |keys: &str| keys.chars().map(String::from).collect::<Vec<_>>();
        assert_eq!(order(&extract(&read(text), &keys("zb")).unwrap().0), "bza");
        assert_eq!(order(&extract(&read(text), &keys("ub")).unwrap().0), "buza");
    }

    #[test]
    fn an_entry_with_very_many_parents_hides_no_offer_of_another() {
        let mut text = String::from("@misc{alone, title = {A}}\n@misc{last, file = {last.pdf}}\n");
        let mut keys = vec!["last".to_owned()];
        for at in 0..2000 {
            text += &format!("@xdata{{p{at}, note = {{N}}}}\n");
            keys.push(format!("p{at}"));
        }
        text += &format!("@misc{{child, xdata = {{{}}}}}\n", keys.join(", "));
        let hides = first_file_hides(&read(&text)).unwrap();
        assert!(!hides.contains(&0) && hides.contains(&2) && hides.contains(&2001));
    }

    #[test]
    fn extracted_entries_keep_the_meaning_a_string_had_for_them() {
        let text = "@string{jil = {Journal of Invented Light}}\n\n@string{long = jil # { and Lamps}}\n\n\
            @book{volume, title = {Lamps}, series = long, note = jil}\n\n\
            @string{jil = {Journal of Other Light}}\n\n@string{long = {Unrelated}}\n\n\
            @inbook{chapter, title = {Wicks}, note = jil, crossref = {volume}}\n\n@misc{after, title = {A}}\n";
        let of = |keys: &[&str]| {
            let keys: Vec<_> = keys.iter().map(|key| (*key).to_owned()).collect();
            extract(&read(text), &keys).unwrap().0
        };
        let extracted = of(&["chapter", "after"]);
        // BibTeX finds a parent only after its children.
        let at = |entry: &str| extracted.find(entry).unwrap();
        assert!(at("@misc{after") < at("@inbook{chapter") && at("@inbook{chapter") < at("@book{volume"));
        let described = |text: &str| {
            crate::bibtex::load_str(&LibraryId::digest(b"extracted"), text)
                .records
                .into_iter()
                .map(|record| (record.citation_key().unwrap().map(str::to_owned), record.csl.to_map()))
                .collect::<Vec<_>>()
        };
        let all = described(text);
        for one in described(&extracted) {
            assert!(all.contains(&one), "{one:?}\n{extracted}");
        }
        // Where no entry uses the name, nothing is written twice.
        assert_eq!(of(&["after"]).matches("@string").count(), 4);
    }

    #[test]
    fn extract_keeps_names_that_rest_on_other_names_or_refuses() {
        let text = "@string{a = {Zero}}\n@string{b = a # { B}}\n@string{a = {One}}\n@string{d = a # b}\n\
            @book{fen, title = {T}, publisher = a, series = b}\n@book{both, title = {U}, publisher = d, series = b}\n\
            @string{b = {Later}}\n@string{d = {Later}}\n";
        for keys in [vec!["fen"], vec!["both"], vec!["fen", "both"]] {
            let keys: Vec<_> = keys.into_iter().map(str::to_owned).collect();
            let (extracted, _) = extract(&read(text), &keys).unwrap();
            let described = |text: &str| {
                crate::bibtex::load_str(&LibraryId::digest(b"names"), text)
                    .records
                    .into_iter()
                    .map(|record| (record.citation_key().unwrap().map(str::to_owned), record.csl.to_map()))
                    .collect::<Vec<_>>()
            };
            let (all, found) = (described(text), described(&extracted));
            assert_eq!(found.len(), keys.len());
            for one in found {
                assert!(all.contains(&one), "{one:?}\n{extracted}");
            }
        }
        // A name used above its first definition has no meaning there, but would get one.
        let early = "@book{fen, title = {T}, publisher = late}\n@string{late = {Press}}\n";
        assert_eq!(
            extract(&read(early), &["fen".into()]),
            Err(crate::bibtex_edit::EditProblem::Altered)
        );
    }

    #[test]
    fn extract_takes_a_parent_named_by_a_string_and_no_key_that_fits_two() {
        let text = "@string{parent = {volume}}\n@book{volume, title = {Lamps}}\n\
            @inbook{chapter, title = {Wicks}, crossref = parent}\n@misc{Fen, title = {A}}\n@misc{fen, title = {B}}\n";
        let (extracted, missing) = extract(&read(text), &["CHAPTER".into(), "FEN".into()]).unwrap();
        assert_eq!(missing, ["FEN"]);
        assert!(
            extracted.ends_with("crossref = parent}\n\n@book{volume, title = {Lamps}}\n"),
            "{extracted}"
        );
    }

    #[test]
    fn merging_two_windows_files_keeps_their_line_ends() {
        let ours = "@misc{alpha,\r\n  title = {A},\r\n}\r\n";
        let theirs = "@misc{beta,\r\n  title = {B},\r\n}\r\n";
        let merged = merge(&read(ours), &read(theirs)).unwrap_or_else(|problem| panic!("{problem:?}"));
        assert_eq!(merged.text, format!("{ours}\r\n{theirs}"));
        let unix = ours.replace("\r\n", "\n");
        let merged = merge(&read(&unix), &read(theirs)).unwrap_or_else(|problem| panic!("{problem:?}"));
        assert_eq!(merged.text, format!("{unix}\n{}", theirs.replace("\r\n", "\n")));
    }

    #[test]
    fn a_merged_chapter_still_names_its_own_book() {
        let ours = "@book{proc, title = {Our Harbours}, year = 2020}\n@book{lamps, title = {Lamps}, author = {Lake, Ida}, year = 2021}\n";
        let theirs = "@inbook{one, crossref = {proc}, title = {One}}\n@inbook{two, xref = {lights}, title = {Two}}\n\
            @inbook{three, related = {one, proc}, title = {Three}}\n\
            @book{proc, title = {Their Bridges}, year = 2019}\n@book{lights, title = {Lamps}, author = {Lake, I.}, year = 2021}\n";
        let merged = merge(&read(ours), &read(theirs)).unwrap_or_else(|problem| panic!("{problem:?}"));
        assert_eq!(
            merged
                .renamed
                .iter()
                .map(|r| (r.key.as_str(), r.new_key.as_str()))
                .collect::<Vec<_>>(),
            [("proc", "proca")]
        );
        for written in [
            "@inbook{one, crossref = {proca}, title = {One}}",
            "@inbook{two, xref = {lamps}, title = {Two}}",
            "@inbook{three, related = {one, proca}, title = {Three}}",
        ] {
            assert!(merged.text.contains(written), "{}", merged.text);
        }
    }

    #[test]
    fn two_books_under_one_title_stay_two_and_a_chapter_keeps_its_own() {
        let book = |key: &str, author: &str| format!("@book{{{key}, title = {{Tides}}, {author}year = 2020}}\n");
        let chapter = "@inbook{part, crossref = {b}, title = {Part}}\n";
        for (ours, theirs) in [
            ("author = {Reed, Ada}, ", "author = {Lake, Ida}, "),
            ("author = {Reed, Ada}, ", ""),
            ("", ""),
        ] {
            let (ours, theirs) = (book("a", ours), book("b", theirs) + chapter);
            let merged = merge(&read(&ours), &read(&theirs)).unwrap_or_else(|problem| panic!("{problem:?}"));
            assert_eq!(merged.duplicates, [], "{theirs}");
            assert_eq!(added(&merged), ["b", "part"]);
            assert!(merged.text.contains(chapter.trim()), "{}", merged.text);
        }
        // One chapter in both files, each time of another book.
        let (ours, theirs) = (
            book("b", "author = {Reed, Ada}, ") + chapter,
            book("b", "author = {Lake, Ida}, ") + chapter,
        );
        let merged = merge(&read(&ours), &read(&theirs)).unwrap_or_else(|problem| panic!("{problem:?}"));
        assert_eq!(added(&merged), ["ba", "parta"]);
        assert!(
            merged.text.contains("@inbook{parta, crossref = {ba},"),
            "{}",
            merged.text
        );
    }

    #[test]
    fn every_field_that_names_an_entry_follows_it() {
        let text = "@set{both, entryset = {one, two}}\n@book{one, title = {A}, related = {two}}\n\
            @book{two, title = {B}}\n@inbook{part, xref = {two}, title = {C}}\n";
        let (rekeyed, _) = rekey(&read(text), &[("two".into(), "new2024".into())]);
        assert_eq!(rekeyed, text.replace("two", "new2024"));
        let (extracted, _) = extract(&read(text), &["both".into()]).unwrap();
        assert!(extracted.contains("@book{two,"), "{extracted}");
    }

    #[test]
    fn renaming_preserves_keys_named_by_indirect_links() {
        for field in LINKS {
            for value in ["parent", r#""o" # "ld""#] {
                let text = format!(
                    r#"@string{{parent = "old"}}
@book{{old,title={{First}}}}
@book{{other,title={{Second}}}}
@inbook{{child,{field} = {value}}}"#
                );
                let (after, kept) = rekey(
                    &read(&text),
                    &[("old".into(), "new".into()), ("other".into(), "second".into())],
                );
                assert_eq!(kept, ["old"]);
                assert_eq!(after, text.replace("other,", "second,"));
            }
        }
        let text = "@book{old,title={First}}\n@inbook{child,crossref=unknown}";
        let (after, kept) = rekey(&read(text), &[("old".into(), "new".into())]);
        assert_eq!(after, text);
        assert_eq!(kept, ["old"]);
    }

    #[test]
    fn sorting_and_renaming_keep_case_distinct_references() {
        let text = "@book{vale2024,title={South}}\n@book{Vale2024,title={North}}\n@book{child,crossref={vale2024}}\n@book{other,crossref={VALE2024}}\n@book{last,crossref={Vale2024}}";
        let ordered = sorted(&read(text));
        assert!(ordered.contains("vale2024,title={South}") && ordered.contains("Vale2024,title={North}"));
        let (changed, _) = rekey(&read(&ordered), &[("Vale2024".into(), "coast".into())]);
        assert_eq!(changed, ordered.replace("Vale2024", "coast"));
    }

    #[test]
    fn sorting_keeps_entries_after_macros_and_comments_beside_them() {
        let text = "@book{zebra2020, title = {Zebra}, year = {2020}}\n\n\
            % Journal abbreviations\n\
            @string{jis = {Journal of Invented Studies}}\n\n\
            @article{vale2024, title = {Vale}, journal = jis, year = {2024}}\n\n\
            @article{alpha2024, title = {Alpha}, journal = jis, year = {2024}}\n\n\
            @string{jis = {Journal of Other Studies}}\n\n\
            @article{beta2025, title = {Beta}, journal = jis, year = {2025}}\n";
        let out = sorted(&read(text));
        assert!(keeps_directives(text, &out), "{out}");
        assert!(
            out.contains("% Journal abbreviations\n@string{jis = {Journal of Invented Studies}}"),
            "{out}"
        );
        let first_macro = out.find("@string{jis = {Journal of Invented Studies}}").unwrap();
        let second_macro = out.find("@string{jis = {Journal of Other Studies}}").unwrap();
        let alpha = out.find("@article{alpha2024,").unwrap();
        let vale = out.find("@article{vale2024,").unwrap();
        let beta = out.find("@article{beta2025,").unwrap();
        assert!(
            first_macro < alpha && alpha < vale && vale < second_macro && second_macro < beta,
            "{out}"
        );
        let parsed = crate::bibtex::load_str(&LibraryId::digest(b"sorted"), &out);
        assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
        let journal = |key: &str| {
            parsed
                .records
                .iter()
                .find(|record| record.citation_key().ok().flatten() == Some(key))
                .and_then(|record| record.csl.get("container-title")?.as_str())
        };
        assert_eq!(journal("alpha2024"), Some("Journal of Invented Studies"));
        assert_eq!(journal("beta2025"), Some("Journal of Other Studies"));
    }

    #[test]
    fn protecting_capitals_leaves_macro_concatenation_untouched() {
        let text = "@string{myOrg = {Invented Institute}}\n\
            @article{macro2024,\n  title = \"Lanterns and \" # myOrg # \" in 2024\",\n  author = {Vale, Mira},\n  year = 2024,\n}\n\
            @article{tail2024,\n  title = \"Lanterns and \" # myOrg,\n  author = {Vale, Mira},\n  year = 2024,\n}\n\
            @article{plain2024,\n  title = \"Lanterns and DNA\",\n  author = {Vale, Mira},\n  year = 2024,\n}\n";
        let out = protect_capitals(&read(text));
        assert!(
            out.contains("title = \"Lanterns and \" # myOrg # \" in 2024\","),
            "{out}"
        );
        assert!(out.contains("title = \"Lanterns and \" # myOrg,"), "{out}");
        assert!(out.contains("title = \"Lanterns and {DNA}\","), "{out}");
        let capital_keys: Vec<_> = check(text.as_bytes())
            .into_iter()
            .filter(|finding| finding.code == FindingCode::UnprotectedCapitals)
            .filter_map(|finding| finding.key)
            .collect();
        assert_eq!(capital_keys, ["plain2024"]);
    }
}

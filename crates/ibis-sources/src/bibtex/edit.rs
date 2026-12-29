//! Changes to a `.bib` file's text that keep every byte outside what they
//! change. Only a file the key scan reads completely is
//! edited: a damaged entry could be anything, including the key a new entry
//! would take. An entry may still be added after damaged ones that are closed,
//! under a key none of them holds.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use super::dates::{DATE_PARTS, simple_date};
use super::lexer::{Part, field_spans, parse_string, split_blocks};
use super::project::{KeyScan, LINKS, built_in, key_is_delimited, scan};

/// Why a file or an entry cannot be edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditProblem {
    /// Some entry could not be read, or the file is past a read limit.
    Damaged,
    /// What starts on this line is never closed, so nothing after it is safe.
    NotClosed(usize),
    NotFound,
    /// Two entries have this key, perhaps in different letter case.
    Repeated,
    /// The value uses a macro or joins parts, so it is not plain text to edit.
    NotLiteral,
    /// Copied into a file of their own, some entries would say something else.
    Altered,
}

/// A `.bib` file read for editing.
pub struct BibFile<'a> {
    text: &'a str,
    scan: KeyScan,
    pub(super) links: Links,
    entries: Vec<Entry<'a>>,
    /// Where each part that could not be read, or that BibTeX may read an entry
    /// in, starts, and its text.
    unread: Vec<(usize, &'a str)>,
    /// Those of them that lack only a key, by place.
    keyless: Vec<usize>,
    /// Text that may hold a key beside those read: BibTeX reads an entry inside
    /// `@string`, `@preamble` and `@comment`, and a macro may give an alias.
    held: Vec<&'a str>,
}

/// First entry using each key, even if the entry it names is absent.
#[derive(Default)]
pub(super) struct Links {
    pub targets: BTreeMap<String, usize>,
    pub indirect: HashSet<String>,
    unread: Option<usize>,
}

/// One entry and where each of its parts is written in the file.
pub struct Entry<'a> {
    text: &'a str,
    newline: &'static str,
    /// Lowercased entry type, such as `article`.
    pub kind: String,
    pub key: String,
    block: Range<usize>,
    key_end: usize,
    fields: Vec<Field<'a>>,
}

/// Something in the file with a name of its own, or an entry that lacks only its
/// key.
pub struct Piece<'a> {
    pub name: Name,
    pub text: &'a str,
    pub place: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Name {
    /// A key, or an `ids` alias.
    Key(String),
    /// Of an `@string`, in lower case: BibTeX reads it in any.
    Macro(String),
    None,
}

/// Who needs a key or an `@string`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Need {
    /// The entry or `@string` of this name.
    By(String),
    /// Something that can't be read or followed may.
    CantTell,
}

struct Field<'a> {
    name: String,
    whole: Range<usize>,
    value: Range<usize>,
    parts: Vec<Part<'a>>,
}

/// Whether `key` stands in `text` in some letter case, not within a longer word.
fn names(text: &str, key: &str) -> bool {
    let (text, key) = (text.to_lowercase(), key.to_lowercase());
    text.match_indices(&key).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + key.len()..].chars().next();
        !before.into_iter().chain(after).any(char::is_alphanumeric)
    })
}

/// The value that joined `parts` give, followed through each `@string`.
fn joined(parts: &[Part<'_>], strings: &HashMap<String, Option<Vec<Part<'_>>>>, depth: usize) -> Option<String> {
    let mut value = String::new();
    for part in parts {
        match part {
            Part::Text(text) => value.push_str(text),
            Part::Number(number) => value.push_str(number),
            Part::Macro(name) if built_in(name) && !strings.contains_key(name) => value.push_str(name),
            Part::Macro(_) if depth > 20 => return None,
            Part::Macro(name) => {
                let inner = strings.get(&name.to_ascii_lowercase())?.as_ref()?;
                value.push_str(&joined(inner, strings, depth + 1)?);
            }
        }
    }
    Some(value)
}

/// Whether the body of an entry can be read once it has a key.
pub(super) fn lacks_key(body: &str) -> bool {
    let after = if body.trim_start().starts_with(',') { "" } else { "," };
    field_spans(body).is_none()
        && field_spans(&format!("key{after}{body}")).is_some_and(|(_, fields)| !fields.is_empty())
}

/// Text between entries that may be one, and the line where it would start.
fn gap(line: usize, text: &str) -> Option<(usize, &str)> {
    let at = text.find('@')?;
    Some((line + text[..at].matches('\n').count(), text))
}

/// Whether an entry opens a quoted value that nothing in it closes. BibTeX goes
/// on at the next entry, but Biber reads the rest of the file as that value.
fn lost_quote(text: &str) -> bool {
    let entry = &text[text.find('@').unwrap_or(0)..];
    if entry.get(..8).is_some_and(|kind| kind.eq_ignore_ascii_case("@comment")) {
        return false;
    }
    let mut depth = 0_i32;
    let mut quoted = false;
    for ch in entry.chars() {
        match ch {
            '{' | '(' if depth == 0 => depth = 1,
            '{' => depth += 1,
            '}' => depth -= 1,
            '"' if depth == 1 => quoted = !quoted,
            _ => {}
        }
    }
    quoted
}

impl<'a> BibFile<'a> {
    pub fn defines(&self, key: &str) -> bool {
        !self.scan.occurrences(key).is_empty() || self.scan.alias_line(key).is_some()
    }

    pub fn retains_keys(&self, old: &Self) -> bool {
        self.scan.retains(&old.scan)
    }

    pub fn read(text: &'a str) -> Result<Self, EditProblem> {
        let scan = scan(text);
        if !scan.complete() {
            return Err(EditProblem::Damaged);
        }
        Self::of(text, scan)
    }

    /// The file for adding entries at its end, which leaves every byte in it as
    /// it is. An entry that can't be read is no hindrance while it is closed:
    /// [`Self::unread`] has it, and no key it may hold is given out.
    pub fn for_adding(text: &'a str) -> Result<Self, EditProblem> {
        let scan = scan(text);
        if let Some(line) = scan.open {
            return Err(EditProblem::NotClosed(line));
        }
        if scan.limited || scan.full {
            return Err(EditProblem::Damaged);
        }
        let file = Self::of(text, scan)?;
        match file.unread.iter().find(|(_, text)| lost_quote(text)) {
            Some((line, _)) => Err(EditProblem::NotClosed(*line)),
            None => Ok(file),
        }
    }

    fn of(text: &'a str, scan: KeyScan) -> Result<Self, EditProblem> {
        // UTF-16 without its mark: each of its bytes passes for UTF-8, and text
        // written in UTF-8 would not belong.
        if text.contains('\0') {
            return Err(EditProblem::Damaged);
        }
        let (blocks, limited) = split_blocks(text);
        if limited {
            return Err(EditProblem::Damaged);
        }
        let mut entries = Vec::new();
        let mut macros = Vec::new();
        let mut damaged_string = false;
        let mut linked = Vec::new();
        let mut unread = Vec::new();
        let mut held = Vec::new();
        let mut keyless = Vec::new();
        let (mut end, mut end_line) = (0, 1);
        let file_newline = newline(text);
        for block in &blocks {
            let start = block.text.as_ptr() as usize - text.as_ptr() as usize;
            unread.extend(gap(end_line, &text[end..start]));
            end = start + block.text.len();
            end_line = block.line + block.text.matches('\n').count();
            if matches!(block.kind.as_str(), "comment" | "preamble" | "string") {
                if block.kind == "string" {
                    match parse_string(block) {
                        Some(definition) => macros.push(definition),
                        None => damaged_string = true,
                    }
                }
                held.push(block.text);
                unread.extend(Some((block.line, block.text)).filter(|(_, text)| text[1..].contains('@')));
                continue;
            }
            let body = block.body.as_ptr() as usize - text.as_ptr() as usize;
            let read = field_spans(block.body).filter(|_| !block.kind.contains('}') && key_is_delimited(block));
            let Some((key, fields)) = read else {
                // It is read but for its key, so it holds no other one.
                let plain = !block.text[1..].contains('@') && !names(block.text, "ids");
                if plain && block.complete && lacks_key(block.body) {
                    keyless.push(unread.len());
                }
                unread.push((block.line, block.text));
                continue;
            };
            let shift = |range: Range<usize>| range.start + body..range.end + body;
            if fields.iter().any(|field| LINKS.contains(&field.name.as_str())) {
                linked.push((entries.len(), block.line, macros.len(), damaged_string));
            }
            entries.push(Entry {
                text,
                newline: if block.text.contains('\n') {
                    newline(block.text)
                } else {
                    file_newline
                },
                kind: block.kind.clone(),
                key: block.body[key.clone()].to_owned(),
                block: start..start + block.text.len(),
                key_end: key.end + body,
                fields: fields
                    .into_iter()
                    .map(|field| Field {
                        name: field.name,
                        whole: shift(field.whole),
                        value: shift(field.value),
                        parts: field.parts,
                    })
                    .collect(),
            });
        }
        unread.extend(gap(end_line, &text[end..]));
        for entry in &entries {
            held.extend(entry.written("ids"));
        }
        let mut links = Links::default();
        for &(line, block) in &unread {
            if block.match_indices('=').any(|(at, _)| {
                let name = block[..at]
                    .trim_end()
                    .rsplit(|c: char| !c.is_ascii_alphabetic())
                    .next()
                    .unwrap_or("");
                LINKS.iter().any(|link| name.eq_ignore_ascii_case(link))
            }) {
                links.unread = Some(line);
                break;
            }
        }
        let budget = super::Budget::for_input(text.len());
        let resolver = super::resolve::Resolver::new(macros, &[], &budget);
        for (index, line, epoch, damaged) in linked {
            let fields = entries[index]
                .fields
                .iter()
                .filter(|f| LINKS.contains(&f.name.as_str()));
            for field in fields {
                let mut problems = Vec::new();
                let value = resolver.expand(&field.name, &field.parts, epoch, &mut problems, true);
                if budget.exhausted()
                    || !problems.is_empty()
                    || damaged && field.parts.iter().any(|part| matches!(part, Part::Macro(_)))
                {
                    links.unread.get_or_insert(line);
                    continue;
                }
                let value = super::convert::literal_value(&value);
                let indirect = !matches!(field.parts.as_slice(), [Part::Text(_)]);
                for key in value.split(',').map(str::trim).filter(|key| !key.is_empty()) {
                    let key = key.to_lowercase();
                    if indirect {
                        links.indirect.insert(key.clone());
                    }
                    links.targets.entry(key).or_insert(index);
                }
            }
        }
        Ok(Self {
            text,
            scan,
            links,
            entries,
            unread,
            keyless,
            held,
        })
    }

    /// The parts that could not be read or may hide an entry, each with the line it starts on.
    pub fn unread(&self) -> &[(usize, &'a str)] {
        &self.unread
    }

    /// Whether a new entry may not take `key`: an entry, `ids` alias or
    /// commented entry already uses it in some letter case, or it stands in
    /// text that may hold an entry.
    pub fn key_taken(&self, key: &str) -> bool {
        let unread = self.unread.iter().enumerate();
        let unread = unread
            .filter(|(at, _)| !self.keyless.contains(at))
            .map(|(_, (_, text))| *text);
        self.scan.taken(key) || unread.chain(self.held.iter().copied()).any(|text| names(text, key))
    }

    /// Whether `key` names nothing here yet: it is not taken, and no entry
    /// takes details from an entry under it that is missing.
    pub fn key_unused(&self, key: &str) -> bool {
        !self.key_taken(key) && self.links.unread.is_none() && !self.links.targets.contains_key(&key.to_lowercase())
    }

    /// A missing abbreviation can hide any target. Check before looking for a free suffix.
    pub fn unread_link(&self) -> Option<usize> {
        self.links.unread
    }

    /// Whether something in the file needs what `name` names, as it is or once it
    /// is gone.
    pub fn needs(&self, name: &Name) -> Option<Need> {
        match name {
            Name::Key(key) => self.needs_key(key),
            Name::Macro(name) => self.needs_string(name),
            Name::None => None,
        }
    }

    fn needs_key(&self, key: &str) -> Option<Need> {
        if let Some(&index) = self.links.targets.get(&key.to_lowercase()) {
            return Some(Need::By(self.entries[index].key.clone()));
        }
        let unread = self.links.unread.is_some() || self.unread.iter().any(|(_, text)| names(text, key));
        unread.then_some(Need::CantTell)
    }

    fn needs_string(&self, name: &str) -> Option<Need> {
        let is = |part: &Part<'_>| matches!(part, Part::Macro(used) if used.eq_ignore_ascii_case(name));
        let uses = |entry: &&Entry<'_>| entry.fields.iter().any(|field| field.parts.iter().any(is));
        if let Some(entry) = self.entries.iter().find(uses) {
            return Some(Need::By(entry.key.clone()));
        }
        let blocks = split_blocks(self.text).0;
        let mut unread = self.unread.iter().any(|(_, text)| names(text, name));
        for block in &blocks {
            match (block.kind.as_str(), parse_string(block)) {
                ("string", Some((own, parts))) if parts.iter().any(is) => return Some(Need::By(own)),
                ("string", Some(_)) => {}
                ("string" | "preamble", _) => unread |= names(block.body, name),
                _ => {}
            }
        }
        unread.then_some(Need::CantTell)
    }

    /// Each `@string` by name. None where two have the same one.
    fn strings(&self) -> HashMap<String, Option<Vec<Part<'a>>>> {
        let mut strings = HashMap::new();
        let blocks = split_blocks(self.text).0;
        for (name, parts) in blocks
            .iter()
            .filter(|block| block.kind == "string")
            .filter_map(parse_string)
        {
            strings
                .entry(name)
                .and_modify(|parts| *parts = None)
                .or_insert(Some(parts));
        }
        strings
    }

    /// Whether another entry has `key` as an alias, or a comment an entry with it.
    pub fn key_shared(&self, key: &str) -> bool {
        self.scan.shared(key)
    }

    /// The aliases and their owners, after resolving the list's abbreviations.
    /// An unresolved list could name any key.
    pub fn aliases(&self) -> Option<Vec<(String, String)>> {
        let mut aliases = Vec::new();
        let mut strings = None;
        for entry in &self.entries {
            for ids in entry.fields.iter().filter(|field| field.name == "ids") {
                let value = joined(&ids.parts, strings.get_or_insert_with(|| self.strings()), 0)?;
                let keys = value.split(',').map(str::trim).filter(|key| !key.is_empty());
                aliases.extend(keys.map(|key| (key.to_owned(), entry.key.clone())));
            }
        }
        Some(aliases)
    }

    /// Every name in the file: keys, `ids` aliases and `@string`s.
    pub fn names(&self) -> Vec<Name> {
        let keys = self.entries.iter().flat_map(|entry| {
            let aliases = self.scan.aliases_of(&entry.key).map(str::to_owned);
            std::iter::once(entry.key.clone()).chain(aliases)
        });
        keys.map(Name::Key)
            .chain(self.strings().into_keys().map(Name::Macro))
            .collect()
    }

    /// The entries and `@string`s in their order, also entries without a key.
    pub fn pieces(&self) -> Vec<Piece<'a>> {
        let mut entries = self.entries.iter().peekable();
        let named = split_blocks(self.text).0.into_iter().filter_map(|block| {
            let start = block.text.as_ptr() as usize - self.text.as_ptr() as usize;
            let entry = entries.next_if(|entry| entry.block.start == start);
            let name = match (entry, block.kind.as_str()) {
                (Some(entry), _) => Name::Key(entry.key.clone()),
                (None, "string") => Name::Macro(parse_string(&block)?.0.to_lowercase()),
                (None, "comment" | "preamble") => return None,
                _ if block.complete && lacks_key(block.body) => Name::None,
                _ => return None,
            };
            Some(Piece {
                name,
                text: block.text,
                place: start..start + block.text.len(),
            })
        });
        named.collect()
    }

    /// Whether `after` is this file with entries under `keys` added at its end
    /// and nothing else changed, as it reads now.
    pub fn only_gains(&self, after: &str, keys: &[&str]) -> bool {
        let Ok(new) = BibFile::for_adding(after) else {
            return false;
        };
        let (old, added) = new.entries.split_at(self.entries.len().min(new.entries.len()));
        after.starts_with(self.text)
            && old.len() == self.entries.len()
            && old.iter().zip(&self.entries).all(|(new, old)| new.text() == old.text())
            && added.iter().map(|entry| entry.key.as_str()).eq(keys.iter().copied())
            && new.unread.len() == self.unread.len()
    }

    /// Whether the file is written for biblatex: an entry type or field only
    /// biblatex reads. Classic BibTeX from Ibis keeps a full `date` (and
    /// `urldate`) beside `year`, so a `date` counts only without a `year`.
    pub fn uses_biblatex(&self) -> bool {
        self.entries.iter().any(|entry| {
            matches!(
                entry.kind.as_str(),
                "online" | "thesis" | "report" | "video" | "audio" | "jurisdiction" | "legislation"
            ) || ["journaltitle", "location", "eprinttype"]
                .iter()
                .any(|field| entry.has(field))
                || entry.has("date") && !entry.has("year")
        })
    }

    /// Match the last multiline entry's whitespace and trailing comma. The
    /// entry itself comes from the shared writer and is already valid BibTeX.
    pub fn style_entry(&self, entry: &str) -> String {
        let Some(example) = self
            .entries
            .iter()
            .rev()
            .find(|entry| entry.text().lines().count() >= 3)
        else {
            return entry.to_owned();
        };
        let mut lines = example.text().lines();
        let header = lines.next().unwrap_or_default();
        let Some(field) = lines.find(|line| line.trim_start().split_once('=').is_some()) else {
            return entry.to_owned();
        };
        let Some((name, value)) = field.trim_start().split_once('=') else {
            return entry.to_owned();
        };
        let indent = &field[..field.len() - field.trim_start().len()];
        let before_equals = &name[name.trim_end().len()..];
        let after_equals = &value[..value.len() - value.trim_start().len()];
        let trailing = example
            .text()
            .lines()
            .rev()
            .nth(1)
            .is_some_and(|line| line.trim_end().ends_with(','));
        let parenthesized = header
            .find('(')
            .is_some_and(|paren| header.find('{').is_none_or(|brace| paren < brace));
        let mut styled = String::new();
        let mut lines = entry.lines().peekable();
        while let Some(line) = lines.next() {
            if let Some((name, value)) = line.strip_prefix("  ").and_then(|line| line.split_once(" = ")) {
                styled.push_str(indent);
                styled.push_str(name);
                styled.push_str(before_equals);
                styled.push('=');
                styled.push_str(after_equals);
                let last = lines.peek() == Some(&"}");
                styled.push_str(if last && !trailing {
                    value.trim_end_matches(',')
                } else {
                    value
                });
            } else if parenthesized && line.starts_with('@') {
                styled.push_str(&line.replacen('{', "(", 1));
            } else if parenthesized && line == "}" {
                styled.push(')');
            } else {
                styled.push_str(line);
            }
            if lines.peek().is_some() {
                styled.push('\n');
            }
        }
        styled
    }

    /// Every entry, in file order.
    pub fn entries(&self) -> &[Entry<'a>] {
        &self.entries
    }

    /// The whole text as read.
    pub fn text(&self) -> &'a str {
        self.text
    }

    /// The file with entries' blocks replaced, each by index into
    /// [`Self::entries`]; every byte outside them stays as it was.
    pub fn with_entries(&self, replaced: &[(usize, String)]) -> String {
        let mut replaced: Vec<_> = replaced.iter().collect();
        replaced.sort_by_key(|(index, _)| *index);
        let mut out = String::with_capacity(self.text.len());
        let mut from = 0;
        for (index, text) in replaced {
            let Some(entry) = self.entries.get(*index) else {
                continue;
            };
            out.push_str(&self.text[from..entry.block.start]);
            out.push_str(text);
            from = entry.block.end;
        }
        out.push_str(&self.text[from..]);
        out
    }

    /// The one entry `key` names.
    pub fn entry(&self, key: &str) -> Result<&Entry<'a>, EditProblem> {
        let mut found = self.entries.iter().filter(|entry| entry.key == key);
        match (found.next(), found.next()) {
            (None, _) => Err(EditProblem::NotFound),
            (Some(_), Some(_)) => Err(EditProblem::Repeated),
            (Some(_), None) if self.scan.other_spelling(key) => Err(EditProblem::Repeated),
            (Some(entry), None) => Ok(entry),
        }
    }

    /// The file with `entry` added after everything else, on lines of its own.
    pub fn append(&self, entry: &str) -> String {
        let newline = newline(self.text);
        let mut out = String::with_capacity(self.text.len() + entry.len() + 4);
        out.push_str(self.text);
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            out.push_str(newline);
        }
        if !self.text.trim_start_matches('\u{feff}').is_empty() {
            out.push_str(newline);
        }
        out.push_str(&entry.replace("\r\n", "\n").replace('\n', newline));
        out.push_str(newline);
        out
    }
}

impl<'a> Entry<'a> {
    /// The entry exactly as written.
    pub fn text(&self) -> &'a str {
        &self.text[self.block.clone()]
    }

    /// The file with this entry alone replaced by the reviewed text.
    pub fn replaced(&self, text: &str) -> String {
        let mut file = self.text.to_owned();
        file.replace_range(self.block.clone(), text);
        file
    }

    /// The 1-based line the entry starts on.
    pub fn line(&self) -> usize {
        self.text[..self.block.start].matches('\n').count() + 1
    }

    /// Where the entry stands in the file, in bytes.
    pub fn place(&self) -> Range<usize> {
        self.block.clone()
    }

    /// A field's value as written, delimiters included.
    pub fn written(&self, name: &str) -> Option<&'a str> {
        let field = self.fields.iter().find(|field| field.name == name)?;
        Some(&self.text[field.value.clone()])
    }

    /// Each field's lowercased name and its value as written, delimiters included.
    pub fn fields(&self) -> impl Iterator<Item = (&str, &'a str)> {
        self.fields
            .iter()
            .map(|field| (field.name.as_str(), &self.text[field.value.clone()]))
    }

    /// The abbreviations this entry needs when copied to another file.
    pub(super) fn abbreviations(&self, edits: &[(&str, Option<String>)]) -> impl Iterator<Item = &str> {
        self.fields
            .iter()
            .filter(move |field| !edits.iter().any(|(name, _)| *name == field.name))
            .flat_map(|field| &field.parts)
            .filter_map(|part| match part {
                Part::Macro(name) => Some(name.as_str()),
                _ => None,
            })
    }

    /// This entry's text with `changes` made, as [`Self::edited`] makes them.
    pub fn edited_text(&self, changes: &[(&str, Option<String>)]) -> String {
        self.edit(changes, None)
    }

    /// This entry's text with its key replaced.
    pub fn rekeyed(&self, text: &str, key: &str) -> String {
        let start = self.key_end - self.key.len() - self.block.start;
        let mut out = text.to_owned();
        out.replace_range(start..start + self.key.len(), key);
        out
    }

    pub fn has(&self, name: &str) -> bool {
        self.fields.iter().any(|field| field.name == name)
    }

    /// The text inside a field's delimiters, when its value is one literal.
    pub fn literal(&self, name: &str) -> Option<Result<&'a str, EditProblem>> {
        let field = self.fields.iter().find(|field| field.name == name)?;
        Some(match field.parts.as_slice() {
            [Part::Text(_)] => {
                let written = &self.text[field.value.clone()];
                Ok(&written[1..written.len() - 1])
            }
            [Part::Number(_)] => Ok(&self.text[field.value.clone()]),
            _ => Err(EditProblem::NotLiteral),
        })
    }

    /// All tokens of a single `file` field, joining literal parts. A repeated
    /// field, a macro or a read limit leaves the list unknown.
    pub fn file_tokens(&self) -> Option<Vec<crate::attachments::FileToken>> {
        let mut fields = self.fields.iter().filter(|field| field.name == "file");
        let Some(field) = fields.next() else {
            return Some(Vec::new());
        };
        if fields.next().is_some() || field.parts.iter().any(|part| matches!(part, Part::Macro(_))) {
            return None;
        }
        let budget = super::Budget::for_input(field.value.len());
        let resolver = super::Resolver::new(Vec::new(), &[], &budget);
        let mut problems = Vec::new();
        let value = resolver.expand("file", &field.parts, 0, &mut problems, true);
        if !problems.is_empty() || budget.exhausted() {
            return None;
        }
        let value = super::convert::literal_value(&value);
        if value.is_empty() {
            return Some(Vec::new());
        }
        let tokens = crate::attachments::all_file_tokens(&value)?;
        let mut paths = tokens.iter().filter_map(|token| token.path.as_ref());
        paths
            .all(|path| path.len() <= crate::attachments::MAX_PATH_BYTES)
            .then_some(tokens)
    }

    /// Styles understand a bare month unless a definition shadows it here.
    pub fn month_value(&self, value: &str) -> String {
        let Some(month) = super::resolve::MONTHS.iter().position(|(abbr, _)| *abbr == value) else {
            return format!("{{{value}}}");
        };
        if split_blocks(&self.text[..self.block.start])
            .0
            .iter()
            .any(|block| block.kind == "string" && super::parse_string(block).is_some_and(|(name, _)| name == value))
        {
            format!("{{{}}}", month + 1)
        } else {
            value.into()
        }
    }

    pub(super) fn written_date(&self) -> Option<String> {
        let fields: Vec<_> = self
            .fields
            .iter()
            .filter(|field| DATE_PARTS.contains(&field.name.as_str()))
            .map(|field| &self.text[field.whole.clone()])
            .collect();
        (!fields.is_empty()).then(|| fields.join(", "))
    }

    /// Change between a single date and separate parts at the first date
    /// field. Keep the parts the person didn't choose from the original date.
    pub fn merged_text(
        &self,
        changes: &[(&str, Option<String>)],
        old_date: Option<&str>,
    ) -> Result<String, EditProblem> {
        let selected = |name: &str| {
            changes
                .iter()
                .find(|(field, _)| *field == name)
                .and_then(|(_, value)| value.clone())
        };
        let Some(first) = self
            .fields
            .iter()
            .find(|field| DATE_PARTS.contains(&field.name.as_str()))
        else {
            return Ok(self.edited_text(changes));
        };
        let parts = if let Some(date) = selected("date") {
            if !self
                .fields
                .iter()
                .any(|field| matches!(field.name.as_str(), "year" | "month" | "day"))
            {
                return Ok(self.edited_text(changes));
            }
            vec![("date", date)]
        } else if let Some(old) = old_date {
            let (year, month, day) = simple_date(old.trim()).ok_or(EditProblem::NotLiteral)?;
            [("year", Some(year)), ("month", month), ("day", day)]
                .into_iter()
                .filter_map(|(name, previous)| {
                    let value = selected(name).or_else(|| previous.map(|v| format!("{{{v}}}")))?;
                    Some((name, value))
                })
                .collect()
        } else {
            return Ok(self.edited_text(changes));
        };
        let sep = &self.text[first.whole.start + first.name.len()..first.value.start];
        let join = if self.text().contains('\n') {
            format!(",{}{}", newline(self.text()), self.indent())
        } else {
            ", ".into()
        };
        let date = parts
            .into_iter()
            .enumerate()
            .map(|(i, (name, value))| {
                // Preserve comments around the first equals sign just once.
                let sep = if i > 0 && sep.contains('%') { " = " } else { sep };
                format!("{name}{sep}{value}")
            })
            .collect::<Vec<_>>()
            .join(&join);
        let rest: Vec<_> = changes
            .iter()
            .filter(|(name, _)| !DATE_PARTS.contains(name))
            .cloned()
            .collect();
        Ok(self.edit(&rest, Some(date)))
    }

    /// The whole file with this entry's fields changed: `Some` sets a field
    /// to a value written with its delimiters, `None` removes it. Every byte
    /// outside the fields named stays as it was.
    pub fn edited(&self, changes: &[(&str, Option<String>)]) -> String {
        self.replaced(&self.edited_text(changes))
    }

    // Work inside the entry. A merge may edit every entry in a large file.
    fn edit(&self, changes: &[(&str, Option<String>)], mut date: Option<String>) -> String {
        let newline = self.newline;
        let replacing_date = date.is_some();
        let mut first_date = None;
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        for field in &self.fields {
            if replacing_date && DATE_PARTS.contains(&field.name.as_str()) {
                if let Some(value) = date.take() {
                    first_date = Some(field.whole.start);
                    edits.push((field.whole.clone(), value));
                } else {
                    // On one line take the separator before this part so
                    // successive removals leave a single space between fields.
                    let before = self.text[..field.whole.start].trim_end_matches([' ', '\t']);
                    let range = before
                        .strip_suffix(',')
                        .map_or_else(|| self.removal(field), |start| start.len()..field.whole.end);
                    edits.push((range, String::new()));
                }
            } else if let Some((_, value)) = changes.iter().find(|(name, _)| *name == field.name) {
                match value {
                    Some(value) => edits.push((field.value.clone(), value.clone())),
                    None => edits.push((self.removal(field), String::new())),
                }
            }
        }
        let removed = |field: &Field<'_>| {
            replacing_date && DATE_PARTS.contains(&field.name.as_str()) && first_date != Some(field.whole.start)
                || changes
                    .iter()
                    .any(|(name, value)| *name == field.name && value.is_none())
        };
        let added: Vec<_> = changes
            .iter()
            .filter_map(|(name, value)| Some((*name, value.as_ref()?)))
            .filter(|(name, _)| !self.has(name))
            .collect();
        if !added.is_empty() {
            let at = self
                .fields
                .iter()
                .rfind(|field| !removed(field))
                .map_or(self.key_end, |field| field.whole.end);
            let indent = self.indent();
            let text = added
                .iter()
                .map(|(name, value)| format!(",{newline}{indent}{name} = {value}"))
                .collect::<String>();
            edits.push((at..at, text));
        }
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        let mut out = String::with_capacity(self.block.len() + 256);
        let mut from = self.block.start;
        for (range, text) in edits {
            // Removing neighbouring fields on one line, or a field written
            // twice, gives overlapping ranges: the removals join (#53).
            let start = range.start.max(from);
            out.push_str(&self.text[from..start]);
            out.push_str(&text);
            from = from.max(range.end);
        }
        out.push_str(&self.text[from..self.block.end]);
        out
    }

    /// A field with its line when it has one to itself, and the comma after it.
    fn removal(&self, field: &Field<'_>) -> Range<usize> {
        let text = self.text;
        let line_start = text[..field.whole.start].rfind('\n').map_or(0, |at| at + 1);
        let own_line = text[line_start..field.whole.start].trim().is_empty();
        let mut end = field.whole.end;
        let rest = &text[end..self.block.end];
        let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let comma_after = rest[spaces..].starts_with(',');
        if comma_after {
            end += spaces + 1;
        }
        if !own_line && !comma_after {
            // The last field on a shared line takes the comma before it.
            let before = text[..field.whole.start].trim_end_matches([' ', '\t']);
            let start = before.strip_suffix(',').unwrap_or(before).len();
            return start.max(self.key_end)..end;
        }
        if own_line {
            let rest = &text[end..self.block.end];
            let blank = rest.len() - rest.trim_start_matches([' ', '\t', '\r']).len();
            if rest[blank..].starts_with('\n') {
                end += blank + 1;
            }
            line_start.max(self.key_end)..end
        } else {
            field.whole.start..end
        }
    }

    /// The space before the first field on its line, or two spaces.
    fn indent(&self) -> &'a str {
        self.fields
            .iter()
            .find_map(|field| {
                let line_start = self.text[..field.whole.start].rfind('\n')? + 1;
                let before = &self.text[line_start..field.whole.start];
                (line_start > self.block.start && before.trim().is_empty()).then_some(before)
            })
            .unwrap_or("  ")
    }
}

fn newline(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "% Invented library\n@string{pub = {Synthetic Press}}\n\n@article{morgan2025,\n    title = {Synthetic noise},\n    journal = pub,\n    year = 2025,\n}\n\n@book{taylor2026, title={Synthetic signals}, year={2026}}\n";

    fn read(text: &str) -> BibFile<'_> {
        BibFile::read(text).unwrap_or_else(|problem| panic!("{problem:?}"))
    }

    #[test]
    fn finished_keys_include_each_original_alias_on_its_owner() {
        let old = read("@book{b,ids={legacy},ids={}}\n@book{d,title={Reeds}}");
        assert!(old.retains_keys(&old));
        assert!(!read("@book{b,ids={legacy}}").retains_keys(&old));
        assert!(!read("@book{b,ids={spare}}\n@book{d,ids={legacy}}").retains_keys(&old));
    }

    #[test]
    fn a_changed_field_keeps_every_other_byte() {
        let file = read(FILE);
        let entry = file.entry("morgan2025").unwrap_or_else(|problem| panic!("{problem:?}"));
        let edited = entry.edited(&[("title", Some("{Synthetic quiet}".into()))]);
        assert_eq!(edited, FILE.replace("{Synthetic noise}", "{Synthetic quiet}"));
        assert_eq!(entry.literal("journal"), Some(Err(EditProblem::NotLiteral)));
        assert_eq!(entry.literal("year"), Some(Ok("2025")));
    }

    #[test]
    fn neighbouring_and_repeated_fields_are_removed_together() {
        for (text, changes, kept) in [
            ("@misc{x, a=1, b=2}", vec![("a", None), ("b", None)], vec![]),
            ("@misc{x, note=f, note=t}", vec![("note", None)], vec![]),
            ("@misc{x, a=1, b=2, c=3}", vec![("a", None), ("b", None)], vec!["c"]),
        ] {
            let file = read(text);
            let edited = file.entry("x").unwrap().edited(&changes);
            let again = read(&edited);
            let entry = again.entry("x").unwrap();
            for (name, _) in &changes {
                assert!(!entry.has(name), "{text} kept {name}: {edited}");
            }
            for name in kept {
                assert!(entry.has(name), "{text} lost {name}: {edited}");
            }
        }
    }

    #[test]
    fn keys_are_taken_in_any_case_and_damaged_files_are_not_edited() {
        let file = read(FILE);
        assert!(file.key_taken("Morgan2025"));
        assert!(!file.key_taken("morgan2025a"));
        assert_eq!(file.entry("absent").err(), Some(EditProblem::NotFound));
        let repeated = format!("{FILE}@misc{{Morgan2025, title={{Other}}}}\n");
        assert_eq!(read(&repeated).entry("morgan2025").err(), Some(EditProblem::Repeated));
        assert_eq!(
            BibFile::read("@article{broken, title={open\n").err(),
            Some(EditProblem::Damaged)
        );
    }

    #[test]
    fn no_key_is_given_out_that_bibtex_may_find_elsewhere() {
        for hidden in [
            "@string{pub = {Press}\n@misc{Hidden2024, title={x}}\n}\n",
            "@preamble{\"x\"\n@misc{Hidden2024, title={x}}\n}\n",
            "@comment{@misc{Hidden2024, title={x} year={2001}}}\n",
            "@comment{@comment{@misc{Hidden2024, title={x} year={2001}}}}\n",
            "@string{names = {Hidden2024}}\n@misc{own, title={x}, ids = names}\n",
        ] {
            let file = BibFile::for_adding(hidden).unwrap_or_else(|problem| panic!("{hidden}: {problem:?}"));
            assert!(file.key_taken("hidden2024"), "{hidden}");
            assert!(!file.key_unused("Hidden2024"), "{hidden}");
            assert!(file.key_unused("hidden202"), "{hidden}");
        }
        // An entry whose parent is missing would take over a new one's details.
        for link in [
            "crossref = {Hidden2024}",
            "xdata = {other, Hidden2024}",
            "xref = \"Hidden2024\"",
        ] {
            let text = format!("@inbook{{own, title={{x}}, {link}}}\n");
            let file = read(&text);
            assert!(!file.key_unused("hidden2024"), "{link}");
            assert!(!file.key_taken("hidden2024"), "{link}");
        }
    }

    #[test]
    fn an_entry_is_added_after_damaged_ones_that_are_closed() {
        let comma = "@article{Lost2020,\n  title = {Lost comma}\n  author = {Fen, Rui}\n}\n";
        for damage in [
            comma,
            "@my-type{Lost2020, title={Odd kind}}\n",
            "@misc{Lost2020 title={No comma after the key}}\n",
            "@misc{own, ids = names # {x}}\n% Lost2020 @ home\n",
        ] {
            let text = format!("{FILE}{damage}@misc{{Morgan2025, title={{A key twice}}}}");
            assert!(BibFile::read(&text).is_err() || damage.contains("ids"), "{damage}");
            let file = BibFile::for_adding(&text).unwrap();
            assert!(file.key_taken("lost2020"), "{damage}");
            assert!(!file.key_taken("fresh"));
            let after = file.append("@misc{fresh, title={New}}");
            assert!(after.starts_with(&text));
            assert!(file.only_gains(&after, &["fresh"]));
            assert!(!file.only_gains(&after, &["other"]));
            assert!(!file.only_gains(&format!(" {after}"), &["fresh"]));
        }
        assert_eq!(BibFile::for_adding(comma).unwrap().unread()[0].0, 1);
        // Closed, but too many to look at them all.
        let many = "@my-type{k, title={x}}\n".repeat(40);
        assert_eq!(BibFile::for_adding(&many).err(), Some(EditProblem::Damaged));
        // UTF-16 without a byte order mark.
        let wide: String = FILE.chars().flat_map(|letter| [letter, '\0']).collect();
        assert_eq!(BibFile::for_adding(&wide).err(), Some(EditProblem::Damaged));
        for (open, line) in [
            (format!("{comma}@article{{broken, title={{open\n"), 5),
            (format!("{comma}@article{{broken, title={{open\n\n{comma}"), 5),
            (format!("{comma}@comment{{never closed\n"), 5),
            (format!("{comma}@my-type{{k, title={{open\n"), 5),
            (format!("{comma}@misc{{quote, title=\"open}}, year=2000}}\n"), 5),
        ] {
            assert_eq!(
                BibFile::for_adding(&open).err(),
                Some(EditProblem::NotClosed(line)),
                "{open}"
            );
        }
    }

    #[test]
    fn appended_entries_keep_the_file_and_its_line_endings() {
        let crlf = FILE.replace('\n', "\r\n");
        let file = read(&crlf);
        let added = file.append("@misc{new,\n  title = {New},\n}");
        assert_eq!(added, format!("{crlf}\r\n@misc{{new,\r\n  title = {{New}},\r\n}}\r\n"));
        assert!(added.starts_with(&crlf));
        assert_eq!(read("").append("@misc{new}"), "@misc{new}\n");
        assert_eq!(read("% end").append("@misc{new}"), "% end\n\n@misc{new}\n");
    }
}

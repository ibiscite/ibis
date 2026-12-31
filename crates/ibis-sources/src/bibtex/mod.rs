//! Read-only BibTeX/BibLaTeX source adapter.
//!
//! Loading happens in three steps, each testable on its own:
//!
//! 1. [`lexer`] finds top-level blocks and parses entry fields, tolerating
//!    damage: an unclosed entry is reported and scanning resumes at the next
//!    entry.
//! 2. [`resolve`] expands `@string` macros and follows `crossref`/`xdata`
//!    inheritance as a checked graph. Cycles and missing targets are reported
//!    and broken before anything reaches the field parser.
//! 3. [`convert`] turns each resolved entry into a [`Record`], keeping
//!    protected capitalization, italics, truncated author lists, date ranges
//!    and language tags.
//!
//! Completed entries load; every problem becomes a [`SourceWarning`] with a
//! line number. A failure inside the third-party field parser is contained to
//! the entry that caused it.

mod convert;
mod dates;
pub mod edit;
mod groups;
mod lexer;
pub(crate) mod project;
mod resolve;
pub mod tools;

use std::cell::Cell;

use biblatex::Bibliography;

use crate::{ParsedLibrary, SourceWarning, WarningCause, WarningCode};
use ibis_core::contract::{Fingerprint, LibraryId, Record, Snapshot};
use ibis_os::panic_guard;
use lexer::{Block, RawEntry, header_key, parse_entry, parse_string, split_blocks};
use resolve::Resolver;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Why an entry was skipped or one of its fields needs checking: a fixed
/// cause and the field's name, never the entry's own text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub(crate) struct Problem {
    pub cause: WarningCause,
    pub field: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

impl Problem {
    /// What keeping it costs the load budget.
    pub(crate) fn size(&self) -> usize {
        self.field.map_or(0, str::len).saturating_add(16)
    }

    pub(crate) fn new(cause: WarningCause, field: Option<&str>) -> Self {
        Self {
            cause,
            field: field.and_then(diagnostic_field),
            line: None,
        }
    }
}

/// Only known BibTeX/BibLaTeX names can leave the parser in a diagnostic.
/// Returning a static name also keeps repeated warnings allocation-free.
fn diagnostic_field(name: &str) -> Option<&'static str> {
    const FIELDS: &[&str] = &[
        "afterword",
        "annotator",
        "archiveprefix",
        "author",
        "bookauthor",
        "chapter",
        "commentator",
        "crossref",
        "date",
        "day",
        "doi",
        "edition",
        "editor",
        "editora",
        "editorb",
        "editorc",
        "editortype",
        "editoratype",
        "editorbtype",
        "editorctype",
        "endyear",
        "entrysubtype",
        "eprint",
        "eprintclass",
        "eprinttype",
        "eventdate",
        "eventday",
        "eventmonth",
        "eventyear",
        "file",
        "foreword",
        "howpublished",
        "hyphenation",
        "introduction",
        "isbn",
        "issn",
        "issue",
        "journalabbreviation",
        "shortjournal",
        "keywords",
        "langid",
        "language",
        "librarycatalog",
        "month",
        "number",
        "origdate",
        "origday",
        "origmonth",
        "origyear",
        "pages",
        "pagetotal",
        "pmcid",
        "pmid",
        "translator",
        "url",
        "urldate",
        "urlday",
        "urlmonth",
        "urlyear",
        "version",
        "volume",
        "wikidata",
        "xdata",
        "xref",
        "year",
    ];
    FIELDS
        .iter()
        .chain(resolve::TEXT_FIELDS)
        .copied()
        .find(|field| name.eq_ignore_ascii_case(field))
}

/// Recognize entries with the loader's scanner, including parenthesized and
/// damaged blocks, without treating directives or their contents as entries.
pub(crate) fn has_entry_block(text: &str) -> bool {
    lexer::has_entry(text).unwrap_or_else(|| {
        let (blocks, limited) = split_blocks(text);
        blocks
            .iter()
            .any(|block| !matches!(block.kind.as_str(), "comment" | "preamble" | "string"))
            || limited && has_unread_entry(text, &blocks)
    })
}

fn has_unread_entry(text: &str, blocks: &[Block<'_>]) -> bool {
    // Comments past the cap leave no reference unread. If recovery cannot
    // locate the unread tail or tell what it holds, assume it may have entries.
    blocks.get(crate::MAX_LIBRARY_RECORDS).is_none_or(|first| {
        let unread = first.text.as_ptr() as usize - text.as_ptr() as usize;
        lexer::has_entry(&text[unread..]).unwrap_or(true)
    })
}

#[cfg(test)]
thread_local! {
    // Per-thread so concurrent generated cases cannot hide each other's panics.
    static CAUGHT_PARSER_PANICS: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
fn take_caught_parser_panics() -> usize {
    CAUGHT_PARSER_PANICS.with(|count| count.replace(0))
}

/// One sticky counter for actual work, including empty operations and byte copies.
pub(crate) struct Budget(Cell<Option<usize>>);
impl Budget {
    pub(crate) fn new(credits: usize) -> Self {
        Self(Cell::new(Some(credits)))
    }
    pub(crate) fn for_input(bytes: usize) -> Self {
        Self::new((64 * 1024 * 1024usize).saturating_add(bytes.saturating_mul(128)))
    }
    fn charge(&self, bytes: usize) -> bool {
        self.0
            .set(self.0.get().and_then(|n| n.checked_sub(bytes.saturating_add(32))));
        !self.exhausted()
    }
    fn exhausted(&self) -> bool {
        self.0.get().is_none()
    }
    pub(crate) fn left(&self) -> usize {
        self.0.get().unwrap_or(0)
    }
}

/// Parse BibTeX/BibLaTeX text. `source` identifies where the text came from
/// and becomes part of each record's identity.
#[cfg(test)]
fn load_str(source: &LibraryId, text: &str) -> ParsedLibrary {
    load_with_budget(source, text, Budget::for_input(text.len()), None)
}

pub(crate) fn load_with_budget(
    source: &LibraryId,
    text: &str,
    budget: Budget,
    previous: Option<&Snapshot>,
) -> ParsedLibrary {
    let mut result = ParsedLibrary::default();
    if !budget.charge(text.len()) {
        result.warnings.push(SourceWarning::at(WarningCode::WorkLimit, None));
        result.cut_short = true;
        return result;
    }
    let (mut blocks, limited) = split_blocks(text);
    if limited {
        result.cut_short = has_unread_entry(text, &blocks);
        result.warnings.push(SourceWarning::at(
            WarningCode::WorkLimit,
            blocks.get(crate::MAX_LIBRARY_RECORDS).map(|block| block.line),
        ));
        blocks.truncate(crate::MAX_LIBRARY_RECORDS);
    }

    let mut macros = Vec::new();
    let mut comments = Vec::new();
    let mut groups = groups::Groups::default();
    let mut entries: Vec<RawEntry<'_>> = Vec::new();
    let mut raw_texts: Vec<&str> = Vec::new();
    let mut repeats = Vec::new();
    let later = drop_copies(&mut blocks, &mut result.duplicate_keys, &mut repeats);
    let later = |text: &str| later.contains(&text.as_ptr());
    for block in &blocks {
        let warn = |code| SourceWarning::at(code, Some(block.line));
        let skip = |problem: Problem| warn(WarningCode::Syntax).because(problem.cause, problem.field);
        if !budget.charge(block.text.len().saturating_mul(4).saturating_add(2048)) {
            result.warnings.push(warn(WarningCode::WorkLimit));
            result.cut_short = true;
            result.warnings.extend(repeats);
            return result;
        }
        match block.kind.as_str() {
            "comment" => {
                if block.complete {
                    comments.push(block.body);
                }
                continue;
            }
            "preamble" => continue,
            "string" => {
                match block.complete.then(|| parse_string(block)).flatten() {
                    Some(definition) => macros.push(definition),
                    None => result
                        .warnings
                        .push(skip(Problem::new(WarningCause::StringDefinition, None))),
                }
                continue;
            }
            _ => {}
        }
        if !block.complete && later(block.text) {
            continue;
        }
        if !block.complete {
            result.skip(
                header_key(block.body),
                skip(Problem::new(WarningCause::NotClosed, None)),
            );
            continue;
        }
        match parse_entry(block) {
            Err(_) if later(block.text) => {}
            Err(problem) => result.skip(header_key(block.body), skip(problem)),
            Ok(mut entry) => {
                entry.macro_epoch = macros.len();
                entries.push(entry);
                raw_texts.push(block.text);
            }
        }
    }

    drop(blocks);
    let resolver = Resolver::new(macros, &entries, &budget);
    // `@xdata` entries only supply fields to other entries; they are not
    // references themselves and are never shown or exported.
    for (i, entry) in entries.iter().enumerate().filter(|(_, entry)| entry.kind != "xdata") {
        let outcome = panic_guard::attempt(|| load_entry(source, &resolver, i, entry, raw_texts[i]));
        #[cfg(test)]
        if outcome.is_err() {
            CAUGHT_PARSER_PANICS.with(|count| count.set(count.get() + 1));
        }
        let warn = |code, problem: &Problem| {
            SourceWarning::at(code, problem.line.or(Some(entry.line)))
                .because(problem.cause, problem.field)
                .for_entry(Some(&entry.key))
        };
        if let Ok(Ok(LoadedEntry { problems, .. })) = &outcome {
            budget.charge(
                problems
                    .iter()
                    .map(Problem::size)
                    .sum::<usize>()
                    .saturating_add(problems.len().saturating_mul(entry.key.len())),
            );
        }
        if budget.exhausted() {
            result
                .warnings
                .push(SourceWarning::at(WarningCode::WorkLimit, Some(entry.line)));
            result.cut_short = true;
            break;
        }
        if later(raw_texts[i]) {
            if let Ok(Ok(LoadedEntry {
                mut record, said, file, ..
            })) = outcome
            {
                // No key holds a comma, so this names no reference in the file.
                record.id.key.push_str(&format!(",{i}"));
                result.entries.insert(record.id.key.clone(), said);
                result
                    .repeat_files
                    .extend(file.map(|file| (record.id.clone(), file, Some(entry.line))));
                result.repeats.push(record);
            }
            continue;
        }
        match outcome {
            Ok(Ok(LoadedEntry {
                record,
                said,
                file,
                memberships,
                problems,
            })) => {
                result.entries.insert(record.id.key.clone(), said);
                if let Some(names) = memberships {
                    groups.add_entry(&record.id, &names);
                }
                result
                    .warnings
                    .extend(problems.iter().map(|p| warn(WarningCode::Field, p)));
                if let Some(file) = file {
                    result.attachments.push((record.id.clone(), file, Some(entry.line)));
                }
                result.push_record(record, previous);
            }
            Ok(Err(problem)) => result.skip(Some(&entry.key), warn(WarningCode::Syntax, &problem)),
            Err(_) => result.skip(
                Some(&entry.key),
                warn(WarningCode::Syntax, &Problem::new(WarningCause::Unreadable, None)),
            ),
        }
    }
    if !comments.is_empty() {
        let records =
            result.records.iter().chain(result.reused.iter().filter_map(
                |&n| match &previous?.objects().get(n)?.object {
                    ibis_core::contract::LibraryObject::Record(record) => Some(record),
                    _ => None,
                },
            ));
        let keys = records
            .filter_map(|record| record.id.key.strip_prefix("record:"))
            .collect();
        groups.read_comments(source, &comments, &keys);
    }
    if groups.limited {
        result.warnings.push(SourceWarning::at(WarningCode::WorkLimit, None));
    }
    result.collections = groups.collections(source);
    result.warnings.extend(repeats);
    result
}

/// BibTeX and Biber both use the first entry under a key and skip the rest. A
/// word-for-word copy costs nothing and goes. A different one is named, and
/// kept beside the library for a person who adds from the file: `keys` says where
/// each entry under such a key starts, the first one included.
fn drop_copies(
    blocks: &mut Vec<Block<'_>>,
    keys: &mut BTreeMap<String, Vec<SourceWarning>>,
    repeats: &mut Vec<SourceWarning>,
) -> HashSet<*const u8> {
    let mut spellings = HashMap::new();
    let mut first: HashMap<&str, (&str, SourceWarning)> = HashMap::new();
    let mut later = HashSet::new();
    blocks.retain(|block| {
        let entry = !matches!(block.kind.as_str(), "comment" | "preamble" | "string");
        let Some(key) = entry.then(|| header_key(block.body)).flatten() else {
            return true;
        };
        let warning = SourceWarning {
            key: Some(crate::diagnostic_label(key)),
            ..SourceWarning::at(WarningCode::RepeatedKey, Some(block.line))
        };
        let Some((kept, answers)) = first.get(key) else {
            first.insert(key, (block.text, warning.clone()));
            let spelling = *spellings.entry(key.to_lowercase()).or_insert(key);
            if spelling != key {
                // Case-sensitive tools can cite both. This is only a portability warning.
                repeats.push(SourceWarning {
                    code: WarningCode::KeyCase,
                    ..warning.for_entry(Some(spelling))
                });
            }
            return true;
        };
        if block.text.split_whitespace().eq(kept.split_whitespace()) {
            return false;
        }
        keys.entry(key.to_owned())
            .or_insert_with(|| vec![answers.clone()])
            .push(warning.clone());
        repeats.push(warning);
        later.insert(block.text.as_ptr());
        true
    });
    later
}

struct LoadedEntry {
    record: Record,
    said: Fingerprint,
    file: Option<String>,
    memberships: Option<String>,
    problems: Vec<Problem>,
}

/// Resolve, parse and convert one entry.
fn load_entry(
    source: &LibraryId,
    resolver: &Resolver<'_, '_>,
    i: usize,
    entry: &RawEntry<'_>,
    raw: &str,
) -> Result<LoadedEntry, Problem> {
    let resolved = resolver.resolve(i);
    if !resolver.budget.charge(
        raw.len()
            .saturating_add(source.as_str().len())
            .saturating_add(resolved.source.len().saturating_mul(8)),
    ) {
        return Err(Problem::new(WarningCause::TooLarge, None));
    }
    let mut problems = resolved.problems;
    let unreadable = || Problem::new(WarningCause::Unreadable, None);
    let bib = Bibliography::parse(&resolved.source).map_err(|_| unreadable())?;
    let parsed = bib.get(&entry.key).ok_or_else(unreadable)?;
    let mut record = convert::convert(source, &entry.kind, parsed, &resolved.fields, &mut problems);
    record.parent_missing = problems.iter().any(|problem| {
        matches!(
            problem.cause,
            WarningCause::Inheritance | WarningCause::InheritanceLimit
        )
    });
    let file = attachment_field(&resolved.fields);
    if !problems.is_empty() {
        record
            .warnings
            .push(ibis_core::contract::CitationWarningCode::SourceField);
    }
    let memberships = resolved.fields.get("groups").map(|value| convert::literal_value(value));
    let fields: BTreeMap<_, _> = resolved.fields.iter().collect();
    // What it takes over is in its fields, but not from where, and a parent can
    // be missing.
    let parents = entry
        .fields
        .iter()
        .filter(|field| matches!(field.name.as_str(), "crossref" | "xdata"));
    let parents = parents.flat_map(|field| &field.parts).map(|part| match part {
        lexer::Part::Text(text) => text.as_ref(),
        lexer::Part::Number(text) | lexer::Part::Macro(text) => text,
    });
    let parents: Vec<_> = parents.collect();
    let said = serde_json::to_vec(&(&entry.kind, fields, parents)).map_err(|_| unreadable())?;
    Ok(LoadedEntry {
        record,
        said: Fingerprint::of_bytes(&said),
        file,
        memberships,
        problems,
    })
}

fn bibdesk_file(value: &str) -> Option<String> {
    crate::bibdesk::relative_path(&convert::literal_value(value))
        .map(|path| path.replace('\\', "\\\\").replace(':', "\\:").replace(';', "\\;"))
}

/// An inherited `file` also takes precedence over BibDesk's numbered fields.
fn attachment_field(fields: &HashMap<String, String>) -> Option<String> {
    if let Some(value) = fields.get("file") {
        return Some(convert::literal_value(value));
    }
    let paths: Vec<String> = (1..=crate::bibdesk::MAX_FILES)
        .map_while(|n| fields.get(&format!("bdsk-file-{n}")))
        .filter_map(|value| bibdesk_file(value))
        .collect();
    (!paths.is_empty()).then(|| paths.join(";"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // These properties live beside the private panic hook: integration tests
    // cannot distinguish a caught parser panic from an ordinary Syntax warning.
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        #[test]
        fn arbitrary_text_never_panics(text in any::<String>()) {
            take_caught_parser_panics();
            let _ = load_str(&LibraryId::digest(b"synthetic-property"), &text);
            prop_assert_eq!(take_caught_parser_panics(), 0);
        }
    }

    #[test]
    fn wikidata_is_never_inherited_or_chosen_from_conflicting_fields() {
        let parsed = load_str(
            &LibraryId::digest(b"invented atlas"),
            "@book{atlas,title={Invented atlas},wikidata={Q999900001}}
             @incollection{chapter,title={A chapter},crossref={atlas}}
             @book{both,title={Ambiguous},wikidata={Q999900001},wikidata={Q999900002}}
             @book{bad,title={Malformed},wikidata={Q01}}",
        );
        assert_eq!(parsed.records.len(), 4);
        for record in parsed.records {
            let expected = (record.csl["id"] == "atlas").then_some("Q999900001");
            assert_eq!(record.csl.get("wikidata").and_then(serde_json::Value::as_str), expected);
        }
    }

    #[test]
    fn a_later_entry_never_replaces_the_first_under_its_key() {
        use ibis_core::contract::LibraryObject;
        let library = LibraryId::digest(b"invented duplicate headers");
        let prefix = "@book{same,title={Invented first}}\n@book{other,title={Invented neighbor}}\n";
        let previous = Snapshot::new(
            load_str(&library, prefix)
                .records
                .into_iter()
                .map(LibraryObject::Record)
                .collect(),
        )
        .unwrap_or_else(|error| panic!("{error}"));
        for contender in [
            "@book{same,title=}",
            "@book{same,title={Unclosed}",
            "@unknown{same,title={Invented second}}",
        ] {
            let text = format!("{prefix}{contender}");
            let parsed = load_with_budget(&library, &text, Budget::for_input(text.len()), Some(&previous));
            assert!(parsed.records.is_empty());
            assert_eq!(parsed.reused.len(), 2);
            assert_eq!(
                parsed
                    .warnings
                    .iter()
                    .filter(|warning| warning.code == WarningCode::RepeatedKey)
                    .count(),
                1
            );
        }
    }

    #[test]
    fn damaged_and_duplicate_entries_keep_good_records() {
        let result = load_str(
            &LibraryId::digest(b"synthetic"),
            "@book{one,title={First}}\n@book{broken,title={Unclosed}\n@book{two,title={Second}}\n@book{one}",
        );
        assert_eq!(
            result
                .records
                .iter()
                .map(|record| record.id.key.as_str())
                .collect::<Vec<_>>(),
            ["record:one", "record:two"]
        );
        assert_eq!(
            result.warnings.iter().map(|warning| warning.line).collect::<Vec<_>>(),
            [Some(2), Some(4)]
        );
        assert_eq!(
            result
                .warnings
                .iter()
                .filter(|warning| warning.code == WarningCode::RepeatedKey)
                .map(|warning| (warning.line, warning.key.as_deref()))
                .collect::<Vec<_>>(),
            [(Some(4), Some("one"))]
        );
    }

    #[test]
    fn keys_differing_only_in_case_warn_and_load_both() {
        let result = load_str(
            &LibraryId::digest(b"case-duplicate"),
            "@book{Vale2024, title = {First}}\n@book{vale2024, title = {Second}}\n",
        );
        assert_eq!(
            result
                .records
                .iter()
                .map(|record| record.id.key.as_str())
                .collect::<Vec<_>>(),
            ["record:Vale2024", "record:vale2024"]
        );
        assert_eq!(
            result.warnings,
            [SourceWarning::at(WarningCode::KeyCase, Some(2))
                .for_entry(Some("Vale2024"))
                .with_key("vale2024")]
        );
        assert!(result.duplicate_keys.is_empty());
    }

    /// Frozen with the original reader at 4037c2f5c, including a recovered
    /// duplicate, a damaged neighbour and warnings in delivery order.
    #[test]
    fn resolved_fields_keep_records_fingerprints_and_warning_order() {
        use serde_json::json;

        let text = r#"@string{coast="Sea"}
@xdata{dates,year=2024,month=feb}
@book{p,title=coast # { {DNA}},author={{Fen and Reed}},xdata={dates}}
@inbook{k,crossref={p},author={de Vale, Jr., Zo{\"e} and others},title={A \& B},pages={iv--vi},file={:a.pdf:PDF}}
@misc{x,date={-0044/0020},title={\unknown{A}},title={\unknown{B}}}
@misc{y,title={Missing} year=0}
@misc{z,title={Unclosed}
@misc{z,title={Also}} "#;

        let read = load_str(
            &LibraryId::new("example").unwrap_or_else(|error| panic!("{error}")),
            text,
        );
        assert_eq!(
            json!(read.records),
            json!([
                {
                    "id": {"key": "record:p", "library": "example"},
                    "citation_keys": [{"source": "bibtex", "value": "p"}], "aliases": [],
                    "csl": {
                        "id": "p", "citation-key": "p", "type": "book",
                        "author": [{"literal": "Fen and Reed"}], "issued": {"date-parts": [[2024, 2]]},
                        "title": "Sea <span class=\"nocase\">DNA</span>"
                    }
                },
                {
                    "id": {"key": "record:k", "library": "example"},
                    "citation_keys": [{"source": "bibtex", "value": "k"}], "aliases": [],
                    "csl": {
                        "id": "k", "citation-key": "k", "type": "chapter",
                        "author": [
                            {"family": "Vale", "given": "Zoë", "non-dropping-particle": "de", "suffix": "Jr."},
                            {"literal": "others"}
                        ],
                        "title": "A &amp; B", "page": "iv–vi", "issued": {"date-parts": [[2024, 2]]},
                        "container-author": [{"literal": "Fen and Reed"}],
                        "container-title": "Sea <span class=\"nocase\">DNA</span>"
                    }
                },
                {
                    "id": {"key": "record:x", "library": "example"},
                    "citation_keys": [{"source": "bibtex", "value": "x"}], "aliases": [],
                    "csl": {
                        "id": "x", "citation-key": "x", "type": "document",
                        "issued": {"date-parts": [[-45], [20]]}, "title": "\\unknown{B}"
                    },
                    "warnings": ["source-field"]
                }
            ])
        );
        assert_eq!(
            json!(read.warnings),
            json!([
                {"cause": "unexpected-text", "code": "syntax", "field": "title", "line": 6},
                {"cause": "not-closed", "code": "syntax", "line": 7},
                {"cause": "conflicting", "code": "field", "entry": "x", "field": "title", "line": 5},
                {"cause": "tex-command", "code": "field", "entry": "x", "field": "title", "line": 5},
                {"code": "repeated-key", "key": "z", "line": 8}
            ])
        );
        assert_eq!(
            json!(read.attachments),
            json!([[{"key": "record:k", "library": "example"}, ":a.pdf:PDF", 4]])
        );
        assert_eq!(
            json!(read.repeats),
            json!([{
                "id": {"key": "record:z,4", "library": "example"},
                "citation_keys": [{"source": "bibtex", "value": "z"}], "aliases": [],
                "csl": {"id": "z", "citation-key": "z", "type": "document", "title": "Also"}
            }])
        );
        assert_eq!(
            json!(read.damaged_keys),
            json!({"y": read.warnings[0], "z": read.warnings[1]})
        );
        assert_eq!(
            json!(read.entries),
            json!({
                "record:k": "f9e13b71a070e5dc083fc0a64900f70ef5966384e9117f36b4740821df2e1b9f",
                "record:p": "6e5986e88843809924d10f0babb3ac9251a9ead2635b90fd08843099c26ca767",
                "record:x": "35490546f63c79801b8a9b3cb1ee9c7114174d762b16993bbe5c27c340a200d5",
                "record:z,4": "60c87596c7cadfe9e099f63258e8a3840cdc00924286737924b5b862aa9f32e1"
            })
        );
        assert!(!read.cut_short);
    }
}

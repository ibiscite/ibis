//! Zotero's scannable citation markers, in the form the separate RTF/ODF Scan
//! add-on reads (#1531); Zotero's built-in RTF Scan reads author-date
//! placeholders instead. Tests prove the markers, not a scan round trip:
//! `{ prefix | label | locator | suffix | identifier }`, one per reference,
//! joined with nothing between. They name Zotero items, not citation keys, so
//! only a reference the engine read from a Zotero library can be written, and
//! the library comes from the engine's own record of what it read, never from
//! anything the record says. The marker has no escape for `|`, `{` or `}`:
//! text that would need one is refused, and the whole citation with it.
use super::MAX_OUTPUT_BYTES;
use crate::citable::CitableFields;
use crate::citation::{self, ItemSupport};
use crate::contract::*;
use crate::summary::RecordSummary;

use crate::zotero::Library;

/// The library and item named by a marker. Personal libraries use the
/// plugin's local placeholder, and group markers identify the exact group.
pub fn scan_id(value: &str) -> Option<(Library, &str)> {
    let (kind, rest) = value.split_once(':')?;
    let (group, key) = rest.split_once(':')?;
    let library = match kind {
        "zu" if group == "0" => Library::User,
        "zg" => Library::Group(group.parse::<i64>().ok().filter(|n| *n > 0)? as u64),
        _ => return None,
    };
    valid_item_key(key).then_some((library, key))
}

pub(crate) fn valid_item_key(key: &str) -> bool {
    key.len() == 8
        && key
            .bytes()
            .all(|byte| b"23456789ABCDEFGHIJKLMNPQRSTUVWXYZ".contains(&byte))
}

/// The plain, italic and bold spans in a Scan marker's affix.
pub fn affix_runs(mut text: &str) -> Option<RichText> {
    let mut runs = Vec::new();
    let mut used = [false; 2];
    while let Some(at) = text.find('*') {
        if at > 0 {
            runs.push(TextRun {
                text: text[..at].to_owned(),
                ..TextRun::default()
            });
        }
        let bold = text[at..].starts_with("**");
        let marks = if bold { "**" } else { "*" };
        let (styled, rest) = text[at + marks.len()..].split_once(marks)?;
        if styled.is_empty() || styled.contains('*') || used[usize::from(bold)] || rest.starts_with('*') {
            return None;
        }
        used[usize::from(bold)] = true;
        runs.push(TextRun {
            text: styled.to_owned(),
            italic: !bold,
            bold,
            script: Script::Normal,
        });
        text = rest;
    }
    if !text.is_empty() {
        runs.push(TextRun {
            text: text.to_owned(),
            ..TextRun::default()
        });
    }
    Some(runs)
}

pub(super) fn read_marker(mut text: &str, start: usize) -> Option<super::marker::Found> {
    use super::marker::{Found, MAX_MARKER_BYTES, Marker, MarkerProblem};
    let mut end = start;
    let mut cites = Vec::new();
    while let Some(inner) = text.strip_prefix('{') {
        // Stop at either brace. Ordinary prose may have any number of them.
        let close = inner
            .bytes()
            .take(MAX_MARKER_BYTES)
            .position(|byte| matches!(byte, b'{' | b'}'));
        let Some(close) = close.filter(|close| inner.as_bytes()[*close] == b'}') else {
            break;
        };
        let mut fields = inner[..close].split('|').map(str::trim);
        let (Some(prefix), Some(label), Some(locator), Some(suffix), Some(key), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            break;
        };
        if !key.starts_with("zu:") && !key.starts_with("zg:") {
            break;
        }
        end += close + 2;
        let issue = |kind| Some(Found::Problem(MarkerProblem { kind, start, end }));
        if cites.len() >= super::MAX_CITATION_ITEMS {
            return issue(ScanProblem::TooLong);
        }
        if scan_id(key).is_none() || affix_runs(prefix).is_none() || affix_runs(suffix).is_none() {
            return issue(ScanProblem::InvalidScan);
        }
        let locator = if locator.is_empty() {
            None
        } else if let Some((term, value)) = LOCATORS
            .iter()
            .find_map(|(term, label)| {
                locator
                    .strip_prefix(label)
                    .and_then(|rest| rest.strip_prefix(' '))
                    .map(|value| (*term, value.trim()))
            })
            .filter(|(_, value)| !value.is_empty())
        {
            Some(Locator {
                term,
                value: value.to_owned(),
            })
        } else if locator.starts_with(|c: char| c.is_ascii_digit()) {
            Some(Locator {
                term: LocatorTerm::Page,
                value: locator.to_owned(),
            })
        } else {
            return issue(ScanProblem::Locator);
        };
        cites.push(Cite {
            key: key.to_owned(),
            prefix: prefix.to_owned(),
            locator,
            suffix: suffix.to_owned(),
            suppress_author: label.starts_with('-'),
            ..Cite::default()
        });
        text = &inner[close + 1..];
    }
    (!cites.is_empty()).then_some(Found::Marker(Marker {
        start,
        end,
        narrative: false,
        scan: true,
        cites,
        keys: Vec::new(),
    }))
}

/// The locators RTF and ODF Scan read, as they write them.
const LOCATORS: [(LocatorTerm, &str); 15] = [
    (LocatorTerm::Page, "p."),
    (LocatorTerm::Chapter, "ch."),
    (LocatorTerm::Section, "sec."),
    (LocatorTerm::Volume, "vol."),
    (LocatorTerm::Figure, "fig."),
    (LocatorTerm::ArticleLocator, "art."),
    (LocatorTerm::Column, "col."),
    (LocatorTerm::Line, "l."),
    (LocatorTerm::Note, "n."),
    (LocatorTerm::Issue, "no."),
    (LocatorTerm::Opus, "op."),
    (LocatorTerm::Paragraph, "para."),
    (LocatorTerm::Part, "pt."),
    (LocatorTerm::Rule, "r."),
    (LocatorTerm::Verse, "vrs."),
];

/// Zotero's legal item types take their pinpoints in their own fields, so a
/// locator on one would be read as something else.
const LEGAL_TYPES: [&str; 6] = ["legal_case", "legislation", "bill", "hearing", "regulation", "treaty"];

/// Characters the marker reads as its own; `*` marks italic and bold.
const RESERVED: [char; 4] = ['|', '{', '}', '*'];

/// Markers for every item, or each item's refusal and no text: a marker
/// Zotero cannot read fails quietly, only when the document is refreshed.
pub fn cite(
    snapshot: &Snapshot,
    request: &CitationRequest,
    origin: impl Fn(&LibraryId) -> Option<Library>,
) -> Result<CitationResult, CitationError> {
    let checked = citation::check(snapshot, None, request, |item| ItemSupport {
        details: false,
        locator: item
            .locator
            .as_ref()
            .is_none_or(|locator| !locator.value.contains(RESERVED)),
        form: item.form.unwrap_or(request.form) == CitationForm::Normal,
    })?;
    let mut outcomes = Vec::with_capacity(request.items.len());
    let mut markers = Vec::with_capacity(request.items.len());
    let mut warnings = Vec::new();
    let mut losses = Vec::new();
    for (index, item) in request.items.iter().enumerate() {
        match checked[index].and_then(|record| {
            let fields = CitableFields::new(record.csl.to_map());
            losses.extend(fields.losses(index));
            marker(record, item, &origin, &fields)
        }) {
            Ok((text, record)) => {
                warnings.extend(record.warnings.iter().map(|code| CitationWarning {
                    item: index,
                    code: *code,
                }));
                markers.push(DisplayNode {
                    blocks: vec![],
                    item: Some(index),
                    content: vec![DisplayRun {
                        text,
                        italic: false,
                        bold: false,
                        script: Script::Normal,
                        small_caps: false,
                        underline: false,
                    }],
                });
                outcomes.push(ItemOutcome::Rendered { item: index });
            }
            Err(error) => outcomes.push(ItemOutcome::Refused { item: index, error }),
        }
    }
    let refused = outcomes
        .iter()
        .any(|outcome| matches!(outcome, ItemOutcome::Refused { .. }));
    let display = DisplayTree {
        nodes: if refused { vec![] } else { markers },
    };
    let text: String = display
        .nodes
        .iter()
        .flat_map(|node| &node.content)
        .map(|run| run.text.as_str())
        .collect();
    if text.len() > MAX_OUTPUT_BYTES {
        return Err(CitationError::OutputTooLarge);
    }
    Ok(CitationResult::new(text, None, None, display, outcomes, losses, vec![]).with_warnings(warnings))
}

fn marker<'a>(
    record: &'a Record,
    item: &CitationItem,
    origin: &impl Fn(&LibraryId) -> Option<Library>,
    fields: &CitableFields,
) -> Result<(String, &'a Record), CitationError> {
    let identifier = identifier(origin(&record.id.library), &record.id.key)?;
    let locator = match &item.locator {
        None => String::new(),
        Some(locator) => {
            let legal = fields
                .plain()
                .get("type")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|kind| LEGAL_TYPES.contains(&kind));
            let label = LOCATORS
                .iter()
                .find(|(term, _)| *term == locator.term)
                .map(|(_, label)| *label)
                .filter(|_| !legal)
                .ok_or(CitationError::UnsupportedForm)?;
            let value = locator.value.trim();
            format!("{label} {value}")
        }
    };
    let label = label(fields);
    let label = if item.suppress_author {
        format!("-{label}")
    } else {
        label
    };
    let fields = [affix(&item.prefix)?, label, locator, affix(&item.suffix)?, identifier];
    let text = fields
        .iter()
        .map(|field| {
            if field.is_empty() {
                " ".to_owned()
            } else {
                format!(" {field} ")
            }
        })
        .collect::<Vec<_>>()
        .join("|");
    Ok((format!("{{{text}}}"), record))
}

/// `zu:0:KEY` for the personal library, `zg:GROUP:KEY` for a group: never
/// the numeric user ID, which a document should not carry.
fn identifier(origin: Option<Library>, key: &str) -> Result<String, CitationError> {
    // Zotero's item keys: eight of its 33 letters and digits (no 0, 1 or O).
    let valid = valid_item_key(key);
    match origin {
        Some(Library::User) if valid => Ok(format!("zu:0:{key}")),
        Some(Library::Group(group)) if valid && group > 0 => Ok(format!("zg:{group}:{key}")),
        _ => Err(CitationError::NotFromZotero),
    }
}

/// What the marker shows until Zotero replaces it: the first author and the
/// year, else the title. Unrepresentable components are omitted unchanged.
fn label(fields: &CitableFields) -> String {
    let summary = RecordSummary::citable(fields);
    let name = summary
        .authors
        .first()
        .map(|author| author.short.clone())
        .or_else(|| summary.title.map(|title| title.chars().take(60).collect()));
    name.into_iter()
        .chain(summary.year)
        .filter(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.contains(RESERVED)
                && !part.chars().any(char::is_control)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Plain text with at most one italic and one bold span, written `*so*` and
/// `**so**`; anything more, or a character the marker reserves, is refused.
fn affix(runs: &RichText) -> Result<String, CitationError> {
    let mut spans: Vec<(bool, bool, String)> = Vec::new();
    for run in runs.iter().filter(|run| !run.text.is_empty()) {
        if run.script != Script::Normal
            || run.italic && run.bold
            || run.text.contains(RESERVED)
            || run.text.chars().any(char::is_control)
        {
            return Err(CitationError::InvalidRichText);
        }
        match spans.last_mut() {
            Some((italic, bold, text)) if *italic == run.italic && *bold == run.bold => text.push_str(&run.text),
            _ => spans.push((run.italic, run.bold, run.text.clone())),
        }
    }
    let count = |pick: fn(&(bool, bool, String)) -> bool| spans.iter().filter(|span| pick(span)).count();
    // Italic touching bold would read `*a***b**`, which Scan cannot split.
    let styled = |span: &(bool, bool, String)| span.0 || span.1;
    if count(|span| span.0) > 1
        || count(|span| span.1) > 1
        || spans.windows(2).any(|pair| styled(&pair[0]) && styled(&pair[1]))
    {
        return Err(CitationError::InvalidRichText);
    }
    let text: String = spans
        .iter()
        .map(|(italic, bold, text)| match (italic, bold) {
            // The marks go round the words, so a space stays outside them.
            (true, _) | (_, true) => {
                let marks = if *italic { "*" } else { "**" };
                let words = text.trim();
                let (before, after) = (
                    &text[..text.len() - text.trim_start().len()],
                    &text[text.trim_end().len()..],
                );
                if words.is_empty() {
                    text.clone()
                } else {
                    format!("{before}{marks}{words}{marks}{after}")
                }
            }
            _ => text.clone(),
        })
        .collect();
    Ok(text.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PERSONAL: &[u8] = b"zotero-personal";
    const GROUP: &[u8] = b"zotero-group";

    fn snapshot() -> Snapshot {
        let record = |library: &[u8], key: &str, csl: serde_json::Value| {
            LibraryObject::Record(Record {
                added_at: None,
                id: ItemRef {
                    library: LibraryId::digest(library),
                    key: key.into(),
                },
                csl: serde_json::from_value(csl).unwrap(),
                citation_keys: vec![],
                aliases: vec![],
                warnings: vec![],
                identifiers: vec![],
            })
        };
        let book = json!({"type":"book","title":"Invented atlas","author":[{"family":"Example","given":"Avery"}],"issued":{"date-parts":[[2026]]}});
        Snapshot::new(vec![
            record(PERSONAL, "ABCD2345", book.clone()),
            record(
                GROUP,
                "WXYZ6789",
                json!({"type":"book","title":"Untitled | {braced} *atlas*","issued":{"date-parts":[[2025]]}}),
            ),
            record(b"bibtex-file", "example2026", book),
            record(
                PERSONAL,
                "LEGAL234",
                json!({"type":"legal_case","title":"Invented v. Example"}),
            ),
            record(PERSONAL, "lowercase", json!({"type":"book","title":"Invented"})),
            record(PERSONAL, "EMPTY234", json!({"type":"book"})),
            record(b"bibtex-file", "FILE2345", json!({"type":"book"})),
            record(
                PERSONAL,
                "DASHED23",
                json!({"type":"book","title":"Invented","author":[{"literal":"- -Dashed"}]}),
            ),
        ])
        .unwrap()
    }

    fn origin(library: &LibraryId) -> Option<Library> {
        if *library == LibraryId::digest(PERSONAL) {
            Some(Library::User)
        } else if *library == LibraryId::digest(GROUP) {
            Some(Library::Group(4321))
        } else {
            None
        }
    }

    fn item(library: &[u8], key: &str, extra: serde_json::Value) -> serde_json::Value {
        let mut item = json!({"item":{"library":LibraryId::digest(library),"key":key}});
        item.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        item
    }

    fn cite_items(items: Vec<serde_json::Value>, form: &str) -> CitationResult {
        let request: CitationRequest = serde_json::from_value(
            json!({"items":items,"form":form,"output":{"kind":"key","syntax":"scannable-cite"}}),
        )
        .unwrap();
        super::cite(&snapshot(), &request, origin).unwrap()
    }

    fn text(items: Vec<serde_json::Value>) -> String {
        let result = cite_items(items, "normal");
        assert!(
            result.copy_content(result.outcomes.len()).is_some(),
            "{:?}",
            result.outcomes
        );
        result.text
    }

    fn refusal(items: Vec<serde_json::Value>, form: &str) -> Vec<CitationError> {
        let result = cite_items(items, form);
        assert_eq!(result.text, "", "nothing is written when anything is refused");
        result
            .outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                ItemOutcome::Refused { error, .. } => Some(*error),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn metadata_free_markers_require_zotero_origin_instead_of_details() {
        assert_eq!(
            refusal(vec![item(b"bibtex-file", "FILE2345", json!({}))], "normal"),
            [CitationError::NotFromZotero]
        );
        assert_eq!(
            text(vec![item(PERSONAL, "EMPTY234", json!({}))]),
            "{ | | | | zu:0:EMPTY234 }"
        );
    }

    #[test]
    fn a_marker_names_the_item_in_its_zotero_library_with_every_part() {
        assert_eq!(
            text(vec![item(PERSONAL, "ABCD2345", json!({}))]),
            "{ | Example, 2026 | | | zu:0:ABCD2345 }"
        );
        assert_eq!(
            text(vec![item(
                PERSONAL,
                "ABCD2345",
                json!({
                    "prefix":[{"text":"See"}],
                    "locator":{"term":"page","value":" 12 "},
                    "suffix":[{"text":"for "},{"text":"comparison","italic":true},{"text":", "},{"text":"twice","bold":true}],
                })
            )]),
            "{ See | Example, 2026 | p. 12 | for *comparison*, **twice** | zu:0:ABCD2345 }"
        );
        // A group library is named by its group ID; text the label cannot
        // carry is dropped, as the label is display only.
        assert_eq!(
            text(vec![
                item(
                    PERSONAL,
                    "ABCD2345",
                    json!({"suppress_author":true,"locator":{"term":"chapter","value":"3"}})
                ),
                item(GROUP, "WXYZ6789", json!({})),
            ]),
            "{ | -Example, 2026 | ch. 3 | | zu:0:ABCD2345 }{ | 2025 | | | zg:4321:WXYZ6789 }"
        );
    }

    #[test]
    fn anything_a_marker_cannot_say_refuses_the_whole_citation() {
        let good = || item(PERSONAL, "ABCD2345", json!({}));
        for (extra, expected) in [
            (
                json!({"locator":{"term":"timestamp","value":"1:02"}}),
                CitationError::UnsupportedForm,
            ),
            (
                json!({"locator":{"term":"page","value":"1|2"}}),
                CitationError::InvalidLocator,
            ),
            (
                json!({"prefix":[{"text":"see | also"}]}),
                CitationError::InvalidRichText,
            ),
            (json!({"suffix":[{"text":"{x}"}]}), CitationError::InvalidRichText),
            (json!({"suffix":[{"text":"a*b"}]}), CitationError::InvalidRichText),
            (
                json!({"suffix":[{"text":"one","italic":true},{"text":" and "},{"text":"two","italic":true}]}),
                CitationError::InvalidRichText,
            ),
            (
                json!({"suffix":[{"text":"both","italic":true,"bold":true}]}),
                CitationError::InvalidRichText,
            ),
            (
                json!({"suffix":[{"text":"2","script":"superscript"}]}),
                CitationError::InvalidRichText,
            ),
            (
                json!({"suffix":[{"text":"a","italic":true},{"text":"b","bold":true}]}),
                CitationError::InvalidRichText,
            ),
            (json!({"form":"narrative"}), CitationError::UnsupportedForm),
            (json!({"expected_cite":"0".repeat(64)}), CitationError::ChangedItem),
        ] {
            assert_eq!(
                refusal(vec![good(), item(PERSONAL, "ABCD2345", extra.clone())], "normal"),
                [expected],
                "{extra}"
            );
        }
        // Not read from Zotero, a key Zotero never makes, or not in the library at all.
        assert_eq!(
            refusal(vec![item(b"bibtex-file", "example2026", json!({}))], "normal"),
            [CitationError::NotFromZotero]
        );
        assert_eq!(
            refusal(vec![item(PERSONAL, "lowercase", json!({}))], "normal"),
            [CitationError::NotFromZotero]
        );
        assert_eq!(
            refusal(vec![item(PERSONAL, "MISSING2", json!({}))], "normal"),
            [CitationError::MissingItem]
        );
        // A legal item takes no locator; without one it is cited.
        assert_eq!(
            refusal(
                vec![item(
                    PERSONAL,
                    "LEGAL234",
                    json!({"locator":{"term":"page","value":"4"}})
                )],
                "normal"
            ),
            [CitationError::UnsupportedForm]
        );
        // A name that starts like a dash never asks Zotero to drop the author.
        assert_eq!(
            text(vec![item(PERSONAL, "DASHED23", json!({}))]),
            "{ | | | | zu:0:DASHED23 }"
        );
        assert_eq!(
            text(vec![item(PERSONAL, "LEGAL234", json!({}))]),
            "{ | Invented v. Example | | | zu:0:LEGAL234 }"
        );
        for form in ["narrative", "author-only", "year-only", "full", "bibliography-only"] {
            assert_eq!(refusal(vec![good()], form), [CitationError::UnsupportedForm], "{form}");
        }
    }
}

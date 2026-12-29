//! Word (`.docx`) and OpenDocument (`.odt`) text, read and written only in
//! the document child. The zip archive and its XML are read
//! with pure-Rust parsers (`zip`, `quick-xml`) within fixed bounds; the
//! citation markers in the body's paragraphs are read here too, so nothing
//! but places, keys and short excerpts leaves the child.

use std::collections::{HashMap, HashSet};

use super::{
    AuthorityMark, BodyParagraph, DocumentEntry, Kind, LiveCitation, LiveWork, OfficeCited, OfficeIssue, OfficePlace,
    OfficeProblem, OfficeScan, OfficeText, Part, Refusal,
};
use ibis_core::contract::{DisplayRun, Locator, LocatorTerm};
use ibis_core::syntax::marker::{self, Found};

mod archive;
mod docx;
mod links;
mod markup;
mod odt;
mod pages;
mod xml;

/// The largest office file read.
pub(super) const MAX_FILE_BYTES: u64 = super::MAX_OFFICE_BYTES;
/// The most text one document may hold, in bytes.
const MAX_TEXT_BYTES: usize = 64 * 1024 * 1024;
/// The most paragraphs one document may hold.
const MAX_PARAGRAPHS: usize = 1_000_000;
/// Characters of a marker shown where it is named.
const SHOWN: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Paragraph {
    part: Part,
    text: String,
    /// Of a paragraph in a note, the paragraph and byte where the note's number is.
    note: Option<(usize, usize)>,
}

/// Replace `start..end` (bytes of the paragraph's text) with `runs`, in the
/// formatting of the text it replaces.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Edit {
    paragraph: usize,
    start: usize,
    end: usize,
    runs: Vec<DisplayRun>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Bibliography {
    /// The body paragraph that reads `[bibliography]`, replaced by the
    /// entries; without one, they follow the body's last paragraph.
    at: Option<usize>,
    entries: Vec<DocumentEntry>,
    hanging_indent: bool,
    /// Word only: paragraphs, as written, that replace the body paragraph
    /// reading `[table of authorities]` at `at`, in place of entries.
    table: Option<String>,
}

/// Runs, as written, placed after byte `at` of a body paragraph's text,
/// which must not be its start: Word's table of authorities marks.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mark {
    paragraph: usize,
    at: usize,
    xml: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Edits {
    /// In document order, none overlapping.
    citations: Vec<Edit>,
    bibliography: Bibliography,
    /// In document order; only with no citations, in Word documents.
    marks: Vec<Mark>,
}

/// Every paragraph of the document, the body's first and in order.
fn paragraphs(archive: &mut archive::Archive<'_>) -> Result<(Kind, Vec<Paragraph>), Refusal> {
    frames(archive, false).map(|(kind, frames)| (kind, frames.paragraphs))
}

/// With `sources`, where each piece of text is written too.
fn frames(archive: &mut archive::Archive<'_>, sources: bool) -> Result<(Kind, xml::Frames), Refusal> {
    let kind = kind(archive)?;
    let mut frames = xml::Frames::default();
    frames.pieces = sources.then(Vec::new);
    match kind {
        Kind::Docx => docx::scan(archive, &mut frames)?,
        Kind::Odt => odt::scan(archive, &mut frames)?,
    }
    Ok((kind, frames))
}

/// The body's markers, by paragraph, with what stops formatting.
struct Read {
    paragraphs: Vec<Paragraph>,
    scan: OfficeScan,
    /// Each body citation's paragraph and bytes.
    spans: Vec<(usize, usize, usize)>,
    /// The same for those in notes and text boxes.
    aside: Vec<(usize, usize, usize)>,
    /// Each live citation of the scan.
    live: Vec<xml::LiveField>,
    files: Vec<String>,
    pieces: Vec<xml::Piece>,
    bibliography: Option<usize>,
}

fn read(bytes: &[u8], online_links: bool) -> Result<Read, Refusal> {
    read_with(bytes, online_links, false)
}

fn read_with(bytes: &[u8], online_links: bool, sources: bool) -> Result<Read, Refusal> {
    let mut archive = archive::Archive::open(bytes)?;
    let (kind, frames) = frames(&mut archive, sources)?;
    let xml::Frames {
        paragraphs,
        live,
        files,
        pieces,
        ..
    } = frames;
    let mut read = Read {
        paragraphs: Vec::new(),
        scan: OfficeScan {
            kind,
            links: Default::default(),
            citations: Vec::new(),
            live: Vec::new(),
            problems: Vec::new(),
            left: Vec::new(),
            aside: Default::default(),
            placed: false,
        },
        spans: Vec::new(),
        aside: Vec::new(),
        live: Vec::new(),
        files,
        pieces: pieces.unwrap_or_default(),
        bibliography: None,
    };
    if online_links {
        links::read(&mut archive, kind, &mut read.scan.links)?;
    }
    let mut markers_left = super::MAX_CITATIONS;
    let mut references_left = super::MAX_CITATIONS;
    let mut counts = std::collections::BTreeMap::<Part, usize>::new();
    for (index, paragraph) in paragraphs.iter().enumerate() {
        let number = {
            let count = counts.entry(paragraph.part).or_default();
            *count += 1;
            *count
        };
        let (mut offset, mut column) = (0, 1);
        let mut place = |start: usize, end: usize| {
            let text = &paragraph.text;
            column += text[offset..start].chars().count();
            offset = start;
            let shown: String = text[start..end].chars().take(SHOWN).collect();
            OfficePlace {
                part: paragraph.part,
                paragraph: number,
                column,
                text: if shown.len() < end - start {
                    format!("{shown}…")
                } else {
                    shown
                },
            }
        };
        if online_links && matches!(paragraph.part, Part::Body | Part::Note | Part::Header) {
            read.scan.links.text(&paragraph.text)?;
        }
        if paragraph.part == Part::Hidden {
            continue;
        }
        if paragraph.part == Part::Body && paragraph.text.trim() == "[bibliography]" {
            markers_left = markers_left.checked_sub(1).ok_or(Refusal::TooLarge)?;
            if read.bibliography.is_some() {
                read.scan.problems.push(OfficeProblem {
                    place: place(0, paragraph.text.len()),
                    issue: OfficeIssue::SecondBibliography,
                });
            }
            read.bibliography.get_or_insert(index);
            continue;
        }
        for found in marker::office_markers(&paragraph.text) {
            // Bound every collection in the child, including diagnostics and
            // markers outside the body, before allocating the next result.
            markers_left = markers_left.checked_sub(1).ok_or(Refusal::TooLarge)?;
            if let Found::Marker(marker) = &found {
                references_left = references_left
                    .checked_sub(marker.cites.len())
                    .ok_or(Refusal::TooLarge)?;
            }
            match found {
                Found::Marker(marker) => {
                    let body = paragraph.part == Part::Body;
                    if body {
                        read.spans.push((index, marker.start, marker.end));
                    } else {
                        read.scan.left.push(place(marker.start, marker.end));
                        if matches!(paragraph.part, Part::Note | Part::TextBox) {
                            read.aside.push((index, marker.start, marker.end));
                        }
                    }
                    if let Some(cited) = cited(&mut read.scan, paragraph.part) {
                        cited.push(OfficeCited {
                            place: place(marker.start, marker.end),
                            narrative: marker.narrative,
                            scan: marker.scan,
                            cites: marker.cites,
                            // Pandoc markers sit in prose, as in Markdown.
                            quote: ibis_core::syntax::manuscript::quote_before(
                                &paragraph.text,
                                marker.start,
                                ibis_core::contract::TextKind::Markdown,
                            ),
                        });
                    }
                }
                Found::Problem(problem) => {
                    let problems = match paragraph.part {
                        Part::Body => &mut read.scan.problems,
                        Part::Note | Part::TextBox => &mut read.scan.aside.problems,
                        _ => continue,
                    };
                    problems.push(OfficeProblem {
                        place: place(problem.start, problem.end),
                        issue: OfficeIssue::Marker { problem: problem.kind },
                    });
                }
            }
        }
    }
    read.live = live_citations(&mut read.scan, &paragraphs, live, markers_left, references_left)?;
    read.scan.placed = read.bibliography.is_some();
    read.paragraphs = paragraphs;
    Ok(read)
}

/// Where the citations of `part` go. Headers and comments aren't the work's own text.
fn cited(scan: &mut OfficeScan, part: Part) -> Option<&mut Vec<OfficeCited>> {
    match part {
        Part::Body => Some(&mut scan.citations),
        Part::Note | Part::TextBox => Some(&mut scan.aside.citations),
        Part::Header | Part::Comment | Part::Hidden => None,
    }
}

/// The citations a word processor keeps up to date, in document order. A
/// damaged one is a problem, as a reader of the document would not see it.
fn live_citations(
    scan: &mut OfficeScan,
    paragraphs: &[Paragraph],
    mut fields: Vec<xml::LiveField>,
    citations_left: usize,
    mut works_left: usize,
) -> Result<Vec<xml::LiveField>, Refusal> {
    let mut kept = Vec::new();
    if fields.len() > citations_left {
        return Err(Refusal::TooLarge);
    }
    fields.sort_by_key(|field| (field.paragraph, field.at));
    let quoting = quoting_notes(paragraphs, &fields);
    let mut last_note = None;
    let mut numbers = paragraphs.iter().scan(0, |count, paragraph| {
        *count += usize::from(paragraph.part == Part::Body);
        Some(*count)
    });
    let (mut number, mut next) = (0, 0);
    for field in fields {
        while next <= field.paragraph {
            number = numbers.next().unwrap_or(number);
            next += 1;
        }
        let paragraph = &paragraphs[field.paragraph];
        if paragraph.part != Part::Body {
            continue;
        }
        let (quote, quote_unclear) = {
            let before = |paragraph: &Paragraph, at| {
                ibis_core::syntax::manuscript::quote_before(
                    &paragraph.text,
                    at,
                    ibis_core::contract::TextKind::Markdown,
                )
            };
            let own = &paragraphs[field.inner];
            let outer = || before(paragraph, field.at);
            if field.inner == field.paragraph {
                (outer(), false)
            } else {
                let first = own.note.is_some() && last_note != own.note;
                last_note = own.note.or(last_note);
                match (before(own, field.bytes.start), own.note) {
                    (Some(quote), _) => (Some(quote), false),
                    (None, Some(note)) if first && !quoting.contains(&note) => (outer(), false),
                    (None, note) => (None, note.is_some() && outer().is_some()),
                }
            }
        };
        let mut text: String = field.shown.chars().take(SHOWN).collect();
        if text.len() < field.shown.len() {
            text.push('…');
        }
        let place = OfficePlace {
            part: Part::Body,
            paragraph: number,
            column: paragraph.text[..field.at].chars().count() + 1,
            text,
        };
        let Some(works) = works(&field.code) else {
            scan.problems.push(OfficeProblem {
                place,
                issue: OfficeIssue::Marker {
                    problem: ibis_core::contract::ScanProblem::DamagedField,
                },
            });
            continue;
        };
        works_left = works_left.checked_sub(works.len()).ok_or(Refusal::TooLarge)?;
        scan.live.push(LiveCitation {
            place,
            works,
            quote,
            quote_unclear,
        });
        kept.push(field);
    }
    Ok(kept)
}

/// The notes with quotation marks of their own, outside what citations show,
/// each by the place of its number.
fn quoting_notes(paragraphs: &[Paragraph], fields: &[xml::LiveField]) -> HashSet<(usize, usize)> {
    let mut shown = HashMap::<usize, Vec<&std::ops::Range<usize>>>::new();
    for field in fields {
        shown.entry(field.inner).or_default().push(&field.bytes);
    }
    (paragraphs.iter().enumerate())
        .filter_map(|(index, paragraph)| {
            let shown = shown.get(&index).map_or(&[][..], Vec::as_slice);
            let own = |at: usize| !shown.iter().any(|bytes| bytes.contains(&at));
            let mut marks = paragraph.text.match_indices(['"', '“', '”', '„', '«', '»']);
            paragraph.note.filter(|_| marks.any(|(at, _)| own(at)))
        })
        .collect()
}

/// The works a live citation's code names, unless it is damaged.
fn works(code: &str) -> Option<Vec<LiveWork>> {
    use serde_json::Value;
    let citation = serde_json::Deserializer::from_str(code)
        .into_iter::<Value>()
        .next()?
        .ok()?;
    let items = citation["citationItems"].as_array().filter(|items| !items.is_empty())?;
    items
        .iter()
        .map(|item| {
            let uris = match (&item["uris"], &item["uri"], &item["id"]) {
                (Value::Array(uris), ..) => uris
                    .iter()
                    .map(|uri| Some(uri.as_str()?.to_owned()))
                    .collect::<Option<_>>()?,
                (_, Value::String(uri), _) => vec![uri.clone()],
                (_, _, Value::Null) => return None,
                (_, _, id) => vec![format!("id:{id}")],
            };
            if uris.iter().any(|uri: &String| uri.is_empty()) {
                return None;
            }
            let first = uris.first()?;
            let title = item["itemData"]["title"].as_str().map(str::trim);
            let title = title.filter(|title| !title.is_empty()).unwrap_or(first).to_owned();
            let locator = match &item["locator"] {
                Value::String(value) if !value.is_empty() => Some(value.clone()),
                Value::Number(value) => Some(value.to_string()),
                _ => None,
            };
            let term = item["label"].as_str().and_then(LocatorTerm::labelled);
            Some(LiveWork {
                locator: locator.map(|value| Locator {
                    term: term.unwrap_or(LocatorTerm::Page),
                    value,
                }),
                fields: ["title", "author", "editor", "issued", "DOI", "URL"]
                    .into_iter()
                    .filter_map(|field| Some((field.to_owned(), item["itemData"].get(field)?.clone())))
                    .collect(),
                uris,
                title,
            })
        })
        .collect()
}

pub(super) use pages::{review as review_pages, write as write_pages};

/// What the parent sees of the document: its kind, body citations, problems
/// and markers left outside the body.
pub(super) fn scan(bytes: &[u8]) -> Result<OfficeScan, Refusal> {
    read(bytes, false).map(|read| read.scan)
}

pub(super) fn scan_links(bytes: &[u8]) -> Result<OfficeScan, Refusal> {
    read(bytes, true).map(|read| read.scan)
}

/// The document with each body citation, in order, replaced by `citations`
/// and the reference list placed, after reading it again here.
pub(super) fn write(
    bytes: &[u8],
    citations: &[Vec<DisplayRun>],
    entries: &[DocumentEntry],
    hanging_indent: bool,
) -> Result<Vec<u8>, Refusal> {
    let read = read(bytes, false)?;
    if !read.scan.problems.is_empty() || read.spans.len() != citations.len() || citations.is_empty() {
        return Err(Refusal::Mismatch);
    }
    let edits = Edits {
        citations: read
            .spans
            .iter()
            .zip(citations)
            .map(|(&(paragraph, start, end), runs)| Edit {
                paragraph,
                start,
                end,
                runs: runs.clone(),
            })
            .collect(),
        bibliography: Bibliography {
            at: read.bibliography,
            entries: entries.to_vec(),
            hanging_indent,
            table: None,
        },
        marks: Vec::new(),
    };
    apply(bytes, read.scan.kind, &read.paragraphs, &edits)
}

/// A web page's or e-book's words, in reading order.
pub(super) fn markup(bytes: &[u8], kind: super::Markup) -> Result<Vec<String>, Refusal> {
    match kind {
        super::Markup::Html => markup::html(bytes),
        super::Markup::Epub => markup::epub(bytes),
    }
}

/// The paragraphs of the body, and of notes and text boxes, as plain text for
/// readers of a document's own words, and whether Word table of authorities fields are already there.
pub(super) fn text(bytes: &[u8]) -> Result<OfficeText, Refusal> {
    let mut archive = archive::Archive::open(bytes)?;
    let (kind, paragraphs) = paragraphs(&mut archive)?;
    let marked = match kind {
        Kind::Docx => docx::has_authority_fields(&archive.text(docx::BODY)?.ok_or(Refusal::Unsupported)?),
        Kind::Odt => false,
    };
    let (mut body, mut aside) = (Vec::new(), Vec::new());
    for (index, Paragraph { part, text, .. }) in paragraphs.into_iter().enumerate() {
        match part {
            Part::Body => body.push(BodyParagraph { index, text }),
            Part::Note | Part::TextBox => aside.push(text),
            Part::Header | Part::Comment | Part::Hidden => {}
        }
    }
    Ok(OfficeText {
        kind,
        paragraphs: body,
        aside,
        marked,
    })
}

/// Word's own names for its table of authorities categories, by number.
const CATEGORIES: [&str; 7] = [
    "Cases",
    "Statutes",
    "Other Authorities",
    "Rules",
    "Treatises",
    "Regulations",
    "Constitutional Provisions",
];

/// A Word brief with a table of authorities entry field (`TA`) after each
/// authority it cites, as Word's Mark Citation writes them, and, where a
/// body paragraph reads `[table of authorities]`, a table field (`TOA`)
/// for each of `table`'s categories in its place. Word fills in the pages
/// when the fields update. A brief that already has such fields is refused.
pub(super) fn mark_authorities(bytes: &[u8], marks: &[AuthorityMark], table: &[u8]) -> Result<Vec<u8>, Refusal> {
    let mut archive = archive::Archive::open(bytes)?;
    let (kind, paragraphs) = paragraphs(&mut archive)?;
    if kind != Kind::Docx {
        return Err(Refusal::Unsupported);
    }
    if docx::has_authority_fields(&archive.text(docx::BODY)?.ok_or(Refusal::Unsupported)?) || marks.is_empty() {
        return Err(Refusal::Mismatch);
    }
    let mut seen = [false; 7];
    for &category in marks.iter().map(|mark| &mark.category).chain(table) {
        if !(1..=7).contains(&category) {
            return Err(Refusal::Mismatch);
        }
    }
    let mut tables = String::new();
    for &category in table {
        let seen = &mut seen[usize::from(category - 1)];
        if *seen {
            return Err(Refusal::Mismatch);
        }
        *seen = true;
        tables.push_str(&docx::table_of_authorities(
            category,
            CATEGORIES[usize::from(category - 1)],
        ));
    }
    let placeholder = paragraphs
        .iter()
        .position(|paragraph| paragraph.part == Part::Body && paragraph.text.trim() == "[table of authorities]");
    let edits = Edits {
        citations: Vec::new(),
        bibliography: Bibliography {
            at: placeholder.filter(|_| !table.is_empty()),
            table: (placeholder.is_some() && !table.is_empty()).then_some(tables),
            ..Bibliography::default()
        },
        marks: marks
            .iter()
            .map(|mark| Mark {
                paragraph: mark.paragraph,
                at: mark.at,
                xml: docx::authority_entry(&mark.text, mark.first.then_some(mark.category)),
            })
            .collect(),
    };
    apply(bytes, kind, &paragraphs, &edits)
}

/// `bytes` with `edits` applied, each checked against `paragraphs`, which
/// were read from those same bytes.
fn apply(bytes: &[u8], kind: Kind, paragraphs: &[Paragraph], edits: &Edits) -> Result<Vec<u8>, Refusal> {
    let plan = xml::Plan::new(paragraphs, edits)?;
    let mut archive = archive::Archive::open(bytes)?;
    match kind {
        Kind::Docx => docx::write(&mut archive, &plan),
        Kind::Odt => odt::write(&mut archive, &plan),
    }
}

/// [`apply`] after reading `bytes`: for tests of the writer alone.
#[cfg(test)]
fn write_edits(bytes: &[u8], edits: &Edits) -> Result<Vec<u8>, Refusal> {
    let (kind, paragraphs) = paragraphs(&mut archive::Archive::open(bytes)?)?;
    apply(bytes, kind, &paragraphs, edits)
}

#[cfg(test)]
#[path = "office_tests.rs"]
mod tests;

fn kind(archive: &mut archive::Archive<'_>) -> Result<Kind, Refusal> {
    if let Some(mimetype) = archive.text("mimetype")? {
        return if mimetype.trim() == "application/vnd.oasis.opendocument.text" {
            Ok(Kind::Odt)
        } else {
            Err(Refusal::Unsupported)
        };
    }
    if !archive.has("word/document.xml") {
        return Err(Refusal::Unsupported);
    }
    let types = archive.text("[Content_Types].xml")?.ok_or(Refusal::Unsupported)?;
    // A macro-enabled document or a template would not open under .docx.
    if archive.has("word/vbaProject.bin")
        || !types.contains("application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml")
    {
        return Err(Refusal::Unsupported);
    }
    Ok(Kind::Docx)
}

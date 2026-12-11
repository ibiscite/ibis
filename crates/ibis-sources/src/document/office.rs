//! Word (`.docx`) and OpenDocument (`.odt`) text, read and written only in
//! the document child (decision 0060). The zip archive and its XML are read
//! with pure-Rust parsers (`zip`, `quick-xml`) within fixed bounds; the
//! citation markers in the body's paragraphs are read here too, so nothing
//! but places, keys and short excerpts leaves the child.

use super::{
    AuthorityMark, BodyParagraph, DocumentEntry, Kind, OfficeCited, OfficeIssue, OfficePlace, OfficeProblem,
    OfficeScan, OfficeText, Part, Refusal,
};
use ibis_core::contract::DisplayRun;
use ibis_core::syntax::marker::{self, Found};

mod archive;
mod docx;
mod links;
mod markup;
mod odt;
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
    let kind = kind(archive)?;
    let mut frames = xml::Frames::default();
    match kind {
        Kind::Docx => docx::scan(archive, &mut frames)?,
        Kind::Odt => odt::scan(archive, &mut frames)?,
    }
    Ok((kind, frames.paragraphs))
}

/// The body's markers, by paragraph, with what stops formatting.
struct Read {
    paragraphs: Vec<Paragraph>,
    scan: OfficeScan,
    /// Each body citation's paragraph and bytes.
    spans: Vec<(usize, usize, usize)>,
    bibliography: Option<usize>,
}

fn read(bytes: &[u8], online_links: bool) -> Result<Read, Refusal> {
    let mut archive = archive::Archive::open(bytes)?;
    let (kind, paragraphs) = paragraphs(&mut archive)?;
    let mut read = Read {
        paragraphs: Vec::new(),
        scan: OfficeScan {
            kind,
            links: Default::default(),
            citations: Vec::new(),
            problems: Vec::new(),
            left: Vec::new(),
            placed: false,
        },
        spans: Vec::new(),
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
                Found::Marker(marker) if paragraph.part == Part::Body => {
                    read.spans.push((index, marker.start, marker.end));
                    read.scan.citations.push(OfficeCited {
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
                Found::Marker(marker) => read.scan.left.push(place(marker.start, marker.end)),
                Found::Problem(problem) if paragraph.part == Part::Body => read.scan.problems.push(OfficeProblem {
                    place: place(problem.start, problem.end),
                    issue: OfficeIssue::Marker { problem: problem.kind },
                }),
                Found::Problem(_) => {}
            }
        }
    }
    read.scan.placed = read.bibliography.is_some();
    read.paragraphs = paragraphs;
    Ok(read)
}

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

/// The body's paragraphs as plain text, for readers of a document's own
/// words, and whether Word table of authorities fields are already there.
pub(super) fn text(bytes: &[u8]) -> Result<OfficeText, Refusal> {
    let mut archive = archive::Archive::open(bytes)?;
    let (kind, paragraphs) = paragraphs(&mut archive)?;
    let marked = match kind {
        Kind::Docx => docx::has_authority_fields(&archive.text(docx::BODY)?.ok_or(Refusal::Unsupported)?),
        Kind::Odt => false,
    };
    Ok(OfficeText {
        kind,
        paragraphs: paragraphs
            .into_iter()
            .enumerate()
            .filter(|(_, paragraph)| paragraph.part == Part::Body)
            .map(|(index, paragraph)| BodyParagraph {
                index,
                text: paragraph.text,
            })
            .collect(),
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

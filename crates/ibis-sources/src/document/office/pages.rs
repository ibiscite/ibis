//! New pages for citations already in a document, typed or kept up to date by
//! Word or Writer. Only the page changes: in a typed marker, or in both what a
//! live citation shows and the instruction behind it. The rest of the file
//! keeps its own bytes. Where the page is not in one certain place, the
//! citation is left for the person.
use super::xml::{LiveField, Piece, escape};
use super::{Paragraph, Read, archive::Archive, read_with};
use crate::document::{ChangedPage, OfficeCitation, OfficeCited, PageChange, Part, Refusal};
use ibis_core::contract::{Cited, Locator, LocatorTerm, Place, TextKind};
use ibis_core::syntax::manuscript::{NewPages, cited_pages, page_replacement};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

/// The dashes a range is written with, in text and in Zotero's rich text.
const DASHES: [&str; 5] = ["\\uc0\\u8211{}", "--", "-", "\u{2013}", "\u{2014}"];

/// New words for bytes of a paragraph's text.
struct Words {
    paragraph: usize,
    bytes: Range<usize>,
    text: String,
}

/// New bytes for a part of the document.
struct Splice {
    file: usize,
    source: Range<usize>,
    xml: String,
}

struct Planned {
    shown: ChangedPage,
    words: Words,
    /// A live citation's new instruction.
    instruction: Vec<Splice>,
}

/// The document's parts, and what was read in them.
struct Source {
    read: Read,
    parts: Vec<String>,
    /// Each paragraph's pieces, in order.
    pieces: HashMap<usize, Vec<usize>>,
}

pub(crate) fn review(bytes: &[u8], changes: &[PageChange]) -> Result<Vec<Option<ChangedPage>>, Refusal> {
    let source = Source::open(bytes)?;
    Ok(changes
        .iter()
        .map(|change| source.plan(change).map(|planned| planned.shown))
        .collect())
}

pub(crate) fn write(bytes: &[u8], changes: &[PageChange]) -> Result<Vec<u8>, Refusal> {
    let mut source = Source::open(bytes)?;
    let mut named = HashSet::new();
    if changes.is_empty() || !changes.iter().all(|change| named.insert(change.citation)) {
        return Err(Refusal::Mismatch);
    }
    let mut words = Vec::new();
    let mut splices = Vec::new();
    for change in changes {
        let planned = source.plan(change).ok_or(Refusal::Mismatch)?;
        words.push(planned.words);
        splices.extend(planned.instruction);
    }
    splices.extend(source.words(&mut words)?);
    splices.sort_by_key(|splice| (splice.file, splice.source.start));
    if splices
        .windows(2)
        .any(|pair| pair[0].file == pair[1].file && pair[0].source.end > pair[1].source.start)
    {
        return Err(Refusal::Mismatch);
    }
    let mut changed = Vec::new();
    // From the end, so earlier places stay where they are.
    for splice in splices.iter().rev() {
        source.parts[splice.file].replace_range(splice.source.clone(), &splice.xml);
        if changed.last() != Some(&splice.file) {
            changed.push(splice.file);
        }
    }
    let replaced: Vec<_> = changed
        .into_iter()
        .map(|file| {
            (
                source.read.files[file].as_str(),
                std::mem::take(&mut source.parts[file]),
            )
        })
        .collect();
    Archive::open(bytes)?.rewrite(&replaced)
}

impl Source {
    fn open(bytes: &[u8]) -> Result<Self, Refusal> {
        let read = read_with(bytes, false, true)?;
        let mut archive = Archive::open(bytes)?;
        let parts = (read.files.iter())
            .map(|name| archive.text(name)?.ok_or(Refusal::Damaged))
            .collect::<Result<_, _>>()?;
        let mut pieces = HashMap::<usize, Vec<usize>>::new();
        for (index, piece) in read.pieces.iter().enumerate() {
            pieces.entry(piece.paragraph).or_default().push(index);
        }
        Ok(Self { read, parts, pieces })
    }

    fn plan(&self, change: &PageChange) -> Option<Planned> {
        let pages = NewPages {
            first: &change.first,
            last: change.last.as_deref(),
        };
        let planned = match change.citation {
            OfficeCitation::Body(at) => {
                self.marker(self.read.scan.citations.get(at)?, *self.read.spans.get(at)?, &pages)?
            }
            OfficeCitation::Aside(at) => self.marker(
                self.read.scan.aside.citations.get(at)?,
                *self.read.aside.get(at)?,
                &pages,
            )?,
            OfficeCitation::Live(at) => self.live(at, &pages)?,
        };
        // Word keeps a second copy of a text box for older readers.
        let Paragraph { part, .. } = self.read.paragraphs.get(planned.words.paragraph)?;
        (matches!(part, Part::Body | Part::Note) && self.touched(&planned.words).is_some()).then_some(planned)
    }

    fn marker(
        &self,
        cited: &OfficeCited,
        (paragraph, start, end): (usize, usize, usize),
        pages: &NewPages<'_>,
    ) -> Option<Planned> {
        if cited.scan {
            return None;
        }
        let before = self.read.paragraphs.get(paragraph)?.text.get(start..end)?;
        let place = Place {
            aside: false,
            line: 1,
            column: 1,
        };
        let cited = Cited {
            place,
            end: None,
            scan: false,
            live: None,
            narrative: cited.narrative,
            cites: cited.cites.clone(),
            quote: None,
            quote_unclear: false,
        };
        let (bytes, text, locator) = page_replacement(TextKind::Markdown, before, &cited, pages, &|| false)?;
        Some(Planned {
            shown: ChangedPage {
                before: before.to_owned(),
                after: spliced(before, &bytes, &text),
                locator,
            },
            words: Words {
                paragraph,
                bytes: start + bytes.start..start + bytes.end,
                text,
            },
            instruction: Vec::new(),
        })
    }

    fn live(&self, at: usize, pages: &NewPages<'_>) -> Option<Planned> {
        let field = self.read.live.get(at)?;
        let [work] = self.read.scan.live.get(at)?.works.as_slice() else {
            return None;
        };
        let old = work.locator.as_ref().filter(|old| old.term == LocatorTerm::Page)?;
        let (first, last) = cited_pages(&old.value, pages)?;
        if last.is_some() != pages.last.is_some() {
            return None;
        }
        let page = |text: &str| moved(text, (first, last), pages);
        let (bytes, text) = page(&field.shown)?;
        let (code, value) = instruction(field, &bytes, page)?;
        let xml = escape(&code).into_owned();
        let source = &field.instruction.source;
        let part = self.parts.get(field.file)?;
        // Word may split one instruction; OpenDocument writes it at both ends.
        let split = self.read.scan.kind == crate::document::Kind::Docx;
        if source.is_empty() || (!split && (source.len() != 2 || part.contains("reference-ref"))) {
            return None;
        }
        let instruction = source
            .iter()
            .enumerate()
            .map(|(index, source)| Splice {
                file: field.file,
                source: source.clone(),
                xml: if split && index > 0 { String::new() } else { xml.clone() },
            })
            .collect();
        Some(Planned {
            shown: ChangedPage {
                before: field.shown.clone(),
                after: spliced(&field.shown, &bytes, &text),
                locator: Locator {
                    term: LocatorTerm::Page,
                    value,
                },
            },
            words: Words {
                paragraph: field.inner,
                bytes: field.bytes.start + bytes.start..field.bytes.start + bytes.end,
                text,
            },
            instruction,
        })
    }

    /// The pieces that hold these words, if every byte is in one that reads
    /// as it is written.
    fn touched(&self, words: &Words) -> Option<Vec<&Piece>> {
        let mut held = 0;
        let mut touched = Vec::new();
        for &piece in self.pieces.get(&words.paragraph)? {
            let piece = &self.read.pieces[piece];
            let shared = overlap(piece, &words.bytes);
            if shared.is_empty() {
                continue;
            }
            let raw = self.parts.get(piece.file)?.get(piece.source.clone())?;
            let read = quick_xml::escape::unescape(raw).ok()?;
            let text = &self.read.paragraphs[piece.paragraph].text[piece.at..piece.at + piece.len];
            if read != text && read.trim() != text {
                return None;
            }
            held += shared.len();
            touched.push(piece);
        }
        (held == words.bytes.len()).then_some(touched)
    }

    /// Each piece these words touch, written again. The first piece of each
    /// takes the new words, in its own formatting.
    fn words(&self, words: &mut [Words]) -> Result<Vec<Splice>, Refusal> {
        words.sort_by_key(|words| (words.paragraph, words.bytes.start));
        let mut texts: BTreeMap<(usize, usize), (&Piece, String)> = BTreeMap::new();
        // From the end, so earlier places in a piece stay where they are.
        for words in words.iter().rev() {
            let pieces = self.touched(words).ok_or(Refusal::Mismatch)?;
            for piece in pieces {
                let shared = overlap(piece, &words.bytes);
                let (_, text) = texts.entry((piece.file, piece.source.start)).or_insert_with(|| {
                    let text = &self.read.paragraphs[piece.paragraph].text;
                    (piece, text[piece.at..piece.at + piece.len].to_owned())
                });
                let new = if shared.start == words.bytes.start {
                    words.text.as_str()
                } else {
                    ""
                };
                text.replace_range(shared.start - piece.at..shared.end - piece.at, new);
            }
        }
        Ok(texts
            .into_values()
            .map(|(piece, text)| Splice {
                file: piece.file,
                source: piece.source.clone(),
                xml: escape(&text).into_owned(),
            })
            .collect())
    }
}

fn overlap(piece: &Piece, bytes: &Range<usize>) -> Range<usize> {
    bytes.start.max(piece.at)..bytes.end.min(piece.at + piece.len)
}

fn spliced(text: &str, bytes: &Range<usize>, new: &str) -> String {
    format!("{}{new}{}", &text[..bytes.start], &text[bytes.end..])
}

/// The only place in `text` that names these pages by themselves, and the
/// words that name the new ones there.
fn moved(text: &str, (first, last): (&str, Option<&str>), pages: &NewPages<'_>) -> Option<(Range<usize>, String)> {
    let mut found = None;
    for (start, _) in text.match_indices(first) {
        let end = start + first.len();
        if text[..start].ends_with(char::is_alphanumeric) || text[end..].starts_with(char::is_alphanumeric) {
            continue;
        }
        let ends = |dash: &&str| text[..start].ends_with(*dash);
        let starts = |dash: &&&str| text[end..].starts_with(**dash);
        // Part of another range, or the page is there twice.
        if DASHES.iter().any(ends) || found.is_some() {
            return None;
        }
        let dash = DASHES.iter().find(starts);
        found = Some(match (last.zip(pages.last), dash) {
            (None, None) => (start..end, pages.first.to_owned()),
            (Some((last, new)), Some(dash)) => {
                let rest = text[end + dash.len()..].strip_prefix(last)?;
                if rest.starts_with(char::is_alphanumeric) {
                    return None;
                }
                (start..text.len() - rest.len(), format!("{}{dash}{new}", pages.first))
            }
            _ => return None,
        });
    }
    found
}

/// A live citation's instruction with the page moved, and its new locator.
/// `shown` is where the page is in what the citation shows.
fn instruction(
    field: &LiveField,
    shown: &Range<usize>,
    page: impl Fn(&str) -> Option<(Range<usize>, String)>,
) -> Option<(String, String)> {
    let old: Value = json(&field.instruction.text)?;
    let item = &old["citationItems"][0];
    let properties = &old["properties"];
    // Words the person changed are theirs, and so is a citation they froze.
    if properties["plainCitation"].as_str() != Some(&field.shown)
        || properties["dontUpdate"] == true
        || properties["custom"].as_str().is_some_and(|custom| !custom.is_empty())
        || !is_the_page(field, item, shown, &page)
    {
        return None;
    }
    let mut new = old.clone();
    let mut text = field.instruction.text.clone();
    let mut change = |name: &str, value: &mut Value| {
        let was = value.as_str()?;
        let (bytes, words) = page(was)?;
        let now = spliced(was, &bytes, &words);
        let literal = literal(&text, name)?;
        text.replace_range(literal, &serde_json::to_string(&now).ok()?);
        *value = Value::String(now.clone());
        Some(now)
    };
    let locator = change("locator", &mut new["citationItems"][0]["locator"])?;
    change("plainCitation", &mut new["properties"]["plainCitation"])?;
    if !properties["formattedCitation"].is_null() {
        change("formattedCitation", &mut new["properties"]["formattedCitation"])?;
    }
    (json(&text)? == new).then_some((text, locator))
}

/// Whether the number at `shown` is the page, and not one that only looks the
/// same: a reference's number, or part of its title.
fn is_the_page(
    field: &LiveField,
    item: &Value,
    shown: &Range<usize>,
    page: impl Fn(&str) -> Option<(Range<usize>, String)>,
) -> bool {
    let (before, after) = (&field.shown[..shown.start], &field.shown[shown.end..]);
    let in_a_name = [
        "title",
        "title-short",
        "shortTitle",
        "container-title",
        "volume",
        "issue",
    ]
    .iter()
    .filter_map(|name| item["itemData"][*name].as_str())
    .any(|name| page(name).is_some());
    let ends = match item["suffix"]
        .as_str()
        .map(str::trim)
        .filter(|suffix| !suffix.is_empty())
    {
        Some(suffix) => after.contains(suffix),
        None => !after.contains(char::is_alphanumeric),
    };
    before.contains(char::is_alphanumeric) && !before.ends_with(['[', '(']) && ends && !in_a_name
}

fn json(instruction: &str) -> Option<Value> {
    serde_json::Deserializer::from_str(&instruction[instruction.find('{')?..])
        .into_iter::<Value>()
        .next()?
        .ok()
}

/// The bytes of the string that is the only value named `name`, quotes included.
fn literal(json: &str, name: &str) -> Option<Range<usize>> {
    let name = format!("\"{name}\"");
    let mut values = json.match_indices(&name).filter_map(|(at, _)| {
        let at = at + name.len();
        let value = json[at..].trim_start().strip_prefix(':')?.trim_start();
        Some(json.len() - value.len())
    });
    let (start, None) = (values.next()?, values.next()) else {
        return None;
    };
    let mut escaped = false;
    let end = json[start..].strip_prefix('"')?.find(|c| {
        let closes = c == '"' && !escaped;
        escaped = c == '\\' && !escaped;
        closes
    })?;
    Some(start..start + end + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_page_that_stands_alone_once_is_moved() {
        let one = NewPages {
            first: "14",
            last: None,
        };
        let to = |text: &str| moved(text, ("12", None), &one).map(|(bytes, new)| spliced(text, &bytes, &new));
        assert_eq!(to("(Vale 2012, 12)").as_deref(), Some("(Vale 2012, 14)"));
        for left in [
            "[12, p. 12]",
            "(Vale, pp. 12–13)",
            "(Vale, pp. 11-12)",
            "(Vale, 2012)",
            "",
        ] {
            assert_eq!(to(left), None, "{left}");
        }
        let range = NewPages {
            first: "14",
            last: Some("15"),
        };
        let to = |text: &str| moved(text, ("12", Some("13")), &range).map(|(bytes, new)| spliced(text, &bytes, &new));
        assert_eq!(to("(Vale, pp. 12–13)").as_deref(), Some("(Vale, pp. 14–15)"));
        assert_eq!(to("pp. 12\\uc0\\u8211{}13").as_deref(), Some("pp. 14\\uc0\\u8211{}15"));
        for left in ["(Vale, pp. 12–3)", "(Vale, pp. 12–130)", "(Vale, p. 12)"] {
            assert_eq!(to(left), None, "{left}");
        }
    }
}

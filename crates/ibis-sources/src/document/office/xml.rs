//! What Word and OpenDocument share: bounded XML events, paragraphs in
//! document order, and the plan that maps replacements onto text pieces.
use super::{Edit, Edits, MAX_PARAGRAPHS, MAX_TEXT_BYTES, Paragraph, Part, Refusal};
use quick_xml::Reader;
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::name::{Namespace, NamespaceResolver, QName, ResolveResult};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;

/// The deepest element nesting read.
const MAX_DEPTH: usize = 256;

pub const WORD: &str = "w:";
pub const OFFICE: &str = "office:";
pub const TEXT: &str = "text:";
const NAMESPACES: &[(&str, &str)] = &[
    (WORD, "http://schemas.openxmlformats.org/wordprocessingml/2006/main"),
    (WORD, "http://purl.oclc.org/ooxml/wordprocessingml/main"),
    (OFFICE, "urn:oasis:names:tc:opendocument:xmlns:office:1.0"),
    (TEXT, "urn:oasis:names:tc:opendocument:xmlns:text:1.0"),
    ("mc:", "http://schemas.openxmlformats.org/markup-compatibility/2006"),
    ("style:", "urn:oasis:names:tc:opendocument:xmlns:style:1.0"),
    ("draw:", "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"),
    ("svg:", "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"),
    ("dr3d:", "urn:oasis:names:tc:opendocument:xmlns:dr3d:1.0"),
    ("chart:", "urn:oasis:names:tc:opendocument:xmlns:chart:1.0"),
];

/// XML events within the bounds: no document type declaration, so no
/// entity can be declared or fetched, and a bounded depth.
pub struct Events<'a> {
    reader: Reader<&'a [u8]>,
    ancestors: Vec<BytesStart<'a>>,
    namespaces: NamespaceResolver,
    pop_namespace: bool,
    /// Where the last event starts in the text.
    start: usize,
}

impl<'a> Events<'a> {
    pub fn new(xml: &'a str) -> Self {
        let mut reader = Reader::from_str(xml);
        reader.config_mut().check_end_names = true;
        Self {
            reader,
            ancestors: Vec::new(),
            namespaces: NamespaceResolver::default(),
            pop_namespace: false,
            start: 0,
        }
    }

    /// The last event's bytes in the text.
    pub fn source(&self) -> Range<usize> {
        self.start..self.reader.buffer_position() as usize
    }

    pub fn next(&mut self) -> Result<Event<'a>, Refusal> {
        if std::mem::take(&mut self.pop_namespace) {
            self.namespaces.pop();
        }
        self.start = self.reader.buffer_position() as usize;
        let event = self.reader.read_event().map_err(|_| Refusal::Damaged)?;
        match &event {
            Event::DocType(_) => return Err(Refusal::Unsafe),
            Event::Start(element) | Event::Empty(element) => {
                if self.ancestors.len() >= MAX_DEPTH {
                    return Err(Refusal::TooLarge);
                }
                let depth = u16::try_from(self.ancestors.len() + 1).map_err(|_| Refusal::TooLarge)?;
                self.namespaces.set_level(depth);
                for attribute in element.attributes().with_checks(false) {
                    let attribute = attribute.map_err(|_| Refusal::Damaged)?;
                    if let Some(prefix) = attribute.key.as_namespace_binding() {
                        // Namespace declarations use their normalized value, including character references.
                        let value = attribute
                            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                            .map_err(|_| Refusal::Damaged)?;
                        self.namespaces
                            .add(prefix, Namespace(&value))
                            .map_err(|_| Refusal::Damaged)?;
                    }
                }
                if matches!(event, Event::Start(_)) {
                    self.ancestors.push(element.clone());
                } else {
                    self.pop_namespace = true;
                }
            }
            Event::End(_) => {
                self.ancestors.pop();
                self.pop_namespace = true;
            }
            Event::Eof if !self.ancestors.is_empty() => return Err(Refusal::Damaged),
            _ => {}
        }
        Ok(event)
    }

    /// The walker's internal name, independent of the document's chosen prefix.
    /// A writer that emits literal names requires their original spelling and binding.
    pub fn name<'n>(&self, event: &'n Event<'_>, emitted: &[&str]) -> Result<Cow<'n, str>, Refusal> {
        let raw = match event {
            Event::Start(element) | Event::Empty(element) => element.name(),
            Event::End(element) => element.name(),
            _ => return Ok(Cow::Borrowed("")),
        };
        let canonical = canonical_name(raw, self.namespaces.resolve_element(raw).0);
        for &emitted_prefix in emitted {
            if (canonical.starts_with(emitted_prefix) && raw.into_inner() != canonical)
                || matches!(self.namespaces.resolve_prefix(QName(emitted_prefix).prefix(), false),
                    ResolveResult::Bound(Namespace(bound)) if canonical_prefix(bound) != Some(emitted_prefix))
            {
                return Err(Refusal::Unsupported);
            }
        }
        Ok(canonical)
    }

    pub fn attribute(&self, element: &BytesStart<'_>, name: &str) -> Result<Option<String>, Refusal> {
        for attribute in element.attributes() {
            let attribute = attribute.map_err(|_| Refusal::Damaged)?;
            if canonical_name(attribute.key, self.namespaces.resolve_attribute(attribute.key).0) == name {
                return attribute
                    .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                    .map(|value| Some(value.into_owned()))
                    .map_err(|_| Refusal::Damaged);
            }
        }
        Ok(None)
    }

    /// Capture properties that will leave their current ancestors. Bindings
    /// declared below `retained_depth` must travel with each moved child;
    /// bindings above it still surround the replacement at its destination.
    pub fn capture(&self, retained_depth: usize) -> Result<Capture, Refusal> {
        let mut namespaces = BTreeMap::new();
        for ancestor in self.ancestors.iter().skip(retained_depth) {
            for attribute in ancestor.attributes() {
                let attribute = attribute.map_err(|_| Refusal::Damaged)?;
                let name = attribute.key.into_inner();
                if name == "xmlns" || name.starts_with("xmlns:") {
                    // push_attribute escapes values when the binding is copied.
                    // Store the URI, not its original XML spelling.
                    let value = attribute
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|_| Refusal::Damaged)?;
                    namespaces.insert(name.to_owned(), value.into_owned());
                }
            }
        }
        Ok(Capture {
            namespaces,
            ..Capture::default()
        })
    }
}

fn canonical_name<'n>(name: QName<'n>, namespace: ResolveResult<'_>) -> Cow<'n, str> {
    let ResolveResult::Bound(Namespace(uri)) = namespace else {
        return Cow::Borrowed("");
    };
    let Some(prefix) = canonical_prefix(uri) else {
        return Cow::Borrowed("");
    };
    if name.into_inner().starts_with(prefix) {
        Cow::Borrowed(name.into_inner())
    } else {
        Cow::Owned(format!("{prefix}{}", name.local_name().into_inner()))
    }
}

fn canonical_prefix(uri: &str) -> Option<&'static str> {
    NAMESPACES
        .iter()
        .find_map(|&(prefix, candidate)| (candidate == uri).then_some(prefix))
}

/// Parse a rewritten part before it can leave the writer. Resolve attribute
/// names too: a plain event reader accepts an unbound relationship prefix.
pub fn validate(xml: &str) -> Result<(), Refusal> {
    let mut events = Events::new(xml);
    events.reader.config_mut().check_comments = true;
    let mut root = false;
    loop {
        let depth = events.ancestors.len();
        let event = events.next()?;
        match &event {
            Event::Start(element) | Event::Empty(element) => {
                if depth == 0 {
                    if root {
                        return Err(Refusal::Damaged);
                    }
                    root = true;
                }
                if matches!(
                    events.namespaces.resolve_element(element.name()).0,
                    ResolveResult::Unknown(_)
                ) {
                    return Err(Refusal::Damaged);
                }
                for attribute in element.attributes() {
                    let attribute = attribute.map_err(|_| Refusal::Damaged)?;
                    if matches!(
                        events.namespaces.resolve_attribute(attribute.key).0,
                        ResolveResult::Unknown(_)
                    ) {
                        return Err(Refusal::Damaged);
                    }
                    attribute
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|_| Refusal::Damaged)?;
                }
            }
            Event::Text(text) if depth == 0 && !text.bytes().all(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n')) => {
                return Err(Refusal::Damaged);
            }
            Event::CData(_) | Event::GeneralRef(_) if depth == 0 => return Err(Refusal::Damaged),
            Event::GeneralRef(entity) => {
                reference(entity)?;
            }
            Event::Eof => return if root { Ok(()) } else { Err(Refusal::Damaged) },
            _ => {}
        }
    }
}

/// The character an entity reference stands for: only XML's own five and
/// character references; any other name is an undeclared entity.
pub fn reference(reference: &BytesRef<'_>) -> Result<char, Refusal> {
    crate::xml_character(reference).ok_or(Refusal::Damaged)
}

/// The value of attribute `name` on an element, unescaped.
pub fn attribute(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Result<Option<String>, Refusal> {
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|_| Refusal::Damaged)?;
        if attribute.key.into_inner().as_bytes() == name {
            return attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(|value| Some(value.into_owned()))
                .map_err(|_| Refusal::Damaged);
        }
    }
    Ok(None)
}

pub fn escape(text: &str) -> std::borrow::Cow<'_, str> {
    quick_xml::escape::escape(text)
}

/// Paragraphs numbered as they open, so a paragraph inside another (a text
/// box or note) comes after the text before it. Text counts for the
/// innermost open paragraph unless an opaque element (a shape's description,
/// a note's number) lies between.
#[derive(Default)]
pub struct Frames {
    pub paragraphs: Vec<Paragraph>,
    pub live: Vec<LiveField>,
    /// Live citations whose end is still to come: which, and the paragraph
    /// and byte where what it shows starts.
    showing: Vec<(usize, usize, usize)>,
    /// Where the body refers to each of Word's notes.
    notes: BTreeMap<String, (usize, usize)>,
    /// The place of the Word note being read.
    note: Option<(usize, usize)>,
    stack: Vec<(usize, usize)>,
    text: usize,
    /// The parts read so far, in order.
    pub files: Vec<String>,
    /// Where each piece of text is written, when asked for.
    pub pieces: Option<Vec<Piece>>,
}

/// Text of a paragraph, from byte `at`, and the bytes of the part it is written in.
pub struct Piece {
    pub paragraph: usize,
    pub at: usize,
    pub len: usize,
    pub file: usize,
    pub source: Range<usize>,
}

/// A live citation's instruction as the document holds it.
#[derive(Default)]
pub struct Instruction {
    pub text: String,
    /// Where it is written: Word may split it, and OpenDocument repeats it.
    /// Empty where it cannot be written again.
    pub source: Vec<Range<usize>>,
}

/// A citation the word processor keeps up to date.
pub struct LiveField {
    /// The outermost paragraph it is in, and the byte there. Of one in a
    /// note, where the note's number is.
    pub paragraph: usize,
    pub at: usize,
    pub code: String,
    pub shown: String,
    /// The paragraph and bytes that show it.
    pub inner: usize,
    pub bytes: Range<usize>,
    pub file: usize,
    pub instruction: Instruction,
}

impl Frames {
    fn here(&self) -> Option<(usize, usize)> {
        let outer = || {
            self.stack
                .first()
                .map(|&(index, _)| (index, self.paragraphs[index].text.len()))
        };
        self.note.or_else(outer)
    }
    /// The body refers to a Word note here.
    pub fn refer(&mut self, note: String) {
        if self
            .current()
            .is_some_and(|index| self.paragraphs[index].part != Part::Hidden)
            && let Some(here) = self.here()
        {
            self.notes.insert(note, here);
        }
    }
    /// A Word note starts, or ends without one.
    pub fn note(&mut self, note: Option<&str>) {
        self.note = note.and_then(|note| self.notes.get(note).copied());
    }
    /// A field starts to show its text here. Which live citation it is, if any.
    pub fn show(&mut self, code: &str) -> Result<Option<usize>, Refusal> {
        let code = code.trim_start();
        let code = code.strip_prefix("ADDIN ").unwrap_or(code).trim_start();
        let code = code.strip_prefix("ZOTERO_ITEM ").unwrap_or(code);
        let Some(code) = code.strip_prefix("CSL_CITATION ") else {
            return Ok(None);
        };
        let Some(current) = self.current() else { return Ok(None) };
        let read = matches!(self.paragraphs[current].part, Part::Body | Part::Note | Part::TextBox);
        let Some((paragraph, at)) = self.here().filter(|_| read) else {
            return Ok(None);
        };
        if self.live.len() >= crate::document::MAX_CITATIONS {
            return Err(Refusal::TooLarge);
        }
        self.showing
            .push((self.live.len(), current, self.paragraphs[current].text.len()));
        self.live.push(LiveField {
            paragraph,
            at,
            code: code.to_owned(),
            shown: String::new(),
            inner: current,
            bytes: 0..0,
            file: self.files.len().saturating_sub(1),
            instruction: Instruction::default(),
        });
        Ok(Some(self.live.len() - 1))
    }
    /// The live citation `which` has shown its text.
    pub fn shown(&mut self, which: usize) {
        if let Some(open) = self.showing.iter().position(|(live, ..)| *live == which) {
            let (_, paragraph, start) = self.showing.remove(open);
            let text = &self.paragraphs[paragraph].text;
            self.live[which].shown = text[start..].to_owned();
            self.live[which].bytes = start..text.len();
        }
    }
    /// The text just pushed, `len` bytes at `at`, is written at `source`.
    pub fn written(&mut self, paragraph: usize, at: usize, len: usize, source: Range<usize>) {
        let file = self.files.len().saturating_sub(1);
        if let Some(pieces) = &mut self.pieces {
            pieces.push(Piece {
                paragraph,
                at,
                len,
                file,
                source,
            });
        }
    }
    pub fn open(&mut self, part: Part) -> Result<usize, Refusal> {
        if self.paragraphs.len() >= MAX_PARAGRAPHS {
            return Err(Refusal::TooLarge);
        }
        self.paragraphs.push(Paragraph {
            part,
            text: String::new(),
            note: self.here().filter(|_| part == Part::Note),
        });
        self.stack.push((self.paragraphs.len() - 1, 0));
        Ok(self.paragraphs.len() - 1)
    }
    pub fn close(&mut self) {
        self.stack.pop();
    }
    pub fn opaque(&mut self, open: bool) {
        if let Some((_, opaque)) = self.stack.last_mut() {
            *opaque = if open { *opaque + 1 } else { opaque.saturating_sub(1) };
        }
    }
    /// The paragraph text now counts for, if any.
    pub fn current(&self) -> Option<usize> {
        self.stack
            .last()
            .filter(|(_, opaque)| *opaque == 0)
            .map(|(index, _)| *index)
    }
    /// Add `text` to paragraph `index`; where it starts in that paragraph.
    pub fn push(&mut self, index: usize, text: &str) -> Result<usize, Refusal> {
        self.text += text.len();
        if self.text > MAX_TEXT_BYTES {
            return Err(Refusal::TooLarge);
        }
        let paragraph = &mut self.paragraphs[index].text;
        let at = paragraph.len();
        paragraph.push_str(text);
        Ok(at)
    }
}

/// A piece of a paragraph's text as written: kept text, and the places
/// where an edit's runs go.
#[derive(Debug, PartialEq, Eq)]
pub enum Segment<'a> {
    Text(&'a str),
    Insert(usize),
    /// `edits.marks[index]`, written as it is.
    Mark(usize),
}

/// The checked replacements, by paragraph.
pub struct Plan<'e> {
    pub edits: &'e Edits,
    /// Each paragraph's edits, as a range of `edits.citations`.
    by_paragraph: std::collections::BTreeMap<usize, std::ops::Range<usize>>,
    /// Each paragraph's marks, as a range of `edits.marks`.
    marks: std::collections::BTreeMap<usize, std::ops::Range<usize>>,
}

impl<'e> Plan<'e> {
    /// Refuse replacements that do not fit `paragraphs`: out of order,
    /// overlapping, empty, off a character boundary or outside the body.
    pub fn new(paragraphs: &[Paragraph], edits: &'e Edits) -> Result<Self, Refusal> {
        let mut by_paragraph = std::collections::BTreeMap::<usize, std::ops::Range<usize>>::new();
        let mut last: Option<(usize, usize)> = None;
        for (index, edit) in edits.citations.iter().enumerate() {
            let text = &paragraphs.get(edit.paragraph).ok_or(Refusal::Mismatch)?;
            let fits = text.part == Part::Body
                && edit.start < edit.end
                && edit.end <= text.text.len()
                && text.text.is_char_boundary(edit.start)
                && text.text.is_char_boundary(edit.end)
                && last.is_none_or(|last| last <= (edit.paragraph, edit.start))
                && !edit.runs.is_empty();
            if !fits {
                return Err(Refusal::Mismatch);
            }
            last = Some((edit.paragraph, edit.end));
            by_paragraph.entry(edit.paragraph).or_insert(index..index).end = index + 1;
        }
        let mut marks = std::collections::BTreeMap::<usize, std::ops::Range<usize>>::new();
        let mut last: Option<(usize, usize)> = None;
        for (index, mark) in edits.marks.iter().enumerate() {
            let text = &paragraphs.get(mark.paragraph).ok_or(Refusal::Mismatch)?;
            let fits = text.part == Part::Body
                && edits.citations.is_empty()
                && mark.at > 0
                && mark.at <= text.text.len()
                && text.text.is_char_boundary(mark.at)
                && last.is_none_or(|last| last < (mark.paragraph, mark.at))
                && !mark.xml.is_empty();
            if !fits {
                return Err(Refusal::Mismatch);
            }
            last = Some((mark.paragraph, mark.at));
            marks.entry(mark.paragraph).or_insert(index..index).end = index + 1;
        }
        if let Some(at) = edits.bibliography.at {
            let place = paragraphs.get(at).ok_or(Refusal::Mismatch)?;
            let placeholder = if edits.bibliography.table.is_some() {
                "[table of authorities]"
            } else {
                "[bibliography]"
            };
            if place.part != Part::Body
                || place.text.trim() != placeholder
                || by_paragraph.contains_key(&at)
                || marks.contains_key(&at)
            {
                return Err(Refusal::Mismatch);
            }
        }
        Ok(Self {
            edits,
            by_paragraph,
            marks,
        })
    }

    fn of(&self, paragraph: usize) -> &'e [Edit] {
        self.by_paragraph
            .get(&paragraph)
            .map_or(&[], |range| &self.edits.citations[range.clone()])
    }

    /// The index in `edits.citations` of the first edit of `paragraph`.
    fn first(&self, paragraph: usize) -> usize {
        self.by_paragraph.get(&paragraph).map_or(0, |range| range.start)
    }

    /// How text `text`, at byte `at` of paragraph `paragraph`, is written;
    /// `None` when no edit touches it.
    pub fn segments<'t>(&self, paragraph: usize, at: usize, text: &'t str) -> Option<Vec<Segment<'t>>> {
        if let Some(range) = self.marks.get(&paragraph) {
            return self.marked(range.clone(), at, text);
        }
        let end = at + text.len();
        let edits = self.of(paragraph);
        if !edits.iter().any(|edit| edit.start < end && edit.end > at) {
            return None;
        }
        let first = self.first(paragraph);
        let mut segments = Vec::new();
        let mut cursor = at;
        for (offset, edit) in edits.iter().enumerate() {
            if edit.end <= at || edit.start >= end {
                continue;
            }
            if edit.start >= cursor {
                segments.push(Segment::Text(&text[cursor - at..edit.start - at]));
                segments.push(Segment::Insert(first + offset));
            }
            cursor = cursor.max(edit.end.min(end));
        }
        segments.push(Segment::Text(&text[cursor - at..]));
        segments.retain(|segment| *segment != Segment::Text(""));
        Some(segments)
    }

    /// `text` at byte `at` with the marks that fall after its first byte
    /// and no later than its end; `None` when none do.
    fn marked<'t>(&self, range: std::ops::Range<usize>, at: usize, text: &'t str) -> Option<Vec<Segment<'t>>> {
        let end = at + text.len();
        let mut segments = Vec::new();
        let mut cursor = at;
        for index in range {
            let mark = &self.edits.marks[index];
            if mark.at > at && mark.at <= end {
                segments.push(Segment::Text(&text[cursor - at..mark.at - at]));
                segments.push(Segment::Mark(index));
                cursor = mark.at;
            }
        }
        if segments.is_empty() {
            return None;
        }
        segments.push(Segment::Text(&text[cursor - at..]));
        segments.retain(|segment| *segment != Segment::Text(""));
        Some(segments)
    }

    /// Whether a piece that cannot be split, `len` bytes at `at`, lies inside
    /// an edit. One an edit starts on cannot carry its runs.
    pub fn removes(&self, paragraph: usize, at: usize, len: usize) -> Result<bool, Refusal> {
        for edit in self.of(paragraph) {
            if edit.start == at {
                return Err(Refusal::Mismatch);
            }
            if edit.start < at && at + len <= edit.end {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// One child element of a property list (`w:rPr`, `w:pPr`), as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Child {
    pub name: Vec<u8>,
    pub xml: String,
}

/// Collects the child elements of one element while the events pass.
#[derive(Default)]
pub struct Capture {
    pub children: Vec<Child>,
    namespaces: BTreeMap<String, String>,
    depth: usize,
    current: Option<(Vec<u8>, quick_xml::Writer<Vec<u8>>)>,
}

impl Capture {
    /// Record `event`, inside the captured element. `false` once it has closed.
    pub fn take(&mut self, event: &Event<'_>) -> Result<bool, Refusal> {
        let mut event = event.clone();
        if self.depth == 0
            && let Event::Start(element) | Event::Empty(element) = &mut event
        {
            for (name, value) in &self.namespaces {
                // A declaration on the child itself overrides its ancestors.
                if !element
                    .attributes()
                    .any(|attribute| attribute.is_ok_and(|attribute| attribute.key.into_inner() == name))
                {
                    element.push_attribute((name.as_str(), value.as_str()));
                }
            }
        }
        match &event {
            Event::End(_) if self.depth == 0 => return Ok(false),
            Event::Start(element) if self.depth == 0 => {
                self.current = Some((
                    element.name().into_inner().as_bytes().to_vec(),
                    quick_xml::Writer::new(Vec::new()),
                ));
            }
            Event::Empty(element) if self.depth == 0 => {
                let mut writer = quick_xml::Writer::new(Vec::new());
                writer.write_event(event.borrow()).map_err(|_| Refusal::Damaged)?;
                self.children.push(Child {
                    name: element.name().into_inner().as_bytes().to_vec(),
                    xml: String::from_utf8(writer.into_inner()).map_err(|_| Refusal::Damaged)?,
                });
                return Ok(true);
            }
            _ => {}
        }
        if let Some((_, writer)) = &mut self.current {
            writer.write_event(event.borrow()).map_err(|_| Refusal::Damaged)?;
        }
        match &event {
            Event::Start(_) => self.depth += 1,
            Event::End(_) => {
                self.depth -= 1;
                if self.depth == 0
                    && let Some((name, writer)) = self.current.take()
                {
                    self.children.push(Child {
                        name,
                        xml: String::from_utf8(writer.into_inner()).map_err(|_| Refusal::Damaged)?,
                    });
                }
            }
            _ => {}
        }
        Ok(true)
    }
}

/// `children` in the order a schema's sequence lists them; names it does not
/// list keep their place after the listed ones, and `last` goes last.
pub fn ordered(mut children: Vec<Child>, order: &[&str], last: &str) -> String {
    let rank = |child: &Child| {
        order
            .iter()
            .position(|name| name.as_bytes() == child.name)
            .unwrap_or(if child.name == last.as_bytes() {
                order.len() + 1
            } else {
                order.len()
            })
    };
    children.sort_by_key(rank);
    children.into_iter().map(|child| child.xml).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::DisplayRun;

    #[test]
    fn validation_checks_normalized_namespace_uris() {
        assert_eq!(
            validate(
                r#"<root xmlns:xml="http://www.w3.org/XML/1998/namespac&#101;"><child xml:space="preserve"/></root>"#
            ),
            Ok(())
        );
        assert_eq!(
            validate(r#"<root xmlns:other="http://www.w3.org/XML/1998/namespac&#101;"/>"#),
            Err(Refusal::Damaged)
        );
    }

    fn edit(paragraph: usize, start: usize, end: usize) -> Edit {
        Edit {
            paragraph,
            start,
            end,
            runs: vec![DisplayRun {
                text: "X".into(),
                ..DisplayRun::default()
            }],
        }
    }

    #[test]
    fn a_replacement_split_across_pieces_is_written_once_at_its_start() {
        let paragraphs = vec![Paragraph {
            part: Part::Body,
            text: "See [@vale2024] now".into(),
            note: None,
        }];
        let edits = Edits {
            citations: vec![edit(0, 4, 15)],
            bibliography: super::super::Bibliography {
                at: None,
                entries: vec![],
                hanging_indent: false,
                table: None,
            },
            marks: vec![],
        };
        let plan = Plan::new(&paragraphs, &edits).unwrap();
        // "See [@va" | "le20" | "24] now"
        assert_eq!(
            plan.segments(0, 0, "See [@va"),
            Some(vec![Segment::Text("See "), Segment::Insert(0)])
        );
        assert_eq!(plan.segments(0, 8, "le20"), Some(vec![]));
        assert_eq!(plan.segments(0, 12, "24] now"), Some(vec![Segment::Text(" now")]));
        assert_eq!(plan.removes(0, 9, 1), Ok(true));
        assert_eq!(plan.removes(0, 4, 1), Err(Refusal::Mismatch));

        let mut overlapping = edits.clone();
        overlapping.citations.push(edit(0, 10, 12));
        assert!(Plan::new(&paragraphs, &overlapping).is_err());
    }
}

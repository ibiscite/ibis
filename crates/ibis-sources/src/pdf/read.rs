//! The PDF reader's side of the child process (decision 0055): parsing an
//! opened PDF's bytes with `lopdf`, a pure-Rust parser without unsafe code,
//! into each page's text and the printed labels of the document's
//! `/PageLabels`. Only the `pdf-reader` feature builds it, which only the
//! `ibis` command enables for its `ibis __extract-pdf` child; the parent
//! bounds the time, checks the answer again and decides what may be cited.

use super::{Answer, DETAILS, Extracted, LABELS_ONLY, MAX_FILE_BYTES, MAX_PAGES, MAX_TEXT_BYTES, Refusal};
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Encoding, LoadOptions, Object, ObjectId};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{Read, Write};

/// The most one stream may inflate to: page content, object and font streams.
const MAX_STREAM_BYTES: usize = 64 * 1024 * 1024;
/// Nested `/Kids` levels and nodes read from a page label tree.
const MAX_TREE_DEPTH: usize = 32;
const MAX_TREE_NODES: usize = 4096;
const MAX_PREFIX_CHARS: usize = 64;
const MAX_LABEL_BYTES: usize = 1024 * 1024;
// Decimal u64, Roman (up to 16 thousands) and alphabetic suffixes all fit.
const MAX_NUMBER_BYTES: usize = 32;

/// Reads the PDF from `input` and answers on `output`.
pub fn child(arguments: &[OsString], mut input: impl Read, mut output: impl Write) -> u8 {
    let (labels_only, details) = match arguments {
        [] => (false, false),
        [flag] if flag == LABELS_ONLY => (true, false),
        [flag] if flag == DETAILS => (false, true),
        _ => return 2,
    };
    let mut bytes = Vec::new();
    let answer = match (&mut input).take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes) {
        Err(_) => Answer::Refused(Refusal::Damaged),
        Ok(_) if details => match super::read_details::details(&bytes) {
            Ok(said) => Answer::Details(Box::new(said)),
            Err(refusal) => Answer::Refused(refusal),
        },
        Ok(_) => match extract(&bytes, labels_only) {
            Ok(extracted) => Answer::Read(extracted),
            Err(refusal) => Answer::Refused(refusal),
        },
    };
    drop(bytes);
    match serde_json::to_writer(&mut output, &answer).and_then(|()| output.flush().map_err(serde_json::Error::io)) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// The parsed PDF in `bytes` and its pages, within the file and page bounds.
pub(crate) fn load(bytes: &[u8]) -> Result<(Document, Vec<ObjectId>), Refusal> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(Refusal::TooLarge);
    }
    if !super::has_mark(bytes) {
        return Err(Refusal::NotPdf);
    }
    let options = LoadOptions {
        max_decompressed_size: Some(MAX_STREAM_BYTES),
        ..LoadOptions::default()
    };
    let document = Document::load_mem_with_options(bytes, options).map_err(|_| Refusal::Damaged)?;
    // A PDF that opens with no password is decrypted as it loads; one that
    // needs a password keeps its objects locked.
    if document.trailer.has(b"Encrypt") && document.encryption_state.is_none() {
        return Err(Refusal::Locked);
    }
    let pages: Vec<ObjectId> = document.page_iter().take(MAX_PAGES as usize + 1).collect();
    if pages.is_empty() {
        return Err(Refusal::Damaged);
    }
    if pages.len() > MAX_PAGES as usize {
        return Err(Refusal::TooLarge);
    }
    Ok((document, pages))
}

/// A PDF's pages, their text unless `labels_only`, and their labels.
pub fn extract(bytes: &[u8], labels_only: bool) -> Result<Extracted, Refusal> {
    let (document, pages) = load(bytes)?;
    let count = u32::try_from(pages.len()).map_err(|_| Refusal::TooLarge)?;
    // Even a labels-only answer must check the tree against printed numbers.
    let text = if labels_only && !document.catalog().is_ok_and(|catalog| catalog.has(b"PageLabels")) {
        None
    } else {
        let mut total = 0usize;
        let mut text = Vec::with_capacity(pages.len());
        for page in &pages {
            let page = page_text(&document, *page);
            total = total.saturating_add(page.len());
            if total > MAX_TEXT_BYTES {
                return Err(Refusal::TooLarge);
            }
            text.push(page);
        }
        if !labels_only && !text.iter().any(|page| crate::reading::has_searchable_text(page)) {
            return Err(Refusal::NoText);
        }
        Some(text)
    };
    Ok(Extracted {
        pages: count,
        labels: page_labels(&document, text.as_deref().unwrap_or_default()),
        text: if labels_only { None } else { text },
    })
}

/// Form XObjects nested inside one another, at most; deeper ones are skipped.
const MAX_FORM_DEPTH: usize = 8;
/// Form XObjects drawn on one page, at most.
const MAX_PAGE_FORMS: usize = 256;

/// The text a page shows, one line per text line, including text drawn by
/// the page's form XObjects (stamped, imposed or wrapped pages). Explicitly
/// positioned parallel columns read down before moving across the page.
pub(crate) fn page_text(document: &Document, page: ObjectId) -> String {
    let resources = match document.get_page_resources(page) {
        Ok((direct, ids)) => direct
            .into_iter()
            .chain(ids.into_iter().filter_map(|id| document.get_dictionary(id).ok()))
            .collect(),
        Err(_) => Vec::new(),
    };
    let Ok(content) = document.get_page_content_with_limit(page, MAX_STREAM_BYTES) else {
        return String::new();
    };
    let mut walk = Walk {
        text: String::new(),
        position: None,
        coordinates: Vec::new(),
        upright: true,
        forms: 0,
        open: Vec::new(),
    };
    walk.run(document, &resources, &resources, &content);
    let text = walk.text.trim_end();
    let ordered = walk.upright.then(|| column_order(text, &walk.coordinates)).flatten();
    clean(ordered.as_deref().unwrap_or(text))
}

/// The text shown so far on one page, and where each line began.
struct Walk {
    text: String,
    position: Option<(f64, f64)>,
    coordinates: Vec<Option<(f64, f64)>>,
    upright: bool,
    /// Forms drawn so far on the page.
    forms: usize,
    /// The forms being drawn, outermost first, so a form never draws itself.
    open: Vec<ObjectId>,
}

impl Walk {
    fn line(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }

    /// Show the text of `content`, drawn with `resources`; `page` holds the
    /// page's own, which a form without resources of its own uses.
    fn run(&mut self, document: &Document, page: &[&Dictionary], resources: &[&Dictionary], content: &[u8]) {
        let Ok(content) = Content::decode(content) else { return };
        let fonts = fonts(document, resources);
        let encodings: BTreeMap<Vec<u8>, Encoding> = fonts
            .iter()
            .filter_map(|(name, font)| {
                // lopdf otherwise prefers /Encoding, losing glyphs that only the
                // font's authoritative Unicode map describes (notably ligatures).
                let mut unicode = font.clone();
                unicode.remove(b"Encoding");
                let encoding = match unicode.get_font_encoding_with_limit(document, MAX_STREAM_BYTES) {
                    Ok(Encoding::UnicodeMapEncoding(map)) => Encoding::UnicodeMapEncoding(map),
                    _ => font.get_font_encoding_with_limit(document, MAX_STREAM_BYTES).ok()?,
                };
                Some((name.clone(), encoding))
            })
            .collect();
        let mut encoding = None;
        for operation in &content.operations {
            let operands = operation.operands.as_slice();
            match operation.operator.as_str() {
                "Tf" => {
                    encoding = operands
                        .first()
                        .and_then(|font| font.as_name().ok())
                        .and_then(|font| encodings.get(font));
                }
                "BT" => self.position = None,
                "Tj" | "TJ" => {
                    let at_start = self.text.is_empty() || self.text.ends_with('\n');
                    let before = self.text.len();
                    show(&mut self.text, encoding, operands);
                    if at_start && self.text.len() > before {
                        self.coordinates.push(self.position);
                    }
                }
                "'" => {
                    self.upright = false;
                    self.line();
                    show(&mut self.text, encoding, operands);
                }
                "\"" => {
                    self.upright = false;
                    self.line();
                    show(&mut self.text, encoding, operands.get(2..).unwrap_or_default());
                }
                // A move down starts a line; a move along the same line is a space.
                "Td" | "TD" => {
                    if let [dx, dy] = operands
                        && let (Some(dx), Some(dy)) = (number(dx), number(dy))
                    {
                        let (x, y) = self.position.unwrap_or((0.0, 0.0));
                        self.position = Some((x + dx, y + dy));
                        if dy != 0.0 || dx.abs() >= 110.0 {
                            self.line();
                        } else if !self.text.is_empty() && !self.text.ends_with([' ', '\n']) {
                            self.text.push(' ');
                        }
                    }
                }
                "Tm" => {
                    self.line();
                    self.upright &= operands.get(1).and_then(number) == Some(0.0)
                        && operands.get(2).and_then(number) == Some(0.0)
                        && operands.first().and_then(number).is_some_and(|a| a > 0.0)
                        && operands.get(3).and_then(number).is_some_and(|d| d > 0.0);
                    self.position = operands.get(4).and_then(number).zip(operands.get(5).and_then(number));
                }
                "T*" => {
                    self.upright = false;
                    self.line();
                }
                "cm" => self.upright = false,
                "ET" => self.line(),
                "Do" => {
                    if let Some(name) = operands.first().and_then(|name| name.as_name().ok()) {
                        self.form(document, page, resources, name);
                    }
                }
                _ => (),
            }
        }
    }

    /// Show the text of the form XObject `name` names in `resources`.
    fn form(&mut self, document: &Document, page: &[&Dictionary], resources: &[&Dictionary], name: &[u8]) {
        let Some(id) = resources.iter().find_map(|resources| {
            dictionary(document, resources.get(b"XObject").ok()?)?
                .get(name)
                .ok()?
                .as_reference()
                .ok()
        }) else {
            return;
        };
        if self.open.len() >= MAX_FORM_DEPTH || self.forms >= MAX_PAGE_FORMS || self.open.contains(&id) {
            return;
        }
        let Ok(stream) = document.get_object(id).and_then(Object::as_stream) else {
            return;
        };
        if stream.dict.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Form".as_slice()) {
            return;
        }
        let Ok(content) = stream.get_plain_content_with_limit(MAX_STREAM_BYTES) else {
            return;
        };
        self.forms += 1;
        // Text drawn through a form is placed by its own matrix.
        self.upright = false;
        self.line();
        let own = stream
            .dict
            .get(b"Resources")
            .ok()
            .and_then(|resources| dictionary(document, resources));
        let resources: Vec<&Dictionary> = own.map_or_else(|| page.to_vec(), |own| vec![own]);
        self.open.push(id);
        self.run(document, page, &resources, &content);
        self.open.pop();
        self.line();
    }
}

/// The fonts `resources` name, the first naming each one winning, with Type 1
/// encodings read from the font program where the PDF gives none.
fn fonts(document: &Document, resources: &[&Dictionary]) -> BTreeMap<Vec<u8>, Dictionary> {
    let mut fonts = BTreeMap::new();
    for resources in resources {
        let Some(found) = resources
            .get(b"Font")
            .ok()
            .and_then(|fonts| dictionary(document, fonts))
        else {
            continue;
        };
        for (name, font) in found {
            if fonts.contains_key(name) {
                continue;
            }
            let Some(font) = dictionary(document, font) else {
                continue;
            };
            let mut font = font.clone();
            if let Some(encoding) = type1_encoding(document, &font) {
                font.set("Encoding", encoding);
            }
            fonts.insert(name.clone(), font);
        }
    }
    fonts
}

fn column_order(text: &str, coordinates: &[Option<(f64, f64)>]) -> Option<String> {
    let mut lines = text
        .lines()
        .zip(coordinates)
        .map(|(line, point)| {
            let (x, y) = (*point)?;
            (x.is_finite() && y.is_finite()).then_some((x, y, line))
        })
        .collect::<Option<Vec<_>>>()?;
    if lines.len() != text.lines().count() || lines.len() != coordinates.len() || lines.len() < 6 {
        return None;
    }
    lines.sort_by(|left, right| left.0.total_cmp(&right.0));
    let (split, gutter) = lines
        .windows(2)
        .enumerate()
        .map(|(index, pair)| (index + 1, pair[1].0 - pair[0].0))
        .max_by(|left, right| left.1.total_cmp(&right.1))?;
    let width = lines.last()?.0 - lines.first()?.0;
    if split < 3 || lines.len() - split < 3 || gutter < 110.0 || gutter < width * 0.65 {
        return None;
    }
    let (left, right) = lines.split_at_mut(split);
    for column in [&mut *left, &mut *right] {
        column.sort_by(|before, after| after.1.total_cmp(&before.1));
    }
    // Require strongly overlapping columns. Indented lists and separate
    // blocks of text keep the content stream order.
    let top = left.first()?.1.min(right.first()?.1);
    let bottom = left.last()?.1.max(right.last()?.1);
    let height = left.first()?.1.max(right.first()?.1) - left.last()?.1.min(right.last()?.1);
    if top - bottom < (height * 0.65).max(12.0) {
        return None;
    }
    Some(
        lines
            .into_iter()
            .map(|(_, _, line)| line)
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// Without a PDF /Encoding, Type 1 fonts use their embedded encoding vector.
/// Read explicit `dup code /glyph put` entries; never execute PostScript.
fn type1_encoding(document: &Document, font: &Dictionary) -> Option<Dictionary> {
    if font.has(b"Encoding") || font.has(b"ToUnicode") || font.get(b"Subtype").ok()?.as_name().ok()? != b"Type1" {
        return None;
    }
    let descriptor = font.get_deref(b"FontDescriptor", document).ok()?.as_dict().ok()?;
    let stream = descriptor.get_deref(b"FontFile", document).ok()?.as_stream().ok()?;
    let length = usize::try_from(stream.dict.get(b"Length1").ok()?.as_i64().ok()?).ok()?;
    let data = stream.get_plain_content_with_limit(MAX_STREAM_BYTES).ok()?;
    // A notice may hold Latin-1 bytes; the vector itself is ASCII.
    let program = String::from_utf8_lossy(data.get(..length)?);
    let mut tokens = program
        .lines()
        .flat_map(|line| line.split('%').next().unwrap_or_default().split_ascii_whitespace())
        .skip_while(|token| *token != "/Encoding")
        .skip(1);
    // Static vectors are common in subset fonts; other PostScript layouts
    // retain lopdf's fallback rather than guessing the font's encoding.
    if tokens.next()? != "256" || tokens.next()? != "array" {
        return None;
    }
    let mut differences = Vec::new();
    while let Some(token) = tokens.next() {
        match token {
            "def" | "eexec" => break,
            "dup" => {
                let code = tokens.next()?.parse::<u8>().ok();
                let glyph = tokens.next()?.strip_prefix('/');
                if tokens.next()? == "put"
                    && let (Some(code), Some(glyph)) = (code, glyph)
                {
                    differences.push(Object::Integer(i64::from(code)));
                    differences.push(Object::Name(glyph.as_bytes().to_vec()));
                }
            }
            _ => (),
        }
    }
    if differences.is_empty() {
        return None;
    }
    let mut encoding = Dictionary::new();
    encoding.set("Differences", differences);
    Some(encoding)
}

/// Appends the strings `operands` show; a wide gap in a `TJ` array is a space.
fn show(text: &mut String, encoding: Option<&Encoding>, operands: &[Object]) {
    let Some(encoding) = encoding else { return };
    for operand in operands {
        match operand {
            Object::String(bytes, _) => {
                let _ = encoding.write_to_string(bytes, text);
            }
            Object::Array(parts) => show(text, Some(encoding), parts),
            gap if number(gap).is_some_and(|gap| gap < -200.0) && !text.ends_with([' ', '\n']) => text.push(' '),
            _ => (),
        }
    }
}

fn number(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(value) => Some(*value as f64),
        Object::Real(value) => Some(f64::from(*value)),
        _ => None,
    }
}

/// No control characters but line breaks and tabs: they would only grow the
/// answer and could never be shown.
fn clean(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '\r' => '\n',
            '\u{c}' => ' ',
            other => other,
        })
        .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
        .collect::<String>()
        .replace('\u{fb00}', "ff")
        .replace('\u{fb01}', "fi")
        .replace('\u{fb02}', "fl")
        .replace('\u{fb03}', "ffi")
        .replace('\u{fb04}', "ffl")
}

/// One range of a page label tree: its first page, counted from 0, and how
/// its pages are labelled (ISO 32000-1, 12.4.2).
struct LabelRange {
    first: usize,
    style: Option<u8>,
    prefix: String,
    start: u64,
}

/// Each page's label from `/PageLabels`, or none when the tree is absent,
/// damaged or contradicted by a printed page number. A page before the first
/// range has no label; a page without a printed number gives no evidence.
pub fn page_labels(document: &Document, text: &[String]) -> Option<Vec<Option<String>>> {
    let pages = text.len();
    if pages > MAX_PAGES as usize {
        return None;
    }
    let tree = document.catalog().ok()?.get(b"PageLabels").ok()?;
    let mut ranges = Vec::new();
    let mut nodes = 0;
    collect_ranges(document, tree, 0, &mut nodes, &mut ranges)?;
    if ranges.is_empty() {
        return None;
    }
    ranges.sort_by_key(|range| range.first);
    if ranges.windows(2).any(|pair| pair[0].first == pair[1].first) {
        return None;
    }
    // Budget every range before allocating or copying any per-page label.
    let mut total = 0usize;
    for (index, range) in ranges.iter().enumerate() {
        let first = range.first.min(pages);
        let end = ranges.get(index + 1).map_or(pages, |next| next.first.min(pages));
        let per_page = range.prefix.len().checked_add(MAX_NUMBER_BYTES)?;
        total = total.checked_add((end - first).checked_mul(per_page)?)?;
        if total > MAX_LABEL_BYTES {
            return None;
        }
    }
    let mut labels = vec![None; pages];
    for (index, range) in ranges.iter().enumerate() {
        let first = range.first.min(pages);
        let end = ranges.get(index + 1).map_or(pages, |next| next.first.min(pages));
        for (offset, slot) in labels[first..end].iter_mut().enumerate() {
            *slot = label(range, offset as u64);
            let page = text[first + offset].trim();
            let roman = matches!(range.style, Some(b'R' | b'r'));
            for line in page.lines().next().into_iter().chain(page.lines().next_back()) {
                let line = line.trim();
                if !line.is_empty()
                    && (line.bytes().all(|byte| byte.is_ascii_digit())
                        || roman && line.bytes().all(|byte| b"ivxlcdmIVXLCDM".contains(&byte)))
                    && Some(line) != slot.as_deref()
                {
                    return None;
                }
            }
        }
    }
    Some(labels)
}

fn collect_ranges(
    document: &Document,
    node: &Object,
    depth: usize,
    nodes: &mut usize,
    ranges: &mut Vec<LabelRange>,
) -> Option<()> {
    *nodes += 1;
    if depth > MAX_TREE_DEPTH || *nodes > MAX_TREE_NODES {
        return None;
    }
    let node = dictionary(document, node)?;
    if let Ok(kids) = node.get(b"Kids") {
        for kid in document.dereference(kids).ok()?.1.as_array().ok()? {
            collect_ranges(document, kid, depth + 1, nodes, ranges)?;
        }
    }
    if let Ok(numbers) = node.get(b"Nums") {
        let numbers = document.dereference(numbers).ok()?.1.as_array().ok()?;
        if numbers.len() % 2 != 0 || ranges.len() + numbers.len() / 2 > 2 * MAX_PAGES as usize {
            return None;
        }
        for pair in numbers.chunks(2) {
            let first = usize::try_from(document.dereference(&pair[0]).ok()?.1.as_i64().ok()?).ok()?;
            ranges.push(range(document, first, dictionary(document, &pair[1])?)?);
        }
    }
    Some(())
}

fn dictionary<'a>(document: &'a Document, object: &'a Object) -> Option<&'a Dictionary> {
    document.dereference(object).ok()?.1.as_dict().ok()
}

fn range(document: &Document, first: usize, entry: &Dictionary) -> Option<LabelRange> {
    let style = match entry.get(b"S") {
        Err(_) => None,
        Ok(style) => match document.dereference(style).ok()?.1.as_name().ok()? {
            name @ (b"D" | b"R" | b"r" | b"A" | b"a") => Some(name[0]),
            _ => return None,
        },
    };
    let prefix = match entry.get(b"P") {
        Err(_) => String::new(),
        Ok(prefix) => {
            let prefix = document.dereference(prefix).ok()?.1;
            // PDFDocEncoding, UTF-16 or UTF-8 plus BOM: reject an oversized
            // encoded string before the decoder makes another allocation.
            if prefix.as_str().ok()?.len() > 4 * MAX_PREFIX_CHARS + 3 {
                return None;
            }
            let prefix = lopdf::decode_text_string(prefix).ok()?;
            if prefix.chars().count() > MAX_PREFIX_CHARS {
                return None;
            }
            prefix
        }
    };
    let start = match entry.get(b"St") {
        Err(_) => 1,
        Ok(start) => u64::try_from(document.dereference(start).ok()?.1.as_i64().ok()?)
            .ok()
            .filter(|start| *start >= 1)?,
    };
    Some(LabelRange {
        first,
        style,
        prefix,
        start,
    })
}

/// The label of the page `offset` pages into `range`. A number too long to
/// be a citable label gives none.
fn label(range: &LabelRange, offset: u64) -> Option<String> {
    let value = range.start.checked_add(offset)?;
    let number = match range.style {
        None => String::new(),
        Some(b'D') => value.to_string(),
        Some(style @ (b'R' | b'r')) => {
            let roman = roman(value)?;
            if style == b'r' { roman.to_lowercase() } else { roman }
        }
        Some(style) => {
            // A to Z, then AA to ZZ, then AAA: one letter, repeated.
            let repeat = usize::try_from((value - 1) / 26 + 1)
                .ok()
                .filter(|repeat| *repeat <= 16)?;
            let letter = char::from(b'A' + ((value - 1) % 26) as u8);
            let letters = letter.to_string().repeat(repeat);
            if style == b'a' { letters.to_lowercase() } else { letters }
        }
    };
    Some(format!("{}{number}", range.prefix))
}

/// Upper-case Roman numerals; thousands repeat M, up to sixteen of them.
fn roman(mut value: u64) -> Option<String> {
    if value / 1000 > 16 {
        return None;
    }
    const NUMERALS: [(u64, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut roman = String::new();
    for (size, numeral) in NUMERALS {
        while value >= size {
            roman.push_str(numeral);
            value -= size;
        }
    }
    Some(roman)
}

/// One range of an invented PDF's label tree: its first page from 0, its
/// style (`D`, `R`, `r`, `A`, `a` or none), prefix and first number.
#[doc(hidden)]
pub type InventedLabels<'a> = (i64, Option<&'a str>, &'a str, i64);

/// An invented PDF for tests and fuzz seeds: one page per text, in Helvetica,
/// with a `/PageLabels` tree when `labels` gives one. Never a real document.
#[doc(hidden)]
pub fn invented_pdf(pages: &[&str], labels: Option<&[InventedLabels<'_>]>) -> Vec<u8> {
    invented_pages(pages.iter().copied().map(Some), labels)
}

/// An invented one-page scan with a grayscale image and no text.
#[doc(hidden)]
pub fn invented_scan() -> Vec<u8> {
    invented_pages([None], None)
}

fn invented_pages<'a>(
    pages: impl IntoIterator<Item = Option<&'a str>>,
    labels: Option<&[InventedLabels<'_>]>,
) -> Vec<u8> {
    use lopdf::content::Operation;
    let name = |name: &str| Object::Name(name.as_bytes().to_vec());
    let mut document = Document::with_version("1.7");
    let tree = document.new_object_id();
    let mut font = Dictionary::new();
    font.set("Type", name("Font"));
    font.set("Subtype", name("Type1"));
    font.set("BaseFont", name("Helvetica"));
    font.set("Encoding", name("WinAnsiEncoding"));
    let font = document.add_object(font);
    let mut fonts = Dictionary::new();
    fonts.set("F1", font);
    let mut resources = Dictionary::new();
    resources.set("Font", fonts);
    let resources = document.add_object(resources);
    let mut kids = Vec::new();
    for text in pages {
        let (operations, page_resources) = if let Some(text) = text {
            let mut operations = vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![name("F1"), 12.into()]),
                Operation::new("Td", vec![72.into(), 720.into()]),
            ];
            for (index, line) in text.lines().enumerate() {
                if index > 0 {
                    operations.push(Operation::new("Td", vec![0.into(), (-14).into()]));
                }
                operations.push(Operation::new("Tj", vec![Object::string_literal(line)]));
            }
            operations.push(Operation::new("ET", vec![]));
            (operations, Object::Reference(resources))
        } else {
            let mut image = Dictionary::new();
            image.set("Type", name("XObject"));
            image.set("Subtype", name("Image"));
            image.set("Width", 1);
            image.set("Height", 1);
            image.set("ColorSpace", name("DeviceGray"));
            image.set("BitsPerComponent", 8);
            let image = document.add_object(lopdf::Stream::new(image, vec![80]));
            let mut images = Dictionary::new();
            images.set("Im1", image);
            let mut resources = Dictionary::new();
            resources.set("XObject", images);
            (
                vec![Operation::new("Do", vec![name("Im1")])],
                Object::Dictionary(resources),
            )
        };
        let content = Content { operations }.encode().unwrap_or_default();
        let content = document.add_object(lopdf::Stream::new(Dictionary::new(), content));
        let mut page = Dictionary::new();
        page.set("Type", name("Page"));
        page.set("Parent", tree);
        page.set("Contents", content);
        page.set("Resources", page_resources);
        page.set("MediaBox", vec![0.into(), 0.into(), 612.into(), 792.into()]);
        kids.push(Object::Reference(document.add_object(page)));
    }
    let mut root = Dictionary::new();
    root.set("Type", name("Pages"));
    root.set("Count", i64::try_from(kids.len()).unwrap_or_default());
    root.set("Kids", kids);
    document.objects.insert(tree, Object::Dictionary(root));
    let mut catalog = Dictionary::new();
    catalog.set("Type", name("Catalog"));
    catalog.set("Pages", tree);
    if let Some(labels) = labels {
        let mut numbers = Vec::new();
        for (first, style, prefix, start) in labels {
            let mut entry = Dictionary::new();
            if let Some(style) = style {
                entry.set("S", name(style));
            }
            if !prefix.is_empty() {
                entry.set("P", lopdf::text_string(prefix));
            }
            entry.set("St", *start);
            numbers.push(Object::Integer(*first));
            numbers.push(Object::Dictionary(entry));
        }
        let mut tree = Dictionary::new();
        tree.set("Nums", numbers);
        catalog.set("PageLabels", tree);
    }
    let catalog = document.add_object(catalog);
    document.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    let _ = document.save_to(&mut bytes);
    bytes
}

#[cfg(test)]
#[path = "read_tests.rs"]
mod tests;

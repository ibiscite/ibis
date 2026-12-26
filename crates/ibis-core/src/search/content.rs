//! Searchable text acquired separately from the immutable library metadata.
//! Sources feed it off the search thread. Its text never enters a record or
//! search reply.
use super::{MatchField, normalize, push_apart};
use crate::{
    contract::{ItemRef, LibraryId},
    model::reading_text,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_MARK_BYTES: usize = 16 * 1024 * 1024;
const MAX_DOCUMENT_BYTES: usize = 2 * 1024 * 1024;
/// How much text goes between two places where the folded text and the text as it reads meet.
const PIECE: usize = 600;
/// How much of the text around a piece is read with it, more than a sentence that is shown whole.
const AROUND: usize = 800;

#[derive(Clone, Default)]
pub struct SearchContent {
    texts: BTreeMap<ItemRef, Document>,
    bytes: usize,
    marks: BTreeMap<ItemRef, Marks>,
    mark_bytes: usize,
}

/// The highlights of one paper, in reading order. Each is searched alone, so
/// words from two of them never add up to a match.
#[derive(Clone, Default)]
pub(super) struct Marks {
    pub list: Vec<Mark>,
    /// Some highlight, or part of one, is not here.
    pub incomplete: bool,
}

#[derive(Clone)]
pub(super) struct Mark {
    /// The marked words, then the comment, two spaces apart.
    pub text: String,
    /// The same as they read, a line each.
    pub read: String,
    /// The page as the PDF or the person numbers it.
    pub page: Option<String>,
}

impl Mark {
    /// A complete phrase in the marked words alone. Only push_apart puts
    /// two spaces in the normalized text, even when there is only a comment.
    pub(super) fn quotes(&self, phrase: &str) -> bool {
        let text = self.text.split("  ").next().unwrap_or_default();
        let bytes = text.as_bytes();
        text.match_indices(phrase).any(|(at, _)| {
            (at == 0 || bytes[at - 1] == b' ') && bytes.get(at + phrase.len()).is_none_or(|&next| next == b' ')
        })
    }
}

/// The pages of the highlights that match a search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HighlightPages {
    /// Each page once, in reading order; unnumbered ones are left out.
    pub known: Vec<String>,
    /// The page of every match, when no other is possible. A metadata hit
    /// needs a unique full title repeated in the marked words to propose it.
    pub certain: Option<String>,
}

#[derive(Clone, Default)]
pub(super) struct Document {
    notes: Text,
    attachments: Text,
}

/// Text folded for the search, and as it reads, to show a sentence of it.
#[derive(Clone, Default)]
pub(super) struct Text {
    folded: String,
    read: String,
    /// Where each piece begins in both.
    pieces: Vec<(usize, usize)>,
}

impl Text {
    /// Add one text, apart from those before it, as far as there is room for its folded words. The
    /// room it took, and whether all of it is here.
    fn add(&mut self, text: &str, room: usize) -> (usize, bool) {
        let before = self.folded.len();
        let mut apart = "  ";
        let mut rest = text;
        while !rest.is_empty() {
            let from = fit(rest, PIECE.min(rest.len())).len();
            let divides = |c: char| c.is_whitespace() || matches!(c, '。' | '、' | '，');
            let end = rest[from..]
                .char_indices()
                .find(|(_, c)| divides(*c))
                .map_or(rest.len(), |(at, c)| from + at + c.len_utf8());
            let (piece, after) = rest.split_at(end);
            rest = after;
            let folded = normalize(piece);
            if folded.is_empty() {
                self.read.push_str(piece);
                continue;
            }
            let left = (before + room).saturating_sub(self.folded.len() + apart.len());
            let kept = fit(&folded, left.min(folded.len()));
            if kept.is_empty() {
                return (self.folded.len() - before, false);
            }
            self.folded.push_str(apart);
            if apart == "  " {
                self.read.push_str("\n\n");
            }
            self.pieces.push((self.folded.len(), self.read.len()));
            self.folded.push_str(kept);
            self.read.push_str(piece);
            if kept.len() < folded.len() {
                return (self.folded.len() - before, false);
            }
            apart = " ";
        }
        (self.folded.len() - before, true)
    }

    /// The text around the piece that has the folded word at `at`, as it reads.
    pub fn around(&self, at: usize) -> &str {
        let piece = self
            .pieces
            .partition_point(|(folded, _)| *folded <= at)
            .saturating_sub(1);
        let start = |piece: usize| self.pieces.get(piece).map_or(self.read.len(), |(_, read)| *read);
        let from = fit(&self.read, start(piece).saturating_sub(AROUND)).len();
        let to = fit(&self.read, (start(piece + 1) + AROUND).min(self.read.len())).len();
        &self.read[from..to]
    }

    pub fn folded(&self) -> &str {
        &self.folded
    }
}

impl Document {
    pub fn text(&self, field: MatchField) -> &str {
        self.words(field).map_or("", Text::folded)
    }

    pub fn words(&self, field: MatchField) -> Option<&Text> {
        match field {
            MatchField::Note => Some(&self.notes),
            MatchField::Attachment => Some(&self.attachments),
            _ => None,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub enum TextAccess<'a> {
    #[default]
    Local,
    /// Connected agents cannot search notes or highlights. They can search attachment text
    /// only in libraries whose existing attachment grant allows it.
    Agent(&'a BTreeSet<LibraryId>),
}

impl TextAccess<'_> {
    pub(super) fn notes(self) -> bool {
        matches!(self, Self::Local)
    }

    pub(super) fn permits(self, field: MatchField, library: &LibraryId) -> bool {
        match self {
            Self::Local => true,
            Self::Agent(libraries) => field == MatchField::Attachment && libraries.contains(library),
        }
    }
}

impl SearchContent {
    pub fn add_note(&mut self, parent: ItemRef, text: &str) {
        self.add(parent, MatchField::Note, &reading_text(text));
    }

    /// False when the search budget left some of this attachment out.
    pub fn add_attachment(&mut self, parent: ItemRef, text: &str) -> bool {
        self.add(parent, MatchField::Attachment, text)
    }

    /// Add a highlight of `parent`, in reading order. `whole` is false when some of it is missing.
    pub fn add_highlight(&mut self, parent: ItemRef, text: &str, comment: &str, page: Option<&str>, whole: bool) {
        let marks = self.marks.entry(parent).or_default();
        marks.incomplete |= !whole;
        let mut words = normalize(text);
        push_apart(&mut words, &normalize(comment));
        if words.is_empty() {
            return;
        }
        let bytes = words.len() + page.map_or(0, str::len);
        if self.mark_bytes + bytes > MAX_MARK_BYTES {
            marks.incomplete = true;
            return;
        }
        self.mark_bytes += bytes;
        marks.list.push(Mark {
            text: words,
            read: [text.trim(), comment.trim()].join("\n").trim().into(),
            page: page.map(str::to_owned),
        });
    }

    pub(super) fn marks(&self) -> impl Iterator<Item = (&ItemRef, &Marks)> {
        self.marks.iter()
    }

    pub(super) fn marks_of(&self, id: &ItemRef) -> Option<&Marks> {
        self.marks.get(id)
    }

    pub fn has_room(&self) -> bool {
        self.bytes < MAX_BYTES - 2
    }

    fn add(&mut self, parent: ItemRef, field: MatchField, text: &str) -> bool {
        let room = MAX_BYTES.saturating_sub(self.bytes + 2);
        if room == 0 {
            return text.is_empty();
        }
        let max = MAX_DOCUMENT_BYTES.min(text.len());
        let document = self.texts.entry(parent).or_default();
        let words = if field == MatchField::Note {
            &mut document.notes
        } else {
            &mut document.attachments
        };
        let (bytes, complete) = words.add(fit(text, max), room + 2);
        self.bytes += bytes;
        complete && max == text.len()
    }

    pub(super) fn document(&self, id: &ItemRef) -> Option<&Document> {
        self.texts.get(id)
    }

    pub(super) fn documents(&self) -> impl Iterator<Item = (&ItemRef, &Document)> {
        self.texts.iter()
    }
}

fn fit(text: &str, mut end: usize) -> &str {
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

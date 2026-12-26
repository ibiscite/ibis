//! Searchable text acquired separately from the immutable library metadata.
//! Sources feed it off the search thread. Its text never enters a record or
//! search reply.
use super::{MatchField, normalize, push_apart};
use crate::{
    contract::{ItemRef, LibraryId},
    model::strip_markup,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_MARK_BYTES: usize = 16 * 1024 * 1024;
const MAX_DOCUMENT_BYTES: usize = 2 * 1024 * 1024;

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
    notes: String,
    attachments: String,
}

impl Document {
    pub fn text(&self, field: MatchField) -> &str {
        match field {
            MatchField::Note => &self.notes,
            MatchField::Attachment => &self.attachments,
            _ => "",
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
        self.add(parent, MatchField::Note, &strip_markup(text));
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
        let max = room.min(MAX_DOCUMENT_BYTES).min(text.len());
        let normalized = normalize(fit(text, max));
        if normalized.is_empty() {
            return max == text.len();
        }
        let complete = max == text.len() && normalized.len() <= room;
        let max = room.min(normalized.len());
        let document = self.texts.entry(parent).or_default();
        let field = if field == MatchField::Note {
            &mut document.notes
        } else {
            &mut document.attachments
        };
        let before = field.len();
        push_apart(field, fit(&normalized, max));
        self.bytes += field.len() - before;
        complete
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

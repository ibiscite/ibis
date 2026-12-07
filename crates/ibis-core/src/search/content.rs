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
const MAX_DOCUMENT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
pub struct SearchContent {
    texts: BTreeMap<ItemRef, Document>,
    bytes: usize,
}

#[derive(Default)]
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
    /// Connected agents cannot search notes. They can search attachment text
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

    pub fn add_attachment(&mut self, parent: ItemRef, text: &str) {
        self.add(parent, MatchField::Attachment, text);
    }

    pub fn has_room(&self) -> bool {
        self.bytes < MAX_BYTES - 2
    }

    fn add(&mut self, parent: ItemRef, field: MatchField, text: &str) {
        let room = MAX_BYTES.saturating_sub(self.bytes + 2);
        if room == 0 {
            return;
        }
        let max = room.min(MAX_DOCUMENT_BYTES).min(text.len());
        let normalized = normalize(fit(text, max));
        if normalized.is_empty() {
            return;
        }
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

//! A citation written as text in the app in front: LaTeX, Markdown or Typst.
//!
//! Ibis has understood one only if it would write the same characters again. LaTeX
//! has several ways to write a page, and there the same page is enough.

use super::citing::Session;
use crate::{Cancellation, Engine, outputs};
use ibis_core::contract::document::{Cite, TextKind};
use ibis_core::contract::picker::{PickerDetails, PickerOver, PickerRow};
use ibis_core::contract::{CitationForm, LibraryObject, Snapshot, SnapshotObject};
use ibis_core::syntax::manuscript;

pub(super) enum Found {
    /// The text to replace, and the format it is written in.
    Citation(PickerOver, String),
    /// A citation that Ibis could not write again as it stands.
    Unread,
    Nothing,
}

/// The formats a manuscript's text can hold, with how each is read.
const FORMATS: [(&str, TextKind); 8] = [
    ("autocite", TextKind::Latex),
    ("parencite", TextKind::Latex),
    ("textcite", TextKind::Latex),
    ("natbib", TextKind::Latex),
    ("cite", TextKind::Latex),
    ("pandoc", TextKind::Markdown),
    ("pandoc-bare", TextKind::Markdown),
    ("typst", TextKind::Typst),
];

fn kind(format: &str) -> Option<TextKind> {
    FORMATS.iter().find(|(id, _)| *id == format).map(|(_, kind)| *kind)
}

impl Session {
    /// The citation the cursor stands in. The format in use here is tried first: some
    /// citations look the same in two.
    pub(super) fn find_written(&self, engine: &Engine, before: &str, after: &str) -> Found {
        let line = format!("{before}{after}");
        let now = self
            .current_style()
            .map(str::to_owned)
            .filter(|format| kind(format).is_some());
        let others = FORMATS.iter().map(|(id, _)| (*id).to_owned());
        let mut found = Found::Nothing;
        let mut unread: Vec<std::ops::Range<usize>> = Vec::new();
        for format in now.into_iter().chain(others) {
            let Some((range, cited)) = kind(&format).and_then(|kind| manuscript::around(kind, &line, before.len()))
            else {
                continue;
            };
            let text = &line[range.clone()];
            // Part of a citation that Ibis can't write again is no citation of its own.
            if unread
                .iter()
                .any(|whole| whole.start < range.start || range.end < whole.end)
            {
                continue;
            }
            if self.read_written(engine, text, &format).is_some() {
                let units = |text: &str| text.encode_utf16().count();
                let over = PickerOver {
                    before: units(&line[range.start..before.len()]),
                    after: units(&line[before.len()..range.end]),
                    text: text.to_owned(),
                };
                return Found::Citation(over, format);
            }
            // An `@name` that no reference has may be anything.
            let known = engine
                .snapshot()
                .is_ok_and(|library| cited.cites.iter().any(|cite| named(&library, &cite.key).is_some()));
            if known || !text.starts_with('@') {
                found = Found::Unread;
                unread.push(range);
            }
        }
        found
    }

    /// Its references, if this format writes them as this same text, and whether a page
    /// stands among its words.
    pub(super) fn read_written(
        &self,
        engine: &Engine,
        text: &str,
        format: &str,
    ) -> Option<(Vec<(PickerRow, PickerDetails)>, bool)> {
        let first = text.chars().next()?.len_utf8();
        let (range, cited) = manuscript::around(kind(format)?, text, first)?;
        if range != (0..text.len()) {
            return None;
        }
        let library = engine.snapshot().ok()?;
        let rows = cited
            .cites
            .iter()
            .map(|cite| super::row(named(&library, &cite.key)?, self.language(), self.controls.details))
            .collect::<Option<Vec<_>>>()?;
        let forms = &outputs::find(format)?.forms;
        let written = cited.narrative.then_some(CitationForm::Narrative);
        let forms = std::iter::once(written).chain(forms.iter().map(|form| Some(*form)));
        let prefix = note_before(text);
        let mut close = None;
        for (form, plain) in forms.flat_map(|form| [(form, false), (form, true)]) {
            let details = cited.cites.iter().map(|cite| details(cite, prefix, form, plain));
            let entries: Vec<_> = rows.iter().cloned().zip(details).collect();
            let Some(again) = self.writes(engine, &entries, format) else {
                continue;
            };
            if again == text {
                let page = plain && cited.cites.iter().any(|cite| cite.locator.is_some());
                return Some((entries, page));
            }
            if close.is_none() && same_page(text, &again) {
                close = Some((entries, false));
            }
        }
        close
    }

    /// What Return would write for these.
    fn writes(&self, engine: &Engine, entries: &[(PickerRow, PickerDetails)], format: &str) -> Option<String> {
        let draft = super::citation_draft(entries.iter().map(|(row, details)| (row, details)), format, false);
        let request = crate::citations::draft_request(draft).ok()?;
        let prepared = engine
            .prepare_picker_citation(&request, None, &Cancellation::default())
            .ok()?;
        Some(prepared.result().copy_content(entries.len())?.text.to_owned())
    }
}

/// `plain` takes a page as the words that stand there: `[12]` where Ibis writes "p. 12".
fn details(cite: &Cite, before: Option<&str>, form: Option<CitationForm>, plain: bool) -> PickerDetails {
    let some = |text: &str| (!text.trim().is_empty()).then(|| text.trim().to_owned());
    let page = cite.locator.clone();
    let (locator, suffix) = match page {
        Some(page) if plain && cite.suffix.is_empty() => (None, some(&page.value)),
        page => (page, some(&cite.suffix)),
    };
    PickerDetails {
        locator,
        prefix: some(before.unwrap_or(&cite.prefix)),
        suffix,
        form: if cite.suppress_author {
            Some(CitationForm::YearOnly)
        } else {
            form.filter(|form| *form != CitationForm::Normal)
        },
    }
}

/// A LaTeX command up to its last note, that note, and the key after it.
fn last_note(text: &str) -> Option<(&str, &str, &str)> {
    let (head, key) = text.strip_prefix('\\')?.split_once(']')?;
    let (head, key) = match key.strip_prefix('[') {
        Some(second) => {
            let (_, key) = second.split_once(']')?;
            (&text[1..text.len() - second.len() - 1], key)
        }
        None => (head.split_once('[')?.0, key),
    };
    let note = &text[1 + head.len() + 1..text.len() - key.len() - 1];
    (key.starts_with('{') && !note.contains('[')).then_some((head, note, key))
}

/// The words before a LaTeX citation: the first of two notes, if they are plain.
fn note_before(text: &str) -> Option<&str> {
    let (head, _, _) = last_note(text)?;
    let words = head.split_once('[')?.1.strip_suffix(']')?;
    (!words.contains(['\\', '{', '}', '$', '~'])).then_some(words)
}

/// Whether two LaTeX citations differ only in how they write the same page.
fn same_page(text: &str, again: &str) -> bool {
    let (Some((head, _, key)), Some((other, _, same))) = (last_note(text), last_note(again)) else {
        return false;
    };
    let page = |text| {
        let (_, cited) = manuscript::around(TextKind::Latex, text, 1)?;
        let [cite] = &cited.cites[..] else { return None };
        (cite.suffix.trim().is_empty()).then(|| cite.locator.clone())?
    };
    head == other && key == same && page(text).is_some_and(|here| page(again) == Some(here))
}

/// The one reference with this key.
fn named<'a>(library: &'a Snapshot, key: &str) -> Option<&'a SnapshotObject> {
    let mut having = library.objects().iter().filter(|object| match &object.object {
        LibraryObject::Record(record) => record.lookup_keys().any(|name| name == key),
        _ => false,
    });
    let one = having.next()?;
    having.next().is_none().then_some(one)
}

//! The words of a saved web page, e-book or document, for the person to read
//! in the picker. Only a person's own choice of a file reaches this. AI apps
//! read through `read_attachment`, under their own permission.
use super::*;
use ibis_core::contract::picker::{PickerAttachment, PickerReading, PickerReadingTurn};
use ibis_sources::document::{MAX_OFFICE_BYTES, Refusal as Why};
use ibis_sources::pdf::{LocalPdf, MAX_TEXT_BYTES, PdfStamp};
use std::{ops::Range, path::Path, time::Duration};

/// Shorter than the picker waits for an answer, so a slow file still gives a
/// reason. Finding, reading and extracting the file share it.
const READING_BUDGET: Duration = Duration::from_secs(12);

/// Why there is nothing to read, as a catalogue message.
type Unread = &'static str;
const CHANGED: Unread = "picker-reading-changed";
const EMPTY: Unread = "picker-reading-empty";
const TOO_LARGE: Unread = "picker-reading-too-large";
const UNAVAILABLE: Unread = "picker-reading-unavailable";

/// One reading of one file. Its parts all come from here, so an edit to the
/// file cannot mix two editions. It holds private text: no `Debug`.
pub(crate) struct CleanReading {
    item: ItemRef,
    reference: String,
    attachment: String,
    file: Option<PickerAttachment>,
    words: Result<Parts, Unread>,
    /// Files outside the library could be read then.
    outside: bool,
}

impl CleanReading {
    /// What a turn shows when the reading it belongs to is gone.
    pub(crate) fn changed(item: &ItemRef, reference: &str, attachment: &str) -> Self {
        Self {
            item: item.clone(),
            reference: reference.to_owned(),
            attachment: attachment.to_owned(),
            file: None,
            words: Err(CHANGED),
            outside: false,
        }
    }

    /// Whether this is the reading of `attachment`, and Ibis may still show it.
    pub(crate) fn serves(&self, engine: &Engine, item: &ItemRef, attachment: &str) -> bool {
        &self.item == item && self.attachment == attachment && (!self.outside || engine.outside_library())
    }

    /// One part, or the reason there is none. The view can still offer the original.
    pub(crate) fn view(&self, part: Option<u32>, language: Language) -> PickerReading {
        let say = |key: &str| crate::catalogue::say(language, key, &[]);
        let number = part.unwrap_or(1);
        let read = self.words.as_ref().map_err(|why| *why).and_then(|words| {
            let text = words.part(number).ok_or(CHANGED)?;
            Ok((text, u32::try_from(words.parts.len()).unwrap_or(u32::MAX)))
        });
        let (text, count, note) = match read {
            Ok((text, count)) => (text, count, "picker-reading-text-only"),
            Err(why) => ("", 0, why),
        };
        let turn = |key, part: Option<u32>| {
            part.filter(|part| (1..=count).contains(part))
                .map(|part| PickerReadingTurn { label: say(key), part })
        };
        PickerReading {
            title: say("picker-reading-title"),
            reference: self.reference.clone(),
            item: self.item.clone(),
            attachment: self.attachment.clone(),
            note: say(note),
            text: text.to_owned(),
            position: (count > 1).then(|| {
                crate::catalogue::say(
                    language,
                    "picker-reading-position",
                    &[("part", &number.to_string()), ("count", &count.to_string())],
                )
            }),
            previous: turn("picker-reading-previous", number.checked_sub(1)),
            next: turn("picker-reading-next", number.checked_add(1)),
            open: self
                .file
                .as_ref()
                .is_some_and(|file| file.can_open)
                .then(|| say("picker-reading-open")),
            file: self.file.as_ref().map(|file| file.label.clone()),
            turned: part.is_some(),
        }
    }
}

impl Engine {
    /// The kind of a file whose words this engine can show, by its library's type.
    pub(super) fn readable_kind(&self, media_type: &str) -> Option<ReadableKind> {
        ReadableKind::of(media_type).filter(|kind| *kind == ReadableKind::Plain || self.documents.is_some())
    }

    /// Read the file `id` names among `item`'s attachments, once. The setting
    /// for files outside the library applies.
    pub(crate) fn clean_reading(
        &self,
        item: &ItemRef,
        reference: &str,
        id: &str,
        cancel: &Cancellation,
    ) -> CleanReading {
        let cancel = cancel.within(READING_BUDGET);
        let outside = self.outside_library();
        let found = self
            .picker_files(item, Some(id), Reach::Read, &cancel, |entry, file, _, kind, path| {
                (entry, kind, path.to_owned(), file.stamp())
            })
            .map_err(|failure| match (failure.reason, failure.code) {
                (Some(ErrorReason::AttachmentOutsideLibrary), _) => "reason-attachment-outside-library",
                (_, ErrorCode::NotFound) => CHANGED,
                _ => UNAVAILABLE,
            })
            .and_then(|mut found| found.pop().ok_or(CHANGED));
        let (file, words) = match found {
            Ok((entry, kind, path, stamp)) => {
                let words = kind
                    .ok_or(UNAVAILABLE)
                    .and_then(|kind| self.clean_words(kind, &path, stamp, &cancel));
                (Some(entry), words)
            }
            // Opening has the wider reach: a file Ibis may not read can still be opened.
            Err(why) => {
                let entry = self
                    .picker_files(item, Some(id), Reach::Open, &cancel, |entry, _, _, _, _| entry)
                    .ok()
                    .and_then(|mut found| found.pop());
                (entry, Err(why))
            }
        };
        CleanReading {
            file,
            words,
            outside,
            ..CleanReading::changed(item, reference, id)
        }
    }

    fn clean_words(
        &self,
        kind: ReadableKind,
        path: &Path,
        stamp: PdfStamp,
        cancel: &Cancellation,
    ) -> Result<Parts, Unread> {
        let max = match kind {
            ReadableKind::Plain => MAX_OFFICE_BYTES.min(MAX_TEXT_BYTES as u64),
            _ => MAX_OFFICE_BYTES,
        };
        let stopped = cancel.clone();
        let bytes =
            LocalPdf::bytes_at(path, stamp, max, Arc::new(move || stopped.is_cancelled())).map_err(|refusal| {
                match refusal {
                    Refusal::TooLarge => TOO_LARGE,
                    Refusal::Missing => CHANGED,
                    _ => UNAVAILABLE,
                }
            })?;
        let words = self
            .words_of(kind, &bytes, &|| cancel.is_cancelled())
            .ok_or(UNAVAILABLE)?
            .map_err(|refusal| match refusal {
                Why::TooLarge => TOO_LARGE,
                _ => UNAVAILABLE,
            })?;
        drop(bytes);
        if words.len() > MAX_TEXT_BYTES {
            return Err(TOO_LARGE);
        }
        // The same cleaning as Read: no control or invisible direction marks.
        let words = PageWords::lines(words.chars());
        cancel.check().map_err(|_| UNAVAILABLE)?;
        let parts = Parts::of(kind, &words);
        if parts.parts.is_empty() {
            return Err(EMPTY);
        }
        Ok(parts)
    }
}

/// Paragraphs with one empty line between them, and where each part of at most
/// [`MAX_READ_BYTES`] lies. Paragraphs are placed as they are found, so a file
/// of empty lines costs nothing.
#[derive(Default)]
struct Parts {
    text: String,
    parts: Vec<Range<usize>>,
}

impl Parts {
    fn of(kind: ReadableKind, words: &str) -> Self {
        let mut parts = Self::default();
        if kind != ReadableKind::Plain {
            words.lines().for_each(|line| parts.add(line.trim()));
            return parts;
        }
        // Plain text can wrap its lines, so there only an empty line ends a paragraph.
        let (mut start, mut at) = (0, 0);
        for line in words.split_inclusive('\n') {
            let end = at + line.len();
            if line.trim().is_empty() {
                parts.add(words[start..at].trim_end());
                start = end;
            }
            at = end;
        }
        parts.add(words[start..].trim_end());
        parts
    }

    /// Keep a paragraph whole where a part can hold it. Only a longer one is
    /// divided, at a space where it has one.
    fn add(&mut self, mut block: &str) {
        const BETWEEN: &str = "\n\n";
        if block.is_empty() {
            return;
        }
        if let Some(part) = self.parts.last_mut()
            && part.len() + BETWEEN.len() + block.len() <= MAX_READ_BYTES
        {
            self.text.push_str(BETWEEN);
            self.text.push_str(block);
            part.end = self.text.len();
            return;
        }
        while block.len() > MAX_READ_BYTES {
            let end = floor(block, MAX_READ_BYTES);
            let end = block[..end]
                .rfind(char::is_whitespace)
                .filter(|&at| !block[..at].trim().is_empty())
                .unwrap_or(end);
            self.start(&block[..end]);
            block = block[end..].trim_start();
        }
        self.start(block);
    }

    fn start(&mut self, text: &str) {
        // A very deep indent can fill a whole part.
        if text.trim().is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        self.parts.push(start..self.text.len());
    }

    /// Counted from 1.
    fn part(&self, number: u32) -> Option<&str> {
        let index = usize::try_from(number).ok()?.checked_sub(1)?;
        self.text.get(self.parts.get(index)?.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(parts: &Parts) -> Vec<&str> {
        parts.parts.iter().map(|part| &parts.text[part.clone()]).collect()
    }

    #[test]
    fn parts_keep_every_word_within_the_limit_and_whole_paragraphs() {
        let long = "marée ".repeat(MAX_READ_BYTES / 3);
        let unbroken = "水".repeat(MAX_READ_BYTES);
        let short = "Invented lanterns.";
        let text = [short, long.trim_end(), unbroken.as_str(), short, short].join("\n\n");
        let parts = Parts::of(ReadableKind::Plain, &text);
        let shown = all(&parts);
        assert!(shown.len() > 4);
        assert_eq!(shown[0], short);
        assert!(
            shown
                .last()
                .unwrap()
                .ends_with("Invented lanterns.\n\nInvented lanterns.")
        );
        for part in &shown {
            assert!(!part.trim().is_empty() && part.len() <= MAX_READ_BYTES);
        }
        let words = |text: String| text.split_whitespace().collect::<String>();
        assert_eq!(words(shown.concat()), words(text));
        assert_eq!(parts.part(1), Some(short));
        assert!(parts.part(0).is_none() && parts.part(u32::MAX).is_none());
    }

    #[test]
    fn plain_text_keeps_wrapped_lines_together_and_other_kinds_end_a_paragraph_at_each_line() {
        let text = "\n  One line\nwrapped.\n \n\nTwo.\n";
        let parts = |kind| Parts::of(kind, text).text;
        assert_eq!(parts(ReadableKind::Plain), "  One line\nwrapped.\n\nTwo.");
        assert_eq!(parts(ReadableKind::Office), "One line\n\nwrapped.\n\nTwo.");
    }

    #[test]
    fn empty_lines_take_no_room() {
        let blank = "\n".repeat(4 * 1024 * 1024);
        let parts = Parts::of(ReadableKind::Plain, &format!("{blank}Terns.{blank}Gulls.{blank}"));
        assert_eq!(all(&parts), ["Terns.\n\nGulls."]);
        assert!(parts.text.capacity() < 1024 && parts.parts.capacity() < 64);
        for kind in [ReadableKind::Plain, ReadableKind::Office] {
            assert!(Parts::of(kind, &blank).parts.is_empty());
        }
        let indent = " ".repeat(MAX_READ_BYTES * 2);
        assert_eq!(
            all(&Parts::of(ReadableKind::Plain, &format!("{indent}Terns."))),
            ["Terns."]
        );
    }
}

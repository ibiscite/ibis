//! The words of a saved web page, e-book or document, for the person to read
//! in the picker. Only a person's own choice of a file reaches this. AI apps
//! read through `read_attachment`, under their own permission.
use super::*;
use ibis_core::contract::picker::{PickerReading, PickerReadingTurn};
use ibis_sources::document::{MAX_OFFICE_BYTES, Refusal as Why};
use std::time::{Duration, Instant};

/// Shorter than the picker waits for an answer, so a slow file still gives a reason.
const READING_BUDGET: Duration = Duration::from_secs(12);

/// Why there is nothing to read, as a catalogue message.
type Unread = &'static str;
const CHANGED: Unread = "picker-reading-changed";
const EMPTY: Unread = "picker-reading-empty";
const TOO_LARGE: Unread = "picker-reading-too-large";
const UNAVAILABLE: Unread = "picker-reading-unavailable";

impl Engine {
    /// The kind of a file whose words this engine can show, by its library's type.
    pub(super) fn readable_kind(&self, media_type: &str) -> Option<ReadableKind> {
        ReadableKind::of(media_type).filter(|kind| *kind == ReadableKind::Plain || self.documents.is_some())
    }

    /// One part of the words of the file `id` names among `item`'s attachments.
    /// A failure is said in the view, which can still offer the original.
    pub(crate) fn picker_reading(
        &self,
        item: &ItemRef,
        reference: &str,
        id: &str,
        part: Option<u32>,
        language: Language,
        cancel: &Cancellation,
    ) -> PickerReading {
        let say = |key: &str| crate::catalogue::say(language, key, &[]);
        // Opening has the wider reach: a file Ibis may not read can still be opened.
        let entry = self
            .picker_files(item, Some(id), Reach::Open, cancel, |entry, _, _, _| entry)
            .ok()
            .and_then(|mut found| found.pop());
        let words = match &entry {
            Some(_) => self.clean_words(item, id, cancel),
            None => Err(CHANGED),
        };
        let number = part.unwrap_or(1);
        let read = words.and_then(|(kind, words)| {
            let blocks = blocks(kind, &words);
            let parts = parts(&blocks);
            let index = usize::try_from(number).ok().and_then(|number| number.checked_sub(1));
            let text = index.and_then(|index| parts.get(index)).ok_or(CHANGED)?;
            Ok((text.join("\n\n"), u32::try_from(parts.len()).unwrap_or(u32::MAX)))
        });
        let (text, count, note) = match read {
            Ok((text, count)) => (text, count, "picker-reading-text-only"),
            Err(why) => (String::new(), 0, why),
        };
        let turn = |key, part: Option<u32>| {
            part.filter(|part| (1..=count).contains(part))
                .map(|part| PickerReadingTurn { label: say(key), part })
        };
        PickerReading {
            title: say("picker-reading-title"),
            reference: reference.to_owned(),
            item: item.clone(),
            attachment: id.to_owned(),
            note: say(note),
            text,
            position: (count > 1).then(|| {
                crate::catalogue::say(
                    language,
                    "picker-reading-position",
                    &[("part", &number.to_string()), ("count", &count.to_string())],
                )
            }),
            previous: turn("picker-reading-previous", number.checked_sub(1)),
            next: turn("picker-reading-next", number.checked_add(1)),
            open: entry
                .as_ref()
                .is_some_and(|entry| entry.can_open)
                .then(|| say("picker-reading-open")),
            file: entry.map(|entry| entry.label),
            turned: part.is_some(),
        }
    }

    /// Read from the handle whose identity `id` names, so another file put in
    /// its place is never shown. The setting for files outside the library applies.
    fn clean_words(&self, item: &ItemRef, id: &str, cancel: &Cancellation) -> Result<(ReadableKind, String), Unread> {
        let started = Instant::now();
        let stop = || cancel.is_cancelled() || started.elapsed() >= READING_BUDGET;
        let (file, kind) = self
            .picker_files(item, Some(id), Reach::Read, cancel, |_, file, _, kind| (file, kind))
            .map_err(|failure| match (failure.reason, failure.code) {
                (Some(ErrorReason::AttachmentOutsideLibrary), _) => "reason-attachment-outside-library",
                (_, ErrorCode::NotFound) => CHANGED,
                _ => UNAVAILABLE,
            })?
            .pop()
            .ok_or(CHANGED)?;
        let kind = kind.ok_or(UNAVAILABLE)?;
        let bytes = file
            .into_bytes(MAX_OFFICE_BYTES, &stop)
            .map_err(|refusal| match refusal {
                Refusal::TooLarge => TOO_LARGE,
                _ => UNAVAILABLE,
            })?;
        let words = self
            .words_of(kind, &bytes, &stop)
            .ok_or(UNAVAILABLE)?
            .map_err(|refusal| match refusal {
                Why::TooLarge => TOO_LARGE,
                _ => UNAVAILABLE,
            })?;
        // The same cleaning as Read: no control or invisible direction marks.
        let words = PageWords::lines(words.chars());
        if words.trim().is_empty() {
            return Err(EMPTY);
        }
        Ok((kind, words))
    }
}

/// Paragraphs. Plain text can wrap its lines, so there only an empty line ends one.
fn blocks(kind: ReadableKind, words: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    if kind != ReadableKind::Plain {
        blocks.extend(words.lines().map(str::trim).filter(|line| !line.is_empty()));
        return blocks;
    }
    let (mut start, mut at) = (0, 0);
    for line in words.split_inclusive('\n') {
        if line.trim().is_empty() {
            blocks.push(&words[start..at]);
            start = at + line.len();
        }
        at += line.len();
    }
    blocks.push(&words[start..]);
    blocks.iter_mut().for_each(|block| *block = block.trim_end());
    blocks.retain(|block| !block.is_empty());
    blocks
}

/// Whole paragraphs, as many as one Read holds. Only a longer paragraph is
/// divided, at a space where it has one.
fn parts<'a>(blocks: &[&'a str]) -> Vec<Vec<&'a str>> {
    let mut parts = Vec::new();
    let mut part = Vec::new();
    let mut size = 0;
    for &block in blocks {
        let mut rest = block;
        if size + rest.len() > MAX_READ_BYTES && !part.is_empty() {
            parts.push(std::mem::take(&mut part));
            size = 0;
        }
        while rest.len() > MAX_READ_BYTES {
            let end = floor(rest, MAX_READ_BYTES);
            let end = rest[..end]
                .rfind(char::is_whitespace)
                .filter(|&at| !rest[..at].trim().is_empty())
                .unwrap_or(end);
            parts.push(vec![&rest[..end]]);
            rest = rest[end..].trim_start();
        }
        // The empty line between paragraphs counts too.
        size += rest.len() + 2;
        part.push(rest);
    }
    if !part.is_empty() {
        parts.push(part);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_keep_every_word_within_the_limit_and_whole_paragraphs() {
        let long = "marée ".repeat(MAX_READ_BYTES / 3);
        let unbroken = "水".repeat(MAX_READ_BYTES);
        let short = "Invented lanterns.";
        let blocks = [short, long.trim_end(), unbroken.as_str(), short, short];
        let parts = parts(&blocks);
        assert!(parts.len() > 4);
        assert_eq!(parts[0], [short]);
        for part in &parts {
            assert!(!part.is_empty() && part.join("\n\n").len() <= MAX_READ_BYTES);
            assert!(part.iter().all(|block| !block.trim().is_empty()));
        }
        let words = |text: String| text.split_whitespace().collect::<String>();
        assert_eq!(words(parts.concat().concat()), words(blocks.concat()));
    }

    #[test]
    fn plain_text_keeps_wrapped_lines_together_and_other_kinds_end_a_paragraph_at_each_line() {
        let text = "\n  One line\nwrapped.\n \n\nTwo.\n";
        assert_eq!(blocks(ReadableKind::Plain, text), ["  One line\nwrapped.", "Two."]);
        assert_eq!(blocks(ReadableKind::Office, text), ["One line", "wrapped.", "Two."]);
        assert!(blocks(ReadableKind::Plain, " \n").is_empty());
    }
}

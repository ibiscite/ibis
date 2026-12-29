//! A `.bib` as a document of the logbook. A spot is a citation key.
use super::{Carrier, Document, Edit, Move, Now, Order, Seen, Step, Text};
use crate::write::{self, Locked, Target, WriteError, WriteProblem};
use ibis_core::contract::Fingerprint;
use ibis_os::atomic_file::AtomicFile;
use ibis_sources::bibtex_edit::{BibFile, EditProblem};
use std::ops::Range;
use std::path::Path;

pub(crate) struct Bib<'a>(pub &'a Path);

/// `text` as one spot holds it, with the space around it. The space goes with
/// it, and says nothing about whether it is the same.
fn kept(text: &str) -> Text {
    Text {
        print: Fingerprint::of_bytes(text.trim().as_bytes()),
        text: Some(text.into()),
    }
}

/// The step that puts `entries`, each with its key, at the end of `file`.
pub(crate) fn adding(path: &Path, file: &BibFile<'_>, entries: &[(String, String)]) -> Result<Step, WriteError> {
    let texts: Vec<_> = entries.iter().map(|(_, text)| text.as_str()).collect();
    let keys: Vec<_> = entries.iter().map(|(key, _)| key.as_str()).collect();
    let after = write::bib::appended(file, &texts.join("\n\n"), &keys)?;
    let added = BibFile::for_adding(&after).map_err(write::bib::problem)?;
    let added = &added.entries()[file.entries().len()..];
    let mut from = file.text().len();
    let edits = added.iter().enumerate().map(|(at, entry)| {
        let to = if at + 1 == added.len() {
            after.len()
        } else {
            entry.place().end
        };
        let own = &after[std::mem::replace(&mut from, to)..to];
        Edit {
            spot: entry.key.clone(),
            before: None,
            after: Some(kept(own)),
            needs: Vec::new(),
        }
    });
    Ok(Step {
        document: Document::Bib { path: path.into() },
        edits: edits.collect(),
        mark: Fingerprint::of_bytes(after.as_bytes()),
    })
}

/// What stands under `key`. None when the key is free, an error when someone
/// uses it in another way.
fn entry<'a>(file: &BibFile<'a>, key: &str) -> Result<Option<(&'a str, Range<usize>)>, EditProblem> {
    match file.entry(key) {
        Ok(entry) => Ok(Some((entry.text(), entry.place()))),
        Err(EditProblem::NotFound) if !file.key_taken(key) => Ok(None),
        Err(problem) => Err(problem),
    }
}

fn now(file: &BibFile<'_>, edit: &Edit) -> Now {
    let Ok(stands) = entry(file, &edit.spot) else {
        return Now::Changed;
    };
    let print = stands.map(|(text, _)| Fingerprint::of_bytes(text.as_bytes()));
    let is = |text: &Option<Text>| text.as_ref().map(|text| &text.print) == print.as_ref();
    if is(&edit.after) {
        Now::After
    } else if is(&edit.before) {
        Now::Before
    } else {
        Now::Changed
    }
}

/// `place` in `list` with the space that `own` brought around it.
fn with_space(list: &str, place: Range<usize>, own: &str) -> Range<usize> {
    let entry = own.trim();
    let lead = &own[..own.len() - own.trim_start().len()];
    let tail = &own[lead.len() + entry.len()..];
    let start = list[..place.start].strip_suffix(lead).map_or(place.start, str::len);
    let end = place.end + list[place.end..].strip_prefix(tail).map_or(0, |_| tail.len());
    start..end
}

fn moved(list: &str, moves: &[Move<'_>]) -> Result<String, WriteError> {
    let file = BibFile::for_adding(list).map_err(write::bib::problem)?;
    let mut places = Vec::new();
    let mut added = Vec::new();
    for Move { edit, back } in moves {
        let from = if *back { Now::After } else { Now::Before };
        if now(&file, edit) != from {
            return Err(WriteProblem::Changed.into());
        }
        let (old, new) = if *back {
            (&edit.after, &edit.before)
        } else {
            (&edit.before, &edit.after)
        };
        let text = |side: &Option<Text>| match side {
            None => Ok(None),
            Some(text) => text.text.clone().map(Some).ok_or(WriteProblem::Changed),
        };
        let (old, new) = (text(old)?, text(new)?);
        let stands = entry(&file, &edit.spot).ok().flatten();
        match (stands, new) {
            (None, Some(new)) => added.push(new.trim().to_owned()),
            (Some((_, place)), Some(new)) => places.push((place, new.trim().to_owned())),
            (Some((_, place)), None) => {
                let place = with_space(list, place, old.as_deref().unwrap_or_default());
                // Keep the text written after the entry off the line before it.
                let joins = place.start > 0
                    && !list[..place.start].ends_with('\n')
                    && list[place.end..].starts_with(|ch| ch != '\n' && ch != '\r');
                let line = match joins {
                    false => "",
                    true if list.contains("\r\n") => "\r\n",
                    true => "\n",
                };
                places.push((place, line.to_owned()));
            }
            (None, None) => {}
        }
    }
    places.sort_by_key(|(place, _)| place.start);
    let mut text = list.to_owned();
    for (place, new) in places.into_iter().rev() {
        text.replace_range(place, &new);
    }
    if added.is_empty() {
        return Ok(text);
    }
    let file = BibFile::for_adding(&text).map_err(write::bib::problem)?;
    Ok(file.append(&added.join("\n\n")))
}

impl Carrier for Bib<'_> {
    fn settle(&self, files: &Locked) -> Result<(), WriteError> {
        write::change::settle_beside(files, self.0)
    }

    fn look(&self, step: &Step) -> Result<Seen, WriteError> {
        let text = write::bib::read(self.0)?;
        let file = BibFile::for_adding(&text).map_err(write::bib::problem)?;
        Ok(Seen {
            now: step.edits.iter().map(|edit| now(&file, edit)).collect(),
            marked: Fingerprint::of_bytes(text.as_bytes()) == step.mark,
        })
    }

    fn used(&self, going: &[&str]) -> Result<Vec<String>, WriteError> {
        let text = write::bib::read(self.0)?;
        let file = BibFile::for_adding(&text).map_err(write::bib::problem)?;
        let used = going.iter().filter(|key| file.takes_from(key, going));
        Ok(used.map(|key| (*key).to_owned()).collect())
    }

    fn carry_out(&self, order: &Order<'_>, check: &dyn Fn() -> Result<(), WriteError>) -> Result<(), WriteError> {
        let before = write::bib::read(self.0)?;
        let after = moved(&before, order.moves(&Document::Bib { path: self.0.into() })?)?;
        if after.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
            return Err(WriteProblem::TooLarge.into());
        }
        let staged = AtomicFile::new(self.0, after.as_bytes())
            .and_then(AtomicFile::stored)
            .map_err(|_| WriteProblem::NotWritten)?;
        check()?;
        let print = Fingerprint::of_bytes(before.as_bytes());
        write::bib::check_same(&Target::real(self.0), &print, &Default::default())?;
        write::change::replace(self.0, staged, &print, &Fingerprint::of_bytes(after.as_bytes()))
    }
}

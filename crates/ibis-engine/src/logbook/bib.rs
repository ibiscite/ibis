//! A `.bib` as a document of the logbook. A spot is a citation key, an
//! `@string{name}`, or the whole file for a change that can't be told by those.
use super::{Carrier, Document, Edit, Move, Now, Order, Seen, Step, Text, Why, needed};
use crate::write::{self, Locked, Proposals, Target, WriteError, WriteProblem};
use ibis_core::contract::Fingerprint;
use ibis_sources::bibtex_edit::{BibFile, EditProblem, Name, Piece};
use std::ops::Range;
use std::path::Path;

pub(crate) struct Bib<'a>(pub &'a Path);

/// `text` as one spot holds it, with the space around it. The space goes with
/// it, and says nothing about whether it is the same.
fn kept(text: &str) -> Text {
    Text {
        bytes: None,
        print: Fingerprint::of_bytes(text.trim().as_bytes()),
        text: Some(text.into()),
    }
}

/// What `text` gives a name to.
fn names(text: &Option<Text>) -> Vec<Name> {
    let text = text.as_ref().and_then(|text| text.text.as_deref());
    let file = text.and_then(|text| BibFile::for_adding(text).ok());
    file.map(|file| file.names()).unwrap_or_default()
}

const WHOLE: &str = "";
const STRING: &str = "@string{";

/// Whether `edit` brings a whole entry, which a text can cite.
pub(super) fn adds_entry(edit: &Edit) -> bool {
    edit.before.is_none() && edit.spot != WHOLE && string(&edit.spot).is_none()
}

/// The step that puts `entries`, each with its key, at the end of `file`.
pub(crate) fn adding(path: &Path, file: &BibFile<'_>, entries: &[(String, String)]) -> Result<Step, WriteError> {
    let texts: Vec<_> = entries.iter().map(|(_, text)| text.as_str()).collect();
    let keys: Vec<_> = entries.iter().map(|(key, _)| key.as_str()).collect();
    let after = write::bib::appended(file, &texts.join("\n\n"), &keys)?;
    step(path, file.text(), &after)
}

/// The step that makes `after` of `before`. It has a spot for each entry and
/// `@string` that comes or changes. An entry that gets a key, or another one,
/// has the new key for its spot. Anything else is a change of the whole file,
/// which Undo takes back only while nobody changed the file.
pub(crate) fn step(path: &Path, before: &str, after: &str) -> Result<Step, WriteError> {
    let step = |edits| Step {
        document: Document::Bib { path: path.into() },
        edits,
        relies: Vec::new(),
        mark: Fingerprint::of_bytes(after.as_bytes()),
    };
    let told = step(edits(&List::read(before)?, &List::read(after)?).unwrap_or_default());
    if !told.edits.is_empty() && moved(before, &moves(&told)).is_ok_and(|text| text == after) {
        return Ok(told);
    }
    Ok(step(vec![Edit {
        spot: WHOLE.into(),
        before: Some(kept(before)),
        after: Some(kept(after)),
        at: None,
        needs: Vec::new(),
    }]))
}

fn moves(step: &Step) -> Vec<Move<'_>> {
    step.edits.iter().map(|edit| Move { edit, back: false }).collect()
}

/// What tells the two apart, spot by spot. None when pieces went or moved.
fn edits(before: &List<'_>, after: &List<'_>) -> Option<Vec<Edit>> {
    let (stood, added) = after.pieces.split_at_checked(before.pieces.len())?;
    let changed = before
        .pieces
        .iter()
        .zip(stood)
        .filter(|(old, new)| old.text != new.text);
    let changed = changed.map(|(old, new)| (new, Some(kept(old.text)), new.text));
    let tail = before
        .pieces
        .last()
        .map_or(before.text.len(), |last| before.text.len() - last.place.end);
    let mut from = stood.last().map_or(0, |last| last.place.end) + tail;
    let added = added.iter().enumerate().map(|(at, new)| {
        let to = if at + 1 == added.len() {
            after.text.len()
        } else {
            new.place.end
        };
        let own = after.text.get(std::mem::replace(&mut from, to)..to).unwrap_or(new.text);
        (new, None, own)
    });
    let edits = changed.chain(added).map(|(new, before, text)| {
        Some(Edit {
            spot: match &new.name {
                Name::Key(key) => key.clone(),
                Name::Macro(name) => format!("{STRING}{name}}}"),
                Name::None => return None,
            },
            before,
            after: Some(kept(text)),
            at: None,
            needs: Vec::new(),
        })
    });
    edits.collect()
}

fn string(spot: &str) -> Option<&str> {
    spot.strip_prefix(STRING)?.strip_suffix('}')
}

struct List<'a> {
    text: &'a str,
    file: BibFile<'a>,
    pieces: Vec<Piece<'a>>,
}

impl<'a> List<'a> {
    fn read(text: &'a str) -> Result<Self, WriteError> {
        let file = BibFile::for_adding(text).map_err(write::bib::problem)?;
        let pieces = file.pieces();
        Ok(Self { text, file, pieces })
    }

    /// What stands at `spot`, and where. None when it is free, an error when
    /// two have it or something else uses the name.
    fn at(&self, spot: &str) -> Result<Option<(&'a str, Range<usize>)>, EditProblem> {
        if spot == WHOLE {
            return Ok(Some((self.text, 0..self.text.len())));
        }
        if let Some(name) = string(spot) {
            let mut named = self
                .pieces
                .iter()
                .filter(|piece| matches!(&piece.name, Name::Macro(own) if own == name));
            let first = named.next().map(|piece| (piece.text, piece.place.clone()));
            return named.next().map_or(Ok(first), |_| Err(EditProblem::Repeated));
        }
        match self.file.entry(spot) {
            Ok(_) if self.file.key_shared(spot) => Err(EditProblem::Repeated),
            Ok(entry) => Ok(Some((entry.text(), entry.place()))),
            Err(EditProblem::NotFound) if !self.file.key_taken(spot) => Ok(None),
            Err(problem) => Err(problem),
        }
    }

    /// Where `text` stands under another name or none, if that is one place.
    fn unnamed(&self, text: &Text) -> Option<Range<usize>> {
        let same = |piece: &&Piece<'_>| Fingerprint::of_bytes(piece.text.as_bytes()) == text.print;
        let mut same = self.pieces.iter().filter(same);
        let first = same.next()?;
        same.next().is_none().then(|| first.place.clone())
    }

    fn now(&self, edit: &Edit) -> Now {
        let Ok(stands) = self.at(&edit.spot) else {
            return Now::Changed;
        };
        let print = stands.map(|(text, _)| Fingerprint::of_bytes(text.trim().as_bytes()));
        let is = |text: &Option<Text>| text.as_ref().map(|text| &text.print) == print.as_ref();
        let waits = || print.is_none() && edit.before.as_ref().is_some_and(|text| self.unnamed(text).is_some());
        if is(&edit.after) {
            Now::After
        } else if is(&edit.before) || waits() {
            Now::Before
        } else {
            Now::Changed
        }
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

pub(super) fn moved(list: &str, moves: &[Move<'_>]) -> Result<String, WriteError> {
    let read = List::read(list)?;
    let mut places = Vec::new();
    let mut added = String::new();
    for Move { edit, back } in moves {
        let from = if *back { Now::After } else { Now::Before };
        if read.now(edit) != from {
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
        let stands = read.at(&edit.spot).ok().flatten().map(|(_, place)| place);
        let stands = stands.or_else(|| read.unnamed(old.as_ref()?));
        let (old, new) = (text(old)?, text(new)?);
        match (stands, new) {
            (Some(place), Some(new)) if edit.spot == WHOLE => places.push((place, new)),
            (None, Some(new)) => {
                let space = &new[..new.len() - new.trim_start().len()];
                added.push_str(if space.contains('\n') { space } else { "\n\n" });
                added.push_str(new.trim());
            }
            (Some(place), Some(new)) => places.push((place, new.trim().to_owned())),
            (Some(place), None) => {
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
    // Two that stand side by side can claim the same space.
    let mut end = 0;
    for (place, _) in &mut places {
        place.start = place.start.max(end);
        end = place.end;
    }
    let mut text = list.to_owned();
    for (place, new) in places.into_iter().rev() {
        text.replace_range(place, &new);
    }
    if !added.is_empty() {
        text = BibFile::for_adding(&text)
            .map_err(write::bib::problem)?
            .append(added.trim());
    }
    // A key can be someone else's by now, or hide in what came back.
    let read = List::read(&text)?;
    let stands = |Move { edit, back }: &Move<'_>| match read.now(edit) {
        Now::Before => *back,
        Now::After => !*back,
        Now::Changed => false,
    };
    if !moves.iter().all(stands) {
        return Err(WriteProblem::Changed.into());
    }
    Ok(text)
}

impl Carrier for Bib<'_> {
    fn settle(&self, files: &Locked) -> Result<(), WriteError> {
        super::file::settle_beside(files, self.0)
    }

    fn look(&self, step: &Step) -> Result<Seen, WriteError> {
        let text = write::bib::read(self.0)?;
        let list = List::read(&text)?;
        Ok(Seen {
            now: step.edits.iter().map(|edit| list.now(edit)).collect(),
            marked: Fingerprint::of_bytes(text.as_bytes()) == step.mark,
        })
    }

    fn print(&self, spot: &str) -> Result<Option<Fingerprint>, WriteError> {
        let text = write::bib::read(self.0)?;
        if spot == WHOLE {
            return Ok(Some(Fingerprint::of_bytes(text.as_bytes())));
        }
        let list = List::read(&text)?;
        let stands = list.at(spot).map_err(write::bib::problem)?;
        Ok(stands.map(|(text, _)| Fingerprint::of_bytes(text.trim().as_bytes())))
    }

    fn needed(&self, files: &Proposals, going: &[&Edit]) -> Result<Vec<(usize, Why)>, WriteError> {
        let all = |why: Why| Ok((0..going.len()).map(|place| (place, why.clone())).collect());
        // A later change can count on the list as it is.
        if write::change::relied_on(files, "", &[self.0]) {
            return all(Why::CantTell(None));
        }
        let moves: Vec<_> = going.iter().map(|edit| Move { edit, back: true }).collect();
        let text = write::bib::read(self.0)?;
        // Without them a name can still stand somewhere, for someone else.
        let without = moved(&text, &moves).ok();
        let rest = BibFile::for_adding(without.as_deref().unwrap_or(&text)).map_err(write::bib::problem)?;
        let gone = going.iter().map(|edit| {
            let [before, mut names] = [&edit.before, &edit.after].map(names);
            names.retain(|name| !before.contains(name));
            names
        });
        let gone: Vec<_> = gone.collect();
        let keys = gone.iter().flatten().filter_map(|name| match name {
            Name::Key(key) => Some(key.clone()),
            _ => None,
        });
        let cited = needed::Cited::around(files, self.0, keys);
        let mut needed = Vec::new();
        for (place, names) in gone.iter().enumerate() {
            let why = needed::why(names, &rest, &cited).or(without.is_none().then_some(Why::CantTell(None)));
            needed.extend(why.map(|why| (place, why)));
        }
        Ok(needed)
    }

    fn mark(&self, moves: &[Move<'_>]) -> Result<Fingerprint, WriteError> {
        let text = moved(&write::bib::read(self.0)?, moves)?;
        Ok(Fingerprint::of_bytes(text.as_bytes()))
    }

    fn carry_out(&self, order: &Order<'_>, check: &dyn Fn() -> Result<(), WriteError>) -> Result<(), WriteError> {
        let before = write::bib::read(self.0)?;
        let moves = order.moves(&Document::Bib { path: self.0.into() })?;
        let after = moved(&before, moves)?;
        if after.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
            return Err(WriteProblem::TooLarge.into());
        }
        if ibis_os::atomic_file::has_other_name(self.0).map_err(|_| WriteProblem::Unreadable)? {
            return Err(WriteProblem::HardLink.into());
        }
        let print = Fingerprint::of_bytes(before.as_bytes());
        let next = Fingerprint::of_bytes(after.as_bytes());
        // Who needs what goes was asked of this very text.
        if moves.iter().any(|edit| edit.back) && next != *order.mark {
            return Err(WriteProblem::Changed.into());
        }
        let staged = super::file::staged(self.0, after.as_bytes(), &print, &next)?;
        check()?;
        write::bib::check_same(&Target::real(self.0), &print, &Default::default())?;
        super::file::replace(self.0, staged, &print, &next)
    }
}

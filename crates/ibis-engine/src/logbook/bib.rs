//! A `.bib` as a document of the logbook. A spot is a citation key, an
//! `@string{name}`, or the whole file for a change that can't be told by those.
use super::{Carrier, Document, Edit, Move, Now, Order, Review, Seen, Staged, Step, Text, Why, file, needed};
use crate::write::{self, Locked, Proposals, Target, WriteError, WriteProblem};
use ibis_core::contract::Fingerprint;
use ibis_sources::bibtex_edit::{BibFile, EditProblem, Entry, Name, Piece};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

pub(crate) struct Bib<'a>(pub &'a Path);

/// The file and the drafts on which it was safe to act.
#[derive(Clone)]
pub(super) struct Input {
    print: Fingerprint,
    pub(super) file: Fingerprint,
    drafts: Option<needed::Drafts>,
}

impl Input {
    pub(super) fn drafts_changed(&self, path: &Path, staged: Option<&std::path::PathBuf>) -> bool {
        self.drafts
            .as_ref()
            .is_some_and(|drafts| !drafts.unchanged(path, staged))
    }
    // Check the drafts on both sides of the exchange.
    fn unchanged(&self, path: &Path, file: &Path) -> bool {
        #[cfg(test)]
        if file != path {
            super::laws::at(path, "exchanged");
        }
        file::identity(file).as_ref() == Some(&self.file)
            && self.drafts.as_ref().is_none_or(|drafts| drafts.unchanged(path, None))
    }
}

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
    step(path, Some(file.text()), &after)
}

/// A missing file is a spot of its own. A sort also needs the whole text:
/// where an entry stands is never how Ibis finds it again.
pub(crate) fn step(path: &Path, before: Option<&str>, after: &str) -> Result<Step, WriteError> {
    let new = List::read(after)?;
    let mut shared_before = false;
    let whole = |text: &str| Text {
        bytes: None,
        print: print(text),
        text: Some(text.into()),
    };
    let mut step = Step {
        document: Document::Bib { path: path.into() },
        edits: vec![],
        relies: vec![],
        mark: print(after),
        created: None,
        staged: None,
    };
    if let Some(text) = before {
        let old = List::read(text)?;
        if swapped(&old.file, &new.file) {
            return Err(WriteProblem::Changed.into());
        }
        // Two identical keyless entries can only be told apart in the whole file.
        let mut unnamed = std::collections::HashSet::new();
        let twins = old
            .pieces
            .iter()
            .any(|piece| piece.name == Name::None && !unnamed.insert(piece.text));
        if !twins && let Some(edits) = edits(&old, &new).filter(|edits| !edits.is_empty()) {
            let moves: Vec<_> = edits.iter().map(|edit| Move { edit, back: false }).collect();
            // A key that several entries have leads to none of them, so the whole file is the edit.
            if moved(text, &moves).is_ok_and(|made| made == after) {
                step.edits = edits;
                return Ok(step);
            }
        }
        shared_before = new.shares_only_what(&old);
    }
    if !shared_before {
        new.unique()?;
    }
    step.edits.push(Edit {
        spot: WHOLE.into(),
        before: before.map(whole),
        after: Some(whole(after)),
        at: None,
        needs: Vec::new(),
    });
    Ok(step)
}

/// Whether somebody gave an added entry another key, so that it is there still.
pub(super) fn renamed(path: &Path, edit: &Edit) -> bool {
    let ours = edit.after.as_ref().and_then(|after| after.text.as_deref());
    let Some(ours) = ours.filter(|_| edit.before.is_none()) else {
        return false;
    };
    let Ok(text) = write::bib::read(path) else {
        return false;
    };
    BibFile::for_adding(ours).is_ok_and(|ours| List::read(&text).is_ok_and(|list| list.renamed(&ours)))
}

/// A surviving key must not take over another surviving key's work.
/// Compare only bodies that changed hands, wherever they stand in the file.
fn swapped(old: &BibFile<'_>, new: &BibFile<'_>) -> bool {
    let by_key: HashMap<_, _> = old.entries().iter().map(|e| (&e.key, e)).collect();
    let mut changed = new.entries().iter().filter_map(|entry| {
        let was = by_key.get(&entry.key)?;
        (was.text() != entry.text()).then_some((*was, entry))
    });
    let bodies: HashSet<_> = changed.clone().map(|(was, _)| was.rekeyed(was.text(), "")).collect();
    changed.any(|(_, entry)| bodies.contains(&entry.rekeyed(entry.text(), "")))
}

fn print(text: &str) -> Fingerprint {
    Fingerprint::of_bytes(text.as_bytes())
}

fn spot(piece: &Piece<'_>) -> String {
    match &piece.name {
        Name::Key(key) => key.clone(),
        Name::Macro(name) => format!("{STRING}{name}}}"),
        Name::None => format!("@{{{}}}", print(piece.text).as_str()),
    }
}

fn string(spot: &str) -> Option<&str> {
    spot.strip_prefix(STRING)?.strip_suffix('}')
}

/// Match surviving names in order. A name present on both sides but out of
/// order means a sort. Between matches an entry can change its name.
fn edits(old: &List<'_>, new: &List<'_>) -> Option<Vec<Edit>> {
    let names = |list: &List<'_>| list.pieces.iter().map(spot).collect::<HashSet<_>>();
    let (before, after) = (names(old), names(new));
    let mut edits = Vec::new();
    let (mut i, mut j) = (0, 0);
    let (mut left, mut right) = (0, 0);
    while let Some(a) = old.pieces.get(i) {
        let b = new.pieces.get(j);
        if b.is_none_or(|b| b.name != a.name) {
            if after.contains(&spot(a)) {
                return None;
            }
            if b.is_none_or(|b| before.contains(&spot(b))) {
                let from = i;
                while old.pieces.get(i).is_some_and(|a| !after.contains(&spot(a))) {
                    i += 1;
                }
                let end = old.pieces.get(i).map_or(old.text.len(), |p| p.place.start);
                let gap = &new.text[right..b.map_or(new.text.len(), |p| p.place.start)];
                let previous = j.checked_sub(1).map(|at| new.pieces[at].text);
                removed(&mut edits, old, from..i, left..end, gap, previous)?;
                left = end;
                right += gap.len();
                continue;
            }
        }
        let b = b?;
        if old.text[left..a.place.start] != new.text[right..b.place.start] {
            return None;
        }
        if a.text != b.text {
            edits.push(Edit {
                spot: spot(b),
                before: Some(kept(a.text)),
                after: Some(kept(b.text)),
                at: None,
                needs: vec![],
            });
        }
        left = a.place.end;
        right = b.place.end;
        i += 1;
        j += 1;
    }
    let tail = &old.text[left..];
    if !new.text[right..].starts_with(tail) {
        return None;
    }
    right += tail.len();
    for (at, piece) in new.pieces.iter().enumerate().skip(j) {
        let end = if at + 1 == new.pieces.len() {
            new.text.len()
        } else {
            piece.place.end
        };
        let own = new.text.get(right..end)?;
        if own.trim() != piece.text {
            return None;
        }
        edits.push(Edit {
            spot: spot(piece),
            before: None,
            after: Some(kept(own)),
            at: None,
            needs: vec![],
        });
        right = end;
    }
    Some(edits)
}

/// Work back from the next survivor. What remains between them, including
/// comments and preambles, is never part of a removal. Each piece takes only
/// the whitespace that went with it.
fn removed(
    edits: &mut Vec<Edit>,
    old: &List<'_>,
    run: Range<usize>,
    span: Range<usize>,
    mut gap: &str,
    previous: Option<&str>,
) -> Option<()> {
    let first = edits.len();
    let mut end = span.end;
    for i in run.clone().rev() {
        let piece = &old.pieces[i];
        let tail = &old.text[piece.place.end..end];
        let common = tail
            .bytes()
            .rev()
            .zip(gap.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count();
        gap = gap.get(..gap.len() - common)?;
        let start = if i == run.start {
            old.text[span.start..piece.place.start].strip_prefix(gap)?;
            span.start + gap.len()
        } else {
            let lead = &old.text[old.pieces[i - 1].place.end..piece.place.start];
            old.pieces[i - 1].place.end + lead.trim_end().len()
        };
        let own = &old.text[start..end - common];
        if own.trim() != piece.text {
            return None;
        }
        let at = if gap.is_empty() { previous } else { Some(gap) };
        edits.push(Edit {
            spot: spot(piece),
            before: Some(kept(own)),
            after: None,
            at: at.map(str::to_owned),
            needs: vec![],
        });
        end = start;
    }
    edits[first..].reverse();
    Some(())
}

struct List<'a> {
    text: &'a str,
    file: BibFile<'a>,
    pieces: Vec<Piece<'a>>,
    aliases: Option<Vec<(String, String)>>,
}

impl<'a> List<'a> {
    fn read(text: &'a str) -> Result<Self, WriteError> {
        let file = BibFile::for_adding(text).map_err(write::bib::problem)?;
        let pieces = file.pieces();
        let aliases = file.aliases();
        Ok(Self {
            text,
            file,
            pieces,
            aliases,
        })
    }

    fn unique(&self) -> Result<(), WriteError> {
        let mut keys = HashMap::new();
        let aliases = self.aliases.as_ref().ok_or(WriteProblem::Changed)?;
        for entry in self.file.entries() {
            if keys.insert(entry.key.to_lowercase(), &entry.key).is_some() || self.file.key_shared(&entry.key) {
                return Err(WriteProblem::Repeated.into());
            }
        }
        for (alias, owner) in aliases {
            if keys
                .insert(alias.to_lowercase(), owner)
                .is_some_and(|other| other != owner)
            {
                return Err(WriteProblem::Repeated.into());
            }
        }
        Ok(())
    }

    /// Whether every name that several entries claim here was claimed by the same ones in `old`,
    /// and entries under one key still stand in their order: the first is the one that is cited.
    fn shares_only_what(&self, old: &Self) -> bool {
        let (Some(now), Some(was)) = (self.claimed(), old.claimed()) else {
            return false;
        };
        let texts = |list: &Self| {
            let mut texts: HashMap<String, Vec<String>> = HashMap::new();
            for entry in list.file.entries() {
                texts
                    .entry(entry.key.clone())
                    .or_default()
                    .push(entry.text().to_owned());
            }
            texts
        };
        let was_texts = texts(old);
        now.iter().all(|(name, owners)| was.get(name) == Some(owners))
            && texts(self).iter().all(|(key, now)| {
                (!self.file.key_shared(key) || old.file.key_shared(key))
                    && (now.len() < 2
                        || was_texts.get(key).is_some_and(|was| {
                            now.len() == was.len()
                                && now.iter().zip(was).all(|(now, own)| now == own || !was.contains(now))
                        }))
            })
    }

    /// The names that more than one entry goes by, each with its owners.
    fn claimed(&self) -> Option<HashMap<String, Vec<String>>> {
        let mut names: HashMap<String, Vec<String>> = HashMap::new();
        for entry in self.file.entries() {
            names
                .entry(entry.key.to_lowercase())
                .or_default()
                .push(entry.key.clone());
        }
        for (alias, owner) in self.aliases.as_ref()? {
            names.entry(alias.to_lowercase()).or_default().push(owner.clone());
        }
        names.retain(|_, owners| owners.len() > 1);
        names.values_mut().for_each(|owners| owners.sort());
        Some(names)
    }

    fn alias_of_another(&self, key: &str, owner: Option<&str>) -> bool {
        self.aliases
            .iter()
            .flatten()
            .any(|(name, by)| name.to_lowercase() == key.to_lowercase() && Some(by.as_str()) != owner)
    }

    fn another_owner(&self, name: &str, owner: Option<&str>) -> bool {
        let lower = name.to_lowercase();
        self.alias_of_another(name, owner)
            || self
                .file
                .entries()
                .iter()
                .any(|e| Some(e.key.as_str()) != owner && e.key.to_lowercase() == lower)
    }

    fn at(&self, spot: &str) -> Result<Option<(&'a str, Range<usize>)>, EditProblem> {
        if spot == WHOLE {
            return Ok(Some((self.text, 0..self.text.len())));
        }
        if string(spot).is_some() || spot.starts_with("@{") {
            let mut named = self.pieces.iter().filter(|piece| self::spot(piece) == spot);
            let first = named.next().map(|piece| (piece.text, piece.place.clone()));
            return named.next().map_or(Ok(first), |_| Err(EditProblem::Repeated));
        }
        match self.file.entry(spot) {
            Ok(_) if self.file.key_shared(spot) || self.alias_of_another(spot, Some(spot)) => {
                Err(EditProblem::Repeated)
            }
            Ok(entry) => Ok(Some((entry.text(), entry.place()))),
            Err(EditProblem::NotFound) if !self.file.key_taken(spot) && !self.alias_of_another(spot, None) => Ok(None),
            Err(problem) => Err(problem),
        }
    }

    /// Find this side by its own name and exact words. The other side must
    /// be free, including the aliases that would come back with it.
    fn locate(&self, edit: &Edit, back: bool) -> Option<Range<usize>> {
        let (from, to) = sides(edit, back);
        if edit.spot == WHOLE {
            return (print(self.text) == from.as_ref()?.print).then_some(0..self.text.len());
        }
        let name = |side: &Text| {
            // Without the words, their print finds them, by any name.
            if side.text.is_none() {
                let mut same = self.pieces.iter().filter(|piece| print(piece.text) == side.print);
                return Some(same.next().map_or_else(|| edit.spot.clone(), spot));
            }
            let file = BibFile::for_adding(side.text.as_deref()?).ok()?;
            Some(spot(file.pieces().first()?))
        };
        let mut place = 0..0;
        let mut own = None;
        if let Some(from) = from {
            let key = name(from)?;
            let (text, here) = self.at(&key).ok()??;
            if print(text) != from.print
                || self
                    .aliases
                    .iter()
                    .flatten()
                    .any(|(alias, owner)| owner == &key && self.another_owner(alias, Some(owner)))
            {
                return None;
            }
            place = here;
            own = Some(key);
        }
        if let Some(to) = to {
            let key = name(to)?;
            let same = own.as_ref().is_some_and(|old| old.to_lowercase() == key.to_lowercase());
            let alias = self
                .aliases
                .iter()
                .flatten()
                .any(|(name, owner)| name == &key && Some(owner) == own.as_ref());
            if !same && !alias && self.at(&key).ok()?.is_some() {
                return None;
            }
        }
        for name in names(to) {
            if let Name::Key(alias) = name
                && self.another_owner(&alias, own.as_deref())
            {
                return None;
            }
        }
        Some(place)
    }

    /// Whether an entry of `ours` stands here under another key.
    fn renamed(&self, ours: &BibFile<'_>) -> bool {
        let body = |entry: &Entry<'_>| entry.rekeyed(entry.text(), "");
        let bodies: HashSet<_> = ours.entries().iter().map(body).collect();
        self.file.entries().iter().any(|entry| bodies.contains(&body(entry)))
    }

    fn now(&self, edit: &Edit) -> Now {
        if self.locate(edit, true).is_some() {
            Now::After
        } else if self.locate(edit, false).is_some() {
            Now::Before
        } else if edit.spot != WHOLE && edit.after.is_some() && matches!(self.at(&edit.spot), Ok(None)) {
            Now::Gone
        } else {
            Now::Changed
        }
    }

    /// A removed child cannot safely come back if the name it relied on
    /// belongs to someone else now. A child can itself be a parent.
    fn spots(&self, edits: &[Edit]) -> Vec<Now> {
        let mut now: Vec<_> = edits.iter().map(|edit| self.now(edit)).collect();
        let mut changed: Vec<_> = edits
            .iter()
            .zip(&now)
            .filter(|(_, state)| matches!(state, Now::Changed | Now::Gone))
            .map(|(edit, _)| edit)
            .collect();
        while let Some(parent) = changed.pop() {
            let mut lost = names(&parent.before);
            if parent.after.is_none() && lost.is_empty() {
                let name =
                    string(&parent.spot).map_or_else(|| Name::Key(parent.spot.clone()), |s| Name::Macro(s.into()));
                lost.push(name);
            }
            if lost.is_empty() {
                continue;
            }
            for (edit, state) in edits.iter().zip(&mut now) {
                if *state != Now::After || edit.before.is_none() {
                    continue;
                }
                let restored = words(&edit.before).ok().and_then(|text| BibFile::for_adding(text).ok());
                if restored.is_none_or(|file| lost.iter().any(|name| file.needs(name).is_some())) {
                    *state = Now::Changed;
                    changed.push(edit);
                }
            }
        }
        now
    }

    fn anchor(&self, at: Option<&str>) -> Option<usize> {
        let Some(at) = at else { return Some(0) };
        let mut end = 0;
        let mut found = None;
        for piece in &self.pieces {
            let gap = &self.text[end..piece.place.start];
            let here = if piece.text == at {
                Some(piece.place.end)
            } else if gap.starts_with(at) {
                Some(end + at.len())
            } else {
                None
            };
            if here.is_some() && found.is_some() {
                return None;
            }
            found = found.or(here);
            end = piece.place.end;
        }
        found.or_else(|| self.text[end..].starts_with(at).then_some(end + at.len()))
    }
}

fn sides(edit: &Edit, back: bool) -> (&Option<Text>, &Option<Text>) {
    if back {
        (&edit.after, &edit.before)
    } else {
        (&edit.before, &edit.after)
    }
}

fn words(side: &Option<Text>) -> Result<&str, WriteError> {
    side.as_ref()
        .and_then(|text| text.text.as_deref())
        .ok_or_else(|| WriteProblem::Changed.into())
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
    let text = apply(list, moves)?;
    let read = List::read(&text)?;
    if moves.iter().any(|m| read.locate(m.edit, !m.back).is_none()) {
        return Err(WriteProblem::Changed.into());
    }
    Ok(text)
}

fn apply(list: &str, moves: &[Move<'_>]) -> Result<String, WriteError> {
    let read = List::read(list)?;
    let mut places = Vec::new();
    let mut added = String::new();
    for &Move { edit, back } in moves {
        let place = read.locate(edit, back).ok_or(WriteProblem::Changed)?;
        let (from, to) = sides(edit, back);
        if from.is_none() {
            let new = words(to)?;
            if !back
                && names(to)
                    .iter()
                    .any(|name| matches!(name, Name::Key(key) if !read.file.key_unused(key)))
            {
                return Err(WriteProblem::Changed.into());
            }
            if back && let Some(at) = read.anchor(edit.at.as_deref()) {
                places.push((at..at, new));
            } else {
                added.push_str(new);
            }
        } else if to.is_some() {
            places.push((place, words(to)?));
        } else {
            let place = with_space(list, place, words(from)?);
            // Keep text written after an addition off the previous line.
            let joins = back
                && place.start > 0
                && !list[..place.start].ends_with('\n')
                && list[place.end..].starts_with(|ch| ch != '\n' && ch != '\r');
            let line = match joins {
                false => "",
                true if list.contains("\r\n") => "\r\n",
                true => "\n",
            };
            places.push((place, line));
        }
    }
    places.sort_by_key(|(place, _)| (place.start, place.end));
    let mut text = String::new();
    let mut end = 0;
    for (place, new) in places {
        if place.start < end && (!new.is_empty() || place.end < end) {
            return Err(WriteProblem::Changed.into());
        }
        text.push_str(&list[end..place.start.max(end)]);
        text.push_str(new);
        end = place.end;
    }
    text.push_str(&list[end..]);
    if !added.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') && !added.starts_with(['\r', '\n']) {
            text.push_str(if list.contains("\r\n") { "\r\n" } else { "\n" });
        }
        text.push_str(&added);
    }
    Ok(text)
}

fn creating(edits: &[Edit]) -> Option<&Edit> {
    match edits {
        [edit] if edit.spot == WHOLE && edit.before.is_none() => Some(edit),
        _ => None,
    }
}

fn missing(path: &Path) -> bool {
    matches!(path.symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        && path.parent().is_some_and(Path::is_dir)
}

impl Carrier for Bib<'_> {
    fn settle(&self, files: &Locked) -> Result<(), WriteError> {
        file::settle_beside(files, self.0)
    }

    fn look(&self, step: &Step) -> Result<Seen, WriteError> {
        if let Some(edit) = creating(&step.edits) {
            let (now, mark) = if missing(self.0) {
                (Now::Before, file::absent())
            } else {
                let text = write::bib::read(self.0)?;
                let mark = print(&text);
                let own = step.created.is_some() && file::identity(self.0) == step.created;
                if own && edit.after.as_ref().is_some_and(|after| after.print == mark) {
                    return Ok(Seen {
                        now: vec![Now::After],
                        marked: mark == step.mark,
                    });
                }
                // Someone else's file, or words. Whether any of Ibis's entries is there still is the question.
                let list = List::read(&text)?;
                let ours = edit.after.as_ref().and_then(|after| after.text.as_deref());
                let ours = ours.and_then(|text| BibFile::for_adding(text).ok());
                let gone = ours.is_some_and(|ours| {
                    let pieces = ours.pieces();
                    !pieces.is_empty()
                        && pieces.iter().all(|piece| matches!(list.at(&spot(piece)), Ok(None)))
                        && !list.renamed(&ours)
                });
                return Ok(Seen {
                    now: vec![if gone { Now::Gone } else { Now::Changed }],
                    marked: own && mark == step.mark,
                });
            };
            return Ok(Seen {
                now: vec![now],
                marked: mark == step.mark,
            });
        }
        let text = write::bib::read(self.0)?;
        let list = List::read(&text)?;
        Ok(Seen {
            now: list.spots(&step.edits),
            marked: print(&text) == step.mark,
        })
    }

    fn print(&self, spot: &str) -> Result<Option<Fingerprint>, WriteError> {
        if spot == WHOLE && missing(self.0) {
            return Ok(None);
        }
        let text = write::bib::read(self.0)?;
        if spot == WHOLE {
            return Ok(Some(print(&text)));
        }
        let list = List::read(&text)?;
        let stands = list.at(spot).map_err(write::bib::problem)?;
        Ok(stands.map(|(text, _)| print(text)))
    }

    fn review(&self, files: &Proposals, moves: &[Move<'_>], skip: &[&Path]) -> Result<Review, WriteError> {
        if let [m] = moves
            && !m.back
            && m.edit.spot == WHOLE
            && m.edit.before.is_none()
        {
            if !missing(self.0) {
                return Err(WriteProblem::Changed.into());
            }
            return Ok(Review {
                input: None,
                mark: print(words(&m.edit.after)?),
                needed: vec![],
            });
        }
        let text = write::bib::read(self.0)?;

        let removing = matches!(moves, [m] if m.back && m.edit.spot == WHOLE && m.edit.before.is_none());
        let without = if removing { String::new() } else { apply(&text, moves)? };
        let mark = if removing { file::absent() } else { print(&without) };
        if moves.iter().all(|m| !m.back && m.edit.before.is_none()) {
            return Ok(Review {
                input: None,
                mark,
                needed: vec![],
            });
        }
        let file = file::identity(self.0).ok_or(WriteProblem::Unreadable)?;
        let rest = BibFile::for_adding(&without).map_err(write::bib::problem)?;
        let aliases = BibFile::for_adding(&text).map_err(write::bib::problem)?.aliases();
        let remaining = rest.aliases();
        let resolved = |side: &Option<Text>, aliases: &Option<Vec<(String, String)>>| {
            let mut names = names(side);
            let extra: Vec<_> = aliases
                .iter()
                .flatten()
                .filter(|(_, owner)| names.contains(&Name::Key(owner.clone())))
                .map(|(name, _)| Name::Key(name.clone()))
                .collect();
            names.extend(extra);
            names
        };
        // Nobody can say who needs an entry whose words are missing.
        for m in moves {
            if sides(m.edit, m.back).0.is_some() {
                words(sides(m.edit, m.back).0)?;
            }
        }
        let gone: Vec<_> = moves
            .iter()
            .map(|m| {
                let (from, to) = sides(m.edit, m.back);
                let mut gone = resolved(from, &aliases);
                let kept = resolved(to, &remaining);
                gone.retain(|name| !kept.contains(name));
                gone
            })
            .collect();
        let keys = gone.iter().flatten().filter_map(|name| match name {
            Name::Key(key) => Some(key.clone()),
            _ => None,
        });
        let cited = needed::Cited::around(files, self.0, keys, skip);
        let relied = aliases.is_none() || remaining.is_none();
        let mut needed = Vec::new();
        for (place, names) in gone.iter().enumerate() {
            let why = needed::why(names, &rest, &cited).or(relied.then_some(Why::CantTell(None)));
            needed.extend(why.map(|why| (place, why)));
        }
        Ok(Review {
            input: Some(Input {
                print: print(&text),
                file,
                drafts: cited.drafts,
            }),
            mark,
            needed,
        })
    }

    fn carry_out(
        &self,
        order: &Order<'_>,
        check: &dyn Fn(Option<Staged>) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        let moves = order.moves(&Document::Bib { path: self.0.into() })?;
        if let [m] = moves
            && m.edit.spot == WHOLE
            && m.edit.before.is_none()
        {
            if m.back {
                let after = &m.edit.after.as_ref().ok_or(WriteProblem::Changed)?.print;
                let input = order.input.as_ref().ok_or(WriteProblem::Changed)?;
                if input.print != *after || *order.mark != file::absent() {
                    return Err(WriteProblem::Changed.into());
                }
                check(None)?;
                if !input.unchanged(self.0, self.0) {
                    return Err(WriteProblem::Changed.into());
                }
                return file::remove(self.0, after, order.created, |file| input.unchanged(self.0, file));
            }
            let text = words(&m.edit.after)?;
            if text.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
                return Err(WriteProblem::TooLarge.into());
            }
            if !missing(self.0) {
                return Err(WriteProblem::Changed.into());
            }
            return file::create(order, self.0, text, check);
        }
        let before = write::bib::read(self.0)?;
        let input = print(&before);
        if moves.iter().any(|m| m.back || m.edit.before.is_some())
            && order.input.as_ref().map(|seen| &seen.print) != Some(&input)
        {
            return Err(WriteProblem::Changed.into());
        }
        let after = moved(&before, moves)?;
        if after.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
            return Err(WriteProblem::TooLarge.into());
        }
        if ibis_os::atomic_file::has_other_name(self.0).map_err(|_| WriteProblem::Unreadable)? {
            return Err(WriteProblem::HardLink.into());
        }
        let next = print(&after);
        let back = moves.iter().any(|m| m.back);
        if back && next != *order.mark {
            return Err(WriteProblem::Changed.into());
        }
        let staged = order.stage(self.0, after.as_bytes(), &input, &next)?;
        let _ = order.temporary.set(staged.staged_path().to_owned());
        let old = file::identity(self.0).ok_or(WriteProblem::Changed)?;
        check(Some(Staged {
            file: file::identity(staged.staged_path()).ok_or(WriteProblem::NotWritten)?,
            replaces: Some(old.clone()),
        }))?;
        write::bib::check_same(&Target::real(self.0), &input, &Default::default())?;
        file::replace_if(self.0, staged, &input, &next, |file| {
            order.input.as_ref().map_or_else(
                || file::identity(file).as_ref() == Some(&old),
                |seen| seen.unchanged(self.0, file),
            )
        })
    }
}

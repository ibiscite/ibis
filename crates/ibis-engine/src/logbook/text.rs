//! Moving a whole paragraph and recreating it verbatim look the same.
use super::{Carrier, Document, Edit, Move, Now, Order, Seen, Step, Text};
use crate::write::WriteProblem::Changed;
use crate::write::{self, Locked, Target, WriteError, WriteProblem};
use ibis_core::contract::{Fingerprint, MAX_TEXT_BYTES, ScanProblem, TextKind};
use ibis_core::syntax::manuscript::{self, Places};
use ibis_sources::document::without_bom;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::Path;

pub(crate) struct Paper<'a>(pub &'a Path);

/// The keys in reading order that change, or the mark that gets a citation.
pub(crate) enum Change<'a> {
    Keys(&'a [(usize, &'a str)]),
    Mark(Range<usize>, &'a [String]),
}

/// How a spot is told from an earlier one with its name: a mark only Ibis reads.
const MARK: usize = 6;

/// A spot as a person reads it, without that mark.
pub(crate) fn spot_name<'a>(document: &Document, spot: &'a str) -> &'a str {
    let marked = |rest: &&str| rest.len() == MARK && rest.bytes().all(|byte| byte.is_ascii_hexdigit());
    match (document, spot.rsplit_once(" (")) {
        (Document::Text { .. }, Some((name, rest))) if rest.strip_suffix(')').is_some_and(|rest| marked(&rest)) => name,
        _ => spot,
    }
}

fn print(text: &str) -> Fingerprint {
    Fingerprint::of_bytes(text.as_bytes())
}

#[derive(PartialEq, Eq, Serialize)]
enum Item {
    Key(String, usize),
    Mark(String),
    Problem(ScanProblem),
}

struct Read {
    items: Vec<(usize, Item)>,
    all: bool,
}

impl Read {
    fn of(path: &Path, text: &str) -> Result<Self, WriteError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(WriteProblem::TooLarge.into());
        }
        let kind = TextKind::of(path).ok_or(WriteProblem::Invalid)?;
        let body = without_bom(text);
        let read = manuscript::scan(kind, body, &|| false);
        if !read.complete() {
            return Err(Changed.into());
        }
        let mut places = Places::new(body);
        let bom = text.len() - body.len();
        let mut at = |place| places.offset(place).map(|i| i + bom).ok_or(Changed);
        let mut items = Vec::new();
        for citation in read.citations {
            let start = at(citation.place)?;
            let end = at(citation.end.ok_or(Changed)?)?;
            for cite in citation.cites {
                items.push((start, Item::Key(cite.key, end - start)));
            }
        }
        for mark in read.marks {
            items.push((at(mark.place)?, Item::Mark(mark.words)));
        }
        for problem in read.problems {
            items.push((at(problem.place)?, Item::Problem(problem.kind)));
        }
        items.sort_by_key(|(at, _)| *at);
        Ok(Self {
            items,
            all: read.cites_everything,
        })
    }

    fn part(&self, range: Range<usize>) -> impl Iterator<Item = (usize, &Item)> {
        let from = self.items.partition_point(|(at, _)| *at < range.start);
        let to = self.items.partition_point(|(at, _)| *at < range.end);
        self.items[from..to]
            .iter()
            .map(move |(at, item)| (at - range.start, item))
    }

    fn keys(&self) -> impl Iterator<Item = (Range<usize>, &str)> {
        self.items.iter().filter_map(|(at, item)| match item {
            Item::Key(key, len) => Some((*at..at + len, key.as_str())),
            _ => None,
        })
    }

    /// What must still be read here, even if the words now stand in code.
    fn stamp(&self, range: Range<usize>) -> Result<Fingerprint, WriteError> {
        let items: Vec<_> = self.part(range).collect();
        Ok(Fingerprint::of_bytes(&serde_json::to_vec(&items).map_err(|_| Changed)?))
    }
}

struct Piece {
    context: bool,
    old: Range<usize>,
    new: Range<usize>,
    name: String,
}

fn pieces(
    old: &Read,
    new: &Read,
    change: Change<'_>,
    before_len: usize,
    after_len: usize,
) -> Result<Vec<Piece>, WriteError> {
    let mut pieces = Vec::new();
    match change {
        Change::Keys(keys) => {
            let mut next = keys.iter().peekable();
            let mut written = new.keys();
            for (i, (before, key)) in old.keys().enumerate() {
                let (after, now) = written.next().ok_or(Changed)?;
                if let Some(&(_, to)) = next.next_if(|(index, _)| *index == i) {
                    if now != to || key == to {
                        return Err(Changed.into());
                    }
                    pieces.push(Piece {
                        context: false,
                        old: before,
                        new: after,
                        name: to.into(),
                    });
                } else if key != now {
                    return Err(Changed.into());
                }
            }
            if next.next().is_some() || written.next().is_some() {
                return Err(Changed.into());
            }
        }
        Change::Mark(before, keys) => {
            let tail = before_len.checked_sub(before.end).ok_or(Changed)?;
            let after = before.start..after_len.checked_sub(tail).ok_or(Changed)?;
            if before.is_empty() || after.is_empty() {
                return Err(Changed.into());
            }
            let mut marks = old.part(before.clone());
            let cited = new.part(after.clone()).map(|(_, item)| match item {
                Item::Key(key, _) => Some(key),
                _ => None,
            });
            if !matches!(marks.next(), Some((0, Item::Mark(_))))
                || marks.next().is_some()
                || keys.is_empty()
                || !cited.eq(keys.iter().map(Some))
            {
                return Err(Changed.into());
            }
            pieces.push(Piece {
                context: false,
                old: before,
                new: after,
                name: keys.join(", "),
            });
        }
    }
    if pieces.is_empty() {
        return Err(Changed.into());
    }
    Ok(pieces)
}

/// The two places count only under their own whole file print. The other
/// prints say what the reader must find in the piece in either direction.
#[derive(Serialize, Deserialize)]
struct At {
    context: bool,
    left: Side,
    right: Side,
    original: Fingerprint,
    written: Fingerprint,
    before: usize,
    after: usize,
    was: Fingerprint,
    became: Fingerprint,
    /// The paragraph above and the one below, before and after the change.
    beside: [[Fingerprint; 2]; 2],
}

/// How many keys, and which in what order.
type Cited = (usize, Fingerprint);

#[derive(Serialize, Deserialize)]
struct Side {
    bytes: usize,
    print: Fingerprint,
    edge: bool,
    /// How many words stand between the edge of the paragraph and the citation.
    words: usize,
    /// The keys on this side of the paragraph, before and after the change.
    /// Other ones there can mean that a neighbour took the place of the changed one.
    cites: [Cited; 2],
    /// Up to and with the next edit of the same paragraph, as it was before
    /// and after the change.
    next: Option<[(usize, Fingerprint); 2]>,
}

/// The paragraphs above and below the one with `at`. Empty where the text begins or ends.
fn neighbours(text: &str, at: Range<usize>) -> [Fingerprint; 2] {
    let blank = ["\n\n", "\n\r\n"];
    let head = |text: &str| blank.iter().filter_map(|blank| text.rfind(blank)).max();
    let tail = |text: &str| blank.iter().filter_map(|blank| text.find(blank)).min();
    let above = without_bom(&text[..at.start]);
    let above = head(above).map_or("", |i| above[..i].trim_end());
    let above = head(above).map_or(above, |i| above[i..].trim_start());
    let below = &text[at.end..];
    let below = tail(below).map_or("", |i| below[i..].trim());
    let below = tail(below).map_or(below, |i| below[..i].trim_end());
    [print(above), print(below)]
}

/// The keys in the paragraph with `at`, on its left and on its right.
fn cited(text: &str, read: &Read, at: Range<usize>) -> [Cited; 2] {
    let blank = ["\n\n", "\n\r\n"];
    let from = blank.iter().filter_map(|blank| text[..at.start].rfind(blank)).max();
    let to = blank.iter().filter_map(|blank| text[at.end..].find(blank)).min();
    let to = to.map_or(text.len(), |to| at.end + to);
    [from.unwrap_or(0)..at.start, at.end..to].map(|side| {
        let keys = read.part(side).filter_map(|(_, item)| match item {
            Item::Key(key, _) => Some(key.as_str()),
            _ => None,
        });
        let keys: Vec<_> = keys.collect();
        (keys.len(), print(&keys.join("\n")))
    })
}

fn once(text: &str, piece: &str) -> Option<usize> {
    let at = text.find(piece)?;
    (text.rfind(piece)? == at).then_some(at)
}

fn locate(text: &str, before: &str, after: &str) -> Option<(Now, usize)> {
    if before.contains(after) || after.contains(before) {
        return None;
    }
    if let Some(at) = once(text, before) {
        return (!text.contains(after)).then_some((Now::Before, at));
    }
    if text.contains(before) {
        return None;
    }
    Some((Now::After, once(text, after)?))
}

// Up to three words on each side, stopping at a blank line.
fn widths(chars: impl Iterator<Item = char>) -> Vec<usize> {
    let mut widths = vec![0];
    let (mut width, mut word, mut line) = (0, false, false);
    for ch in chars {
        if ch.is_whitespace() {
            if word {
                widths.push(width);
                if widths.len() == 4 {
                    return widths;
                }
            }
            if ch == '\n' && line {
                break;
            }
            line |= ch == '\n';
            word = false;
        } else {
            word = true;
            line = false;
        }
        width += ch.len_utf8();
    }
    if word {
        widths.push(width);
    }
    widths
}

impl Piece {
    fn widen(&mut self, before: &str, after: &str, from: usize, to: usize) {
        let left = widths(before[from..self.old.start].chars().rev());
        let right = widths(before[self.old.end..to].chars());
        let mut choices: Vec<_> = left
            .iter()
            .enumerate()
            .flat_map(|(i, &l)| right.iter().enumerate().map(move |(j, &r)| (i + j, j, l, r)))
            .collect();
        choices.sort_unstable();
        for (_, _, l, r) in choices {
            if !before[self.old.start - l..self.old.start]
                .chars()
                .chain(before[self.old.end..self.old.end + r].chars())
                .any(char::is_alphanumeric)
            {
                continue;
            }
            self.context = true;
            let a = &before[self.old.start - l..self.old.end + r];
            let b = &after[self.new.start - l..self.new.end + r];
            if locate(before, a, b).is_some() && locate(after, a, b).is_some() {
                self.old = self.old.start - l..self.old.end + r;
                self.new = self.new.start - l..self.new.end + r;
                return;
            }
        }
        let l = left.last().copied().unwrap_or_default();
        let r = right.last().copied().unwrap_or_default();
        self.old = self.old.start - l..self.old.end + r;
        self.new = self.new.start - l..self.new.end + r;
    }
}

fn join(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut joined: Vec<Piece> = Vec::new();
    for piece in pieces {
        if let Some(last) = joined.last_mut().filter(|last| last.old.end >= piece.old.start) {
            last.context |= piece.context;
            last.old.end = last.old.end.max(piece.old.end);
            last.new.end = last.new.end.max(piece.new.end);
            if last.name != piece.name {
                last.name.push_str(", ");
                last.name.push_str(&piece.name);
            }
        } else {
            joined.push(piece);
        }
    }
    joined
}

pub(crate) fn step(path: &Path, before: &str, after: &str, change: Change<'_>) -> Result<Step, WriteError> {
    following(path, before, after, change, None)
}

/// Citations that name an entry brought by the first step depend on it.
pub(crate) fn following(
    path: &Path,
    before: &str,
    after: &str,
    change: Change<'_>,
    list: Option<&Step>,
) -> Result<Step, WriteError> {
    let old = Read::of(path, before)?;
    let new = Read::of(path, after)?;
    let rename = matches!(change, Change::Keys(_));
    let mut pieces = join(pieces(&old, &new, change, before.len(), after.len())?);
    let (mut a, mut b) = (0, 0);
    for piece in &pieces {
        if before.get(a..piece.old.start) != after.get(b..piece.new.start)
            || !old.part(a..piece.old.start).eq(new.part(b..piece.new.start))
        {
            return Err(Changed.into());
        }
        let other = |(_, item): &(usize, &Item)| !matches!(item, Item::Key(..));
        if rename
            && !old
                .part(piece.old.clone())
                .filter(other)
                .eq(new.part(piece.new.clone()).filter(other))
        {
            return Err(Changed.into());
        }
        (a, b) = (piece.old.end, piece.new.end);
    }
    if old.all != new.all
        || before.get(a..) != after.get(b..)
        || !old.part(a..before.len()).eq(new.part(b..after.len()))
    {
        return Err(Changed.into());
    }
    let mut from = before.len() - without_bom(before).len();
    for i in 0..pieces.len() {
        let to = pieces.get(i + 1).map_or(before.len(), |p| p.old.start);
        let end = pieces[i].old.end;
        pieces[i].widen(before, after, from, to);
        from = end;
    }
    let original = print(before);
    let written = print(after);
    let mut edits = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    // Keep only prints of the rest of this paragraph. Stop at the next
    // edit so that changing one citation need not hold up another.
    let mut pieces = join(pieces).into_iter().peekable();
    let bom = before.len() - without_bom(before).len();
    let mut from = bom;
    let (mut last_old, mut last_new) = (0..0, 0..0);
    while let Some(piece) = pieces.next() {
        let to = pieces.peek().map_or(before.len(), |p| p.old.start);
        let mut left = &before[from..piece.old.start];
        let mut right = &before[piece.old.end..to];
        for blank in ["\n\n", "\n\r\n"] {
            left = left.rsplit_once(blank).map_or(left, |(_, tail)| tail);
            right = right.split_once(blank).map_or(right, |(head, _)| head);
        }
        let joined = piece.old.end + right.len() == to;
        right = right.trim_end_matches(['\r', '\n']);
        let lo = piece.old.start - left.len();
        let hi = piece.old.end + right.len();
        let mut keys = new.part(piece.new.clone()).filter_map(|(at, item)| match item {
            Item::Key(_, len) => Some(at..at + len),
            _ => None,
        });
        let first = keys.next().ok_or(Changed)?;
        let last = keys.last().unwrap_or_else(|| first.clone());
        let beside = |old: Range<usize>, new: Range<usize>| [&before[old], &after[new]].map(|s| (s.len(), print(s)));
        let side = |gap: &str, edge: bool, words: &str, cites, next| Side {
            bytes: gap.len(),
            print: print(gap),
            edge,
            words: words
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .count(),
            cites,
            next,
        };
        let [left_old, right_old] = cited(before, &old, piece.old.clone());
        let [left_new, right_new] = cited(after, &new, piece.new.clone());
        let earlier = (from > bom && lo == from)
            .then(|| beside(last_old.start..piece.old.start, last_new.start..piece.new.start));
        let later = pieces
            .peek()
            .filter(|_| joined)
            .map(|next| beside(piece.old.end..next.old.end, piece.new.end..next.new.end));
        let at = At {
            context: piece.context,
            left: side(
                left,
                from == bom || lo > from,
                &after[piece.new.start - left.len()..piece.new.start + first.start],
                [left_old, left_new],
                earlier,
            ),
            right: side(
                right,
                to == before.len() || hi < to,
                after
                    .get(piece.new.start + last.end..piece.new.end + right.len())
                    .unwrap_or_default(),
                [right_old, right_new],
                later,
            ),
            original: original.clone(),
            written: written.clone(),
            before: piece.old.start,
            after: piece.new.start,
            was: old.stamp(piece.old.clone())?,
            became: new.stamp(piece.new.clone())?,
            beside: [
                neighbours(before, piece.old.clone()),
                neighbours(after, piece.new.clone()),
            ],
        };
        from = piece.old.end;
        (last_old, last_new) = (piece.old.clone(), piece.new.clone());
        let kept = |text: &str| {
            Some(Text {
                bytes: None,
                print: print(text),
                text: Some(text.into()),
            })
        };
        let mut spot = piece.name.clone();
        while !names.insert(spot.clone()) {
            spot = format!("{} ({})", piece.name, &write::Proposals::new_id()[..MARK]);
        }
        let mut needs = Vec::new();
        if let Some(list) = list {
            for (_, item) in new.part(piece.new.clone()) {
                if let Item::Key(key, _) = item
                    && let Some(index) = list
                        .edits
                        .iter()
                        .position(|edit| edit.spot == *key || edit.spot.is_empty())
                    && !needs.contains(&(0, index))
                {
                    needs.push((0, index));
                }
            }
        }
        edits.push(Edit {
            spot,
            before: kept(&before[piece.old]),
            after: kept(&after[piece.new]),
            at: Some(serde_json::to_string(&at).map_err(|_| Changed)?),
            needs,
        });
    }
    Ok(Step {
        created: None,
        staged: None,
        document: Document::Text { path: path.into() },
        edits,
        relies: Vec::new(),
        mark: written,
    })
}

struct Found<'a> {
    now: Now,
    range: Range<usize>,
    put: &'a str,
    here: Fingerprint,
    there: Fingerprint,
}

fn found<'a>(text: &str, read: &Read, file: &Fingerprint, edit: &'a Edit) -> Option<Found<'a>> {
    let at: At = serde_json::from_str(edit.at.as_deref()?).ok()?;
    let before = edit.before.as_ref()?.text.as_deref()?;
    let after = edit.after.as_ref()?.text.as_deref()?;
    let (now, start) = if file == &at.original {
        (Now::Before, at.before)
    } else if file == &at.written {
        (Now::After, at.after)
    } else {
        if !at.context {
            return None;
        }
        let (now, start) = locate(text, before, after)?;
        let end = start + if now == Now::Before { before.len() } else { after.len() };
        let lo = start.checked_sub(at.left.bytes);
        let hi = end.checked_add(at.right.bytes)?;
        let left = lo.is_some_and(|i| {
            text.get(i..start).is_some_and(|s| print(s) == at.left.print)
                && (!at.left.edge || without_bom(&text[..i]).is_empty() || text[..i].ends_with('\n'))
        });
        let right = text.get(end..hi).is_some_and(|s| print(s) == at.right.print)
            && (!at.right.edge || hi == text.len() || text[hi..].starts_with(['\r', '\n']));
        // The next edit, still in its place, proves a side too.
        let next = |side: &Side| {
            side.next
                .as_ref()
                .map(|both| both[usize::from(now == Now::After)].clone())
        };
        let earlier = next(&at.left).is_some_and(|(bytes, seen)| {
            let part = start.checked_sub(bytes).and_then(|i| text.get(i..start));
            part.is_some_and(|s| print(s) == seen)
        });
        let later = next(&at.right).is_some_and(|(bytes, seen)| {
            let part = end.checked_add(bytes).and_then(|i| text.get(end..i));
            part.is_some_and(|s| print(s) == seen)
        });
        // One intact side needs the same keys on the other, words of its own, and both paragraphs beside it as
        // they were: the same words can begin a paragraph typed next to one of
        // them. Two intact sides without a word need one of them too, and the edge
        // of the file is none. A short piece can also stand in the entire
        // original file with new material outside it.
        let was = &at.beside[usize::from(now == Now::After)];
        let here = neighbours(text, start..end);
        let between = *was == here;
        let beside = between
            || was
                .iter()
                .zip(&here)
                .any(|(was, here)| was == here && *was != print(""));
        let index = usize::from(now == Now::After);
        let [on_left, on_right] = cited(text, read, start..end);
        // A gap without a word says nothing about which of two equal keys it is beside.
        let counts = |side: &Side, here: &Cited| side.next.is_none() || side.words > 0 || side.cites[index].0 == here.0;
        let both = left && right && counts(&at.left, &on_left) && counts(&at.right, &on_right);
        let one = |side: bool, next: bool, this: &Side, other: &Side, here: &Cited| {
            (next || side && this.words > 1 && between) && other.cites[index] == *here
        };
        let expected = if now == Now::Before { at.original } else { at.written };
        if !(both && (at.left.words + at.right.words > 0 || beside)
            || (earlier && (right || later))
            || (later && left)
            || one(left, earlier, &at.left, &at.right, &on_right)
            || one(right, later, &at.right, &at.left, &on_left)
            || lo.and_then(|i| text.get(i..hi)).is_some_and(|s| print(s) == expected))
        {
            return None;
        }
        (now, start)
    };
    let (own, put, here, there) = match now {
        Now::Before => (before, after, at.was, at.became),
        Now::After => (after, before, at.became, at.was),
        Now::Changed | Now::Gone | Now::Split(_) => return None,
    };
    let range = start..start.checked_add(own.len())?;
    (text.get(range.clone())? == own).then_some(Found {
        now,
        range,
        put,
        here,
        there,
    })
}

/// After a stop the words can be gone. The prints of the whole text remain.
fn whole(file: &Fingerprint, edit: &Edit) -> Option<Now> {
    if edit.before.iter().chain(&edit.after).any(|side| side.text.is_some()) {
        return None;
    }
    let at: At = serde_json::from_str(edit.at.as_deref()?).ok()?;
    if file == &at.original {
        Some(Now::Before)
    } else {
        (file == &at.written).then_some(Now::After)
    }
}

pub(super) fn moved(path: &Path, text: &str, file: &Fingerprint, moves: &[Move<'_>]) -> Result<String, WriteError> {
    let old = Read::of(path, text)?;
    let mut places = Vec::new();
    for m in moves {
        let place = found(text, &old, file, m.edit).ok_or(Changed)?;
        if place.now != if m.back { Now::After } else { Now::Before } {
            return Err(Changed.into());
        }
        places.push(place);
    }
    places.sort_by_key(|place| place.range.start);
    let mut after = String::new();
    let mut from = 0;
    for place in &places {
        let gap = text.get(from..place.range.start).ok_or(Changed)?;
        if after.len() + gap.len() + place.put.len() > MAX_TEXT_BYTES {
            return Err(WriteProblem::TooLarge.into());
        }
        after.push_str(gap);
        after.push_str(place.put);
        from = place.range.end;
    }
    after.push_str(&text[from..]);
    let new = Read::of(path, &after)?;
    let (mut a, mut b) = (0, 0);
    for place in places {
        let start = b + (place.range.start - a);
        let end = start + place.put.len();
        if !old.part(a..place.range.start).eq(new.part(b..start))
            || old.stamp(place.range.clone())? != place.here
            || new.stamp(start..end)? != place.there
        {
            return Err(Changed.into());
        }
        (a, b) = (place.range.end, end);
    }
    if old.all != new.all || !old.part(a..text.len()).eq(new.part(b..after.len())) {
        return Err(Changed.into());
    }
    Ok(after)
}

impl Carrier for Paper<'_> {
    fn settle(&self, files: &Locked) -> Result<(), WriteError> {
        super::file::settle_beside(files, self.0)
    }

    fn look(&self, step: &Step) -> Result<Seen, WriteError> {
        let text = write::bib::read(self.0)?;
        let file = print(&text);
        let read = Read::of(self.0, &text)?;
        let now = step
            .edits
            .iter()
            .map(|edit| {
                let Some(place) = found(&text, &read, &file, edit) else {
                    return Ok(whole(&file, edit).unwrap_or(Now::Changed));
                };
                Ok(if read.stamp(place.range)? == place.here {
                    place.now
                } else {
                    Now::Changed
                })
            })
            .collect::<Result<_, WriteError>>()?;
        Ok(Seen {
            now,
            marked: file == step.mark,
        })
    }

    fn print(&self, spot: &str) -> Result<Option<Fingerprint>, WriteError> {
        if !spot.is_empty() {
            return Err(WriteProblem::Invalid.into());
        }
        let bytes = ibis_sources::document::read(
            self.0,
            ibis_sources::document::MAX_OFFICE_BYTES,
            std::sync::Arc::new(|| false),
        )
        .map_err(|_| Changed)?;
        Ok(Some(Fingerprint::of_bytes(&bytes)))
    }

    fn review(&self, _: &write::Proposals, moves: &[Move<'_>], _: &[&Path]) -> Result<super::Review, WriteError> {
        let text = write::bib::read(self.0)?;
        Ok(super::Review {
            input: None,
            mark: print(&moved(self.0, &text, &print(&text), moves)?),
            needed: vec![],
        })
    }

    fn carry_out(
        &self,
        order: &Order<'_>,
        check: &dyn Fn(Option<super::Staged>) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        let moves = order.moves(&Document::Text { path: self.0.into() })?;
        let text = write::bib::read(self.0)?;
        let file = print(&text);
        let after = moved(self.0, &text, &file, moves)?;
        if ibis_os::atomic_file::has_other_name(self.0).map_err(|_| WriteProblem::Unreadable)? {
            return Err(WriteProblem::HardLink.into());
        }
        let next = print(&after);
        if moves.iter().any(|m| m.back) && next != *order.mark {
            return Err(Changed.into());
        }
        let staged = order.stage(self.0, after.as_bytes(), &file, &next)?;
        check(Some(super::file::publication(self.0, &staged, true)?))?;
        write::bib::check_same(&Target::real(self.0), &file, &Default::default())?;
        super::file::replace(self.0, staged, &file, &next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logbook::{self, Logbook};
    use crate::write::{Proposals, manuscript, undo};
    use std::fs;

    struct Trial {
        _dir: tempfile::TempDir,
        path: std::path::PathBuf,
        files: Proposals,
    }

    impl Trial {
        fn new(name: &str, text: &str) -> Self {
            let dir = crate::test_support::scratch().unwrap();
            let root = ibis_sources::real_path(dir.path()).unwrap();
            let path = root.join(name);
            fs::write(&path, text).unwrap();
            Self {
                _dir: dir,
                path,
                files: Proposals::beside(&root.join("settings.json")),
            }
        }

        fn read(&self) -> String {
            fs::read_to_string(&self.path).unwrap()
        }

        fn put(&self, text: &str) {
            fs::write(&self.path, text).unwrap();
        }

        fn rename(&self, line: usize, from: &str, to: &str) -> Fingerprint {
            manuscript::rename_key(
                &self.files,
                &self.path,
                line,
                from,
                to,
                &print(&self.read()),
                &Default::default(),
            )
            .unwrap()
        }

        fn book(&self) -> Logbook {
            self.files.logbook()
        }

        fn undo(&self, id: &Fingerprint) -> Result<Vec<String>, WriteError> {
            let files = Proposals::beside(&self.path.with_file_name("settings.json"));
            let offer = undo::offer(&files, id).unwrap();
            assert_eq!(offer.file, self.path);
            logbook::tests::stays(undo::undo(&files, &self.path, id, &Default::default()).map(|undone| undone.claims))
        }
    }

    #[test]
    fn an_unfinished_citation_or_include_elsewhere_does_not_prevent_a_fix() {
        for (name, text) in [
            ("a.md", "See [@lake].\n\nLater [@unfinished"),
            ("a.tex", "\\cite{lake}\\input{chapter}\n\\cite{unfinished"),
            ("a.typ", "@lake\n#include \"chapter.typ\""),
        ] {
            let t = Trial::new(name, text);
            let id = t.rename(1, "lake", "river");
            assert_eq!(t.read(), text.replace("lake", "river"));
            t.undo(&id).unwrap();
            assert_eq!(t.read(), text);
        }
    }

    #[test]
    fn a_mark_before_an_unclosed_bracket() {
        let original = "[cite: Maps]\n\nLater [@unfinished";
        let t = Trial::new("a.md", original);
        let fill = manuscript::Fill {
            place: ibis_core::contract::Place {
                line: 1,
                column: 1,
                aside: false,
            },
            words: "Maps",
            citation: "[@lake]",
            keys: &["lake".into()],
        };
        let id = manuscript::fill(&t.files, &t.path, &fill, &print(original), &Default::default()).unwrap();
        assert_eq!(t.read(), "[@lake]\n\nLater [@unfinished");
        t.undo(&id).unwrap();
        assert_eq!(t.read(), original);
    }

    #[test]
    fn a_link_made_since_the_correction_keeps_both_names_together() {
        let t = Trial::new("paper.md", "See [@lake].");
        let id = t.rename(1, "lake", "river");
        let other = t.path.with_file_name("copy.md");
        fs::hard_link(&t.path, &other).unwrap();
        assert!(t.undo(&id).is_err());
        assert_eq!(t.read(), "See [@river].");
        assert_eq!(fs::read_to_string(other).unwrap(), t.read());
    }

    #[test]
    fn a_new_citation_is_not_the_one_we_changed() {
        let t = Trial::new("paper.md", "Beside [@lake].");
        let id = t.rename(1, "lake", "bay");
        t.put("Elsewhere [@bay].");
        assert!(t.undo(&id).is_err());
        assert_eq!(t.read(), "Elsewhere [@bay].");
        t.put("Intro.\n\nBeside [@bay].");
        t.undo(&id).unwrap();
        assert_eq!(t.read(), "Intro.\n\nBeside [@lake].");

        let original = "North. See [@lake]. South.\n\nEast. West.";
        let refused = [
            "North. South.\n\nEast. See [@bay]. West.",
            "North. South. See [@bay].\n\nEast. West.",
        ]
        .map(|changed| {
            let t = Trial::new("paper.md", original);
            let id = t.rename(1, "lake", "bay");
            t.put(changed);
            (t.undo(&id).is_err(), t.read() == changed)
        });
        assert_eq!(refused, [(true, true); 2]);
        let t = Trial::new("paper.md", original);
        let id = t.rename(1, "lake", "bay");
        t.put("East. West.\n\nNorth. See [@bay]. South.");
        t.undo(&id).unwrap();
        assert_eq!(t.read(), "East. West.\n\nNorth. See [@lake]. South.");

        let t = Trial::new("paper.md", "See [@lake].\n\nEast.");
        let id = t.rename(1, "lake", "bay");
        t.put("East. See [@bay].");
        let left = t.undo(&id).is_err() && t.read() == "East. See [@bay].";

        let undone = [
            (
                "The north shore [@lake] was cold.",
                "The north shore [@bay] in April was cold.",
            ),
            ("The north shore [@lake] was cold.", "Our north shore [@bay] was cold."),
            ("The north shore [@lake].", "The north shore [@bay]. More text."),
        ]
        .map(|(old, changed)| {
            let t = Trial::new("paper.md", old);
            let id = t.rename(1, "lake", "bay");
            t.put(changed);
            t.undo(&id).is_ok() && t.read() == changed.replace("@bay", "@lake")
        });
        assert_eq!((left, undone), (true, [true; 3]));
    }

    /// Two of three were changed to the key of the middle one, then the last was deleted.
    #[test]
    fn a_citation_that_had_the_key_before_keeps_it() {
        for (file, before, after, left) in [
            (
                "paper.md",
                "[@bay] [@sea] [@bay] long a.",
                "[@sea] [@sea] [@sea] long a.",
                "[@sea] [@sea] long a.",
            ),
            (
                "paper.tex",
                "\\cite{bay} \\cite{sea} \\cite{bay} long a.",
                "\\cite{sea} \\cite{sea} \\cite{sea} long a.",
                "\\cite{sea} \\cite{sea} long a.",
            ),
        ] {
            let path = Path::new(file);
            let made = step(path, before, after, Change::Keys(&[(0, "sea"), (2, "sea")])).unwrap();
            let edit = made.edits.last().unwrap();
            assert_eq!(made.edits.len(), 2);
            let undone = moved(path, left, &print(left), &[Move { edit, back: true }]);
            assert!(undone.is_err(), "{undone:?}");
        }
    }

    /// A word typed in the paragraph doesn't take Undo away.
    #[test]
    fn undo_beside_another_citation_allows_other_words() {
        let t = Trial::new("paper.md", "The north shore [@lake] was cold [@elm] then.");
        let id = t.rename(1, "lake", "bay");
        let typed = t.read().replace("cold", "very cold");
        t.put(&typed);
        t.undo(&id).unwrap();
        assert_eq!(t.read(), typed.replace("bay", "lake"));
    }

    /// The one we changed is gone, and the same words begin or end another paragraph.
    #[test]
    fn a_citation_beside_the_deleted_one_is_not_the_one_we_changed() {
        for (file, cite) in [("paper.md", ["[@", "]"]), ("paper.tex", ["\\cite{", "}"])] {
            let text = |s: &str| s.replace('<', cite[0]).replace('>', cite[1]);
            // Each: at first, with the renamed one deleted by hand, and after Undo.
            for (original, left, undone) in [
                ("shore north <lake> <bay>.", "shore north <bay>.", "shore north <sea>."),
                // Another one typed after it hides nothing.
                (
                    "shore north <lake> <bay>.",
                    "shore north <bay> <elm>.",
                    "shore north <sea> <elm>.",
                ),
                ("<bay> <lake> shore north.", "<bay> shore north.", "<sea> shore north."),
                // The one renamed with it proves its own side only.
                (
                    "First <lake> and north <lake> <bay>.",
                    "First <sea> and north <bay>.",
                    "First <lake> and north <sea>.",
                ),
            ] {
                let t = Trial::new(file, &text(original));
                let id = t.rename(1, "lake", "sea");
                t.put(&text(left));
                t.rename(1, "bay", "sea");
                let _ = t.undo(&id);
                assert_eq!(t.read(), text(undone));
            }
        }
    }

    #[test]
    fn the_same_words_typed_elsewhere_are_not_the_one_we_changed() {
        let original = "Intro of the paper.\n\nThe north shore [@lake] was very cold.\n\nEast.\n\nWest.";
        for (gone, typed) in [
            ("Rewritten.", "The north shore [@bay] is where we began."),
            ("Rewritten.", "We began where [@bay] was very cold."),
            (
                "The north shore [@bay, p. 3] was cold.",
                "The north shore [@bay] is where we began.",
            ),
        ] {
            let t = Trial::new("paper.md", original);
            let id = t.rename(3, "lake", "bay");
            let changed = format!("Intro of the paper.\n\n{gone}\n\nEast.\n\n{typed}\n\nWest.");
            t.put(&changed);
            assert!(t.undo(&id).is_err() && t.read() == changed, "{}", t.read());
        }
        // At the edge of the file, or beside a paragraph that stayed.
        let typed = "The north shore [@bay] is where we began.";
        for (original, changed) in [
            ("Intro.\n\nP", format!("Intro.\n\nRewritten.\n\n{typed}")),
            ("P\n\nEnd.", format!("{typed}\n\nRewritten.\n\nEnd.")),
            ("P", format!("Rewritten.\n\n{typed}")),
            (
                "Intro.\n\nP\n\nEnd.",
                format!("Intro.\n\n{typed}\n\nRewritten.\n\nEnd."),
            ),
            ("Intro.\n\n[@lake]", "Intro.\n\nRewritten.\n\n[@bay]".into()),
        ] {
            let t = Trial::new(
                "paper.md",
                &original.replace('P', "The north shore [@lake] was very cold."),
            );
            let id = t.rename(if original.starts_with('P') { 1 } else { 3 }, "lake", "bay");
            t.put(&changed);
            assert!(t.undo(&id).is_err() && t.read() == changed, "{}", t.read());
        }
        // The only paragraph, as it was written or with other words after it.
        for changed in ["The north shore [@bay] was very cold.", typed] {
            let t = Trial::new("paper.md", "The north shore [@lake] was very cold.");
            let id = t.rename(1, "lake", "bay");
            t.put(changed);
            t.undo(&id).unwrap();
            assert_eq!(t.read(), changed.replace("bay", "lake"));
        }
        // Still between its neighbours, or with all its words, it is the same one.
        for changed in [
            "Intro of the paper.\n\nThe north shore [@bay] froze.\n\nEast.\n\nWest.",
            "New.\n\nThe north shore [@bay] was very cold.\n\nNew.\n\nWest.",
            "East.\n\nWest.\n\nThe north shore [@bay] was very cold.",
        ] {
            let t = Trial::new("paper.md", original);
            let id = t.rename(3, "lake", "bay");
            t.put(changed);
            t.undo(&id).unwrap();
            assert_eq!(t.read(), changed.replace("bay", "lake"));
        }
    }

    #[test]
    fn one_of_many() {
        let original = "First [@lake].\nSecond [@lake].\nLast [@lake].";
        let t = Trial::new("paper.md", original);
        let id = t.rename(2, "lake", "bay");
        let written = "First [@lake].\nSecond [@bay].\nLast [@lake].";
        assert_eq!(t.read(), written);
        let step = &t.book().record(&id).unwrap().change.steps[0];
        assert_eq!(
            step.edits[0].before.as_ref().unwrap().text.as_deref(),
            Some("Second [@lake]")
        );
        for changed in [written.replace("Second", "New"), format!("{written}\n\nSecond [@bay].")] {
            t.put(&changed);
            assert_eq!(step.document.carrier().unwrap().look(step).unwrap().now, [Now::Changed]);
            assert!(t.undo(&id).is_err());
            assert_eq!(t.read(), changed);
        }
        t.put(&format!("Intro [@new].\n{written}"));
        assert!(t.undo(&id).unwrap().is_empty());
        assert_eq!(t.read(), format!("Intro [@new].\n{original}"));
    }

    #[test]
    fn identical_paragraphs_need_the_same_file() {
        let original = "See [@lake].\n\nSee [@lake].";
        let t = Trial::new("paper.md", original);
        let id = t.rename(3, "lake", "river");
        assert_eq!(t.read(), "See [@lake].\n\nSee [@river].");
        t.undo(&id).unwrap();
        assert_eq!(t.read(), original);
        let id = t.rename(1, "lake", "river");
        let changed = t.read() + "\n\nElsewhere.";
        t.put(&changed);
        assert!(t.undo(&id).is_err());
        assert_eq!(t.read(), changed);
    }

    #[test]
    fn the_mark_comes_back_after_other_edits() {
        let original = "\u{feff}See [cite: Maps].\r\n\r\nEnd";
        let t = Trial::new("paper.typ", original);
        let fill = manuscript::Fill {
            place: ibis_core::contract::Place {
                line: 1,
                column: 5,
                aside: false,
            },
            words: "Maps",
            citation: "@lake @bay",
            keys: &["lake".into(), "bay".into()],
        };
        let id = manuscript::fill(&t.files, &t.path, &fill, &print(original), &Default::default()).unwrap();
        assert_eq!(t.read(), "\u{feff}See @lake @bay.\r\n\r\nEnd");
        assert!(matches!(
            undo::offer(&t.files, &id).unwrap().step,
            undo::Step::Named { action, title, .. } if action == "fill-mark" && title.contains("lake, bay")
        ));
        let elsewhere = "Now @new. [cite: Still missing]";
        t.put(&t.read().replace("End", elsewhere));
        t.undo(&id).unwrap();
        assert_eq!(t.read(), original.replace("End", elsewhere));

        // The same citation typed later, at the end of the file, is the person's own.
        let t = Trial::new("paper.typ", "The shore was cold [cite: Maps] then.");
        let place = ibis_core::contract::Place {
            column: 20,
            ..fill.place
        };
        let fill = manuscript::Fill { place, ..fill };
        let id = manuscript::fill(&t.files, &t.path, &fill, &print(&t.read()), &Default::default()).unwrap();
        let typed = "Rewritten.\n\nThe shore was cold @lake @bay before.";
        t.put(typed);
        assert!(t.undo(&id).is_err() && t.read() == typed, "{}", t.read());
    }

    #[test]
    fn two_on_one_line_and_one_left() {
        let t = Trial::new("paper.tex", r"First \cite{lake} and last \cite{lake}.");
        let id = t.rename(1, "lake", "bay");
        assert_eq!(t.read(), r"First \cite{bay} and last \cite{bay}.");
        let edits = &t.book().record(&id).unwrap().change.steps[0].edits;
        assert_eq!(edits.len(), 2);
        assert_ne!(edits[0].spot, edits[1].spot);
        t.put(r"First \cite{sea} and last \cite{bay}.");
        assert_eq!(t.undo(&id).unwrap(), [edits[0].spot.clone()]);
        assert_eq!(t.read(), r"First \cite{sea} and last \cite{lake}.");
    }

    #[test]
    fn keys_in_one_citation_and_touching_citations_go_together() {
        let original = r"\cite{lake,lake}\cite{lake}";
        let t = Trial::new("paper.tex", original);
        let id = t.rename(1, "lake", "bay");
        assert_eq!(t.read(), r"\cite{bay,bay}\cite{bay}");
        assert_eq!(t.book().record(&id).unwrap().change.steps[0].edits.len(), 1);
        t.undo(&id).unwrap();
        assert_eq!(t.read(), original);
    }

    #[test]
    fn a_comment_or_code_is_no_longer_a_citation() {
        for (name, original, hidden) in [
            ("paper.tex", r"See \cite{lake}", r"% See \cite{bay}"),
            ("paper.qmd", "See [@lake]", "See `[@bay]`"),
        ] {
            let t = Trial::new(name, original);
            let id = t.rename(1, "lake", "bay");
            t.put(hidden);
            assert!(t.undo(&id).is_err());
            assert_eq!(t.read(), hidden);
        }
    }

    #[test]
    fn a_new_label_can_hide_the_key_about_to_be_written() {
        let original = "See @lake.";
        let t = Trial::new("paper.typ", original);
        let step = step(&t.path, original, "See @bay.", Change::Keys(&[(0, "bay")])).unwrap();
        let plan = logbook::Change::by_person("rename-key", "Use bay".into(), vec![step]).unwrap();
        let changed = "See @lake.\n= Bay <bay>";
        t.put(changed);
        assert!(t.book().make(&t.files.lock().unwrap(), plan, &|| Ok(())).is_err());
        assert_eq!(t.read(), changed);
        t.put(original);
        let id = t.rename(1, "lake", "bay");
        let changed = "See @bay.\n= Lake <lake>";
        t.put(changed);
        assert!(t.undo(&id).is_err());
        assert_eq!(t.read(), changed);
    }

    #[test]
    fn one_key_contains_the_other() {
        for (from, to) in [("lake", "lakes"), ("lakes", "lake")] {
            let original = format!("See @{from} here.");
            let t = Trial::new("paper.typ", &original);
            let id = t.rename(1, from, to);
            let edit = &t.book().record(&id).unwrap().change.steps[0].edits[0];
            let a = edit.before.as_ref().unwrap().text.as_deref().unwrap();
            let b = edit.after.as_ref().unwrap().text.as_deref().unwrap();
            assert!(!a.contains(b) && !b.contains(a));
            t.put(&format!("New. See @{to} here."));
            t.undo(&id).unwrap();
            assert_eq!(t.read(), format!("New. {original}"));
        }
    }
}

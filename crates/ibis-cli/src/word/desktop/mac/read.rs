//! Word's four-byte names come from its scripting dictionary.
use super::apple_events::*;
use super::{DocField, Document, Offer, Problem, Snapshot, Word, revision_state};
use ibis_engine::word::{HeldBy, WordCursor, is_citation};
type Key = &'static [u8; 4];
const FIELD: Key = b"w170";
const NOTES: [Key; 2] = [b"w156", b"w157"];
const TEXT: Key = b"wTxR";
const START: Key = b"wSCx";
const END: Key = b"1656";
const CONTENT: Key = b"1650";
const REVISION: Key = b"w219";
const PROPERTIES: Key = b"mCDP";

impl Sender {
    fn value(&self, key: Key, obj: &Desc) -> Result<Desc> {
        self.get(&prop(key, obj)?)
    }
    fn position(&self, key: Key, obj: &Desc) -> Result<i32> {
        int(&self.value(key, obj)?)
    }
    fn shown(&self, key: Key, obj: &Desc) -> Result<String> {
        text(&self.value(key, obj)?)
    }
    fn flag(&self, key: Key, obj: &Desc) -> Result<bool> {
        self.value(key, obj)?
            .coerceToDescriptorType(code(b"bool"))
            .map(|d| d.booleanValue() != 0)
            .ok_or(Problem::Changed)
    }
    fn content(&self, range: &Desc) -> Result<String> {
        let value = self.value(CONTENT, range)?;
        // Word returns missing value for an empty range.
        if missing(&value) {
            Ok(String::new())
        } else {
            text(&value)
        }
    }
}

// Word can return missing value for the window number. Keep the number as
// AppleScript sees it, and bind the read to the process and full name too.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Bound {
    pid: i32,
    pub(super) name: String,
    pub(super) file: String,
    pub(super) window: String,
}

impl Bound {
    /// A document that no window has.
    #[cfg(test)]
    pub(super) fn invented() -> Self {
        Self {
            pid: 0,
            name: "Invented".into(),
            file: String::new(),
            window: String::new(),
        }
    }

    fn doc(&self) -> Result<Desc> {
        spec(b"docu", b"name", &string(&self.name), &app())
    }

    fn active(s: &Sender, path: &str, title: &str) -> Result<Self> {
        if s.count(b"docu", &app())? == 0 {
            return Err(Problem::NoDocument);
        }
        let d = prop(b"1003", &app())?;
        let w = prop(b"1004", &app())?;
        let id = s.value(b"ID  ", &w)?;
        let bound = Self {
            pid: s.pid(),
            name: s.shown(b"pnam", &d)?,
            file: s.shown(b"1501", &d)?,
            window: if missing(&id) {
                "missing value".into()
            } else {
                int(&id)?.to_string()
            },
        };
        // Foundation can decompose accents in the title passed to the CLI.
        if !title.is_empty() && !same_spelling(&s.shown(b"pnam", &w)?, title) {
            return Err(Problem::Changed);
        }
        if !path.is_empty()
            && !same_spelling(&bound.file, path)
            && !hfs(path).is_some_and(|name| same_spelling(&bound.file, &name))
        {
            return Err(Problem::NoDocument);
        }
        if bound.file.is_empty() || bound.file != s.shown(b"1501", &bound.doc()?)? {
            return Err(Problem::Switched);
        }
        Ok(bound)
    }

    fn check(&self, active: &Self) -> Result<()> {
        if self != active {
            return Err(Problem::Switched);
        }
        Ok(())
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Survey {
    fields: i32,
    notes: [Vec<(i32, i32)>; 2],
    tracked: bool,
    revisions: [Option<i32>; 3],
    comments: [Vec<(i32, i32)>; 3],
    stories: [String; 3],
    properties: Vec<(String, String)>,
}
impl Survey {
    // Accepting part of an insertion while the picker is open can leave
    // both its text and the number of revisions unchanged. Read the ranges
    // again unless every relevant story was known to have no revisions.
    fn can_reuse(&self) -> bool {
        (self.fields == 0 || self.revisions[0] == Some(0))
            && self
                .notes
                .iter()
                .zip(&self.revisions[1..])
                .all(|(notes, n)| notes.is_empty() || *n == Some(0))
    }

    // Plain typing shifts subsequent note marks. Compare the citation
    // structure here. The insertion itself verifies the fixed left edge.
    fn same_fields(&self, now: &Self, typing: bool) -> bool {
        self == now
            || typing
                && self.fields == now.fields
                && self.properties == now.properties
                && self.tracked == now.tracked
                && self.comments == now.comments
                && self.revisions == now.revisions
                && self
                    .notes
                    .iter()
                    .zip(&now.notes)
                    .all(|(a, b)| a.iter().map(|n| n.1).eq(b.iter().map(|n| n.1)))
    }

    pub(super) fn notes_before(&self, point: i64) -> u32 {
        self.notes[0].partition_point(|(at, _)| i64::from(*at) < point) as u32
    }

    pub(super) fn anchor(&self, story: &str) -> Option<i64> {
        let index = story[1..].parse::<usize>().ok()?.checked_sub(1)?;
        self.notes[usize::from(story.starts_with('e'))]
            .get(index)
            .map(|(at, _)| i64::from(*at))
    }

    pub(super) fn body_only(&self) -> bool {
        self.notes.iter().all(Vec::is_empty)
    }

    fn snapshot(self, name: String, fields: Vec<DocField>) -> Snapshot {
        Snapshot {
            notes: self.notes.iter().map(Vec::len).sum(),
            tracked: self.tracked,
            ..Snapshot::new(name, self.properties, fields)
        }
    }
}
type Revision = (i64, i64, i64);
fn optional<T>(answer: Result<T>, fallback: T) -> Result<T> {
    match answer {
        Err(Problem::Word(_)) => Ok(fallback),
        other => other,
    }
}
fn revision(s: &Sender, r: &Desc, i: i32) -> Result<Revision> {
    let v = item(REVISION, i, r)?;
    let kind = s.value(b"3117", &v)?.enumCodeValue();
    let range = prop(TEXT, &v)?;
    let lo = s.position(START, &range)?;
    let hi = s.position(END, &range)?;
    if kind >> 16 != 0x0268 || lo < 0 || hi < lo {
        return Err(Problem::Word(Some(-1700)));
    }
    Ok(((kind & 0xffff).into(), lo.into(), hi.into()))
}

fn revisions(s: &Sender, r: &Desc) -> Result<Vec<Revision>> {
    let n = s.enumerated_count(REVISION, r)?;
    (1..=n).map(|i| revision(s, r, i)).collect()
}

fn preference(name: String, value: impl FnOnce() -> Result<String>) -> Result<Option<(String, String)>> {
    if !name.starts_with(ibis_engine::word::PREF) {
        return Ok(None);
    }
    Ok(Some((name, value()?)))
}

// Word exposes the anchors on the document. A range in a note need not
// implement the collection. Never ask for a comment's author or text.
pub(super) const COMMENTS: &str = r#"
on run argv
  tell application "Microsoft Word"
    set d to active document
    if name of d is not item 1 of argv or (id of active window as text) is not item 2 of argv then error number -128
    set replyText to ""
    try
      set total to count of Word comments of d
    on error
      return "unknown"
    end try
    repeat with i from 1 to total
      set kindNumber to -1
      try
        set span to scope of Word comment i of d
        set storyKind to story type of span
        if storyKind is main text story then set kindNumber to 0
        if storyKind is footnotes story then set kindNumber to 1
        if storyKind is endnotes story then set kindNumber to 2
        if kindNumber ≥ 0 then
          set replyText to replyText & kindNumber & " " & (start of content of span) & " " & (end of content of span) & linefeed
        else
          set replyText to replyText & "1 0 2147483647" & linefeed & "2 0 2147483647" & linefeed
        end if
      on error
        if kindNumber is -1 then return "unknown"
        set replyText to replyText & kindNumber & " 0 2147483647" & linefeed
      end try
    end repeat
    return replyText
  end tell
end run"#;

fn anchors(reply: &str) -> Result<[Vec<(i32, i32)>; 3]> {
    if reply == "unknown" {
        return Ok(std::array::from_fn(|_| vec![(0, i32::MAX)]));
    }
    let mut stories: [Vec<_>; 3] = Default::default();
    for line in reply.lines() {
        let mut words = line.split_whitespace();
        let mut number = || words.next().and_then(|n| n.parse::<i32>().ok()).ok_or(Problem::Changed);
        let (story, lo, hi) = (number()?, number()?, number()?);
        if lo < 0 || lo > hi || words.next().is_some() {
            return Err(Problem::Changed);
        }
        stories.get_mut(story as usize).ok_or(Problem::Changed)?.push((lo, hi));
    }
    Ok(stories)
}

fn survey(s: &Sender, b: &Bound) -> Result<Survey> {
    let d = b.doc()?;
    let mut facts = Survey {
        fields: s.count(FIELD, &d)?,
        tracked: s.flag(b"1410", &d)?,
        ..Survey::default()
    };
    facts.stories[0] = s.content(&prop(TEXT, &d)?)?;
    for (index, key) in NOTES.into_iter().enumerate() {
        let n = s.count(key, &d)?;
        facts.notes[index] = s.many(n as usize, |s, j| {
            let note = item(key, j as i32 + 1, &b.doc()?)?;
            Ok((
                s.position(START, &prop(b"2342", &note)?)?,
                s.count(FIELD, &prop(TEXT, &note)?)?,
            ))
        })?;
        if n > 0 {
            facts.stories[index + 1] = s.content(&s.story(&d, index + 1)?)?;
        }
    }
    for (i, total) in [facts.fields, facts.notes[0].len() as i32, facts.notes[1].len() as i32]
        .into_iter()
        .enumerate()
    {
        if total > 0 {
            let n = s.story(&d, i).and_then(|r| s.enumerated_count(REVISION, &r));
            facts.revisions[i] = optional(n.map(Some), None)?;
        }
    }
    if facts.fields > 0 || !facts.body_only() {
        facts.comments = anchors(&super::osascript(
            COMMENTS,
            &[&b.name, &b.window],
            super::ScriptKind::Read,
        )?)?;
    }
    let n = s.count(PROPERTIES, &d)?;
    facts.properties = s
        .many(n as usize, |s, i| {
            let p = item(PROPERTIES, i as i32 + 1, &b.doc()?)?;
            preference(s.shown(b"pnam", &p)?, || s.shown(b"DPVu", &p))
        })?
        .into_iter()
        .flatten()
        .collect();
    Ok(facts)
}

#[derive(Clone, Copy)]
struct Field {
    story: usize,
    note: i32,
    index: i32,
    at: i32,
}
impl Field {
    fn beside(&self, other: &Self) -> bool {
        (self.story, self.note) == (other.story, other.note)
    }
    fn object(self, d: &Desc) -> Result<Desc> {
        if self.story == 0 {
            return item(FIELD, self.index, d);
        }
        let note = item(NOTES[self.story - 1], self.note, d)?;
        item(FIELD, self.index, &prop(TEXT, &note)?)
    }
    fn id(self) -> String {
        match self.story {
            0 => format!("b{}", self.index),
            1 => format!("n{}.{}", self.note, self.index),
            _ => format!("e{}.{}", self.note, self.index),
        }
    }
}
fn range_state(s: &Sender, code: &Desc, result: &Desc) -> Result<(bool, bool)> {
    let begin = i64::from(s.position(START, code)?) - 1;
    let hi = i64::from(s.position(END, result)?);
    let changes = revisions(s, code)?;
    if revision_state(&changes, begin, hi, hi).0 {
        return Ok((true, false));
    }
    let lo = i64::from(s.position(START, result)?);
    let changes = revisions(s, result)?;
    Ok((false, revision_state(&changes, begin, lo, hi).1))
}
fn jobs(facts: &Survey) -> Vec<Field> {
    let mut jobs = Vec::new();
    for index in 1..=facts.fields {
        jobs.push(Field {
            story: 0,
            note: 0,
            index,
            at: 0,
        });
    }
    for (i, notes) in facts.notes.iter().enumerate() {
        for (j, &(at, n)) in notes.iter().enumerate() {
            for index in 1..=n {
                jobs.push(Field {
                    story: i + 1,
                    note: j as i32 + 1,
                    index,
                    at,
                });
            }
        }
    }
    jobs
}
fn fields(s: &Sender, b: &Bound, facts: &Survey, ordinal: bool) -> Result<Vec<DocField>> {
    // None asks for the slower per-field check in this story only.
    let mut plans = [None, None, None];
    for (i, n) in facts.revisions.into_iter().enumerate() {
        if let Some(n) = n {
            if n == 0 {
                plans[i] = Some(Vec::new());
                continue;
            }
            // Above one revision per field, inspect individual ranges. Keep
            // the actual count in the survey even when over budget.
            let total = optional(s.story(&b.doc()?, i).and_then(|r| s.count(FIELD, &r)), 0)?;
            if n > total {
                continue;
            }
            let changes = s.many(n as usize, |s, j| revision(s, &s.story(&b.doc()?, i)?, j as i32 + 1));
            plans[i] = optional(changes.map(Some), None)?;
        }
    }
    let jobs = jobs(facts);
    let rows = s.many(jobs.len(), |s, i| {
        let job = jobs[i];
        let f = job.object(&b.doc()?)?;
        let c = prop(b"2469", &f)?;
        let code = s.content(&c)?;
        if !code.to_ascii_uppercase().contains("ZOTERO_") {
            return Ok((code, None));
        }
        let r = prop(b"2475", &f)?;
        let mut begin = None;
        let mut unreadable = false;
        let (deleted, held) = match &plans[job.story] {
            None => optional(range_state(s, &c, &r).map(Some), None)?.unwrap_or_else(|| {
                unreadable = true;
                (false, false)
            }),
            Some(v) if v.is_empty() => (false, false),
            Some(v) => {
                let start = s.position(START, &c)?;
                begin = Some(start);
                revision_state(
                    v,
                    i64::from(start) - 1,
                    s.position(START, &r)?.into(),
                    s.position(END, &r)?.into(),
                )
            }
        };
        if deleted {
            return Ok((code, None));
        }
        let comments = &facts.comments[job.story];
        let text = s.content(&r)?;
        let commented = !comments.is_empty() && {
            let lo = s.position(START, &r)?;
            let hi = s.position(END, &r)?;
            comments.iter().any(|&(from, to)| from < hi && to > lo)
        };
        let cause = if comments.contains(&(0, i32::MAX)) {
            Some(HeldBy::Unplaced)
        } else {
            seen(commented, &text, held)
        };
        let at = match (job.story, begin) {
            // In a single story field order already is document order. The
            // placement search also measured the caret in these units.
            (0, _) if ordinal && facts.body_only() => job.index,
            (0, Some(start)) => start,
            (0, None) => s.position(START, &c)?,
            _ => job.at,
        };
        let row = DocField {
            id: job.id(),
            at: at.into(),
            new_note: false,
            note: job.note as u32,
            code: code.clone(),
            text,
            fixed: false,
            held: unreadable || cause.is_some(),
            cause,
        };
        Ok((code, Some(row)))
    })?;
    let codes: Vec<_> = rows.iter().map(|(code, _)| code.as_str()).collect();
    let asked = before_others(&jobs, &codes);
    let inside = s.many(asked.len(), |s, i| {
        let at = asked[i];
        if rows[at].1.as_ref().is_none_or(|row| row.held) {
            return Ok(None);
        }
        let holds = || {
            let end = s.position(END, &prop(b"2475", &jobs[at].object(&b.doc()?)?)?)?;
            held_inside(&jobs, &codes, at, |other| {
                let code = prop(b"2469", &jobs[other].object(&b.doc()?)?)?;
                Ok(s.position(START, &code)? < end)
            })
        };
        // A citation Word cannot look into must not be overwritten.
        optional(holds(), Some(None))
    })?;
    let mut rows: Vec<_> = rows.into_iter().map(|(_, row)| row).collect();
    for (at, found) in asked.into_iter().zip(inside) {
        if let (Some(cause), Some(row)) = (found, &mut rows[at]) {
            row.held = true;
            row.cause = cause;
        }
    }
    Ok(rows.into_iter().flatten().collect())
}

/// What Word's answers about a citation's own text say it holds.
fn seen(commented: bool, text: &str, revised: bool) -> Option<HeldBy> {
    if commented {
        Some(HeldBy::Comment)
    } else if text.contains('\u{1}') {
        Some(HeldBy::Picture)
    } else if text.contains('\u{2}') {
        Some(HeldBy::Note)
    } else {
        revised.then_some(HeldBy::Revision)
    }
}

/// Word lists a field inside a citation right after it, and a link is such a
/// field. So only a citation followed by another kind of field can hold one.
fn before_others(jobs: &[Field], codes: &[&str]) -> Vec<usize> {
    (1..codes.len())
        .filter(|&i| is_citation(codes[i - 1]) && !is_citation(codes[i]) && jobs[i - 1].beside(&jobs[i]))
        .map(|i| i - 1)
        .collect()
}

/// Whether the citation at `at` has a field of the person's inside, which new
/// text would take away, and what it is.
fn held_inside(
    jobs: &[Field],
    codes: &[&str],
    at: usize,
    within: impl Fn(usize) -> Result<bool>,
) -> Result<Option<Option<HeldBy>>> {
    let mut found = None;
    for other in at + 1..codes.len() {
        if is_citation(codes[other]) || !jobs[at].beside(&jobs[other]) || !within(other)? {
            break;
        }
        if codes[other].trim_start().to_ascii_uppercase().starts_with("HYPERLINK") {
            return Ok(Some(Some(HeldBy::Link)));
        }
        found = Some(None);
    }
    Ok(found)
}

pub(super) struct Reading {
    bound: Bound,
    facts: Survey,
    fields: Vec<DocField>,
}

impl Survey {
    // A field can move from one worker's part to another while Word is
    // answering. Discard every row, including a now-invalid field index.
    fn finish(self, after: Self, rows: Result<Vec<DocField>>, typing: bool) -> Result<Option<(Self, Vec<DocField>)>> {
        match rows {
            Err(error) if !matches!(error, Problem::Word(_)) => Err(error),
            _ if !self.same_fields(&after, typing) => Ok(None),
            rows => Ok(Some((self, rows?))),
        }
    }
}

impl Word {
    fn read_bound<T: Send + 'static>(
        &self,
        width: usize,
        work: impl FnOnce(&Sender, &Bound) -> Result<T> + Send + 'static,
    ) -> Result<(Bound, T)> {
        let (path, title) = (self.expected_path.clone(), self.expected_title.clone());
        let previous = self.bound.clone();
        run(width, move |s| {
            let bound = Bound::active(s, &path, &title)?;
            if let Some(previous) = previous {
                previous.check(&bound)?;
            }
            let result = work(s, &bound)?;
            bound.check(&Bound::active(s, &path, &title)?)?;
            Ok((bound, result))
        })
    }

    fn reading(&self, width: usize) -> Result<Reading> {
        let typing = self.typing();
        let ordinal = self.preceding_fields.is_some() && self.body_point().is_some();
        let (bound, (facts, fields)) = self.read_bound(width, move |s, b| {
            let attempt = |s: &Sender| {
                let before = survey(s, b)?;
                let rows = fields(s, b, &before, ordinal);
                before.finish(survey(s, b)?, rows, typing)
            };
            if let Some(ready) = attempt(s)? {
                return Ok(ready);
            }
            // One ordered retry on the same document, within the same deadline.
            attempt(&s.ordered()?)?.ok_or(Problem::Changed)
        })?;
        Ok(Reading { bound, facts, fields })
    }

    pub(super) fn interrupted(&mut self) -> Result<bool> {
        let (bound, pending) = self.read_bound(1, |s, b| {
            let d = b.doc()?;
            for i in 1..=s.count(b"w112", &d)? {
                if s.shown(b"pnam", &item(b"w112", i, &d)?)? == "IBIS_WRITING" {
                    return Ok(true);
                }
            }
            Ok(false)
        })?;
        self.bound = Some(bound);
        Ok(pending)
    }

    pub(crate) fn read_ahead(&mut self, with_app: bool) -> Result<()> {
        self.bound = Some(self.read_bound(1, |_, _| Ok(()))?.0);
        self.offered = with_app;
        self.baseline()
    }

    pub(in crate::word) fn baseline(&mut self) -> Result<()> {
        self.capture(false)
    }

    pub(in crate::word) fn offer(&mut self) -> Result<Offer> {
        let ahead = self.reading(16)?;
        let snapshot = ahead
            .facts
            .clone()
            .snapshot(ahead.bound.name.clone(), ahead.fields.clone());
        // Only a body insertion can reuse the ordinal field index.
        if self.body_point().is_some() {
            self.ahead = Some(ahead);
        }
        Ok(Offer {
            here: self.here(&snapshot).ok().flatten(),
            style: snapshot.style(ibis_engine::FieldsApp::Word),
            undo: self.settings().and_then(|path| snapshot.undo_offer(&path)),
        })
    }

    fn here(&self, snapshot: &Snapshot) -> Result<Option<ibis_engine::Asked>> {
        let Some(id) = self.selected_citation(snapshot)? else {
            return Ok(None);
        };
        let field = snapshot
            .fields
            .iter()
            .find(|field| field.id == id)
            .ok_or(Problem::Changed)?;
        snapshot
            .asked(ibis_engine::FieldsApp::Word, field)
            .map(Some)
            .ok_or(Problem::Selection)
    }

    fn cursor(&self) -> Result<WordCursor> {
        Ok(WordCursor {
            point: self.point()?,
            left: self.left.clone(),
            start: self.selection.as_ref().ok_or(Problem::Selection)?.0.start,
            length: self.story_length.ok_or(Problem::Changed)?,
        })
    }

    pub(in crate::word) fn at_return(&mut self) -> Result<Option<ibis_engine::Asked>> {
        self.capture_return(Self::baseline)
    }

    fn capture_return(&mut self, capture: impl FnOnce(&mut Self) -> Result<()>) -> Result<Option<ibis_engine::Asked>> {
        let base = self.cursor()?;
        capture(self)?;
        let place = base.resolve(self.cursor()?)?;
        // A body-only preview may have used field ordinals rather than
        // character offsets. A correction needs a fresh field identity.
        if place.point.enclosing != 0 {
            self.ahead = None;
            let snapshot = self.read()?;
            return self.here(&snapshot);
        }
        let (selection, at) = self.selection.as_mut().ok_or(Problem::Changed)?;
        selection.start = place.start;
        selection.end = place.point.position;
        at.preceding = place.point.before;
        self.preceding_fields = Some(place.point.prior);
        self.left = place.left;
        Ok(None)
    }

    fn typing(&self) -> bool {
        self.pinned || self.offered && self.selection.as_ref().is_some_and(|(s, _)| s.enclosing == 0)
    }

    pub(super) fn snapshot(&mut self) -> Result<Snapshot> {
        let reading = if let Some(ahead) = self.ahead.take() {
            let fresh = self.read_bound(16, survey)?.1;
            let typing = self.typing();
            if !ahead.facts.same_fields(&fresh, typing)
                || (!self.story.is_empty() && ahead.facts.anchor(&self.story) != fresh.anchor(&self.story))
            {
                return Err(Problem::Changed);
            }
            if ahead.facts.can_reuse() && fresh == ahead.facts {
                ahead
            } else {
                let current = self.reading(16)?;
                if !current.facts.same_fields(&ahead.facts, typing)
                    || current.fields.len() != ahead.fields.len()
                    || current.fields.iter().zip(&ahead.fields).any(|(now, old)| {
                        if typing {
                            let mut shifted = old.clone();
                            shifted.at = now.at;
                            now != &shifted
                        } else {
                            now != old
                        }
                    })
                {
                    return Err(Problem::Changed);
                }
                current
            }
        } else {
            self.reading(16)?
        };
        self.bound = Some(reading.bound.clone());
        self.unplaced_comment |= reading.fields.iter().any(|f| {
            let story = if f.id.starts_with('n') {
                1
            } else if f.id.starts_with('e') {
                2
            } else {
                0
            };
            f.held && reading.facts.comments[story].contains(&(0, i32::MAX))
        });
        self.last = self.opening.as_ref().map(|_| reading.facts.clone());
        Ok(reading.facts.snapshot(reading.bound.name, reading.fields))
    }

    // The survey includes story text, note positions, counts and preferences.
    // A code-only edit need not change any of them. Check those codes too.
    pub(super) fn confirm_insertion(&self, snapshot: &Snapshot) -> Result<bool> {
        let Some(last) = &self.last else {
            return Ok(false);
        };
        if !last.can_reuse() || !last.body_only() || snapshot.fields.len() != last.fields as usize {
            return Ok(false);
        }
        let codes: Vec<_> = snapshot.fields.iter().map(|row| row.code.clone()).collect();
        let (_, facts) = self.read_bound(16, move |s, b| {
            s.many(codes.len(), |s, i| {
                let code = prop(b"2469", &item(FIELD, i as i32 + 1, &b.doc()?)?)?;
                if s.content(&code)? != codes[i] {
                    return Err(Problem::Changed);
                }
                Ok(())
            })?;
            survey(s, b)
        })?;
        if !last.same_fields(&facts, self.typing()) {
            return Err(Problem::Changed);
        }
        // A changed story can also mean a result was edited. Re-read
        // the fields so the caller can compare their text before writing.
        Ok(&facts == last || snapshot.fields.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn returned_place(old: &str, current: &str) -> Result<i64> {
        use super::super::moves::{RECORD as r, UNIT as u};
        let mut word = Word::front(None, None)?;
        word.offered = true;
        let reply = |raw: &str| raw.replace('|', u).replace(';', r);
        word.remember(reply(old))?;
        word.capture_return(|w| {
            if current.is_empty() {
                return Err(Problem::Switched);
            }
            w.remember(reply(current))
        })?;
        Ok(word.point()?.position)
    }

    #[test]
    fn word_return_after_pearl_review_cites_moor_on_the_second_line() {
        for preview in [
            "T|;D|99;O|0;F|0|80|86|Pearl;E|1;S|82|82|;",
            "T|;D|99;O|1;E|0;S|86|86|Pearl;",
        ] {
            assert_eq!(returned_place(preview, "T|;D|99;O|1;E|0;S|92|92|Line2;"), Ok(92));
        }
    }

    #[test]
    fn word_return_after_hiding_a_staged_gale_uses_the_start_even_without_a_new_reader() {
        let end = "T|;D|5;O|0;E|0;S|4|4|Wind;";
        assert_eq!(returned_place(end, "T|;D|5;O|0;E|0;S|0|0|;"), Ok(0));
        assert_eq!(returned_place(end, "T|;D|8;O|0;E|0;S|3|3|abc;"), Err(Problem::Changed));
        assert_eq!(returned_place(end, ""), Err(Problem::Switched));
    }

    #[test]
    fn word_return_typing_and_replacing_a_selection_keep_the_original_edge() {
        let typed = "T|;D|34;O|0;E|0;S|33|33|A wave rose. abcdefghijklmnopqrst;";
        assert_eq!(returned_place("T|;D|14;O|0;E|0;S|13|13|A wave rose. ;", typed), Ok(13));
        assert_eq!(
            returned_place("T|;D|18;O|0;E|0;L|A wave rose. ;S|13|17|A wave rose. Wind;", typed),
            Ok(13)
        );
    }

    #[test]
    fn comment_places_belong_to_one_story_even_in_a_paper_with_notes() {
        assert!(!COMMENTS.contains("«event"));
        assert_eq!(anchors("").unwrap(), [vec![], vec![], vec![]]);
        let seen = anchors("0 3 6\n2 8 10\n1 0 2147483647").unwrap();
        assert_eq!(seen, [vec![(3, 6)], vec![(0, i32::MAX)], vec![(8, 10)]]);
        assert!(anchors("unknown").unwrap().iter().all(|v| v == &[(0, i32::MAX)]));
    }

    #[test]
    fn file_and_window_spelling_keep_case_and_accents_but_accept_both_unicode_forms() {
        assert!(same_spelling("Café.docx – Word", "Cafe\u{301}.docx – Word"));
        assert!(!same_spelling("Café.docx – Word", "Café.docx:2 – Word"));
        assert!(same_spelling("Disk:Café.docx", "Disk:Cafe\u{301}.docx"));
        assert!(!same_spelling("Disk:Café.docx", "Disk:Cafe.docx"));
        assert!(!same_spelling("Disk:Café.docx", "Disk:café.docx"));
    }

    #[test]
    fn unrelated_document_properties_need_no_text_value() {
        assert_eq!(
            preference("Template date".into(), || panic!("unrelated property read")),
            Ok(None)
        );
        assert_eq!(
            preference("ZOTERO_PREF_1".into(), || Err(Problem::Changed)),
            Err(Problem::Changed)
        );
        assert_eq!(
            preference("ZOTERO_PREF_2".into(), || Ok("style".into())),
            Ok(Some(("ZOTERO_PREF_2".into(), "style".into())))
        );
    }

    #[test]
    fn only_an_unchanged_survey_keeps_the_field_rows() {
        let before = Survey {
            fields: 2,
            notes: [vec![(42, 1)], vec![(88, 0)]],
            tracked: true,
            revisions: [Some(0), Some(2), Some(0)],
            comments: anchors("0 12 15\n1 21 22\n2 4 9\n").unwrap(),
            stories: ["ab".into(), "foot".into(), "end".into()],
            properties: vec![("ZOTERO_PREF_1".into(), "style".into())],
        };
        let finish = |after| before.clone().finish(after, Ok(vec![]), false).unwrap();
        assert!(finish(before.clone()).is_some());
        let changes: &[fn(&mut Survey)] = &[
            |s| s.fields += 1,
            |s| s.notes[0][0].0 += 1,
            |s| s.notes[1][0].1 += 1,
            |s| s.tracked = false,
            |s| s.comments[0][0].0 += 1,
            |s| s.comments[1].clear(),
            |s| s.comments[2].clear(),
            |s| s.revisions[1] = Some(3),
            |s| s.revisions[0] = None,
            |s| s.stories[0] = "ba".into(),
            |s| s.stories[1].clear(),
            |s| s.stories[2].clear(),
            |s| s.properties[0].1.clear(),
        ];
        for change in changes {
            let mut after = before.clone();
            change(&mut after);
            assert!(finish(after).is_none());
        }
        let missing = Err(Problem::Word(Some(-1728)));
        assert!(
            before
                .clone()
                .finish(Survey::default(), missing, false)
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            before.finish(Survey::default(), Err(Problem::Automation), false),
            Err(Problem::Automation)
        ));
    }

    #[test]
    fn word_typing_during_the_field_read_does_not_discard_a_stable_index() {
        let before = Survey {
            fields: 1,
            notes: [vec![(7, 1)], vec![]],
            ..Survey::default()
        };
        let mut now = before.clone();
        now.stories[0] = "typed".into();
        now.notes[0][0].0 += 5;
        assert!(!before.same_fields(&now, false));
        assert!(before.same_fields(&now, true));
        now.notes[0][0].1 += 1;
        assert!(!before.same_fields(&now, true));
    }

    #[test]
    fn unchanged_text_and_counts_cannot_rule_out_a_newly_held_note() {
        let mut facts = Survey {
            fields: 1,
            notes: [vec![(42, 1)], vec![(88, 1)]],
            revisions: [Some(0); 3],
            ..Survey::default()
        };
        assert!(facts.can_reuse());
        for story in 0..3 {
            facts.revisions[story] = Some(1);
            assert!(!facts.can_reuse());
            facts.revisions[story] = None;
            assert!(!facts.can_reuse());
            facts.revisions[story] = Some(0);
        }
        // The same single tracked insertion can cover all or part of the result.
        assert_eq!(revision_state(&[(1, 16, 22)], 9, 16, 22), (false, false));
        assert_eq!(revision_state(&[(1, 17, 22)], 9, 16, 22), (false, true));
    }

    #[test]
    fn everything_on_the_shared_list_holds_a_citation() {
        let mut list: std::collections::BTreeMap<String, serde_json::Value> =
            serde_json::from_str(include_str!("../../../../../../fixtures/held.json")).unwrap();
        list.remove("about").unwrap();
        for (name, _) in list {
            let cause: HeldBy = serde_json::from_value(name.as_str().into()).unwrap();
            let found = match cause {
                HeldBy::Comment => seen(true, "(Vale)", false),
                HeldBy::Picture => seen(false, "(\u{1}Vale)", false),
                HeldBy::Note => seen(false, "(Vale\u{2})", false),
                HeldBy::Revision => seen(false, "(Vale)", true),
                HeldBy::Link => {
                    let field = |index| Field {
                        story: 0,
                        note: 0,
                        index,
                        at: 0,
                    };
                    let codes = [
                        " ADDIN ZOTERO_BIBL {} CSL_BIBLIOGRAPHY ",
                        " HYPERLINK \"https://example.org\" ",
                    ];
                    held_inside(&[field(1), field(2)], &codes, 0, |_| Ok(true))
                        .unwrap()
                        .unwrap()
                }
                HeldBy::Unplaced => panic!("no person puts that there"),
            };
            assert_eq!(found, Some(cause), "{name}");
        }
    }

    #[test]
    fn a_field_inside_a_citation_holds_it_and_a_link_says_so() {
        let cite = " ADDIN ZOTERO_ITEM CSL_CITATION {} ";
        let link = " HYPERLINK \"https://example.org\" ";
        let place = |note, index| Field {
            story: note as usize,
            note,
            index,
            at: 0,
        };
        let jobs: Vec<_> = (1..=5).map(|i| place(0, i)).chain([place(1, 1)]).collect();
        // The first holds a page number and a link, the second stands before a link of the text.
        let codes = [cite, " PAGE ", link, cite, link, link];
        assert_eq!(before_others(&jobs, &codes), [0, 3]);
        assert_eq!(
            held_inside(&jobs, &codes, 0, |_| Ok(true)),
            Ok(Some(Some(HeldBy::Link)))
        );
        assert_eq!(held_inside(&jobs, &codes, 0, |i| Ok(i == 1)), Ok(Some(None)));
        assert_eq!(held_inside(&jobs, &codes, 3, |_| Ok(false)), Ok(None));
        // A link to a citation's bookmark is no citation. One in a note is not in the text before it.
        let named = " HYPERLINK \\l \"ZOTERO_BREF_invented\" ";
        assert_eq!(before_others(&jobs[4..], &[cite, named]), Vec::<usize>::new());
        assert_eq!(before_others(&jobs[..2], &[cite, named]), [0]);
    }

    #[test]
    fn a_matching_name_alone_does_not_bind_a_read() {
        let original = Bound {
            pid: 42,
            name: "Draft.docx".into(),
            file: "Disk:Papers:Draft.docx".into(),
            window: "missing value".into(),
        };
        assert_eq!(original.check(&original), Ok(()));
        for active in [
            Bound {
                file: "Disk:Other:Draft.docx".into(),
                ..original.clone()
            },
            Bound {
                window: "3".into(),
                ..original.clone()
            },
            Bound {
                pid: 43,
                ..original.clone()
            },
        ] {
            assert_eq!(original.check(&active), Err(Problem::Switched));
        }
    }

    #[test]
    fn unreadable_ranges_hold_only_the_affected_field() {
        let held = (false, true);
        assert_eq!(optional(Err(Problem::Word(Some(-1700))), held), Ok(held));
        assert_eq!(optional(Ok((false, false)), held), Ok((false, false)));
        assert_eq!(optional(Err(Problem::ReadTimedOut), held), Err(Problem::ReadTimedOut));
    }

    #[test]
    fn snapshot_counts_notes_without_fields_and_joins_preferences() {
        let mut facts = Survey::default();
        facts.notes[1].push((42, 0));
        facts.properties.push(("ZOTERO_PREF_2".into(), "b".into()));
        facts.properties.push(("ZOTERO_PREF_1".into(), "a".into()));
        let field = DocField {
            id: "b1".into(),
            code: " ADDIN ZOTERO_ITEM CSL_CITATION {\"title\":\"A\u{1e}B\"} ".into(),
            text: "Vale\u{1f}Fen\u{1e}May".into(),
            ..Default::default()
        };
        let snapshot = facts.snapshot("Paper".into(), vec![field.clone()]);
        assert_eq!(snapshot.fields, [field]);
        assert_eq!(snapshot.notes, 1);
        assert_eq!(snapshot.prefs.as_deref(), Some("ab"));
    }

    #[test]
    #[ignore = "reads the front Word document"]
    fn compare_word_readings() {
        let word = Word::front(None, None).unwrap();
        let timed = |width| {
            let start = std::time::Instant::now();
            let r = word.reading(width).unwrap();
            eprintln!("{width} sender(s): {:?}", start.elapsed());
            r
        };
        let a = timed(1);
        let b = timed(16);
        // Keep document contents out of the test log, including on failure.
        assert!(a.bound == b.bound && a.facts == b.facts && a.fields == b.fields);
    }
}

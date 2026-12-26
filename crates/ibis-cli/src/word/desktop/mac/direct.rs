//! Word's four-byte names come from its scripting dictionary.
mod undo;
use super::apple_events::*;
use super::{
    DocField, Problem, ScriptKind, Snapshot, Word, WordParagraph, WordPlacement, WordSelection, WordStep,
    revision_state,
};
pub(super) use undo::Recording;
type Key = &'static [u8; 4];
const FIELD: Key = b"w170";
const AUTO_TEXT_LIST: u32 = 0x02470059;
const ADDIN: u32 = 0x02470051;
const EMPTY_LIST: &str = " AUTOTEXTLIST  ";
const NOTES: [Key; 2] = [b"w156", b"w157"];
const MAIN: u32 = 0x02300001;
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
    fn story(&self, d: &Desc, index: usize) -> Result<Desc> {
        self.event(
            b"sWRD",
            b"WGSr",
            &[(b"----", d), (b"wSrT", &choice(MAIN + index as u32))],
        )?
        .ok_or(Problem::Changed)
    }
    fn set(&self, key: Key, obj: &Desc, v: &Desc) -> Result<()> {
        self.event(b"core", b"setd", &[(b"----", &prop(key, obj)?), (b"data", v)])
            .map(drop)
    }
    /// The full name of the document in front.
    fn front(&self) -> Result<String> {
        self.shown(b"1501", &prop(b"1003", &app())?)
    }
}

#[derive(Clone)]
pub(super) struct Bound {
    pid: i32,
    pub(super) name: String,
    pub(super) file: String,
    pub(super) path: String,
    title: String,
}
impl Bound {
    fn doc(&self) -> Result<Desc> {
        spec(b"docu", b"name", &string(&self.name), &app())
    }
    fn selection(&self) -> Result<Desc> {
        // The document's own cursor, whichever document is in front.
        prop(b"sele", &prop(b"1004", &self.doc()?)?)
    }
    fn check_path(&self, s: &Sender, d: &Desc) -> Result<()> {
        self.check_file(&s.shown(b"1501", d)?)
    }
    fn check_file(&self, path: &str) -> Result<()> {
        if path != self.file {
            return Err(Problem::Switched);
        }
        if !self.path.is_empty() && path != self.path && hfs(&self.path).as_deref() != Some(path) {
            return Err(Problem::NoDocument);
        }
        Ok(())
    }
    fn check(&self, s: &Sender) -> Result<()> {
        if s.shown(b"pnam", &prop(b"1003", &app())?)? != self.name || s.front()? != self.file {
            return Err(Problem::Switched);
        }
        if !self.title.is_empty() && s.shown(b"pnam", &prop(b"1004", &app())?)? != self.title {
            return Err(Problem::Changed);
        }
        self.check_path(s, &self.doc()?)
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
struct Survey {
    fields: i32,
    notes: [Vec<(i32, i32)>; 2],
    tracked: bool,
    revisions: [i32; 3],
    stories: [String; 3],
    properties: Vec<(String, String)>,
}
impl Survey {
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
    let n = s.count(REVISION, r)?;
    if n < 0 {
        return Err(Problem::Word(Some(-1700)));
    }
    (1..=n).map(|i| revision(s, r, i)).collect()
}

fn budget(n: i32, fields: i32) -> i32 {
    if n < 0 || n > fields { -1 } else { n }
}
fn survey(s: &Sender, b: &Bound) -> Result<Survey> {
    let d = b.doc()?;
    let mut facts = Survey {
        fields: s.count(FIELD, &d)?,
        tracked: s.flag(b"1410", &d)?,
        ..Survey::default()
    };
    facts.stories[0] = s.shown(CONTENT, &prop(TEXT, &d)?)?;
    for (index, key) in NOTES.into_iter().enumerate() {
        let n = s.count(key, &d)?;
        facts.notes[index] = s.many(n.try_into().map_err(|_| Problem::Changed)?, |s, j| {
            let note = item(key, j as i32 + 1, &b.doc()?)?;
            Ok((
                s.position(START, &prop(b"2342", &note)?)?,
                s.count(FIELD, &prop(TEXT, &note)?)?,
            ))
        })?;
        if n > 0 {
            facts.stories[index + 1] = s.shown(CONTENT, &s.story(&d, index + 1)?)?;
        }
    }
    for (i, total) in [facts.fields, facts.notes[0].len() as i32, facts.notes[1].len() as i32]
        .into_iter()
        .enumerate()
    {
        if total > 0 {
            facts.revisions[i] = optional(
                (|| {
                    let r = s.story(&d, i)?;
                    let n = s.count(REVISION, &r)?;
                    if n <= 0 {
                        return Ok(n);
                    }
                    Ok(budget(n, s.count(FIELD, &r)?))
                })(),
                -1,
            )?;
        }
    }
    let n = s.count(PROPERTIES, &d)?;
    facts.properties = s.many(n.try_into().map_err(|_| Problem::Changed)?, |s, i| {
        let p = item(PROPERTIES, i as i32 + 1, &b.doc()?)?;
        Ok((s.shown(b"pnam", &p)?, s.shown(b"DPVu", &p)?))
    })?;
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
fn fields(s: &Sender, b: &Bound, facts: &Survey) -> Result<Vec<DocField>> {
    // None asks for the slower per-field check in this story only.
    let mut plans = [None, None, None];
    for (i, n) in facts.revisions.into_iter().enumerate() {
        if n >= 0 {
            let changes = s.many(n as usize, |s, j| revision(s, &s.story(&b.doc()?, i)?, j as i32 + 1));
            plans[i] = optional(changes.map(Some), None)?;
        }
    }
    let jobs = jobs(facts);
    let rows = s.many(jobs.len(), |s, i| {
        let job = jobs[i];
        let f = job.object(&b.doc()?)?;
        let c = prop(b"2469", &f)?;
        let code = s.shown(CONTENT, &c)?;
        if !code.to_ascii_uppercase().contains("ZOTERO_") {
            return Ok(None);
        }
        let r = prop(b"2475", &f)?;
        let mut begin = None;
        let (deleted, held) = match &plans[job.story] {
            None => optional(range_state(s, &c, &r), (false, true))?,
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
            return Ok(None);
        }
        let at = match (job.story, begin) {
            (0, Some(start)) => start,
            (0, None) => s.position(START, &c)?,
            _ => job.at,
        };
        Ok(Some(DocField {
            id: job.id(),
            at: at.into(),
            note: job.note as u32,
            code,
            text: s.shown(CONTENT, &r)?,
            fixed: false,
            held,
        }))
    })?;
    Ok(rows.into_iter().flatten().collect())
}

pub(super) struct Reading {
    bound: Bound,
    facts: Survey,
    fields: Vec<DocField>,
}
impl Word {
    pub(super) fn binding(&self) -> Result<Bound> {
        self.bound.clone().ok_or(Problem::NoDocument)
    }

    fn read_bound<T: Send + 'static>(
        &self,
        width: usize,
        read: impl FnOnce(&Sender, Bound) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (path, title) = (self.expected_path.clone(), self.expected_title.clone());
        let previous = self.bound.clone();
        run(previous.as_ref().map(|b| b.pid), ScriptKind::Read, width, move |s| {
            if s.count(b"docu", &app())? == 0 {
                return Err(Problem::NoDocument);
            }
            let bound = match previous {
                Some(bound) => bound,
                None => Bound {
                    pid: s.pid(),
                    file: s.front()?,
                    name: s.shown(b"pnam", &prop(b"1003", &app())?)?,
                    path,
                    title,
                },
            };
            bound.check(s)?;
            read(s, bound)
        })
    }

    fn reading(&self, width: usize, retry: bool) -> Result<Reading> {
        self.read_bound(width, move |s, bound| {
            let mut before = survey(s, &bound)?;
            let mut rows = fields(s, &bound, &before);
            if let Err(error) = &rows
                && !matches!(error, Problem::Word(_))
            {
                return Err(error.clone());
            }
            let after = survey(s, &bound)?;
            bound.check(s)?;
            if before != after {
                if !retry {
                    return Err(Problem::Changed);
                }
                // Keep the original binding and deadline when somebody types.
                let ordered = s.ordered()?;
                before = survey(&ordered, &bound)?;
                rows = fields(&ordered, &bound, &before);
                if before != survey(&ordered, &bound)? {
                    return Err(Problem::Changed);
                }
                bound.check(&ordered)?;
            }
            Ok(Reading {
                bound,
                facts: before,
                fields: rows?,
            })
        })
    }
    pub(crate) fn read_ahead(&mut self) {
        self.ahead = self.reading(16, true).ok();
    }
    pub(super) fn snapshot(&mut self) -> Result<Snapshot> {
        let ahead = self.ahead.take();
        let prefetch = ahead.is_some();
        let mut reading = match ahead {
            Some(r) => r,
            None => self.reading(16, true)?,
        };
        self.bound = Some(reading.bound.clone());
        if prefetch && self.capture(false, true)?.as_ref() != Some(&reading.facts) {
            self.selection = None;
            reading = self.reading(16, true)?;
        }
        Ok(reading.facts.snapshot(reading.bound.name, reading.fields))
    }

    pub(super) fn track(&self, on: Option<bool>) -> Result<bool> {
        let b = self.binding()?;
        run(
            Some(b.pid),
            if on.is_some() {
                ScriptKind::Change
            } else {
                ScriptKind::Read
            },
            1,
            move |s| {
                let d = b.doc()?;
                // Restoration targets the original document even if it lost focus.
                b.check_path(s, &d)?;
                if let Some(value) = on {
                    s.set(b"1410", &d, &boolean(value))?;
                }
                let now = s.flag(b"1410", &d)?;
                if on.is_some() {
                    b.check_path(s, &d)?;
                }
                if on.is_some_and(|value| value != now) {
                    return Err(Problem::ChangeUnconfirmed);
                }
                Ok(now)
            },
        )
    }
}

impl Bound {
    fn check_editable(&self, s: &Sender) -> Result<()> {
        let d = self.doc()?;
        if s.flag(b"1556", &d)? || s.value(b"1328", &d)?.enumCodeValue() != 0x0279ffff {
            return Err(Problem::Protected);
        }
        Ok(())
    }

    fn coordinates(&self, s: &Sender) -> Result<(i32, i32)> {
        self.check(s)?;
        self.check_editable(s)?;
        let sel = self.selection()?;
        if s.value(b"1545", &sel)?.enumCodeValue() != MAIN {
            return Err(Problem::Selection);
        }
        Ok((s.position(b"2903", &sel)?, s.position(b"2905", &sel)?))
    }
}
impl Sender {
    fn range(&self, d: &Desc, start: i32, end: i32) -> Result<Desc> {
        self.event(
            b"sWRD",
            b"1430",
            &[(b"----", d), (b"5263", &number(start)), (b"5264", &number(end))],
        )?
        .ok_or(Problem::Changed)
    }
    fn paragraph(&self, d: &Desc, pos: i32) -> Result<Desc> {
        item(b"cpar", 1, &self.range(d, pos, pos)?)
    }
    fn paragraph_data(&self, p: &Desc) -> Result<WordParagraph> {
        let level = self.value(b"1965", p)?.enumCodeValue();
        let depth = if (0x029d0001..=0x029d0009).contains(&level) {
            level as u8
        } else {
            0
        };
        Ok(WordParagraph {
            outline_level: Some(depth),
            style: optional(self.shown(b"1695", p), String::new())?,
            text: self.shown(CONTENT, &prop(TEXT, p)?)?,
        })
    }
    fn raised(&self, r: &Desc, caret: i32) -> Result<bool> {
        let n = self.count(FIELD, r)?;
        if n <= 0 {
            return Ok(false);
        }
        let f = item(FIELD, n, r)?;
        if !self
            .shown(CONTENT, &prop(b"2469", &f)?)?
            .to_ascii_uppercase()
            .contains("ZOTERO_ITEM")
        {
            return Ok(false);
        }
        let result = prop(b"2475", &f)?;
        let end = self.position(END, &result)?;
        if caret < end || caret > end + 1 {
            return Ok(false);
        }
        self.flag(b"2115", &prop(b"wFnO", &result)?)
    }
}
impl Word {
    fn capture(&mut self, bibliography: bool, with_text: bool) -> Result<Option<Survey>> {
        self.check_foreground()?;
        let b = self.binding()?;
        let (selection, facts) = run(Some(b.pid), ScriptKind::Read, 16, move |s| {
            let (start, end) = b.coordinates(s)?;
            let d = b.doc()?;
            let p = s.paragraph(&d, end)?;
            let r = prop(TEXT, &p)?;
            let lo = s.position(START, &r)?;
            let hi = s.position(END, &r)?;
            let before = s.range(&d, lo, end)?;
            let mut preceding = s.shown(CONTENT, &before)?;
            if optional(s.raised(&before, end), false)? {
                preceding.push('\u{2}');
            }
            let mut at = WordPlacement {
                selection: if start == end {
                    WordSelection::Caret
                } else {
                    WordSelection::Range
                },
                paragraph: s.paragraph_data(&p)?,
                previous: if lo > 0 {
                    Some(s.paragraph_data(&s.paragraph(&d, lo - 1)?)?)
                } else {
                    None
                },
                next: if hi < s.position(END, &prop(TEXT, &d)?)? {
                    Some(s.paragraph_data(&s.paragraph(&d, hi)?)?)
                } else {
                    None
                },
                outline: Vec::new(),
                preceding,
            };
            if bibliography {
                let n = s.count(b"cpar", &d)?;
                at.outline = s
                    .many(n.try_into().map_err(|_| Problem::Changed)?, |s, i| {
                        let p = item(b"cpar", i as i32 + 1, &b.doc()?)?;
                        if s.value(b"1965", &p)?.enumCodeValue() == 0x029d000a {
                            return Ok(None);
                        }
                        s.paragraph_data(&p).map(Some)
                    })?
                    .into_iter()
                    .flatten()
                    .collect();
            }
            let facts = with_text.then(|| survey(s, &b)).transpose()?;
            b.check(s)?;
            Ok(((start, end, at), facts))
        })?;
        self.selection = Some(selection);
        Ok(facts)
    }
    pub(super) fn place(&mut self, bibliography: bool) -> Result<()> {
        if self.selection.is_none() || bibliography {
            self.capture(bibliography, false)?;
        }
        Ok(())
    }
}

fn at_caret(p: i32, local: i32, global: i32) -> bool {
    local == global && p.checked_add(1) == Some(local)
}

fn new_note(counts: (i32, i32), p: i32, reference: i32, fields: i32, text: &str, adjacent: &[String]) -> bool {
    let (before, now) = counts;
    before >= 0
        && before.checked_add(1) == Some(now)
        && reference == p
        && fields == 0
        && !adjacent.iter().any(|old| old == text)
}

fn advance(p: i32, text: &str) -> Result<i32> {
    let units = i32::try_from(text.encode_utf16().count()).map_err(|_| Problem::Changed)?;
    p.checked_add(units).ok_or(Problem::Changed)
}

impl Sender {
    fn make_field(&self, at: &Desc) -> Result<()> {
        // A field born as ADDIN has no result. Word writes behind it.
        self.event(
            b"sWRD",
            b"2492",
            &[
                (b"w122", at),
                (b"wFtP", &choice(AUTO_TEXT_LIST)),
                (b"2477", &string("")),
                (b"wPrF", &boolean(false)),
            ],
        )
        .map(drop)
    }

    fn set_placeholder(&self, field: &Desc, code: &str) -> Result<Desc> {
        let c = prop(b"2469", field)?;
        let result = prop(b"2475", field)?;
        let check = |kind, expected: &str| {
            if self.value(b"wFtP", field)?.enumCodeValue() != kind
                || !self.shown(CONTENT, &result)?.is_empty()
                || self.shown(CONTENT, &c)? != expected
            {
                return Err(Problem::ChangeUnconfirmed);
            }
            Ok(())
        };
        check(AUTO_TEXT_LIST, EMPTY_LIST)?;
        self.set(CONTENT, &c, &string(code))?;
        check(ADDIN, code)?;
        Ok(result)
    }

    fn select_point(&self, d: &Desc, p: i32) -> Result<()> {
        self.event(b"misc", b"slct", &[(b"----", &self.range(d, p, p)?)])
            .map(drop)
    }

    fn insert_text(&self, d: &Desc, p: i32, text: &str) -> Result<i32> {
        let end = advance(p, text)?;
        if !text.is_empty() {
            self.event(
                b"sWRD",
                b"wITR",
                &[(b"5418", &string(text)), (b"insh", &self.range(d, p, p)?)],
            )?;
        }
        Ok(end)
    }

    fn insert_paragraph(&self, d: &Desc, p: i32) -> Result<i32> {
        self.event(b"sWRD", b"wIPg", &[(b"insh", &self.range(d, p, p)?)])?;
        advance(p, "\r")
    }

    fn style(&self, p: &Desc, id: i16) -> Result<()> {
        if !(-10..=-1).contains(&id) {
            return Err(Problem::Engine);
        }
        self.set(b"1695", p, &choice(0x02470000 | u32::from(id as u16)))
    }

    fn insert(&self, b: &Bound, d: &Desc, p: i32, code: &str, footnote: bool) -> Result<(String, Desc)> {
        let point = self.range(d, p, p)?;
        let fields = self.count(FIELD, d)?;
        if footnote {
            let notes = self.count(NOTES[0], d)?;
            let left = self.count(NOTES[0], &self.range(d, 0, p)?)?;
            // A click elsewhere can leave an old, field-free note at p.
            let mut adjacent = Vec::new();
            for i in left.max(1)..=(left + 1).min(notes) {
                let note = item(NOTES[0], i, d)?;
                let at = self.position(START, &prop(b"2342", &note)?)?;
                if at == p || at == p - 1 {
                    adjacent.push(self.shown(CONTENT, &prop(TEXT, &note)?)?);
                }
            }
            // Word uses the selection and returns a note relative to the empty range.
            self.select_point(d, p)?;
            if b.coordinates(self)? != (p, p) {
                return Err(Problem::ChangeUnconfirmed);
            }
            self.event(b"core", b"crel", &[(b"kocl", &class(NOTES[0])), (b"insh", &point)])?;
            let j = self.count(NOTES[0], &self.range(d, 0, p + 1)?)?;
            let note = item(NOTES[0], j, d)?;
            let mark = prop(b"2342", &note)?;
            let body = prop(TEXT, &note)?;
            if j != left + 1
                || !new_note(
                    (notes, self.count(NOTES[0], d)?),
                    p,
                    self.position(START, &mark)?,
                    self.count(FIELD, &body)?,
                    &self.shown(CONTENT, &body)?,
                    &adjacent,
                )
            {
                return Err(Problem::ChangeUnconfirmed);
            }
            // Only the whole note replaces Word's default text. A collapsed range writes in the body.
            self.make_field(&body)?;
            if self.count(FIELD, d)? != fields || self.position(START, &mark)? != p || self.count(FIELD, &body)? != 1 {
                return Err(Problem::ChangeUnconfirmed);
            }
            self.set_placeholder(&item(FIELD, 1, &body)?, code)?;
            return Ok((format!("n{j}.1"), mark));
        }
        self.make_field(&point)?;
        let zone = self.range(d, p, self.position(END, &prop(TEXT, d)?)?)?;
        let f = item(FIELD, 1, &zone)?;
        let local = self.position(START, &prop(b"2469", &f)?)?;
        let i = self.position(b"MSix", &f)?;
        let field = item(FIELD, i, d)?;
        if self.count(FIELD, d)? != fields + 1 || !at_caret(p, local, self.position(START, &prop(b"2469", &field)?)?) {
            return Err(Problem::ChangeUnconfirmed);
        }
        Ok((format!("b{i}"), self.set_placeholder(&field, code)?))
    }
}
impl Bound {
    fn apply(&self, s: &Sender, mut pos: i32, steps: Vec<WordStep>) -> Result<String> {
        let d = self.doc()?;
        for step in steps {
            if s.front()? != self.file {
                return Err(Problem::ChangeUnconfirmed);
            }
            match step {
                WordStep::ParagraphAfter => {
                    let p = s.paragraph(&d, pos)?;
                    pos = s.insert_paragraph(&d, s.position(END, &prop(TEXT, &p)?)? - 1)?;
                }
                WordStep::ParagraphBefore { text, style } => {
                    let p = s.paragraph(&d, pos)?;
                    let start = s.position(START, &prop(TEXT, &p)?)?;
                    pos = s.insert_paragraph(&d, s.insert_text(&d, start, &text)?)?;
                    s.style(&s.paragraph(&d, start)?, style)?;
                }
                WordStep::SetStyle { id } => s.style(&s.paragraph(&d, pos)?, id)?,
                WordStep::InsertText { text } => pos = s.insert_text(&d, pos, &text)?,
                WordStep::InsertField { code, footnote } => {
                    let (id, target) = s.insert(self, &d, pos, &code, footnote)?;
                    // Failure to place the cursor must not strand a verified field.
                    if let Ok(end) = s.position(END, &target)
                        && s.front().is_ok_and(|file| file == self.file)
                    {
                        let _ = s.select_point(&d, end + i32::from(!footnote));
                    }
                    return Ok(id);
                }
            }
        }
        Err(Problem::ChangeUnconfirmed)
    }
}
impl Word {
    pub(super) fn apply(&self, start: i32, end: i32, steps: Vec<WordStep>) -> Result<String> {
        let b = self.binding()?;
        run(Some(b.pid), ScriptKind::Change, 1, move |s| {
            if s.count(b"docu", &app())? == 0 {
                return Err(Problem::NoDocument);
            }
            if b.coordinates(s)? != (start, end) || s.front()? != b.file {
                return Err(Problem::Changed);
            }
            b.apply(s, end, steps).map_err(|error| match error {
                Problem::Switched | Problem::Changed | Problem::Engine => Problem::ChangeUnconfirmed,
                other => other,
            })
        })
        .map_err(|e| match e {
            Problem::Word(_) => Problem::ChangeUnconfirmed,
            other => other,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restoration_checks_the_full_name_even_without_a_picker_path() {
        let b = Bound {
            pid: 42,
            name: "Draft.docx".into(),
            file: "Disk:Papers:Draft.docx".into(),
            path: String::new(),
            title: String::new(),
        };
        assert!(b.check_file(&b.file).is_ok());
        assert_eq!(b.check_file("Disk:Other:Draft.docx"), Err(Problem::Switched));
        assert_eq!(b.check_file("Disk:papers:Draft.docx"), Err(Problem::Switched));
    }
    #[test]
    fn a_moved_paragraph_or_a_changed_count_invalidates_the_burst() {
        let mut facts = Survey::default();
        assert!(facts == Survey::default());
        facts.fields = 1;
        assert!(facts != Survey::default());
        facts.fields = 0;
        facts.revisions[1] = 1;
        assert!(facts != Survey::default());
        facts.revisions[1] = 0;
        facts.stories[2] = "paragraph".into();
        assert!(facts != Survey::default());
    }
    #[test]
    fn unreadable_ranges_hold_only_the_affected_field() {
        let held = (false, true);
        assert_eq!(optional(Err(Problem::Word(Some(-1700))), held), Ok(held));
        assert_eq!(optional(Ok((false, false)), held), Ok((false, false)));
        assert_eq!(optional(Err(Problem::ReadTimedOut), held), Err(Problem::ReadTimedOut));
        assert_eq!(budget(3, 2), -1);
        assert_eq!(budget(2, 2), 2);
        assert_eq!(budget(-1, 2), -1);
    }
    #[test]
    fn only_the_new_footnote_can_have_its_text_replaced() {
        let adjacent = ["earlier note".into(), "next note".into()];
        let accepts = |count, at, fields, text| new_note((2, count), 4572, at, fields, text, &adjacent);
        assert!(accepts(3, 4572, 0, "No Reference"));
        assert!(accepts(3, 4572, 0, "Sin referencia"));
        assert!(!accepts(2, 4572, 0, "No Reference"));
        assert!(!accepts(4, 4572, 0, "No Reference"));
        assert!(!accepts(3, 100, 0, "No Reference"));
        assert!(!accepts(3, 4573, 0, "No Reference"));
        assert!(!accepts(3, 4572, 1, ""));
        assert!(!accepts(3, 4572, 0, "earlier note"));
        assert!(!accepts(3, 4572, 0, "next note"));
    }
    #[test]
    fn both_field_references_must_start_at_the_caret() {
        assert!(at_caret(2789, 2790, 2790));
        assert_eq!(
            crate::word::document::PLACEHOLDER,
            " ADDIN ZOTERO_ITEM CSL_CITATION {} "
        );
        assert!(!at_caret(2, 3, 4));
        assert!(!at_caret(2, 4, 4));
    }
    #[test]
    fn a_range_advances_by_word_positions() {
        assert_eq!(advance(7, ""), Ok(7));
        assert_eq!(advance(7, " "), Ok(8));
        assert_eq!(advance(7, "A🌿\r"), Ok(11));
        assert_eq!(advance(i32::MAX, " "), Err(Problem::Changed));
    }
    #[test]
    fn snapshot_counts_notes_without_fields_and_joins_preferences() {
        let mut facts = Survey::default();
        facts.notes[1].push((42, 0));
        facts.properties.push(("ZOTERO_PREF_2".into(), "b".into()));
        facts.properties.push(("ZOTERO_PREF_1".into(), "a".into()));
        let snapshot = facts.snapshot("Paper".into(), Vec::new());
        assert_eq!(snapshot.notes, 1);
        assert_eq!(snapshot.prefs.as_deref(), Some("ab"));
    }
    #[test]
    #[ignore = "reads the front Word document"]
    fn compare_word_readings() {
        let word = Word::front(None, None).unwrap();
        let timed = |width| {
            let start = std::time::Instant::now();
            let r = word.reading(width, false).unwrap();
            eprintln!("{width} sender(s): {:?}", start.elapsed());
            r
        };
        let a = timed(1);
        let b = timed(16);
        // Keep document contents out of the test log, including on failure.
        assert!(a.bound.name == b.bound.name && a.bound.file == b.bound.file);
        assert!(a.facts == b.facts && a.fields == b.fields);
    }
}

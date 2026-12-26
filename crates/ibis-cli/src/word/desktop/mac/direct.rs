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
struct Bound {
    name: String,
    file: String,
    path: String,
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
        if !self.path.is_empty() {
            let path = s.shown(b"1501", d)?;
            if path != self.path && hfs(&self.path).as_ref() != Some(&path) {
                return Err(Problem::NoDocument);
            }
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

#[derive(Default, PartialEq, Eq)]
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
    fn binding(&self) -> Result<Bound> {
        Ok(Bound {
            name: self.name.clone().ok_or(Problem::NoDocument)?,
            file: self.file.clone().ok_or(Problem::NoDocument)?,
            path: self.expected_path.clone(),
            title: self.expected_title.clone(),
        })
    }

    fn reading(&self, width: usize, retry: bool) -> Result<Reading> {
        let (path, title) = (self.expected_path.clone(), self.expected_title.clone());
        let previous = self.binding().ok();
        run(ScriptKind::Read, width, move |s| {
            if s.count(b"docu", &app())? == 0 {
                return Err(Problem::NoDocument);
            }
            let bound = match previous {
                Some(bound) => bound,
                None => Bound {
                    file: s.front()?,
                    name: s.shown(b"pnam", &prop(b"1003", &app())?)?,
                    path,
                    title,
                },
            };
            bound.check(s)?;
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
        self.name = Some(reading.bound.name.clone());
        self.file = Some(reading.bound.file.clone());
        if prefetch && self.capture(false, true)?.as_ref() != Some(&reading.facts) {
            self.selection = None;
            reading = self.reading(16, true)?;
        }
        Ok(reading.facts.snapshot(reading.bound.name, reading.fields))
    }

    pub(super) fn track(&self, on: Option<bool>) -> Result<bool> {
        let b = self.binding()?;
        run(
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
                if on.is_some_and(|value| value != now) {
                    return Err(Problem::ChangeUnconfirmed);
                }
                Ok(now)
            },
        )
    }
}

impl Bound {
    fn coordinates(&self, s: &Sender) -> Result<(i32, i32)> {
        self.check(s)?;
        let d = self.doc()?;
        if s.flag(b"1556", &d)? || s.value(b"1328", &d)?.enumCodeValue() != 0x0279ffff {
            return Err(Problem::Protected);
        }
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
        let (selection, facts) = run(ScriptKind::Read, 16, move |s| {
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

const AUTO_TEXT_LIST: u32 = 0x02470059;
fn at_caret(p: i32, local: i32, global: i32) -> bool {
    local == global && p.checked_add(1) == Some(local)
}
impl Sender {
    fn make_field(&self, at: &Desc) -> Result<()> {
        // Undo clears the code and result separately. AutoTextList starts empty.
        let properties = record(b"wFtP", &choice(AUTO_TEXT_LIST));
        self.event(
            b"core",
            b"crel",
            &[(b"kocl", &class(FIELD)), (b"insh", at), (b"prdt", &properties)],
        )
        .map(drop)
    }
    fn select_point(&self, d: &Desc, p: i32) -> Result<()> {
        self.event(b"misc", b"slct", &[(b"----", &self.range(d, p, p)?)])
            .map(drop)
    }
    fn type_text(&self, sel: &Desc, text: &str) -> Result<()> {
        self.event(b"sWRD", b"3023", &[(b"----", sel), (b"5418", &string(text))])
            .map(drop)
    }
    /// What Ibis just made is still empty. After an Undo the same place can
    /// hold a note or a field that was there before.
    fn blank(&self, made: &Desc) -> Result<()> {
        if self
            .shown(CONTENT, made)?
            .trim_matches(|c: char| c.is_whitespace() || c.is_control())
            .is_empty()
        {
            Ok(())
        } else {
            Err(Problem::ChangeUnconfirmed)
        }
    }
    fn style(&self, p: &Desc, id: i16) -> Result<()> {
        if !(-10..=-1).contains(&id) {
            return Err(Problem::Engine);
        }
        self.set(b"1695", p, &choice(0x02470000 | u32::from(id as u16)))
    }
    fn insert(&self, d: &Desc, sel: &Desc, code: &str, footnote: bool) -> Result<String> {
        if footnote {
            let note = self
                .event(b"core", b"crel", &[(b"kocl", &class(NOTES[0])), (b"insh", d)])?
                .ok_or(Problem::ChangeUnconfirmed)?;
            let body = prop(TEXT, &note)?;
            self.blank(&body)?;
            self.set(CONTENT, &body, &string(""))?;
            self.make_field(&body)?;
            let j = self.position(b"MSix", &note)?;
            let note = item(NOTES[0], j, d)?;
            let field = item(FIELD, 1, &prop(TEXT, &note)?)?;
            let c = prop(b"2469", &field)?;
            self.blank(&c)?;
            self.set(CONTENT, &c, &string(code))?;
            // Word leaves the cursor before the number, and writing goes on behind it.
            // The citation already stands, so a refusal here is no failed insertion.
            let _ = prop(b"2342", &note)
                .and_then(|mark| self.position(END, &mark))
                .and_then(|q| self.select_point(d, q));
            return Ok(format!("n{j}.1"));
        }
        let p = self.position(b"2903", sel)?;
        self.make_field(&prop(TEXT, sel)?)?;
        let zone = self.range(d, (p - 1).max(0), p + 2)?;
        for k in 1..=self.count(FIELD, &zone)? {
            let f = item(FIELD, k, &zone)?;
            let local = self.position(START, &prop(b"2469", &f)?)?;
            if local != p + 1 {
                continue;
            }
            let i = self.position(b"MSix", &f)?;
            let c = prop(b"2469", &item(FIELD, i, d)?)?;
            if !at_caret(p, local, self.position(START, &c)?) {
                break;
            }
            self.blank(&c)?;
            self.set(CONTENT, &c, &string(code))?;
            return Ok(format!("b{i}"));
        }
        Err(Problem::ChangeUnconfirmed)
    }
}
impl Bound {
    fn apply(&self, s: &Sender, steps: Vec<WordStep>) -> Result<String> {
        let d = self.doc()?;
        let sel = self.selection()?;
        for step in steps {
            if s.front()? != self.file {
                return Err(Problem::ChangeUnconfirmed);
            }
            match step {
                WordStep::ParagraphAfter => {
                    let p = item(b"cpar", 1, &prop(TEXT, &sel)?)?;
                    let pos = s.position(END, &prop(TEXT, &p)?)? - 1;
                    s.select_point(&d, pos)?;
                    s.event(b"sWRD", b"3026", &[(b"----", &sel)])?;
                }
                WordStep::ParagraphBefore { text, style } => {
                    let p = item(b"cpar", 1, &prop(TEXT, &sel)?)?;
                    let pos = s.position(START, &prop(TEXT, &p)?)?;
                    s.select_point(&d, pos)?;
                    if !text.is_empty() {
                        s.type_text(&sel, &text)?;
                    }
                    s.event(b"sWRD", b"3026", &[(b"----", &sel)])?;
                    s.style(&s.paragraph(&d, pos)?, style)?;
                }
                WordStep::SetStyle { id } => s.style(&item(b"cpar", 1, &prop(TEXT, &sel)?)?, id)?,
                WordStep::InsertText { text } => s.type_text(&sel, &text)?,
                WordStep::InsertField { code, footnote } => return s.insert(&d, &sel, &code, footnote),
            }
        }
        Err(Problem::ChangeUnconfirmed)
    }
}
impl Word {
    pub(super) fn apply(&self, start: i32, end: i32, steps: Vec<WordStep>) -> Result<String> {
        let b = self.binding()?;
        run(ScriptKind::Change, 1, move |s| {
            if s.count(b"docu", &app())? == 0 {
                return Err(Problem::NoDocument);
            }
            if b.coordinates(s)? != (start, end) || s.front()? != b.file {
                return Err(Problem::Changed);
            }
            if start != end {
                // Typing replaces what is selected, so nothing may be.
                s.select_point(&b.doc()?, end)?;
                let sel = b.selection()?;
                if (s.position(b"2903", &sel)?, s.position(b"2905", &sel)?) != (end, end) {
                    return Err(Problem::Changed);
                }
            }
            b.apply(s, steps).map_err(|error| match error {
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
    fn both_field_references_must_start_at_the_caret() {
        assert!(at_caret(2, 3, 3));
        assert!(!at_caret(2, 3, 4));
        assert!(!at_caret(2, 4, 4));
        assert_eq!(AUTO_TEXT_LIST, 0x02470059);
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

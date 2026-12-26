//! The helper stays alive until the picker uses or drops its receipt.
use super::*;
use crate::word::document::PREF;
use ibis_engine::word_undo::{self, Checkpoint, History, Mark, Outcome};
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Eq)]
struct Paper {
    facts: Survey,
    // Include non-Zotero fields and fields hidden by tracked deletions too.
    fields: Vec<(i32, String, String)>,
    prefs: Vec<(String, String)>,
}

impl Paper {
    fn read(s: &Sender, b: &Bound) -> Result<Self> {
        b.check_path(s, &b.doc()?)?;
        let mut facts = survey(s, b)?;
        if facts.fields < 0 || facts.notes.iter().flatten().any(|(_, count)| *count < 0) {
            return Err(Problem::Changed);
        }
        let jobs = jobs(&facts);
        let fields = s.many(jobs.len(), |s, i| {
            let f = jobs[i].object(&b.doc()?)?;
            let c = prop(b"2469", &f)?;
            Ok((
                s.position(START, &c)?,
                s.shown(CONTENT, &c)?,
                s.shown(CONTENT, &prop(b"2475", &f)?)?,
            ))
        })?;
        if survey(s, b)? != facts {
            return Err(Problem::Changed);
        }
        b.check_path(s, &b.doc()?)?;
        let mut prefs: Vec<_> = facts
            .properties
            .extract_if(.., |(key, _)| key.starts_with(PREF))
            .collect();
        prefs.sort_by_key(|(name, _)| name[PREF.len()..].parse::<u32>().unwrap_or(u32::MAX));
        Ok(Self { facts, fields, prefs })
    }

    fn check_fills(&self, mut pending: BTreeMap<String, String>) -> Result<()> {
        if pending.is_empty() {
            return Ok(());
        }
        for (field, (_, _, shown)) in jobs(&self.facts).iter().zip(&self.fields) {
            if pending.remove(&field.id()).is_some_and(|text| text != *shown) {
                return Err(Problem::ChangeUnconfirmed);
            }
        }
        pending.is_empty().then_some(()).ok_or(Problem::ChangeUnconfirmed)
    }

    fn joined(&self) -> String {
        self.prefs.iter().map(|(_, value)| value.as_str()).collect()
    }

    fn same_body(&self, other: &Self) -> bool {
        self.facts == other.facts && self.fields == other.fields
    }

    fn boundary(&self, s: &Sender, b: &Bound) -> Result<Option<Boundary>> {
        let rows = fields(s, b, &self.facts)?;
        let snapshot = Snapshot::new(b.name.clone(), vec![], rows);
        let Some(row) = snapshot.fields.iter().find(|f| !f.held) else {
            return Ok(None);
        };
        let field = jobs(&self.facts)
            .into_iter()
            .find(|f| f.id() == row.id)
            .ok_or(Problem::Changed)?;
        Ok(Some(Boundary {
            field,
            code: row.code.clone(),
        }))
    }
}

#[derive(Clone)]
struct Boundary {
    field: Field,
    code: String,
}

impl Boundary {
    fn probe(&self, s: &Sender, b: &Bound) -> Result<Mark> {
        let d = b.doc()?;
        let code = prop(b"2469", &self.field.object(&d)?)?;
        match s.shown(CONTENT, &code) {
            Ok(now) if now == self.code => Ok(Mark::Removed),
            Ok(now) if now.strip_suffix(' ') == Some(&self.code) => Ok(Mark::Present),
            Ok(_) => Ok(Mark::Other),
            // A move can leave the original story without this field.
            Err(Problem::Word(Some(-1728))) => {
                let f = self.field;
                let holder = if f.story == 0 {
                    d
                } else {
                    let key = NOTES[f.story - 1];
                    if s.count(key, &d)? < f.note {
                        return Ok(Mark::Other);
                    }
                    prop(TEXT, &item(key, f.note, &d)?)?
                };
                if s.count(FIELD, &holder)? < f.index {
                    Ok(Mark::Other)
                } else {
                    Err(Problem::Changed)
                }
            }
            Err(error) => Err(error),
        }
    }

    fn mark(&self, s: &Sender, b: &Bound) -> Result<()> {
        b.check(s)?;
        b.check_editable(s)?;
        if self.probe(s, b)? != Mark::Removed {
            return Err(Problem::Changed);
        }
        let code = prop(b"2469", &self.field.object(&b.doc()?)?)?;
        s.set(CONTENT, &code, &string(&format!("{} ", self.code)))?;
        if self.probe(s, b)? != Mark::Present {
            return Err(Problem::ChangeUnconfirmed);
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(in crate::word::desktop::mac) struct Recording {
    bound: Bound,
    pid: i32,
    before: Paper,
    first: Boundary,
    started: bool,
    pub(in crate::word::desktop::mac) pending: BTreeMap<String, String>,
    after: Option<(Paper, Boundary)>,
}

impl Word {
    pub(crate) fn watch_style(&mut self) -> Result<()> {
        let (path, title) = (self.expected_path.clone(), self.expected_title.clone());
        let (bound, recording) = run(ScriptKind::Read, 16, move |s| {
            let bound = Bound {
                name: s.shown(b"pnam", &prop(b"1003", &app())?)?,
                file: s.front()?,
                path,
                title,
            };
            bound.check(s)?;
            let before = Paper::read(s, &bound)?;
            let recording = before.boundary(s, &bound)?.map(|first| Recording {
                bound: bound.clone(),
                pid: s.pid(),
                before,
                first,
                started: false,
                pending: BTreeMap::new(),
                after: None,
            });
            Ok((bound, recording))
        })?;
        self.name = Some(bound.name);
        self.file = Some(bound.file);
        self.recording = recording;
        Ok(())
    }

    pub(in crate::word::desktop::mac) fn start_style(&mut self) -> Result<Option<String>> {
        let Some(r) = self.recording.as_mut().filter(|r| !r.started) else {
            return Ok(None);
        };
        let (pid, b, before, first) = (r.pid, r.bound.clone(), r.before.clone(), r.first.clone());
        run(ScriptKind::Change, 16, move |s| {
            if s.pid() != pid || Paper::read(s, &b)? != before {
                return Err(Problem::Changed);
            }
            first.mark(s, &b)
        })?;
        r.started = true;
        let id = r.first.field.id();
        // A move checks the code, or the whole note followed by its codes.
        for (place, said) in &mut self.moving {
            if place.ids.contains(&id) {
                *said = said.replacen(&r.first.code, &format!("{} ", r.first.code), 1);
            }
        }
        Ok(Some(id))
    }

    pub(crate) fn finish_style(&mut self) -> Result<bool> {
        let Some(r) = self.recording.as_mut().filter(|r| r.started) else {
            return Ok(false);
        };
        let pending = std::mem::take(&mut r.pending);
        let must_confirm = !pending.is_empty();
        let (b, pid) = (r.bound.clone(), r.pid);
        let receipt = run(ScriptKind::Change, 16, move |s| {
            if s.pid() != pid {
                return Err(Problem::Switched);
            }
            let paper = Paper::read(s, &b)?;
            paper.check_fills(pending)?;
            let last = paper.boundary(s, &b)?.ok_or(Problem::Changed)?;
            last.mark(s, &b)?;
            let after = Paper::read(s, &b)?;
            if last.probe(s, &b)? != Mark::Present {
                return Err(Problem::ChangeUnconfirmed);
            }
            Ok((after, last))
        });
        if must_confirm && receipt.is_err() {
            return Err(Problem::ChangeUnconfirmed);
        }
        r.after = receipt
            .ok()
            .filter(|(after, _)| after.facts.tracked == r.before.facts.tracked);
        Ok(r.after.is_some())
    }

    pub(crate) fn undo_style(&mut self) -> Outcome {
        let Some(r) = self.recording.clone() else {
            return Outcome::Refused;
        };
        let Some((after, last)) = r.after else {
            return Outcome::Refused;
        };
        let (b, pid, before, first) = (r.bound, r.pid, r.before, r.first);
        let time = super::super::time_for(before.fields.len());
        let outcome = run_for(ScriptKind::Change, 16, time * 2, move |recovery| {
            let walk = recovery.within(time)?;
            if walk.pid() != pid || b.check(&walk).is_err() {
                return Ok(Outcome::Elsewhere);
            }
            let mut history = WordHistory {
                s: &walk,
                recovery,
                b,
                first,
                last,
                before,
                after,
            };
            let outcome = word_undo::undo(&mut history);
            if outcome == Outcome::Refused && history.b.check(history.s).is_err() {
                return Ok(Outcome::Elsewhere);
            }
            Ok(outcome)
        })
        .unwrap_or(Outcome::Unconfirmed);
        if outcome != Outcome::Elsewhere {
            self.recording = None;
        }
        outcome
    }
}

struct WordHistory<'a> {
    s: &'a Sender,
    recovery: &'a Sender,
    b: Bound,
    first: Boundary,
    last: Boundary,
    before: Paper,
    after: Paper,
}

impl WordHistory<'_> {
    fn step(&self, event: Key, times: usize) -> Result<bool> {
        let d = self.b.doc()?;
        let count = number(times.try_into().map_err(|_| Problem::Changed)?);
        self.b.check_path(self.s, &d)?;
        let reply = self
            .s
            .event(b"sWRD", event, &[(b"----", &d), (b"5021", &count)])?
            .ok_or(Problem::ChangeUnconfirmed)?;
        Ok(reply.descriptorType() == code(b"true")
            || reply.descriptorType() == code(b"bool") && reply.booleanValue() != 0)
    }

    fn set_piece(&self, index: usize, before: bool) -> Result<()> {
        let (name, new) = &self.after.prefs[index];
        // Word won't delete surplus properties.
        let old = self
            .before
            .prefs
            .iter()
            .find(|(key, _)| key == name)
            .map_or("", |(_, v)| v.as_str());
        if old != new {
            let p = spec(PROPERTIES, b"name", &string(name), &self.b.doc()?)?;
            self.s.set(b"DPVu", &p, &string(if before { old } else { new }))?;
        }
        Ok(())
    }
}

impl History for WordHistory<'_> {
    fn matches(&self, point: Checkpoint) -> bool {
        let Ok(now) = Paper::read(self.s, &self.b) else {
            return false;
        };
        match point {
            Checkpoint::After => now == self.after && self.b.check(self.s).is_ok(),
            Checkpoint::BeforeWithNewPreferences => now.same_body(&self.before) && now.prefs == self.after.prefs,
            Checkpoint::Before => now.same_body(&self.before) && now.joined() == self.before.joined(),
        }
    }
    fn first(&self) -> Option<Mark> {
        self.first.probe(self.s, &self.b).ok()
    }
    fn last(&self) -> Option<Mark> {
        self.last.probe(self.s, &self.b).ok()
    }
    fn undo_one(&mut self) -> bool {
        self.step(b"1435", 1).unwrap_or(false)
    }
    fn recover(&mut self) -> bool {
        self.s = self.recovery;
        self.b.doc().and_then(|d| self.b.check_path(self.s, &d)).is_ok()
    }
    fn redo(&mut self, steps: usize) -> bool {
        self.step(b"1436", steps).unwrap_or(false)
    }
    fn pieces(&self) -> usize {
        self.after.prefs.len()
    }
    fn put(&mut self, index: usize, before: bool) -> bool {
        self.set_piece(index, before).is_ok()
    }
}

#[test]
fn text_behind_an_addin_is_not_its_result() {
    let marked = format!("{} ", crate::word::document::PLACEHOLDER);
    let mut paper = Paper {
        facts: Survey {
            fields: 1,
            notes: [vec![(42, 1)], vec![]],
            ..Survey::default()
        },
        fields: vec![],
        prefs: vec![],
    };
    let expected = BTreeMap::from([("b1".into(), "Body".into()), ("n1.1".into(), "Note".into())]);
    for (kind, confirmed) in [(0x0246ffff, false), (AUTO_TEXT_LIST, true)] {
        paper.fields.clear();
        let mut behind = String::new();
        for (at, shown) in [(1, "Body"), (3, "Note")] {
            // Setting the code later cannot add a missing result part.
            let mut result = (kind == 0x02470059).then(String::new);
            result.as_mut().unwrap_or(&mut behind).push_str(shown);
            paper.fields.push((at, marked.clone(), result.unwrap_or_default()));
        }
        assert_eq!(behind, if confirmed { "" } else { "BodyNote" });
        assert_eq!(
            paper.check_fills(expected.clone()),
            if confirmed {
                Ok(())
            } else {
                Err(Problem::ChangeUnconfirmed)
            }
        );
    }
    paper.fields.pop();
    assert_eq!(paper.check_fills(expected), Err(Problem::ChangeUnconfirmed));
}

#[cfg(test)]
fn restyle(word: &mut Word, style: &str) {
    use crate::word::document::{self, Command};
    use ibis_engine::{Cancellation, Engine};
    let engine = Engine::new().unwrap().without_file_watches();
    document::run(word, Command::Refresh, Some(style), true, &mut |request| {
        engine
            .document_fields(request, &Cancellation::default())
            .map_err(|_| Problem::Engine)
    })
    .unwrap();
    assert!(word.finish_style().unwrap());
}

#[test]
#[ignore = "moves the front Word document's citations into or out of notes and back"]
fn undo_front_word_note_move() {
    let mut word = Word::front(None, None).unwrap();
    word.watch_style().unwrap();
    let in_body = word.recording.as_ref().unwrap().first.field.story == 0;
    restyle(&mut word, if in_body { "chicago-notes-bibliography" } else { "apa" });
    let (_, last) = word.recording.as_ref().unwrap().after.as_ref().unwrap();
    let moved = (last.field.story == 0) != in_body;
    assert!(matches!(word.undo_style(), Outcome::Restored(_)));
    assert!(moved);
}

#[test]
#[ignore = "changes the front Word document from APA to IEEE and back"]
fn undo_front_word_style() {
    let mut word = Word::front(None, None).unwrap();
    word.watch_style().unwrap();
    let b = word.binding().unwrap();
    let read = || {
        let b = b.clone();
        run(ScriptKind::Read, 16, move |s| Paper::read(s, &b)).unwrap()
    };
    let before = read();
    restyle(&mut word, "ieee");
    // Cover the last mark with a formatting edit, then remove only that edit.
    let receipt = word.recording.clone();
    let target = b.clone();
    let bold = run(ScriptKind::Change, 1, move |s| {
        target.check(s)?;
        let font = prop(b"wFnO", &s.range(&target.doc()?, 0, 1)?)?;
        let bold = !s.flag(b"bold", &font)?;
        s.set(b"bold", &font, &boolean(bold))?;
        Ok(bold)
    })
    .unwrap();
    assert_eq!(word.undo_style(), Outcome::Refused);
    let target = b.clone();
    run(ScriptKind::Change, 1, move |s| {
        target.check(s)?;
        let d = target.doc()?;
        let font = prop(b"wFnO", &s.range(&d, 0, 1)?)?;
        assert_eq!(s.flag(b"bold", &font)?, bold);
        s.event(b"sWRD", b"1435", &[(b"----", &d), (b"5021", &number(1))])?;
        assert_ne!(s.flag(b"bold", &font)?, bold);
        Ok(())
    })
    .unwrap();
    word.recording = receipt;
    let start = std::time::Instant::now();
    let outcome = word.undo_style();
    eprintln!("Undo steps and time: {outcome:?} in {:?}", start.elapsed());
    assert!(matches!(outcome, Outcome::Restored(_)));
    let after = read();
    assert!(before.same_body(&after));
    assert!(before.joined() == after.joined());
}

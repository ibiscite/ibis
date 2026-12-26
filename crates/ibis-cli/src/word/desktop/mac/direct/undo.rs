//! The helper stays alive until the picker uses or drops its receipt.
use super::*;
use crate::word::document::{Edit, PREF};
use ibis_engine::word_undo::{self, Checkpoint, History, Outcome};

#[derive(PartialEq, Eq)]
struct Paper {
    facts: Survey,
    // Include non-Zotero fields and fields hidden by tracked deletions too.
    fields: Vec<(i32, String, String)>,
    prefs: Vec<(String, String)>,
}

impl Paper {
    fn read(s: &Sender, b: &Bound) -> Result<Self> {
        b.check(s)?;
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
        b.check(s)?;
        let mut prefs: Vec<_> = facts
            .properties
            .extract_if(.., |(key, _)| key.starts_with(PREF))
            .collect();
        prefs.sort();
        Ok(Self { facts, fields, prefs })
    }

    fn value(&self, index: usize, key: Key) -> Option<&str> {
        let (_, code, text) = self.fields.get(index)?;
        Some(if key == b"2469" { code } else { text })
    }

    fn same_body(&self, other: &Self) -> bool {
        self.facts == other.facts && self.fields == other.fields
    }
}

enum First {
    Preferences,
    Field(Field, usize, Key),
    Move,
}

pub(in crate::word::desktop::mac) struct Recording {
    bound: Bound,
    pid: i32,
    input: [u32; 3],
    before: Paper,
    first: Option<First>,
    limit: usize,
    after: Option<Paper>,
}

impl Recording {
    pub(in crate::word::desktop::mac) fn moving(&mut self, steps: &[ibis_engine::MoveStep]) {
        self.first = Some(First::Move);
        self.limit = steps
            .iter()
            .map(|step| match step {
                ibis_engine::MoveStep::ToNote { .. } => 16,
                ibis_engine::MoveStep::ToText { citations } => 4 + 16 * citations.len(),
            })
            .sum();
    }

    pub(in crate::word::desktop::mac) fn writing(&mut self, edits: &mut [&Edit]) {
        self.limit += edits.iter().map(|e| 12 + 6 * e.spans.len()).sum::<usize>();
        if self.first.is_some() {
            return;
        }
        // A field whose text and code stay the same can't mark the start.
        if let Some(i) = edits
            .iter()
            .position(|e| e.expect != e.code || (!e.code_only && e.old_text != e.text))
        {
            edits.swap(0, i);
        }
        let Some(e) = edits.first() else {
            self.first = Some(First::Preferences);
            return;
        };
        let key = if e.code_only || e.text == e.old_text {
            b"2469"
        } else {
            b"2475"
        };
        if let Some((i, f)) = jobs(&self.before.facts)
            .into_iter()
            .enumerate()
            .find(|(_, f)| f.id() == e.id)
        {
            self.first = Some(First::Field(f, i, key));
        }
    }
}

impl Word {
    pub(crate) fn watch_style(&mut self) -> Result<()> {
        let input = presses();
        let recording = run(ScriptKind::Read, 16, move |s| {
            if s.count(b"docu", &app())? == 0 {
                return Err(Problem::NoDocument);
            }
            let bound = Bound {
                name: s.shown(b"pnam", &prop(b"1003", &app())?)?,
                file: s.front()?,
                path: String::new(),
                title: String::new(),
            };
            let before = Paper::read(s, &bound)?;
            Ok(Recording {
                bound,
                pid: s.pid(),
                input,
                before,
                first: None,
                limit: 0,
                after: None,
            })
        })?;
        self.name = Some(recording.bound.name.clone());
        self.file = Some(recording.bound.file.clone());
        self.recording = Some(recording);
        Ok(())
    }

    pub(crate) fn finish_style(&mut self) -> bool {
        let Some(r) = &mut self.recording else { return false };
        let b = r.bound.clone();
        let pid = r.pid;
        let Ok(after) = run(ScriptKind::Read, 16, move |s| {
            if s.pid() != pid {
                return Err(Problem::Switched);
            }
            Paper::read(s, &b)
        }) else {
            return false;
        };
        if r.input != presses() || after == r.before || after.facts.tracked != r.before.facts.tracked {
            return false;
        }
        let ready = match &r.first {
            Some(First::Preferences) => after.same_body(&r.before),
            Some(First::Move) => after.facts.notes != r.before.facts.notes,
            Some(First::Field(_, i, key)) => {
                after.fields.len() == r.before.fields.len() && after.value(*i, key) != r.before.value(*i, key)
            }
            None => false,
        };
        if ready {
            r.after = Some(after);
        }
        ready
    }

    pub(crate) fn undo_style(&mut self) -> Outcome {
        let Some(r) = self.recording.take() else {
            return Outcome::Refused;
        };
        let (Some(after), Some(first)) = (r.after, r.first) else {
            return Outcome::Refused;
        };
        let input = presses();
        let time = super::super::time_for(r.limit / 12);
        run_for(ScriptKind::Change, 16, time, move |s| {
            if s.pid() != r.pid {
                return Ok(Outcome::Refused);
            }
            let mut history = WordHistory {
                s,
                b: r.bound,
                first,
                before: r.before,
                after,
                input,
            };
            Ok(word_undo::undo(&mut history, r.limit))
        })
        .unwrap_or(Outcome::Unconfirmed)
    }
}

struct WordHistory<'a> {
    s: &'a Sender,
    b: Bound,
    first: First,
    before: Paper,
    after: Paper,
    input: [u32; 3],
}

impl WordHistory<'_> {
    fn check(&self) -> Result<()> {
        if self.s.front()? != self.b.file || self.input != presses() {
            return Err(Problem::Changed);
        }
        Ok(())
    }

    fn step(&self, event: Key, times: usize) -> Result<bool> {
        let d = self.b.doc()?;
        let count = number(times.try_into().map_err(|_| Problem::Changed)?);
        self.check()?;
        let reply = self
            .s
            .event(b"sWRD", event, &[(b"----", &d), (b"5021", &count)])?
            .ok_or(Problem::ChangeUnconfirmed)?;
        Ok(reply.descriptorType() == code(b"true")
            || reply.descriptorType() == code(b"bool") && reply.booleanValue() != 0)
    }

    fn probe(&self) -> Result<bool> {
        let d = self.b.doc()?;
        match &self.first {
            First::Preferences => Ok(true),
            First::Field(f, i, key) => {
                let now = self.s.shown(CONTENT, &prop(key, &f.object(&d)?)?)?;
                if Some(now.as_str()) == self.before.value(*i, key) {
                    Ok(true)
                } else if Some(now.as_str()) == self.after.value(*i, key) {
                    Ok(false)
                } else {
                    Err(Problem::Changed)
                }
            }
            First::Move => {
                let before = &self.before.facts;
                Ok(self.s.count(FIELD, &d)? == before.fields
                    && self.s.count(NOTES[0], &d)? == before.notes[0].len() as i32
                    && self.s.count(NOTES[1], &d)? == before.notes[1].len() as i32
                    && self.s.shown(CONTENT, &prop(TEXT, &d)?)? == before.stories[0])
            }
        }
    }

    fn preferences(&self) -> Result<()> {
        // Word won't delete properties. Empty the extra pieces as the writer does.
        let d = self.b.doc()?;
        for (name, value) in &self.after.prefs {
            let old = self
                .before
                .prefs
                .iter()
                .find(|(key, _)| key == name)
                .map_or("", |(_, v)| v.as_str());
            if value != old {
                let p = spec(PROPERTIES, b"name", &string(name), &d)?;
                if self.s.shown(b"DPVu", &p)? != *value {
                    return Err(Problem::Changed);
                }
                self.check()?;
                self.s.set(b"DPVu", &p, &string(old))?;
            }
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
            Checkpoint::After => now == self.after,
            Checkpoint::BeforeWithNewPreferences => now.same_body(&self.before) && now.prefs == self.after.prefs,
            Checkpoint::Before => {
                now.same_body(&self.before)
                    && now.prefs.iter().filter(|(_, v)| !v.is_empty()).eq(self
                        .before
                        .prefs
                        .iter()
                        .filter(|(_, v)| !v.is_empty()))
            }
        }
    }
    fn at_start(&self) -> Option<bool> {
        self.probe().ok()
    }
    fn undo_one(&mut self) -> bool {
        self.step(b"1435", 1).unwrap_or(false)
    }
    fn redo(&mut self, steps: usize) -> bool {
        self.step(b"1436", steps).unwrap_or(false)
    }
    fn restore_preferences(&mut self) -> bool {
        self.preferences().is_ok()
    }
}

#[test]
#[ignore = "changes the front Word document from APA to IEEE and back"]
fn undo_front_word_style() {
    use crate::word::document::{self, Command};
    use ibis_engine::{Cancellation, Engine};
    let engine = Engine::new().unwrap().without_file_watches();
    let mut word = Word::front(None, None).unwrap();
    word.watch_style().unwrap();
    let b = word.binding().unwrap();
    let read = || {
        let b = b.clone();
        run(ScriptKind::Read, 16, move |s| Paper::read(s, &b)).unwrap()
    };
    let before = read();
    document::run(&mut word, Command::Refresh, Some("ieee"), true, &mut |request| {
        engine
            .document_fields(request, &Cancellation::default())
            .map_err(|_| Problem::Engine)
    })
    .unwrap();
    assert!(word.finish_style());
    let start = std::time::Instant::now();
    let outcome = word.undo_style();
    eprintln!("Undo steps and time: {outcome:?} in {:?}", start.elapsed());
    assert!(matches!(outcome, Outcome::Restored(_)));
    let after = read();
    assert!(before.same_body(&after));
    let joined = |p: &Paper| p.prefs.iter().map(|(_, value)| value.as_str()).collect::<String>();
    assert!(joined(&before) == joined(&after));
}

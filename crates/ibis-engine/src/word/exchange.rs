//! The steps for an app that can only ask. It starts with what it wants, gets
//! the first step, says what came of it, gets the next one, and so on.
//!
//! The engine keeps only what the app said and starts over from it each time.
//! So an app that goes away in the middle leaves nothing running or waiting.
//! The engine's own answers are kept too: the library may change meanwhile, and
//! the first half of a change must not follow another plan than the second.
use super::steps::clipped;
use super::{Command, Document, Edit, Entry, Fields, Look, Outcome, Problem, Snapshot, entries, run};
use crate::logbook::app::Pending;
use crate::{CitationPlace, FieldsApp, FieldsRequest, FieldsResult, MoveStep, WordInsertion};
use ibis_core::contract::Fingerprint;
use ibis_csl::DocumentOptions;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::OnceCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What the app wants done.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub app: FieldsApp,
    /// Absent, the entries of the document's bibliography. Nothing is written.
    #[serde(default)]
    pub command: Option<Command>,
    #[serde(default)]
    pub look: Look,
}

/// What came of a step.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Said {
    Did(Value),
    Failed(Failure),
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Failure {
    /// The document is not as it was. Nothing was done to it.
    Changed,
    /// The app may or may not have done it.
    Unconfirmed,
    /// Track Changes may still be off.
    TrackingOff,
    /// It was not done, or only a part of it.
    Failed,
}

/// One small thing for the app to do.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Step {
    /// Say the preferences, the fields in document order, the number of notes
    /// and whether changes are tracked.
    Read,
    /// Project the captured insertion in memory for the next read.
    Project {
        insert: WordInsertion,
    },
    /// Only if the document is still as last read: every edit, and `prefs`
    /// last, because Undo does not bring them back.
    Write {
        until: u64,
        prefs: Option<String>,
        edits: Vec<crate::FieldEdit>,
    },
    /// Say what stands around these citations.
    Places {
        notes: bool,
        ids: Vec<String>,
    },
    /// Move citations in this order. Only if the document is still as last read.
    Convert {
        steps: Vec<MoveStep>,
        until: u64,
    },
    /// Say whether Ibis may manage the citations Zotero made.
    ConfirmZotero,
    LocateImport,
    Unlink {
        until: u64,
    },
}

/// What the app hears.
#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Turn {
    Review(Value),
    Step(Step),
    Done(Outcome),
    /// The bibliography field and its entries.
    Entries {
        list: super::DocField,
        entries: Vec<Entry>,
    },
    Stopped(Stopped),
}

/// Why it ended without being done.
#[derive(Debug, Serialize)]
#[serde(tag = "why", rename_all = "kebab-case")]
pub enum Stopped {
    /// The document is not as it was read. Nothing was done to it.
    Changed,
    /// A part of the change is in the document. Undo takes it back.
    Halfway,
    Unconfirmed,
    TrackingOff,
    /// The app's own failure, with the document as it was.
    Failed,
    /// The engine did not answer, before anything was changed.
    NoAnswer,
    Refused(Refusal),
}

#[derive(Debug, Default, Serialize)]
pub struct Refusal {
    pub reason: String,
    /// The style nobody knows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// The field it is about, and what it shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citation: Option<String>,
    /// The whole sentence, where the engine words it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

type Asked = Result<FieldsResult, Problem>;

pub struct Exchange {
    start: Start,
    said: Vec<Said>,
    asked: Vec<Asked>,
    writing: Option<(Pending, String)>,
    back: Option<super::record::Back>,
}

impl Exchange {
    pub fn new(start: Start) -> Self {
        Self {
            start,
            said: Vec::new(),
            asked: Vec::new(),
            writing: None,
            back: None,
        }
    }

    /// Goes on with what the app `said` of the last step; nothing at first.
    fn turn(&mut self, settings: Option<&Path>, said: Option<Said>, fields: &mut Fields<'_>) -> Turn {
        self.said.extend(said);
        let step = OnceCell::new();
        let app = self.start.app;
        let mut document = Remote {
            app,
            undo: matches!(self.start.command, Some(Command::Undo)),
            said: self.said.iter(),
            step: &step,
            settings,
            writing: &mut self.writing,
            back: &mut self.back,
            last: None,
            verified: None,
            marks: vec![],
            adopted: match self.start.command.as_ref() {
                Some(Command::Link(rows)) => rows.iter().map(|r| r.id.clone()).collect(),
                _ => vec![],
            },
            inserted: None,
            tab: None,
        };
        let asked = &mut self.asked;
        let mut next = 0;
        let mut about = None;
        let mut ask = |request: &FieldsRequest, options: Option<DocumentOptions>| {
            if step.get().is_some() {
                return Err(Problem::Engine);
            }
            if asked.len() == next {
                asked.push(fields(request, options));
            }
            next += 1;
            let answer = asked[next - 1].clone();
            if let Ok(FieldsResult::Refused(refusal)) = &answer {
                about = refusal
                    .field()
                    .and_then(|id| request.fields.iter().find(|field| field.id == id))
                    .map(|field| (field.id.clone(), clipped(&field.text)));
            }
            answer
        };
        let result = match &self.start.command {
            Some(command) => run(&mut document, app, command.clone(), &self.start.look, &mut ask).map(|mut result| {
                if let Some(claims) = document.verified {
                    result.claims = claims;
                }
                Turn::Done(result)
            }),
            None => document
                .read()
                .and_then(|now| entries(&now, app, &mut ask))
                .map(|(list, entries)| Turn::Entries { list, entries }),
        };
        match step.into_inner() {
            Some(step) => Turn::Step(step),
            None => result.unwrap_or_else(|problem| Turn::Stopped(stopped(problem, about))),
        }
    }
}

fn stopped(problem: Problem, about: Option<(String, String)>) -> Stopped {
    let refusal = match problem {
        Problem::Changed | Problem::Switched => return Stopped::Changed,
        Problem::Halfway => return Stopped::Halfway,
        Problem::ChangeUnconfirmed => return Stopped::Unconfirmed,
        Problem::TrackingOff => return Stopped::TrackingOff,
        Problem::Engine => return Stopped::NoAnswer,
        Problem::Word(_)
        | Problem::ReadTimedOut
        | Problem::Automation
        | Problem::NoDocument
        | Problem::Selection
        | Problem::Protected => return Stopped::Failed,
        Problem::MissingStyle(style) => Refusal {
            reason: "unknown-style".into(),
            style: Some(style),
            ..Refusal::default()
        },
        Problem::Damaged(message) => Refusal {
            reason: "damaged".into(),
            message: Some(message),
            ..Refusal::default()
        },
        Problem::Refused(reason) => {
            let (field, citation) = about.unzip();
            Refusal {
                reason,
                field,
                citation,
                ..Refusal::default()
            }
        }
    };
    Stopped::Refused(refusal)
}

/// The document at the other end, as far as the app has said.
struct Remote<'a> {
    app: FieldsApp,
    undo: bool,
    settings: Option<&'a Path>,
    writing: &'a mut Option<(Pending, String)>,
    back: &'a mut Option<super::record::Back>,
    last: Option<Snapshot>,
    verified: Option<Vec<ibis_core::contract::write::Claim>>,
    marks: Vec<Fingerprint>,
    adopted: Vec<String>,
    inserted: Option<String>,
    tab: Option<Fingerprint>,
    said: std::slice::Iter<'a, Said>,
    /// The first step without an answer. Whatever follows it waits.
    step: &'a OnceCell<Step>,
}

impl Remote<'_> {
    fn ask(&mut self, step: impl FnOnce() -> Step) -> Result<Value, Problem> {
        if self.step.get().is_some() {
            return Err(Problem::Engine);
        }
        match self.said.next() {
            Some(Said::Did(value)) => Ok(value.clone()),
            Some(Said::Failed(failure)) => Err(match failure {
                Failure::Changed => Problem::Changed,
                Failure::Unconfirmed => Problem::ChangeUnconfirmed,
                Failure::TrackingOff => Problem::TrackingOff,
                Failure::Failed => Problem::Word(None),
            }),
            None => {
                self.step.get_or_init(step);
                Err(Problem::Engine)
            }
        }
    }
}

fn understood<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, Problem> {
    serde_json::from_value(value).map_err(|_| Problem::Word(None))
}

#[derive(Deserialize)]
struct Holds {
    #[serde(default)]
    marks: Vec<Fingerprint>,
    #[serde(default)]
    adopted: Vec<String>,
    tab: Option<Fingerprint>,
    prefs: Option<String>,
    fields: Vec<super::DocField>,
    #[serde(default)]
    notes: usize,
    #[serde(default)]
    tracked: bool,
}

impl Remote<'_> {
    fn result(&mut self) -> Result<(Result<Value, Problem>, Vec<ibis_core::contract::write::Claim>), Problem> {
        let reply = self.ask(|| unreachable!());
        let mut after = self.read().map_err(|_| Problem::ChangeUnconfirmed)?;
        // After a confirmed write a newly protected result can still prove
        // what was written. A later change reads its protections afresh.
        if reply.is_ok() {
            for field in &mut after.fields {
                field.held = false;
            }
        }
        let (pending, _) = self.writing.take().ok_or(Problem::ChangeUnconfirmed)?;
        let mut seen = super::record::read(self.app, &after, self.tab.as_ref())?;
        seen.marks.append(&mut self.marks);
        let claims = pending.finish(&seen).map_err(|_| Problem::ChangeUnconfirmed)?;
        Ok((reply, claims))
    }
}

impl Document for Remote<'_> {
    fn host(&self) -> Option<FieldsApp> {
        None
    }
    fn locate_import(&mut self) -> Result<(), Problem> {
        self.ask(|| Step::LocateImport).map(drop)
    }
    fn confirm_zotero(&mut self) -> Result<(), Problem> {
        match self.ask(|| Step::ConfirmZotero)? {
            Value::Bool(true) => Ok(()),
            _ => Err(Problem::Refused("zotero-confirmation".into())),
        }
    }

    fn read(&mut self) -> Result<Snapshot, Problem> {
        if self.verified.is_some() {
            return self.last.clone().ok_or(Problem::Engine);
        }
        let holds: Holds = understood(self.ask(|| Step::Read)?)?;
        if self.last.is_some() && self.tab != holds.tab {
            return Err(Problem::Switched);
        }
        self.tab = holds.tab;
        if self.app == FieldsApp::GoogleDocs {
            self.marks = holds.marks;
            self.adopted = holds.adopted;
        }
        let snapshot = Snapshot {
            prefs: holds.prefs,
            notes: holds.notes,
            tracked: holds.tracked,
            ..Snapshot::new(String::new(), Vec::new(), holds.fields)
        };
        if self.last.is_none()
            && self.said.len() == 0
            && self.writing.is_none()
            && let Some(settings) = self.settings
            && let Ok(mut page) = super::record::read(self.app, &snapshot, self.tab.as_ref())
        {
            page.marks.extend_from_slice(&self.marks);
            if !page.marks.is_empty() || self.tab.is_some() {
                let check = crate::logbook::Logbook::beside(settings).reconnect(&page, None);
                if self.app == FieldsApp::Word && !self.undo && check.map_err(|_| Problem::ChangeUnconfirmed)? {
                    return Err(Problem::Halfway);
                }
            }
        }
        self.last = Some(snapshot.clone());
        Ok(snapshot)
    }

    fn unlink(&mut self, snapshot: &Snapshot) -> Result<(), Problem> {
        if self.said.len() == 0 {
            let pending = super::record::one_way(
                self.settings.ok_or(Problem::Engine)?,
                self.app,
                snapshot,
                self.tab.as_ref(),
                None,
            )?;
            let until = pending.until();
            *self.writing = Some((pending, String::new()));
            self.step.get_or_init(|| Step::Unlink { until });
            return Err(Problem::Engine);
        }
        let answer = self.ask(|| unreachable!());
        let done = answer.is_ok() && self.read().is_ok_and(|s| s.fields.is_empty() && s.prefs.is_none());
        if self.step.get().is_some() {
            return Err(Problem::Engine);
        }
        let (pending, _) = self.writing.take().ok_or(Problem::ChangeUnconfirmed)?;
        let result = pending.confirmed(done);
        answer?;
        result.map_err(|_| Problem::ChangeUnconfirmed)
    }

    fn take_back(
        &mut self,
        snapshot: &Snapshot,
        named: super::UndoTarget<'_>,
        fields: &mut Fields<'_>,
    ) -> Result<Outcome, Problem> {
        if self.back.is_none() {
            use crate::logbook::app::Reversal;
            let (pending, back) = match super::record::back(
                self.settings.ok_or(Problem::Engine)?,
                self.app,
                snapshot,
                self.tab.as_ref(),
                named,
                fields,
            )? {
                Reversal::Ready(pending, back) => (pending, back),
                Reversal::Left(claims) => return Outcome::back(claims, false),
            };
            *self.writing = Some((*pending, back.prefs.clone()));
            *self.back = Some(back);
        }
        let mut back = self.back.clone().ok_or(Problem::Changed)?;
        match back.place(self, self.app, snapshot) {
            Err(Problem::Changed) => {
                let (pending, _) = self.writing.take().ok_or(Problem::Changed)?;
                return Outcome::back(pending.left().map_err(|_| Problem::Changed)?, false);
            }
            result => result?,
        }
        let list = back.takes_list();
        if self.said.len() == 0 {
            let until = self.writing.as_ref().ok_or(Problem::Changed)?.0.until();
            self.step.get_or_init(|| Step::Write {
                until,
                prefs: Some(back.prefs),
                edits: back.edits.into_iter().map(|e| e.source).collect(),
            });
            return Err(Problem::Engine);
        }
        let (reply, claims) = self.result()?;
        reply?;
        Outcome::back(claims, list)
    }

    fn linking(&self) -> bool {
        !self.adopted.is_empty()
    }

    fn project(&mut self, _: &Snapshot, insert: WordInsertion) -> Result<(Snapshot, String), Problem> {
        let id: String = understood(self.ask(|| Step::Project { insert })?)?;
        self.inserted = Some(id.clone());
        Ok((self.read()?, id))
    }

    fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<(), Problem> {
        if self.step.get().is_some() {
            return Err(Problem::Engine);
        }
        if self.said.len() == 0 {
            let snapshot = self.last.as_ref().ok_or(Problem::Engine)?;
            let edits: Vec<_> = edits.iter().map(|edit| edit.source.clone()).collect();
            if self.writing.is_none() {
                let prefs = prefs.map(|parts| parts.iter().map(|(_, v)| v.as_str()).collect::<String>());
                let plan = super::record::Plan::new(
                    self.app,
                    snapshot,
                    self.tab.as_ref(),
                    &self
                        .inserted
                        .iter()
                        .chain(&self.adopted)
                        .map(String::as_str)
                        .collect::<Vec<_>>(),
                    prefs.as_deref(),
                    &edits,
                    &[],
                )?;
                *self.writing = Some(plan.send(self.settings.ok_or(Problem::Engine)?)?);
            }
            let (pending, prefs) = self.writing.as_ref().ok_or(Problem::Engine)?;
            let until = pending.until();
            if crate::logbook::now() / 1_000_000 >= until {
                return Err(Problem::ChangeUnconfirmed);
            }
            self.step.get_or_init(|| Step::Write {
                until,
                prefs: Some(prefs.clone()),
                edits,
            });
            return Err(Problem::Engine);
        }
        let (reply, claims) = self.result()?;
        match reply {
            Err(Problem::ChangeUnconfirmed) | Ok(_) if ibis_core::contract::write::Claim::all_done(&claims) => {
                self.verified = Some(claims);
                Ok(())
            }
            Err(problem) => Err(problem),
            Ok(_) => Err(Problem::ChangeUnconfirmed),
        }
    }

    fn checks_last_read(&self) -> bool {
        true
    }

    fn places(&mut self, notes: bool, ids: &[String]) -> Result<Vec<CitationPlace>, Problem> {
        understood(self.ask(|| Step::Places {
            notes,
            ids: ids.to_vec(),
        })?)
    }

    fn move_fields(&mut self, answer: &crate::FieldsAnswer) -> Result<(), Problem> {
        if self.step.get().is_some() {
            return Err(Problem::Engine);
        }
        if self.said.len() == 0 {
            let snapshot = self.last.as_ref().ok_or(Problem::Engine)?;
            let plan = super::record::Plan::new(
                self.app,
                snapshot,
                self.tab.as_ref(),
                &[],
                Some(&answer.prefs),
                &answer.edits,
                &answer.steps,
            )?;
            *self.writing = Some(plan.send(self.settings.ok_or(Problem::Engine)?)?);
        }
        self.convert(&answer.steps)
    }

    fn convert(&mut self, steps: &[MoveStep]) -> Result<(), Problem> {
        let until = self.writing.as_ref().map_or(0, |(pending, _)| pending.until());
        self.ask(|| Step::Convert {
            steps: steps.to_vec(),
            until,
        })
        .map(drop)
    }
}

/// What the app sends: `start` first, then with `turn` what it `said` of the step.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Message {
    Review(super::typed::Review),
    Start(Start),
    Said(u64, Said),
}

/// The turn's number, to be sent back with what came of the step.
#[derive(Debug, Serialize)]
pub struct Answer {
    pub turn: u64,
    #[serde(flatten)]
    pub what: Turn,
}

/// Exchanges that wait for their app. Of many, the oldest are given up.
#[derive(Default)]
pub struct Exchanges {
    settings: Option<PathBuf>,
    waiting: Mutex<(u64, VecDeque<(u64, Exchange)>)>,
}

impl Exchanges {
    pub fn new(settings: Option<PathBuf>) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }
    const MOST: usize = 16;

    /// Nothing when the exchange is not here, as after a restart.
    pub fn turn(&self, message: Message, fields: &mut Fields<'_>) -> Option<Answer> {
        let lock = || self.waiting.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut exchange, said) = match message {
            Message::Review(request) => {
                return Some(Answer {
                    turn: 0,
                    what: Turn::Review(request.answer()),
                });
            }
            Message::Start(start) => (Exchange::new(start), None),
            Message::Said(turn, said) => {
                let mut held = lock();
                let at = held.1.iter().position(|(number, _)| *number == turn)?;
                (held.1.remove(at)?.1, Some(said))
            }
        };
        let what = exchange.turn(self.settings.as_deref(), said, fields);
        let mut held = lock();
        held.0 += 1;
        let turn = held.0;
        if matches!(what, Turn::Step(_)) {
            if held.1.len() == Self::MOST {
                held.1.pop_front();
            }
            held.1.push_back((turn, exchange));
        }
        Some(Answer { turn, what })
    }
}

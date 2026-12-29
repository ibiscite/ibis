//! The steps for an app that can only ask. It starts with what it wants, gets
//! the first step, says what came of it, gets the next one, and so on.
//!
//! The engine keeps only what the app said and starts over from it each time.
//! So an app that goes away in the middle leaves nothing running or waiting.
//! The engine's own answers are kept too: the library may change meanwhile, and
//! the first half of a change must not follow another plan than the second.
use super::steps::clipped;
use super::{Command, Document, Edit, Entry, Fields, Look, Outcome, Problem, Snapshot, entries, run};
use crate::{CitationPlace, FieldsApp, FieldsRequest, FieldsResult, MoveStep, WordInsertion};
use ibis_csl::DocumentOptions;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::OnceCell;
use std::collections::VecDeque;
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
    /// Make a field for the new citation or bibliography at the captured place
    /// and say its id. It may wait until `write`; `read` has it from now on.
    Placeholder { insert: WordInsertion },
    /// Take it away again, if it is still empty.
    Remove { id: String },
    /// Only if the document is still as last read: every edit, and `prefs`
    /// last, because Undo does not bring them back.
    Write {
        prefs: Option<String>,
        edits: Vec<crate::FieldEdit>,
    },
    /// Say what stands around these citations.
    Places { notes: bool, ids: Vec<String> },
    /// Move citations in this order. Only if the document is still as last read.
    Convert { steps: Vec<MoveStep> },
    /// Say whether Ibis may manage the citations Zotero made.
    ConfirmZotero,
}

/// What the app hears.
#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Turn {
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
    /// The new citation was not written, and its empty field is still there.
    EmptyLeft {
        because: Box<Stopped>,
    },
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
}

impl Exchange {
    pub fn new(start: Start) -> Self {
        Self {
            start,
            said: Vec::new(),
            asked: Vec::new(),
        }
    }

    /// Goes on with what the app `said` of the last step; nothing at first.
    pub fn turn(&mut self, said: Option<Said>, fields: &mut Fields<'_>) -> Turn {
        self.said.extend(said);
        let step = OnceCell::new();
        let app = self.start.app;
        let mut document = Remote {
            app,
            said: self.said.iter(),
            step: &step,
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
            Some(command) => run(&mut document, app, command.clone(), &self.start.look, &mut ask).map(Turn::Done),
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
        Problem::EmptyLeft(reason) => {
            return Stopped::EmptyLeft {
                because: Box::new(stopped(*reason, about)),
            };
        }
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
    prefs: Option<String>,
    fields: Vec<super::DocField>,
    #[serde(default)]
    notes: usize,
    #[serde(default)]
    tracked: bool,
}

impl Document for Remote<'_> {
    fn confirm_zotero(&mut self) -> Result<(), Problem> {
        match self.ask(|| Step::ConfirmZotero)? {
            Value::Bool(true) => Ok(()),
            _ => Err(Problem::Refused("zotero-confirmation".into())),
        }
    }

    fn read(&mut self) -> Result<Snapshot, Problem> {
        let holds: Holds = understood(self.ask(|| Step::Read)?)?;
        Ok(Snapshot {
            prefs: holds.prefs,
            notes: holds.notes,
            tracked: holds.tracked,
            ..Snapshot::new(String::new(), Vec::new(), holds.fields)
        })
    }

    fn placeholder(&mut self, insert: WordInsertion) -> Result<String, Problem> {
        understood(self.ask(|| Step::Placeholder { insert })?)
    }

    fn shown(&self) -> Option<&str> {
        (self.app != FieldsApp::Libreoffice).then_some("")
    }

    fn remove(&mut self, id: &str, _code: &str) -> Result<(), Problem> {
        self.ask(|| Step::Remove { id: id.to_owned() }).map(drop)
    }

    fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<(), Problem> {
        self.ask(|| Step::Write {
            prefs: prefs.map(|pieces| pieces.iter().map(|(_, value)| value.as_str()).collect()),
            edits: edits.iter().map(|edit| edit.source.clone()).collect(),
        })
        .map(drop)
    }

    fn checks_last_read(&self) -> bool {
        true
    }

    fn settled(&self) -> bool {
        true
    }

    fn places(&mut self, notes: bool, ids: &[String]) -> Result<Vec<CitationPlace>, Problem> {
        understood(self.ask(|| Step::Places {
            notes,
            ids: ids.to_vec(),
        })?)
    }

    fn convert(&mut self, steps: &[MoveStep]) -> Result<(), Problem> {
        self.ask(|| Step::Convert { steps: steps.to_vec() }).map(drop)
    }
}

/// What the app sends: `start` first, then with `turn` what it `said` of the step.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Message {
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
    waiting: Mutex<(u64, VecDeque<(u64, Exchange)>)>,
}

impl Exchanges {
    const MOST: usize = 16;

    /// Nothing when the exchange is not here, as after a restart.
    pub fn turn(&self, message: Message, fields: &mut Fields<'_>) -> Option<Answer> {
        let lock = || self.waiting.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut exchange, said) = match message {
            Message::Start(start) => (Exchange::new(start), None),
            Message::Said(turn, said) => {
                let mut held = lock();
                let at = held.1.iter().position(|(number, _)| *number == turn)?;
                (held.1.remove(at)?.1, Some(said))
            }
        };
        let what = exchange.turn(said, fields);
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

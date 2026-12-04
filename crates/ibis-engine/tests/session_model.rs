//! Random picker sessions, driven through the engine's own picker entry points
//! in the order the daemon calls them, keep four promises under any order of
//! actions:
//!
//! - **seen:** a delivery writes exactly the citation and text of the reply
//!   whose ticket it used, never a row that reply did not show;
//! - **undo:** Undo restores the references, in order, from before the last
//!   change to the selection;
//! - **ticket:** only the newest reply's ticket delivers, once. A ticket from
//!   an older reply delivers only while it is still that newest ticket, which
//!   happens when nothing the citation shows changed;
//! - **stale:** every reply rises in revision, and a request built from an
//!   older reply never changes the session.
//!
//! Every reference here is invented.
#![cfg(test)]
use ibis_core::contract::picker::*;
use ibis_core::contract::*;
use ibis_core::destination::AppId;
use ibis_engine::picker::{self, PickerSession};
use ibis_engine::{Cancellation, Engine, citations::SessionId, settings};
use proptest::prelude::*;
use serde_json::json;
use std::path::PathBuf;

const APP: &str = "org.example.InventedEditor";

/// Typed text: titles, names, keys, typos, locators, signals, several
/// references at once, a pasted key list and words that match nothing.
const TYPED: &[&str] = &[
    "",
    "vale",
    "vales",
    "fen",
    "okafor",
    "okafr",
    "lantern",
    "lanterns",
    "imaginary",
    "bridges",
    "invented",
    "2024",
    "vale 2024",
    "vale 22",
    "vale, 22",
    "see vale 12",
    "vale; fen",
    "vale; ",
    "fen; okafor, 3",
    "vale2024; fen2023",
    "aster2020 okafor2019",
    "zzqx",
    "vale zzqx",
];

const KEYS: &[&str] = &[
    "vale2024",
    "vale2024b",
    "vales2021",
    "fen2023",
    "okafor2019",
    "aster2020",
];

const FORMATS: &[&str] = &["apa", "pandoc", "keys", "chicago-author-date"];

#[derive(Debug, Clone)]
enum Op {
    Type(usize),
    Move(i32),
    Highlight(usize),
    Add,
    Toggle(usize),
    Remove(usize),
    Reorder(usize, i32),
    Page(usize, u8),
    KeepOrder,
    UseFormat(Option<usize>),
    Undo,
    ClearSearch,
    StartOver,
    Dismiss,
    /// Remember a format for the app, from the newest reply's scope or an older one's.
    Remember(usize, Option<usize>),
    Forget(Option<usize>),
    /// Return on the newest reply.
    Deliver,
    /// Return on an older reply, as a late or repeated press would send it.
    DeliverOld(usize),
    /// Ask for the forms of an older reply's citation.
    FormsOld(usize),
    Reopen {
        resume: bool,
    },
}

fn op() -> impl Strategy<Value = Op> {
    let item = 0..KEYS.len();
    let older = 0..64usize;
    prop_oneof![
        6 => (0..TYPED.len()).prop_map(Op::Type),
        3 => prop::sample::select(&[-2, -1, 1, 2][..]).prop_map(Op::Move),
        1 => item.clone().prop_map(Op::Highlight),
        4 => Just(Op::Add),
        2 => item.clone().prop_map(Op::Toggle),
        2 => item.clone().prop_map(Op::Remove),
        1 => (item.clone(), prop::sample::select(&[-1, 1][..])).prop_map(|(item, step)| Op::Reorder(item, step)),
        2 => (item.clone(), 1..40u8).prop_map(|(item, page)| Op::Page(item, page)),
        1 => Just(Op::KeepOrder),
        2 => prop::option::of(0..FORMATS.len()).prop_map(Op::UseFormat),
        4 => Just(Op::Undo),
        1 => Just(Op::ClearSearch),
        1 => Just(Op::StartOver),
        1 => Just(Op::Dismiss),
        2 => (0..FORMATS.len(), prop::option::weighted(0.3, older.clone())).prop_map(|(format, old)| Op::Remember(format, old)),
        1 => prop::option::weighted(0.3, older.clone()).prop_map(Op::Forget),
        4 => Just(Op::Deliver),
        2 => older.clone().prop_map(Op::DeliverOld),
        1 => older.prop_map(Op::FormsOld),
        1 => any::<bool>().prop_map(|resume| Op::Reopen { resume }),
    ]
}

/// What a shell keeps of one reply.
#[derive(Debug, Clone)]
struct Reply {
    revision: u64,
    scope: Option<PickerFormatScope>,
    citation: Vec<ItemRef>,
    added: Vec<ItemRef>,
    can_undo: bool,
    keep_order: bool,
    preview: Option<(String, String, String)>,
}

impl Reply {
    fn of(state: &PickerState) -> Self {
        let preview = state
            .preview
            .as_ref()
            .filter(|preview| preview.problem.is_none() && !preview.ticket.is_empty() && !preview.text.is_empty())
            .map(|preview| {
                (
                    preview.ticket.clone(),
                    preview.content_hash.clone(),
                    preview.text.clone(),
                )
            });
        Self {
            revision: state.revision,
            scope: state.format_scope.clone(),
            citation: state.citation.iter().map(|entry| entry.row.id.clone()).collect(),
            added: state
                .citation
                .iter()
                .filter(|entry| entry.added)
                .map(|entry| entry.row.id.clone())
                .collect(),
            can_undo: state.can_undo,
            keep_order: state.keep_order,
            preview,
        }
    }
}

/// One picker connection as the daemon serves it: the same calls, in the same order.
struct Connection {
    _dir: tempfile::TempDir,
    settings: PathBuf,
    library: PathBuf,
    engine: Engine,
    target: Option<AppId>,
    session: PickerSession,
    paste_at_opening: bool,
    /// Every Return sent, and those that wrote a citation.
    deliveries: u64,
    delivered: u64,
}

impl Connection {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("invented.csljson");
        let record = |key: &str, kind: &str, title: &str, family: &str, given: &str, year: i32| {
            json!({"id": key, "citation-key": key, "type": kind, "title": title,
                "author": [{"family": family, "given": given}], "issued": {"date-parts": [[year]]}})
        };
        let records = json!([
            record(
                "vale2024",
                "article-journal",
                "Imaginary lanterns",
                "Vale",
                "Mira",
                2024
            ),
            record(
                "vale2024b",
                "article-journal",
                "Imaginary harbours",
                "Vale",
                "Mira",
                2024
            ),
            record("vales2021", "book", "Lanterns of the delta", "Vales", "Oren", 2021),
            record("fen2023", "book", "Invented bridges", "Fen", "Tavi", 2023),
            record("okafor2019", "book", "Bridges and lanterns", "Okafor", "Ada", 2019),
            record(
                "aster2020",
                "article-journal",
                "Notes on invented rivers",
                "Aster",
                "Lio",
                2020
            ),
        ]);
        std::fs::write(&library, serde_json::to_vec(&records).unwrap()).unwrap();
        Self {
            settings: dir.path().join("settings.json"),
            library,
            _dir: dir,
            engine: Engine::new().unwrap(),
            target: None,
            session: PickerSession::default(),
            paste_at_opening: false,
            deliveries: 0,
            delivered: 0,
        }
    }

    /// `picker/open`, as `daemon::picker::Picker::open` serves it.
    fn open(&mut self, resume: bool) -> PickerState {
        self.engine.citations().invalidate(SessionId::PICKER);
        let request = PickerOpenRequest {
            file: Some(self.library.to_string_lossy().into_owned()),
            app: Some(APP.to_owned()),
            identity: None,
            site: None,
            language: Language::English,
            reload: false,
            resume,
        };
        self.target = picker::open_destination(&request);
        let source = picker::open_library_setting(&request, &self.settings).unwrap();
        let resume = self
            .session
            .scope()
            .is_some()
            .then(|| self.session.take_resume(request.resume))
            .flatten();
        if self.session.scope().is_none() {
            picker::open_library(&self.engine, source.as_ref().unwrap(), false, &Cancellation::default()).unwrap();
        }
        let (session, engine) = (&mut self.session, &self.engine);
        let result = picker::open_result(
            &self.settings,
            self.target.as_ref(),
            None,
            source.as_ref(),
            None,
            request.language,
            |scope, opening| session.open(engine, opening, scope.clone(), Vec::new(), request.language, resume),
        );
        self.paste_at_opening = result.paste_enabled;
        result.state
    }

    /// `picker/act`.
    fn act(&mut self, intent: PickerIntent) -> Result<PickerState, EngineError> {
        self.session.act(&self.engine, intent)
    }

    /// `picker/change-format`, remembering or forgetting a format for the app.
    fn change_format(&mut self, request: PickerChangeFormatRequest) -> Result<PickerState, EngineError> {
        let owner = settings::Owner::open(self.settings.clone());
        let scope = picker::change_format(request, &owner, self.target.as_ref(), None)?;
        if self.session.scope() != Some(&scope) {
            self.engine.citations().invalidate(SessionId::PICKER);
        }
        let read = owner.read();
        let saved = read.cites().map_err(ibis_engine::settings_backup::settings_code)?;
        Ok(self.session.set_scope(&self.engine, scope, saved))
    }

    /// `picker/deliver`, copying: the written text and the references it cited.
    fn deliver(&mut self, ticket: &str, content_hash: &str) -> Option<(String, Vec<ItemRef>)> {
        self.deliveries += 1;
        let request = PickerDeliverRequest {
            ticket: ticket.to_owned(),
            content_hash: content_hash.to_owned(),
            paste: false,
            delivery: format!("{:032x}", self.deliveries).try_into().unwrap(),
        };
        let (session, target) = (&self.session, self.target.as_ref());
        let delivered = picker::deliver(
            &self.engine,
            &self.settings,
            request,
            self.paste_at_opening,
            target.map(|app| (app, None)),
            |saved| {
                session
                    .scope()
                    .is_some_and(|scope| picker::scope_is_current(scope, saved, target, None))
            },
            |grant| grant.text,
        )
        .ok()?;
        // The shell wrote the text: nothing is left to resume.
        self.session.delivered();
        self.delivered += 1;
        Some(delivered)
    }

    /// `picker/forms` for a reply's citation.
    fn forms(&self, ticket: &str, content_hash: &str) -> bool {
        picker::forms(
            &self.engine,
            PickerFormsRequest {
                ticket: ticket.to_owned(),
                content_hash: content_hash.to_owned(),
                item: 0,
            },
            Cancellation::default(),
        )
        .is_ok()
    }
}

/// The session under test, the replies it sent, and what the promises remember.
struct Model {
    connection: Connection,
    replies: Vec<Reply>,
    /// The references, in order, Undo brings back while it is offered.
    undo_to: Option<Vec<ItemRef>>,
    /// Whether the newest reply's ticket has been spent or withdrawn.
    newest_spent: bool,
    /// A delivery emptied the citation after the newest reply.
    cleared: bool,
    items: Vec<ItemRef>,
    log: Vec<String>,
}

impl Model {
    fn new() -> Self {
        let mut connection = Connection::new();
        let opened = connection.open(false);
        // Every invented reference's identity, found the way a person finds it.
        let items = KEYS
            .iter()
            .map(|key| {
                let state = connection
                    .act(PickerIntent::Type {
                        query: (*key).to_owned(),
                    })
                    .unwrap();
                state
                    .sections
                    .iter()
                    .flat_map(|section| &section.rows)
                    .find(|row| row.citation_key.as_deref() == Some(*key))
                    .unwrap_or_else(|| panic!("{key} is found"))
                    .id
                    .clone()
            })
            .collect();
        let mut model = Self {
            connection,
            replies: Vec::new(),
            undo_to: None,
            newest_spent: false,
            cleared: false,
            items,
            log: Vec::new(),
        };
        model.receive(&opened).unwrap();
        let cleared = model.connection.act(PickerIntent::ClearSearch).unwrap();
        model.receive(&cleared).unwrap();
        model.undo_to = None;
        model
    }

    fn newest(&self) -> &Reply {
        self.replies.last().unwrap()
    }

    fn older(&self, back: usize) -> Reply {
        let replies = &self.replies;
        replies[replies.len() - 1 - back % replies.len()].clone()
    }

    /// Stale: each reply rises above every reply before it.
    fn receive(&mut self, state: &PickerState) -> Result<(), TestCaseError> {
        let reply = Reply::of(state);
        if let Some(previous) = self.replies.last() {
            prop_assert!(
                reply.revision > previous.revision,
                "stale: revision {} after {}",
                reply.revision,
                previous.revision
            );
        }
        self.replies.push(reply);
        self.newest_spent = false;
        self.cleared = false;
        Ok(())
    }

    fn intent(&mut self, op: &Op) -> Option<PickerIntent> {
        use PickerIntent::*;
        let item = |index: &usize| self.items[*index].clone();
        Some(match op {
            Op::Type(index) => Type {
                query: TYPED[*index].to_owned(),
            },
            Op::Move(step) => Move { step: *step },
            Op::Highlight(index) => Highlight { item: item(index) },
            Op::Add => Add,
            Op::Toggle(index) => Toggle { item: item(index) },
            Op::Remove(index) => Remove { item: item(index) },
            Op::Reorder(index, step) => Reorder {
                item: item(index),
                step: *step,
            },
            Op::Page(index, page) => Details {
                item: item(index),
                details: PickerDetails {
                    locator: Some(Locator {
                        term: LocatorTerm::Page,
                        value: page.to_string(),
                    }),
                    ..PickerDetails::default()
                },
            },
            // The shell offers the other setting from the one it shows.
            Op::KeepOrder => KeepOrder {
                on: !self.newest().keep_order,
            },
            Op::UseFormat(format) => UseFormat {
                id: format.map(|index| FORMATS[index].to_owned()),
            },
            Op::Undo => Undo,
            Op::ClearSearch => ClearSearch,
            Op::StartOver => StartOver,
            Op::Dismiss => Dismiss,
            _ => return None,
        })
    }

    fn step(&mut self, op: Op) -> Result<(), TestCaseError> {
        self.log.push(format!("{op:?}"));
        let mut before = self.newest().clone();
        if self.cleared {
            before.added.clear();
            before.can_undo = false;
        }
        if let Some(intent) = self.intent(&op) {
            let state = self
                .connection
                .act(intent)
                .map_err(|error| TestCaseError::fail(format!("{op:?} refused: {error:?}")))?;
            self.receive(&state)?;
            let after = self.newest().clone();
            self.check_undo(&op, &before, &after)?;
            return Ok(());
        }
        match op {
            Op::Remember(_, old) | Op::Forget(old) => {
                let seen = old.map_or_else(|| before.clone(), |back| self.older(back));
                // A session with no scope has nothing to change.
                let Some(expected) = seen.scope.clone() else {
                    return Ok(());
                };
                let request = match op {
                    Op::Remember(format, _) => PickerChangeFormatRequest::Remember {
                        expected,
                        format: FORMATS[format].to_owned(),
                    },
                    _ => PickerChangeFormatRequest::Forget { expected },
                };
                // A refused change sends no reply and changes nothing.
                if let Ok(state) = self.connection.change_format(request) {
                    // Stale: a scope the session no longer shows changes nothing.
                    prop_assert_eq!(
                        &seen.scope,
                        &before.scope,
                        "stale: a format change from revision {} applied after revision {}",
                        seen.revision,
                        before.revision
                    );
                    self.receive(&state)?;
                    let after = self.newest().clone();
                    prop_assert_eq!(&after.added, &before.added, "a format change kept the references");
                    prop_assert_eq!(after.can_undo, before.can_undo, "a format change kept Undo");
                }
            }
            Op::Deliver => {
                let live = !self.newest_spent;
                if let Some((ticket, hash, text)) = before.preview.clone() {
                    let delivered = self.connection.deliver(&ticket, &hash);
                    self.newest_spent = true;
                    match delivered {
                        Some((written, items)) => {
                            prop_assert!(live, "ticket: a spent ticket delivered again");
                            self.check_seen(&before, &written, &items, &text)?;
                            self.undo_to = None;
                            self.cleared = true;
                        }
                        None => prop_assert!(
                            !live,
                            "ticket: the newest reply's citation {:?} could not be delivered",
                            before.citation
                        ),
                    }
                }
            }
            Op::DeliverOld(back) => {
                let old = self.older(back);
                if let Some((ticket, hash, text)) = old.preview.clone() {
                    let newest = before.preview.as_ref().map(|(ticket, hash, _)| (ticket, hash));
                    let current = !self.newest_spent && newest == Some((&ticket, &hash));
                    let delivered = self.connection.deliver(&ticket, &hash);
                    match delivered {
                        Some((written, items)) => {
                            prop_assert!(
                                current,
                                "ticket: revision {}'s ticket delivered after revision {}",
                                old.revision,
                                before.revision
                            );
                            self.newest_spent = true;
                            self.check_seen(&old, &written, &items, &text)?;
                            let shown = before.preview.as_ref().map_or("", |(_, _, text)| text);
                            self.check_seen(&before, &written, &items, shown)?;
                            self.cleared = true;
                            self.undo_to = None;
                        }
                        None => {
                            prop_assert!(!current, "ticket: the newest ticket was refused");
                        }
                    }
                }
            }
            Op::FormsOld(back) => {
                let old = self.older(back);
                if let Some((ticket, hash, _)) = &old.preview {
                    let newest = before.preview.as_ref().map(|(ticket, hash, _)| (ticket, hash));
                    let current = !self.newest_spent && newest == Some((ticket, hash));
                    let answered = self.connection.forms(ticket, hash);
                    prop_assert_eq!(
                        answered,
                        current,
                        "stale: forms for revision {} after revision {}",
                        old.revision,
                        before.revision
                    );
                }
            }
            Op::Reopen { resume } => {
                let state = self.connection.open(resume);
                self.receive(&state)?;
                prop_assert!(!self.newest().can_undo, "a new opening starts without Undo");
                self.undo_to = None;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    /// Seen: what was written is exactly the citation the reply showed.
    fn check_seen(&self, reply: &Reply, written: &str, items: &[ItemRef], text: &str) -> Result<(), TestCaseError> {
        prop_assert_eq!(written, text, "seen: revision {} showed other text", reply.revision);
        prop_assert_eq!(
            items,
            reply.citation.as_slice(),
            "seen: revision {} showed other references",
            reply.revision
        );
        Ok(())
    }

    /// Undo: it restores the references and order from before the last change.
    fn check_undo(&mut self, op: &Op, before: &Reply, after: &Reply) -> Result<(), TestCaseError> {
        match op {
            Op::Undo if before.can_undo => {
                let added = self.undo_to.take().expect("the model tracks every change Undo offers");
                prop_assert_eq!(&after.added, &added, "undo: the references before the last change");
                prop_assert!(!after.can_undo, "undo: Undo is spent");
            }
            Op::Undo => prop_assert_eq!(&after.added, &before.added, "undo: nothing to undo changes nothing"),
            Op::StartOver => {
                prop_assert!(after.added.is_empty() && !after.can_undo);
                self.undo_to = None;
            }
            _ => {
                let changed = after.added != before.added || matches!(op, Op::KeepOrder);
                if changed {
                    prop_assert!(
                        after.can_undo,
                        "undo: {op:?} changed the selection without offering Undo"
                    );
                    self.undo_to = Some(before.added.clone());
                }
                if !after.can_undo {
                    self.undo_to = None;
                }
                prop_assert!(
                    after.can_undo == self.undo_to.is_some(),
                    "undo: {op:?} offered Undo the model did not see"
                );
            }
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn random_picker_sessions_keep_their_promises(ops in prop::collection::vec(op(), 1..48)) {
        let mut model = Model::new();
        for op in ops {
            let step = model.step(op);
            if let Err(error) = step {
                return Err(TestCaseError::fail(format!("{error}\nafter {}", model.log.join(", "))));
            }
        }
    }
}

/// The promises hold on a session that delivers, undoes and holds a dead ticket.
#[test]
fn a_fixed_session_delivers_undoes_and_refuses_a_dead_ticket() {
    let mut model = Model::new();
    let steps = [
        Op::Type(TYPED.iter().position(|typed| *typed == "lanterns").unwrap()),
        Op::Add,
        Op::Type(TYPED.iter().position(|typed| *typed == "bridges").unwrap()),
        Op::Add,
        Op::Undo,
        Op::Page(0, 7),
        Op::DeliverOld(3),
        Op::Deliver,
        Op::DeliverOld(0),
    ];
    for op in steps {
        model
            .step(op)
            .unwrap_or_else(|error| panic!("{error}\nafter {}", model.log.join(", ")));
    }
    assert_eq!((model.connection.deliveries, model.connection.delivered), (3, 1));
}

/// Remembering the format already in use changes the scope, which withdraws
/// the shown ticket: the citation must still deliver.
#[test]
fn remembering_the_format_in_use_keeps_the_citation_deliverable() {
    let mut model = Model::new();
    let format = model
        .newest()
        .scope
        .as_ref()
        .and_then(|scope| scope.format.clone())
        .unwrap();
    let steps = [
        Op::Type(TYPED.iter().position(|typed| *typed == "vale").unwrap()),
        Op::Remember(FORMATS.iter().position(|id| *id == format).unwrap(), None),
        Op::Deliver,
    ];
    for op in steps {
        model
            .step(op)
            .unwrap_or_else(|error| panic!("{error}\nafter {}", model.log.join(", ")));
    }
    assert_eq!(model.connection.delivered, 1);
}

/// A newer reply with nothing to deliver, here an ambiguous name, withdraws
/// the ticket shown before it: a late Return cannot drop what was just typed.
#[test]
fn a_blocked_citation_withdraws_the_ticket_shown_before() {
    let mut model = Model::new();
    let typed = |text: &str| Op::Type(TYPED.iter().position(|typed| *typed == text).unwrap());
    let steps = [typed("fen"), Op::Toggle(3), typed("vale; fen"), Op::DeliverOld(1)];
    for op in steps {
        model
            .step(op)
            .unwrap_or_else(|error| panic!("{error}\nafter {}", model.log.join(", ")));
    }
    assert!(model.newest().preview.is_none() && model.older(1).preview.is_some());
    assert_eq!((model.connection.deliveries, model.connection.delivered), (1, 0));
}

/// Start Over discards the citation, and with it the ticket it showed.
#[test]
fn start_over_withdraws_the_ticket_shown_before() {
    let mut model = Model::new();
    let steps = [
        Op::Type(TYPED.iter().position(|typed| *typed == "vale").unwrap()),
        Op::StartOver,
        Op::DeliverOld(1),
    ];
    for op in steps {
        model
            .step(op)
            .unwrap_or_else(|error| panic!("{error}\nafter {}", model.log.join(", ")));
    }
    assert!(model.older(1).preview.is_some());
    assert_eq!((model.connection.deliveries, model.connection.delivered), (1, 0));
}

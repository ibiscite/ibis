//! Random picker sessions, driven through the engine's own picker connection
//! as the daemon serves it, keep four promises under any order of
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
//! The connection opens rows first, as every shell does: typing and moving
//! leave the citation pending until the shell asks for it.
//!
//! Every reference here is invented.
#![cfg(test)]
use ibis_core::contract::picker::*;
use ibis_core::contract::*;
use ibis_core::destination::AppId;
use ibis_engine::picker::connection::{self, Turned};
use ibis_engine::{Engine, ShellMethod, settings};
use proptest::prelude::*;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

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
    /// Ask for the citation a reply left pending, as a shell does once idle.
    Preview,
    /// Return on the newest reply, asking first for a pending citation.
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
        3 => Just(Op::Preview),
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
    pending: bool,
}

impl Reply {
    fn of(state: &PickerState) -> Self {
        let preview = state
            .screen
            .preview
            .as_ref()
            .filter(|preview| !preview.ticket.is_empty() && !preview.text.is_empty())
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
            pending: state.screen.preview_pending,
        }
    }
}

/// What one process's picker connections share; one per case, dropped with it.
#[derive(Default)]
struct Shared {
    histories: connection::Histories,
    problems: ibis_engine::diagnostics::Problems,
    checks: connection::Checks,
}

fn engine() -> Result<Engine, EngineError> {
    Engine::new()
}

fn owner(path: PathBuf) -> Arc<settings::Owner> {
    Arc::new(settings::Owner::open(path))
}

/// The engine's own picker connection, as the daemon serves it, over a
/// library of invented records and a settings file of its own.
struct Connection<'s> {
    _dir: tempfile::TempDir,
    library: PathBuf,
    recents: PathBuf,
    inner: connection::Connection<'s>,
    /// Every Return sent, and those that wrote a citation.
    deliveries: u64,
    delivered: u64,
}

impl<'s> Connection<'s> {
    fn new(shared: &'s Shared) -> Self {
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
        let inner = Self::connect(shared, &dir);
        Self {
            recents: dir.path().join("recents.json"),
            _dir: dir,
            library,
            inner,
            deliveries: 0,
            delivered: 0,
        }
    }

    fn connect(shared: &'s Shared, dir: &tempfile::TempDir) -> connection::Connection<'s> {
        let services = connection::Services {
            engine: &engine,
            settings: &owner,
            histories: &shared.histories,
            problems: &shared.problems,
            checks: &shared.checks,
        };
        let access = connection::Access::Private { paste: false };
        connection::Connection::new(services, access, dir.path().join("settings.json")).unwrap()
    }

    /// A new connection over the same settings file, as after Ibis restarts:
    /// only what was saved is remembered.
    fn relaunch(&mut self, shared: &'s Shared) {
        self.inner = Self::connect(shared, &self._dir);
    }

    fn call<T: DeserializeOwned>(&mut self, method: ShellMethod, params: Value) -> Result<T, ShellError> {
        match self
            .inner
            .answer(method, &params, |_| unreachable!("only a delivery is held"))
        {
            Ok(Turned::Reply(reply)) => reply.map(|value| serde_json::from_value(value).unwrap()),
            _ => unreachable!("an ordinary turn replies"),
        }
    }

    /// `picker/open`.
    fn open(&mut self, resume: bool) -> PickerState {
        let request = json!({"file": self.library, "app": APP, "language": "en-US", "resume": resume,
            "rows_first": true});
        self.call::<PickerOpenResult>(ShellMethod::Open, request).unwrap().state
    }

    /// `picker/act`.
    fn act(&mut self, intent: PickerIntent) -> Result<PickerState, ShellError> {
        self.call(ShellMethod::Act, serde_json::to_value(intent).unwrap())
    }

    /// `picker/change-format`, remembering or forgetting a format for the app.
    fn change_format(&mut self, request: PickerChangeFormatRequest) -> Result<PickerState, ShellError> {
        self.call(ShellMethod::ChangeFormat, serde_json::to_value(request).unwrap())
    }

    /// `picker/deliver`, copying: the written text and, from the recent
    /// citations the copy saved, the references it cited.
    fn deliver(&mut self, ticket: &str, content_hash: &str) -> Option<(String, Vec<ItemRef>)> {
        self.deliveries += 1;
        let request = json!({"ticket": ticket, "content_hash": content_hash, "intent": {"action": "copy"},
            "delivery": format!("{:032x}", self.deliveries)});
        let mut written = None;
        let turned = self.inner.answer(ShellMethod::Deliver, &request, |grant| {
            written = Some(grant.text.clone());
            Ok(true)
        });
        match turned {
            Ok(Turned::Delivered) => {
                self.delivered += 1;
                // A copy puts its references first in the app's recent list, in order.
                let app = AppId {
                    system: ibis_engine::SYSTEM,
                    id: APP.into(),
                };
                let recent = ibis_engine::recents::List::open(self.recents.clone(), true).ids(Some(&app.normalized()));
                Some((written?, recent))
            }
            Ok(Turned::Reply(Err(_))) => None,
            _ => unreachable!("a copy is granted or refused"),
        }
    }

    /// `picker/forms` for a reply's citation.
    fn forms(&mut self, ticket: &str, content_hash: &str) -> bool {
        let request = json!({"ticket": ticket, "content_hash": content_hash, "item": 0});
        self.call::<FormDetails>(ShellMethod::Forms, request).is_ok()
    }
}

/// The session under test, the replies it sent, and what the promises remember.
struct Model<'s> {
    connection: Connection<'s>,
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

impl<'s> Model<'s> {
    fn new(shared: &'s Shared) -> Self {
        let mut connection = Connection::new(shared);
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
                    .screen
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
            Op::Remove(index) => Remove {
                item: item(index),
                occurrence: None,
            },
            Op::Reorder(index, step) => Reorder {
                item: item(index),
                occurrence: None,
                step: *step,
            },
            Op::Page(index, page) => Details {
                item: item(index),
                occurrence: None,
                keep_search: None,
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
            Op::Preview => Preview,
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
                // Return on a pending citation waits for it, then delivers it.
                if before.pending {
                    let state = self
                        .connection
                        .act(PickerIntent::Preview)
                        .map_err(|error| TestCaseError::fail(format!("preview refused: {error:?}")))?;
                    self.receive(&state)?;
                    prop_assert!(!self.newest().pending, "a preview the shell asked for is not pending");
                    prop_assert_eq!(&self.newest().added, &before.added, "a preview keeps the references");
                    before = self.newest().clone();
                }
                let live = !self.newest_spent;
                if let Some((ticket, hash, text)) = before.preview.clone() {
                    let delivered = self.connection.deliver(&ticket, &hash);
                    self.newest_spent = true;
                    match delivered {
                        Some((written, recent)) => {
                            prop_assert!(live, "ticket: a spent ticket delivered again");
                            self.check_seen(&before, &written, &recent, &text)?;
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
                        Some((written, recent)) => {
                            prop_assert!(
                                current,
                                "ticket: revision {}'s ticket delivered after revision {}",
                                old.revision,
                                before.revision
                            );
                            self.newest_spent = true;
                            self.check_seen(&old, &written, &recent, &text)?;
                            let shown = before.preview.as_ref().map_or("", |(_, _, text)| text);
                            self.check_seen(&before, &written, &recent, shown)?;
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
    /// Seen: the delivery wrote the text the reply showed, and cited its
    /// references in order, the first of the app's recent citations.
    fn check_seen(&self, reply: &Reply, written: &str, recent: &[ItemRef], text: &str) -> Result<(), TestCaseError> {
        prop_assert_eq!(written, text, "seen: revision {} showed other text", reply.revision);
        prop_assert_eq!(
            recent.get(..reply.citation.len()),
            Some(reply.citation.as_slice()),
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
            Op::Preview => {
                prop_assert!(!after.pending, "a preview the shell asked for is not pending");
                // Pending only when a citation follows: never an empty or stale shelf.
                prop_assert!(
                    !before.pending || after.preview.is_some(),
                    "a pending citation is formatted when asked for"
                );
                prop_assert_eq!(&after.added, &before.added, "a preview keeps the references");
                prop_assert_eq!(after.can_undo, before.can_undo, "a preview keeps Undo");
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
        let shared = Shared::default();
        let mut model = Model::new(&shared);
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
    let shared = Shared::default();
    let mut model = Model::new(&shared);
    let steps = [
        Op::Type(TYPED.iter().position(|typed| *typed == "lanterns").unwrap()),
        Op::Preview,
        Op::Add,
        Op::Type(TYPED.iter().position(|typed| *typed == "bridges").unwrap()),
        Op::Preview,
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
    let shared = Shared::default();
    let mut model = Model::new(&shared);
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
    let shared = Shared::default();
    let mut model = Model::new(&shared);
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

/// Rows first formats only a citation that changed, and keeps the last one
/// on screen, never deliverable, while the next is pending.
#[test]
fn rows_first_leaves_only_a_changed_citation_pending() {
    let shared = Shared::default();
    let mut connection = Connection::new(&shared);
    connection.open(false);
    let mut typed = |query: &str| connection.act(PickerIntent::Type { query: query.into() }).unwrap();
    let first = typed("vale 2024");
    assert!(first.screen.preview_pending && first.screen.preview.is_none());
    let shown = connection.act(PickerIntent::Preview).unwrap();
    let text = shown.screen.preview.as_ref().unwrap().text.clone();
    assert!(!shown.screen.preview_pending && shown.screen.shown_preview.is_none());
    let mut typed = |query: &str| connection.act(PickerIntent::Type { query: query.into() }).unwrap();
    // The same reference on top: its citation is ready.
    let same = typed("vale 2024 ");
    assert!(!same.screen.preview_pending);
    assert_eq!(same.screen.preview.as_ref().unwrap().text, text);
    let other = typed("bridges");
    assert!(other.screen.preview_pending && other.screen.preview.is_none());
    assert_eq!(other.screen.shown_preview.as_ref().unwrap().text, text);
    // No rows, nothing to format: nothing is pending and the old citation goes.
    for query in ["zz-no-such-reference", ""] {
        let empty = typed(query);
        assert!(
            !empty.screen.preview_pending && empty.screen.shown_preview.is_none(),
            "{query:?}"
        );
    }
}

/// Start Over discards the citation, and with it the ticket it showed.
#[test]
fn start_over_withdraws_the_ticket_shown_before() {
    let shared = Shared::default();
    let mut model = Model::new(&shared);
    let steps = [
        Op::Type(TYPED.iter().position(|typed| *typed == "vale").unwrap()),
        Op::Preview,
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

/// A restart or crash report is answered for that update or crash only, and
/// the answer is saved: after a relaunch the same one stays answered, and the
/// next update's or crash's is offered again.
#[test]
fn an_answered_restart_or_crash_report_returns_only_for_the_next_one() {
    let shared = Shared::default();
    let mut connection = Connection::new(&shared);
    // An offer waits one opening after it is answered, and a day's tip
    // outranks it before anything is typed.
    let reopen = |connection: &mut Connection| {
        connection.open(false);
        connection.open(false);
        connection.act(PickerIntent::Type { query: "vale".into() }).unwrap();
    };
    let offered = |connection: &mut Connection, offers: Vec<NoticePrompt>, crash_report: Option<u64>| {
        let context = PickerIntent::NoticeContext {
            offers,
            completed_deliveries: 0,
            crash_report,
        };
        connection
            .act(context)
            .unwrap()
            .screen
            .notice
            .filter(|notice| notice.prompt.is_some())
    };
    let answer = |connection: &mut Connection, notice: PickerNotice, feedback: NoticeFeedback| {
        let feedback = PickerIntent::NoticeFeedback {
            opening: notice.opening,
            prompt: notice.prompt.unwrap(),
            feedback,
        };
        connection.act(feedback).unwrap();
    };
    let (first_crash, next_crash) = (1_700_000_000, 1_700_000_060);

    reopen(&mut connection);
    let crash = offered(&mut connection, Vec::new(), Some(first_crash)).unwrap();
    assert_eq!(crash.prompt, Some(NoticePrompt::CrashReport));
    answer(&mut connection, crash, NoticeFeedback::Dismissed);

    // Relaunched with the same report still on disk: it stays answered.
    connection.relaunch(&shared);
    reopen(&mut connection);
    assert!(offered(&mut connection, Vec::new(), Some(first_crash)).is_none());
    // Ibis crashed again: the next report is offered under the same prompt.
    let crash = offered(&mut connection, Vec::new(), Some(next_crash)).unwrap();
    assert_eq!(crash.prompt, Some(NoticePrompt::CrashReport));
    answer(&mut connection, crash, NoticeFeedback::Answered);

    connection.relaunch(&shared);
    reopen(&mut connection);
    let restart = offered(&mut connection, vec![NoticePrompt::RestartToUpdate], Some(next_crash)).unwrap();
    assert_eq!(restart.prompt, Some(NoticePrompt::RestartToUpdate));
    answer(&mut connection, restart, NoticeFeedback::Dismissed);

    // Restarted into the update: no restart is offered, and that is saved.
    connection.relaunch(&shared);
    reopen(&mut connection);
    assert!(offered(&mut connection, Vec::new(), None).is_none());
    // The next update offers a restart again after the next launch.
    connection.relaunch(&shared);
    reopen(&mut connection);
    let restart = offered(&mut connection, vec![NoticePrompt::RestartToUpdate], None).unwrap();
    assert_eq!(restart.prompt, Some(NoticePrompt::RestartToUpdate));
}

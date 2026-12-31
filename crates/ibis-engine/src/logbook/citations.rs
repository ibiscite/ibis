//! Check a project's keys before a citation leaves, reusing the opening read
//! only while the file matches it. Missing entries join the project's `.bib`
//! after delivery, so a slow save need not hold up another Return.
//!
//! Each reference has a row on disk from before its citation is granted until
//! the file holds it, because no later check of the document finds one that is
//! only missing from the `.bib`. The rows are the only memory of what is
//! missing, also across a crash, and what the person sees and decides on.
use super::{Logbook, Undo};
use crate::ProjectRead;
use crate::catalogue::{self, Audience};
use crate::events::Subscription;
use crate::service::PreparedCitation;
use crate::settings::{self, Settings, writings::Writing};
use crate::write::project::{self, Unsettled};
use crate::write::{Proposals, WriteProblem};
use ibis_core::citable::CitableFields;
use ibis_core::contract::events::{Event, ProjectNotice};
use ibis_core::contract::home::UndoOffer;
use ibis_core::contract::picker::{DeliveryId, ProjectOpenReference, ProjectReferenceAction, ProjectReferenceDecision};
use ibis_core::contract::write::WriteTarget;
use ibis_core::contract::{
    CitationError, CitationKey, CitationKeySource, EngineError, ErrorCode, Fingerprint, ItemRef, Language, LibraryId,
    Record,
};
use ibis_core::model::strip_markup;
use ibis_os::{panic_guard, sync::MutexExt};
use ibis_sources::project::another_work;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

/// Files whose keys stay in memory; the one used longest ago goes first.
const MAX_FILES: usize = 4;
/// Quitting waits this long. What is left has its row and joins at the next start.
const QUIT_WAIT: Duration = Duration::from_secs(2);
/// One cited reference on its way to a project's `.bib`. It holds no more of
/// the reference than its entry will.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    delivery: DeliveryId,
    project: String,
    /// The place of the `.bib` the project had when the paper was cited.
    file: Fingerprint,
    key: String,
    fields: Map<String, Value>,
    /// The project adds what is cited. Otherwise the file is only compared, and
    /// the row goes unless the file gives the key to another work.
    add: bool,
    /// The app sent the citation, or the person said to add the reference.
    /// Otherwise it is on its way, or nobody knows whether it arrived.
    wanted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trouble: Option<Trouble>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Trouble {
    /// The file gives the key to this work.
    Clash(String),
    Problem(WriteProblem),
}

type RowId = (DeliveryId, String);

impl Row {
    fn id(&self) -> RowId {
        (self.delivery.clone(), self.key.clone())
    }

    fn record(&self) -> Option<Record> {
        Some(Record {
            id: ItemRef {
                library: LibraryId::new("project").ok()?,
                key: self.key.clone(),
            },
            added_at: None,
            csl: self.fields.clone().into(),
            citation_keys: vec![CitationKey {
                value: self.key.clone(),
                source: CitationKeySource::Ibis,
            }],
            aliases: Vec::new(),
            warnings: Vec::new(),
            identifiers: Vec::new(),
            parent_missing: false,
        })
    }

    /// Nobody needs a comparison for a citation that may not have arrived, or
    /// with a file the project no longer has.
    fn matters(&self, saved: Option<&Settings>) -> bool {
        self.add || self.wanted && !self.moved(saved)
    }

    /// The file gives the key to `other`.
    fn clash(&self, other: &Record) -> Trouble {
        Trouble::Clash(title(other.csl.to_map().get("title"), &self.key))
    }

    /// The `.bib` its project has now.
    fn current<'a>(&self, saved: Option<&'a Settings>) -> Option<&'a Path> {
        let mut writings = saved?.device.writings.iter();
        writings
            .find(|writing| writing.name == self.project)?
            .bibliography
            .as_deref()
    }

    /// The project has another file since, or none: only the person knows
    /// where the reference belongs.
    fn moved(&self, saved: Option<&Settings>) -> bool {
        saved.is_some() && self.current(saved).map(place).as_ref() != Some(&self.file)
    }

    fn title(&self) -> String {
        title(self.fields.get("title"), &self.key)
    }

    /// Two papers can have one key, in one library after the other.
    fn same_paper(&self, other: &Row) -> bool {
        self.key == other.key && self.fields == other.fields
    }
}

/// The additions of one settings profile, shared by every connection.
#[derive(Clone)]
pub(crate) struct Additions(Arc<Shared>);

struct Shared {
    settings: PathBuf,
    /// The rows as last read or written. Held while the file changes.
    rows: Mutex<Vec<Row>>,
    state: Mutex<State>,
    /// One look at a time, so an older one never replaces a newer one.
    looking: Mutex<()>,
    idle: Condvar,
}

/// The last addition to a project's file, while Undo of it stands.
struct LastAddition {
    offer: UndoOffer,
    project: String,
    file: PathBuf,
}

#[derive(Default)]
struct State {
    files: Vec<File>,
    /// Deliveries whose answer may still come.
    flying: Vec<DeliveryId>,
    open: Vec<Open>,
    /// What to say once the file holds what the person asked to add.
    asked: Vec<(Vec<RowId>, String)>,
    undo: Option<LastAddition>,
    notice: Option<ProjectNotice>,
    desktops: Vec<Weak<Subscription>>,
    awaiting_confirmation: usize,
    language: Language,
}

struct File {
    path: PathBuf,
    read: Option<ProjectRead>,
    /// Someone wants the file read and settled.
    wanted: bool,
    /// Its one worker is at it. The earlier answer stands until then.
    running: bool,
}

/// Rows with one reason, as the person sees them.
struct Open {
    rows: Vec<RowId>,
    /// Those of the paper it names. It only counts the others.
    named: Vec<RowId>,
    /// Where Add and Try Again write.
    path: Option<PathBuf>,
    key: String,
    project: String,
    view: ProjectOpenReference,
}

impl State {
    fn event(&self) -> Event {
        Event::ProjectAdditions {
            undo: self.undo.as_ref().map(|undo| undo.offer.clone()),
            open: self.open.iter().map(|open| open.view.clone()).collect(),
            notice: self.notice.clone(),
        }
    }

    fn publish(&mut self) {
        let event = self.event();
        self.desktops.retain(|desktop| {
            let Some(desktop) = desktop.upgrade() else { return false };
            desktop.view(event.clone());
            true
        });
    }

    fn say(&mut self, text: String) {
        // The app shows each number once, also after the engine restarts.
        let id = self.notice.as_ref().map_or(0, |notice| notice.id + 1);
        let id = id.max(crate::service::now_ms());
        self.notice = Some(ProjectNotice { id, text });
    }
}

impl Additions {
    pub fn new(settings: PathBuf) -> Self {
        let rows = Logbook::beside(&settings)
            .deliveries()
            .map(|d| d.rows)
            .unwrap_or_default();
        Self(Arc::new(Shared {
            settings,
            rows: Mutex::new(rows),
            state: Mutex::default(),
            looking: Mutex::default(),
            idle: Condvar::new(),
        }))
    }

    /// Read a project's keys in the background for the citations to come, and
    /// add what the file still lacks.
    pub fn learn(&self, path: &Path) {
        self.0.want(path);
    }

    /// The background read saves a parse only while its file still matches.
    pub fn current(&self, path: &Path) -> ProjectRead {
        let known = self.0.kept(path);
        if let Some(read) = known.as_ref().filter(|read| read.is_current()) {
            return read.clone();
        }
        let read = project::keys(path, known.as_ref());
        if read.problem().is_none() {
            self.0.keep(path, &read);
        }
        read
    }

    /// Whether this citation's keys are looked up in the project's `.bib`.
    pub fn wants(writing: &Writing, citation: &PreparedCitation) -> bool {
        writing.bibliography.is_some()
            && citation.uses_citation_keys()
            && citation.result().copy_content(citation.records().count()).is_some()
    }

    /// Write down what a citation will owe the project's `.bib`, before it is
    /// granted. The rows also reserve their keys: refused when the file, or an
    /// open row for it, gives one to another work.
    pub fn owe(
        &self,
        delivery: &DeliveryId,
        target: WriteTarget,
        writing: &Writing,
        citation: &PreparedCitation,
    ) -> Result<Owed, EngineError> {
        let path = writing.bibliography.clone().ok_or(ErrorCode::BadInput)?;
        let file = place(&path);
        let mut cited = Vec::new();
        for record in citation.records() {
            let key = record.citation_key().ok().flatten().ok_or(ErrorCode::BadInput)?;
            let fields = CitableFields::for_shared_file(record.csl.to_map());
            let Ok(Value::Object(fields)) = serde_json::to_value(fields) else {
                return Err(ErrorCode::BadInput.into());
            };
            cited.push((
                record,
                Row {
                    delivery: delivery.clone(),
                    project: writing.name.clone(),
                    file: file.clone(),
                    key: key.to_owned(),
                    fields,
                    add: writing.appends(),
                    wanted: false,
                    trouble: None,
                },
            ));
        }
        self.0.state.recover_lock().flying.push(delivery.clone());
        let mut owed = Owed {
            additions: self.clone(),
            delivery: delivery.clone(),
            path,
            written: false,
            granted: false,
        };
        let mut refused = None;
        let mut cache = self.0.rows.recover_lock();
        let mut next = Vec::new();
        Logbook::beside(&self.0.settings)
            .dispatch(|held| {
                let rows = &held.rows;
                let taken = cited.iter().any(|(record, new)| {
                    rows.iter()
                        .filter(|row| row.file == file && row.key == new.key)
                        // The file itself has that key: nothing waits for it.
                        .filter(|row| !matches!(row.trouble, Some(Trouble::Clash(_))))
                        .filter_map(Row::record)
                        .any(|open| another_work(&open, record))
                });
                if taken {
                    refused = Some(EngineError::citation(CitationError::ConflictingKey));
                } else if rows.iter().any(|row| row.delivery == *delivery) || !held.reserve(delivery, target) {
                    refused = Some(ErrorCode::AlreadyDelivered.into());
                } else {
                    held.cited(file, delivery.clone());
                    held.rows.extend(cited.into_iter().map(|(_, row)| row));
                }
                next.clone_from(&held.rows);
                refused.is_none()
            })
            .map_err(|_| ErrorCode::SourceUnavailable)?;
        *cache = next;
        drop(cache);
        owed.written = refused.is_none();
        if owed.written {
            // This citation may rest on the entry that Undo would take out again.
            let mut state = self.0.state.recover_lock();
            if state.undo.take_if(|undo| undo.file == owed.path).is_some() {
                state.publish();
            }
        }
        refused.map_or(Ok(owed), Err)
    }

    /// Do what the person chose for what they saw; nothing when it has changed
    /// since. Returns a search for the picker.
    pub fn decide(&self, id: &Fingerprint, decision: ProjectReferenceDecision) -> Result<Option<String>, EngineError> {
        use ProjectReferenceDecision::*;
        let (rows, path, project, language) = {
            let state = self.0.state.recover_lock();
            let Some(open) = state.open.iter().find(|open| open.view.id == *id) else {
                return Ok(None);
            };
            if !open.view.actions.iter().any(|action| action.decision == decision) {
                return Err(ErrorCode::BadInput.into());
            }
            if decision == OpenReference {
                return Ok(Some(open.key.clone()));
            }
            // Nobody gives up a paper that the message only counts.
            let rows = if decision == Dismiss { &open.named } else { &open.rows };
            (rows.clone(), open.path.clone(), open.project.clone(), state.language)
        };
        let path = match decision {
            Dismiss => None,
            // Without a place to write, the rows stay as they are.
            _ => Some(path.ok_or(ErrorCode::SourceUnavailable)?),
        };
        if path.is_some() {
            let added = about(language, "picker-project-added", &project, &self.0.titles(&rows));
            self.0.state.recover_lock().asked.push((rows.clone(), added));
        }
        self.0
            .change(|open| {
                match &path {
                    None => open.retain(|row| !rows.contains(&row.id())),
                    Some(path) => {
                        for row in open.iter_mut().filter(|row| rows.contains(&row.id())) {
                            (row.file, row.add, row.wanted, row.trouble) = (place(path), true, true, None);
                        }
                    }
                }
                true
            })
            .map_err(|_| ErrorCode::SourceUnavailable)?;
        self.0.refresh();
        if let Some(path) = path {
            self.0.want(&path);
        }
        Ok(None)
    }

    /// The project the change went into, while its Undo stands: nothing was
    /// cited from the file since.
    pub fn offers(&self, change: &Fingerprint) -> Option<String> {
        let state = self.0.state.recover_lock();
        let undo = state.undo.as_ref().filter(|undo| undo.offer.change == *change);
        undo.map(|undo| undo.project.clone())
    }

    pub fn still_undoes(&self, token: &Fingerprint) -> bool {
        let store = Proposals::beside(&self.0.settings);
        crate::write::undo::offer(&store, token).is_some()
    }

    pub fn undone(&self, token: &Fingerprint) {
        let mut state = self.0.state.recover_lock();
        if state.undo.as_ref().is_some_and(|undo| undo.offer.change == *token) {
            state.undo = None;
            state.publish();
        }
    }

    pub(crate) fn problem_for(&self, project: &str) -> Option<ProjectOpenReference> {
        let state = self.0.state.recover_lock();
        state.open.iter().find(|o| o.project == project).map(|o| o.view.clone())
    }

    pub(crate) fn awaiting_confirmation(&self) -> usize {
        self.0.state.recover_lock().awaiting_confirmation
    }

    pub fn set_awaiting_confirmation(&self, count: usize) {
        self.0.state.recover_lock().awaiting_confirmation = count;
    }

    /// An external edit can move the project while its old file is being read.
    /// Once settings are readable again, ask before writing to the new file.
    pub(crate) fn settings_changed(&self) {
        if !self.0.rows.recover_lock().is_empty() {
            self.0.refresh();
        }
    }

    pub fn listen(&self, desktop: &Arc<Subscription>, language: Language) {
        let loaded = settings::load(&self.0.settings);
        let _ = self.0.change(|rows| {
            let before = rows.len();
            rows.retain(|row| row.matters(loaded.cites().ok()));
            rows.len() < before
        });
        let mut rows = self.0.rows.recover_lock().clone();
        let restored = self.0.last(loaded.cites().ok(), language);
        let first = {
            let mut state = self.0.state.recover_lock();
            state.desktops.retain(|desktop| desktop.strong_count() > 0);
            let first = state.desktops.is_empty();
            state.desktops.push(Arc::downgrade(desktop));
            state.language = language;
            if first {
                // What an earlier app was told is shown, not said again.
                let told: Vec<_> = rows.iter().filter(|row| row.trouble.is_some()).cloned().collect();
                state.undo = restored;
                state.open = view(&told, &[], loaded.cites().ok(), language);
                state.notice = None;
            }
            first
        };
        self.0.refresh();
        if first {
            if let Some(message) = Proposals::beside(&self.0.settings).interrupted(language) {
                let mut state = self.0.state.recover_lock();
                state.say(message);
                state.publish();
            }
            // Citations an earlier engine did not finish.
            rows.retain(|row| row.wanted);
            for writing in loaded.cites().iter().flat_map(|saved| &saved.device.writings) {
                if let Some(path) = &writing.bibliography
                    && rows.iter().any(|row| row.file == place(path))
                {
                    self.0.want(path);
                }
            }
        }
    }

    /// Say what a write found out after its own answer, also one by another program.
    pub(crate) fn tell(&self) {
        Proposals::beside(&self.0.settings).watch_replaced();
        let mut state = self.0.state.recover_lock();
        if state.desktops.iter().any(|desktop| desktop.strong_count() > 0)
            && let Some(message) = Proposals::beside(&self.0.settings).news(state.language)
        {
            state.say(message);
            state.publish();
        }
    }

    pub fn close(&self) {
        let until = Instant::now() + QUIT_WAIT;
        loop {
            let adding = |row: &Row| row.add && row.wanted && row.trouble.is_none();
            if !self.0.rows.recover_lock().iter().any(adding) {
                return;
            }
            let state = self.0.state.recover_lock();
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || !state.files.iter().any(|file| file.running) {
                return;
            }
            drop(self.0.idle.wait_timeout(state, left));
        }
    }
}

impl super::delivery::Deliveries {
    fn cited(&mut self, file: Fingerprint, delivery: DeliveryId) {
        self.latest.retain(|(path, _)| path != &file);
        self.latest.push((file, delivery));
        if self.latest.len() > super::delivery::MAX_KEPT {
            self.latest.remove(0);
        }
    }
}

impl Shared {
    fn last(&self, settings: Option<&Settings>, language: Language) -> Option<LastAddition> {
        let store = Proposals::beside(&self.settings);
        let book = store.logbook();
        let held = book.deliveries().ok()?;
        let (change, record) = book
            .undoable()
            .into_iter()
            .rev()
            .find(|(_, record)| matches!(record.change.undo, Undo::Picker { .. }))?;
        let Undo::Picker { project, delivery } = record.change.undo else {
            return None;
        };
        let file = record.change.steps.first()?.document.file()?.to_owned();
        let writing = settings?.device.writings.iter().find(|w| w.name == project)?;
        if writing.bibliography.as_ref() != Some(&file) || !held.latest.contains(&(place(&file), delivery)) {
            return None;
        }
        let label = catalogue::text_in(language, "picker-project-undo", None, &[("project", &project)])?;
        Some(LastAddition {
            offer: UndoOffer { change, label },
            project,
            file,
        })
    }

    fn change(&self, change: impl FnOnce(&mut Vec<Row>) -> bool) -> io::Result<()> {
        let mut rows = self.rows.recover_lock();
        let mut now = Vec::new();
        Logbook::beside(&self.settings).dispatch(|held| {
            now = std::mem::take(&mut held.rows);
            let was: std::collections::HashSet<_> =
                now.iter().map(|row| (row.file.clone(), row.delivery.clone())).collect();
            if !change(&mut now) {
                return false;
            }
            for row in &now {
                if !was.contains(&(row.file.clone(), row.delivery.clone())) {
                    held.cited(row.file.clone(), row.delivery.clone());
                }
            }
            held.rows.clone_from(&now);
            true
        })?;
        *rows = now;
        Ok(())
    }

    fn kept(&self, path: &Path) -> Option<ProjectRead> {
        let state = self.state.recover_lock();
        state.files.iter().find(|file| file.path == path)?.read.clone()
    }

    fn titles(&self, ids: &[RowId]) -> Vec<String> {
        let rows = self.rows.recover_lock();
        let titles = rows.iter().filter(|row| ids.contains(&row.id())).map(Row::title);
        let mut distinct = Vec::new();
        for title in titles {
            if !distinct.contains(&title) {
                distinct.push(title);
            }
        }
        distinct
    }

    /// Have the file read and settled by its one worker.
    fn want(self: &Arc<Self>, path: &Path) {
        let forgotten = {
            let mut state = self.state.recover_lock();
            let known = state.files.iter().position(|file| file.path == path);
            let mut file = known.map_or_else(
                || File {
                    path: path.to_path_buf(),
                    read: None,
                    wanted: false,
                    running: false,
                },
                |index| state.files.remove(index),
            );
            file.wanted = true;
            let running = std::mem::replace(&mut file.running, true);
            state.files.push(file);
            if running {
                return;
            }
            let idle = state.files.iter().position(|file| !file.running);
            idle.filter(|_| state.files.len() > MAX_FILES)
                .map(|index| state.files.remove(index))
        };
        // A large file's records take a moment to free: not under the lock.
        drop(forgotten);
        let (shared, wanted) = (Arc::clone(self), path.to_path_buf());
        let spawned = std::thread::Builder::new()
            .name("ibis-project-bib".into())
            .spawn(move || shared.run(&wanted));
        if spawned.is_err() {
            self.run(path);
        }
    }

    fn run(self: &Arc<Self>, path: &Path) {
        loop {
            {
                let mut state = self.state.recover_lock();
                let file = state.files.iter_mut().find(|file| file.path == path);
                if let Some(file) = file {
                    file.running = std::mem::take(&mut file.wanted);
                    if file.running {
                        drop(state);
                        self.settle(path);
                        continue;
                    }
                }
            }
            self.idle.notify_all();
            return;
        }
    }

    /// Read the file and bring it to hold every row that is wanted there. Safe
    /// at any time: it starts from the rows and the file as they are.
    fn settle(self: &Arc<Self>, path: &Path) {
        let real = settings::real_place(&self.settings, path);
        let file = place(path);
        if real != path {
            // The file was away when it was cited for. Now its real place is known.
            let _ = self.change(|rows| {
                for row in rows.iter_mut().filter(|row| row.file == file) {
                    row.file = place(&real);
                }
                true
            });
            return self.want(&real);
        }
        let _ = self.change(|_| false);
        let mut rows = self.rows.recover_lock().clone();
        let loaded = settings::load_at_once(&self.settings);
        // Another project may still use the file this one had.
        rows.retain(|row| row.wanted && row.file == file && !row.moved(loaded.cites().ok()));
        let (mut rows, compared): (Vec<_>, Vec<_>) = rows.into_iter().partition(|row| row.add);
        let mut seen = None;
        if rows.is_empty() {
            let read = project::keys(path, self.kept(path).as_ref());
            // The last good answer is better than none.
            if read.problem().is_none() {
                self.keep(path, &read);
                seen = Some(read);
            }
        }
        // Projects can share a file. Undo takes back what one of them added.
        while let Some(project) = rows.first().map(|row| row.project.clone()) {
            let (its, others) = rows.into_iter().partition(|row| row.project == project);
            rows = others;
            self.add(path, &its, &mut seen);
        }
        self.compare(seen.as_ref(), &compared);
        self.refresh();
    }

    fn keep(&self, path: &Path, read: &ProjectRead) {
        let mut state = self.state.recover_lock();
        let file = state.files.iter_mut().find(|file| file.path == path);
        let replaced = file.and_then(|file| file.read.replace(read.clone()));
        drop(state);
        drop(replaced);
    }

    /// Bring the file to hold one project's rows.
    fn add(&self, path: &Path, rows: &[Row], seen: &mut Option<ProjectRead>) {
        let file = place(path);
        let records: Vec<_> = rows.iter().filter_map(Row::record).collect();
        let proposals = Proposals::beside(&self.settings);
        let previous = self.kept(path);
        // The project can get another file while this one is slow. Settings that cannot be read don't say.
        let stands = || {
            let saved = settings::load_at_once(&self.settings);
            saved.cites().is_ok_and(|saved| !rows[0].moved(Some(saved)))
        };
        let undo = if rows.iter().all(|row| row.delivery == rows[0].delivery) {
            Undo::Picker {
                project: rows[0].project.clone(),
                delivery: rows[0].delivery.clone(),
            }
        } else {
            Undo::Here
        };
        let settled = panic_guard::attempt(|| {
            project::settle(&proposals, path, previous.as_ref(), &records, undo, &stands, |read| {
                self.keep(path, read);
                *seen = Some(read.clone());
            })
        });
        let stands = stands();
        // After a crash of its own, the rows stay for the next time.
        if let Ok(settled) = settled {
            let _ = self.change(|open| {
                open.retain_mut(|row| {
                    let id = row.id();
                    let Some(place) = rows.iter().position(|tried| tried.id() == id && row.file == file) else {
                        return true;
                    };
                    // A result for the old file cannot settle the reference or
                    // offer a retry while the project's destination is unknown.
                    if !stands {
                        return true;
                    }
                    let Some((_, why)) = settled.open.iter().find(|(open, _)| *open == place) else {
                        return false;
                    };
                    row.trouble = match why {
                        Unsettled::Clash(other) => Some(row.clash(other)),
                        Unsettled::Problem(problem) => Some(Trouble::Problem(*problem)),
                        Unsettled::Withdrawn => None,
                    };
                    true
                });
                true
            });
            if let Some(change) = settled.undo {
                let loaded = settings::load_at_once(&self.settings);
                let language = self.state.recover_lock().language;
                if let Some(last) = self.last(loaded.cites().ok(), language)
                    && last.offer.change == change
                {
                    let mut state = self.state.recover_lock();
                    if !self
                        .rows
                        .recover_lock()
                        .iter()
                        .any(|row| row.file == file && row.trouble.is_none())
                    {
                        state.undo = Some(last);
                    }
                }
            }
        } else {
            let _ = self.change(|open| {
                for row in open
                    .iter_mut()
                    .filter(|row| rows.iter().any(|tried| tried.id() == row.id()))
                {
                    row.trouble = Some(Trouble::Problem(WriteProblem::NotWritten));
                }
                true
            });
        }
    }

    /// Keep only the rows whose key the file gives to another work. Without a
    /// read of the file they all wait for the next one.
    fn compare(&self, read: Option<&ProjectRead>, rows: &[Row]) {
        let Some(read) = read.filter(|_| !rows.is_empty()) else {
            return;
        };
        let _ = self.change(|open| {
            open.retain_mut(|row| {
                if !rows.iter().any(|compared| compared.id() == row.id()) {
                    return true;
                }
                let cited = row.record();
                let other = read
                    .named(&row.key)
                    .find(|other| cited.as_ref().is_some_and(|cited| another_work(other, cited)));
                row.trouble = other.map(|other| row.clash(other));
                row.trouble.is_some()
            });
            true
        });
    }

    /// Work out again what is open, and tell the desktop app. What is new is
    /// also said once in passing.
    fn refresh(&self) {
        let _looking = self.looking.recover_lock();
        let loaded = settings::load_at_once(&self.settings);
        let rows = self.rows.recover_lock().clone();
        let mut state = self.state.recover_lock();
        let open = view(&rows, &state.flying, loaded.cites().ok(), state.language);
        let known = |open: &&Open| !state.open.iter().any(|old| old.view.id == open.view.id);
        let mut news = open.iter().find(known).map(|open| open.view.text.clone());
        state.asked.retain(|(asked, added)| {
            let waiting = rows.iter().any(|row| asked.contains(&row.id()));
            if !waiting {
                news.get_or_insert_with(|| added.clone());
            }
            waiting
                && rows
                    .iter()
                    .any(|row| row.trouble.is_none() && asked.contains(&row.id()))
        });
        state.open = open;
        if let Some(news) = news {
            state.say(news);
        }
        state.publish();
    }
}

/// References a citation owes the project's `.bib`. The app's answer decides:
/// [`Self::arrived`] adds them and [`Self::failed`] forgets them. Lost without
/// an answer they stay open, and the person decides.
#[must_use]
pub(crate) struct Owed {
    additions: Additions,
    delivery: DeliveryId,
    path: PathBuf,
    /// This citation wrote its rows, so it may take them back.
    written: bool,
    granted: bool,
}

impl Owed {
    /// From here on the citation may arrive.
    pub fn granted(&mut self) {
        self.granted = true;
    }

    pub fn arrived(mut self) {
        self.granted = true;
        let shared = &self.additions.0;
        // Not saved, the row says that nobody knows: still in sight.
        let _ = shared.change(|rows| {
            for row in rows.iter_mut().filter(|row| row.delivery == self.delivery) {
                row.wanted = true;
            }
            true
        });
        shared.want(&self.path);
    }

    pub fn failed(mut self) {
        self.granted = false;
    }
}

impl Drop for Owed {
    fn drop(&mut self) {
        let shared = &self.additions.0;
        if self.written && !self.granted {
            let _ = shared.change(|rows| {
                rows.retain(|row| row.delivery != self.delivery);
                true
            });
        }
        shared.state.recover_lock().flying.retain(|id| *id != self.delivery);
        if self.written && self.granted {
            shared.refresh();
        }
    }
}

/// A project's file by its place, which settings keep resolved: no disk is asked.
fn place(path: &Path) -> Fingerprint {
    Fingerprint::of_bytes(ibis_sources::disk_path(path).as_os_str().as_encoded_bytes())
}

fn view(rows: &[Row], flying: &[DeliveryId], saved: Option<&Settings>, language: Language) -> Vec<Open> {
    enum Why<'a> {
        Moved,
        Unconfirmed,
        Trouble(&'a Trouble),
    }
    let mut groups: Vec<(String, Why, Option<PathBuf>, Vec<&Row>)> = Vec::new();
    let shown = |row: &&Row| !flying.contains(&row.delivery) && row.matters(saved);
    for row in rows.iter().filter(shown) {
        let moved = row.moved(saved);
        let (group, why) = match &row.trouble {
            _ if moved => (String::new(), Why::Moved),
            _ if !row.wanted => (String::from(row.delivery.clone()), Why::Unconfirmed),
            None => continue,
            Some(trouble @ Trouble::Clash(other)) => (format!("{}\n{other}", row.key), Why::Trouble(trouble)),
            Some(trouble @ Trouble::Problem(problem)) => (format!("{problem:?}"), Why::Trouble(trouble)),
        };
        let group = format!("{moved}\n{}\n{group}", row.project);
        match groups.iter_mut().find(|(name, ..)| *name == group) {
            Some((.., rows)) => rows.push(row),
            None => groups.push((group, why, row.current(saved).map(Path::to_path_buf), vec![row])),
        }
    }
    let groups = groups.into_iter();
    groups
        .filter_map(|(_, why, path, rows)| {
            use ProjectReferenceDecision::*;
            let first = rows.first()?;
            let project = first.project.clone();
            let mut titles: Vec<String> = Vec::new();
            for (place, row) in rows.iter().enumerate() {
                if !rows[..place].iter().any(|earlier| earlier.same_paper(row)) {
                    titles.push(row.title());
                }
            }
            let about = |message| about(language, message, &project, &titles);
            let file = path.as_deref().and_then(Path::file_name).unwrap_or_default();
            let file = file.to_string_lossy();
            let (text, solve) = match why {
                Why::Moved => (about("picker-project-moved"), path.as_ref().map(|_| Add)),
                Why::Unconfirmed => (about("picker-project-unconfirmed"), Some(Add)),
                Why::Trouble(Trouble::Clash(other)) => (
                    catalogue::say(
                        language,
                        "picker-project-clash",
                        &[
                            ("key", &first.key),
                            ("project", &project),
                            ("file", &file),
                            ("other", other),
                            ("title", &titles[0]),
                        ],
                    ),
                    Some(OpenReference),
                ),
                Why::Trouble(Trouble::Problem(problem)) => {
                    let message = &problem.problem().info.message;
                    // Those fixes speak to an app that proposed the change.
                    let named = |id| catalogue::say(language, id, &[("file", &file)]);
                    let why = match problem {
                        WriteProblem::Changed | WriteProblem::KeyTaken => catalogue::say(language, &message.id, &[]),
                        WriteProblem::Unreadable | WriteProblem::TooLarge => named("picker-project-unreadable"),
                        WriteProblem::NotWritten => named("picker-project-unwritable"),
                        _ => catalogue::message_in(language, message, Audience::App),
                    };
                    let solve = match problem {
                        WriteProblem::KeyTaken => Some(OpenReference),
                        // Only the file itself can change that, and then the next look adds it.
                        WriteProblem::Damaged | WriteProblem::KeptByBetterBibtex => None,
                        _ => Some(TryAgain),
                    };
                    (format!("{} {why}", about("picker-project-missing")), solve)
                }
            };
            let ids: Vec<_> = rows.iter().map(|row| row.id()).collect();
            let named = rows.iter().filter(|row| row.same_paper(first));
            let named = named.map(|row| row.id()).collect();
            let identity = serde_json::to_vec(&(&ids, &text)).ok()?;
            let action = |decision| ProjectReferenceAction {
                decision,
                label: catalogue::say(
                    language,
                    match decision {
                        TryAgain => "picker-try-again",
                        Add => "verify-add",
                        OpenReference => "home-open-reference",
                        Dismiss => "picker-dismiss",
                    },
                    &[],
                ),
            };
            Some(Open {
                rows: ids,
                named,
                path,
                key: first.key.clone(),
                view: ProjectOpenReference {
                    id: Fingerprint::of_bytes(&identity),
                    title: format!("{project}: {}", titles[0]),
                    text,
                    actions: solve.into_iter().chain([Dismiss]).map(action).collect(),
                },
                project,
            })
        })
        .collect()
}

fn about(language: Language, message: &str, project: &str, titles: &[String]) -> String {
    let first = titles.first().map_or("", String::as_str);
    let others = titles.len().saturating_sub(1);
    catalogue::count_with(language, message, others, &[("title", first), ("project", project)]).unwrap_or_default()
}

/// Short enough for two of them in one notification.
fn title(title: Option<&Value>, key: &str) -> String {
    const MOST: usize = 48;
    let title = title
        .and_then(Value::as_str)
        .map(strip_markup)
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| key.to_owned());
    if title.chars().count() <= MOST {
        return title;
    }
    format!("{}…", title.chars().take(MOST - 1).collect::<String>().trim_end())
}

#[test]
fn project_undo_survives_a_restart_until_the_next_citation() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = ibis_sources::real_path(dir.path())?;
    let path = root.join("project.bib");
    let chosen = ibis_sources::plain_path(&path);
    std::fs::write(&path, "% Invented\n")?;
    let settings = root.join("settings.json");
    std::fs::write(
        &settings,
        serde_json::json!({
            "schema_version":2,
            "writings":[{"name":"Invented atlas","format":"pandoc","bibliography":path}]
        })
        .to_string(),
    )?;
    let cite = |seed: &str| -> io::Result<()> {
        let delivery = DeliveryId::try_from(seed.repeat(32)).map_err(io::Error::other)?;
        let worker = Additions::new(settings.clone());
        worker.0.change(|rows| {
            rows.push(Row {
                delivery,
                project: "Invented atlas".into(),
                file: place(&chosen),
                key: "oak".into(),
                fields: Map::from_iter([
                    ("type".into(), "book".into()),
                    ("title".into(), "Invented trees".into()),
                ]),
                add: true,
                wanted: true,
                trouble: None,
            });
            true
        })?;
        worker.0.settle(&path);
        Ok(())
    };
    let offer = || {
        Additions::new(settings.clone())
            .0
            .last(settings::load_at_once(&settings).cites().ok(), Language::English)
    };
    cite("a")?;
    assert!(
        std::fs::read_to_string(&path)?.contains("oak"),
        "the project never received the entry"
    );
    let book = Logbook::beside(&settings);
    assert!(
        book.undoable()
            .iter()
            .any(|(_, r)| matches!(r.change.undo, Undo::Picker { .. })),
        "no project record"
    );
    assert!(offer().is_some(), "lost the offer on restart");
    cite("b")?;
    assert!(offer().is_none());
    Ok(())
}

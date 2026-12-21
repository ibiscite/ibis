//! One writer per device. SQLite keeps the outbox and replay cursors beside
//! the records they describe. The carrier can disappear without losing a save.
//!
//! Trashing an item is a local commit. A folder write sends the tombstone.
//! A peer acknowledgement confirms that the peer applied it. Compaction
//! replaces only this device's exchange prefix after all active peers confirm
//! the baseline. Old backups, retained PDFs, provider history and other copies
//! can still contain removed items. Retiring a peer stops waiting for it.
use super::log::{self, Head, Line, Payload};
use crate::library::{
    merge::{self, History},
    store::{LocalLibrary, install_pdf, read_pdf, unavailable},
};
use ibis_core::contract::{
    EngineError, ErrorCode, Fingerprint, LibraryId,
    events::{SyncHealth, SyncProblem},
};
use ibis_os::{atomic_file::AtomicFile, checked_file::resident};
use ibis_sources::{
    pdf,
    zotero_local::closed::{ClosedError, resident_folder, with_local_file},
};
use notify::{
    EventKind, RecommendedWatcher, RecursiveMode, Watcher,
    event::{AccessKind, AccessMode},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, EngineError>;
type Exchange<T> = std::result::Result<T, SyncProblem>;

/// The committed peer acknowledgement of this device's history. Times are
/// measured by this receiver. They are independent of the carrier's clock.
#[derive(Default, Serialize, Deserialize)]
struct Peer {
    seen: Option<Head>,
    applied: Option<Head>,
    acknowledgement: Option<Head>,
    acknowledged_at: Option<u64>,
    unconfirmed_since: Option<u64>,
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    joining: bool,
    review_restore: bool,
    peers: BTreeMap<String, Peer>,
    retired: BTreeSet<String>,
    sent: BTreeMap<String, Fingerprint>,
    acknowledged: BTreeMap<String, Head>,
    outgoing_files: BTreeSet<String>,
    checkpoint: Option<Head>,
    published: Option<Head>,
    health: SyncHealth,
}

pub struct Folder {
    root: PathBuf,
    device: String,
    library: LibraryId,
}

/// Peer detail for the local profile's Sync Settings. Only aggregate health
/// is carried on the public library stream.
pub struct PeerHealth {
    pub device: String,
    pub acknowledged_at: Option<u64>,
    pub unconfirmed_since: Option<u64>,
    pub retired: bool,
}

pub struct FolderWatch {
    root: PathBuf,
    watcher: RecommendedWatcher,
    registered: Vec<PathBuf>,
}

impl FolderWatch {
    /// Rearm before scanning after any wake or watcher loss. Some backends
    /// keep their registration on the old directory after an atomic rename.
    pub fn rearm(&mut self) -> notify::Result<()> {
        for path in self.registered.drain(..) {
            let _ = self.watcher.unwatch(&path);
        }
        let parent = self.root.ancestors().skip(1).find(|path| path.is_dir());
        for (path, mode) in parent
            .into_iter()
            .map(|path| (path, RecursiveMode::NonRecursive))
            .chain(
                self.root
                    .is_dir()
                    .then_some((self.root.as_path(), RecursiveMode::Recursive)),
            )
        {
            self.watcher.watch(path, mode)?;
            self.registered.push(path.to_owned());
        }
        Ok(())
    }
}

impl Folder {
    /// Start a carrier for the current library. All Ibis-owned history is
    /// seeded from the transaction journal on the first scan.
    pub fn seed(library: &mut LocalLibrary, folder: &Path) -> Result<Self> {
        Self::pair(library, folder, None)
    }

    /// Join the specified library in an empty local profile, or attach a
    /// restored copy of that same library under its new device ID.
    pub fn join(library: &mut LocalLibrary, folder: &Path, id: &LibraryId) -> Result<Self> {
        Self::pair(library, folder, Some(id))
    }

    /// Reopen a previously approved carrier even while it is unavailable.
    pub fn resume(library: &LocalLibrary) -> Result<Option<Self>> {
        if !paired(&library.db)? {
            return Ok(None);
        }
        library
            .db
            .query_row("SELECT folder,device FROM sync_state CROSS JOIN library", [], |row| {
                Ok(Self {
                    root: PathBuf::from(row.get::<_, String>(0)?),
                    device: row.get(1)?,
                    library: library.id.clone(),
                })
            })
            .map(Some)
            .map_err(unavailable)
    }

    pub fn peers(&self, library: &LocalLibrary) -> Result<Vec<PeerHealth>> {
        self.check_library(library)?;
        let state = read_state(&library.db)?;
        Ok(state
            .peers
            .into_iter()
            .map(|(device, peer)| PeerHealth {
                retired: state.retired.contains(&device),
                device,
                acknowledged_at: peer.acknowledged_at,
                unconfirmed_since: peer.unconfirmed_since,
            })
            .collect())
    }

    fn check_library(&self, library: &LocalLibrary) -> Result<()> {
        let paired = Self::resume(library)?;
        if paired.is_some_and(|folder| {
            folder.root == self.root && folder.device == self.device && folder.library == self.library
        }) {
            Ok(())
        } else {
            Err(ErrorCode::BadInput.into())
        }
    }

    fn pair(library: &mut LocalLibrary, folder: &Path, join: Option<&LibraryId>) -> Result<Self> {
        let root = resident_folder(folder).map_err(unavailable)?;
        let metadata = root.symlink_metadata().map_err(unavailable)?;
        if !metadata.is_dir()
            || !resident(&metadata)
            || root.starts_with(&library.root)
            || library.root.starts_with(&root)
        {
            return Err(ErrorCode::BadInput.into());
        }
        let id = join.unwrap_or(&library.id).clone();
        if !log::valid_id(id.as_str()) {
            return Err(ErrorCode::BadInput.into());
        }
        let tx = library
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS sync_state (
                 singleton INTEGER PRIMARY KEY CHECK(singleton=1), folder TEXT NOT NULL, state BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS sync_out (
                 counter INTEGER PRIMARY KEY, line BLOB NOT NULL
             );",
        )
        .map_err(unavailable)?;
        let existing: Option<String> = tx
            .query_row("SELECT folder FROM sync_state", [], |row| row.get(0))
            .optional()
            .map_err(unavailable)?;
        let path = root.to_str().ok_or(ErrorCode::BadInput)?.to_owned();
        let device: String = tx
            .query_row("SELECT device FROM library", [], |row| row.get(0))
            .map_err(unavailable)?;
        if !log::valid_id(&device) {
            return Err(ErrorCode::BadInput.into());
        }
        let exchange = Self {
            root,
            device,
            library: id,
        };
        if let Some(existing) = existing {
            if existing != path || exchange.library != library.id {
                return Err(ErrorCode::BadInput.into());
            }
        } else {
            let peers = exchange.logs().map_err(unavailable)?;
            if join.is_some() {
                // A join is scoped by a complete, validated first line, not by
                // the directory name or an arbitrary cloud conflict copy.
                if !peers.iter().any(|(device, path)| {
                    device != &exchange.device && first_line(path, &exchange.library, device).is_ok()
                }) {
                    return Err(ErrorCode::BadInput.into());
                }
            } else if !peers.is_empty() {
                return Err(ErrorCode::BadInput.into());
            }
            if exchange.library != library.id
                && tx
                    .execute(
                        "UPDATE library SET id=? WHERE NOT EXISTS(SELECT 1 FROM objects)",
                        [exchange.library.as_str()],
                    )
                    .map_err(unavailable)?
                    != 1
            {
                return Err(ErrorCode::BadInput.into());
            }
            let restored = join.is_some()
                && tx
                    .query_row("SELECT EXISTS(SELECT 1 FROM objects)", [], |row| row.get(0))
                    .map_err(unavailable)?;
            let data = serde_json::to_vec(&State {
                joining: join.is_some(),
                review_restore: restored,
                ..State::default()
            })
            .map_err(unavailable)?;
            tx.execute("INSERT INTO sync_state VALUES (1, ?, ?)", params![path, data])
                .map_err(unavailable)?;
        }
        tx.commit().map_err(unavailable)?;
        if exchange.library != library.id {
            let prior = std::mem::replace(&mut library.id, exchange.library.clone());
            library.publish_replacing(merge::committed(&library.db, &library.id)?, Some(prior), None)?;
        }
        Ok(exchange)
    }

    /// Signal a scan on a carrier edit or loss. The wake should coalesce
    /// readiness, as N1 does. All reads and replay stay in the scan.
    pub fn watch(&self, wake: impl Fn() + Send + 'static) -> notify::Result<FolderWatch> {
        let root = self.root.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if event.is_err()
                || event.is_ok_and(|event| {
                    event.need_rescan()
                        || (!matches!(event.kind, EventKind::Access(_))
                            || matches!(event.kind, EventKind::Access(AccessKind::Close(AccessMode::Write))))
                            && event
                                .paths
                                .iter()
                                .any(|path| path.starts_with(&root) || root.starts_with(path))
                })
            {
                wake();
            }
        })?;
        let mut watch = FolderWatch {
            root: self.root.clone(),
            watcher,
            registered: Vec::new(),
        };
        watch.rearm()?;
        Ok(watch)
    }

    /// Scan on join, wake, watcher loss and Retry.
    pub fn scan(&self, library: &mut LocalLibrary) -> Result<SyncHealth> {
        self.turn(library, None)
    }

    /// An explicit retirement takes effect in the next baseline. Retired
    /// peers retain their local data and must rejoin under a fresh device ID.
    pub fn compact(&self, library: &mut LocalLibrary, retire: &[String]) -> Result<SyncHealth> {
        self.turn(library, Some(retire))
    }

    pub fn restore_review(&self, library: &LocalLibrary) -> Result<Vec<History>> {
        self.check_library(library)?;
        let state = read_state(&library.db)?;
        if state.joining || !state.review_restore {
            return Ok(Vec::new());
        }
        unsent(&library.db, &state)
    }

    pub fn approve_restore(&self, library: &mut LocalLibrary, reviewed: &[History]) -> Result<()> {
        self.check_library(library)?;
        let tx = library
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        let mut state = read_state(&tx)?;
        if state.joining || !state.review_restore || reviewed.is_empty() || unsent(&tx, &state)? != reviewed {
            return Err(ErrorCode::BadInput.into());
        }
        state.review_restore = false;
        save_state(&tx, &state)?;
        tx.commit().map_err(unavailable)
    }

    fn turn(&self, library: &mut LocalLibrary, compact: Option<&[String]>) -> Result<SyncHealth> {
        self.check_library(library)?;
        let tx = library
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        let mut state = read_state(&tx)?;
        let time = now();
        let mut problem = self.receive(&tx, &mut state, time);
        if state.retired.contains(&self.device) {
            problem = Some(SyncProblem::Rejoin);
        }
        let histories = merge::histories(&tx)?;
        if state.joining && problem.is_none() {
            state.joining = false;
        }
        if !state.joining && state.review_restore && problem.is_none() {
            state.review_restore = !unsent(&tx, &state)?.is_empty();
            if state.review_restore {
                problem = Some(SyncProblem::Review);
            }
        }
        // Commit received history, cursors and newly staged local lines
        // before any carrier write. A retry can always reconstruct our file.
        if !pauses(problem) && !state.joining && !state.review_restore {
            let queued = self.queue(
                &tx,
                &mut state,
                &histories,
                if problem.is_none() { compact } else { None },
            )?;
            problem = queued.or(problem);
        }
        save_state(&tx, &state)?;
        tx.commit().map_err(unavailable)?;

        let tx = library
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        // A second local process may have completed a turn between commits.
        let mut state = read_state(&tx)?;
        let histories = merge::histories(&tx)?;
        if state.retired.contains(&self.device) {
            problem = Some(SyncProblem::Rejoin);
        }
        if !pauses(problem) && !state.joining && !state.review_restore {
            let written = match self.flush(&tx, &mut state, time, problem.is_none()) {
                Ok(()) => self.pdfs(&library.root, &histories, &mut state, time).err(),
                Err(problem) => Some(problem),
            };
            problem = written.or(problem);
        }
        state.health.local_saved = histories.len();
        state.health.conflicts = merge::review(&tx, &self.library)?.conflicts.len();
        state.health.waiting_for_peers = 0;
        state.health.last_peer_acknowledgement = None;
        for (id, peer) in &mut state.peers {
            if state.retired.contains(id) || confirmed(peer, state.published.as_ref()) {
                peer.unconfirmed_since = None;
            } else {
                peer.unconfirmed_since.get_or_insert(time);
                state.health.waiting_for_peers += 1;
            }
            state.health.last_peer_acknowledgement = state.health.last_peer_acknowledgement.max(peer.acknowledged_at);
        }
        state.health.problem = problem;
        if problem.is_some() {
            state.health.not_syncing_since.get_or_insert(time);
        } else {
            state.health.not_syncing_since = None;
        }
        let snapshot = merge::snapshot(&tx, crate::library::store::read_objects(&tx, &self.library)?)?;
        save_state(&tx, &state)?;
        tx.commit().map_err(unavailable)?;
        library.publish_replacing(snapshot, None, Some(state.health.clone()))?;
        Ok(state.health)
    }

    fn logs(&self) -> Exchange<Vec<(String, PathBuf)>> {
        if resident_folder(&self.root).map_err(|_| SyncProblem::Folder)? != self.root {
            return Err(SyncProblem::Folder);
        }
        let metadata = self.root.symlink_metadata().map_err(|_| SyncProblem::Folder)?;
        if !metadata.is_dir() || !resident(&metadata) {
            return Err(SyncProblem::Folder);
        }
        let mut logs = Vec::new();
        for entry in fs::read_dir(&self.root).map_err(|_| SyncProblem::Folder)? {
            let entry = entry.map_err(|_| SyncProblem::Folder)?;
            if let Some(device) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_suffix(".jsonl"))
                .filter(|id| log::valid_id(id))
            {
                if logs.len() == log::MAX_DEVICES {
                    return Err(SyncProblem::Limit);
                }
                logs.push((device.into(), entry.path()));
            }
        }
        logs.sort_unstable();
        Ok(logs)
    }

    fn receive(&self, tx: &Connection, state: &mut State, time: u64) -> Option<SyncProblem> {
        let logs = match self.logs() {
            Ok(logs) => logs,
            Err(problem) => return Some(problem),
        };
        let mut first_problem = None;
        for (device, path) in logs {
            if device == self.device || state.retired.contains(&device) || state.retired.contains(&self.device) {
                continue;
            }
            if state.peers.len() == log::MAX_DEVICES && !state.peers.contains_key(&device) {
                return Some(SyncProblem::Limit);
            }
            let problem = self.replay(tx, state, time, &device, &path).err();
            first_problem = first_problem.or(problem);
            if problem == Some(SyncProblem::Format) {
                return problem;
            }
        }
        first_problem
    }

    fn replay(&self, tx: &Connection, state: &mut State, time: u64, device: &str, path: &Path) -> Exchange<()> {
        let mut file = BufReader::new(open_log(path)?.ok_or(SyncProblem::Waiting)?);
        let mut bytes = Vec::new();
        let mut previous = None;
        let mut peer = state.peers.remove(device).unwrap_or_default();
        let result = (|| {
            while log::read_line(&mut file, &mut bytes)? {
                let line = Line::decode(&bytes, &self.library, device)?;
                let head = line.head(&bytes);
                let baseline = previous.is_none() && matches!(line.payload, Payload::Baseline { .. });
                if !baseline {
                    line.follows(previous.as_ref())?;
                }
                previous = Some(head.clone());
                if let Some(seen) = &peer.seen {
                    if head.counter < seen.counter {
                        continue;
                    }
                    if head.counter == seen.counter {
                        if &head != seen {
                            return Err(SyncProblem::Fork);
                        }
                        continue;
                    }
                    // A baseline can replace a prefix only once this receiver
                    // acknowledged it. A new receiver may start there.
                    line.follows(Some(seen))?;
                }
                match line.payload {
                    Payload::History { history } => {
                        self.apply(tx, state, &[history])?;
                        peer.applied = Some(head.clone());
                    }
                    Payload::Baseline { histories, retired } => {
                        self.apply(tx, state, &histories)?;
                        state.retired.extend(retired);
                        peer.applied = Some(head.clone());
                    }
                    Payload::Acknowledgement { applied } => {
                        if let Some(ack) = applied.get(&self.device) {
                            let own = out_line(tx, ack.counter).map_err(|_| SyncProblem::Folder)?;
                            if own.is_some_and(|out| Fingerprint::of_bytes(&out) == ack.digest)
                                && peer
                                    .acknowledgement
                                    .as_ref()
                                    .is_none_or(|prior| prior.counter < ack.counter)
                            {
                                peer.acknowledgement = Some(ack.clone());
                                peer.acknowledged_at = Some(time);
                            }
                        }
                    }
                }
                peer.seen = Some(head);
            }
            if !bytes.is_empty() || previous.as_ref() != peer.seen.as_ref() {
                return Err(SyncProblem::Waiting);
            }
            Ok(())
        })();
        if peer.seen.is_some() {
            state.peers.insert(device.into(), peer);
        }
        result
    }

    fn apply(&self, tx: &Connection, state: &mut State, histories: &[History]) -> Exchange<()> {
        tx.execute_batch("SAVEPOINT sync_line")
            .map_err(|_| SyncProblem::Folder)?;
        let mut received = Vec::new();
        let result = (|| {
            for history in histories {
                let item = history.item();
                let before = history_at(tx, &item.key)?;
                merge::replay_in(tx, &self.library, history)?;
                let after = history_at(tx, &item.key)?.ok_or(ErrorCode::Internal)?;
                if before.as_ref() == state.sent.get(&item.key) || after == history_digest(history)? {
                    received.push((item.key.clone(), after));
                }
            }
            Ok::<_, EngineError>(())
        })();
        if result.is_err() {
            tx.execute_batch("ROLLBACK TO sync_line")
                .map_err(|_| SyncProblem::Folder)?;
        }
        tx.execute_batch("RELEASE sync_line").map_err(|_| SyncProblem::Folder)?;
        result.map_err(|_| SyncProblem::Damaged)?;
        state.sent.extend(received);
        Ok(())
    }

    fn queue(
        &self,
        tx: &Connection,
        state: &mut State,
        histories: &[History],
        compact: Option<&[String]>,
    ) -> Result<Option<SyncProblem>> {
        if let Some(retire) = compact {
            if retire
                .iter()
                .any(|id| !state.peers.contains_key(id) || id == &self.device)
                || (state.checkpoint.is_some() && !retire.is_empty())
            {
                return Err(ErrorCode::BadInput.into());
            }
            if state.checkpoint.is_none()
                && state.peers.iter().all(|(id, peer)| {
                    state.retired.contains(id) || retire.contains(id) || confirmed(peer, state.published.as_ref())
                })
            {
                let retired: BTreeSet<_> = state.retired.iter().chain(retire).cloned().collect();
                let payload = Payload::Baseline {
                    histories: histories.to_vec(),
                    retired: retired.iter().cloned().collect(),
                };
                match self.enqueue(tx, payload)? {
                    Ok(head) => {
                        state.checkpoint = Some(head);
                        state.retired = retired;
                    }
                    Err(problem) => return Ok(Some(problem)),
                }
            }
        }
        for history in histories {
            let key = &history.item().key;
            let digest = history_digest(history)?;
            if state.sent.get(key) != Some(&digest) {
                if let Err(problem) = self.enqueue(
                    tx,
                    Payload::History {
                        history: history.clone(),
                    },
                )? {
                    return Ok(Some(problem));
                }
                for hash in history.pdf_hashes()? {
                    state.outgoing_files.insert(hash.as_str().to_owned());
                }
                state.sent.insert(key.clone(), digest);
            }
        }
        let applied = state
            .peers
            .iter()
            .filter(|(id, _)| !state.retired.contains(*id))
            .filter_map(|(id, peer)| Some((id.clone(), peer.applied.clone()?)))
            .collect();
        if state.acknowledged != applied || out_tail(tx)?.is_none() {
            if let Err(problem) = self.enqueue(
                tx,
                Payload::Acknowledgement {
                    applied: applied.clone(),
                },
            )? {
                return Ok(Some(problem));
            }
            state.acknowledged = applied;
        }
        Ok(None)
    }

    fn enqueue(&self, tx: &Connection, payload: Payload) -> Result<Exchange<Head>> {
        let tail = out_tail(tx)?;
        let previous = tail.map(|(counter, line)| Head {
            counter,
            digest: Fingerprint::of_bytes(&line),
        });
        let line = Line::new(&self.library, &self.device, previous.as_ref(), payload);
        let bytes = match line.encode() {
            Ok(bytes) => bytes,
            Err(problem) => return Ok(Err(problem)),
        };
        tx.execute("INSERT INTO sync_out VALUES (?, ?)", params![line.counter, &bytes])
            .map_err(unavailable)?;
        Ok(Ok(line.head(&bytes)))
    }

    fn flush(&self, tx: &Connection, state: &mut State, time: u64, may_compact: bool) -> Exchange<()> {
        let path = self.root.join(format!("{}.jsonl", self.device));
        let existing = open_log(&path)?;
        let mut read = existing.map(BufReader::new);
        let mut bytes = Vec::new();
        let mut prior: Option<Head> = None;
        let mut published = None;
        let mut offset = 0;
        if let Some(file) = &mut read {
            while log::read_line(file, &mut bytes)? {
                let line = Line::decode(&bytes, &self.library, &self.device)?;
                if !(prior.is_none() && matches!(line.payload, Payload::Baseline { .. })) {
                    line.follows(prior.as_ref())?;
                }
                if out_line(tx, line.counter).map_err(|_| SyncProblem::Folder)?.as_deref() != Some(&bytes) {
                    return Err(SyncProblem::Fork);
                }
                offset += bytes.len() as u64;
                let head = line.head(&bytes);
                if !matches!(line.payload, Payload::Acknowledgement { .. }) {
                    published = Some(head.clone());
                }
                prior = Some(head);
            }
        }
        let compact = state.checkpoint.as_ref().filter(|head| {
            may_compact
                && prior.as_ref().is_some_and(|written| written.counter >= head.counter)
                && state
                    .peers
                    .iter()
                    .all(|(id, peer)| state.retired.contains(id) || confirmed(peer, Some(head)))
        });
        let start = prior
            .as_ref()
            .map_or(state.health.compacted_through.unwrap_or(1), |head| head.counter + 1);
        let mut out = tx
            .prepare("SELECT line FROM sync_out WHERE counter>=? ORDER BY counter")
            .map_err(|_| SyncProblem::Folder)?;
        let mut rows = out
            .query([compact.map_or(start, |head| head.counter)])
            .map_err(|_| SyncProblem::Folder)?;
        let mut next = rows.next().map_err(|_| SyncProblem::Folder)?;
        if next.is_none() && bytes.is_empty() {
            if published != state.published {
                state.published = published;
                state.health.last_folder_write = Some(time);
            }
            return Ok(());
        }
        // Every complete existing line matched the durable outbox. An
        // incomplete tail is writable only if it matches the next line.
        if !bytes.is_empty()
            && !out_line(tx, start)
                .map_err(|_| SyncProblem::Folder)?
                .is_some_and(|line| line.starts_with(&bytes))
        {
            return Err(SyncProblem::Fork);
        }
        drop(read);
        let mut retained = Vec::new();
        let mut partial = bytes.len();
        let mut append = if compact.is_none() {
            Some(own_file(&path, offset, bytes.len())?)
        } else {
            None
        };
        while let Some(row) = next {
            let line: Vec<u8> = row.get(0).map_err(|_| SyncProblem::Folder)?;
            let decoded = Line::decode(&line, &self.library, &self.device)?;
            if !matches!(decoded.payload, Payload::Acknowledgement { .. }) {
                published = Some(decoded.head(&line));
            }
            if let Some(file) = &mut append {
                file.write_all(&line[partial..]).map_err(|_| SyncProblem::Folder)?;
                partial = 0;
            } else {
                if retained.len().saturating_add(line.len()) > log::MAX_LINE * 4 {
                    return Err(SyncProblem::Limit);
                }
                retained.extend(line);
            }
            next = rows.next().map_err(|_| SyncProblem::Folder)?;
        }
        if let Some(file) = append {
            file.sync_all().map_err(|_| SyncProblem::Folder)?;
            ibis_os::atomic_file::sync_directory(&path);
        } else if let Some(head) = compact {
            AtomicFile::new(&path, &retained)
                .and_then(AtomicFile::replace)
                .map_err(|_| SyncProblem::Folder)?;
            // Keep the private outbox. If the carrier rolls back to an
            // earlier copy it is still verifiable and safe to repair.
            state.health.compacted_through = Some(head.counter);
            state.checkpoint = None;
        }
        state.published = published;
        state.health.last_folder_write = Some(time);
        Ok(())
    }

    fn pdfs(&self, private: &Path, histories: &[History], state: &mut State, time: u64) -> Exchange<()> {
        let mut hashes = BTreeMap::new();
        for history in histories {
            for hash in history.pdf_hashes().map_err(|_| SyncProblem::Damaged)? {
                hashes.insert(hash.as_str().to_owned(), hash);
            }
        }
        state.health.outstanding_files = hashes.len();
        for (name, hash) in hashes {
            if let Ok(bytes) = read_pdf(private, &hash) {
                state.health.outstanding_files -= 1;
                if !state.outgoing_files.contains(&name) {
                    continue;
                }
                let path = self.blob(&self.device, &name, true)?.ok_or(SyncProblem::Folder)?;
                if open_log(&path)?.is_none() {
                    AtomicFile::new(&path, &bytes)
                        .and_then(AtomicFile::create)
                        .map_err(|_| SyncProblem::Folder)?;
                    state.health.last_folder_write = Some(time);
                }
            } else {
                let mut received = false;
                for device in state.peers.keys() {
                    if let Some(path) = self.blob(device, &name, false)?
                        && let Some(file) = open_log(&path)?
                    {
                        let mut bytes = Vec::new();
                        file.take(pdf::MAX_FILE_BYTES + 1)
                            .read_to_end(&mut bytes)
                            .map_err(|_| SyncProblem::Folder)?;
                        if bytes.len() as u64 > pdf::MAX_FILE_BYTES || Fingerprint::of_bytes(&bytes) != hash {
                            return Err(SyncProblem::Damaged);
                        }
                        install_pdf(private, &bytes).map_err(|_| SyncProblem::Damaged)?;
                        received = true;
                        break;
                    }
                }
                state.health.outstanding_files -= usize::from(received);
            }
        }
        Ok(())
    }

    fn blob(&self, device: &str, hash: &str, create: bool) -> Exchange<Option<PathBuf>> {
        let mut path = self.root.clone();
        for bit in [device, "pdf"] {
            path.push(bit);
            if create {
                match fs::create_dir(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(_) => return Err(SyncProblem::Folder),
                }
            }
            match path.symlink_metadata() {
                Ok(meta) if meta.is_dir() && resident(&meta) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                _ => return Err(SyncProblem::Folder),
            }
        }
        Ok(Some(path.join(format!("{hash}.pdf"))))
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn open_log(path: &Path) -> Exchange<Option<fs::File>> {
    with_local_file(
        path,
        Arc::new(|| false),
        Duration::from_secs(10),
        std::convert::identity,
    )
    .map_err(|problem| match problem {
        ClosedError::CloudOnly => SyncProblem::Waiting,
        _ => SyncProblem::Folder,
    })
}

fn first_line(path: &Path, library: &LibraryId, device: &str) -> Exchange<()> {
    let mut file = BufReader::new(open_log(path)?.ok_or(SyncProblem::Waiting)?);
    let mut bytes = Vec::new();
    if !log::read_line(&mut file, &mut bytes)? {
        return Err(SyncProblem::Waiting);
    }
    let line = Line::decode(&bytes, library, device)?;
    if matches!(line.payload, Payload::Baseline { .. }) {
        Ok(())
    } else {
        line.follows(None)
    }
}

fn own_file(path: &Path, verified: u64, partial: usize) -> Exchange<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // OPEN_REPARSE_POINT | OPEN_NO_RECALL
        options.custom_flags(0x0020_0000 | 0x0010_0000);
    }
    if verified == 0 && !path.exists() {
        options.create_new(true);
    }
    let file = options.open(path).map_err(|_| SyncProblem::Folder)?;
    let metadata = file.metadata().map_err(|_| SyncProblem::Folder)?;
    if !metadata.is_file() || !resident(&metadata) || metadata.len() != verified + partial as u64 {
        return Err(SyncProblem::Folder);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err(SyncProblem::Folder);
        }
    }
    Ok(file)
}

fn confirmed(peer: &Peer, head: Option<&Head>) -> bool {
    head.is_none_or(|head| {
        peer.acknowledgement
            .as_ref()
            .is_some_and(|ack| ack.counter >= head.counter)
    })
}

fn pauses(problem: Option<SyncProblem>) -> bool {
    matches!(
        problem,
        Some(
            SyncProblem::Folder | SyncProblem::Format | SyncProblem::Limit | SyncProblem::Rejoin | SyncProblem::Review
        )
    )
}

fn save_state(db: &Connection, state: &State) -> Result<()> {
    let bytes = serde_json::to_vec(state).map_err(unavailable)?;
    db.execute("UPDATE sync_state SET state=?", [bytes])
        .map_err(unavailable)?;
    Ok(())
}

pub(crate) fn health(db: &Connection) -> Result<Option<SyncHealth>> {
    paired(db)?
        .then(|| read_state(db).map(|state| state.health))
        .transpose()
}

fn paired(db: &Connection) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='sync_state' AND type='table')",
        [],
        |row| row.get(0),
    )
    .map_err(unavailable)
}

fn read_state(db: &Connection) -> Result<State> {
    let data: Vec<u8> = db
        .query_row("SELECT state FROM sync_state", [], |row| row.get(0))
        .map_err(unavailable)?;
    serde_json::from_slice(&data).map_err(unavailable)
}

fn out_tail(db: &Connection) -> Result<Option<(i64, Vec<u8>)>> {
    db.query_row(
        "SELECT counter,line FROM sync_out ORDER BY counter DESC LIMIT 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(unavailable)
}

fn out_line(db: &Connection, counter: i64) -> Result<Option<Vec<u8>>> {
    db.query_row("SELECT line FROM sync_out WHERE counter=?", [counter], |row| row.get(0))
        .optional()
        .map_err(unavailable)
}

fn history_at(db: &Connection, key: &str) -> Result<Option<Fingerprint>> {
    let data: Option<Vec<u8>> = db
        .query_row("SELECT history FROM objects WHERE id=?", [key], |row| row.get(0))
        .optional()
        .map_err(unavailable)?;
    Ok(data.map(|bytes| Fingerprint::of_bytes(&bytes)))
}

fn history_digest(history: &History) -> Result<Fingerprint> {
    let bytes = serde_json::to_vec(history).map_err(unavailable)?;
    Ok(Fingerprint::of_bytes(&bytes))
}

fn unsent(db: &Connection, state: &State) -> Result<Vec<History>> {
    let mut unsent = Vec::new();
    for history in merge::histories(db)? {
        if state.sent.get(&history.item().key) != Some(&history_digest(&history)?) {
            unsent.push(history);
        }
    }
    Ok(unsent)
}

#[cfg(test)]
#[path = "folder_tests.rs"]
mod tests;

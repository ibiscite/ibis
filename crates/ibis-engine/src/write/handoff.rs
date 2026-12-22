//! A shared request is a proposal, never permission to send. Only the
//! assigned installation can confirm it. The assignment, grant, versions
//! and upload receipts are private. A peer needs only the intent and link.
use super::{
    WriteError, WriteProblem,
    zotero::{self, Client, Pdf, Route},
};
use crate::{
    Engine,
    integrations::ZOTERO,
    library::{identity::random_id, merge, store::LocalLibrary},
};
use ibis_core::{
    contract::{Fingerprint, ItemRef, LibraryId, LibraryObject},
    zotero::WebLibrary,
};
use ibis_os::{
    atomic_file::{lock_within, open_private},
    secrets,
};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{fs::File, path::Path, time::Duration};

type Result<T> = std::result::Result<T, WriteError>;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    pub operation: String,
    /// The writer when queued, used only to detect delayed delivery.
    /// No device can obtain authority from this field.
    pub writer: String,
    pub target: WebLibrary,
    pub item: ItemRef,
    pub revision: Fingerprint,
    pub key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum State {
    Waiting,
    /// Committed before POST. Absence is never proof of failure.
    Uncertain,
    /// Quarantined by explicit review. Never eligible for a new create.
    Unresolved,
    Linked {
        key: String,
        upload: Option<Upload>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Upload {
    pub attachment: ItemRef,
    pub hash: Fingerprint,
    pub key: String,
    pub result: UploadResult,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum UploadResult {
    Pending,
    Saved(u64),
    Unresolved,
}

#[derive(Clone, Serialize, Deserialize)]
struct Assignment {
    device: String,
    route: Option<Route>,
    proof: Option<Fingerprint>,
    stopped: bool,
}

pub(super) fn storage(_: impl std::fmt::Debug) -> WriteError {
    WriteProblem::NotSaved.into()
}

fn valid(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn encode(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(storage)
}

fn projected(db: &rusqlite::Connection, item: &ItemRef) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_links WHERE item=? AND projection IS NOT NULL)",
        [&item.key],
        |r| r.get(0),
    )
    .map_err(storage)
}

fn assignment(db: &rusqlite::Connection, target: WebLibrary) -> Result<Option<Assignment>> {
    let data: Option<String> = db
        .query_row(
            "SELECT data FROM zotero_writers WHERE target=?",
            [target.to_string()],
            |r| r.get(0),
        )
        .optional()
        .map_err(storage)?;
    data.map(|text| serde_json::from_str(&text).map_err(storage))
        .transpose()
}

fn insert(db: &rusqlite::Connection, intent: &Intent, initial: State) -> Result<usize> {
    db.execute(
        "INSERT INTO zotero_jobs(operation,target,item,intent,state) VALUES (?,?,?,?,?)
            ON CONFLICT DO NOTHING",
        params![
            intent.operation,
            intent.target.to_string(),
            intent.item.key,
            encode(intent)?,
            encode(&initial)?
        ],
    )
    .map_err(storage)
}

pub(crate) fn enqueue(
    db: &rusqlite::Connection,
    item: &ItemRef,
    revision: &Fingerprint,
    target: WebLibrary,
) -> Result<Intent> {
    let owner = assignment(db, target)?.ok_or(WriteProblem::NoTarget)?;
    let intent = Intent {
        writer: owner.device,
        operation: random_id().map_err(storage)?,
        target,
        item: item.clone(),
        revision: revision.clone(),
        key: zotero::key()?,
    };
    if insert(db, &intent, State::Waiting)? != 1 {
        return Err(WriteProblem::Changed.into());
    }
    Ok(intent)
}

fn native_read(name: &str) -> std::result::Result<Option<String>, secrets::SecretError> {
    if cfg!(test) || crate::settings::test_profile() {
        return Err(secrets::SecretError::Unavailable);
    }
    secrets::read(secrets::ibis(name))
}

fn account(device: &str, target: WebLibrary) -> String {
    format!("zotero-writer-{device}-{target}")
}

pub(super) struct DirectWriter {
    pub local: LocalLibrary,
    pub target: Option<WebLibrary>,
    _lock: Option<File>,
}

impl LocalLibrary {
    pub fn zotero_device(&self) -> Result<String> {
        self.db
            .query_row("SELECT device FROM library", [], |r| r.get(0))
            .map_err(storage)
    }

    fn writer_lock(&self, target: WebLibrary) -> Result<File> {
        let file = open_private(&self.root.join(format!(
            "{}.lock",
            account(&self.zotero_device()?, target).replace('/', "-")
        )))
        .map_err(storage)?;
        lock_within(&file, Duration::from_secs(3)).map_err(storage)?;
        Ok(file)
    }

    /// The interactive proposal journal uses the same target lock. A
    /// direct addition cannot bypass a peer's assignment or a lost reply.
    pub(super) fn direct_writer(
        settings: &Path,
        client: &Client,
        library: ibis_core::zotero::Library,
    ) -> Result<DirectWriter> {
        use ibis_core::zotero::Library;
        let local = Self::connect(&crate::settings::library_root(settings).map_err(storage)?).map_err(storage)?;
        let target = match (library, &client.route) {
            (Library::Group(id), _) => WebLibrary::Group(id),
            (Library::User, Route::Web { account }) => WebLibrary::User(*account),
            (Library::User, Route::Local { .. }) => {
                let mut stmt = local
                    .db
                    .prepare("SELECT target FROM zotero_writers WHERE target LIKE 'user/%'")
                    .map_err(storage)?;
                let mut scopes = stmt.query([]).map_err(storage)?;
                let mut configured = false;
                loop {
                    let Some(row) = scopes.next().map_err(storage)? else {
                        if configured {
                            return Err(WriteProblem::ZoteroAuthorization.into());
                        }
                        drop(scopes);
                        drop(stmt);
                        return Ok(DirectWriter {
                            local,
                            target: None,
                            _lock: None,
                        });
                    };
                    configured = true;
                    let target = row.get::<_, String>(0).map_err(storage)?.parse().map_err(storage)?;
                    if client.verify_scope(target).is_ok() {
                        break target;
                    }
                }
            }
        };
        let lock = local.writer_lock(target)?;
        if assignment(&local.db, target)?.is_some()
            && (local.authority(target, native_read)? != client.route
                || local
                    .zotero_jobs(target)?
                    .iter()
                    .any(|(_, state)| matches!(state, State::Uncertain | State::Unresolved)))
        {
            return Err(WriteProblem::Changed.into());
        }
        Ok(DirectWriter {
            local,
            target: Some(target),
            _lock: Some(lock),
        })
    }

    fn save_writer(&self, target: WebLibrary, value: &Assignment) -> Result<()> {
        self.db
            .execute(
                "INSERT INTO zotero_writers VALUES (?,?) ON CONFLICT(target) DO UPDATE SET data=excluded.data",
                [target.to_string(), encode(value)?],
            )
            .map_err(storage)?;
        Ok(())
    }

    /// Local settings action, never called by replay. The previous writer
    /// must have stopped, including when a lost installation was retired.
    pub fn assign_zotero(&self, target: WebLibrary, device: &str, route: Option<Route>) -> Result<()> {
        self.assign(target, device, route, |name, token| {
            if cfg!(test) || crate::settings::test_profile() {
                return Err(secrets::SecretError::Unavailable);
            }
            secrets::write(secrets::ibis(name), token)
        })
    }

    fn assign(
        &self,
        target: WebLibrary,
        device: &str,
        route: Option<Route>,
        store: impl FnOnce(&str, &str) -> std::result::Result<(), secrets::SecretError>,
    ) -> Result<()> {
        let _lock = self.writer_lock(target)?;
        if !valid(device)
            || (device == self.zotero_device()?) != route.is_some()
            || target.to_string().parse::<WebLibrary>().ok() != Some(target)
        {
            return Err(WriteProblem::Invalid.into());
        }
        if assignment(&self.db, target)?.is_some_and(|old| !old.stopped)
            || self
                .db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM zotero_collections WHERE target=? AND pending)",
                    [target.to_string()],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(storage)?
            || self.zotero_jobs(target)?.iter().any(|(_, s)| {
                matches!(
                    s,
                    State::Uncertain
                        | State::Linked {
                            upload: Some(Upload {
                                result: UploadResult::Pending,
                                ..
                            }),
                            ..
                        }
                )
            })
        {
            return Err(WriteProblem::Changed.into());
        }
        // A copied database alone cannot act as the designated installation.
        let proof = if route.is_some() {
            let token = random_id().map_err(storage)?;
            store(&account(device, target), &token)?;
            Some(Fingerprint::of_bytes(token.as_bytes()))
        } else {
            None
        };
        self.save_writer(
            target,
            &Assignment {
                device: device.into(),
                route,
                proof,
                stopped: false,
            },
        )
    }

    /// An explicit stop drains the target lock. On loss, even a waiting
    /// proposal on this peer may already have reached the old writer.
    pub fn stop_zotero(&mut self, target: WebLibrary, previous: &str, lost: bool) -> Result<()> {
        let _lock = self.writer_lock(target)?;
        let mut owner = assignment(&self.db, target)?
            .filter(|a| a.device == previous && !a.stopped)
            .ok_or(WriteProblem::Changed)?;
        if lost || previous != self.zotero_device()? {
            for (intent, state) in self.zotero_jobs(target)? {
                if state == State::Waiting {
                    self.record(&intent, &State::Uncertain, None)?;
                }
            }
        }
        owner.stopped = true;
        self.save_writer(target, &owner)
    }

    pub fn review_unresolved(&self, intent: &Intent) -> Result<()> {
        let _lock = self.writer_lock(intent.target)?;
        let state = match self.state_for(intent)? {
            State::Uncertain => State::Unresolved,
            State::Linked {
                key,
                upload: Some(mut upload),
            } if upload.result == UploadResult::Pending => {
                upload.result = UploadResult::Unresolved;
                State::Linked {
                    key,
                    upload: Some(upload),
                }
            }
            _ => return Err(WriteProblem::Changed.into()),
        };
        self.record(intent, &state, None)
    }

    /// Pick the operation and proposed key once, before either API runs.
    pub fn queue_zotero(&self, item: &ItemRef, target: WebLibrary) -> Result<Intent> {
        let _lock = self.writer_lock(target)?;
        if let Some((intent, _)) = self.zotero_jobs(target)?.into_iter().find(|(i, _)| i.item == *item) {
            return Ok(intent);
        }
        let view = merge::committed(&self.db, &self.id).map_err(storage)?;
        let row = view.get(item).ok_or(WriteProblem::UnknownReference)?;
        if row.object.as_record().is_none() || projected(&self.db, item)? {
            return Err(WriteProblem::Invalid.into());
        }
        enqueue(&self.db, item, &row.fingerprints.full, target)
    }

    pub fn receive_zotero(&self, intent: &Intent) -> Result<()> {
        let _lock = self.writer_lock(intent.target)?;
        self.receive(intent)
    }

    fn receive(&self, intent: &Intent) -> Result<()> {
        if intent.item.library != self.id
            || !valid(&intent.item.key)
            || !valid(&intent.operation)
            || !zotero::valid_key(&intent.key)
            || !valid(&intent.writer)
        {
            return Err(WriteProblem::Invalid.into());
        }
        let owner = assignment(&self.db, intent.target)?.ok_or(WriteProblem::NoTarget)?;
        let initial = if owner.stopped || owner.device != intent.writer {
            State::Uncertain
        } else {
            State::Waiting
        };
        insert(&self.db, intent, initial)?;
        self.state_for(intent).map(|_| ())
    }

    pub fn zotero_jobs(&self, target: WebLibrary) -> Result<Vec<(Intent, State)>> {
        let mut stmt = self
            .db
            .prepare("SELECT intent,state FROM zotero_jobs WHERE target=? ORDER BY operation")
            .map_err(storage)?;
        let rows = stmt
            .query_map([target.to_string()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(storage)?;
        rows.map(|row| {
            let (i, s) = row.map_err(storage)?;
            Ok((
                serde_json::from_str(&i).map_err(storage)?,
                serde_json::from_str(&s).map_err(storage)?,
            ))
        })
        .collect()
    }

    fn state_for(&self, intent: &Intent) -> Result<State> {
        let data: String = self
            .db
            .query_row(
                "SELECT state FROM zotero_jobs WHERE operation=? AND intent=?",
                params![intent.operation, encode(intent)?],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage)?
            .ok_or(WriteProblem::Changed)?;
        serde_json::from_str(&data).map_err(storage)
    }

    fn record(&self, intent: &Intent, state: &State, version: Option<u64>) -> Result<()> {
        let version = version.map(i64::try_from).transpose().map_err(storage)?;
        let key = match state {
            State::Linked { key, .. } => Some(key),
            _ => None,
        };
        self.db
            .execute(
                "UPDATE zotero_jobs SET state=?, external=?, version=coalesce(?,version) WHERE operation=?",
                params![encode(state)?, key, version, intent.operation],
            )
            .map_err(storage)?;
        Ok(())
    }

    /// A peer's acknowledgement carries no grant, provider version, PDF
    /// data or authority to undo. It can never reopen a settled operation.
    pub fn receive_zotero_link(&self, writer: &str, intent: &Intent, key: &str) -> Result<()> {
        let _lock = self.writer_lock(intent.target)?;
        if !zotero::valid_key(key)
            || !assignment(&self.db, intent.target)?.is_some_and(|a| a.device == writer)
            || self.zotero_device()? == writer
        {
            return Err(WriteProblem::Invalid.into());
        }
        match self.state_for(intent)? {
            State::Linked { key: old, .. } if old == key => Ok(()),
            // A delayed peer message cannot resolve a lost create.
            State::Linked { .. } | State::Uncertain | State::Unresolved => Err(WriteProblem::Changed.into()),
            State::Waiting => self.record(
                intent,
                &State::Linked {
                    key: key.into(),
                    upload: None,
                },
                None,
            ),
        }
    }
}

impl LocalLibrary {
    /// Confirm this exact proposal on the assigned installation. A PDF
    /// requires a second explicit approval naming its committed revision.
    pub fn confirm_zotero(
        &self,
        engine: &Engine,
        settings: &Path,
        intent: &Intent,
        pdf: Option<(&ItemRef, &Fingerprint)>,
    ) -> Result<State> {
        self.run(intent, pdf, native_read, |route| {
            ZOTERO.writer(engine, settings, route, intent.target)
        })
    }

    fn authority(
        &self,
        target: WebLibrary,
        read: impl FnOnce(&str) -> std::result::Result<Option<String>, secrets::SecretError>,
    ) -> Result<Route> {
        let device = self.zotero_device()?;
        let owner = assignment(&self.db, target)?
            .filter(|a| !a.stopped && a.device == device)
            .ok_or(WriteProblem::NotOpen)?;
        let route = owner.route.ok_or(WriteProblem::NotOpen)?;
        let token = read(&account(&device, target))?.ok_or(WriteProblem::ZoteroAuthorization)?;
        if owner.proof != Some(Fingerprint::of_bytes(token.as_bytes())) {
            return Err(WriteProblem::ZoteroAuthorization.into());
        }
        Ok(route)
    }

    fn run(
        &self,
        intent: &Intent,
        pdf: Option<(&ItemRef, &Fingerprint)>,
        read: impl FnOnce(&str) -> std::result::Result<Option<String>, secrets::SecretError>,
        connect: impl Fn(&Route) -> Result<Client>,
    ) -> Result<State> {
        let target = intent.target;
        let _lock = self.writer_lock(target)?;
        let route = &self.authority(target, read)?;
        let state = self.state_for(intent)?;
        if matches!(state, State::Unresolved) || pdf.is_none() && matches!(state, State::Linked { .. }) {
            return Ok(state);
        }
        let client = connect(route)?;
        self.remember_route(route, target)?;
        if let Some((id, hash)) = pdf {
            let State::Linked { key, upload } = state else {
                return Err(WriteProblem::Changed.into());
            };

            let view = merge::committed(&self.db, &self.id).map_err(storage)?;
            let Some(LibraryObject::Attachment(file)) = view.get(id).map(|row| &row.object) else {
                return Err(WriteProblem::UnknownReference.into());
            };
            if file.parent.as_ref() != Some(&intent.item) || file.content_hash.as_ref() != Some(hash) {
                return Err(WriteProblem::Changed.into());
            }
            // A link sent by a peer isn't authority to attach to that key.
            let witnessed: bool = self
                .db
                .query_row(
                    "SELECT version IS NOT NULL FROM zotero_jobs WHERE operation=?",
                    [&intent.operation],
                    |r| r.get(0),
                )
                .map_err(storage)?;
            if !witnessed
                && client
                    .lookup(zotero::library(target), Some(&key), &self.fields(intent)?)?
                    .is_none_or(|(seen, _)| seen != key)
            {
                return Err(WriteProblem::Changed.into());
            }
            let bytes = self.pdf(id).map_err(|_| WriteProblem::NotDownloaded)?;
            if Fingerprint::of_bytes(&bytes) != *hash {
                return Err(WriteProblem::Changed.into());
            }
            let pdf = Pdf {
                title: "document.pdf".into(),
                bytes,
            };
            let retry = upload.is_some();
            let mut receipt = match upload {
                Some(old) if old.attachment != *id || old.hash != *hash => return Err(WriteProblem::Changed.into()),
                Some(old) if old.result != UploadResult::Pending => {
                    return Ok(State::Linked { key, upload: Some(old) });
                }
                Some(old) => old,
                None => Upload {
                    attachment: id.clone(),
                    hash: hash.clone(),
                    key: zotero::key()?,
                    result: UploadResult::Pending,
                },
            };
            let library = zotero::library(target);
            let version = client.library_version(library)?;
            let path = client.prefix(library);
            let child = client.item(library, &receipt.key)?;
            if child.is_some() && !retry {
                return Err(WriteProblem::KeyTaken.into());
            }
            self.record(
                intent,
                &State::Linked {
                    key: key.clone(),
                    upload: Some(receipt.clone()),
                },
                None,
            )?;
            let client = connect(route)?;
            receipt.result = UploadResult::Saved(if let Some(child) = child {
                client.resume(&path, &key, &receipt.key, &child, &pdf)?
            } else {
                client.attach(&path, &key, &receipt.key, version, &pdf)?
            });
            let state = State::Linked {
                key,
                upload: Some(receipt),
            };
            self.record(intent, &state, None)?;
            return Ok(state);
        }
        let fields = self.fields(intent)?;
        let library = zotero::library(target);
        let version = client.library_version(library)?;
        let found = client.lookup(library, Some(&intent.key), &fields)?;
        let (key, version) = if let Some(found) = found {
            if state == State::Uncertain && found.0 != intent.key {
                return Err(WriteProblem::Changed.into());
            }
            self.fields(intent)?;
            found
        } else {
            if state == State::Uncertain {
                return Ok(state);
            }
            let plan = client.prepare(library, version, &fields, false, None)?;
            let client = connect(route)?;
            self.fields(intent)?;
            self.record(intent, &State::Uncertain, None)?;
            match client.add(plan, &intent.key, None) {
                Ok(made) => (intent.key.clone(), made.version),
                Err(e) => {
                    // Only definite refusals reopen the same operation.
                    if matches!(
                        e.kind(),
                        WriteProblem::Changed | WriteProblem::ZoteroReadOnly | WriteProblem::ZoteroAuthorization
                    ) {
                        self.record(intent, &State::Waiting, None)?;
                    }
                    return Err(e);
                }
            }
        };
        let state = State::Linked { key, upload: None };
        self.record(intent, &state, Some(version))?;
        Ok(state)
    }

    fn fields(&self, intent: &Intent) -> Result<serde_json::Map<String, serde_json::Value>> {
        let view = merge::committed(&self.db, &self.id).map_err(storage)?;
        let row = view
            .get(&intent.item)
            .filter(|row| row.fingerprints.full == intent.revision)
            .ok_or(WriteProblem::Changed)?;
        let record = row.object.as_record().ok_or(WriteProblem::Invalid)?;
        if projected(&self.db, &intent.item)? || record.csl.get("title").is_none() {
            return Err(WriteProblem::Invalid.into());
        }
        Ok(record.csl.to_map())
    }
}

impl LocalLibrary {
    fn bind_scope(&self, source: &LibraryId, target: WebLibrary) -> Result<()> {
        let bound=self.db.execute("INSERT INTO zotero_scopes VALUES (?,?) ON CONFLICT(source) DO UPDATE SET target=excluded.target WHERE target=excluded.target",
            [source.as_str(),&target.to_string()]).map_err(storage)?;
        if bound == 0 {
            return Err(WriteProblem::Changed.into());
        }
        Ok(())
    }

    fn remember_route(&self, route: &Route, target: WebLibrary) -> Result<()> {
        match route {
            Route::Local { profile, .. } => self.bind_scope(profile, target),
            Route::Web { .. } => self.bind_scope(&ibis_sources::zotero_web::library_id(target), target),
        }
    }

    /// A replacement may inspect the old operation before taking over,
    /// even when the original installation's store cannot be unlocked.
    pub fn reconcile_zotero(&self, engine: &Engine, settings: &Path, intent: &Intent, route: &Route) -> Result<State> {
        let _lock = self.writer_lock(intent.target)?;
        self.read_back(intent, ZOTERO.writer(engine, settings, route, intent.target)?)
    }

    fn read_back(&self, intent: &Intent, client: Client) -> Result<State> {
        let route = &client.route;
        let state = self.state_for(intent)?;
        self.remember_route(route, intent.target)?;
        if !matches!(state, State::Uncertain | State::Unresolved) {
            return Ok(state);
        }
        let fields = self.fields(intent)?;
        let Some((key, _)) = client.lookup(zotero::library(intent.target), Some(&intent.key), &fields)? else {
            return Ok(state);
        };
        if key != intent.key {
            return Err(WriteProblem::Changed.into());
        }
        let state = State::Linked { key, upload: None };
        // A read from another route confers no Undo version.
        self.record(intent, &state, None)?;
        Ok(state)
    }
}

#[cfg(test)]
#[path = "zotero_matrix.rs"]
mod matrix;

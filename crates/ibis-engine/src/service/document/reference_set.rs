//! A project's reference set and its private pins. The shareable file is
//! ordinary CSL-JSON. A pin reserves one key even after it is forgotten.
use super::*;
use crate::error;
use crate::logbook::output;
use crate::recents::CitedVersion;
use crate::write::{CollectionReport, KeyStyle, WriteProblem, zotero::Citation};
use ibis_core::contract::LibraryId;
use ibis_core::contract::Record;
use ibis_sources::bibtex_edit::BibFile;

const MAX_PINS: usize = 20_000;
const MAX_PINS_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReferenceSetRequest {
    pub path: PathBuf,
    pub edit: ReferenceSetEdit,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ReferenceSetEdit {
    /// Here path is the manuscript. Leave confirm out to review first.
    ZoteroCollection {
        library: LibraryId,
        confirm: Option<Fingerprint>,
    },
    /// Move the collection that `operation` made to Zotero's trash. Its items stay.
    UndoZoteroCollection {
        operation: Fingerprint,
    },
    /// Compare with local picker history. A confirmation creates a new one-record set.
    Cited {
        key: String,
        confirm: Option<Fingerprint>,
    },
    Mint {
        items: Vec<ItemSelector>,
        /// A project bibliography whose keys and key style are also in use.
        bibliography: Option<PathBuf>,
    },
    Forget {
        key: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum ReferenceSetResult {
    ZoteroCollection {
        report: Box<CollectionReport>,
    },
    ZoteroCollectionUndone {
        claim: ibis_core::contract::write::Claim,
    },
    Reviewed {
        review: Box<RevisionReview>,
    },
    Unavailable {},
    Saved {
        keys: Vec<String>,
    },
    Forgotten {
        key: String,
    },
    /// A pin or a set entry already owns this key. Forget the old key first.
    KeyChanged {
        key: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum SetOffer {
    Mint { key: String },
    MintItem { item: ItemRef },
    Forget { key: String },
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Pins(BTreeMap<String, Vec<Pin>>);

#[derive(Serialize, Deserialize)]
struct Pin {
    key: String,
    item: ItemRef,
    identity: Fingerprint,
    forgotten: bool,
}

pub(super) fn normalize(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    text.nfkc()
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn identity(record: &Record) -> Fingerprint {
    let fields = CitableFields::new(record.csl.to_map());
    let plain = fields.plain();
    let title = plain.get("title").and_then(Value::as_str).map(normalize);
    let author = fields
        .names("author")
        .first()
        .map(|name| [&name.family, &name.given, &name.literal].map(|part| part.as_deref().map(normalize)));
    let year = plain
        .get("issued")
        .and_then(|issued| issued.pointer("/date-parts/0/0"))
        .and_then(Value::as_i64);
    let identifiers: BTreeSet<_> = ibis_core::identifier::of_record(record)
        .into_iter()
        .filter(|id| matches!(id.kind.as_str(), "doi" | "pmid" | "pmcid" | "isbn" | "arxiv"))
        .collect();
    Fingerprint::of_bytes(&serde_json::to_vec(&(title, author, year, identifiers)).unwrap_or_default())
}

fn unavailable() -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::DocumentCitations)
}

fn read_optional(path: &Path, max: u64, cancel: &Cancellation) -> Result<Option<Vec<u8>>, EngineError> {
    match ibis_sources::document::read(path, max, stop(cancel)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(Refusal::Missing) => Ok(None),
        Err(_) => {
            cancel.check()?;
            Err(unavailable())
        }
    }
}

fn set_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json") || ext.eq_ignore_ascii_case("csljson"))
}

// Keep the directory entry's spelling in the pin scope, including on
// case-insensitive volumes. Never redirect a write through a symlink.
fn on_disk(path: PathBuf) -> PathBuf {
    if path.symlink_metadata().is_ok_and(|info| info.is_file())
        && let Ok(actual) = ibis_sources::real_path(&path)
        && let (Some(name), Some(requested)) = (actual.file_name(), path.file_name())
        && name.eq_ignore_ascii_case(requested)
    {
        return path.with_file_name(name);
    }
    path
}

fn path_and_scope(path: &Path) -> Result<(PathBuf, String), EngineError> {
    if !path.is_absolute() || !set_extension(path) {
        return Err(error(ErrorCode::BadInput));
    }
    let parent = path
        .parent()
        .ok_or_else(unavailable)?
        .canonicalize()
        .map(|real| ibis_sources::disk_path(&real))
        .map_err(|_| unavailable())?;
    let destination = on_disk(parent.join(path.file_name().ok_or_else(unavailable)?));
    let scope = Fingerprint::of_bytes(destination.as_os_str().as_encoded_bytes());
    Ok((destination, scope.as_str().to_owned()))
}

pub(super) fn key(record: &Value) -> Option<&str> {
    record.get("citation-key")?.as_str().filter(|key| !key.is_empty())
}

pub(super) fn keyed(record: &Record, key: &str) -> Value {
    let mut fields = record.csl.to_map();
    fields.insert("id".into(), Value::String(key.to_owned()));
    fields.insert("citation-key".into(), Value::String(key.to_owned()));
    Value::Object(fields)
}

impl Engine {
    pub(crate) fn manuscript_collection(
        &self,
        path: &Path,
        library: &LibraryId,
        confirm: Option<&Fingerprint>,
        cancel: &Cancellation,
    ) -> Result<CollectionReport, EngineError> {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::trim)
            .filter(|s| {
                path.is_absolute()
                    && !s.is_empty()
                    && !s.chars().any(|c| c.is_control() || ibis_core::model::is_hidden(c))
            })
            .ok_or_else(|| error(ErrorCode::BadInput))?;
        let scanned = self.scan_manuscript(path, cancel)?.map_err(|_| unavailable())?;
        if !scanned.manuscript.complete()
            || scanned.manuscript.cites_everything
            || !scanned.manuscript.problems.is_empty()
        {
            return Err(EngineError::because(
                ErrorCode::BadInput,
                ErrorReason::DocumentCitations,
            ));
        }
        let keys: BTreeMap<_, _> = scanned
            .keys
            .iter()
            .map(|(label, key)| (label, key.as_ref().ok()))
            .collect();
        let mut citations = Vec::new();
        for cite in scanned.manuscript.citations.iter().flat_map(|group| &group.cites) {
            let resolved = keys
                .get(&cite.key)
                .copied()
                .flatten()
                .map(|found| (&found.item, &found.cite, &found.item));
            citations.push(Citation {
                label: &cite.key,
                resolved,
            });
        }
        if citations.is_empty() {
            return Err(EngineError::because(
                ErrorCode::BadInput,
                ErrorReason::NoDocumentCitations,
            ));
        }
        ibis_core::citation::check_item_limit(keys.len()).map_err(EngineError::citation)?;
        self.cited_collection(library, name, &citations, confirm, cancel)
            .map_err(Into::into)
    }

    /// One pass over the library even when many recent citations have changed.
    /// Do not resolve through aliases, duplicate keys, or a replacement item.
    #[allow(dead_code, reason = "its ability may be removed")]
    pub(crate) fn recent_revisions(&self, cancel: &Cancellation) -> Result<Vec<RevisionReview>, EngineError> {
        let state = self.state()?;
        Ok(self
            .review_records(&state, cancel)?
            .into_iter()
            .map(|(review, _)| review)
            .collect())
    }

    fn review_records<'a>(
        &self,
        state: &'a State,
        cancel: &Cancellation,
    ) -> Result<Vec<(RevisionReview, &'a Record)>, EngineError> {
        if self.for_ai_app || self.limited_to_granted() {
            return Ok(Vec::new());
        }
        let Some(settings) = self.settings_path() else {
            return Ok(Vec::new());
        };
        let history = crate::recents::versions(settings);
        if history.is_empty() {
            return Ok(Vec::new());
        }
        let snapshot = state.index.snapshot();
        // Keep only the keys under review, even in a large library.
        let mut claims: HashMap<_, _> = history
            .iter()
            .filter_map(|entry| {
                let record = snapshot.get(&entry.item)?.object.as_record()?;
                Some((record.citation_key().ok()??, &record.id))
            })
            .collect();
        for row in snapshot.objects() {
            cancel.check()?;
            if let Some(record) = row.object.as_record() {
                for key in record.lookup_keys() {
                    if claims.get(key).is_some_and(|owner| **owner != record.id) {
                        claims.remove(key);
                    }
                }
            }
        }
        Ok(history
            .into_iter()
            .filter_map(|entry| {
                let object = snapshot.get(&entry.item)?;
                let record = object.object.as_record()?;
                let key = record.citation_key().ok()??;
                if !claims.contains_key(key)
                    || state.libraries.values().any(|lib| {
                        lib.cut_short
                            || lib.refresh_error.is_some()
                            || lib.duplicate_keys.contains_key(key)
                            || lib.damaged_keys.contains_key(key)
                    })
                    || CitedVersion::identity(record)? != entry.identity
                {
                    return None;
                }
                let current = Revision::fields(|field| record.csl.get(field));
                if !current.readable() {
                    return None;
                }
                let token = Fingerprint::of_bytes(&serde_json::to_vec(&(&entry, &object.fingerprints.cite)).ok()?);
                let confirm = RevisionChange::difference(entry.revision.clone(), current.clone()).map(|_| token);
                Some((
                    RevisionReview {
                        key: key.to_owned(),
                        title: record.summary().title?,
                        cited: entry.revision,
                        current,
                        confirm,
                    },
                    record,
                ))
            })
            .collect())
    }

    pub fn edit_reference_set(
        &self,
        request: &ReferenceSetRequest,
        cancel: &Cancellation,
    ) -> Result<ReferenceSetResult, EngineError> {
        if let ReferenceSetEdit::UndoZoteroCollection { operation } = &request.edit {
            let claim = self.undo_collection(operation)?.ok_or(WriteProblem::Changed)?;
            return Ok(ReferenceSetResult::ZoteroCollectionUndone { claim });
        }
        if let ReferenceSetEdit::ZoteroCollection { library, confirm } = &request.edit {
            let report = self.manuscript_collection(&request.path, library, confirm.as_ref(), cancel)?;
            return Ok(ReferenceSetResult::ZoteroCollection {
                report: Box::new(report),
            });
        }
        let (path, scope) = path_and_scope(&request.path)?;
        let store = self.project_store().map_err(|_| unavailable())?;
        let files = store.lock().map_err(|_| unavailable())?;
        let pins_path = store.dir().with_file_name("project-keys.json");
        let saved = read_optional(&pins_path, MAX_PINS_BYTES as u64, cancel)?;
        let mut pins: Pins = saved
            .as_ref()
            .map_or_else(|| Ok(Pins::default()), |bytes| serde_json::from_slice(bytes))
            .map_err(|_| unavailable())?;
        let before = read_optional(&path, MAX_SET_BYTES, cancel)?;
        if matches!(request.edit, ReferenceSetEdit::Cited { .. }) && (before.is_some() || pins.0.contains_key(&scope)) {
            return Err(EngineError::because(
                ErrorCode::BadInput,
                ErrorReason::DestinationExists,
            ));
        }
        let mut records: Vec<Value> = before
            .as_ref()
            .map_or_else(|| Ok(Vec::new()), |bytes| serde_json::from_slice(bytes))
            .map_err(|_| unavailable())?;
        let existing: Vec<&str> = records.iter().map(key).collect::<Option<_>>().ok_or_else(unavailable)?;
        let mut pins_changed = false;
        let forgetting = matches!(request.edit, ReferenceSetEdit::Forget { .. });
        let mut reviewed_snapshot = None;
        let mut project = None;
        let answer = match &request.edit {
            ReferenceSetEdit::ZoteroCollection { .. } | ReferenceSetEdit::UndoZoteroCollection { .. } => unreachable!(),
            ReferenceSetEdit::Cited { key, confirm } => {
                let state = self.state()?;
                let Some((review, record)) = self
                    .review_records(&state, cancel)?
                    .into_iter()
                    .find(|(review, record)| review.key == *key && !record.parent_missing)
                else {
                    return Ok(ReferenceSetResult::Unavailable {});
                };
                if confirm.is_none() {
                    return Ok(ReferenceSetResult::Reviewed {
                        review: Box::new(review),
                    });
                }
                if review.confirm != *confirm {
                    return Ok(ReferenceSetResult::Unavailable {});
                }
                reviewed_snapshot = Some(state.index.snapshot().clone());
                records.push(keyed(record, key));
                ReferenceSetResult::Saved {
                    keys: vec![key.clone()],
                }
            }
            ReferenceSetEdit::Forget { key: stale } => {
                if let Some(pin) = pins
                    .0
                    .get_mut(&scope)
                    .and_then(|pins| pins.iter_mut().find(|pin| &pin.key == stale))
                {
                    pins_changed = !pin.forgotten;
                    pin.forgotten = true;
                }
                records.retain(|record| key(record) != Some(stale));
                ReferenceSetResult::Forgotten { key: stale.clone() }
            }
            ReferenceSetEdit::Mint { items, bibliography } => {
                ibis_core::citation::check_item_limit(items.len()).map_err(EngineError::citation)?;
                if items.is_empty() {
                    return Err(error(ErrorCode::BadInput));
                }
                let state = self.state()?;
                let snapshot = state.index.snapshot();
                let mut reserved: HashSet<_> = existing.iter().map(|key| key.to_lowercase()).collect();
                if reserved.len() != existing.len() {
                    return Err(error(ErrorCode::BadInput));
                }
                let bib_text = bibliography
                    .as_deref()
                    .map(crate::write::bib::read)
                    .transpose()
                    .map_err(|_| unavailable())?;
                let file = bib_text
                    .as_deref()
                    .map(BibFile::read)
                    .transpose()
                    .map_err(|_| unavailable())?;
                let library = bibliography
                    .as_ref()
                    .zip(bib_text.as_deref())
                    .map(|(path, text)| {
                        project = Some(crate::logbook::Relied {
                            document: crate::logbook::Document::Bib { path: path.clone() },
                            spot: String::new(),
                            print: Some(Fingerprint::of_bytes(text.as_bytes())),
                        });
                        ibis_sources::load_text(ibis_sources::library_id(path), "library.bib", text)
                            .map_err(|_| unavailable())
                    })
                    .transpose()?;
                let style = library
                    .as_ref()
                    .map(|l| KeyStyle::infer(l.snapshot.objects()))
                    .unwrap_or_default();
                let mut library_keys = HashSet::new();
                for object in snapshot.objects() {
                    if let LibraryObject::Record(record) = &object.object {
                        library_keys.extend(record.citation_keys.iter().map(|key| key.value.to_lowercase()));
                        library_keys.extend(record.aliases.iter().map(|key| key.to_lowercase()));
                    }
                }
                let assigned = pins.0.entry(scope).or_default();
                let mut pinned_keys: HashSet<_> = assigned.iter().map(|pin| pin.key.to_lowercase()).collect();
                let mut keys = Vec::new();
                let mut seen = HashSet::new();
                for item in items {
                    cancel.check()?;
                    let selected = select(snapshot, &state.libraries, item)?;
                    let LibraryObject::Record(record) = &selected.object else {
                        return Err(error(ErrorCode::NotFound));
                    };
                    if !seen.insert(&record.id) {
                        continue;
                    }
                    if record.parent_missing {
                        return Err(EngineError::citation(CitationError::MissingDetails));
                    }
                    let native = record
                        .citation_key()
                        .map_err(|_| EngineError::citation(CitationError::ConflictingKey))?;
                    let current = identity(record);
                    let pinned = assigned.iter().find(|pin| pin.item == record.id && !pin.forgotten);
                    let key = match (native, pinned) {
                        (native, Some(pin)) if pin.identity != current || native.is_some_and(|key| key != pin.key) => {
                            return Ok(ReferenceSetResult::KeyChanged { key: pin.key.clone() });
                        }
                        (native, Some(pin)) => {
                            if native.is_none() && library_keys.contains(&pin.key.to_lowercase()) {
                                return Ok(ReferenceSetResult::KeyChanged { key: pin.key.clone() });
                            }
                            pin.key.clone()
                        }
                        (Some(key), None) if pinned_keys.contains(&key.to_lowercase()) => {
                            return Ok(ReferenceSetResult::KeyChanged { key: key.to_owned() });
                        }
                        (Some(key), None) => key.to_owned(),
                        (None, None) => {
                            let fields = CitableFields::new(record.csl.to_map());
                            let key = style.key(&fields, |key| {
                                reserved.contains(&key.to_lowercase())
                                    || library_keys.contains(&key.to_lowercase())
                                    || pinned_keys.contains(&key.to_lowercase())
                                    || file.as_ref().is_some_and(|file| file.key_taken(key))
                            });
                            assigned.push(Pin {
                                key: key.clone(),
                                item: record.id.clone(),
                                identity: current,
                                forgotten: false,
                            });
                            pinned_keys.insert(key.to_lowercase());
                            pins_changed = true;
                            key
                        }
                    };
                    if let Some(library) = &library {
                        let mut owners = library
                            .snapshot
                            .objects()
                            .iter()
                            .filter_map(|o| o.object.as_record())
                            .filter(|r| {
                                r.citation_keys.iter().any(|k| k.value.eq_ignore_ascii_case(&key))
                                    || r.aliases.iter().any(|k| k.eq_ignore_ascii_case(&key))
                            });
                        let conflict = match owners.next() {
                            Some(owner) => {
                                owners.next().is_some()
                                    || !owner.answers_to(&key)
                                    || ibis_sources::project::another_work(record, owner)
                            }
                            None => file.as_ref().is_some_and(|file| file.key_taken(&key)),
                        };
                        if conflict || library.cut_short {
                            return Ok(ReferenceSetResult::KeyChanged { key });
                        }
                    }
                    if let Some(previous) = records
                        .iter()
                        .find(|record| self::key(record).is_some_and(|old| old.eq_ignore_ascii_case(&key)))
                    {
                        // An existing record is immutable here. A reference that
                        // has changed must be forgotten before another is saved.
                        if !self.same_set_record(previous, keyed(record, &key), cancel)? {
                            return Ok(ReferenceSetResult::KeyChanged { key });
                        }
                    } else {
                        records.push(keyed(record, &key));
                    }
                    reserved.insert(key.to_lowercase());
                    keys.push(key);
                }
                ReferenceSetResult::Saved { keys }
            }
        };
        let after = self.write_set_records(records, cancel)?;
        // A save dialog can outlive a file edit or an in-memory library refresh.
        // Check the source bytes too, even if no file watcher has published them.
        if let Some(snapshot) = &reviewed_snapshot
            && (!self.reads_current_files() || !Arc::ptr_eq(snapshot, &self.snapshot()?))
        {
            return Ok(ReferenceSetResult::Unavailable {});
        }
        let pins_after = if pins_changed {
            let bytes = serde_json::to_vec(&pins).map_err(|_| unavailable())?;
            if bytes.len() > MAX_PINS_BYTES || pins.0.values().map(Vec::len).sum::<usize>() > MAX_PINS {
                return Err(error(ErrorCode::ResourceLimit));
            }
            Some(bytes)
        } else {
            None
        };
        let mut inputs = vec![
            output::input(&pins_path, saved.as_deref()),
            output::input(&path, before.as_deref()),
        ];
        inputs.extend(project);
        let mut steps = Vec::new();
        if let Some(bytes) = &pins_after
            && Some(bytes) != saved.as_ref()
        {
            steps.push(output::step(&pins_path, saved.as_deref(), bytes, true));
        }
        if before.as_deref() != Some(after.as_bytes()) && (!forgetting || before.is_some()) {
            steps.push(output::step(&path, before.as_deref(), after.as_bytes(), false));
        }
        // A stop can leave a key reserved without a record, never a new
        // record whose key is still free. Forget in the opposite order.
        let action = if forgetting {
            steps.reverse();
            "forget-reference"
        } else {
            "save-reference-set"
        };
        let check = || {
            cancel.check().map_err(|_| WriteProblem::Cancelled)?;
            if let Some(snapshot) = &reviewed_snapshot
                && (!self.reads_current_files() || !self.snapshot().is_ok_and(|now| Arc::ptr_eq(snapshot, &now)))
            {
                return Err(WriteProblem::Changed.into());
            }
            Ok(())
        };
        if output::save(&files, action, steps, &inputs, &check).is_err() {
            cancel.check()?;
            return Err(unavailable());
        }
        Ok(answer)
    }

    pub(super) fn write_set_records(&self, records: Vec<Value>, cancel: &Cancellation) -> Result<String, EngineError> {
        if records.is_empty() {
            return Ok("[]".into());
        }
        let count = records.len();
        let result = self.cite_records_within(
            &RecordsRequest {
                strict: false,
                records,
                output: csl_json_output(),
                form: CitationForm::default(),
                output_locale: None,
                items: None,
            },
            MAX_SET_BYTES as usize,
            cancel,
        )?;
        result
            .copy_content(count)
            .map(|content| content.text.to_owned())
            .ok_or_else(|| error(ErrorCode::BadInput))
    }

    fn same_set_record(&self, before: &Value, after: Value, cancel: &Cancellation) -> Result<bool, EngineError> {
        Ok(self.write_set_records(vec![before.clone()], cancel)? == self.write_set_records(vec![after], cancel)?)
    }

    /// The records of the set at `path`, with its pinned keys resolved in `scanned`.
    pub(super) fn read_set(
        &self,
        path: &Path,
        scanned: &mut Result<Scanned, Refusal>,
        cancel: &Cancellation,
    ) -> Result<Result<Vec<Value>, Refusal>, EngineError> {
        let bytes = match ibis_sources::document::read(path, MAX_SET_BYTES, stop(cancel)) {
            Ok(bytes) => bytes,
            Err(reason) => {
                cancel.check()?;
                return Ok(Err(reason));
            }
        };
        let Ok(Value::Array(records)) = serde_json::from_slice(&bytes) else {
            return Ok(Err(Refusal::Damaged));
        };
        if let Ok(scanned) = scanned {
            self.resolve_set_pins(path, &records, scanned, cancel)?;
        }
        Ok(Ok(records))
    }

    /// The reference sets beside `document` under the names Ibis saves them
    /// by: the document's own from an export, or a pack's or project's. An
    /// open library is left out, since it would be compared with itself.
    #[allow(dead_code, reason = "the comparison ability may be removed")]
    pub(crate) fn sets_beside(
        &self,
        document: &Path,
        selected: Option<&Path>,
        cancel: &Cancellation,
    ) -> Result<Vec<PathBuf>, EngineError> {
        #[derive(Deserialize)]
        struct SetKey {
            #[serde(rename = "citation-key")]
            key: String,
        }
        let mut open = Vec::new();
        for library in self.state()?.libraries.keys() {
            open.extend(self.file_path(library)?);
        }
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        for path in [
            document.with_extension("json"),
            document.with_file_name("references.json"),
            document.with_file_name("References.json"),
        ] {
            cancel.check()?;
            let path = on_disk(path);
            // Two distinct paths can have identical data but different private pins.
            if !seen.insert(path.clone()) || open.iter().any(|other| crate::service::same_file(other, &path)) {
                continue;
            }
            // read_set already validated the selected file.
            if selected == Some(path.as_path()) {
                found.push(path);
                continue;
            }
            let bytes = read_optional(&path, MAX_SET_BYTES, cancel);
            cancel.check()?;
            let Ok(Some(bytes)) = bytes else { continue };
            if serde_json::from_slice::<Vec<SetKey>>(&bytes)
                .is_ok_and(|records| !records.is_empty() && records.iter().all(|record| !record.key.is_empty()))
            {
                found.push(path);
            }
        }
        Ok(found)
    }

    // Normalize all changed pins together. Unusable or duplicate records
    // still get the key warning, without a potentially misleading comparison.
    fn pin_revisions(
        &self,
        records: &[Value],
        mut current: BTreeMap<String, Value>,
        changed: &mut BTreeMap<String, Finding>,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        if current.is_empty() {
            return Ok(());
        }
        let mut saved = BTreeMap::new();
        for record in records {
            if let Some(name) = key(record)
                && current.contains_key(name)
                && saved.insert(name, record).is_some()
            {
                current.remove(name);
                saved.remove(name);
            }
        }
        let write = |values| self.write_set_records(values, cancel).map(|text| by_key(&text));
        let pairs = write(saved.into_values().cloned().collect())
            .and_then(|then| write(current.into_values().collect()).map(|now| (then, now)));
        let (then, now) = match pairs {
            Ok(pair) => pair,
            Err(failure) if failure.code == ErrorCode::Cancelled => return Err(failure),
            Err(_) => return Ok(()),
        };
        for finding in changed.values_mut() {
            if let Some(name) = &finding.key
                && let (Some(before), Some(after)) = (then.get(name), now.get(name))
            {
                finding.revision = RevisionChange::between(before, after);
            }
        }
        Ok(())
    }

    fn resolve_set_pins(
        &self,
        path: &Path,
        records: &[Value],
        scanned: &mut Scanned,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        if !set_extension(path) {
            return Ok(());
        }
        let Some(store) = self.project_store().ok() else {
            return Ok(());
        };
        let pins_path = store.dir().with_file_name("project-keys.json");
        let Some(saved) = read_optional(&pins_path, MAX_PINS_BYTES as u64, cancel)? else {
            return Ok(());
        };
        let (_, scope) = path_and_scope(path)?;
        let mut pins: Pins = serde_json::from_slice(&saved).map_err(|_| unavailable())?;
        let Some(pins) = pins.0.remove(&scope) else {
            return Ok(());
        };
        let active: Vec<_> = pins.iter().filter(|pin| !pin.forgotten).collect();
        let by_key: BTreeMap<_, _> = active.iter().map(|pin| (pin.key.as_str(), *pin)).collect();
        let by_item: BTreeMap<_, _> = active.iter().map(|pin| (&pin.item, *pin)).collect();
        let mut resolved = BTreeSet::new();
        let mut changed = BTreeMap::new();
        let mut revisions = BTreeMap::new();
        for (key, found) in &mut scanned.keys {
            cancel.check()?;
            let from_scan = ibis_core::syntax::scannable::scan_id(key).is_some();
            let pin = if from_scan {
                found.as_ref().ok().and_then(|found| by_item.get(&found.item))
            } else {
                by_key.get(key.as_str())
            };
            let Some(pin) = pin else {
                continue;
            };
            let Some(object) = scanned.state.index.snapshot().get(&pin.item) else {
                continue;
            };
            let LibraryObject::Record(record) = &object.object else {
                continue;
            };
            let current = record.citation_key();
            let collision = found.as_ref().is_ok_and(|found| found.item != pin.item)
                || matches!(found, Err(Problem::Ambiguous | Problem::Duplicate));
            if pin.identity != identity(record)
                || !matches!(current, Ok(native) if native.is_none_or(|key| key == pin.key))
                || collision
            {
                if !collision {
                    revisions.insert(pin.key.clone(), keyed(record, &pin.key));
                }
                *found = Err(Problem::ProjectKeyChanged);
                changed.insert(
                    key.clone(),
                    Finding {
                        current: current.ok().flatten().map(str::to_owned),
                        ..Finding::new(None, Some(pin.key.clone()), Problem::ProjectKeyChanged)
                    },
                );
            } else if from_scan || matches!(found, Err(Problem::Missing)) {
                *found = Ok(ResolvedKey {
                    current: pin.key.clone(),
                    item: pin.item.clone(),
                    cite: object.fingerprints.cite.clone(),
                });
                resolved.insert(key.clone());
            }
        }
        self.pin_revisions(records, revisions, &mut changed, cancel)?;
        scanned.findings.retain(|finding| {
            !finding.key.as_ref().is_some_and(|key| {
                (finding.problem == Problem::Missing && resolved.contains(key))
                    || (changed.contains_key(key)
                        && matches!(
                            finding.problem,
                            Problem::Missing | Problem::Renamed | Problem::Ambiguous | Problem::Duplicate
                        ))
            })
        });
        for cited in &scanned.manuscript.citations {
            for cite in &cited.cites {
                if let Some(mut finding) = changed.remove(&cite.key) {
                    finding.place = Some(cited.place);
                    scanned.findings.push(finding);
                }
            }
        }
        scanned
            .findings
            .sort_by_key(|finding| (finding.place.is_none(), finding.place, finding.line));
        Ok(())
    }
}

#[cfg(all(test, unix))]
#[test]
fn project_pins_stay_private_on_creation_and_replacement() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let path = ibis_sources::real_path(folder.path())
        .unwrap()
        .join("project-keys.json");
    let files = crate::write::Proposals::beside(&path).lock().unwrap();
    for (before, after) in [(None, b"{}".as_slice()), (Some(b"{}".as_slice()), b"{ }".as_slice())] {
        let step = output::step(&path, before, after, true);
        output::save(&files, "save-reference-set", vec![step], &[], &|| Ok(())).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), after);
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn a_native_key_also_has_to_belong_to_the_work_in_the_project() {
    let temp = tempfile::tempdir().unwrap();
    let dir = ibis_sources::real_path(temp.path()).unwrap();
    let engine = Engine::new().unwrap().with_online_settings(dir.join("settings.json"));
    let library = dir.join("library.bib");
    let project = dir.join("project.bib");
    std::fs::write(&library, "@book{bay,title={Invented Cove},doi={10.5555/cove}}").unwrap();
    std::fs::write(&project, "@book{bay,title={Other Maps},doi={10.5555/maps}}").unwrap();
    let cancel = Cancellation::default();
    engine.open_file(&library, &cancel).unwrap();
    let request = ReferenceSetRequest {
        path: dir.join("set.json"),
        edit: ReferenceSetEdit::Mint {
            items: vec![ItemSelector::Key("bay".into())],
            bibliography: Some(project.clone()),
        },
    };
    assert!(matches!(
        engine.edit_reference_set(&request, &cancel),
        Ok(ReferenceSetResult::KeyChanged { .. })
    ));
    assert!(!request.path.exists());
    std::fs::write(&project, "@book{hill,title={Hill}}").unwrap();
    crate::logbook::laws::when(&request.path, "check", |path| {
        std::fs::write(path.with_file_name("project.bib"), "@book{bay,title={Other Maps}}").unwrap();
    });
    assert!(engine.edit_reference_set(&request, &cancel).is_err());
    assert!(!request.path.exists());
    assert!(std::fs::read_to_string(project).unwrap().contains("Other Maps"));
}

#[test]
fn a_pinned_key_is_checked_again_in_the_project() {
    let temp = tempfile::tempdir().unwrap();
    let dir = ibis_sources::real_path(temp.path()).unwrap();
    let engine = Engine::new().unwrap().with_online_settings(dir.join("settings.json"));
    let library = dir.join("library.json");
    let project = dir.join("project.bib");
    std::fs::write(
        &library,
        r#"[{"type":"book","id":"one","title":"Invented Cove","DOI":"10.5555/cove"}]"#,
    )
    .unwrap();
    std::fs::write(&project, "@book{hill,title={Hill}}").unwrap();
    let cancel = Cancellation::default();
    engine.open_file(&library, &cancel).unwrap();
    let snapshot = engine.snapshot().unwrap();
    let item = snapshot.objects()[0].object.as_record().unwrap();
    assert!(item.citation_key().unwrap().is_none());
    let request = ReferenceSetRequest {
        path: dir.join("set.json"),
        edit: ReferenceSetEdit::Mint {
            items: vec![ItemSelector::Id(item.id.clone())],
            bibliography: Some(project.clone()),
        },
    };
    let ReferenceSetResult::Saved { keys } = engine.edit_reference_set(&request, &cancel).unwrap() else {
        panic!()
    };
    std::fs::write(
        &project,
        format!("@book{{{},title={{Other Maps}},doi={{10.5555/maps}}}}", keys[0]),
    )
    .unwrap();
    assert!(
        matches!(engine.edit_reference_set(&request,&cancel), Ok(ReferenceSetResult::KeyChanged{key}) if key == keys[0])
    );
}

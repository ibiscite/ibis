//! A project's reference set and its private pins. The shareable file is
//! ordinary CSL-JSON. A pin reserves one key even after it is forgotten.
use super::*;
use crate::error;
use crate::write::{CollectionReport, KeyStyle, zotero::Citation};
use ibis_core::contract::LibraryId;
use ibis_core::contract::Record;
use ibis_os::atomic_file::AtomicFile;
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

fn identity(record: &Record) -> Fingerprint {
    use unicode_normalization::UnicodeNormalization;
    let fields = CitableFields::new(record.csl.to_map());
    let plain = fields.plain();
    let normalize = |text: &str| {
        text.nfkc()
            .flat_map(char::to_lowercase)
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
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

fn path_and_scope(path: &Path) -> Result<(PathBuf, String), EngineError> {
    if !path.is_absolute() || !set_extension(path) {
        return Err(error(ErrorCode::BadInput));
    }
    let parent = path
        .parent()
        .ok_or_else(unavailable)?
        .canonicalize()
        .map_err(|_| unavailable())?;
    let destination = parent.join(path.file_name().ok_or_else(unavailable)?);
    let scope = Fingerprint::of_bytes(destination.as_os_str().as_encoded_bytes());
    Ok((destination, scope.as_str().to_owned()))
}

fn write_if_same(
    stage: fn(&Path, &[u8]) -> std::io::Result<AtomicFile>,
    path: &Path,
    before: Option<&[u8]>,
    after: &[u8],
    limit: u64,
    cancel: &Cancellation,
) -> Result<(), EngineError> {
    let staged = stage(path, after)
        .and_then(AtomicFile::stored)
        .map_err(|_| unavailable())?;
    if read_optional(path, limit, cancel)?.as_deref() != before {
        return Err(unavailable());
    }
    cancel.check()?;
    if before.is_some() {
        staged.replace()
    } else {
        staged.create()
    }
    .map_err(|_| unavailable())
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

    pub fn edit_reference_set(
        &self,
        request: &ReferenceSetRequest,
        cancel: &Cancellation,
    ) -> Result<ReferenceSetResult, EngineError> {
        if let ReferenceSetEdit::ZoteroCollection { library, confirm } = &request.edit {
            let report = self.manuscript_collection(&request.path, library, confirm.as_ref(), cancel)?;
            return Ok(ReferenceSetResult::ZoteroCollection {
                report: Box::new(report),
            });
        }
        let (path, scope) = path_and_scope(&request.path)?;
        let store = self.project_store().map_err(|_| unavailable())?;
        let _lock = store.lock().map_err(|_| unavailable())?;
        let pins_path = store.dir().with_file_name("project-keys.json");
        let saved = read_optional(&pins_path, MAX_PINS_BYTES as u64, cancel)?;
        let mut pins: Pins = saved
            .as_ref()
            .map_or_else(|| Ok(Pins::default()), |bytes| serde_json::from_slice(bytes))
            .map_err(|_| unavailable())?;
        let before = read_optional(&path, MAX_SET_BYTES, cancel)?;
        let mut records: Vec<Value> = before
            .as_ref()
            .map_or_else(|| Ok(Vec::new()), |bytes| serde_json::from_slice(bytes))
            .map_err(|_| unavailable())?;
        let existing: Vec<&str> = records.iter().map(key).collect::<Option<_>>().ok_or_else(unavailable)?;
        let mut pins_changed = false;
        let forgetting = matches!(request.edit, ReferenceSetEdit::Forget { .. });
        let answer = match &request.edit {
            ReferenceSetEdit::ZoteroCollection { .. } => unreachable!(),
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
                let style = match bibliography {
                    Some(path) => {
                        let library = ibis_sources::load_file(path).map_err(|_| unavailable())?;
                        KeyStyle::infer(library.snapshot.objects())
                    }
                    None => KeyStyle::default(),
                };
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
        let pins_after = if pins_changed {
            let bytes = serde_json::to_vec(&pins).map_err(|_| unavailable())?;
            if bytes.len() > MAX_PINS_BYTES || pins.0.values().map(Vec::len).sum::<usize>() > MAX_PINS {
                return Err(error(ErrorCode::ResourceLimit));
            }
            Some(bytes)
        } else {
            None
        };
        let save_pins = || {
            if let Some(bytes) = &pins_after {
                write_if_same(
                    AtomicFile::new,
                    &pins_path,
                    saved.as_deref(),
                    bytes,
                    MAX_PINS_BYTES as u64,
                    cancel,
                )?;
            }
            Ok::<_, EngineError>(())
        };
        if !forgetting {
            save_pins()?;
        }
        if before.as_deref() != Some(after.as_bytes()) && (!forgetting || before.is_some()) {
            write_if_same(
                AtomicFile::export,
                &path,
                before.as_deref(),
                after.as_bytes(),
                MAX_SET_BYTES,
                cancel,
            )?;
        }
        if forgetting {
            save_pins()?;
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
    pub(super) fn sets_beside(&self, document: &Path, cancel: &Cancellation) -> Result<Vec<PathBuf>, EngineError> {
        let mut open = Vec::new();
        for library in self.state()?.libraries.keys() {
            open.extend(self.file_path(library)?);
        }
        let mut found: Vec<(PathBuf, Vec<u8>)> = Vec::new();
        for path in [
            document.with_extension("json"),
            document.with_file_name("references.json"),
            document.with_file_name("References.json"),
        ] {
            let bytes = read_optional(&path, MAX_SET_BYTES, cancel);
            cancel.check()?;
            let Ok(Some(bytes)) = bytes else { continue };
            let is_set = serde_json::from_slice::<Vec<Value>>(&bytes)
                .is_ok_and(|records| !records.is_empty() && records.iter().all(|record| key(record).is_some()));
            if is_set
                && !open.iter().any(|other| crate::service::same_file(other, &path))
                // Two spellings can name one file, and equal sets compare alike.
                && !found.iter().any(|(_, other)| *other == bytes)
            {
                found.push((path, bytes));
            }
        }
        Ok(found.into_iter().map(|(path, _)| path).collect())
    }

    /// How the revision details of one saved record differ from `now`. A
    /// record that cannot be written out has nothing to show.
    fn revision_change(
        &self,
        records: &[Value],
        name: &str,
        now: Value,
        cancel: &Cancellation,
    ) -> Result<Option<RevisionChange>, EngineError> {
        let mut saved = records.iter().filter(|record| key(record) == Some(name));
        let (Some(then), None) = (saved.next(), saved.next()) else {
            return Ok(None);
        };
        let written = |record: Value| -> Result<Option<Value>, EngineError> {
            match self.write_set_records(vec![record], cancel) {
                Ok(text) => Ok(by_key(&text).remove(name)),
                Err(failure) if failure.code == ErrorCode::Cancelled => Err(failure),
                Err(_) => Ok(None),
            }
        };
        let (then, now) = (written(then.clone())?, written(now)?);
        Ok(then
            .zip(now)
            .and_then(|(then, now)| RevisionChange::between(&then, &now)))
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
                // A new DOI or year is a new identity, and often a new revision.
                let revision = self.revision_change(records, &pin.key, keyed(record, &pin.key), cancel)?;
                *found = Err(Problem::ProjectKeyChanged);
                changed.insert(
                    key.clone(),
                    Finding {
                        current: current.ok().flatten().map(str::to_owned),
                        revision,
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
    let path = folder.path().canonicalize().unwrap().join("project-keys.json");
    for before in [None, Some(b"{}".as_slice())] {
        write_if_same(AtomicFile::new, &path, before, b"{}", 1024, &Cancellation::default()).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

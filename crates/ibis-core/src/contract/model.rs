//! Engine-owned library objects and immutable, fingerprinted snapshots.

use std::{collections::HashMap, sync::Arc};

use crate::same_paper::Description;
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;

/// A library's opaque token. It says nothing about the library: its kind and
/// capabilities are fields of its description, and nothing may read them from
/// here. Ibis saves a random 128-bit ID. Source observations use
/// [`LibraryId::digest`] over a private key and the source identity, so a
/// seen id confirms no guessed location.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, JsonSchema)]
pub struct LibraryId(#[schemars(regex(pattern = r"^[A-Za-z0-9_-]{1,64}$"))] String);

impl LibraryId {
    pub fn new(value: &str) -> Result<Self, ModelError> {
        let valid = (1..=64).contains(&value.len())
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
        if valid {
            Ok(Self(value.into()))
        } else {
            Err(ModelError::InvalidLibraryId)
        }
    }

    /// The token for `identity`. What goes in decides what the id reveals, so
    /// a source passes key material along with anything guessable.
    pub fn digest(identity: &[u8]) -> Self {
        Self(format!("lib_{}", &Fingerprint::of_bytes(identity).as_str()[..32]))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for LibraryId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(&String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// Wire-string identity. TypeScript deliberately cannot render it as text.
pub struct RecordId;
impl JsonSchema for RecordId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "RecordId".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type":"string", "x-ibis-opaque":"RecordId"})
    }
}

/// Identity inside one library; citation keys are intentionally separate.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Non-item kinds use source-namespaced keys (for example `tag:...`) so
/// source tags and collections cannot collide with native item keys.
pub struct ItemRef {
    pub library: LibraryId,
    #[schemars(with = "RecordId")]
    pub key: String,
}

impl ItemRef {
    /// The same identity backs document URIs and opaque selectors. Neither
    /// depends on a citation key, the current metadata or the storage path.
    pub fn identity_digest(&self) -> Fingerprint {
        Fingerprint::of_bytes(&serde_json::to_vec(self).unwrap_or_default())
    }

    /// A digest selector that exposes neither the source nor its lookup key.
    pub fn opaque_reference(&self) -> String {
        format!("id:{}", self.identity_digest().as_str())
    }
}

/// Lowercase hexadecimal, the form every fingerprint has always used.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, JsonSchema)]
pub struct Fingerprint(#[schemars(regex(pattern = r"^[0-9a-f]{64}$"))] String);

impl Fingerprint {
    pub fn of_bytes(bytes: &[u8]) -> Self {
        Self(hex(&Sha256::digest(bytes)))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Fingerprint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        if is_digest(&value) {
            Ok(Self(value))
        } else {
            Err(de::Error::custom(ModelError::InvalidFingerprint))
        }
    }
}

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Fingerprints {
    pub cite: Fingerprint,
    pub full: Fingerprint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CitationKeySource {
    Ibis,
    Bibtex,
    CslJsonCitationKey,
    Zotero,
    Extra,
    BetterBibtex,
}

impl CitationKeySource {
    pub const fn label_id(self) -> &'static str {
        match self {
            Self::Ibis => "picker-native-app",
            Self::Bibtex => "key-source-bibtex",
            Self::CslJsonCitationKey => "key-source-csl-json",
            Self::Zotero => "key-source-zotero",
            Self::Extra => "key-source-zotero-extra",
            Self::BetterBibtex => "key-source-better-bibtex",
        }
    }
}

/// Temporary export labels are not citation identifiers.
pub fn placeholder_citation_key(key: &str) -> bool {
    ["zotero-item", "zotero_item", "zoteroitem"]
        .iter()
        .any(|label| key.eq_ignore_ascii_case(label))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CitationKey {
    pub value: String,
    pub source: CitationKeySource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Record {
    #[serde(deserialize_with = "super::response::additive")]
    pub id: ItemRef,
    /// Source-added metadata; affects recents/display, never citation meaning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_at: Option<String>,
    /// Normalised CSL data; all variables may affect a chosen style.
    pub csl: super::Csl,
    #[serde(default)]
    pub citation_keys: Vec<CitationKey>,
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Item-local conversion uncertainty, independent of CSL and source paths.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<super::CitationWarningCode>,
    /// Search-only identifiers (for example arXiv eprints), never invented as
    /// printed CSL fields. They invalidate display/search, not citation picks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identifiers: Vec<crate::identifier::Identifier>,
}

impl Record {
    /// Records with a playback position. CSL uses these types for audio,
    /// films, videos, podcasts and radio or television broadcasts.
    pub fn has_playback_time(&self) -> bool {
        matches!(
            self.csl.get("type").and_then(serde_json::Value::as_str),
            Some("broadcast" | "motion_picture" | "song")
        )
    }

    /// Whether citing `key` can mean this record.
    pub fn answers_to(&self, key: &str) -> bool {
        self.lookup_keys().any(|candidate| candidate == key)
    }

    /// Copies of one work in two libraries: both currently use this key and
    /// share a DOI, so the key names that work rather than two references,
    /// unless the rest of what they say makes them two.
    pub fn same_work_as(&self, other: &Record, key: &str) -> bool {
        self.citation_key() == Ok(Some(key))
            && other.citation_key() == Ok(Some(key))
            && crate::identifier::record_doi(self)
                .zip(crate::identifier::record_doi(other))
                .is_some_and(|(left, right)| left == right)
            && !Description::of(&self.csl).another_work(&Description::of(&other.csl))
    }

    /// All current claims and retained aliases reserve a name when saving.
    pub fn lookup_keys(&self) -> impl Iterator<Item = &str> {
        self.citation_keys
            .iter()
            .map(|candidate| candidate.value.as_str())
            .chain(self.aliases.iter().map(String::as_str))
    }

    /// Agreement is required; provenance never determines which key wins.
    pub fn citation_key(&self) -> Result<Option<&str>, ModelError> {
        let Some(first) = self.citation_keys.first() else {
            return Ok(None);
        };
        if self.citation_keys.iter().any(|key| key.value != first.value) {
            Err(ModelError::ConflictingCitationKeys)
        } else if !usable_citation_key(&first.value) {
            Err(ModelError::InvalidCitationKey)
        } else {
            Ok(Some(&first.value))
        }
    }
}

pub fn usable_citation_key(key: &str) -> bool {
    !key.is_empty()
        && !placeholder_citation_key(key)
        && !key
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || crate::model::is_hidden(c))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Availability {
    OnDisk,
    CloudPlaceholder,
    NotDownloaded,
    Online,
    BrokenLink,
    Unreadable,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Attachment {
    #[serde(deserialize_with = "super::response::additive")]
    pub id: ItemRef,
    #[serde(default, deserialize_with = "super::response::additive")]
    pub parent: Option<ItemRef>,
    pub title: String,
    pub media_type: String,
    pub availability: Availability,
    /// Identifies the file contents without exposing a path or attachment URL.
    pub content_hash: Option<Fingerprint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Note {
    #[serde(deserialize_with = "super::response::additive")]
    pub id: ItemRef,
    #[serde(default, deserialize_with = "super::response::additive")]
    pub parent: Option<ItemRef>,
    /// Untrusted plain text; front ends must never inject this as HTML.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Annotation {
    #[serde(deserialize_with = "super::response::additive")]
    pub id: ItemRef,
    /// The attachment, not an invented bibliographic parent.
    #[serde(deserialize_with = "super::response::additive")]
    pub parent: ItemRef,
    pub text: String,
    pub comment: String,
    pub page_label: Option<String>,
    /// Zero-based physical index, distinct from the printed page label.
    pub page_index: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Collection {
    #[serde(deserialize_with = "super::response::additive")]
    pub id: ItemRef,
    #[serde(default, deserialize_with = "super::response::additive")]
    pub parent: Option<ItemRef>,
    pub name: String,
    #[serde(deserialize_with = "super::response::additive")]
    pub items: Vec<ItemRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Tag {
    #[serde(deserialize_with = "super::response::additive")]
    pub id: ItemRef,
    pub name: String,
    #[serde(default)]
    #[serde(deserialize_with = "super::response::additive")]
    pub items: Vec<ItemRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", content = "data", rename_all = "kebab-case")]
pub enum LibraryObject {
    Record(Record),
    Attachment(Attachment),
    Note(Note),
    Annotation(Annotation),
    Collection(Collection),
    Tag(Tag),
}

impl LibraryObject {
    pub fn as_record(&self) -> Option<&Record> {
        match self {
            Self::Record(record) => Some(record),
            _ => None,
        }
    }

    pub fn id(&self) -> &ItemRef {
        match self {
            Self::Record(object) => &object.id,
            Self::Attachment(object) => &object.id,
            Self::Note(object) => &object.id,
            Self::Annotation(object) => &object.id,
            Self::Collection(object) => &object.id,
            Self::Tag(object) => &object.id,
        }
    }

    fn fingerprints(&self) -> Result<Fingerprints, ModelError> {
        let full = digest_json(self)?;
        let cite = match self {
            // With no search-only fields, both views serialize identically.
            Self::Record(record) if record.identifiers.is_empty() && record.added_at.is_none() => full.clone(),
            Self::Record(record) => {
                #[derive(Serialize)]
                struct CiteRecord<'a> {
                    id: &'a ItemRef,
                    csl: &'a super::Csl,
                    citation_keys: &'a [CitationKey],
                    aliases: &'a [String],
                    #[serde(skip_serializing_if = "<[super::CitationWarningCode]>::is_empty")]
                    warnings: &'a [super::CitationWarningCode],
                }
                #[derive(Serialize)]
                struct CiteObject<'a> {
                    kind: &'static str,
                    data: CiteRecord<'a>,
                }
                digest_json(&CiteObject {
                    kind: "record",
                    data: CiteRecord {
                        id: &record.id,
                        csl: &record.csl,
                        citation_keys: &record.citation_keys,
                        aliases: &record.aliases,
                        warnings: &record.warnings,
                    },
                })?
            }
            // Availability and presentation metadata cannot change a citation.
            Self::Attachment(object) => digest_json(&(&object.id, &object.parent, &object.content_hash))?,
            _ => full.clone(),
        };
        Ok(Fingerprints { cite, full })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SnapshotObject {
    pub object: LibraryObject,
    pub fingerprints: Fingerprints,
}

impl SnapshotObject {
    /// Validate and fingerprint one streamed object with the snapshot's rules.
    pub fn new(object: LibraryObject) -> Result<Self, ModelError> {
        Snapshot::prepare(vec![object])?
            .pop()
            .map(Arc::unwrap_or_clone)
            .ok_or(ModelError::InvalidObject)
    }
}

/// No mutable object access is exposed. Refresh constructs a new value while
/// existing picker sessions retain their original value.
// Objects are shared, so combining libraries never copies or re-fingerprints them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Snapshot {
    objects: Arc<[Arc<SnapshotObject>]>,
    fingerprints: Fingerprints,
    #[serde(skip)]
    #[schemars(skip)]
    opaque_refs: Arc<HashMap<String, usize>>,
    // Reviewed redirects are local lookup evidence, never supplied by a document.
    #[serde(skip)]
    #[schemars(skip)]
    retired: Arc<HashMap<String, ItemRef>>,
    // Left the library, but still answering whoever already holds its ID.
    #[serde(skip)]
    #[schemars(skip)]
    away: Arc<[Arc<SnapshotObject>]>,
    // A key shared by several records has no unique owner.
    #[serde(skip)]
    #[schemars(skip)]
    key_owners: Arc<HashMap<String, Option<usize>>>,
}

impl Snapshot {
    pub fn new(objects: Vec<LibraryObject>) -> Result<Self, ModelError> {
        Self::from_sorted(Self::prepare(objects)?)
    }

    /// Reuse validated objects by position without building a second payload.
    pub fn new_reusing(objects: Vec<LibraryObject>, previous: &Self, reused: &[usize]) -> Result<Self, ModelError> {
        if reused.is_empty() {
            return Self::new(objects);
        }
        let mut objects = Self::prepare(objects)?;
        objects.reserve(reused.len());
        for &position in reused {
            objects.push(
                previous
                    .objects
                    .get(position)
                    .ok_or(ModelError::InvalidItemRef)?
                    .clone(),
            );
        }
        objects.sort_unstable_by(|left, right| left.object.id().cmp(right.object.id()));
        if objects
            .windows(2)
            .any(|pair| pair[0].object.id() == pair[1].object.id())
        {
            return Err(ModelError::DuplicateItem);
        }
        Self::from_sorted(objects)
    }

    /// An identical record can be discarded immediately by a source adapter.
    pub fn matching_record(&self, record: &Record) -> Option<usize> {
        let position = self
            .objects
            .binary_search_by(|item| item.object.id().cmp(&record.id))
            .ok()?;
        // Value equality treats +0.0 and -0.0 as equal; JSON fingerprints do
        // not. Object iteration order matters too if preserve_order is enabled.
        fn same_encoding(left: &Value, right: &Value) -> bool {
            match (left, right) {
                (Value::Number(left), Value::Number(right)) => {
                    left.as_f64().map(f64::to_bits) == right.as_f64().map(f64::to_bits)
                }
                (Value::Array(left), Value::Array(right)) => left.iter().zip(right).all(|(a, b)| same_encoding(a, b)),
                (Value::Object(left), Value::Object(right)) => left
                    .iter()
                    .zip(right)
                    .all(|((a, av), (b, bv))| a == b && same_encoding(av, bv)),
                _ => true, // Lengths, keys, types and values already compared equal.
            }
        }
        matches!(&self.objects[position].object, LibraryObject::Record(old)
            if old == record && old.csl.json_pairs(&record.csl).all(|(a, b)| same_encoding(a, b)))
        .then_some(position)
    }

    fn prepare(mut objects: Vec<LibraryObject>) -> Result<Vec<Arc<SnapshotObject>>, ModelError> {
        // Check every recursively shaped payload before any other validation
        // can return and drop it. Values assembled by sources do not have the
        // JSON reader's recursion limit.
        let safe_depth = objects.iter().all(|object| match object {
            LibraryObject::Record(record) => record
                .csl
                .json_values()
                .all(|value| validate_value_depth(value).is_ok()),
            _ => true,
        });
        if !safe_depth {
            // serde_json::Value's ordinary destructor is recursive too. A
            // rejected payload must be dismantled without using that stack.
            drop_objects_iteratively(objects);
            return Err(ModelError::InvalidObject);
        }
        // Source uncertainty is one bounded fixed flag. Style expectations
        // belong to the formatter and cannot be supplied as source metadata.
        if objects.iter().any(|object| matches!(object, LibraryObject::Record(record)
            if record.warnings.len() > 1 || record.warnings.iter().any(|code| *code != super::CitationWarningCode::SourceField))) {
            return Err(ModelError::InvalidObject);
        }
        objects.sort_by(|left, right| left.id().cmp(right.id()));
        if objects.windows(2).any(|pair| pair[0].id() == pair[1].id()) {
            return Err(ModelError::DuplicateItem);
        }
        if objects
            .iter()
            .any(|object| object.id().key.trim().is_empty() || object.id().key.chars().any(char::is_control))
        {
            return Err(ModelError::InvalidItemRef);
        }
        objects
            .into_iter()
            .map(|object| {
                let fingerprints = object.fingerprints()?;
                Ok(Arc::new(SnapshotObject { object, fingerprints }))
            })
            .collect()
    }

    /// This snapshot's objects whose library passes `keep`, plus all of
    /// `other`'s. Both inputs were validated and fingerprinted already.
    pub fn merged(&self, other: &Snapshot, keep: impl Fn(&LibraryId) -> bool) -> Result<Self, ModelError> {
        self.merged_many(&[other], keep)
    }

    /// Combine a publication once, including its aggregate fingerprints.
    pub fn merged_many(&self, others: &[&Snapshot], keep: impl Fn(&LibraryId) -> bool) -> Result<Self, ModelError> {
        let kept = self.objects.iter().filter(|item| keep(&item.object.id().library));
        let count = kept.clone().count();
        if count == 0
            && let [other] = others
        {
            return Ok((*other).clone());
        }
        if others.is_empty() && count == self.objects.len() {
            return Ok(self.clone());
        }
        let mut objects = Vec::with_capacity(count + others.iter().map(|other| other.objects.len()).sum::<usize>());
        objects.extend(kept.cloned());
        for other in others {
            objects.extend(other.objects.iter().cloned());
        }
        objects.sort_unstable_by(|left, right| left.object.id().cmp(right.object.id()));
        if objects
            .windows(2)
            .any(|pair| pair[0].object.id() == pair[1].object.id())
        {
            return Err(ModelError::DuplicateItem);
        }
        let mut snapshot = Self::from_sorted(objects)?;
        let retired = Arc::make_mut(&mut snapshot.retired);
        retired.extend(
            self.retired
                .iter()
                .filter(|(_, target)| keep(&target.library))
                .map(|(key, target)| (key.clone(), target.clone())),
        );
        for other in others {
            retired.extend(other.retired.iter().map(|(key, target)| (key.clone(), target.clone())));
        }
        let away = self.away.iter().filter(|item| keep(&item.object.id().library));
        let mut away: Vec<_> = away
            .chain(others.iter().flat_map(|other| &*other.away))
            .cloned()
            .collect();
        away.sort_unstable_by(|left, right| left.object.id().cmp(right.object.id()));
        snapshot.away = away.into();
        Ok(snapshot)
    }

    /// Remember objects that have left the library. Only `get` finds them, so a
    /// citation being built keeps its reference and no list or search shows it.
    pub fn with_away(mut self, objects: Vec<LibraryObject>) -> Result<Self, ModelError> {
        self.away = Self::prepare(objects)?.into();
        Ok(self)
    }

    pub fn with_redirects(mut self, redirects: impl IntoIterator<Item = (ItemRef, ItemRef)>) -> Self {
        self.retired = Arc::new(
            redirects
                .into_iter()
                .filter(|(from, to)| from.library == to.library && self.get(from).is_none() && self.get(to).is_some())
                .map(|(from, to)| (from.opaque_reference(), to))
                .collect(),
        );
        self
    }

    /// Whether an ID the caller holds is answered alike in both.
    pub fn same_held(&self, other: &Self) -> bool {
        self.retired == other.retired && self.away == other.away
    }

    /// Follow reviewed merges in this publication.
    pub fn resolve_record(&self, id: &ItemRef) -> Option<&SnapshotObject> {
        self.get(id)
            .or_else(|| self.get(self.retired.get(&id.opaque_reference())?))
    }

    /// Resolve a manuscript identity against this publication only. Missing,
    /// disputed and trashed records leave the embedded snapshot in charge.
    pub fn cited_record(&self, uri: &str) -> Option<&Record> {
        let key = format!("id:{}", uri.strip_prefix("urn:ibis:")?);
        let id = self.resolve_opaque(&key).or_else(|| self.retired.get(&key))?;
        self.get(id)?.object.as_record()
    }

    fn from_sorted(objects: Vec<Arc<SnapshotObject>>) -> Result<Self, ModelError> {
        let cite: Vec<_> = objects
            .iter()
            .filter(|item| !matches!(item.object, LibraryObject::Collection(_) | LibraryObject::Tag(_)))
            .map(|item| (item.object.id(), &item.fingerprints.cite))
            .collect();
        let only_citable = cite.len() == objects.len();
        let cite = digest_json(&cite)?;
        let full = if only_citable
            && objects
                .iter()
                .all(|item| item.fingerprints.cite == item.fingerprints.full)
        {
            cite.clone()
        } else {
            digest_json(
                &objects
                    .iter()
                    .map(|item| (item.object.id(), &item.fingerprints.full))
                    .collect::<Vec<_>>(),
            )?
        };
        let fingerprints = Fingerprints { cite, full };
        let mut opaque_refs = HashMap::with_capacity(objects.len());
        let mut key_owners = HashMap::new();
        for (position, object) in objects.iter().enumerate() {
            opaque_refs.insert(object.object.id().opaque_reference(), position);
            if let LibraryObject::Record(record) = &object.object {
                for key in record.lookup_keys() {
                    let owner = key_owners.entry(key.to_owned()).or_insert(Some(position));
                    // The first copy of a work answers for its key.
                    let same_work = |owner: usize| matches!(&objects[owner].object, LibraryObject::Record(first) if first.same_work_as(record, key));
                    if owner.is_some_and(|owner| owner != position && !same_work(owner)) {
                        *owner = None;
                    }
                }
            }
        }
        Ok(Self {
            objects: objects.into(),
            fingerprints,
            opaque_refs: Arc::new(opaque_refs),
            retired: Arc::default(),
            away: Arc::default(),
            key_owners: Arc::new(key_owners),
        })
    }

    /// Retain the old allocation for objects whose complete content is unchanged.
    /// Both snapshots have already been validated; their fingerprints stay valid.
    pub fn reuse_unchanged(&mut self, previous: &Snapshot) {
        let mut old = previous.objects.iter().peekable();
        for position in 0..self.objects.len() {
            let item = &self.objects[position];
            while old.peek().is_some_and(|old| old.object.id() < item.object.id()) {
                old.next();
            }
            if let Some(old) = old.peek()
                && old.object.id() == item.object.id()
                && old.fingerprints.full == item.fingerprints.full
                && !Arc::ptr_eq(old, item)
            {
                let old = Arc::clone(old);
                Arc::make_mut(&mut self.objects)[position] = old;
            }
        }
    }

    /// Resolve an agent's opaque selector without rescanning or hashing the snapshot.
    pub fn resolve_opaque(&self, reference: &str) -> Option<&ItemRef> {
        let position = *self.opaque_refs.get(reference)?;
        Some(self.objects[position].object.id())
    }

    /// Whether any record answers to this exact key or alias.
    pub fn has_key(&self, key: &str) -> bool {
        self.key_owners.contains_key(key)
    }

    /// The sole record that answers to this exact key or alias in the snapshot.
    pub fn unique_key_owner(&self, key: &str) -> Option<&ItemRef> {
        let position = self.key_owners.get(key).copied().flatten()?;
        Some(self.objects[position].object.id())
    }

    pub fn objects(&self) -> &[Arc<SnapshotObject>] {
        &self.objects
    }
    pub fn fingerprints(&self) -> &Fingerprints {
        &self.fingerprints
    }
    /// The object a caller already holds, also when it has left the library.
    pub fn get(&self, id: &ItemRef) -> Option<&SnapshotObject> {
        self.listed(id).or_else(|| find(&self.away, id))
    }
    /// The object, only while lists and searches show it.
    pub fn listed(&self, id: &ItemRef) -> Option<&SnapshotObject> {
        find(&self.objects, id)
    }
}

fn find<'a>(sorted: &'a [Arc<SnapshotObject>], id: &ItemRef) -> Option<&'a SnapshotObject> {
    let index = sorted.binary_search_by(|item| item.object.id().cmp(id)).ok()?;
    Some(&sorted[index])
}

impl<'de> Deserialize<'de> for Snapshot {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Wire {
            objects: Vec<SnapshotObject>,
            fingerprints: Fingerprints,
        }
        let wire = Wire::deserialize(deserializer)?;
        // Keep only shallow validation metadata: cloning the payload itself
        // could overflow before new() gets to reject excessive nesting.
        let expected: Vec<_> = wire
            .objects
            .iter()
            .map(|item| (item.object.id().clone(), item.fingerprints.clone()))
            .collect();
        let snapshot =
            Self::new(wire.objects.into_iter().map(|item| item.object).collect()).map_err(de::Error::custom)?;
        let actual = snapshot
            .objects
            .iter()
            .map(|item| (item.object.id(), &item.fingerprints));
        if snapshot.fingerprints != wire.fingerprints
            || actual.ne(expected.iter().map(|(id, fingerprints)| (id, fingerprints)))
        {
            return Err(de::Error::custom(ModelError::InvalidFingerprint));
        }
        Ok(snapshot)
    }
}

/// SHA-256 of the value's JSON, streamed without an intermediate copy. The
/// text is canonical because struct fields serialize in declaration order and
/// `serde_json::Map` is a `BTreeMap` here (no `preserve_order` feature).
fn digest_json(value: &impl Serialize) -> Result<Fingerprint, ModelError> {
    struct Digest(Sha256);
    impl std::io::Write for Digest {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    // serde emits many tiny writes. Batch them without changing a single byte
    // of the JSON or materializing a whole-library JSON value.
    let mut digest = std::io::BufWriter::new(Digest(Sha256::new()));
    serde_json::to_writer(&mut digest, value).map_err(|_| ModelError::InvalidObject)?;
    let digest = digest.into_inner().map_err(|_| ModelError::InvalidObject)?;
    Ok(Fingerprint(hex(&digest.0.finalize())))
}

fn validate_value_depth(value: &Value) -> Result<(), ModelError> {
    let mut pending = vec![(value, 0_u8)];
    while let Some((value, depth)) = pending.pop() {
        if depth > 64 {
            return Err(ModelError::InvalidObject);
        }
        match value {
            Value::Array(values) => pending.extend(values.iter().map(|value| (value, depth + 1))),
            Value::Object(object) => pending.extend(object.values().map(|value| (value, depth + 1))),
            _ => {}
        }
    }
    Ok(())
}

fn drop_objects_iteratively(mut objects: Vec<LibraryObject>) {
    for object in &mut objects {
        if let LibraryObject::Record(record) = object {
            for value in std::mem::take(&mut record.csl).into_json_values() {
                drop_value_iteratively(value);
            }
        }
    }
}

fn drop_value_iteratively(value: Value) {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Array(values) => pending.extend(values),
            Value::Object(object) => pending.extend(object.into_values()),
            _ => {}
        }
    }
}

/// Fixed errors deliberately omit source data and locations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ModelError {
    #[error("invalid library identity")]
    InvalidLibraryId,
    #[error("invalid item identity")]
    InvalidItemRef,
    #[error("invalid fingerprint")]
    InvalidFingerprint,
    #[error("duplicate item identity")]
    DuplicateItem,
    #[error("conflicting citation keys")]
    ConflictingCitationKeys,
    #[error("invalid citation key")]
    InvalidCitationKey,
    #[error("invalid library object")]
    InvalidObject,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::json;

    fn round_trip<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(value: &T) {
        let wire = serde_json::to_vec(value).unwrap();
        assert_eq!(*value, serde_json::from_slice::<T>(&wire).unwrap());
    }

    fn id(key: &str) -> ItemRef {
        ItemRef {
            library: LibraryId::digest(b"invented library"),
            key: key.into(),
        }
    }

    fn record() -> Record {
        Record {
            added_at: None,
            id: id("work"),
            csl: std::collections::BTreeMap::from([
                ("type".into(), json!("book")),
                ("title".into(), json!("Invented work")),
            ])
            .into(),
            citation_keys: vec![CitationKey {
                value: "Example2026".into(),
                source: CitationKeySource::Bibtex,
            }],
            aliases: vec!["Earlier2026".into()],
            warnings: vec![],
            identifiers: vec![],
        }
    }

    #[test]
    fn exact_keys_and_aliases_count_each_record_once() {
        let mut north = record();
        north.citation_keys[0].value = "Harbor2024".into();
        north.citation_keys.push(CitationKey {
            value: "Harbor2024".into(),
            source: CitationKeySource::Extra,
        });
        north.aliases = vec!["Harbor2024".into(), "NorthAlias".into(), "SharedAlias".into()];
        let mut south = record();
        south.id.library = LibraryId::digest(b"invented south library");
        south.citation_keys[0].value = "harbor2024".into();
        south.aliases = vec!["SharedAlias".into()];
        let north_id = north.id.clone();
        let south_id = south.id.clone();
        let snapshot = Snapshot::new(vec![LibraryObject::Record(north), LibraryObject::Record(south)]).unwrap();

        assert_eq!(snapshot.unique_key_owner("Harbor2024"), Some(&north_id));
        assert_eq!(snapshot.unique_key_owner("harbor2024"), Some(&south_id));
        assert_eq!(snapshot.unique_key_owner("NorthAlias"), Some(&north_id));
        assert_eq!(snapshot.unique_key_owner("SharedAlias"), None);
        assert_eq!(snapshot.unique_key_owner("HARBOR2024"), None);
    }

    #[test]
    fn source_uncertainty_invalidates_citations_with_or_without_search_identifiers() {
        for identifiers in [
            vec![],
            vec![crate::identifier::parse_query("arXiv:2601.12345").unwrap()],
        ] {
            let mut clean = record();
            clean.identifiers = identifiers;
            let original = Snapshot::new(vec![LibraryObject::Record(clean.clone())]).unwrap();
            clean.warnings = vec![super::super::CitationWarningCode::SourceField];
            let uncertain = Snapshot::new(vec![LibraryObject::Record(clean.clone())]).unwrap();
            assert_ne!(original.fingerprints().cite, uncertain.fingerprints().cite);
            round_trip(&uncertain);
            for warnings in [
                vec![super::super::CitationWarningCode::SentenceCaseExpected],
                vec![super::super::CitationWarningCode::SourceField; 2],
            ] {
                clean.warnings = warnings;
                assert_eq!(
                    Snapshot::new(vec![LibraryObject::Record(clean.clone())]),
                    Err(ModelError::InvalidObject)
                );
            }
        }
    }

    #[test]
    fn opaque_ids_and_hashes_round_trip_without_paths() {
        let library = LibraryId::digest(b"synthetic source identity");
        round_trip(&library);
        round_trip(&LibraryId::new("any-other_source7").unwrap());
        round_trip(&id("参考文献"));
        round_trip(&Fingerprint::of_bytes(b"synthetic"));
        for invalid in [
            "",
            "file:0123",
            "zotero:/invented/path",
            "../secret",
            "with space",
            "https://invalid.example",
            &"a".repeat(65),
        ] {
            assert_eq!(LibraryId::new(invalid), Err(ModelError::InvalidLibraryId));
            assert!(serde_json::from_value::<LibraryId>(json!(invalid)).is_err());
        }
        assert!(serde_json::from_value::<Fingerprint>(json!("invalid")).is_err());
        assert_eq!(serde_json::to_value(library).unwrap().as_str().unwrap().len(), 36);
    }

    #[test]
    fn csl_numbers_survive_the_wire_exactly() {
        let mut record = record();
        // Read without exact float parsing, this year comes back one unit off.
        let issued = serde_json::from_str(r#"{"date-parts": [[2.027770000200e+52]]}"#).unwrap();
        record.csl.insert("issued".into(), issued);
        round_trip(&record);
    }

    #[test]
    fn citation_keys_keep_provenance_and_refuse_conflicts() {
        let mut record = record();
        round_trip(&record);
        round_trip(&record.citation_keys[0]);
        assert_eq!(record.citation_key(), Ok(Some("Example2026")));
        record.citation_keys.push(CitationKey {
            value: "Example2026".into(),
            source: CitationKeySource::Extra,
        });
        assert_eq!(record.citation_key(), Ok(Some("Example2026")));
        record.citation_keys.push(CitationKey {
            value: "Different2026".into(),
            source: CitationKeySource::BetterBibtex,
        });
        assert_eq!(record.citation_key(), Err(ModelError::ConflictingCitationKeys));
    }

    #[test]
    fn snapshot_fingerprints_distinguish_citation_from_display_changes() {
        let attachment = Attachment {
            id: id("file"),
            parent: Some(id("work")),
            title: "Invented".into(),
            media_type: "application/pdf".into(),
            availability: Availability::Unknown,
            content_hash: None,
        };
        let initial = Snapshot::new(vec![LibraryObject::Attachment(attachment.clone())]).unwrap();
        let changed = Snapshot::new(vec![LibraryObject::Attachment(Attachment {
            availability: Availability::OnDisk,
            ..attachment
        })])
        .unwrap();
        assert_eq!(initial.fingerprints().cite, changed.fingerprints().cite);
        assert_ne!(initial.fingerprints().full, changed.fingerprints().full);
        let mut changed = record();
        let before = Snapshot::new(vec![LibraryObject::Record(changed.clone())]).unwrap();
        changed.csl.insert("title".into(), json!("Changed invented title"));
        let after = Snapshot::new(vec![LibraryObject::Record(changed)]).unwrap();
        assert_ne!(before.fingerprints().cite, after.fingerprints().cite);
    }

    #[test]
    fn snapshots_reject_duplicates_and_forged_fingerprints() {
        let object = LibraryObject::Record(record());
        assert_eq!(
            Snapshot::new(vec![object.clone(), object.clone()]),
            Err(ModelError::DuplicateItem)
        );
        let snapshot = Snapshot::new(vec![object]).unwrap();
        let mut value = serde_json::to_value(snapshot).unwrap();
        value["objects"][0]["fingerprints"]["cite"] = json!("0".repeat(64));
        assert!(serde_json::from_value::<Snapshot>(value).is_err());
    }

    #[test]
    fn a_newer_engines_objects_parse_with_their_extra_fields() {
        let snapshot = Snapshot::new(vec![LibraryObject::Record(record())]).unwrap();
        let mut hit = serde_json::to_value(&snapshot.objects()[0]).unwrap();
        hit["added"] = json!(1);
        hit["object"]["data"]["added"] = json!(true);
        hit["fingerprints"]["added"] = json!("x");
        let parsed: SnapshotObject = serde_json::from_value(hit).unwrap();
        assert_eq!(&parsed, snapshot.objects()[0].as_ref());
        // A request's item reference stays strict.
        let mut item = serde_json::to_value(&record().id).unwrap();
        item["added"] = json!(1);
        assert!(serde_json::from_value::<ItemRef>(item).is_err());
    }

    #[test]
    fn hostile_csl_nesting_is_refused_before_recursive_hashing() {
        let mut value = json!("invented");
        for _ in 0..128 {
            value = Value::Array(vec![value]);
        }
        let mut record = record();
        record.csl.insert("title".into(), value);
        assert_eq!(
            Snapshot::new(vec![LibraryObject::Record(record)]),
            Err(ModelError::InvalidObject)
        );
    }
}

/// What a library is. Front ends read this, never the library's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LibraryKind {
    /// A BibTeX, BibLaTeX, CSL-JSON, RIS or CSV file.
    File,
    /// An EndNote XML export read directly as a library file.
    Endnote,
    Zotero,
    /// Data handed to the engine whole, with no source behind it.
    Snapshot,
    /// A library a source adapter reads from a reference manager.
    Adapter,
    /// A folder of PDFs, whose records Ibis keeps in the folder's
    /// `ibis-references.bib`.
    Folder,
    /// A zotero.org library read online with the person's API key and kept
    /// on this computer, for people who use Zotero without its app.
    ZoteroWeb,
}

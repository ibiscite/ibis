//! Which reference a PDF belongs to: one answer for the Reader, the picker and
//! adding references. A new way to tell belongs here, not in one of them.
use super::*;
use crate::write::Identity;
use ibis_core::contract::LibraryObject;

/// How a PDF is known to be a reference's, the surest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Because {
    /// A library file or folder, or Zotero, lists this file.
    Listed,
    /// Ibis keeps the same bytes for it.
    Kept,
    /// The PDF names one of its identifiers.
    Identifier,
    /// Its title is the PDF's, and no author or year says otherwise.
    Title,
}

pub(crate) struct Owner {
    pub item: ItemRef,
    pub because: Because,
}

/// The references a PDF can belong to, the surest first and each once.
pub(crate) struct Owners {
    pub all: Vec<Owner>,
    /// Every library and the PDF itself could be read, so nobody is missing.
    complete: bool,
}

impl Owners {
    /// The reference the PDF certainly belongs to. What a PDF says about itself
    /// is only a suggestion: it can name a cited work, or another edition.
    pub(crate) fn certain(&self) -> Option<&ItemRef> {
        let mut sure = self.all.iter().filter(|owner| owner.because <= Because::Kept);
        let owner = sure.next().filter(|_| self.complete)?;
        sure.next().is_none().then_some(&owner.item)
    }

    /// Whether `item` has the PDF attached, also when another library could
    /// not be read.
    pub(crate) fn hold(&self, item: &ItemRef) -> bool {
        let mut sure = self.all.iter().filter(|owner| owner.because <= Because::Kept);
        sure.any(|owner| owner.item == *item)
    }
}

/// What a PDF says about its work, compared by the one duplicate rule.
pub(crate) struct Said(pub(crate) Identity, Option<String>);

impl Said {
    /// Only what the PDF states: its file name is no title to go by.
    pub(crate) fn new(details: Option<&ibis_sources::pdf::PdfDetails>) -> Self {
        let fields = details.map(crate::write::pdf_fields).unwrap_or_default();
        let id = details.and_then(crate::online::pdf_identifier);
        // A printed version can exclude another draft. It is never evidence
        // for ownership by itself: the number could belong to a citation.
        let version = id
            .as_ref()
            .and_then(ibis_core::identifier::arxiv_version_asked)
            .or_else(|| {
                if id.is_some() {
                    return None;
                }
                let number = details?.page_arxiv.as_ref()?;
                ibis_core::identifier::arxiv_version_asked(&ibis_core::identifier::Identifier::new(
                    "arxiv",
                    number.clone(),
                ))
            });
        let ids = id.iter().map(ibis_core::identifier::Identifier::of_work).collect();
        Self(Identity::read(|field| fields.get(field), ids), version)
    }
}

impl Engine {
    /// `bytes` is read only when Ibis keeps files to compare it with.
    pub(crate) fn pdf_owners(
        &self,
        pdf: &std::path::Path,
        bytes: impl FnOnce() -> Option<Fingerprint>,
        said: Option<&Said>,
        cancel: &Cancellation,
    ) -> Result<Owners, EngineError> {
        let snapshot = self.snapshot()?;
        let (mut owners, mut complete) = self.pdf_listed(pdf, cancel)?;
        let kept: Vec<_> = snapshot
            .objects()
            .iter()
            .filter_map(|object| match &object.object {
                LibraryObject::Attachment(file) => {
                    let parent = snapshot.get(file.parent.as_ref()?)?;
                    Some((parent.object.id(), file.content_hash.as_ref()?))
                }
                _ => None,
            })
            .collect();
        if !kept.is_empty() {
            let bytes = bytes();
            complete &= bytes.is_some();
            let same = kept.into_iter().filter(|(_, hash)| Some(*hash) == bytes.as_ref());
            owners.extend(same.map(|(item, _)| (item.clone(), Because::Kept)));
        }
        for object in snapshot.objects().iter().filter(|_| said.is_some()) {
            cancel.check()?;
            if let (Some(Said(said, version)), Some(record)) = (said, object.object.as_record()) {
                let held = Identity::of(record);
                if said.possible_pdf_owner(&held, version.as_deref()) {
                    let because = if said.shares_identifier(&held) {
                        Because::Identifier
                    } else {
                        Because::Title
                    };
                    owners.push((record.id.clone(), because));
                }
            }
        }
        cancel.check()?;
        owners.sort_by_key(|(_, because)| *because);
        let mut seen = std::collections::HashSet::new();
        owners.retain(|(item, _)| seen.insert(item.clone()));
        let all = owners.into_iter().map(|(item, because)| Owner { item, because });
        Ok(Owners {
            all: all.collect(),
            complete,
        })
    }

    /// The references that have the PDF at `path` attached: in a library file
    /// or folder, or in Zotero's storage. False when a library could not be read.
    fn pdf_listed(
        &self,
        pdf: &std::path::Path,
        cancel: &Cancellation,
    ) -> Result<(Vec<(ItemRef, Because)>, bool), EngineError> {
        let state = self.state()?;
        let mut owners = std::collections::BTreeMap::new();
        let (mut zotero, mut complete) = (None, true);
        for library in state.libraries.values() {
            cancel.check()?;
            match library.kind {
                LibraryKind::File | LibraryKind::Folder => {
                    let Some(path) = self.file_path(&library.id)? else {
                        continue;
                    };
                    let stop = || cancel.is_cancelled();
                    match ibis_sources::attachment_parents(&path, pdf, self.outside_library(), &stop) {
                        Ok(found) => owners.extend(found.into_iter().map(|(parent, full)| (parent, Some(full)))),
                        Err(_) => complete = false,
                    }
                }
                // One reading holds every chosen Zotero library.
                LibraryKind::Zotero if zotero.is_none() => zotero = Some(self.zotero_reading()),
                _ => {}
            }
        }
        match zotero {
            Some(Ok((reading, port))) => {
                let transport = &mut ibis_sources::zotero_source::LocalZotero::on_port(port);
                let parent = reading.stored_parent(transport, pdf, &|| cancel.is_cancelled());
                // Zotero stores this file, but not for a reference it could name.
                complete &= parent.is_some() || ibis_sources::zotero_source::stored_key(pdf).is_none();
                owners.extend(parent.map(|parent| (parent, None)));
            }
            Some(Err(_)) => complete = false,
            None => {}
        }
        cancel.check()?;
        if owners.is_empty() {
            return Ok((Vec::new(), complete));
        }
        let found = state.index.snapshot().objects().iter().filter_map(|object| {
            let record = object.object.as_record()?;
            // A file edited since it was loaded can have another work under the same key.
            let same = |row: &SnapshotObject, full: &Option<Fingerprint>| {
                full.as_ref().is_none_or(|full| *full == row.fingerprints.full)
            };
            let held = owners
                .get(&record.id)
                .is_some_and(|full| same(self.source_row(&record.id).as_ref().unwrap_or(object), full));
            held.then(|| (record.id.clone(), Because::Listed))
        });
        Ok((found.collect(), complete))
    }
}

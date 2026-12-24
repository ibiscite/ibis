//! Citation keys for Zotero references that have none. Ibis suggests them, and
//! saves them in Zotero's own Citation Key field once the person agrees.
use super::*;
use ibis_sources::WarningCode;
use std::collections::HashSet;

/// A reference and the key it would take.
pub(crate) type SuggestedKey = (ItemRef, String);

impl Engine {
    /// A key for each of `items`, in the pattern its library uses, or none when
    /// Ibis can't save them all: only the Zotero on this computer takes keys,
    /// and one whose Better BibTeX keys were not read may have them already.
    pub(crate) fn suggest_keys(&self, items: &[ItemRef]) -> Option<Vec<SuggestedKey>> {
        let (snapshot, libraries) = self.health().ok()?;
        let taken: HashSet<String> = snapshot
            .objects()
            .iter()
            .filter_map(|object| object.object.as_record())
            .flat_map(Record::lookup_keys)
            .map(str::to_lowercase)
            .collect();
        let mut keys: Vec<SuggestedKey> = Vec::new();
        let style = KeyStyle::infer(snapshot.objects());
        for item in items {
            let info = libraries.iter().find(|info| info.id == item.library)?;
            let unread = |warning: &ibis_sources::SourceWarning| warning.code == WarningCode::CitationKeysUnavailable;
            if info.zotero.is_none() || info.warnings.iter().any(unread) {
                return None;
            }
            let record = snapshot.get(item)?.object.as_record()?;
            if record.citation_key() != Ok(None) {
                return None;
            }
            let used = |key: &str| {
                taken.contains(&key.to_lowercase()) || keys.iter().any(|(_, other)| other.eq_ignore_ascii_case(key))
            };
            let key = style.key(&CitableFields::new(record.csl.to_map()), used);
            keys.push((item.clone(), key));
        }
        (!keys.is_empty()).then_some(keys)
    }

    /// Save the keys the person agreed to. Nothing that has a key by now is touched.
    pub(crate) fn save_keys(&self, keys: &[SuggestedKey], cancel: &Cancellation) -> Result<(), WriteError> {
        let settings = self.write_settings()?;
        let mut written = HashSet::new();
        let saved = keys.iter().try_for_each(|(item, key)| {
            cancelled(cancel)?;
            let Destination::Zotero {
                library, zotero, route, ..
            } = self.zotero_destination(&settings, Some(&item.library))?
            else {
                return Err(WriteProblem::LibraryKind.into());
            };
            let client = zotero::connect(&settings, &self.zotero_root(), &route, zotero)?;
            let _writer = zotero::DirectWriter::open(&settings, &client, zotero)?;
            client.set_citation_key(zotero, &item.key, key)?;
            written.insert(library);
            Ok(())
        });
        for library in &written {
            let _ = self.reload_libraries(Some(library), &Cancellation::default());
        }
        saved
    }
}

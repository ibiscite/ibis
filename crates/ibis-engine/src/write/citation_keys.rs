//! Citation keys for Zotero references that have none. Ibis suggests them, and
//! saves them in Zotero's own Citation Key field once the person agrees.
use super::*;
use ibis_sources::WarningCode;
use std::collections::HashSet;

/// A reference, as it read when it was offered the key it would take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SuggestedKey {
    item: ItemRef,
    read: Fingerprint,
    pub(crate) key: String,
}

/// Names an offer, so an answer to it is never taken for another.
pub(crate) fn offer(keys: &[SuggestedKey]) -> Fingerprint {
    let mut named = String::new();
    for suggested in keys {
        for part in [
            suggested.item.library.as_str(),
            &suggested.item.key,
            suggested.read.as_str(),
            &suggested.key,
        ] {
            named.push_str(part);
            named.push('\0');
        }
    }
    Fingerprint::of_bytes(named.as_bytes())
}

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
            let found = snapshot.get(item)?;
            let record = found.object.as_record()?;
            if record.citation_key() != Ok(None) {
                return None;
            }
            let used = |key: &str| {
                taken.contains(&key.to_lowercase()) || keys.iter().any(|other| other.key.eq_ignore_ascii_case(key))
            };
            let key = style.key(&CitableFields::new(record.csl.to_map()), used);
            keys.push(SuggestedKey {
                item: item.clone(),
                read: found.fingerprints.full.clone(),
                key,
            });
        }
        (!keys.is_empty()).then_some(keys)
    }

    /// Save the keys the person agreed to, all as offered or none: each item is
    /// still the work it was, has no key by now, and nothing else took the key.
    pub(crate) fn save_keys(&self, offered: &[SuggestedKey], cancel: &Cancellation) -> Result<(), WriteError> {
        let settings = self.write_settings()?;
        let store = Proposals::beside(&settings).lock()?;
        // Each version first, then the library: what is read is that version or a
        // later one, and Zotero refuses to write over a later one.
        let mut writes = Vec::with_capacity(offered.len());
        for SuggestedKey { item, key, .. } in offered {
            cancelled(cancel)?;
            let Destination::Zotero {
                library, zotero, route, ..
            } = self.zotero_destination(&settings, Some(&item.library))?
            else {
                return Err(WriteProblem::LibraryKind.into());
            };
            let client = zotero::connect(&settings, &self.zotero_root(), &route, zotero)?;
            let version = client.keyless_version(zotero, &item.key)?;
            writes.push((library, zotero, client, version, item, key));
        }
        let libraries: HashSet<LibraryId> = writes.iter().map(|(library, ..)| library.clone()).collect();
        // Any open file can use the key by now. One that can't be read keeps no key
        // from being saved, but the reference's own library has to be read.
        let open = self.libraries().map_err(|_| WriteProblem::NoTarget)?.libraries;
        for info in open
            .iter()
            .filter(|info| info.zotero.is_none() && info.zotero_web.is_none())
        {
            let _ = self.reload_libraries(Some(&info.id), cancel);
        }
        for library in &libraries {
            cancelled(cancel)?;
            self.reload_libraries(Some(library), cancel)
                .map_err(|_| WriteProblem::ZoteroWrite)?;
        }
        let items: Vec<ItemRef> = offered.iter().map(|suggested| suggested.item.clone()).collect();
        if self.suggest_keys(&items).as_deref() != Some(offered) {
            return Err(WriteProblem::Changed.into());
        }
        let steps = offered
            .iter()
            .map(|key| {
                crate::logbook::zotero::step(
                    &key.item.library,
                    &key.item.key,
                    offer(std::slice::from_ref(key)),
                    None,
                    None,
                )
            })
            .collect();
        let change = bib::plan(("give-keys", "home-give-keys"), steps)?;
        let saved = store.logbook().send_each(change, |permit| {
            let (library, zotero, client, version, item, key) = &writes[permit.step];
            cancelled(cancel)?;
            let _writer = zotero::DirectWriter::open(&settings, client, *zotero)?;
            client
                .allowed(permit, library, false)?
                .set_citation_key(*zotero, &item.key, *version, key)
        });
        for library in &libraries {
            let _ = self.reload_libraries(Some(library), &Cancellation::default());
        }
        saved
    }
}

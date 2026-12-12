//! Better BibTeX keys from the private copy (see [`crate::zotero_local::bbt`]). A store that
//! is present but cannot be read marks the snapshot's keys unknown; it never
//! fails the library read.
use super::private_copy::Copy;
use super::{ClosedError, ClosedSnapshot};
use crate::zotero_local::bbt::{self, StoredKey};
use std::collections::BTreeMap;
use std::io::Read;

const READ_ONLY: &str = "better-bibtex/read-only.json";
/// `read-only.json` is parsed whole, which can take many times its size in
/// memory; real files hold one short record per read-only item. A larger file
/// leaves keys unknown.
const MAX_READ_ONLY: u64 = 16 * 1024 * 1024;

/// Better BibTeX serves Zotero's own key first, even for read-only groups.
pub(super) fn attach(copy: &Copy, skipped: bool, snapshot: &mut ClosedSnapshot) {
    let found = match read_only(copy) {
        Ok(keys) if !skipped => keys,
        _ => {
            snapshot.better_bibtex_unknown = true;
            return;
        }
    };
    if found.is_empty() {
        return;
    }
    let mut items = BTreeMap::new();
    for (l, library) in snapshot.libraries.iter().enumerate() {
        for (i, item) in library.items.iter().enumerate() {
            items.insert((library.library_id, item.data.key.clone()), (l, i));
        }
    }
    for key in found {
        let Some(&(l, i)) = items.get(&(key.library_id, key.item_key)) else {
            continue;
        };
        let item = &mut snapshot.libraries[l].items[i].data;
        if item.fields.get("citationKey").is_some_and(|own| !own.trim().is_empty()) {
            continue;
        }
        // Two different keys already make the item's key ambiguous.
        if !item.better_bibtex_keys.contains(&key.citation_key) && item.better_bibtex_keys.len() < 2 {
            item.better_bibtex_keys.push(key.citation_key);
        }
    }
}

fn read_only(copy: &Copy) -> Result<Vec<StoredKey>, ClosedError> {
    let file = match std::fs::File::open(copy.file(READ_ONLY)) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(ClosedError::PrivateStorage),
    };
    let mut bytes = Vec::new();
    file.take(MAX_READ_ONLY + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ClosedError::PrivateStorage)?;
    if bytes.len() as u64 > MAX_READ_ONLY {
        return Err(ClosedError::TooLarge);
    }
    bbt::read_only_keys(&bytes).map_err(|_| ClosedError::Damaged)
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;

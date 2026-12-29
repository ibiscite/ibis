//! The latest observed citation lists from explicit Home checks.
use ibis_core::contract::home::HomeCitation;
use ibis_core::contract::picker::PickerPeek;
use ibis_core::contract::{ItemRef, Language};
use ibis_os::sync::MutexExt;
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

const MAX_DOCUMENTS: usize = 20;
const MAX_ITEMS: usize = 1_000;
const MAX_SHOWN: usize = 5;

#[derive(Clone, Default)]
pub(crate) struct CheckedDocuments(Arc<Mutex<Vec<Document>>>);

struct Document {
    path: String,
    items: HashSet<ItemRef>,
}

impl CheckedDocuments {
    pub(super) fn observe(&self, path: String, citations: &[HomeCitation]) {
        let mut items = HashSet::new();
        for item in citations.iter().flat_map(|citation| &citation.items) {
            items.insert(item.clone());
            if items.len() == MAX_ITEMS {
                break;
            }
        }
        let mut documents = self.0.recover_lock();
        documents.retain(|document| document.path != path);
        if !items.is_empty() {
            documents.insert(0, Document { path, items });
            documents.truncate(MAX_DOCUMENTS);
        }
    }

    /// Their places, the newest first.
    pub(super) fn paths(&self) -> Vec<String> {
        let documents = self.0.recover_lock();
        documents.iter().map(|document| document.path.clone()).collect()
    }

    pub(crate) fn show(&self, language: Language, item: &ItemRef, peek: &mut PickerPeek) {
        let titles = self.titles(item);
        if titles.is_empty() {
            return;
        }
        let heading = crate::catalogue::say(language, "picker-checked-documents", &[]);
        let note = peek.note.get_or_insert_with(String::new);
        if !note.is_empty() {
            note.push('\n');
        }
        note.push_str(&heading);
        for title in titles {
            note.push('\n');
            note.push_str(&title);
        }
    }

    fn titles(&self, item: &ItemRef) -> Vec<String> {
        let documents = self.0.recover_lock();
        let mut seen = HashSet::new();
        documents
            .iter()
            .filter(|document| document.items.contains(item))
            .filter_map(|document| Path::new(&document.path).file_name()?.to_str())
            .filter(|name| !name.chars().any(char::is_control) && seen.insert(*name))
            .take(MAX_SHOWN)
            .map(str::to_owned)
            .collect()
    }

    pub(crate) fn clear(&self) {
        self.0.recover_lock().clear();
    }
}

//! New references, saved where the library keeps its own: Zotero or the `.bib`.
use super::*;
use crate::write::{self, undo};
use ibis_core::contract::Fingerprint;
use ibis_core::contract::write::Became;

/// What Undo takes back, and the words for it, as the open library shows it.
pub(super) fn offered(settings: &Path, engine: Option<&crate::Engine>, words: Words) -> Option<UndoOffer> {
    let offer = newest(settings, engine)?;
    Some(UndoOffer {
        change: offer.change.clone(),
        label: label(words, engine, &offer),
    })
}

fn newest(settings: &Path, engine: Option<&crate::Engine>) -> Option<undo::Offer> {
    let store = write::Proposals::beside(settings);
    let mut offers = undo::offers(&store);
    // Only the last change may reach outside the open library. An ordinary
    // addition to a library that doubles as a project never qualifies.
    if let Some(last) = offers.last()
        && matches!(last.step, undo::Step::Named { .. })
        && let crate::logbook::Undo::Library(libraries) = store.logbook().record(&last.change)?.change.undo
        && engine.and_then(crate::Engine::library_print) == Some(libraries)
        && undo::still_undoes(&store, &last.file, &last.change)
        && crate::settings::load(settings).cites().is_ok_and(|saved| {
            crate::abilities::changes::project_takes(saved, &last.file, crate::chosen::Chosen::saved)
        })
    {
        return offers.pop();
    }
    let open = engine.and_then(crate::Engine::add_library);
    let belongs = |offer: &undo::Offer| match &offer.step {
        undo::Step::Named { document: Some(_), .. } => true,
        // Its list may be what can't be opened.
        _ if offer.stuck && (open.is_none() || offer.file.parent() == Some(store.logbook().dir())) => true,
        undo::Step::Zotero { library, .. } | undo::Step::Collection { library, .. } => Some(library) == open.as_ref(),
        _ => Some(ibis_sources::library_id(&offer.file)) == open,
    };
    offers.retain(belongs);
    // An older change that can be taken back comes before a newer one that can't.
    // With none, the newest stays: the press says why, and the file may come back
    // as it was.
    let ready = offers.iter().rposition(|offer| {
        !matches!(offer.step, undo::Step::Named { .. }) || undo::still_undoes(&store, &offer.file, &offer.change)
    });
    match ready {
        Some(at) => Some(offers.swap_remove(at)),
        None => offers.pop(),
    }
}

fn label(words: Words, engine: Option<&crate::Engine>, offer: &undo::Offer) -> String {
    use undo::Step::*;
    let file = offer.file.file_name().unwrap_or_default().to_string_lossy();
    if offer.stuck {
        return words.with("home-let-go", &[("file", &file)]);
    }
    let action = match &offer.step {
        Waiting => return words.with("home-local-undo-file", &[("file", &file)]),
        Named { action, .. } if action == "merge" => return words.with("home-merge-undo", &[("file", &file)]),
        Named { action, .. }
            if matches!(
                action.as_str(),
                "rename-key" | "fill-mark" | "fix-entries" | "replace-fields"
            ) =>
        {
            return words.with("home-local-undo-file", &[("file", &file)]);
        }
        // Its title is the name of the PDF.
        Named { action, .. } if action == "attach-pdf" => words.get("home-attach-pdf"),
        Named { title, .. } | Zotero { title, .. } | Collection { title, .. } => title.clone(),
    };
    let library = match &offer.step {
        Zotero { library, .. } | Collection { library, .. } => library.clone(),
        _ => ibis_sources::library_id(&offer.file),
    };
    let name = engine.and_then(|engine| engine.picker_library_name(&library));
    let action = format!(
        "{} · {}",
        action.trim_end_matches('…'),
        name.unwrap_or(file.into_owned())
    );
    words.with("home-local-undo", &[("action", &action)])
}

impl Work {
    pub(in crate::home) fn change_library(&self, change: HomeLibraryChange) -> Result<HomeResult, String> {
        if let HomeLibraryChange::Undo { change } = change {
            return self.take_back(&change);
        }
        crate::abilities::window::library(self, &change)
    }

    /// What was added, and its Undo.
    pub(crate) fn added(&self, batch: write::Batch) -> HomeResult {
        let mut message = crate::catalogue::batch(self.words.0, &batch);
        // What was added stays, and the rest can be tried again.
        let problem = batch.stopped.is_some() || batch.without_pdf > 0;
        message.extend(batch.stopped.map(|error| self.words.problem(error.into())));
        HomeResult::LibraryChanged {
            message: message.join(" "),
            problem,
            items: if batch.items.len() == batch.added && batch.added <= SELECTION_LIMIT {
                batch.items
            } else {
                vec![]
            },
            undo: batch.undo.and_then(|undo| self.undoable(&undo)),
        }
    }

    /// The Undo of the change just made.
    pub(crate) fn undoable(&self, change: &Fingerprint) -> Option<UndoOffer> {
        let offer = undo::offer(&write::Proposals::beside(&self.settings), change)?;
        Some(UndoOffer {
            change: change.clone(),
            label: label(self.words, Some(&self.engine), &offer),
        })
    }

    fn take_back(&self, change: &Fingerprint) -> Result<HomeResult, String> {
        // Recheck the same offer a fresh Library view would show.
        let offer = newest(&self.settings, Some(&self.engine))
            .filter(|offer| offer.change == *change)
            .ok_or_else(|| self.words.error(stale()))?;
        // Such as a list that is open in another program: the same Undo can work next time.
        let again = |message: String| match self.undoable(change) {
            Some(undo) => Ok(HomeResult::LibraryChanged {
                problem: true,
                message,
                items: vec![],
                undo: Some(undo),
            }),
            None => Err(message),
        };
        let left = match self.engine.undo_change(&self.settings, &offer, &self.cancel) {
            Ok(left) => left,
            Err(error) => return again(self.words.problem(error.into())),
        };
        if left.refused() {
            let message = self.words.left(&left.pdfs, &left.claims);
            let message = message.unwrap_or_else(|| self.words.error(stale()));
            return if left.claims.iter().any(|claim| claim.is == Became::CantTell) {
                again(message)
            } else {
                Err(message)
            };
        }
        let mut items = Vec::new();
        let complete = left.claims.iter().all(|claim| claim.is == Became::TakenBack);
        let message = if offer.stuck {
            self.words.get("home-let-go-done")
        } else {
            if let undo::Step::Named { action, .. } = &offer.step
                && action == "attach-pdf"
                && let Some(claim) = left.claims.iter().find(|one| one.is == Became::TakenBack)
                && let Ok(snapshot) = self.engine.snapshot()
                && let Some(item) = snapshot.unique_key_owner(&claim.spot)
                && item.library == ibis_sources::library_id(&offer.file)
            {
                items.push(item.clone());
            }
            crate::catalogue::library_undo(self.words.0, &offer.step, &left.pdfs, &left.claims)
        };
        Ok(HomeResult::LibraryChanged {
            problem: !left.pdfs.is_empty() || !complete,
            message,
            items,
            undo: None,
        })
    }
}

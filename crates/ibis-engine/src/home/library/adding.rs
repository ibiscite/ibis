//! New references, saved where the library keeps its own: Zotero or the `.bib`.
use super::*;
use crate::write::{self, WriteProblem, undo};
use ibis_core::contract::Fingerprint;
use ibis_core::contract::write::Became;
use ibis_os::atomic_file::AtomicFile;

// The logbook names the project file. Only this window knows the source
// libraries. Keep one fingerprint so reopening them can offer the same Undo.
const PROJECT_UNDO: &str = "library-project-undo";

fn receipt(engine: &crate::Engine, change: &Fingerprint) -> Option<Fingerprint> {
    let libraries = engine.libraries().ok()?.libraries;
    if libraries.is_empty() {
        return None;
    }
    let ids: Vec<_> = libraries.into_iter().map(|info| info.id).collect();
    Some(Fingerprint::of_bytes(&serde_json::to_vec(&(ids, change)).ok()?))
}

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
        && let Some(expected) = engine.and_then(|engine| receipt(engine, &last.change))
        && crate::settings::read_regular_bytes(&settings.with_file_name(PROJECT_UNDO))
            .is_ok_and(|saved| saved == expected.as_str().as_bytes())
        && store.logbook().record(&last.change)?.change.action == "add-to-project"
        && crate::settings::load(settings).cites().is_ok_and(|saved| {
            saved
                .device
                .writings
                .iter()
                .any(|writing| writing.appends() && writing.bibliography.as_ref() == Some(&last.file))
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
    offers.into_iter().rfind(belongs)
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
        use HomeLibraryChange::*;
        let read = |inputs| {
            self.read_intake(inputs, None, Default::default())
                .map_err(|error| self.words.error(error))
        };
        match change {
            DropFiles { paths } => {
                if let [path] = paths.as_slice()
                    && merge::bibliography(Path::new(path))
                    && Path::new(path).is_file()
                    && self.merge_library().is_ok()
                {
                    return self.read_merge(path.into());
                }
                let inputs = intake::Inputs::given(paths, String::new()).map_err(|error| self.words.error(error))?;
                read(inputs)
            }
            ReadMerge { path } => self.read_merge(path.into()),
            ReadIntake { paths, text } => {
                let inputs = intake::Inputs::given(paths, text).map_err(|error| self.words.error(error))?;
                read(inputs)
            }
            Save { draft, library } => self.save_new(draft, library),
            AttachPdf {
                item,
                title,
                author,
                year,
                path,
            } => self.attach_pdf(item, (title, author, year), Path::new(&path)),
            Undo { change } => self.take_back(&change),
        }
    }

    fn save_new(&self, draft: RecordDraft, library: Option<LibraryId>) -> Result<HomeResult, String> {
        let mut form = fields::form(self.words, Some(draft));
        if library.is_none() || library != self.engine.add_library() {
            form.problem = Some(self.words.get("intake-changed"));
            return Ok(HomeResult::RecordProblems { form: Box::new(form) });
        }
        let Some((csl, key)) = fields::checked(&mut form, self.words) else {
            return Ok(HomeResult::RecordProblems { form: Box::new(form) });
        };
        let added = self
            .engine
            .add_destination(&self.settings, library.as_ref())
            .and_then(|to| self.engine.add_new(&self.settings, to, csl.to_map(), key, &self.cancel));
        match added {
            Ok(added) => Ok(self.added(added)),
            Err(error) => {
                let text = self.words.problem(error.clone().into());
                let key = form.fields.iter_mut().find(|field| field.id == fields::KEY);
                match (error.kind(), key) {
                    (WriteProblem::KeyTaken, Some(field)) if !field.value.trim().is_empty() => {
                        field.problem = Some(self.words.get("record-duplicate-key"));
                    }
                    _ => form.problem = Some(text),
                }
                Ok(HomeResult::RecordProblems { form: Box::new(form) })
            }
        }
    }

    /// What was added, and its Undo.
    pub(super) fn added(&self, batch: write::Batch) -> HomeResult {
        let mut message = vec![self.words.counted("intake-saved", &[("count", batch.added)])];
        if batch.without_pdf > 0 {
            message.push(self.words.counted("intake-no-pdf", &[("count", batch.without_pdf)]));
        }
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

    fn attach_pdf(&self, item: ItemRef, shown: (String, String, String), path: &Path) -> Result<HomeResult, String> {
        // The list shows a long title or author shortened.
        let is_it = |record: &Record| {
            let (title, author, year) = summary(record);
            (shown.0 == title || shown.0 == row_title(&title, self.words))
                && (shown.1 == author || shown.1 == capped(&author, 240))
                && shown.2 == year
        };
        let undo = self
            .engine
            .attach_pdf(&self.settings, &item, &is_it, path, &self.cancel)
            .map_err(|error| self.words.problem(error.into()))?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let id = if undo.is_some() {
            "home-pdf-attached"
        } else {
            "home-pdf-attached-already"
        };
        let message = self.words.with(id, &[("file", &name)]);
        Ok(HomeResult::LibraryChanged {
            problem: false,
            message,
            undo: undo.and_then(|undo| self.undoable(&undo)),
            items: vec![item],
        })
    }

    pub(in crate::home) fn remember_project(&self, change: &Fingerprint) {
        if let Some(mark) = receipt(&self.engine, change) {
            let path = self.settings.with_file_name(PROJECT_UNDO);
            let _ = AtomicFile::new(&path, mark.as_str().as_bytes()).and_then(AtomicFile::replace);
        }
    }

    /// The Undo of the change just made.
    pub(in crate::home) fn undoable(&self, change: &Fingerprint) -> Option<UndoOffer> {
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
        let left = self
            .engine
            .undo_change(&self.settings, &offer, &self.cancel)
            .map_err(|error| self.words.problem(error.into()))?;
        if left.refused() {
            return Err(self
                .words
                .left(&left.pdfs, &left.claims)
                .unwrap_or_else(|| self.words.error(stale())));
        }
        let mut items = Vec::new();
        let complete = left.claims.iter().all(|claim| claim.is == Became::TakenBack);
        let message = if offer.stuck {
            self.words.get("home-let-go-done")
        } else {
            let done = complete.then(|| match &offer.step {
                undo::Step::Named { action, title, .. } if action == "attach-pdf" => {
                    if let Some(claim) = left.claims.first()
                        && let Ok(snapshot) = self.engine.snapshot()
                        && let Some(item) = snapshot.unique_key_owner(&claim.spot)
                        && item.library == ibis_sources::library_id(&offer.file)
                    {
                        items.push(item.clone());
                    }
                    self.words.with("home-pdf-detached", &[("file", title)])
                }
                undo::Step::Named { action, .. } if !matches!(action.as_str(), "add-reference" | "import") => {
                    let file = offer.file.file_name().unwrap_or_default().to_string_lossy();
                    self.words.with("home-change-undone", &[("file", &file)])
                }
                undo::Step::Collection { .. } => self.words.get("collection-undone"),
                undo::Step::Waiting => {
                    let file = offer.file.file_name().unwrap_or_default().to_string_lossy();
                    self.words.with("home-change-undone", &[("file", &file)])
                }
                _ => self.words.get("picker-online-undone"),
            });
            let claims = if complete { &[][..] } else { &left.claims };
            [done, self.words.left(&left.pdfs, claims)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        };
        Ok(HomeResult::LibraryChanged {
            problem: !left.pdfs.is_empty() || !complete,
            message,
            items,
            undo: None,
        })
    }
}

//! New references, saved where the library keeps its own: Zotero or the `.bib`.
use super::*;
use crate::write::{self, WriteProblem, change};
use ibis_core::contract::Fingerprint;
use ibis_core::contract::write::Became;

/// What Undo takes back, and the words for it, as the open library shows it.
pub(super) fn offered(settings: &Path, engine: Option<&crate::Engine>, words: Words) -> Option<UndoOffer> {
    let store = write::Proposals::beside(settings);
    let open = engine.and_then(crate::Engine::add_library);
    let saved = std::cell::LazyCell::new(|| crate::settings::load(settings));
    // Add to Project writes the project's file, leaving the source library open.
    let project = |file: &Path| {
        saved.cites().is_ok_and(|settings| {
            settings
                .device
                .writings
                .iter()
                .any(|writing| writing.appends() && writing.bibliography.as_deref() == Some(file))
        })
    };
    let belongs = |offer: &change::Offer| match &offer.step {
        change::Step::Repair { .. } | change::Step::Carry { .. } => true,
        // Its list may be what can't be opened.
        _ if offer.stuck && open.is_none() => true,
        change::Step::Zotero { library, .. } => Some(library) == open.as_ref(),
        change::Step::Add if project(&offer.file) => true,
        _ => Some(ibis_sources::library_id(&offer.file)) == open,
    };
    let offer = change::offers(&store).into_iter().rfind(belongs)?;
    Some(UndoOffer {
        change: offer.change.clone(),
        label: label(words, engine, &offer),
    })
}

fn label(words: Words, engine: Option<&crate::Engine>, offer: &change::Offer) -> String {
    use change::Step::*;
    let file = offer.file.file_name().unwrap_or_default().to_string_lossy();
    if offer.stuck {
        return words.with("home-let-go", &[("file", &file)]);
    }
    let action = match &offer.step {
        Change | Repair { .. } | Carry { .. } => return words.with("home-local-undo-file", &[("file", &file)]),
        Merge => return words.with("home-merge-undo", &[("file", &file)]),
        Named { title } => title.clone(),
        Attach { .. } => words.get("home-attach-pdf"),
        Zotero { ids, .. } if ids.len() > 1 => words.get("home-local-import"),
        Import => words.get("home-local-import"),
        Add | Zotero { .. } => words.get("home-add-reference"),
    };
    let library = match &offer.step {
        Zotero { library, .. } => library.clone(),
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

    /// The Undo of the change just made.
    pub(in crate::home) fn undoable(&self, change: &Fingerprint) -> Option<UndoOffer> {
        let offer = change::offer(&write::Proposals::beside(&self.settings), change)?;
        Some(UndoOffer {
            change: change.clone(),
            label: label(self.words, Some(&self.engine), &offer),
        })
    }

    fn take_back(&self, change: &Fingerprint) -> Result<HomeResult, String> {
        // Only the newest: an older one may stand on what a newer one wrote.
        let store = write::Proposals::beside(&self.settings);
        let newest = offered(&self.settings, Some(&self.engine), self.words);
        // A project's file is not the open library, so its own newest counts.
        let project = |offer: &change::Offer| {
            matches!(offer.step, change::Step::Add | change::Step::Named { .. })
                && change::offers(&store)
                    .into_iter()
                    .rfind(|other| other.file == offer.file)
                    .is_some_and(|newest| newest.change == offer.change)
        };
        let offer = change::offer(&store, change)
            .filter(|offer| newest.is_some_and(|newest| newest.change == *change) || project(offer))
            .ok_or_else(|| self.words.error(stale()))?;
        let left = self
            .engine
            .undo_change(&self.settings, &offer, &self.cancel)
            .map_err(|error| self.words.problem(error.into()))?;
        let (item, message) = match &offer.step {
            _ if offer.stuck => (None, self.words.get("home-let-go-done")),
            change::Step::Attach { item, pdf } => (
                Some(item.clone()),
                self.words.with("home-pdf-detached", &[("file", pdf)]),
            ),
            step => {
                let done = match step {
                    change::Step::Change | change::Step::Repair { .. } | change::Step::Merge => {
                        let file = offer.file.file_name().unwrap_or_default().to_string_lossy();
                        self.words.with("home-change-undone", &[("file", &file)])
                    }
                    _ => self.words.get("picker-online-undone"),
                };
                let said = [
                    left.claims.is_empty().then_some(done),
                    self.words.left(&left.pdfs, &left.claims),
                ];
                (None, said.into_iter().flatten().collect::<Vec<_>>().join(" "))
            }
        };
        Ok(HomeResult::LibraryChanged {
            problem: !left.pdfs.is_empty() || !left.claims.iter().all(|claim| claim.is == Became::TakenBack),
            message,
            items: item.into_iter().collect(),
            undo: None,
        })
    }
}

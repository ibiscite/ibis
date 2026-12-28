//! New references, saved where the library keeps its own: Zotero or the `.bib`.
use super::*;
use crate::write::{self, WriteProblem, change};
use ibis_core::contract::Fingerprint;
use ibis_os::sync::MutexExt;

/// What Undo takes back, and the words for it, as the open library shows it.
pub(super) fn offered(
    settings: &Path,
    seen: &mut change::Seen,
    engine: Option<&crate::Engine>,
    words: Words,
) -> Option<UndoOffer> {
    let store = write::Proposals::beside(settings);
    let open = engine.and_then(crate::Engine::add_library);
    let belongs = |offer: &&change::Offer| match &offer.step {
        change::Step::Repair { .. } => true,
        // Its list may be what can't be opened.
        _ if offer.stuck && open.is_none() => true,
        change::Step::Zotero { library, .. } => Some(library) == open.as_ref(),
        _ => Some(ibis_sources::library_id(&offer.file)) == open,
    };
    let offer = change::offers(&store, seen).rfind(belongs)?;
    Some(UndoOffer {
        change: offer.change.clone(),
        label: label(words, engine, offer),
    })
}

fn label(words: Words, engine: Option<&crate::Engine>, offer: &change::Offer) -> String {
    use change::Step::*;
    let file = offer.file.file_name().unwrap_or_default().to_string_lossy();
    if offer.stuck {
        return words.with("home-let-go", &[("file", &file)]);
    }
    let action = match &offer.step {
        Change | Repair { .. } => return words.with("home-local-undo-file", &[("file", &file)]),
        Merge => return words.with("home-merge-undo", &[("file", &file)]),
        Attach { .. } => "home-attach-pdf",
        Zotero { ids, .. } if ids.len() > 1 => "home-local-import",
        Import => "home-local-import",
        Add | Zotero { .. } => "home-add-reference",
    };
    let library = match &offer.step {
        Zotero { library, .. } => library.clone(),
        _ => ibis_sources::library_id(&offer.file),
    };
    let name = engine.and_then(|engine| engine.picker_library_name(&library));
    let action = words.get(action);
    let action = format!("{} · {}", action.trim_end_matches('…'), name.unwrap_or_default());
    words.with("home-local-undo", &[("action", &action)])
}

impl Work {
    pub(in crate::home) fn change_library(&self, change: HomeLibraryChange) -> Result<HomeResult, String> {
        use HomeLibraryChange::*;
        let read = |inputs, why, decided| {
            self.read_intake(inputs, why, decided)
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
                read(inputs, None, Default::default())
            }
            ReadMerge { path } => self.read_merge(path.into()),
            MergeDetails { revision, id } => self.merge_details(revision, id),
            ToggleMerge { revision, id } => self.toggle_merge(revision, id),
            PreviewMergeText { revision, path } => self.merge_text(revision, path.map(PathBuf::from)),
            ApplyMerge { revision } => self.apply_merge(revision),
            ReadIntake { paths, text } => {
                let inputs = intake::Inputs::given(paths, text).map_err(|error| self.words.error(error))?;
                read(inputs, None, Default::default())
            }
            ReviewTitles {
                revision,
                picks,
                titles,
            } => {
                let (inputs, decided) = self
                    .intake
                    .recover_lock()
                    .as_ref()
                    .ok_or_else(|| self.words.error(stale()))?
                    .titled(revision, &picks, &titles)
                    .map_err(|_| self.words.get("picker-flag-needs-title"))?;
                read(inputs, None, decided)
            }
            LookUpIntake {
                revision,
                picks,
                titles,
            } => {
                let (mut inputs, mut decided) = self.again(revision, &picks)?;
                decided.drafts(titles);
                inputs.online = true;
                read(inputs, None, decided)
            }
            SaveIntake { revision, picks } => match self.save_intake(revision, &picks) {
                Err(error) if error.kind() == WriteProblem::Changed => {
                    // Something changed since the review: show it again as it is now.
                    let (mut inputs, decided) = self.again(revision, &picks)?;
                    inputs.send_nothing();
                    // A file edit can reach the writer before its watcher has
                    // published the new edition for this comparison.
                    self.engine.read_changed_files(&self.cancel);
                    let mut why = vec![self.words.get("intake-changed")];
                    why.extend(self.words.pdfs_stay(error.pdfs()));
                    read(inputs, Some(why.join(" ")), decided)
                }
                Err(error) => Err(self.words.problem(error.into())),
                Ok(saved) => saved,
            },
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

    fn again(&self, revision: u64, picks: &[usize]) -> Result<(intake::Inputs, intake::Decisions), String> {
        let pending = self.intake.recover_lock();
        let again = pending.as_ref().map(|proposal| proposal.again(revision, picks));
        again
            .unwrap_or_else(|| Err(stale()))
            .map_err(|error| self.words.error(error))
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
    pub(super) fn undoable(&self, change: &Fingerprint) -> Option<UndoOffer> {
        let offer = change::offer(&write::Proposals::beside(&self.settings), change)?;
        Some(UndoOffer {
            change: change.clone(),
            label: label(self.words, Some(&self.engine), &offer),
        })
    }

    fn take_back(&self, change: &Fingerprint) -> Result<HomeResult, String> {
        // Only the newest: an older one may stand on what a newer one wrote.
        let mut seen = change::Seen::new();
        let newest = offered(&self.settings, &mut seen, Some(&self.engine), self.words);
        let offer = newest
            .filter(|newest| newest.change == *change)
            .and_then(|_| change::offer(&write::Proposals::beside(&self.settings), change))
            .ok_or_else(|| self.words.error(stale()))?;
        let pdfs = self
            .engine
            .undo_change(&self.settings, &offer, &self.cancel)
            .map_err(|error| self.words.problem(error.into()))?;
        let (item, message) = match &offer.step {
            _ if offer.stuck => (None, self.words.get("home-let-go-done")),
            change::Step::Attach { item, pdf } => {
                (Some(item.clone()), self.words.with("home-pdf-detached", &[("file", pdf)]))
            }
            _ => {
                let said = [Some(self.words.get("picker-online-undone")), self.words.pdfs_stay(&pdfs)];
                (None, said.into_iter().flatten().collect::<Vec<_>>().join(" "))
            }
        };
        Ok(HomeResult::LibraryChanged {
            problem: !pdfs.is_empty(),
            message,
            items: item.into_iter().collect(),
            undo: None,
        })
    }
}

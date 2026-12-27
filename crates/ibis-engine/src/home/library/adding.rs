//! New references, saved where the library keeps its own: Zotero or the `.bib`.
use super::*;
use crate::write::{self, WriteProblem};
use ibis_core::contract::Fingerprint;
use ibis_os::sync::MutexExt;
use std::sync::Mutex;

/// The last change made here, while it can be taken back. The profile keeps it
/// (`picker/connection/history.rs`), so it outlives the window that made it.
pub(crate) type Last = Arc<Mutex<Option<Added>>>;

pub(crate) struct Added {
    library: Option<LibraryId>,
    offer: HomeLibraryUndo,
    undo: TakeBack,
    /// The reference that stays when this is undone, and what to say then.
    kept: Option<(ItemRef, String)>,
}

enum TakeBack {
    Works(write::BatchUndo),
    /// A key corrected in a document.
    Manuscript(PathBuf),
}

/// Keep the change `token` names to the file at `path`: a document's keys, or a
/// bibliography.
pub(in crate::home) fn changed_file(last: &Last, words: Words, path: &Path, token: &Fingerprint, document: bool) {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    *last.recover_lock() = Some(Added {
        library: (!document).then(|| ibis_sources::library_id(path)),
        offer: HomeLibraryUndo {
            change: token.clone(),
            label: words.with("home-local-undo-file", &[("file", &file)]),
        },
        undo: if document {
            TakeBack::Manuscript(path.into())
        } else {
            TakeBack::Works(write::BatchUndo::File {
                path: path.into(),
                token: token.clone(),
            })
        },
        kept: None,
    });
}

/// The change `token` names was taken back where it was made.
pub(in crate::home) fn taken_back(last: &Last, token: &Fingerprint) {
    last.recover_lock().take_if(|added| added.offer.change == *token);
}

pub(super) fn offered(last: &Last, engine: Option<&crate::Engine>) -> Option<HomeLibraryUndo> {
    let library = engine.and_then(crate::Engine::add_library);
    last.recover_lock()
        .as_ref()
        .filter(|a| a.library.is_none() || a.library == library)
        .map(|a| a.offer.clone())
}

impl Work {
    pub(in crate::home) fn change_library(&self, change: HomeLibraryChange) -> Result<HomeResult, String> {
        use HomeLibraryChange::*;
        let read = |inputs, why, decided| {
            self.read_intake(inputs, why, decided)
                .map_err(|error| self.words.error(error))
        };
        match change {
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
            Ok(added) => Ok(self.added(added, "home-add-reference")),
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
    pub(super) fn added(&self, batch: write::Batch, action: &str) -> HomeResult {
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
            undo: Some(self.undoable(batch.undo, action, None)),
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
            undo: undo.map(|undo| {
                let undone = self.words.with("home-pdf-detached", &[("file", &name)]);
                self.undoable(undo, "home-attach-pdf", Some((item.clone(), undone)))
            }),
            items: vec![item],
        })
    }

    /// Keep `undo` as the last change, named after `action`.
    fn undoable(&self, undo: write::BatchUndo, action: &str, kept: Option<(ItemRef, String)>) -> HomeLibraryUndo {
        let library = kept
            .as_ref()
            .map(|(item, _)| item.library.clone())
            .or_else(|| self.engine.add_library());
        let name = library
            .as_ref()
            .and_then(|id| self.engine.picker_library_name(id))
            .unwrap_or_default();
        let action = self.words.get(action);
        let offer = HomeLibraryUndo {
            change: Fingerprint::of_bytes(format!("{undo:?}").as_bytes()),
            label: self.words.with(
                "home-local-undo",
                &[("action", &format!("{} · {name}", action.trim_end_matches('…')))],
            ),
        };
        *self.last.recover_lock() = Some(Added {
            library,
            offer: offer.clone(),
            undo: TakeBack::Works(undo),
            kept,
        });
        offer
    }

    fn take_back(&self, change: &Fingerprint) -> Result<HomeResult, String> {
        let library = self.engine.add_library();
        let added = {
            let mut last = self.last.recover_lock();
            last.take_if(|added| added.offer.change == *change && (added.library.is_none() || added.library == library))
        };
        let added = added.ok_or_else(|| self.words.error(stale()))?;
        let undone = match added.undo {
            TakeBack::Works(undo) => self
                .engine
                .undo_works(&self.settings, undo, &self.cancel)
                .map_err(|(error, left)| (error, TakeBack::Works(left))),
            TakeBack::Manuscript(path) => {
                let store = write::Proposals::beside(&self.settings);
                write::manuscript::undo(&store, &path, change, &self.cancel)
                    .map(|()| Vec::new())
                    .map_err(|error| (error, TakeBack::Manuscript(path)))
            }
        };
        match undone {
            Ok(pdfs) => {
                let (item, message) = added.kept.unzip();
                let undone = || {
                    let stay = self.words.pdfs_stay(&pdfs);
                    let said = [Some(self.words.get("picker-online-undone")), stay];
                    said.into_iter().flatten().collect::<Vec<_>>().join(" ")
                };
                Ok(HomeResult::LibraryChanged {
                    problem: !pdfs.is_empty(),
                    message: message.unwrap_or_else(undone),
                    items: item.into_iter().collect(),
                    undo: None,
                })
            }
            Err((error, undo)) => {
                self.last.recover_lock().get_or_insert(Added { undo, ..added });
                Err(self.words.problem(error.into()))
            }
        }
    }
}

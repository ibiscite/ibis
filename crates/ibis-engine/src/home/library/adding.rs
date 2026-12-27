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
    /// In the order the command returned, their text before our list.
    Merge {
        library: PathBuf,
        files: std::collections::VecDeque<write::bibtools::FileUndo>,
        restored: Option<(PathBuf, Fingerprint)>,
    },
}

// A chosen Windows file has a drive path, but the library reader identifies
// it by its verbatim path. Never bind the receipt to a redirected file.
fn changed_library(path: &Path) -> LibraryId {
    #[cfg(windows)]
    {
        let chosen = path.to_owned();
        if let Some(Some(real)) = ibis_sources::inspect_io(move || std::fs::canonicalize(chosen).ok())
            && ibis_sources::plain_disk(&real).as_os_str() == path.as_os_str()
        {
            return ibis_sources::library_id(&real);
        }
    }
    ibis_sources::library_id(path)
}

/// Keep the change `token` names to the file at `path`: a document's keys, or a
/// bibliography.
pub(in crate::home) fn changed_file(last: &Last, words: Words, path: &Path, token: &Fingerprint, document: bool) {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    *last.recover_lock() = Some(Added {
        library: (!document).then(|| changed_library(path)),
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

impl Added {
    fn belongs_to(&self, engine: Option<&crate::Engine>) -> bool {
        let current = engine.and_then(crate::Engine::add_library);
        if self.library.is_some() && self.library != current {
            return false;
        }
        let TakeBack::Merge { library, .. } = &self.undo else {
            return true;
        };
        current
            .and_then(|id| engine?.proposal_path(&id))
            .and_then(|path| Chosen::file(&path).ok())
            .is_some_and(|file| file.as_os_str() == library.as_os_str())
    }
}

pub(super) fn offered(last: &Last, engine: Option<&crate::Engine>) -> Option<HomeLibraryUndo> {
    last.recover_lock()
        .as_ref()
        .filter(|added| added.belongs_to(engine))
        .map(|added| added.offer.clone())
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

    pub(super) fn merged(&self, library: PathBuf, files: Vec<write::bibtools::FileUndo>) -> HomeLibraryUndo {
        let offer = HomeLibraryUndo {
            change: Fingerprint::of_bytes(format!("{library:?}{files:?}").as_bytes()),
            label: self.words.with(
                "home-merge-undo",
                &[("file", &library.file_name().unwrap_or_default().to_string_lossy())],
            ),
        };
        *self.last.recover_lock() = Some(Added {
            library: self.engine.add_library(),
            offer: offer.clone(),
            undo: TakeBack::Merge {
                library,
                files: files.into(),
                restored: None,
            },
            kept: None,
        });
        offer
    }

    fn take_back(&self, change: &Fingerprint) -> Result<HomeResult, String> {
        let added = {
            let mut last = self.last.recover_lock();
            last.take_if(|added| added.offer.change == *change && added.belongs_to(Some(&self.engine)))
        };
        let added = added.ok_or_else(|| self.words.error(stale()))?;
        let retrying_list = matches!(&added.undo, TakeBack::Merge { restored: Some(_), .. });
        let undone = match added.undo {
            TakeBack::Works(undo) => self
                .engine
                .undo_works(&self.settings, undo, &self.cancel)
                .map_err(|(error, left)| (error, TakeBack::Works(left))),
            TakeBack::Merge {
                library,
                mut files,
                mut restored,
            } => {
                let store = write::Proposals::beside(&self.settings);
                let mut result = Ok(Vec::new());
                while let Some(file) = files.front() {
                    let undo = if file.file == library {
                        // Keep the stamp from the backup, even across a failed
                        // list Undo. Check it inside the final replacement guard.
                        write::bib::undo_while(&store, &library, &file.token, &self.cancel, &|| {
                            if let Some((path, stamp)) = &restored {
                                write::manuscript::target(path).map_err(|_| WriteProblem::Changed)?;
                                let text = write::bib::read(path).map_err(|_| WriteProblem::Changed)?;
                                if Fingerprint::of_bytes(text.as_bytes()) != *stamp {
                                    return Err(WriteProblem::Changed);
                                }
                            }
                            Ok(())
                        })
                        .map(|_| ())
                    } else {
                        // The manuscript checks its own token before writing.
                        // Preflight the list first so both must still match.
                        files
                            .iter()
                            .find(|next| next.file == library)
                            .map_or(Ok(()), |list| {
                                write::bib::check_merge_undo(&store, &library, &list.token)
                            })
                            .and_then(|()| {
                                write::manuscript::undo_and_stamp(&store, &file.file, &file.token, &self.cancel)
                            })
                            .map(|stamp| restored = Some((file.file.clone(), stamp)))
                    };
                    if let Err(error) = undo {
                        result = Err((
                            error,
                            TakeBack::Merge {
                                library,
                                files,
                                restored,
                            },
                        ));
                        break;
                    }
                    files.pop_front();
                }
                result
            }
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
                let message = match &undo {
                    TakeBack::Merge {
                        library,
                        restored: Some((text, _)),
                        ..
                    } if !retrying_list => self.words.with(
                        "home-merge-undo-partial",
                        &[("text", &write::place(text)), ("list", &write::place(library))],
                    ),
                    _ => self.words.problem(error.into()),
                };
                self.last.recover_lock().get_or_insert(Added { undo, ..added });
                Err(message)
            }
        }
    }
}

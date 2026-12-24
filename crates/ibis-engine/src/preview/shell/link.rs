use super::*;
use contract::{PreviewLinkCommand as Command, PreviewLinkDialog, PreviewLinkRequest, PreviewLinkRow};
use ibis_core::{
    contract::{Csl, LibraryKind, picker::PickerRow},
    identifier::{Identifier, of_record},
};

const LIMIT: usize = 50;

#[derive(Clone)]
struct Candidate {
    choice: links::Choice,
    row: PreviewLinkRow,
}

#[derive(Clone)]
pub struct Dialog {
    prior: Option<String>,
    notice: Option<String>,
    available: bool,
    draft: Csl,
    identifier: Option<Identifier>,
    title: String,
    rows: Vec<Candidate>,
    query: String,
    chosen: Option<u32>,
    create: bool,
}

impl Dialog {
    fn search(&mut self, source: &Engine, query: String, cancel: &Cancellation) -> Result<(), EngineError> {
        if query.len() > 512 {
            return Err(ErrorCode::BadInput.into());
        }
        let mut rows = Vec::new();
        let mut titles = Vec::new();
        let libraries = source.libraries()?.libraries;
        let candidate = |row: PickerRow, reason: Option<&str>| {
            // Ibis keeps a linked copy of what a library file or Zotero holds. A person knows it by where it lives.
            let provider = source.manager_counterpart(&row.id);
            let name = [&provider.library, &row.id.library]
                .into_iter()
                .filter_map(|id| {
                    libraries
                        .iter()
                        .find(|l| l.kind != LibraryKind::Snapshot && l.id == *id)
                })
                .find_map(|l| {
                    let name = source.picker_library_name(&l.id)?;
                    Some(crate::picker::library_display_name(l.kind, &name))
                })
                .unwrap_or_else(|| word("preview-link-local", &[]));
            Candidate {
                choice: links::Choice::Existing {
                    provider,
                    item: row.id,
                    cite: row.cite,
                },
                row: PreviewLinkRow {
                    title: row.title,
                    byline: row.full_byline,
                    source: name,
                    reason: reason.map(|id| word(id, &[])),
                },
            }
        };
        let details = crate::picker::RowDetails {
            citekey: true,
            doi: true,
            ..Default::default()
        };
        if query.trim().is_empty() {
            let title = self.title.trim().to_lowercase();
            for object in source.snapshot()?.objects() {
                cancel.check()?;
                let Some(record) = object.object.as_record() else {
                    continue;
                };
                let matched = |reason| {
                    crate::picker::row(object, catalogue::language(), details).map(|row| candidate(row, Some(reason)))
                };
                if self
                    .identifier
                    .as_ref()
                    .is_some_and(|id| of_record(record).contains(id))
                {
                    rows.extend(matched("preview-link-id"));
                } else if titles.len() < LIMIT
                    && record
                        .csl
                        .get("title")
                        .and_then(Value::as_str)
                        .is_some_and(|held| held.trim().to_lowercase() == title)
                {
                    titles.extend(matched("preview-link-title"));
                }
                if rows.len() >= LIMIT {
                    break;
                }
            }
        } else {
            let found = crate::picker::search(source, &query, &[], catalogue::language(), details.into(), cancel)?;
            rows.extend(
                found
                    .sections
                    .into_iter()
                    .flat_map(|s| s.rows)
                    .map(|row| candidate(row, None)),
            );
        }
        rows.extend(titles);
        rows.truncate(LIMIT);
        self.query = query;
        self.chosen = (!rows.is_empty()).then_some(0);
        self.create = false;
        self.rows = rows;
        Ok(())
    }
}

/// Keep the accepted identity and action, without retaining the whole library.
#[derive(Clone)]
pub struct Binding {
    saved: String,
    provider: ItemRef,
    pub(super) zotero: Option<String>,
}

pub(super) enum Turn {
    Ready(Reply),
    Work(Box<Task>),
}

pub struct Task {
    pub(in crate::preview) doc: Arc<PreviewDocument>,
    settings: PathBuf,
    session: LibrarySession,
    operation: Operation,
}

pub(super) enum Operation {
    Prepare { restore_only: bool },
    Search(Box<Dialog>, String),
    Save(Option<String>, links::Choice),
    Cite(Box<CitationRequest>, Option<String>, Binding, Made),
}

impl Task {
    pub(super) fn restore_only(&self) -> bool {
        matches!(self.operation, Operation::Prepare { restore_only: true })
    }

    pub(in crate::preview) fn run(
        self,
        host: &Engine,
        cancel: &Cancellation,
        deadline: Instant,
        details: impl FnOnce() -> Option<ibis_sources::pdf::PdfDetails>,
    ) -> Result<PreviewResult, EngineError> {
        let mut doc = self.doc;
        let prior = match self.operation {
            Operation::Prepare { .. } => links::prior(&self.settings, &doc)?,
            _ => None,
        };
        // Typing and a PDF that was just opened can use the picker cache.
        // Restore, confirmation and citation always ask for a fresh
        // observation, even after a failed opening.
        let reload = match self.operation {
            Operation::Search(..) => false,
            // That cache does not know which files Zotero stores.
            Operation::Prepare { restore_only } => {
                prior.is_some() || !restore_only || ibis_sources::zotero_source::stored_key(&doc.source.path).is_some()
            }
            _ => true,
        };
        let publication = self.session.reader(host, &self.settings, cancel, deadline, reload)?;
        let engine = &publication.engine;
        let linked = |doc: Arc<PreviewDocument>, saved| {
            let item = doc.source.reference.as_ref().ok_or_else(links::changed)?;
            let binding = Binding {
                saved,
                provider: engine.manager_counterpart(item),
                zotero: reveal(engine, ItemSelector::Id(item.clone())),
            };
            Ok(PreviewResult::Restored { doc, binding })
        };
        let notice = match self.operation {
            Operation::Search(mut dialog, query) => {
                dialog.available = publication.available;
                dialog.search(engine, query, cancel)?;
                return Ok(PreviewResult::Link(dialog));
            }
            Operation::Cite(request, quote, binding, made) => {
                let reply = copy_citation(engine, &request, quote, cancel)?;
                let _guard = delivery(engine, &request.items[0].item, &binding.provider)?;
                check_snapshot(&doc.source)?;
                if links::prior(&self.settings, &doc)?.as_ref() != Some(&binding.saved) {
                    return Err(links::changed());
                }
                return Ok(PreviewResult::Cited(Box::new(reply), made));
            }
            Operation::Save(expected, choice) => {
                let _guard = match &choice {
                    links::Choice::Existing { item, provider, .. } => Some(delivery(engine, item, provider)?),
                    links::Choice::Create(_) => None,
                };
                check_snapshot(&doc.source)?;
                let saved = links::save(
                    &publication,
                    &self.settings,
                    Arc::make_mut(&mut doc),
                    expected.as_deref(),
                    choice,
                    || cancel.is_cancelled() || Instant::now() >= deadline,
                )?;
                return linked(doc, saved);
            }
            Operation::Prepare { restore_only } => {
                let notice = match &prior {
                    Some(json) => match links::restore(&publication, Arc::make_mut(&mut doc), json)? {
                        None => return linked(doc, json.clone()),
                        notice => notice,
                    },
                    None => None,
                };
                // A library that has this PDF attached already says whose it is.
                // What a person confirmed goes first, also when that work changed since.
                let owner = if prior.is_none() {
                    engine.pdf_owner(&doc.source.path, cancel).ok().flatten()
                } else {
                    None
                };
                cancel.check()?;
                if let Some(owner) = owner
                    && let Some(row) = engine.snapshot()?.get(&owner.id)
                {
                    let choice = links::Choice::Existing {
                        provider: engine.manager_counterpart(&owner.id),
                        cite: row.fingerprints.cite.clone(),
                        item: owner.id,
                    };
                    let stopped = || cancel.is_cancelled() || Instant::now() >= deadline;
                    let bound = Arc::make_mut(&mut doc);
                    let saved = links::save(&publication, &self.settings, bound, None, choice, stopped)?;
                    return linked(doc, saved);
                }
                if restore_only && prior.is_none() {
                    return Ok(PreviewResult::NoLink);
                }
                notice
            }
        };
        cancel.check()?;
        let details = details();
        let details = details.as_ref();
        let fields = crate::online::pdf_draft(details, &doc.source.path);
        let title = fields["title"].as_str().unwrap_or_default().trim().to_owned();
        let mut dialog = Dialog {
            prior,
            notice: notice.map(|(id, title)| {
                let title = if title.is_empty() {
                    word("picker-native-untitled", &[])
                } else {
                    title
                };
                word(id, &[("title", &title)])
            }),
            available: publication.available,
            draft: fields.into(),
            identifier: details.and_then(crate::online::pdf_identifier),
            title,
            rows: Vec::new(),
            query: String::new(),
            chosen: None,
            create: false,
        };
        dialog.search(engine, String::new(), cancel)?;
        Ok(PreviewResult::Link(Box::new(dialog)))
    }
}

fn delivery<'a>(
    engine: &'a Engine,
    item: &ItemRef,
    provider: &ItemRef,
) -> Result<std::sync::MutexGuard<'a, ()>, EngineError> {
    if engine.manager_counterpart(item) != *provider {
        return Err(links::changed());
    }
    engine
        .lock_picker_delivery(std::slice::from_ref(provider))
        .map_err(|_| links::changed())
}

impl View {
    pub(super) fn task(
        &self,
        info: &Arc<PreviewDocument>,
        settings: &std::path::Path,
        operation: Operation,
    ) -> Box<Task> {
        Box::new(Task {
            doc: info.clone(),
            settings: settings.into(),
            session: self.links.clone(),
            operation,
        })
    }

    pub(super) fn link_work(
        &self,
        info: &Arc<PreviewDocument>,
        settings: &std::path::Path,
        restore_only: bool,
    ) -> PreviewWork {
        PreviewWork::Link(self.task(info, settings, Operation::Prepare { restore_only }))
    }

    pub(super) fn linked(&self, doc: u64) -> Result<Reply, EngineError> {
        let info = self.info.as_ref().ok_or(ErrorCode::NotFound)?;
        let source = &info.source;
        Ok(Reply::Linked {
            doc,
            reference: source.reference.clone().ok_or(ErrorCode::NotFound)?,
            title: source.title.clone().unwrap_or_else(|| word("preview-window", &[])),
            authors: source.authors.clone(),
            year: source.year.clone(),
            zotero: self.linked.as_ref().is_some_and(|binding| binding.zotero.is_some()),
            resume: self.after_link.is_some(),
        })
    }

    pub(super) fn finish_link(
        &mut self,
        doc: u64,
        cx: &Context<'_>,
        result: PreviewResult,
    ) -> Result<Reply, EngineError> {
        let info = self.authorize(cx.engine)?;
        if let PreviewResult::Restored { doc: restored, binding } = result {
            self.info = Some(restored);
            self.linked = Some(binding);
            self.dialog = None;
            return self.linked(doc);
        }
        if info.source.reference.is_some() {
            return self.linked(doc);
        }
        let PreviewResult::Link(dialog) = result else {
            return if self.dialog.is_some() {
                self.link_reply(doc)
            } else {
                Ok(Reply::Empty {})
            };
        };
        self.dialog = Some(dialog);
        self.link_turn += 1;
        self.link_reply(doc)
    }

    pub(super) fn link_reply(&self, doc: u64) -> Result<Reply, EngineError> {
        let dialog = self.dialog.as_ref().ok_or(ErrorCode::NotFound)?;
        let confirm = if dialog.create {
            "preview-link-create-confirm"
        } else {
            "preview-link-confirm"
        };
        Ok(Reply::Link {
            value: Box::new(PreviewLinkDialog {
                doc,
                turn: self.link_turn,
                title: word("preview-link", &[]),
                search_label: word("preview-link-search", &[]),
                query: dialog.query.clone(),
                count_label: catalogue::count_in(catalogue::language(), "picker-result-count", dialog.rows.len())
                    .unwrap_or_default(),
                rows: dialog.rows.iter().map(|c| c.row.clone()).collect(),
                chosen: dialog.chosen,
                notice: dialog
                    .notice
                    .clone()
                    .or_else(|| (!dialog.available).then(|| word("preview-link-unavailable", &[]))),
                empty: dialog.rows.is_empty().then(|| word("preview-link-empty", &[])),
                create_label: word("preview-link-create", &[("title", &dialog.title)]),
                create_enabled: !dialog.title.is_empty(),
                create_selected: dialog.create,
                confirm_label: word(confirm, &[]),
                confirm_enabled: dialog.create || dialog.chosen.is_some(),
                cancel_label: word("preview-link-cancel", &[]),
            }),
        })
    }

    pub(super) fn command(&mut self, request: PreviewLinkRequest, cx: &Context<'_>) -> Result<Turn, EngineError> {
        let PreviewLinkRequest { doc, turn, command } = request;
        if turn != self.link_turn {
            return Err(links::changed());
        }
        let dialog = self.dialog.as_mut().ok_or(ErrorCode::NotFound)?;
        let info = self.info.as_ref().ok_or(ErrorCode::NotFound)?;
        match command {
            Command::Cancel {} => {
                self.dialog = None;
                self.after_link = None;
                return Ok(Turn::Ready(Reply::Empty {}));
            }
            Command::Search { query } => {
                let operation = Operation::Search(dialog.clone(), query);
                return Ok(Turn::Work(self.task(info, cx.settings, operation)));
            }
            Command::Choose { row } if (row as usize) < dialog.rows.len() => {
                dialog.chosen = Some(row);
                dialog.create = false;
            }
            Command::Previous {} | Command::Next {} => {
                let step = if matches!(command, Command::Next {}) { 1 } else { -1 };
                let current = dialog.chosen.map(|i| i as usize);
                if let Some(index) = crate::picker::session::moved_index(dialog.rows.len(), current, step) {
                    dialog.chosen = Some(index as u32);
                    dialog.create = false;
                }
            }
            Command::Create {} if !dialog.title.is_empty() => {
                dialog.create = true;
                dialog.chosen = None;
            }
            Command::Confirm {} => {
                let choice = if dialog.create {
                    links::Choice::Create(dialog.draft.clone())
                } else {
                    let candidate = dialog
                        .chosen
                        .and_then(|i| dialog.rows.get(i as usize))
                        .ok_or(ErrorCode::BadInput)?;
                    candidate.choice.clone()
                };
                let operation = Operation::Save(dialog.prior.clone(), choice);
                return Ok(Turn::Work(self.task(info, cx.settings, operation)));
            }
            _ => return Err(ErrorCode::BadInput.into()),
        }
        self.link_turn += 1;
        self.link_reply(doc).map(Turn::Ready)
    }
}

#[cfg(test)]
mod tests;

use super::*;
use crate::{library::store::LocalLibrary, settings::LibrarySetting};
use contract::{PreviewLinkCommand as Command, PreviewLinkDialog, PreviewLinkRequest, PreviewLinkRow};
use ibis_core::{
    contract::{Csl, SnapshotObject},
    identifier::{Identifier, of_record},
};

const LIMIT: usize = 50;

struct Candidate {
    item: ItemRef,
    cite: Fingerprint,
    row: PreviewLinkRow,
}

pub(super) struct Dialog {
    prior: Option<ItemRef>,
    source: LinkSource,
    local: Option<Box<Engine>>,
    saved_at: Option<std::time::SystemTime>,
    draft: Csl,
    identifier: Option<Identifier>,
    title: String,
    rows: Vec<Candidate>,
    query: String,
    chosen: Option<u32>,
    create: bool,
}

impl Dialog {
    fn can_create(&self) -> bool {
        !matches!(self.source, LinkSource::Unchecked) && !self.title.is_empty()
    }

    fn search(&mut self, engine: &Engine, query: String) -> Result<(), EngineError> {
        if query.len() > 512 {
            return Err(ErrorCode::BadInput.into());
        }
        let mut rows = Vec::new();
        let mut titles = Vec::new();
        let external = match &self.source {
            LinkSource::Libraries(ids) if !ids.is_empty() => Some((engine, Some(ids))),
            _ => None,
        };
        let committed = self.local.as_deref().map(|engine| (engine, None));
        for (source, libraries) in external.into_iter().chain(committed) {
            let candidate = |object: &SnapshotObject, reason: Option<&str>| {
                let row = crate::picker::row(
                    object,
                    catalogue::language(),
                    crate::picker::RowDetails {
                        citekey: true,
                        doi: true,
                        ..Default::default()
                    },
                )?;
                let name = if libraries.is_none() {
                    word("preview-link-local", &[])
                } else {
                    source.picker_library_name(&row.id.library).unwrap_or_default()
                };
                Some(Candidate {
                    item: row.id,
                    cite: row.cite,
                    row: PreviewLinkRow {
                        title: row.title,
                        byline: row.full_byline,
                        source: name,
                        reason: reason.map(|id| word(id, &[])),
                    },
                })
            };
            if query.trim().is_empty() {
                let title = self.title.trim().to_lowercase();
                for object in source.snapshot()?.objects() {
                    let Some(record) = object.object.as_record() else {
                        continue;
                    };
                    if libraries.is_some_and(|ids| !ids.contains(&record.id.library)) {
                        continue;
                    }
                    if self
                        .identifier
                        .as_ref()
                        .is_some_and(|id| of_record(record).contains(id))
                    {
                        rows.extend(candidate(object, Some("preview-link-id")));
                    } else if titles.len() < LIMIT
                        && record
                            .csl
                            .get("title")
                            .and_then(Value::as_str)
                            .is_some_and(|held| held.trim().to_lowercase() == title)
                    {
                        titles.extend(candidate(object, Some("preview-link-title")));
                    }
                    if rows.len() >= LIMIT {
                        break;
                    }
                }
            } else {
                let request = crate::request::SearchRequest {
                    query: query.clone(),
                    limit: LIMIT,
                    libraries: libraries.cloned(),
                    tag: None,
                    collection: None,
                    display: None,
                    context: None,
                    interpret_locator: false,
                };
                let found = source.search(&request, &Cancellation::default())?;
                rows.extend(found.hits.iter().filter_map(|hit| candidate(&hit.item, None)));
            }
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

impl View {
    pub(super) fn link_library(&self, default: Option<LibrarySetting>) -> Option<LibrarySetting> {
        self.library_file.clone().map(LibrarySetting::Bibtex).or(default)
    }

    pub(super) fn linked(&self, doc: u64, engine: &Engine) -> Result<Reply, EngineError> {
        let info = self.info.as_ref().ok_or(ErrorCode::NotFound)?;
        let source = &info.source;
        Ok(Reply::Linked {
            doc,
            reference: source.reference.clone().ok_or(ErrorCode::NotFound)?,
            title: source.title.clone().unwrap_or_else(|| word("preview-window", &[])),
            authors: source.authors.clone(),
            year: source.year.clone(),
            zotero: can_reveal(engine, source),
            cite_enabled: true,
        })
    }

    pub(super) fn finish_link(
        &mut self,
        doc: u64,
        cx: &Context<'_>,
        result: PreviewResult,
    ) -> Result<Reply, EngineError> {
        let info = self.authorize(cx.engine)?;
        if let PreviewResult::Restored { doc: restored, labels } = result {
            if self.dialog.is_some() {
                return Ok(Reply::Empty {});
            }
            if info.source.reference.is_none() {
                self.info = Some(restored);
            }
            if labels.is_some() {
                self.labels = labels;
            }
            return self.linked(doc, cx.engine);
        }
        if info.source.reference.is_some() {
            return self.linked(doc, cx.engine);
        }
        let PreviewResult::Link {
            prior,
            source,
            details,
            local,
            saved_at,
        } = result
        else {
            return Ok(Reply::Empty {});
        };
        let details = details.as_deref();
        let fields = crate::online::pdf_draft(details, &info.source.path);
        let title = fields["title"].as_str().unwrap_or_default().trim().to_owned();
        let mut dialog = Dialog {
            prior,
            local,
            source,
            saved_at,
            draft: fields.into(),
            identifier: details.and_then(crate::online::pdf_identifier),
            title,
            rows: Vec::new(),
            query: String::new(),
            chosen: None,
            create: false,
        };
        dialog.search(cx.engine, String::new())?;
        self.dialog = Some(Box::new(dialog));
        self.link_reply(doc)
    }

    pub(super) fn link_reply(&mut self, doc: u64) -> Result<Reply, EngineError> {
        let dialog = self.dialog.as_ref().ok_or(ErrorCode::NotFound)?;
        self.link_turn += 1;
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
                notice: match dialog.source {
                    LinkSource::Libraries(_) => None,
                    LinkSource::Unavailable => Some(word("preview-link-unavailable", &[])),
                    LinkSource::Unchecked => Some(word("preview-link-unchecked", &[])),
                },
                empty: (dialog.rows.is_empty() && !matches!(dialog.source, LinkSource::Unchecked))
                    .then(|| word("preview-link-empty", &[])),
                create_label: word("preview-link-create", &[("title", &dialog.title)]),
                create_enabled: dialog.can_create(),
                create_selected: dialog.create,
                confirm_label: word(
                    if dialog.create {
                        "preview-link-create-confirm"
                    } else {
                        "preview-link-confirm"
                    },
                    &[],
                ),
                confirm_enabled: dialog.create || dialog.chosen.is_some(),
                cancel_label: word("preview-link-cancel", &[]),
            }),
        })
    }

    pub(super) fn link(&mut self, request: PreviewLinkRequest, cx: &Context<'_>) -> Result<Reply, EngineError> {
        let PreviewLinkRequest { doc, turn, command } = request;
        if turn != self.link_turn {
            return Err(links::changed());
        }
        let dialog = self.dialog.as_mut().ok_or(ErrorCode::NotFound)?;
        match command {
            Command::Cancel {} => {
                self.dialog = None;
                return Ok(Reply::Empty {});
            }
            Command::Search { query } => {
                let saved_at = LocalLibrary::saved_at(&crate::settings::library_root(cx.settings)?);
                if saved_at != dialog.saved_at && !matches!(dialog.source, LinkSource::Unchecked) {
                    dialog.local = links::local_library(cx.settings)?;
                    dialog.saved_at = saved_at;
                }
                dialog.search(cx.engine, query)?
            }
            Command::Choose { row } if (row as usize) < dialog.rows.len() => {
                dialog.chosen = Some(row);
                dialog.create = false;
            }
            Command::Previous {} | Command::Next {} => {
                if !dialog.rows.is_empty() {
                    let last = dialog.rows.len() as u32 - 1;
                    dialog.chosen = Some(match dialog.chosen {
                        None => 0,
                        Some(i) if matches!(command, Command::Next {}) => (i + 1).min(last),
                        Some(i) => i.saturating_sub(1),
                    });
                    dialog.create = false;
                }
            }
            Command::Create {} if dialog.can_create() => {
                dialog.create = true;
                dialog.chosen = None;
            }
            Command::Confirm {} => {
                let choice = if dialog.create {
                    links::Choice::Create(&dialog.draft)
                } else {
                    let candidate = dialog
                        .chosen
                        .and_then(|i| dialog.rows.get(i as usize))
                        .ok_or(ErrorCode::BadInput)?;
                    links::Choice::Existing(&candidate.item, &candidate.cite)
                };
                let info = Arc::make_mut(self.info.as_mut().ok_or(ErrorCode::NotFound)?);
                check_snapshot(&info.source)?;
                links::save(cx.settings, info, cx.engine, dialog.prior.as_ref(), choice)?;
                self.dialog = None;
                return self.linked(doc, cx.engine);
            }
            _ => return Err(ErrorCode::BadInput.into()),
        }
        self.link_reply(doc)
    }
}

#[cfg(test)]
mod tests;

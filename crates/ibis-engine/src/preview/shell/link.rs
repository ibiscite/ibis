use super::*;
use contract::{PreviewLinkCommand as Command, PreviewLinkDialog, PreviewLinkRequest, PreviewLinkRow};
use ibis_core::{
    contract::{Csl, SnapshotObject},
    identifier::{Identifier, of_record},
};
use ibis_sources::pdf::PdfDetails;

const LIMIT: usize = 50;

struct Candidate {
    item: ItemRef,
    cite: Fingerprint,
    row: PreviewLinkRow,
}

pub(super) struct Dialog {
    local: Option<Box<Engine>>,
    source_unavailable: bool,
    draft: Csl,
    identifier: Option<Identifier>,
    title: String,
    rows: Vec<Candidate>,
    query: String,
    chosen: Option<u32>,
    create: bool,
}

impl Dialog {
    fn search(&mut self, engine: &Engine, query: String) -> Result<(), EngineError> {
        if query.len() > 512 {
            return Err(ErrorCode::BadInput.into());
        }
        let mut rows = Vec::new();
        let mut titles = Vec::new();
        for (source, local) in [
            (Some(engine).filter(|_| !self.source_unavailable), false),
            (self.local.as_deref(), true),
        ] {
            let Some(source) = source else {
                continue;
            };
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
                let name = if local {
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
                    libraries: None,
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
    pub(super) fn begin_link(
        &mut self,
        doc: u64,
        cx: &Context<'_>,
        details: Option<&PdfDetails>,
        local: Option<Box<Engine>>,
        source_unavailable: bool,
    ) -> Result<Reply, EngineError> {
        let info = self.authorize(cx.engine)?;
        if info.source.reference.is_some() {
            return Err(links::changed());
        }
        let fields = crate::online::pdf_draft(details, &info.source.path);
        let title = fields["title"].as_str().unwrap_or_default().trim().to_owned();
        let mut dialog = Dialog {
            local,
            source_unavailable,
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
                notice: dialog.source_unavailable.then(|| word("preview-link-unavailable", &[])),
                empty: dialog.rows.is_empty().then(|| word("preview-link-empty", &[])),
                create_label: word("preview-link-create", &[("title", &dialog.title)]),
                create_enabled: !dialog.title.is_empty(),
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
            Command::Search { query } => dialog.search(cx.engine, query)?,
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
            Command::Create {} if !dialog.title.is_empty() => {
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
                let reference = links::save(cx.settings, info, cx.engine, choice)?;
                self.dialog = None;
                return Ok(Reply::Linked {
                    doc,
                    reference,
                    title: info.source.title.clone().unwrap_or_else(|| word("preview-window", &[])),
                    authors: info.source.authors.clone(),
                    year: info.source.year.clone(),
                    zotero: can_reveal(cx.engine, &info.source),
                    cite_enabled: true,
                });
            }
            _ => return Err(ErrorCode::BadInput.into()),
        }
        self.link_reply(doc)
    }
}

#[cfg(test)]
mod tests;

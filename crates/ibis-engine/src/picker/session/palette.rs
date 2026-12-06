use super::*;

use crate::request::{ItemSelector, ZoteroLinkRequest, ZoteroLinkTarget};
use ibis_core::citable::CitableFields;
use ibis_core::search::normalize;
use std::num::NonZeroU32;

impl PickerSession {
    pub(super) fn run_palette(&mut self, engine: &Engine, item: Option<&ItemRef>) -> Result<PickerState, EngineError> {
        use PickerActionId as Action;
        use PickerIntent as Intent;

        let Some(command) = item
            .or(self.palette_highlight.as_ref())
            .and_then(|id| self.palette_commands.get(id))
            .cloned()
        else {
            return Ok(self.state(engine));
        };
        self.query = std::mem::take(&mut self.palette_source_query);
        self.search(engine)?;

        let (intent, feedback) = match command.action {
            Action::Toggle => {
                let item = self.highlight.clone().ok_or(ErrorCode::BadInput)?;
                let feedback = if self.added.iter().any(|(row, _)| row.id == item) {
                    "palette-removed"
                } else {
                    "palette-added"
                };
                (Intent::Toggle { item }, feedback)
            }
            Action::KeepOrder => (
                Intent::KeepOrder { on: !self.keep_order },
                if self.keep_order {
                    "palette-style-order"
                } else {
                    "palette-your-order"
                },
            ),
            Action::Undo => (Intent::Undo, "palette-undone"),
            Action::Redo => (Intent::Redo, "palette-redone"),
            Action::StartOver => (Intent::StartOver, "palette-started-over"),
            Action::ClearSearch => (Intent::ClearSearch, "palette-cleared"),
            Action::DismissNotice if self.online.notice().is_some() => {
                (Intent::DismissOnlineResult, "palette-dismissed")
            }
            action if Action::ONLINE.contains(&action) && action != Action::CopyOnlineResult => {
                return self.act(engine, Intent::Online { command: action });
            }
            action => {
                self.palette_feedback = match action {
                    Action::Peek | Action::Page => self
                        .highlight
                        .as_ref()
                        .and_then(|item| self.rows().find(|row| &row.id == item).map(|row| row.title.clone())),
                    _ => {
                        let label = word(self.language, crate::keys::label_id(action), &[]);
                        Some(word(
                            self.language,
                            "palette-running",
                            &[("action", label.trim_end_matches('…'))],
                        ))
                    }
                };
                let mut state = self.state(engine);
                state.palette_effect = Some(command);
                return Ok(state);
            }
        };
        let mut state = self.act(engine, intent)?;
        self.palette_feedback = Some(word(self.language, feedback, &[]));
        state.reads_as.clone_from(&self.palette_feedback);
        Ok(state)
    }
}

#[derive(Default)]
pub(super) struct Links {
    pub open: Option<String>,
    pub page: Option<String>,
    pub zotero: Option<String>,
}

impl Links {
    pub fn for_reference(engine: &Engine, item: Option<&ItemRef>, page: Option<NonZeroU32>) -> Self {
        let Some(item) = item else { return Self::default() };
        let selector = ItemSelector::Id(item.clone());
        let link = |target| {
            engine
                .zotero_link(
                    &ZoteroLinkRequest {
                        item: selector.clone(),
                        target,
                    },
                    &Cancellation::default(),
                )
                .ok()
                .map(|link| link.value.uri)
        };
        let zotero = link(ZoteroLinkTarget::Reveal {});
        let pdf = |page| link(ZoteroLinkTarget::Pdf { attachment: None, page });
        let web = || {
            let snapshot = engine.snapshot().ok()?;
            let LibraryObject::Record(record) = &snapshot.get(item)?.object else {
                return None;
            };
            let fields = CitableFields::new(record.csl.to_map());
            fields
                .plain()
                .get("URL")
                .and_then(serde_json::Value::as_str)
                .filter(|url| {
                    (url.starts_with("https://") || url.starts_with("http://"))
                        && ibis_core::summary::website_host(url).is_some()
                })
                .map(str::to_owned)
                .or_else(|| fields.doi().map(|doi| doi.as_str().to_owned()))
        };
        let open = zotero
            .as_ref()
            .and_then(|_| pdf(None))
            .or_else(web)
            .or_else(|| zotero.clone());
        Self {
            open,
            page: page.and_then(|page| pdf(Some(page))),
            zotero,
        }
    }

    pub fn for_action(&self, action: PickerActionId) -> Option<String> {
        match action {
            PickerActionId::OpenReference => self.open.clone(),
            PickerActionId::OpenAtPage => self.page.clone(),
            PickerActionId::RevealInZotero => self.zotero.clone(),
            _ => None,
        }
    }
}

pub(super) fn page_input(input: &str) -> (&str, Option<NonZeroU32>) {
    if let Some((text, page)) = input.rsplit_once(char::is_whitespace)
        && let Ok(page) = page.parse()
    {
        return (text.trim_end(), Some(page));
    }
    (input, None)
}

pub(super) fn actions<'a>(screen: &'a PickerScreen, input: &str, language: Language) -> Vec<&'a PickerAction> {
    let terms = normalize(input);
    let page_terms = normalize(page_input(input).0);
    let mut actions: Vec<_> = screen
        .actions
        .iter()
        .filter(|action| {
            use PickerActionId::*;
            if action.id == Actions {
                return false;
            }
            let keywords = match action.id {
                Peek => word(language, "palette-words-peek", &[]),
                Settings => word(language, "palette-words-settings", &[]),
                Deliver => "cite".to_owned(),
                LookupOnline => crate::method::Method::Lookup.as_str().to_owned(),
                _ => String::new(),
            };
            let label = normalize(&format!("{} {keywords}", action.label));
            let terms = if action.id == OpenAtPage { &page_terms } else { &terms };
            terms.split_whitespace().all(|term| label.contains(term))
        })
        .collect();
    actions.sort_by_key(|action| !action.enabled);
    actions
}

pub(super) fn row(action: &PickerAction) -> PickerRow {
    let key = format!("{:?}", action.id);
    let details = action
        .refusal
        .as_ref()
        .map(|reason| reason.text.clone())
        .or_else(|| action.keys.first().cloned());
    PickerRow {
        id: ItemRef {
            library: LibraryId::digest(b"picker actions"),
            key,
        },
        cite: Fingerprint::of_bytes(b"picker actions"),
        title: action.label.clone(),
        authors: Vec::new(),
        first_author: None,
        author_count: 0,
        year: None,
        date_text: None,
        journal: None,
        item_type: None,
        kind: PickerRowKind::Other,
        kind_label: String::new(),
        citation_key: None,
        full_byline: details.clone().unwrap_or_default(),
        bylines: details.into_iter().collect(),
        match_reasons: Vec::new(),
    }
}

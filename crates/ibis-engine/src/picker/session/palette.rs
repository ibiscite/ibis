use super::*;

use crate::request::{ItemSelector, ZoteroLinkRequest, ZoteroLinkTarget};
use ibis_core::citable::CitableFields;
use ibis_core::search::normalize;
use std::num::NonZeroU32;

impl PickerSession {
    pub(super) fn run_palette(&mut self, engine: &Engine, item: Option<&ItemRef>) -> Result<PickerState, EngineError> {
        use PickerActionId as Action;
        use PickerIntent as Intent;

        let Some((action, command)) = item
            .or(self.palette_highlight.as_ref())
            .and_then(|id| self.palette_commands.get(id))
            .cloned()
        else {
            return Ok(self.state(engine));
        };
        self.close_palette(engine)?;

        let (intent, feedback) = match action {
            Action::Toggle => {
                let item = self.highlight.clone().ok_or(ErrorCode::BadInput)?;
                let feedback = if self.added_index(&item, None).is_some() {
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
            Action::SortRelevance | Action::SortYear | Action::SortDateAdded => {
                let sort = match action {
                    Action::SortYear => PickerSort::Year,
                    Action::SortDateAdded => PickerSort::DateAdded,
                    _ => PickerSort::Relevance,
                };
                return self.act(engine, Intent::Sort { sort });
            }
            Action::DismissNotice if self.online.notice(self.language, &[]).is_some() => {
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
                        let label = crate::catalogue::say(self.language, crate::keys::label_id(action), &[]);
                        Some(crate::catalogue::say(
                            self.language,
                            "palette-running",
                            &[("action", label.trim_end_matches('…'))],
                        ))
                    }
                };
                let mut state = self.state(engine);
                state.effect = Some(command);
                return Ok(state);
            }
        };
        let mut state = self.act(engine, intent)?;
        self.palette_feedback = Some(crate::catalogue::say(self.language, feedback, &[]));
        state.reads_as.clone_from(&self.palette_feedback);
        Ok(state)
    }
}

#[derive(Default)]
pub(crate) struct Links {
    pub open: Option<String>,
    pub page: Option<(String, Option<NonZeroU32>)>,
    pub zotero: Option<String>,
}

impl Links {
    pub fn for_reference(
        engine: &Engine,
        item: Option<&ItemRef>,
        page: Option<NonZeroU32>,
        cancel: &Cancellation,
    ) -> Self {
        let Some(item) = item else { return Self::default() };
        let selector = ItemSelector::Id(item.clone());
        let link = |target| {
            engine
                .zotero_link(
                    &ZoteroLinkRequest {
                        item: selector.clone(),
                        target,
                    },
                    cancel,
                )
                .ok()
                .map(|link| link.value.uri)
        };
        let zotero = link(ZoteroLinkTarget::Reveal {});
        let pdf = |page| pdf_link(engine, item, zotero.is_some(), page, cancel).ok();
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
        let open = pdf(None).map(|(uri, _)| uri).or_else(web).or_else(|| zotero.clone());
        Self {
            open,
            page: page.and_then(|page| pdf(Some(page))),
            zotero,
        }
    }

    /// The link an action opens, and for a local PDF the page to open it at.
    pub fn for_action(&self, action: PickerActionId) -> (Option<String>, Option<NonZeroU32>) {
        match action {
            PickerActionId::OpenReference => (self.open.clone(), None),
            PickerActionId::OpenAtPage => self.page.clone().map_or((None, None), |(uri, page)| (Some(uri), page)),
            PickerActionId::RevealInZotero => (self.zotero.clone(), None),
            _ => (None, None),
        }
    }
}

/// Where a reference's PDF opens: a Zotero link carries its page itself; a
/// local file's page goes beside it, for the shell to open the way the
/// system's PDF app takes one (a `#page=` fragment reaches no desktop app).
pub(super) fn pdf_link(
    engine: &Engine,
    item: &ItemRef,
    zotero: bool,
    page: Option<NonZeroU32>,
    cancel: &Cancellation,
) -> Result<(String, Option<NonZeroU32>), EngineError> {
    if zotero {
        let uri = engine
            .zotero_link_choosing(
                &ZoteroLinkRequest {
                    item: ItemSelector::Id(item.clone()),
                    target: ZoteroLinkTarget::Pdf { attachment: None, page },
                },
                true,
                cancel,
            )?
            .value
            .uri;
        return Ok((uri, None));
    }
    let uri = engine.reference_pdf(item, cancel)?.ok_or(ErrorCode::NotFound)?;
    Ok((uri, page))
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
    // When Return copies too, Copy would stand twice under one name: keep Return's.
    let deliver = screen
        .actions
        .iter()
        .find(|action| action.id == PickerActionId::Deliver);
    let mut actions: Vec<_> = screen
        .actions
        .iter()
        .filter_map(|action| {
            use PickerActionId::*;
            if action.id == Actions
                || (action.id == LookupOnline && crate::keys::available(AddReference, crate::SYSTEM))
            {
                return None;
            }
            if action.id == Copy && deliver.is_some_and(|deliver| deliver.label == action.label) {
                return None;
            }
            if input.is_empty() && !action.enabled {
                return None;
            }
            let keywords = match action.id {
                Peek => crate::catalogue::say(language, "palette-words-peek", &[]),
                Settings => crate::catalogue::say(language, "palette-words-settings", &[]),
                Deliver => "cite".to_owned(),
                AddReference | LookupOnline => crate::method::Method::Lookup.as_str().to_owned(),
                SortRelevance | SortYear | SortDateAdded => crate::catalogue::say(language, "picker-sort", &[]),
                _ => String::new(),
            };
            let label = normalize(&action.label);
            let keywords = normalize(&keywords);
            let terms = if action.id == OpenAtPage { &page_terms } else { &terms };
            let matches = terms
                .split_whitespace()
                .all(|term| label.contains(term) || keywords.contains(term));
            let exact_keyword = keywords.split_whitespace().any(|keyword| keyword == terms);
            matches.then_some(((!action.enabled, label != *terms, !exact_keyword), action))
        })
        .collect();
    actions.sort_by_key(|(rank, _)| *rank);
    let mut actions: Vec<_> = actions.into_iter().map(|(_, action)| action).collect();
    if input.trim().is_empty() {
        // Browsing, every command stands under its job's heading, the groups in the
        // order they first appear. Cite and copy lead the citation's group.
        let groups: Vec<_> = actions.iter().map(|action| heading(action, language)).collect();
        let rank = |group: &str| groups.iter().position(|first| first == group);
        actions.sort_by_cached_key(|action| {
            (
                rank(&heading(action, language)),
                !matches!(action.id, PickerActionId::Deliver | PickerActionId::Copy),
            )
        });
    }
    actions
}

/// The palette's sections: one per command group while browsing, so each job
/// has its heading; one ranked list while the person types.
/// The heading a command stands under while browsing. Commands the shells keep
/// ungrouped (they route their keys apart) still get one: cite and copy finish
/// this citation; the rest act on the highlighted reference.
fn heading(action: &PickerAction, language: Language) -> String {
    use PickerActionId::*;
    match (&action.group, action.id) {
        (_, Deliver | Copy) => crate::catalogue::say(language, "palette-citation", &[]),
        (Some(group), _) => group.clone(),
        (None, _) => crate::catalogue::say(language, "palette-reference", &[]),
    }
}

pub(super) fn sections(
    actions: &[&PickerAction],
    rows: Vec<PickerRow>,
    input: &str,
    language: Language,
) -> Vec<PickerSection> {
    if !input.trim().is_empty() {
        return vec![PickerSection {
            heading: false,
            kind: PickerSectionKind::Best,
            title: None,
            rows,
        }];
    }
    let mut sections: Vec<PickerSection> = Vec::new();
    for (action, row) in actions.iter().zip(rows) {
        let title = Some(heading(action, language));
        match sections.last_mut() {
            Some(section) if section.title == title => section.rows.push(row),
            _ => sections.push(PickerSection {
                heading: false,
                kind: PickerSectionKind::Best,
                title,
                rows: vec![row],
            }),
        }
    }
    sections
}

pub(super) fn row(action: &PickerAction) -> PickerRow {
    let key = format!("{:?}", action.id);
    let details = action.refusal.as_ref().map(|reason| reason.text.clone()).or_else(|| {
        action
            .keys
            .first()
            .map(|key| crate::keys::Binding::from(key).to_string())
    });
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
        command: Some(action.id),
        flag: None,
    }
}

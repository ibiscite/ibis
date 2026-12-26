use super::*;
use crate::picker::commands::{Keywords, Link, Run, command};

use crate::request::{ItemSelector, ZoteroLinkRequest, ZoteroLinkTarget};
use ibis_core::search::normalize;
use std::num::NonZeroU32;

impl PickerSession {
    pub(super) fn run_palette(
        &mut self,
        engine: &Engine,
        item: Option<&ItemRef>,
        press: super::enter::Press,
    ) -> Result<PickerState, EngineError> {
        use crate::picker::commands::Run;
        use PickerActionId as Action;
        use PickerIntent as Intent;

        let Some((action, effect, intent)) = item
            .or(self.palette_highlight.as_ref())
            .and_then(|id| self.palette_commands.get(id))
            .cloned()
        else {
            return Ok(self.state(engine));
        };
        let selected = self.reference_target().map(|row| row.id.clone());
        self.close_palette(engine)?;
        if self.reference_target().map(|row| &row.id) != selected.as_ref() {
            return Ok(self.state(engine));
        }
        if let Run::Deliver(variant) = crate::picker::commands::command(action).run {
            // The reference was on screen before Commands covered it, and is still the one.
            let press = press.with_command(variant, self.highlight.clone());
            return self.enter(engine, press, None, None, false);
        }

        let dismiss = action == Action::DismissNotice && self.online.notice(self.language, &[]).is_some();
        let Some(intent) = intent.or_else(|| dismiss.then_some(Intent::DismissOnlineResult)) else {
            self.palette_feedback = match action {
                Action::Peek | Action::Page => self.reference_target().map(|row| row.title.clone()),
                _ => Some(self.running(action)),
            };
            let mut state = self.state(engine);
            state.effect = Some(effect);
            return Ok(state);
        };
        let feedback = match &intent {
            Intent::Toggle { item, .. } if self.added_index(item, None).is_some() => "palette-removed",
            Intent::Toggle { .. } => "palette-added",
            Intent::ToggleKeepOrder {} if self.keep_order => "palette-style-order",
            Intent::ToggleKeepOrder {} => "palette-your-order",
            Intent::Undo => "palette-undone",
            Intent::Redo => "palette-redone",
            Intent::ClearSearch => "palette-cleared",
            Intent::DismissOnlineResult => "palette-dismissed",
            Intent::OpenReference { .. } => {
                let mut state = self.act(engine, intent)?;
                if state.effect.is_some() {
                    state.reads_as = Some(self.running(action));
                    self.palette_feedback.clone_from(&state.reads_as);
                }
                return Ok(state);
            }
            // Start Over has its own message, with Undo in it.
            _ => return self.act(engine, intent),
        };
        let mut state = self.act(engine, intent)?;
        self.palette_feedback = Some(crate::catalogue::say(self.language, feedback, &[]));
        state.reads_as.clone_from(&self.palette_feedback);
        Ok(state)
    }

    /// Says that `action` is on its way outside the picker.
    fn running(&self, action: PickerActionId) -> String {
        let label = crate::catalogue::say(self.language, crate::keys::label_id(action), &[]);
        let action = label.trim_end_matches('…');
        crate::catalogue::say(self.language, "palette-running", &[("action", action)])
    }
}

#[derive(Default)]
pub(crate) struct Links {
    pub open: Option<String>,
    pub page: Option<(String, Option<NonZeroU32>)>,
    pub zotero: Option<String>,
}

impl Links {
    /// The reference itself in Zotero.
    pub(crate) fn reveal(engine: &Engine, item: &ItemRef, cancel: &Cancellation) -> Option<String> {
        engine
            .zotero_link(
                &ZoteroLinkRequest {
                    item: ItemSelector::Id(item.clone()),
                    target: ZoteroLinkTarget::Reveal {},
                },
                cancel,
            )
            .ok()
            .map(|link| link.value.uri)
    }

    // Browsing must not try to open every attachment on a page.
    pub(crate) fn can_open(record: &ibis_core::contract::Record, zotero: Option<&Engine>) -> bool {
        super::row_menu::link(record).is_some()
            || zotero.is_some_and(|engine| Self::reveal(engine, &record.id, &Cancellation::default()).is_some())
    }

    pub fn for_reference(
        engine: &Engine,
        item: Option<&ItemRef>,
        page: Option<NonZeroU32>,
        cancel: &Cancellation,
    ) -> Self {
        let Some(item) = item else { return Self::default() };
        let zotero = Self::reveal(engine, item, cancel);
        let pdf = |page| pdf_link(engine, item, zotero.is_some(), page, cancel).ok();
        let open = pdf(None)
            .map(|(uri, _)| uri)
            .or_else(|| Self::web(engine, item))
            .or_else(|| zotero.clone());
        Self {
            open,
            page: page.and_then(|page| pdf(Some(page))),
            zotero,
        }
    }

    /// Share only a public DOI or the work’s own web address.
    pub(crate) fn share(record: &ibis_core::contract::Record) -> Option<String> {
        let ids = ibis_core::identifier::of_record(record);
        ["doi", "url"].into_iter().find_map(|kind| {
            ids.iter()
                .find(|id| id.kind == kind)?
                .public_link()
                .filter(|url| crate::actions::home::web_link(url))
        })
    }

    /// The page on the web a reference names.
    pub fn web(engine: &Engine, item: &ItemRef) -> Option<String> {
        let snapshot = engine.snapshot().ok()?;
        let LibraryObject::Record(record) = &snapshot.get(item)?.object else {
            return None;
        };
        super::row_menu::link(record)
    }

    /// The link an action opens, and for a local PDF the page to open it at.
    pub fn for_action(&self, action: PickerActionId) -> (Option<String>, Option<NonZeroU32>) {
        match command(action).run {
            Run::Link(Link::Page) => self.page.clone().map_or((None, None), |(uri, page)| (Some(uri), page)),
            Run::Link(Link::Zotero) => (self.zotero.clone(), None),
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
            let cmd = command(action.id);
            if !cmd.palette {
                return None;
            }
            if action.id == Copy && deliver.is_some_and(|deliver| deliver.label == action.label) {
                return None;
            }
            if input.is_empty() && !action.enabled {
                return None;
            }
            let keywords = match cmd.keywords {
                Keywords::Literal(text) => text.to_owned(),
                Keywords::Lookup => crate::method::Method::Lookup.as_str().to_owned(),
                Keywords::Words(key) => crate::catalogue::say(language, key, &[]),
            };
            let label = normalize(&action.label);
            let keywords = normalize(&keywords);
            let terms = if matches!(cmd.run, Run::Link(Link::Page)) {
                &page_terms
            } else {
                &terms
            };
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
        actions.sort_by_cached_key(|action| (rank(&heading(action, language)), !command(action.id).primary));
    }
    actions
}

/// The palette's sections: one per command group while browsing, so each job
/// has its heading; one ranked list while the person types.
/// The heading a command stands under while browsing. Commands the shells keep
/// ungrouped (they route their keys apart) still get one: cite and copy finish
/// this citation; the rest act on the highlighted reference.
fn heading(action: &PickerAction, language: Language) -> String {
    action.group.clone().unwrap_or_else(|| {
        crate::catalogue::say(
            language,
            if command(action.id).primary {
                "palette-citation"
            } else {
                "palette-reference"
            },
            &[],
        )
    })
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

pub(in crate::picker) fn command_id(action: PickerActionId) -> ItemRef {
    ItemRef {
        library: LibraryId::digest(b"picker actions"),
        key: format!("{action:?}"),
    }
}

pub(super) fn row(action: &PickerAction) -> PickerRow {
    let details = action.refusal.as_ref().map(|reason| reason.text.clone()).or_else(|| {
        action
            .keys
            .first()
            .map(|key| crate::keys::Binding::from(key).to_string())
    });
    PickerRow {
        line_parts: Vec::new(),
        id: command_id(action.id),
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

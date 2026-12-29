use super::*;
use crate::picker::commands::{Command, Keywords, Link, Run, Target, command};

use crate::request::{ItemSelector, ZoteroLinkRequest, ZoteroLinkTarget};
use ibis_core::search::normalize;
use ibis_core::search::query::filter_tokens;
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
        if matches!(command(action).run, Run::Placeholder) {
            return self.leave_placeholder(engine, press);
        }
        if self.palette_open {
            let selected = self.reference_target().map(|row| row.id.clone());
            self.close_palette(engine)?;
            if self.reference_target().map(|row| &row.id) != selected.as_ref() {
                return Ok(self.state(engine));
            }
            // Commands covered the disclosure at the press.
            if action == Action::AddReference && crate::online::shows_first(&self.query) {
                self.lookup_text(engine, self.query.clone(), true, None)?;
                return Ok(self.state(engine));
            }
        } else {
            // The words named the command, so they are done.
            self.query.clear();
            self.last_search.clear();
            self.search(engine)?;
        }
        if let Run::Deliver(variant) = crate::picker::commands::command(action).run {
            // The reference was on screen before Commands covered it, and is still the one.
            let press = press.with_command(variant, self.highlight.clone());
            return self.enter(engine, press, None, None, false);
        }

        let dismiss = action == Action::DismissNotice && self.online.notices_something();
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
            Intent::ToggleKeepOrder {} if self.draft.keep_order => "palette-style-order",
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

    pub(super) fn leave_palette(&mut self) {
        self.palette_open = false;
        self.palette_rows.clear();
        self.palette_commands.clear();
        self.palette_highlight = None;
    }

    /// The rows for `actions`, and what each enabled one does.
    pub(super) fn list_commands(
        &mut self,
        actions: &[&PickerAction],
        links: &Links,
        target: Option<&ItemRef>,
    ) -> Vec<PickerRow> {
        let rows: Vec<_> = actions.iter().map(|action| row(action)).collect();
        self.palette_rows = rows.iter().map(|row| row.id.clone()).collect();
        self.palette_commands = rows
            .iter()
            .zip(actions)
            .filter(|(_, action)| action.enabled)
            .map(|(row, action)| {
                // A command that names a link opens it; any other runs as its key would.
                let effect = match links.for_action(action.id) {
                    (Some(uri), page) => PickerEffect::Open { uri, page },
                    (None, _) => PickerEffect::Run { action: action.id },
                };
                let cmd = command(action.id);
                let intent = match cmd.run {
                    Run::Connection(_) => None,
                    _ if cmd.via_palette => cmd.intent(target, None),
                    _ => action.intent.as_deref().cloned(),
                };
                (row.id.clone(), (action.id, effect, intent))
            })
            .collect();
        rows
    }

    /// The commands whose name was typed, for below the papers. One is marked only
    /// when the person moved to it or no paper fits.
    pub(super) fn commands_below(
        &mut self,
        screen: &mut PickerScreen,
        language: Language,
        lookup: Option<String>,
    ) -> Option<PickerSection> {
        let found = self.found.as_ref();
        let listens = self.choices.commands_in_search
            && (self.opening.ready() || self.practice_words.is_some())
            && !self.word_pane()
            && !self.online.has_lookup()
            // Asked to add this text, the person sees what a lookup sends, not a command.
            && !self.online.waits()
            && found.is_none_or(|found| found.hidden.is_none())
            && filter_tokens(&self.query).next().is_none();
        let mut actions = if listens {
            named(screen, &self.query, !self.draft.added.is_empty(), language)
        } else {
            Vec::new()
        };
        if self.practice {
            // Welcome can change the sample draft or open help, never deliver or share.
            use PickerActionId::*;
            actions.retain(|action| {
                matches!(
                    action.id,
                    Undo | Redo | StartOver | LargerPicker | KeyboardHelp | Settings | ChooseLibrary
                )
            });
        }
        let lookup = lookup.filter(|_| actions.is_empty() && !self.practice);
        if lookup.is_some() {
            let action = |id| screen.actions.iter().find(|action| action.id == id && action.enabled);
            actions.push(action(PickerActionId::LookupOnline)?);
            if self.rows().next().is_none() {
                actions.extend(action(PickerActionId::AddReference));
            }
            actions.extend(action(PickerActionId::LeavePlaceholder));
        }
        let mut rows = self.list_commands(&actions, &Links::default(), None);
        if lookup.is_some()
            && let Some(row) = rows.first_mut()
        {
            row.title = catalogue::say(language, "picker-look-for", &[("query", self.query.trim())]);
        }
        self.palette_highlight = self
            .palette_highlight
            .take()
            .filter(|id| self.palette_rows.contains(id))
            .or_else(|| {
                let first = self.palette_rows.first()?;
                (self.rows().next().is_none() || lookup.is_some() && self.highlight.is_none()).then(|| first.clone())
            });
        let heading = lookup.is_none();
        if self.palette_highlight.as_ref() == self.palette_rows.first() {
            screen.lookup_line = lookup;
        }
        (!rows.is_empty()).then(|| PickerSection {
            word: None,
            more: None,
            heading,
            kind: PickerSectionKind::Best,
            title: heading.then(|| crate::catalogue::say(language, "palette-actions-title", &[])),
            rows,
        })
    }

    pub(in crate::picker) fn practice_command(&self, item: &ItemRef) -> bool {
        self.practice && self.palette_commands.contains_key(item)
    }

    /// The papers' sections as the list shows them.
    pub(super) fn headed(&self, mut sections: Vec<PickerSection>) -> Vec<PickerSection> {
        // The citation card holds what is chosen; the list keeps only what isn't.
        for section in &mut sections {
            section.rows.retain(|row| self.visible_result(&row.id));
        }
        sections.retain(|section| !section.rows.is_empty());
        if self.offers_cited() {
            return vec![self.cited_section()];
        }
        // Every list of references stands under a heading, so the first row keeps its place from the
        // recent references to the matches.
        for section in &mut sections {
            section.heading = true;
        }
        sections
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
            || crate::online::legal::record_case_link(&record.csl).is_some()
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
            .or_else(|| zotero.clone())
            // An opinion search is a last resort, never a link to copy or share.
            .or_else(|| {
                let snapshot = engine.snapshot().ok()?;
                crate::online::legal::record_case_link(&snapshot.get(item)?.object.as_record()?.csl)
            });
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

fn keywords(cmd: &Command, language: Language) -> String {
    normalize(&match cmd.keywords {
        Keywords::Literal(text) => text.to_owned(),
        Keywords::Lookup => crate::method::Method::Lookup.as_str().to_owned(),
        Keywords::Words(key) => crate::catalogue::say(language, key, &[]),
    })
}

/// The few commands that `typed` names, each word by its beginning. What acts on the
/// marked paper is left out: the words that name the command didn't choose that paper.
/// So is what cites or shares, until `chosen` says that the citation holds something.
pub(in crate::picker) fn named<'a>(
    screen: &'a PickerScreen,
    typed: &str,
    chosen: bool,
    language: Language,
) -> Vec<&'a PickerAction> {
    use PickerActionId::*;
    const MOST: usize = 3;
    let typed = normalize(typed);
    let terms: Vec<_> = typed.split_whitespace().collect();
    if typed.len() < 3 {
        return Vec::new();
    }
    let says = |text: &str| {
        terms.iter().all(|term| {
            text.split_whitespace().any(|word| word.starts_with(term))
                // Not every script puts spaces between words.
                || !term.is_ascii() && text.contains(term)
        })
    };
    let mut named: Vec<_> = screen
        .actions
        .iter()
        .filter(|action| {
            let cmd = command(action.id);
            action.enabled
                && cmd.palette
                && !about_reference(cmd)
                && !matches!(action.id, ClearSearch | FocusFooter | LeavePlaceholder)
                && (chosen
                    || !matches!(cmd.run, Run::Deliver(_)) && !matches!(action.id, CitationDetails | ShareReferences))
        })
        .filter_map(|action| {
            // The words of the command itself: a library's or a style's name on it is no command.
            let cmd = command(action.id);
            let label = normalize(&match action.id {
                OpenSource | WordRestyle => crate::catalogue::say(language, cmd.label, &[]),
                _ => action.label.clone(),
            });
            let rank = if label.starts_with(&typed) {
                0
            } else if says(&label) {
                1
            } else if says(&keywords(cmd, language)) {
                2
            } else {
                return None;
            };
            Some((rank, action))
        })
        .collect();
    named.sort_by_key(|(rank, _)| *rank);
    named.dedup_by(|(_, next), (_, kept)| next.label == kept.label);
    named.into_iter().take(MOST).map(|(_, action)| action).collect()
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
            let label = normalize(&action.label);
            let keywords = keywords(cmd, language);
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
        // Browsing, every command stands under its job's heading: the marked reference
        // first, then the groups in the order they first appear. Cite and copy lead theirs.
        let groups: Vec<_> = actions.iter().map(|action| heading(action, language)).collect();
        let rank = |group: &str| groups.iter().position(|first| first == group);
        actions.sort_by_cached_key(|action| {
            let cmd = command(action.id);
            (!about_reference(cmd), rank(&heading(action, language)), !cmd.primary)
        });
    }
    actions
}

fn about_reference(cmd: &Command) -> bool {
    matches!(cmd.target, Target::Reference | Target::Occurrence)
}

/// The heading a command stands under while browsing. What acts on the marked
/// reference stands together. Commands the shells keep ungrouped (they route
/// their keys apart) still get one: cite and copy finish this citation.
fn heading(action: &PickerAction, language: Language) -> String {
    let group = action.group.clone().filter(|_| !about_reference(command(action.id)));
    group.unwrap_or_else(|| {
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

/// The palette's sections: one per command group while browsing, so each job
/// has its heading; one ranked list while the person types.
pub(super) fn sections(
    actions: &[&PickerAction],
    rows: Vec<PickerRow>,
    input: &str,
    language: Language,
) -> Vec<PickerSection> {
    if !input.trim().is_empty() {
        return vec![PickerSection {
            word: None,
            more: None,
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
                word: None,
                more: None,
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
        marks: Vec::new(),
        line_parts: Vec::new(),
        id: command_id(action.id),
        cite: Fingerprint::of_bytes(b"picker actions"),
        title: action.label.clone(),
        citation: None,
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
        sentence: None,
        about: None,
        command: Some(action.id),
        flag: None,
    }
}

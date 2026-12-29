//! A menu is a different drawing of the same citation. Its filter never edits the search.
use super::wire::Binding;
use super::*;
use crate::picker::commands::command;
use ibis_core::contract::picker::{PickerActionId as Id, PickerFormatMenu};
use ibis_core::contract::picking::*;
use ibis_core::contract::settings::PickerSize;

pub(super) enum Menu {
    Commands(String, Option<String>),
    Formats(Box<PickerFormatMenu>, String, Option<String>),
}

impl Menu {
    pub(super) fn filter(&self) -> &str {
        match self {
            Self::Commands(text, _) | Self::Formats(_, text, _) => text,
        }
    }
}

// Commands found by a paper search must never take Return away from a reference.
fn command_match(id: Id, label: &str, query: &str, language: Language, menu: bool) -> Option<u8> {
    use ibis_core::search::normalize;
    let query = normalize(query);
    let label = normalize(label);
    let words = match id {
        Id::Peek => "palette-words-peek",
        Id::Settings => "palette-words-settings",
        Id::SortRelevance | Id::SortYear | Id::SortDateAdded => "picker-sort",
        _ => "",
    };
    let synonyms = if words.is_empty() {
        String::new()
    } else {
        normalize(&crate::catalogue::say(language, words, &[]))
    };
    let matches = |text: &str, term: &str| {
        if menu || !term.is_ascii() {
            text.contains(term)
        } else {
            text.split_whitespace().any(|part| part.starts_with(term))
        }
    };
    if label == query {
        Some(0)
    } else if label.starts_with(&query) {
        Some(1)
    } else if query.split_whitespace().all(|term| matches(&label, term)) {
        Some(2)
    } else if query
        .split_whitespace()
        .all(|term| matches(&label, term) || matches(&synonyms, term))
    {
        Some(3)
    } else {
        None
    }
}

fn page_input(input: &str) -> (&str, Option<std::num::NonZeroU32>) {
    if let Some((title, number)) = input.trim().rsplit_once(char::is_whitespace)
        && let Ok(page) = number.parse::<std::num::NonZeroU32>()
    {
        return (title.trim_end(), Some(page));
    }
    (input, None)
}

impl Session {
    // A saved format belongs to the draft. A document with a fixed style
    // must use that style for its preview, label and actual field.
    pub(super) fn held_style(&self) -> Option<&str> {
        self.person.draft.style.as_deref().filter(|_| !self.fixed_style)
    }

    pub(in crate::picker) fn current_style(&self) -> Option<&str> {
        self.held_style().or(self.known.front.format.as_deref())
    }

    pub(in crate::picker) fn show_formats(&mut self, menu: PickerFormatMenu, query: String) -> Vec<Out> {
        self.menu = Some(Menu::Formats(Box::new(menu), query, None));
        let mut out = vec![];
        self.ask_panels(&mut out);
        out
    }

    pub(super) fn sample_asked(&self) -> Option<known::CitationAsked> {
        if let Some((row, _)) = &self.paper {
            let mut asked = self.citation_asked(vec![view::Cite {
                token: Token::Typed(Arc::new(view::Work::of(row))),
                row: row.clone(),
                details: Default::default(),
                page_proposed: false,
            }])?;
            asked.form = ibis_core::contract::CitationForm::Normal;
            return Some(asked);
        }
        let Menu::Formats(menu, ..) = self.menu.as_ref()? else {
            return None;
        };
        let mut asked = self.citation_asked(self.citation())?;
        asked.format = menu.preferred_selection.clone()?;
        Some(asked)
    }

    pub(super) fn examples_asked(&self) -> Option<(String, String, usize)> {
        let target = self.panel.as_ref()?;
        let question = self.citation_asked(self.citation())?;
        let at = question.cites.iter().position(|c| c.0.token == *target)?;
        let shown = &self.known.citation_for(&question)?.as_ref().ok()?.shown;
        Some((shown.ticket.clone(), shown.content_hash.clone(), at))
    }

    pub(in crate::picker) fn ask_panels(&mut self, out: &mut Vec<Out>) {
        let ready = !self.known.searching(&self.person, self.language) && !self.blocked();
        self.known.panels(
            ready.then(|| self.sample_asked()).flatten(),
            ready.then(|| self.examples_asked()).flatten(),
            out,
        );
    }

    pub(super) fn run_command(&mut self, id: Id, out: &mut Vec<Out>) {
        use Id::*;
        let task = match id {
            KeyboardHelp => PickerTask::Help {},
            Settings => PickerTask::Settings { page: None },
            ReviewAiAdditions if self.proposals > 0 => PickerTask::Home {
                page: "added-by-ai".into(),
            },
            OpenIbisWindow => PickerTask::Home { page: "library".into() },
            CitedSinceOpening => PickerTask::Home {
                page: "cited-since-opening".into(),
            },
            CheckLibrary => PickerTask::Home {
                page: "check-library".into(),
            },
            AddReference => PickerTask::Home {
                page: "add-reference".into(),
            },
            CheckCopiedCitation => PickerTask::Capture {
                source: PickerCapture::Clipboard,
            },
            VerifyCitations => PickerTask::CheckDocument {},
            ChooseLibrary => PickerTask::ChooseLibrary {},
            ChooseManuscript if self.can_choose_document && self.person.field.is_empty() => PickerTask::ChooseFile {
                title: crate::catalogue::say(self.language, "picker-choose-manuscript", &[]),
                extensions: crate::home::document::EXTENSIONS
                    .iter()
                    .filter(|ext| {
                        ibis_core::contract::TextKind::of(std::path::Path::new(&format!("x.{ext}"))).is_some()
                    })
                    .map(|ext| (*ext).to_owned())
                    .collect(),
            },
            Reload => PickerTask::Reload {},
            ResetPosition => PickerTask::ResetPosition {},
            KeepOpen => {
                self.stays = !self.stays;
                return;
            }
            LargerPicker => {
                self.controls.picker_size = if self.controls.picker_size == PickerSize::Large {
                    PickerSize::Standard
                } else {
                    PickerSize::Large
                };
                return;
            }
            WhyFormat => {
                if self.fixed_style {
                    self.notice = self.why.clone();
                } else {
                    out.push(Out::Formats(String::new()));
                }
                return;
            }
            _ => return,
        };
        out.push(Out::Task(task));
    }

    fn why_format(&self, scope: &ibis_core::contract::picker::PickerFormatScope, current: &str) -> String {
        use ibis_core::destination::{FormatFrom::*, FormatKind};
        let w = |id, args: &[(&str, &str)]| crate::catalogue::say(self.language, id, args);
        let base = scope
            .format
            .as_deref()
            .and_then(crate::outputs::find)
            .map(|o| crate::picker::output_name(&o, self.language))
            .unwrap_or_else(|| w("citations-unlisted", &[]));
        let app = self.known.front.label.as_deref();
        let kind = w(
            if scope.kind == FormatKind::Keys {
                "picker-why-keys"
            } else {
                "picker-why-documents"
            },
            &[],
        );
        let reason = self.why.clone().unwrap_or_else(|| match scope.from {
            Writing => w(
                "picker-why-project",
                &[
                    ("project", scope.project.as_deref().unwrap_or_default()),
                    ("format", &base),
                ],
            ),
            App => w(
                "picker-why-remembered",
                &[
                    ("app", app.or(scope.remembered_for.as_deref()).unwrap_or_default()),
                    ("format", &base),
                ],
            ),
            Yours => w("picker-why-yours", &[("kind", &kind), ("format", &base)]),
            Suggestion => {
                let hint = app.map_or_else(
                    || w("picker-format-suggestion", &[]),
                    |app| w("picker-format-suggested", &[("app", app)]),
                );
                format!(
                    "{} {hint}",
                    w("picker-why-suggestion", &[("kind", &kind), ("format", &base)])
                )
            }
            Editor | GoogleDocs => w("picker-format-held", &[("format", current)]),
        });
        if self.held_style().is_some() {
            w("picker-why-held", &[("format", current), ("reason", &reason)])
        } else {
            reason
        }
    }

    pub(super) fn word_format(&self, id: Id) -> Option<Option<String>> {
        if !cfg!(any(windows, target_os = "macos"))
            || !self.can_use_library
            || self.sent().is_some()
            || self.refused.is_some()
            || self.correction.is_some()
            || !ibis_core::destination::takes_word_fields(self.known.front.app.as_ref()?)
        {
            return None;
        }
        let style = self
            .current_style()
            .and_then(crate::outputs::find)
            .filter(|o| matches!(o.output, ibis_core::contract::OutputSpec::Csl { .. }))
            .map(|o| o.id.clone());
        match id {
            Id::WordBibliography => Some(style),
            Id::WordRefresh => Some(None),
            Id::WordRestyle => style.map(Some),
            _ => None,
        }
    }

    pub(super) fn links(&self, shown: &Shown) -> Option<&known::Links> {
        let rows = self.known.rows_now(&self.person)?;
        if !Arc::ptr_eq(&rows.picks, &shown.picks) {
            return None;
        }
        rows.links.get(&shown.picks.get(shown.marked?)?.row.id)
    }

    pub(super) fn online_target(&self, shown: &Shown, id: Id) -> Option<String> {
        use Id::*;
        let query = shown.words.trim();
        match id {
            RetractionCheck | FindFreeCopy => {
                ibis_core::identifier::public_doi(query).or_else(|| self.links(shown)?.doi.clone())
            }
            DeadLinkCheck | ArchiveLink | SaveArchiveLink => {
                crate::online::public_link(query).or_else(|| self.links(shown)?.url.clone())
            }
            _ => None,
        }
    }

    pub(super) fn commands(&self, screen: &Screen, scene: &mut PickerScene, bindings: &mut Vec<Binding>) {
        use Id::*;
        let say = |id| crate::catalogue::say(self.language, id, &[]);
        let mut groups = Vec::<PickerButtonGroup>::new();
        let mut marked = None;
        let menu = self.menu.as_ref();
        let shown = &screen.shown;
        let ready = scene.main.is_some();
        let pane = self.known.front.pane || self.known.front.editor.is_some();
        let mut ranked = Vec::new();
        let filter = menu.map_or("", Menu::filter).trim();
        let (page_filter, page_number) = page_input(filter);
        let search = self.person.field.text().trim();
        let suggest = menu.is_none()
            && !pane
            && !screen.searching
            && self.lookup.is_none()
            && self.controls.commands_in_search
            && scene.filters.is_empty()
            && !search.contains(';')
            && ibis_core::search::normalize(search).len() >= 3;
        let mut ids = crate::picker::commands::COMMANDS.to_vec();
        ids.extend([CheckLibrary, LeavePlaceholder]);
        ids.sort_by_key(|&id| command(id).rank);
        for id in ids {
            let spec = command(id);
            let id = spec.id;
            let mut existing = None;
            let mut checked = None;
            let press = match id {
                Deliver => {
                    existing = Some("cite");
                    Some(Press::Cite(Way::Main))
                }
                Toggle => {
                    existing = Some("add");
                    Some(Press::QuickAdd)
                }
                Copy if !pane && self.correction.is_none() => {
                    existing = Some("copy");
                    ready.then_some(Press::Cite(Way::Copy))
                }
                RespondToNotice | DismissNotice => {
                    let Some(say) = scene.says.first() else { continue };
                    let target = if id == RespondToNotice {
                        say.buttons.first()
                    } else {
                        say.close.as_ref()
                    };
                    let Some(key) = target else { continue };
                    // A generic notice key is never consent to an assistant's proposal.
                    if key == "assistant-review" {
                        continue;
                    }
                    if let Some(button) = scene.buttons.iter_mut().find(|b| b.id == *key && b.keys.is_empty()) {
                        button.keys = self.controls.keys.get(&id).map_or_else(
                            || crate::keys::default_chords(id, crate::SYSTEM),
                            |keys| keys.iter().map(crate::keys::Binding::chord).collect(),
                        );
                    }
                    continue;
                }
                Undo => {
                    existing = Some("undo");
                    screen.can_undo.then_some(Press::Undo)
                }
                Redo => {
                    existing = Some("redo");
                    screen.can_redo.then_some(Press::Redo)
                }
                Page | CitationDetails => shown.target.clone().map(Press::OpenDetails),
                Format if !self.fixed_style => Some(Press::Formats(String::new())),
                KeepOrder => {
                    existing = Some("order");
                    checked = Some(screen.keep_order);
                    (shown.added.len() > 1).then_some(Press::KeepOrder(!screen.keep_order))
                }
                ReopenLast | ReferenceList if !pane => {
                    let draft = if id == ReopenLast { &self.last } else { &self.list };
                    draft
                        .clone()
                        .filter(|_| {
                            shown.words.is_empty() && shown.added.is_empty()
                                || id == ReopenLast
                                    && shown.offer.is_some()
                                    && self.sent().is_none()
                                    && !self.reading().conflict
                        })
                        .map(Press::Reopen)
                }
                QuickLookPdf if !pane && !screen.searching => shown.marked.map(Press::Read),
                Peek if !pane && !screen.searching => shown
                    .marked
                    .and_then(|at| shown.picks.get(at))
                    .map(|p| Press::Paper(p.row.id.clone(), p.row.cite.clone())),
                OpenReference | OpenAtPage if !pane && !screen.searching => {
                    let focused = self
                        .person
                        .focus
                        .as_ref()
                        .and_then(|t| screen.citation.iter().find(|c| &c.token == t));
                    let Some(row) = focused
                        .map(|c| &c.row)
                        .or_else(|| shown.marked.and_then(|at| shown.picks.get(at)).map(|p| &p.row))
                    else {
                        continue;
                    };
                    let page = if id == OpenAtPage {
                        let Some(page) = page_number.or_else(|| {
                            focused
                                .or_else(|| screen.citation.iter().find(|c| c.row.id == row.id))
                                .and_then(|c| c.details.locator.as_ref())
                                .filter(|l| l.term == ibis_core::contract::LocatorTerm::Page)
                                .and_then(|l| l.value.parse().ok())
                        }) else {
                            continue;
                        };
                        Some(page)
                    } else {
                        None
                    };
                    Some(Press::Open(row.id.clone(), row.cite.clone(), page))
                }
                StartOver => (!shown.added.is_empty() || !shown.words.is_empty()).then_some(Press::StartOver),
                ClearSearch => (!shown.words.is_empty()).then_some(Press::ClearSearch),
                SortRelevance => Some(Press::Sort(PickerSort::Relevance)),
                SortYear => Some(Press::Sort(PickerSort::Year)),
                SortDateAdded => Some(Press::Sort(PickerSort::DateAdded)),
                Actions => Some(Press::Commands),
                RetractionCheck | FindFreeCopy | DeadLinkCheck | ArchiveLink | SaveArchiveLink
                    if !pane && !screen.searching && self.online =>
                {
                    let Some(target) = self.online_target(shown, id) else {
                        continue;
                    };
                    Some(Press::CheckOnline(id, target))
                }
                LeavePlaceholder if !pane && !screen.searching && self.sent().is_none() => {
                    let Some(mark) = self.placeholder() else { continue };
                    Some(Press::Placeholder(mark, Box::new(self.known.front.clone())))
                }
                WordBibliography | WordRefresh | WordRestyle if !pane => {
                    let Some(style) = self.word_format(id) else { continue };
                    Some(Press::Word(id, style, Box::new(self.known.front.clone())))
                }
                Reload => Some(Press::Command(id)),
                CheckCopiedCitation | VerifyCitations | CitedSinceOpening | AddReference | CheckLibrary
                    if !pane && self.can_use_library && self.correction.is_none() =>
                {
                    Some(Press::Command(id))
                }
                ChooseManuscript
                    if !pane
                        && self.can_choose_document
                        && self.person.field.is_empty()
                        && self.sent().is_none()
                        && self.correction.is_none()
                        && self.refused.is_none()
                        && !self.unsaved =>
                {
                    Some(Press::Command(id))
                }
                KeepOpen if !pane => {
                    checked = Some(self.stays);
                    Some(Press::Command(id))
                }
                LargerPicker if !pane => {
                    checked = Some(scene.size == PickerSize::Large);
                    Some(Press::Command(id))
                }
                KeyboardHelp | Settings | OpenIbisWindow | ChooseLibrary | ResetPosition if !pane => {
                    Some(Press::Command(id))
                }
                WhyFormat if (self.scope.is_some() && !self.fixed_style) || self.why.is_some() => {
                    Some(Press::Command(id))
                }
                DeliverBibliography if !pane && self.correction.is_none() => (ready
                    && self.known.citation_now().is_some_and(|c| c.bibliography.is_some()))
                .then_some(Press::Cite(Way::Bibliography)),
                _ => continue,
            };
            if let Some(Press::Sort(sort)) = &press {
                checked = Some(*sort == self.person.sort)
            }
            let key = existing.map(str::to_owned).unwrap_or_else(|| format!("cmd-{id:?}"));
            let mut label = say(if id == QuickLookPdf {
                "preview-open"
            } else if id == ReferenceList {
                "picker-stage-list"
            } else {
                spec.label
            });
            if id == OpenAtPage
                && let Some(page) = page_number
            {
                label.push_str(&format!(" {page}"));
            }
            if let Some(Press::Word(WordRestyle, Some(style), _)) = &press
                && let Some(output) = crate::outputs::find(style)
            {
                label = crate::catalogue::say(
                    self.language,
                    "picker-word-restyle-named",
                    &[("format", &crate::picker::output_name(&output, self.language))],
                );
            }
            if let Some(Press::Placeholder(mark, front)) = &press {
                let pastes = front.plan(self.language, false, false).0.action
                    == ibis_core::contract::picker::DeliveryAction::Paste;
                label = crate::catalogue::say(
                    self.language,
                    if pastes {
                        "picker-placeholder-paste"
                    } else {
                        "picker-placeholder-copy"
                    },
                    &[("mark", mark)],
                );
            }
            if let Some(Press::CheckOnline(_, value)) = &press {
                label.push_str(" · ");
                label.push_str(value);
            }
            let keys = self.controls.keys.get(&id).map_or_else(
                || crate::keys::default_chords(id, crate::SYSTEM),
                |keys| keys.iter().map(crate::keys::Binding::chord).collect(),
            );
            let enabled = press.is_some();
            if let Some(button) = scene.buttons.iter_mut().find(|b| b.id == key) {
                button.keys = keys;
                button.symbol = Some(spec.symbol.into());
                button.checked = checked;
            } else {
                let off = press.is_none().then(|| {
                    say(match id {
                        KeepOrder => "picker-native-order-unavailable",
                        Undo => "picker-native-nothing-to-undo",
                        Redo => "picker-native-nothing-to-redo",
                        StartOver => "picker-native-no-draft",
                        ClearSearch => "picker-native-no-search",
                        ReopenLast | ReferenceList if !shown.added.is_empty() || !shown.words.is_empty() => {
                            "picker-empty-first"
                        }
                        ReferenceList => "picker-no-list",
                        ReopenLast => "picker-no-last",
                        DeliverBibliography if ready => "picker-peek-no-entry",
                        _ => "picker-native-no-citation",
                    })
                });
                scene.buttons.push(PickerButton {
                    id: key.clone(),
                    label: label.clone(),
                    symbol: Some(spec.symbol.into()),
                    short: spec.short.map(say),
                    description: None,
                    keys,
                    checked,
                    off,
                    repeats: spec.repeat,
                });
                if let Some(press) = press {
                    bindings.push(Binding(key.clone(), None, press));
                }
            }
            if id == Format {
                if let Some(button) = scene.buttons.iter_mut().find(|b| b.id == key) {
                    button.description = Some(crate::catalogue::say(
                        self.language,
                        "picker-native-format-value",
                        &[("format", &scene.format)],
                    ));
                }
                scene.format_button = Some(key.clone());
            }
            if id == Actions {
                scene.footer.push(key.clone());
            }
            if suggest
                && enabled
                && matches!(
                    id,
                    Settings
                        | OpenIbisWindow
                        | ChooseLibrary
                        | KeyboardHelp
                        | Format
                        | SortRelevance
                        | SortYear
                        | SortDateAdded
                        | CitedSinceOpening
                        | CheckLibrary
                )
                && let Some(rank) = command_match(id, &label, search, self.language, false)
            {
                ranked.push((false, rank, key));
            } else if matches!(menu, Some(Menu::Commands(..)))
                && id != Actions
                && id != Deliver
                && let Some(rank) = command_match(
                    id,
                    &label,
                    if id == OpenAtPage { page_filter } else { filter },
                    self.language,
                    true,
                )
            {
                if !filter.is_empty() {
                    ranked.push((!enabled, rank, key));
                    continue;
                }
                let group = if matches!(id, Peek | QuickLookPdf | OpenReference | OpenAtPage) {
                    shown.marked.map(|at| shown.picks[at].row.title.clone())
                } else {
                    (!spec.group.is_empty()).then(|| say(spec.group))
                };
                if let Some(current) = groups.last_mut().filter(|g| g.label == group) {
                    current.buttons.push(key);
                } else {
                    groups.push(PickerButtonGroup {
                        label: group,
                        buttons: vec![key],
                    });
                }
            }
        }
        ranked.sort_by_key(|(off, rank, _)| (*off, *rank));
        let mut found = ranked.into_iter().map(|(_, _, key)| key).peekable();
        let Some(menu) = menu else {
            scene.footer.extend(found.take(3));
            return;
        };
        let mut about = None;
        let title = match menu {
            Menu::Commands(_, selection) => {
                if found.peek().is_some() {
                    groups.push(PickerButtonGroup {
                        label: None,
                        buttons: found.collect(),
                    });
                } else if groups.is_empty() {
                    about = Some(say(
                        if !page_filter.is_empty()
                            && command_match(
                                OpenAtPage,
                                &say("palette-open-at-page"),
                                page_filter,
                                self.language,
                                true,
                            )
                            .is_some()
                        {
                            "palette-page-example"
                        } else {
                            "palette-no-actions"
                        },
                    ));
                }
                marked = selection
                    .clone()
                    .filter(|id| groups.iter().any(|group| group.buttons.contains(id)));
                say("palette-actions-title")
            }
            Menu::Formats(formats, _, control) => {
                let mut option = |key: String, label: String, press: Press, checked: Option<bool>| {
                    scene.buttons.push(PickerButton {
                        id: key.clone(),
                        label,
                        short: None,
                        symbol: None,
                        description: None,
                        keys: vec![],
                        checked,
                        off: None,
                        repeats: false,
                    });
                    bindings.push(Binding(key.clone(), None, press));
                    key
                };
                for group in &formats.groups {
                    let buttons = group
                        .formats
                        .iter()
                        .map(|f| {
                            let key = format!("style-{}", f.id);
                            if formats.preferred_selection.as_ref() == Some(&f.id) {
                                marked = Some(key.clone());
                            }
                            option(
                                key,
                                f.name.clone(),
                                Press::Style(Some(f.id.clone())),
                                Some(self.current_style() == Some(f.id.as_str())),
                            )
                        })
                        .collect();
                    groups.push(PickerButtonGroup {
                        label: Some(group.label.clone()),
                        buttons,
                    });
                }
                use ibis_core::contract::picker::PickerChangeFormatRequest::*;
                let language = self.language;
                let w = |id, args: &[(&str, &str)]| crate::catalogue::say(language, id, args);
                let mut controls = vec![];
                if let Some(scope) = &self.scope {
                    let current = self.current_style().unwrap_or_default();
                    let once = |id: &str| (Some(id) != scope.format.as_deref()).then(|| id.to_owned());
                    let choice = formats
                        .preferred_selection
                        .as_ref()
                        .and_then(|id| formats.groups.iter().flat_map(|g| &g.formats).find(|f| &f.id == id));
                    if let Some(f) = choice {
                        let title = say(if f.pinned {
                            "picker-format-unpin"
                        } else {
                            "picker-format-pin"
                        });
                        controls.push(option(
                            "pin".into(),
                            format!("{title} · {}", f.name),
                            Press::ChangeFormat(Box::new(Pin {
                                format: f.id.clone(),
                                pinned: !f.pinned,
                            })),
                            None,
                        ));
                        if scope.project.is_none()
                            && let Some(output) = crate::outputs::find(&f.id)
                            && crate::picker::format_scope::can_remember(&output)
                        {
                            let expected = scope.clone();
                            let format = f.id.clone();
                            let save = if f.can_remember {
                                formats
                                    .remember_label
                                    .clone()
                                    .map(|s| (s, Remember { expected, format }))
                            } else if scope.remembers_for.is_none()
                                && crate::format::kind_of(&output.output) == scope.kind
                            {
                                Some((say("picker-why-make-default"), MakeUsual { expected, format }))
                            } else {
                                None
                            };
                            if let Some((title, change)) = save {
                                controls.push(option(
                                    "remember".into(),
                                    format!("{title} · {}", f.name),
                                    Press::ChangeFormat(Box::new(change)),
                                    None,
                                ));
                            }
                        }
                    }
                    if scope.remembered_for.is_some() && scope.project.is_none() {
                        let app = self
                            .known
                            .front
                            .label
                            .clone()
                            .unwrap_or_else(|| say("picker-why-this-app"));
                        controls.push(option(
                            "forget".into(),
                            w("picker-native-forget-format", &[("app", &app)]),
                            Press::ChangeFormat(Box::new(Forget {
                                expected: scope.clone(),
                            })),
                            None,
                        ));
                    }
                    let mut comparisons = vec![];
                    for id in [&scope.format, &scope.usual_format].into_iter().flatten() {
                        if id == current || comparisons.contains(id) {
                            continue;
                        }
                        if let Some(output) = crate::outputs::find(id) {
                            let name = crate::picker::output_name(&output, language);
                            controls.push(option(
                                format!("again-{id}"),
                                w("picker-native-use-usual", &[("format", &name)]),
                                Press::Style(once(id)),
                                None,
                            ));
                            comparisons.push(id.clone());
                        }
                    }
                    if comparisons.is_empty()
                        && let Some(other) = crate::outputs::outputs().iter().find(|o| {
                            o.id != current
                                && crate::picker::format_scope::can_remember(o)
                                && crate::format::kind_of(&o.output) == scope.kind
                        })
                    {
                        controls.push(option(
                            "alternative".into(),
                            format!(
                                "{} · {}",
                                say("picker-why-alternative"),
                                crate::picker::output_name(other, language)
                            ),
                            Press::Style(once(&other.id)),
                            None,
                        ));
                    }
                    let mut lines = vec![format!(
                        "{} · {}",
                        say("picker-why-in-use"),
                        self.why_format(scope, &scene.format)
                    )];
                    if let Some(q) = self.sample_asked() {
                        if !self.known.sampling(&q) && self.known.sample(&q).is_none() {
                            lines.push(say("picker-native-format-preview-unavailable"));
                        } else {
                            lines.push(say("picker-native-format-preview"));
                        }
                    }
                    about = Some(lines.join("\n"));
                }
                controls.push(option(
                    "references".into(),
                    say("picker-format-back-to-references"),
                    Press::Escape,
                    None,
                ));
                groups.push(PickerButtonGroup {
                    label: Some(say("picker-format-options")),
                    buttons: controls,
                });
                if let Some(control) = control
                    .as_ref()
                    .filter(|id| groups.iter().any(|g| g.buttons.contains(*id)))
                {
                    marked = Some(control.clone());
                }
                say("picker-format-label")
            }
        };
        if marked.is_none() {
            marked = groups
                .iter()
                .flat_map(|g| g.buttons.iter())
                .find(|id| scene.buttons.iter().any(|b| &b.id == *id && b.off.is_none()))
                .cloned();
        }
        // A menu owns Return. No row or citation behind it can be pressed.
        let visible = |id: &str| id == "escape" || groups.iter().any(|g| g.buttons.iter().any(|b| b == id));
        scene.buttons.retain(|button| visible(&button.id));
        bindings.retain(|binding| binding.1.is_none() && visible(&binding.0));
        scene.row_menus.clear();
        scene.footer.clear();
        scene.format_button = None;
        scene.main = marked.clone();
        scene.panel = Some(PickerPanel::Menu {
            filter: menu.filter().to_owned(),
            title,
            about,
            groups,
            marked,
            preview: self.sample_asked().and_then(|q| self.known.sample(&q)).map(Box::new),
        });
    }
}

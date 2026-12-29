//! A menu is a different drawing of the same citation. Its filter never edits the search.
use super::wire::Binding;
use super::*;
use crate::picker::commands::command;
use ibis_core::contract::picker::{PickerActionId as Id, PickerFormatMenu};
use ibis_core::contract::picking::*;
use ibis_core::contract::settings::PickerSize;

pub(super) enum Menu {
    Commands(String, Option<String>),
    Formats(Box<PickerFormatMenu>, String),
}

impl Menu {
    pub(super) fn filter(&self) -> &str {
        match self {
            Self::Commands(text, _) | Self::Formats(_, text) => text,
        }
    }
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
        self.menu = Some(Menu::Formats(Box::new(menu), query));
        let mut out = vec![];
        self.ask_panels(&mut out);
        out
    }

    fn sample_asked(&self) -> Option<known::CitationAsked> {
        let Menu::Formats(menu, _) = self.menu.as_ref()? else {
            return None;
        };
        let mut asked = self.citation_asked(self.citation())?;
        asked.format = menu.preferred_selection.clone()?;
        Some(asked)
    }

    pub(super) fn examples_asked(&self) -> Option<(String, String, usize)> {
        let occurrence = self.panel?;
        let question = self.citation_asked(self.citation())?;
        let at = question
            .cites
            .iter()
            .position(|c| c.0.occurrence() == Some(occurrence))?;
        let shown = &self.known.citation_for(&question)?.as_ref().ok()?.shown;
        Some((shown.ticket.clone(), shown.content_hash.clone(), at))
    }

    pub(super) fn ask_panels(&mut self, out: &mut Vec<Out>) {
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
            ChooseLibrary => PickerTask::ChooseLibrary {},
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
                if self.held_style().is_none() {
                    self.notice = self.why.clone();
                    return;
                }
                self.notice = Some(crate::catalogue::say(
                    self.language,
                    "picker-format-held",
                    &[("format", self.current_style().unwrap_or_default())],
                ));
                return;
            }
            _ => return,
        };
        out.push(Out::Task(task));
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
        let mut ids = crate::picker::commands::COMMANDS;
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
                Undo => {
                    existing = Some("undo");
                    screen.can_undo.then_some(Press::Undo)
                }
                Redo => {
                    existing = Some("redo");
                    screen.can_redo.then_some(Press::Redo)
                }
                Page | CitationDetails => shown.tokens.last().cloned().map(Press::OpenDetails),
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
                        .filter(|_| shown.words.is_empty() && shown.added.is_empty())
                        .map(Press::Reopen)
                }
                QuickLookPdf if !pane && !screen.searching => shown.marked.map(Press::Read),
                Peek if !pane && !screen.searching => shown
                    .marked
                    .and_then(|at| shown.picks.get(at))
                    .map(|p| Press::Paper(p.row.id.clone(), p.row.cite.clone())),
                OpenReference | OpenAtPage if !pane && !screen.searching => {
                    let Some(pick) = shown.marked.and_then(|at| shown.picks.get(at)) else {
                        continue;
                    };
                    let page = if id == OpenAtPage {
                        let Some(page) = screen
                            .citation
                            .iter()
                            .find(|c| c.row.id == pick.row.id)
                            .and_then(|c| c.details.locator.as_ref())
                            .filter(|l| l.term == ibis_core::contract::LocatorTerm::Page)
                            .and_then(|l| l.value.parse().ok())
                        else {
                            continue;
                        };
                        Some(page)
                    } else {
                        None
                    };
                    Some(Press::Open(pick.row.id.clone(), pick.row.cite.clone(), page))
                }
                StartOver => (!shown.added.is_empty() || !shown.words.is_empty()).then_some(Press::StartOver),
                ClearSearch => (!shown.words.is_empty()).then_some(Press::ClearSearch),
                SortRelevance => Some(Press::Sort(PickerSort::Relevance)),
                SortYear => Some(Press::Sort(PickerSort::Year)),
                SortDateAdded => Some(Press::Sort(PickerSort::DateAdded)),
                Actions => Some(Press::Commands),
                Reload => Some(Press::Command(id)),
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
                WhyFormat if self.held_style().is_some() || self.why.is_some() => Some(Press::Command(id)),
                DeliverBibliography if !pane && self.correction.is_none() => (ready
                    && self.known.citation_now().is_some_and(|c| c.bibliography.is_some()))
                .then_some(Press::Cite(Way::Bibliography)),
                _ => continue,
            };
            if let Some(Press::Sort(sort)) = &press {
                checked = Some(*sort == self.person.sort)
            }
            let key = existing.map(str::to_owned).unwrap_or_else(|| format!("cmd-{id:?}"));
            let label = say(if id == QuickLookPdf {
                "preview-open"
            } else if id == ReferenceList {
                "picker-stage-list"
            } else {
                spec.label
            });
            let keys = self.controls.keys.get(&id).map_or_else(
                || crate::keys::default_chords(id, crate::SYSTEM),
                |keys| keys.iter().map(crate::keys::Binding::chord).collect(),
            );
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
                scene.format_button = Some(key.clone());
            }
            if id == Actions {
                scene.footer.push(key.clone());
            }
            if let Some(Menu::Commands(filter, _)) = menu
                && id != Actions
                && id != Deliver
                && label.to_lowercase().contains(&filter.to_lowercase())
            {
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
        let Some(menu) = menu else { return };
        let mut about = None;
        let title = match menu {
            Menu::Commands(_, selection) => {
                marked = selection
                    .clone()
                    .filter(|id| groups.iter().any(|group| group.buttons.contains(id)));
                say("palette-actions-title")
            }
            Menu::Formats(formats, _) => {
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
                if let Some(label) = &formats.remember_label
                    && let Some(current) = self.current_style()
                    && formats
                        .groups
                        .iter()
                        .flat_map(|g| &g.formats)
                        .any(|f| f.id == current && f.can_remember)
                {
                    groups.push(PickerButtonGroup {
                        label: None,
                        buttons: vec![option(
                            "remember".into(),
                            label.clone(),
                            Press::Remember(current.into()),
                            None,
                        )],
                    });
                }
                about = Some(scene.format.clone());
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

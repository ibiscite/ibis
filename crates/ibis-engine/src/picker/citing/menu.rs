//! A menu is a different drawing of the same citation. Its filter never edits the search.
use super::wire::Binding;
use super::*;
use crate::picker::commands::command;
use ibis_core::contract::picker::{PickerActionId as Id, PickerFormatMenu};
use ibis_core::contract::picking::*;
use ibis_core::contract::settings::PickerSize;

pub(super) enum Menu {
    Commands(String),
    Formats(PickerFormatMenu),
}

impl Session {
    pub(in crate::picker) fn current_style(&self) -> Option<&str> {
        self.person
            .draft
            .style
            .as_deref()
            .or(self.known.front.format.as_deref())
    }

    pub(in crate::picker) fn show_formats(&mut self, menu: PickerFormatMenu) {
        self.menu = Some(Menu::Formats(menu));
    }

    pub(super) fn run_command(&mut self, id: Id, out: &mut Vec<Out>) {
        use Id::*;
        let task = match id {
            Settings => PickerTask::Settings { page: None },
            KeyboardHelp => PickerTask::Help {},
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
        let pane = self.known.front.pane;
        let mut ids = crate::picker::commands::COMMANDS;
        ids.sort_by_key(|&id| command(id).rank);
        for id in ids {
            let spec = command(id);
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
                Copy if !pane => {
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
                Settings | KeyboardHelp | OpenIbisWindow | ChooseLibrary | ResetPosition if !pane => {
                    Some(Press::Command(id))
                }
                WhyFormat if self.person.draft.style.is_some() => Some(Press::Command(id)),
                DeliverBibliography if !pane => (ready
                    && self.known.citation_now().is_some_and(|c| c.bibliography.is_some()))
                .then_some(Press::Cite(Way::Bibliography)),
                _ => continue,
            };
            if let Some(Press::Sort(sort)) = &press {
                checked = Some(*sort == self.person.sort)
            }
            let key = existing.map(str::to_owned).unwrap_or_else(|| format!("cmd-{id:?}"));
            let label = say(spec.label);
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
                    say(if id == KeepOrder {
                        "picker-native-order-unavailable"
                    } else {
                        "picker-native-no-citation"
                    })
                });
                scene.buttons.push(PickerButton {
                    id: key.clone(),
                    label: label.clone(),
                    symbol: Some(spec.symbol.into()),
                    short: None,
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
            if let Some(Menu::Commands(filter)) = menu
                && id != Actions
                && id != Deliver
                && label.to_lowercase().contains(&filter.to_lowercase())
            {
                let group = (!spec.group.is_empty()).then(|| say(spec.group));
                if groups.last().is_none_or(|g| g.label != group) {
                    groups.push(PickerButtonGroup {
                        label: group,
                        buttons: vec![],
                    });
                }
                groups.last_mut().unwrap().buttons.push(key);
            }
        }
        let Some(menu) = menu else { return };
        let mut about = None;
        let title = match menu {
            Menu::Commands(_) => say("palette-actions-title"),
            Menu::Formats(formats) => {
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
        scene.main = marked.clone();
        scene.panel = Some(PickerPanel::Menu {
            title,
            about,
            groups,
            marked,
            preview: None,
        });
    }
}

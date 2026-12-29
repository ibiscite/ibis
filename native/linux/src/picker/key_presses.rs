//! GTK handles text editing and composition. A shortcut is a button on the drawn screen.
use super::*;

fn is_return(key: gdk::Key) -> bool {
    matches!(key, gdk::Key::Return | gdk::Key::KP_Enter)
}

impl Picker {
    pub(super) fn install_keys(self: &Rc<Self>, window: &adw::ApplicationWindow) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, code, mods| {
            let Some(picker) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if picker
                .search
                .root()
                .and_then(|root| root.focus())
                .is_some_and(|focus| focus.is::<gtk::Text>())
            {
                // Remember Return even when the IM consumes the first event.
                if is_return(key) && !picker.held.borrow_mut().insert(code) {
                    return glib::Propagation::Stop;
                }
                return glib::Propagation::Proceed;
            }
            picker.key(key, code, mods)
        });
        let weak = Rc::downgrade(self);
        keys.connect_key_released(move |_, _, code, _| {
            if let Some(picker) = weak.upgrade() {
                picker.held.borrow_mut().remove(&code);
            }
        });
        window.add_controller(keys);
    }

    /// GtkText filters keys through its IM in the target phase. Handle only
    /// the keys left over, before entry shortcuts, even for an empty preedit.
    pub(super) fn install_text_keys(self: &Rc<Self>, text: &gtk::Text) {
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, code, mods| {
            let Some(picker) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if is_return(key) {
                picker.dispatch_key(key, code, mods, false)
            } else {
                picker.key(key, code, mods)
            }
        });
        text.add_controller(keys);
    }

    pub(super) fn key(&self, key: gdk::Key, code: u32, mods: gdk::ModifierType) -> glib::Propagation {
        let repeat = !self.held.borrow_mut().insert(code);
        self.dispatch_key(key, code, mods, repeat)
    }

    fn dispatch_key(&self, key: gdk::Key, code: u32, mods: gdk::ModifierType, repeat: bool) -> glib::Propagation {
        use glib::Propagation::{Proceed, Stop};
        if self.composing.get()
            || self.row_menu_open.get()
            || self
                .search
                .root()
                .and_downcast::<adw::ApplicationWindow>()
                .is_some_and(|w| {
                    w.visible_dialog().is_some()
                        || gtk::prelude::GtkWindowExt::focus(&w)
                            .is_some_and(|f| f.ancestor(gtk::Popover::static_type()).is_some())
                })
        {
            return if repeat && matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
                Stop
            } else {
                Proceed
            };
        }
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        // A refused opening has no scene to supply a Close button.
        if self.opening.get().is_none() {
            if key == gdk::Key::Escape
                && mods.is_empty()
                && self.status.is_visible()
                && let Some(window) = self.search.root().and_downcast::<gtk::Window>()
            {
                window.close();
                return Stop;
            }
            return Proceed;
        }
        let key = keys::latin(key, code, mods);
        let drawn = self.scene.borrow();
        let Some(scene) = drawn.as_deref() else { return Proceed };
        let focus = self.search.root().and_then(|root| root.focus());
        let searching = focus
            .as_ref()
            .is_none_or(|w| w.is_ancestor(&self.search) || w == &self.search);
        let editing = focus.as_ref().and_then(|f| f.downcast_ref::<gtk::Text>());
        // A selected passage belongs to GTK's own Copy shortcut.
        if mods == gdk::ModifierType::CONTROL_MASK
            && key == gdk::Key::c
            && (editing.is_some_and(|text| text.selection_bounds().is_some())
                || focus
                    .as_ref()
                    .and_then(|f| f.downcast_ref::<gtk::Label>())
                    .is_some_and(|l| l.selection_bounds().is_some()))
        {
            return Proceed;
        }
        // A menu's main button supersedes the citation shortcut behind it.
        if let Some(PickerPanel::Menu {
            groups, marked, filter, ..
        }) = &scene.panel
            && mods.is_empty()
        {
            if matches!(
                key,
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::Up | gdk::Key::Down
            ) && self.filter.text().as_str() != filter.as_str()
            {
                return Stop;
            }
            let focused = focus
                .as_ref()
                .filter(|f| f.is_ancestor(&self.panel) && f.is::<gtk::Button>())
                .map(|f| f.widget_name());
            let at = Drawn::new(scene, self.clipboard_changes.get());
            if matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
                if !repeat && let Some(id) = focused.as_deref().or(scene.main.as_deref()) {
                    self.press(
                        at,
                        PickerTouch::Button {
                            id: id.into(),
                            on: None,
                        },
                    );
                }
                return Stop;
            }
            if matches!(key, gdk::Key::Up | gdk::Key::Down) {
                let mut choices = groups.iter().flat_map(|g| &g.buttons);
                let current = focused.as_deref().or(marked.as_deref());
                let id = if key == gdk::Key::Down {
                    choices.find(|id| Some(id.as_str()) == current);
                    choices.next()
                } else {
                    choices.take_while(|id| Some(id.as_str()) != current).last()
                };
                if let Some(id) = id
                    && let Some(menu) = panels::contents(&self.panel).and_then(|body| body.last_child())
                    && let Some(button) = std::iter::successors(menu.first_child(), gtk::Widget::next_sibling)
                        .find(|b| b.is::<gtk::Button>() && b.widget_name() == *id)
                {
                    button.grab_focus();
                    self.press(at, PickerTouch::Mark { id: id.clone() });
                }
                return Stop;
            }
            if focused.is_some() && (key.to_unicode().is_some() || key == gdk::Key::BackSpace) {
                self.filter.grab_focus_without_selecting();
            }
        }
        let what = if let Some(shortcut) = shortcut(scene, key, mods, repeat) {
            match shortcut {
                Shortcut::Consume => return Stop,
                Shortcut::Press(what) => what,
            }
        } else if mods.is_empty() && searching {
            match key {
                gdk::Key::Up => PickerTouch::Move { steps: -1 },
                gdk::Key::Down => PickerTouch::Move { steps: 1 },
                gdk::Key::Page_Up => PickerTouch::Move {
                    steps: -self.page_steps(),
                },
                gdk::Key::Page_Down => PickerTouch::Move {
                    steps: self.page_steps(),
                },
                gdk::Key::BackSpace if self.search.text().is_empty() => PickerTouch::Backspace {},
                _ => return Proceed,
            }
        } else {
            return Proceed;
        };
        self.press(Drawn::new(scene, self.clipboard_changes.get()), what);
        Stop
    }

    fn page_steps(&self) -> i32 {
        let height = self.list.height() as f32;
        std::iter::successors(self.results.first_child(), gtk::Widget::next_sibling)
            .filter(|row| {
                row.is::<gtk::ListBoxRow>()
                    && row
                        .compute_bounds(&self.list)
                        .is_some_and(|r| r.y() >= -1. && r.y() + r.height() <= height + 1.)
            })
            .count()
            .max(1) as i32
    }

    pub(super) fn accept_drop(self: &Rc<Self>, window: &adw::ApplicationWindow) {
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        drop.set_types(&[gdk::FileList::static_type(), String::static_type()]);
        let weak = Rc::downgrade(self);
        drop.connect_drop(move |_, value, _, _| {
            let Some(picker) = weak.upgrade() else { return false };
            let Some(at) = picker.drawn() else { return false };
            let what = if let Ok(files) = value.get::<gdk::FileList>() {
                let files = files.files();
                let [file] = files.as_slice() else { return false };
                let Some(path) = crate::local_path(file.clone()) else {
                    return false;
                };
                PickerDropped::File { path }
            } else if let Ok(text) = value.get::<String>() {
                PickerDropped::Text { text }
            } else {
                return false;
            };
            picker.press(at, PickerTouch::Drop { what });
            true
        });
        window.add_controller(drop);
    }
    /// The keys dialog: the Shortcuts page's groups, each command with its live keys.
    pub(super) fn show_key_help(self: &Rc<Self>, window: &gtk::Window) {
        use ibis_core::contract::settings::SettingsPageId;
        use ibis_engine::keys::KeyCommand;
        let declaration = Rc::clone(self.settings_declaration());
        let Some(page) = declaration
            .pages
            .iter()
            .find(|page| page.id == SettingsPageId::Shortcuts)
        else {
            return;
        };
        let text = |id: &str| declaration.words.get(id).cloned().unwrap_or_default();

        // GNOME's own shortcuts dialog, with its search, in the Shortcuts page's groups.
        let dialog = adw::ShortcutsDialog::new();
        if let Some(scene) = self.scene.borrow().as_deref() {
            let section = adw::ShortcutsSection::new(Some(&word("picker-native-app")));
            for button in &scene.buttons {
                let keys: Vec<_> = button.keys.iter().filter_map(keys::accelerator).collect();
                if !keys.is_empty() {
                    section.add(adw::ShortcutsItem::new(&button.label, &keys.join(" ")));
                }
            }
            dialog.add(section);
        }
        for group in &page.groups {
            let section = adw::ShortcutsSection::new(group.title.map(text).as_deref());
            let mut any = false;
            for row in &group.rows {
                let Some(KeyCommand::Home(command)) = KeyCommand::of_row(row.id) else {
                    continue;
                };
                let chords = keys::home_keys(command);
                let accelerators: Vec<String> = chords.iter().filter_map(keys::accelerator).collect();
                if accelerators.is_empty() {
                    continue;
                }
                section.add(adw::ShortcutsItem::new(&text(row.label), &accelerators.join(" ")));
                any = true;
            }
            if any {
                dialog.add(section);
            }
        }
        preview_window::append_shortcuts(&dialog);
        dialog.present(Some(window));
    }
}

pub(super) enum Shortcut {
    Consume,
    Press(PickerTouch),
}

pub(super) fn shortcut(scene: &PickerScene, key: gdk::Key, mods: gdk::ModifierType, repeat: bool) -> Option<Shortcut> {
    if repeat && matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
        return Some(Shortcut::Consume);
    }
    let binding = Binding::parse(&keys::binding(key, mods))?;
    let button = scene
        .buttons
        .iter()
        .find(|b| b.keys.iter().any(|k| Binding::from(k) == binding))?;
    if repeat && !button.repeats {
        return Some(Shortcut::Consume);
    }
    Some(Shortcut::Press(PickerTouch::Button {
        id: button.id.clone(),
        on: None,
    }))
}

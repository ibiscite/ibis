//! GTK handles text editing and composition. A shortcut is a button on the drawn screen.
use super::*;

fn is_return(key: gdk::Key) -> bool {
    matches!(key, gdk::Key::Return | gdk::Key::KP_Enter)
}

// GTK can already show the last keystroke while the marked command still
// belongs to a shorter filter. Save the target, never a generic Return.
pub(super) struct MenuReturn {
    at: Drawn,
    button: PickerButton,
    filter: String,
}

impl Picker {
    pub(super) fn finish_menu_return(&self, scene: &PickerScene) {
        let Some(pressed) = self.menu_return.take() else { return };
        let Some(PickerPanel::Menu { filter, .. }) = &scene.panel else {
            return;
        };
        let now = Drawn::new(scene, self);
        if now.connection != pressed.at.connection
            || now.opening != pressed.at.opening
            || self.filter.text().as_str() != pressed.filter
            || self.composing.get()
        {
            return;
        }
        if *filter != pressed.filter {
            self.menu_return.replace(Some(pressed));
        } else if scene.buttons.contains(&pressed.button) && scene.main.as_ref() == Some(&pressed.button.id) {
            // Preserve the clipboard guard at key-down. Only the scene has caught up.
            self.press(
                Drawn {
                    scene: scene.number,
                    ..pressed.at
                },
                PickerTouch::Button {
                    id: pressed.button.id,
                    on: None,
                },
            );
        }
    }

    pub(super) fn install_keys(self: &Rc<Self>, window: &adw::ApplicationWindow) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, code, mods| {
            let Some(picker) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            picker.hold_numbers(
                !picker.composing.get()
                    && !picker.row_menu_open.get()
                    && (mods & gtk::accelerator_get_default_mod_mask()).is_empty()
                    && matches!(key, gdk::Key::Alt_L | gdk::Key::Alt_R),
            );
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
        keys.connect_key_released(move |_, key, code, _| {
            if let Some(picker) = weak.upgrade() {
                if matches!(key, gdk::Key::Alt_L | gdk::Key::Alt_R) {
                    picker.hold_numbers(false);
                }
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

    pub(super) fn key(self: &Rc<Self>, key: gdk::Key, code: u32, mods: gdk::ModifierType) -> glib::Propagation {
        let repeat = !self.held.borrow_mut().insert(code);
        self.dispatch_key(key, code, mods, repeat)
    }

    fn dispatch_key(
        self: &Rc<Self>,
        key: gdk::Key,
        code: u32,
        mods: gdk::ModifierType,
        repeat: bool,
    ) -> glib::Propagation {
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
            return if repeat && is_return(key) { Stop } else { Proceed };
        }
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        if !repeat {
            self.commands_on_open.take();
        }
        if key == gdk::Key::Escape {
            self.escapes.set(self.escapes.get().wrapping_add(1));
            self.menu_return.take();
        }
        // The search field can take focus before the new opening has its own
        // buttons. Only defer Commands. Never replay a citation or a row key.
        let key = keys::latin(key, code, mods);
        if let Some(scene) = self.scene.borrow().as_deref()
            && Some(scene.opening) != self.opening.get()
            && !repeat
            && matches!(shortcut(scene, key, mods, false), Some(Shortcut::Button("cmd-Actions")))
        {
            self.commands_on_open.set(Some((key, mods)));
            return Stop;
        }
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
        let drawn = self.scene.borrow();
        let Some(scene) = drawn.as_deref() else { return Proceed };
        if Some(scene.opening) != self.opening.get() {
            return Proceed;
        }
        let at = Drawn::new(scene, self);
        let focus = self.search.root().and_then(|root| root.focus());
        let searching = focus
            .as_ref()
            .is_none_or(|w| w.is_ancestor(&self.search) || w == &self.search);
        let editing = focus.as_ref().and_then(|f| f.downcast_ref::<gtk::Text>());
        // The old scene's keys mean nothing for the menu that is coming.
        if self.menu_coming.get().is_some() {
            return if is_return(key) || matches!(key, gdk::Key::Escape | gdk::Key::Up | gdk::Key::Down) {
                Stop
            } else {
                Proceed
            };
        }
        // Activating the page link, disclosure or a reference menu must not deliver a citation.
        if mods.is_empty()
            && (is_return(key) || key == gdk::Key::space)
            && focus.as_ref().is_some_and(|f| f.is_ancestor(&self.shelf_home))
        {
            return if repeat { Stop } else { Proceed };
        }
        if mods.is_empty()
            && matches!(key, gdk::Key::Up | gdk::Key::Down)
            && scene.panel.is_none()
            && editing.is_none()
            && let Some(change) = self.move_chip(scene, key)
        {
            self.press(at, change);
            return Stop;
        }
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
            let waiting = self.filter.text().as_str() != filter.as_str();
            if !repeat {
                self.menu_return.take();
            }
            let focused = focus
                .as_ref()
                .filter(|f| f.is_ancestor(&self.panel) && f.is::<gtk::Button>())
                .map(|f| f.widget_name());
            // Arrow keys move among the styles. Tab reaches the persistent
            // actions without walking through the whole format list.
            if key == gdk::Key::Tab
                && panels::format_menu(scene.panel.as_ref())
                && focus
                    .as_ref()
                    .is_some_and(|f| f == &self.filter || f.is_ancestor(&self.filter) || f.is_ancestor(&self.panel))
                && self.footer.child_focus(gtk::DirectionType::TabForward)
            {
                return Stop;
            }
            if is_return(key) {
                let footer = focus
                    .as_ref()
                    .filter(|f| f.is_ancestor(&self.footer) && f.is::<gtk::Button>())
                    .map(|f| f.widget_name());
                if !repeat && let Some(id) = focused.as_deref().or(footer.as_deref()).or(scene.main.as_deref()) {
                    if waiting {
                        if let Some(button) = scene.buttons.iter().find(|button| button.id == id) {
                            self.menu_return.replace(Some(MenuReturn {
                                at,
                                button: button.clone(),
                                filter: self.filter.text().into(),
                            }));
                        }
                        return Stop;
                    }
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
                if waiting {
                    return Stop;
                }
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
            if focused.is_some() && (key.to_unicode().is_some_and(|ch| !ch.is_control()) || key == gdk::Key::BackSpace)
            {
                self.filter.grab_focus_without_selecting();
            }
        }
        let used = |button| {
            self.press(
                at,
                PickerTouch::Used {
                    button: Some(button),
                    mouse: false,
                },
            )
        };
        let what = if let Some(shortcut) = shortcut(scene, key, mods, repeat) {
            match shortcut {
                Shortcut::Consume => return Stop,
                Shortcut::Row(index) => {
                    let Some(row) = self.numbered_rows(scene).nth(index) else {
                        return Stop;
                    };
                    PickerTouch::Button {
                        id: "cite-row".into(),
                        on: Some(PickerSpot::Row {
                            row: row.index() as usize,
                        }),
                    }
                }
                Shortcut::Button(id @ "focus-footer") => {
                    return if searching && self.footer.child_focus(gtk::DirectionType::TabForward) {
                        used(id.into());
                        Stop
                    } else {
                        self.pass_results(key, mods)
                    };
                }
                Shortcut::Button(id @ "row-menu") => {
                    if let Some(row) = scene.marked.and_then(|i| self.results.row_at_index(i as i32)) {
                        self.reveal_row(&row);
                        panels::row_popup(&row, f64::from(row.width() / 2), f64::from(row.height() / 2));
                        used(id.into());
                    }
                    return Stop;
                }
                Shortcut::Button(id) => PickerTouch::Button {
                    id: id.to_owned(),
                    on: None,
                },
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
                _ => return self.pass_results(key, mods),
            }
        } else {
            return self.pass_results(key, mods);
        };
        let button = match &what {
            PickerTouch::Button { id, .. } if !mods.is_empty() || !(key == gdk::Key::Escape || is_return(key)) => {
                Some(id.clone())
            }
            _ => None,
        };
        if matches!(&what, PickerTouch::Button { id, .. } if id == "cmd-Actions" || id == "cmd-Format")
            && scene.panel.is_none()
            && searching
        {
            self.expect_menu(scene.opening);
        }
        self.press(at, what);
        if let Some(button) = button {
            used(button);
        }
        Stop
    }

    /// Check the new binding before letting the shortcut open Commands.
    pub(super) fn open_commands_if_requested(self: &Rc<Self>, scene: &PickerScene) {
        if let Some((key, mods)) = self.commands_on_open.take()
            && scene.panel.is_none()
            && !self.composing.get()
            && self.search.is_mapped()
            && matches!(shortcut(scene, key, mods, false), Some(Shortcut::Button("cmd-Actions")))
            && scene.buttons.iter().any(|b| b.id == "cmd-Actions" && b.off.is_none())
        {
            self.expect_menu(scene.opening);
            self.press(
                Drawn::new(scene, self),
                PickerTouch::Button {
                    id: "cmd-Actions".into(),
                    on: None,
                },
            );
        }
    }

    /// A list takes the focus for a row even when the row can't have it, and
    /// Tab would stop there. Let it go round the results.
    fn pass_results(&self, key: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        let direction = match key {
            gdk::Key::Tab if mods.is_empty() => gtk::DirectionType::TabForward,
            gdk::Key::Tab | gdk::Key::ISO_Left_Tab if mods == gdk::ModifierType::SHIFT_MASK => {
                gtk::DirectionType::TabBackward
            }
            _ => return glib::Propagation::Proceed,
        };
        let Some(root) = self.search.root() else {
            return glib::Propagation::Proceed;
        };
        // The scrolled area does the same for its list, so leave out both.
        let area = self.results.ancestor(gtk::ScrolledWindow::static_type());
        let skip = |can| area.iter().for_each(|area| area.set_can_focus(can));
        skip(false);
        root.child_focus(direction);
        skip(true);
        glib::Propagation::Stop
    }

    /// Letters typed right after the key for a menu belong to its filter, not
    /// to the search. If no menu comes, the search gets them back.
    fn expect_menu(self: &Rc<Self>, opening: u64) {
        let mine = (opening, Instant::now());
        self.menu_coming.set(Some(mine));
        self.assigning.set(true);
        self.filter.set_text("");
        self.assigning.set(false);
        self.fields.set_visible_child(&self.filter);
        self.filter.grab_focus();
        let coming = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            let Some(picker) = coming.upgrade().filter(|p| p.menu_coming.get() == Some(mine)) else {
                return;
            };
            picker.menu_coming.take();
            let typed = picker.filter.text();
            picker.fields.set_visible_child(&picker.search);
            picker.search.grab_focus_without_selecting();
            let mut at = picker.search.position();
            picker.search.insert_text(&typed, &mut at);
            picker.search.set_position(at);
        });
    }

    fn page_steps(&self) -> i32 {
        self.visible_rows().count().max(1) as i32
    }

    fn visible_rows(&self) -> impl Iterator<Item = gtk::ListBoxRow> {
        let body = self.list.ancestor(gtk::ScrolledWindow::static_type());
        std::iter::successors(self.results.first_child(), gtk::Widget::next_sibling)
            .filter_map(|row| row.downcast::<gtk::ListBoxRow>().ok())
            .filter(move |row| {
                let inside = |view: &gtk::Widget| {
                    row.compute_bounds(view)
                        .is_some_and(|r| r.y() >= 0. && r.y() + r.height() <= view.height() as f32)
                };
                row.is_mapped()
                    && row.height() > 0
                    && inside(self.list.upcast_ref())
                    && body.as_ref().is_none_or(inside)
            })
    }

    // The keys and the labels count the same fully visible references, skipping commands.
    fn numbered_rows(&self, scene: &PickerScene) -> impl Iterator<Item = gtk::ListBoxRow> {
        self.visible_rows().filter(move |row| {
            self.opening.get() == Some(scene.opening)
                && self.typed.get() == scene.field.typed
                && !scene.searching
                && scene.panel.is_none()
                && reply::row_menu(scene, row.index() as usize).is_some()
        })
    }

    pub(super) fn hold_numbers(&self, held: bool) {
        if self.numbering.replace(held) != held {
            self.refresh_numbers();
        }
    }

    pub(super) fn refresh_numbers(&self) {
        let drawn = self.scene.borrow();
        let mut numbered = Vec::new();
        if self.numbering.get()
            && let Some(scene) = drawn.as_deref()
            && let Some(button) = scene.buttons.iter().find(|b| b.id == "cite-row")
        {
            numbered.extend(self.numbered_rows(scene).zip(&button.keys));
        }
        for row in std::iter::successors(self.results.first_child(), gtk::Widget::next_sibling)
            .filter_map(|row| row.downcast::<gtk::ListBoxRow>().ok())
        {
            let Some(label) = row
                .child()
                .and_downcast::<gtk::Overlay>()
                .and_then(|overlay| overlay.last_child())
                .and_downcast::<gtk::Label>()
            else {
                continue;
            };
            let chord = numbered.iter().find(|(shown, _)| shown == &row);
            if let Some((_, key)) = chord {
                label.set_text(&keys::shown(key));
            }
            label.set_visible(chord.is_some());
        }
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
            for group in &scene.shortcuts {
                let section = adw::ShortcutsSection::new(Some(&group.title));
                for item in &group.items {
                    let keys: Vec<_> = item.keys.iter().filter_map(keys::shortcut_label).collect();
                    if !keys.is_empty() {
                        section.add(adw::ShortcutsItem::new(&item.label, &keys.join(" ")));
                    }
                }
                dialog.add(section);
            }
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

pub(super) enum Shortcut<'a> {
    Consume,
    Row(usize),
    Button(&'a str),
}

pub(super) fn shortcut(
    scene: &PickerScene,
    key: gdk::Key,
    mods: gdk::ModifierType,
    repeat: bool,
) -> Option<Shortcut<'_>> {
    if repeat && is_return(key) {
        return Some(Shortcut::Consume);
    }
    let binding = Binding::parse(&keys::binding(key, mods))?;
    let (button, index) = scene
        .buttons
        .iter()
        .find_map(|b| b.keys.iter().position(|k| Binding::from(k) == binding).map(|n| (b, n)))?;
    if repeat && !button.repeats {
        return Some(Shortcut::Consume);
    }
    if button.id == "cite-row" {
        return Some(Shortcut::Row(index));
    }
    Some(Shortcut::Button(&button.id))
}

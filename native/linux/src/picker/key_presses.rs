//! What each key does in the picker.

use super::*;

impl Picker {
    /// Keys that work in this window only. The Reader and the main window have their own.
    pub(super) fn install_keys(self: &Rc<Self>, app: &adw::Application, window: &adw::ApplicationWindow) {
        let add = |name: &str, run: fn(&Rc<Self>)| {
            let action = gio::SimpleAction::new(name, None);
            let picker = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(picker) = picker.upgrade().filter(|picker| picker.search.is_mapped()) {
                    run(&picker);
                }
            });
            window.add_action(&action);
        };
        // Each reply sets the keys of these (see `keys::ACTIONS`).
        add("choose-library", |picker| {
            let button = &picker.choose_library;
            if button.is_visible() && button.is_sensitive() {
                button.emit_clicked();
            }
        });
        add("peek", |picker| picker.toggle_peek());
        add("actions", |picker| picker.toggle_commands(false));
        add("larger-text", |picker| picker.step_text_size(1));
        add("smaller-text", |picker| picker.step_text_size(-1));
        add("reset-text-size", |picker| picker.save_text_size(TextSize::Default));
        add("dismiss", |picker| {
            if let Some(window) = picker.search.root().and_downcast::<adw::ApplicationWindow>() {
                picker.escape(&window);
            }
        });
        app.set_accels_for_action("win.dismiss", &["Escape"]);
    }

    /// Whether this press is the key that adds what was found.
    pub(super) fn adds(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
        keys::matches(self.add_key.borrow().as_slice(), key, modifiers)
    }

    /// Keeps what was found, or what the open details say, and goes on searching. An in-flight
    /// search can establish pending references before Add runs, and typing before the reply
    /// replaces the query it adds.
    pub(super) fn add_found(self: &Rc<Self>) {
        let details = self.details_item.borrow().clone();
        self.add_from(details);
    }

    pub(super) fn add_from(self: &Rc<Self>, details: Option<ItemRef>) {
        self.close_details();
        self.search.grab_focus_without_selecting();
        self.select_search();
        self.enqueue(Input::Edit(PickerIntent::Add {
            shown: Some(self.revision.get()),
            details,
        }));
    }

    /// The Enter keys inside the citation's details: Enter cites, Shift+Enter keeps the change and
    /// goes on searching, Ctrl+Enter opens the paper, and Alt+Enter goes back.
    pub(super) fn details_keys(self: &Rc<Self>) {
        let first = gtk::EventControllerKey::new();
        first.set_propagation_phase(gtk::PropagationPhase::Capture);
        first.connect_key_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, code, modifiers| {
                let key = keys::latin(key, code, modifiers);
                let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
                if picker.held_key.get() == Some(code) {
                    return glib::Propagation::Stop;
                }
                // When the shelf is raised its popover is inside this page. Let its own
                // controller mark Return, or it would see the first press as a repeat.
                if picker.details_popover.borrow().is_none()
                    && matches!(key, gdk::Key::Return | gdk::Key::KP_Enter)
                    && !picker.adds(key, modifiers)
                {
                    picker.held_key.set(Some(code));
                } else if keys::matches(&picker.copy_keys.borrow(), key, modifiers)
                    && !picker.field().is_some_and(|field| field.selection_bounds().is_some())
                {
                    picker.held_key.set(Some(code));
                    picker.copy_shown();
                    return glib::Propagation::Stop;
                } else if picker.undoes(key, modifiers) && picker.field().is_some_and(|text| text.text().is_empty()) {
                    // An empty field has no typing to undo, but would still keep the key.
                    picker.held_key.set(Some(code));
                    picker.run_command(PickerActionId::Undo);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        self.details_page.add_controller(first);
    }

    fn details_command(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> Option<PickerActionId> {
        self.action_keys
            .borrow()
            .iter()
            .find(|(id, keys)| {
                matches!(id, PickerActionId::Page | PickerActionId::OpenReference)
                    && keys::matches(keys, key, modifiers)
            })
            .map(|(id, _)| *id)
    }

    pub(super) fn citation_popover_key(
        self: &Rc<Self>,
        key: gdk::Key,
        code: u32,
        modifiers: gdk::ModifierType,
        item: &ItemRef,
        apply: impl Fn() -> bool,
    ) -> glib::Propagation {
        if self.held_key.get() == Some(code) {
            return glib::Propagation::Stop;
        }
        let key = keys::latin(key, code, modifiers);
        let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
        let command = self.details_command(key, modifiers);
        let add = self.adds(key, modifiers);
        if command.is_some() || add || matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
            self.held_key.set(Some(code));
        }
        if command == Some(PickerActionId::OpenReference) {
            self.enqueue(Input::Edit(PickerIntent::OpenReference {
                item: Some(item.clone()),
            }));
        } else if add || command == Some(PickerActionId::Page) {
            if apply() && add {
                self.add_from(Some(item.clone()));
            }
        } else {
            return glib::Propagation::Proceed;
        }
        glib::Propagation::Stop
    }

    fn undoes(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
        let commands = self.action_keys.borrow();
        let undo = commands.iter().find(|(id, _)| *id == PickerActionId::Undo);
        undo.is_some_and(|(id, keys)| keys::matches_command(*id, keys, key, modifiers))
    }

    /// Tab goes from the search to the first suggestion. Arrows and Return are the list's only
    /// while it has the keyboard, so in the search they still move through and cite the results.
    pub(super) fn scope_key(&self, key: gdk::Key) -> bool {
        if self.composing.get() || self.format.is_open() || self.details_open.borrow().is_some() {
            return false;
        }
        let Some(first) = self.scopes.first_child() else {
            return false;
        };
        let next = match (self.scopes.focus_child(), key) {
            (None, gdk::Key::Tab) => Some(first),
            (Some(row), gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::space) => {
                if let Ok(button) = row.downcast::<gtk::Button>() {
                    button.emit_clicked();
                }
                return true;
            }
            (Some(row), gdk::Key::Up) => row.prev_sibling(),
            (Some(row), gdk::Key::Down) => row.next_sibling(),
            _ => return false,
        };
        if let Some(row) = next {
            row.grab_focus();
        }
        true
    }

    /// Between Search and the footer, Tab visits filters, Check Document and save locations.
    pub(super) fn focus_bars(&self, direction: gtk::DirectionType) -> bool {
        let mut bars: [&gtk::Widget; 3] = [
            self.filters.upcast_ref(),
            self.check_document.upcast_ref(),
            self.places.upcast_ref(),
        ];
        if direction == gtk::DirectionType::TabBackward {
            bars.reverse();
        }
        let at = bars
            .iter()
            .position(|bar| bar.has_focus() || bar.focus_child().is_some())
            .unwrap_or(0);
        bars[at..]
            .iter()
            .any(|bar| bar.is_mapped() && !bar.has_focus() && bar.child_focus(direction))
    }

    /// The picker's keys on every other control, once an input method and that control pass them on.
    pub(super) fn window_keys(self: &Rc<Self>, window: &impl IsA<gtk::Widget>) {
        let released = gtk::EventControllerKey::new();
        released.set_propagation_phase(gtk::PropagationPhase::Capture);
        released.connect_key_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, code, modifiers| {
                let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
                let back =
                    matches!(key, gdk::Key::ISO_Left_Tab | gdk::Key::Tab) && modifiers == gdk::ModifierType::SHIFT_MASK;
                // GTK stops at the results, which take no focus.
                let past_results = picker.details_button.has_focus()
                    || picker.places.focus_child().is_some()
                    || picker.check_document.has_focus()
                    || picker.check_document.is_mapped() && picker.format.button.has_focus();
                if back && past_results {
                    let moved = picker.focus_bars(gtk::DirectionType::TabBackward);
                    return (moved || picker.search.grab_focus_without_selecting()).into();
                }
                let in_bar = picker.filters.focus_child().is_some()
                    || picker.check_document.has_focus()
                    || picker.places.focus_child().is_some();
                if in_bar && key == gdk::Key::Tab && modifiers.is_empty() {
                    let moved = picker.focus_bars(gtk::DirectionType::TabForward);
                    return (moved || picker.format.button.grab_focus()).into();
                }
                if picker.peek_pane.is_mapped() {
                    let pane = &picker.peek_pane;
                    let inside = pane.has_focus() || pane.focus_child().is_some();
                    if key == gdk::Key::Tab && modifiers.is_empty() {
                        if picker.format.button.has_focus() {
                            return pane.child_focus(gtk::DirectionType::TabForward).into();
                        }
                        if inside {
                            return (pane.child_focus(gtk::DirectionType::TabForward) || picker.commands.grab_focus())
                                .into();
                        }
                    }
                    if back {
                        if picker.commands.has_focus() && pane.child_focus(gtk::DirectionType::TabBackward) {
                            return glib::Propagation::Stop;
                        }
                        if inside {
                            return (pane.child_focus(gtk::DirectionType::TabBackward)
                                || picker.format.button.grab_focus()
                                || picker.search.grab_focus_without_selecting())
                            .into();
                        }
                        if picker.format.button.has_focus() {
                            return picker.search.grab_focus_without_selecting().into();
                        }
                    }
                }
                if picker.scopes.focus_child().is_some() && modifiers.is_empty() && picker.scope_key(key) {
                    picker.held_key.set(Some(code));
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        released.connect_key_released(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, _, code, _| {
                if picker.held_key.get() == Some(code) {
                    picker.held_key.set(None);
                }
            }
        ));
        window.add_controller(released);
        let commands = gtk::EventControllerKey::new();
        commands.connect_key_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, code, modifiers| {
                let key = keys::latin(key, code, modifiers);
                let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
                if picker
                    .search
                    .root()
                    .and_downcast::<adw::ApplicationWindow>()
                    .is_some_and(|window| window.visible_dialog().is_some())
                    || picker.composing.get()
                    || picker.format.is_open()
                    || picker.row_menu_open.get()
                {
                    return glib::Propagation::Proceed;
                }
                let copies = keys::matches(&picker.copy_keys.borrow(), key, modifiers);
                if copies || picker.adds(key, modifiers) {
                    if picker.held_key.replace(Some(code)) != Some(code) {
                        if copies {
                            picker.copy_shown();
                        } else {
                            picker.add_found();
                        }
                    }
                    return glib::Propagation::Stop;
                }
                let command = picker.details_command(key, modifiers);
                if command.is_some() {
                    picker.held_key.set(Some(code));
                }
                match command {
                    Some(PickerActionId::OpenReference) => {
                        let item = picker.details_item.borrow().clone();
                        let item = picker.focused_citation().map(|target| target.item).or(item);
                        picker.enqueue(Input::Edit(PickerIntent::OpenReference { item }));
                    }
                    Some(command) => picker.run_command(command),
                    None => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        window.add_controller(commands);
    }

    fn escape(self: &Rc<Self>, window: &adw::ApplicationWindow) {
        self.cancel_delivery();
        if let Some(dialog) = window.visible_dialog() {
            dialog.close();
            return;
        }
        if self.composing.get() || self.row_menu_open.get() {
            return;
        }
        let steps = self.escape_steps.borrow().clone();
        if steps.is_empty() {
            window.close();
            return;
        }
        for step in steps {
            let handled = match step {
                PickerEscapeStep::Popover => self.dismiss_citation_popover() || self.format.dismiss(),
                PickerEscapeStep::Details => self.close_details(),
                PickerEscapeStep::Peek => self.close_peek(),
                PickerEscapeStep::Palette if self.palette.borrow().is_some() => {
                    self.enqueue(Input::Edit(PickerIntent::ClosePalette));
                    self.search.grab_focus_without_selecting();
                    true
                }
                PickerEscapeStep::Search => self.restore_search_focus(),
                PickerEscapeStep::Query if !self.practice.get() && !self.search.text().is_empty() => {
                    self.clear_search();
                    true
                }
                PickerEscapeStep::Dismiss => {
                    self.step_aside(window);
                    true
                }
                PickerEscapeStep::Palette | PickerEscapeStep::Query => false,
            };
            if handled {
                return;
            }
        }
    }

    /// The reference at that place among the rows fully in view, counted from the top of the
    /// list as scrolled, highlighted and delivered.
    pub(super) fn quick_pick(self: &Rc<Self>, number: usize) -> bool {
        if self.practice.get() || self.palette.borrow().is_some() || !self.search.is_sensitive() {
            return false;
        }
        let Some(item) = self
            .visible_rows()
            .into_iter()
            .nth(number - 1)
            .and_then(|row| self.row_id(&row))
        else {
            return false;
        };
        self.submit(Some(item), DeliveryVariant::Primary);
        true
    }

    /// Alt held alone for half a second shows each visible row's Alt+number over its year;
    /// letting go hides them. A quick Alt+number never flashes them.
    pub(super) fn hold_numbers(self: &Rc<Self>, held: bool) {
        if let Some(timer) = self.numbers.take() {
            timer.remove();
        }
        if !held {
            self.numbering.set(false);
            show_row_numbers(&self.results, &[]);
            return;
        }
        let picker = Rc::downgrade(self);
        self.numbers.replace(Some(glib::timeout_add_local_once(
            Duration::from_millis(500),
            move || {
                let Some(picker) = picker.upgrade() else { return };
                picker.numbers.take();
                if picker.practice.get() || picker.palette.borrow().is_some() {
                    return;
                }
                picker.numbering.set(true);
                picker.refresh_numbers();
            },
        )));
    }

    pub(super) fn refresh_numbers(&self) {
        if self.numbering.get() {
            let rows = self.visible_rows();
            show_row_numbers(&self.results, &rows[..rows.len().min(9)]);
        }
    }

    pub(super) fn cancel_delivery(&self) {
        self.presses.cancel();
        self.advance_input();
    }

    pub(super) fn advance_input(&self) {
        self.input_revision.set(self.input_revision.get().wrapping_add(1));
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
        let actions = self.row_actions.borrow();
        // GNOME's own shortcuts dialog, with its search, in the Shortcuts page's groups.
        let dialog = adw::ShortcutsDialog::new();
        for group in &page.groups {
            let section = adw::ShortcutsSection::new(group.title.map(text).as_deref());
            let mut any = false;
            for row in &group.rows {
                // Before the picker's first answer, its keys are the usual ones.
                let chords = match KeyCommand::of_row(row.id) {
                    Some(KeyCommand::Picker(command)) => match actions.iter().find(|action| action.id == command) {
                        Some(action) => action.keys.clone(),
                        None if actions.is_empty() => {
                            ibis_engine::keys::default_chords(command, ibis_core::destination::System::Linux)
                        }
                        None => Vec::new(),
                    },
                    Some(KeyCommand::Home(command)) => keys::home_keys(command),
                    // The PDF window's section below also has its fixed keys.
                    Some(KeyCommand::Reader(_)) | None => continue,
                };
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

    /// Larger or smaller text, one step along the order Settings lists.
    pub(super) fn step_text_size(self: &Rc<Self>, step: i32) {
        const SIZES: [TextSize; 3] = [TextSize::Smaller, TextSize::Default, TextSize::Larger];
        let here = SIZES.iter().position(|size| *size == self.text_size.get()).unwrap_or(1) as i32;
        let next = SIZES[(here + step).clamp(0, 2) as usize];
        self.save_text_size(next);
    }

    pub(super) fn save_text_size(self: &Rc<Self>, size: TextSize) {
        if size != self.text_size.get() {
            self.text_size.set(size);
            self.set_preference(Preference::TextSize, PreferenceValue::Choice(size.id().to_owned()));
        }
    }
}

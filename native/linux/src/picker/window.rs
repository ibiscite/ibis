//! Builds the picker's window and joins its parts to what they do.

use super::*;

impl Picker {
    pub(super) fn new_window(app: &adw::Application, file: Option<String>) -> PickerWindow {
        let search_label = word("picker-search-label");
        let search = gtk::Entry::builder()
            .placeholder_text(&search_label)
            .hexpand(true)
            .build();
        search.set_max_width_chars(64);
        search.update_property(&[gtk::accessible::Property::Label(&search_label)]);
        search.set_icon_activatable(gtk::EntryIconPosition::Primary, false);
        search.add_css_class("ibis-search");
        let results = gtk::ListBox::builder()
            .activate_on_single_click(false)
            .focusable(false)
            .selection_mode(gtk::SelectionMode::Single)
            .css_classes(["navigation-sidebar", "ibis-results"])
            .build();
        results.update_property(&[gtk::accessible::Property::Label(&word("picker-results"))]);
        search.update_relation(&[gtk::accessible::Relation::Controls(&[results.upcast_ref()])]);
        // Search drives keyboard selection, so Tab skips the whole results subtree.
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&results)
            .min_content_height(layout_tokens::PICKER_ROW_MEDIUM as i32)
            .focusable(false)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();

        results.set_adjustment(Some(&scrolled.vadjustment()));

        let above = column();
        let notice = column();
        let shelf_home = column();
        let footer = bar();
        footer.add_css_class("ibis-action-row");
        for band in [&above, &notice, &shelf_home, &footer] {
            band.set_margin_start(layout_tokens::PICKER_INSET as i32);
            band.set_margin_end(layout_tokens::PICKER_INSET as i32);
        }
        let status = label("");
        status.set_visible(false);
        status.set_xalign(0.5);
        status.set_margin_start(layout_tokens::PICKER_INSET as i32);
        status.set_margin_end(layout_tokens::PICKER_INSET as i32);
        let panel = scroller();
        let paper = scroller();
        paper.set_max_content_width(layout_tokens::PICKER_SIDE_WIDTH as i32);
        let results_page = bar();
        results_page.set_vexpand(true);
        let format_page = bar();
        format_page.set_visible(false);
        format_page.set_hexpand(true);
        format_page.set_vexpand(true);
        scrolled.set_hexpand(true);
        scrolled.set_vexpand(true);
        results_page.append(&scrolled);
        results_page.append(&panel);
        results_page.append(&paper);
        // Reference previews can stack at compact widths. Formats keeps both scroll areas side by side.
        results_page.append(&format_page);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&above);
        content.append(&results_page);
        content.append(&status);
        content.append(&notice);
        content.append(&shelf_home);

        let header = adw::HeaderBar::new();
        header.add_css_class("ibis-header");
        // A launcher has only Close, on the side this desktop puts it.
        if let Some(settings) = gtk::Settings::default() {
            settings
                .bind_property("gtk-decoration-layout", &header, "decoration-layout")
                .transform_to(|_, layout: Option<&str>| Some(only_close(layout.unwrap_or_default())))
                .sync_create()
                .build();
        }

        let filter = gtk::Entry::builder().hexpand(true).css_classes(["ibis-search"]).build();
        filter.set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some("system-search-symbolic"));
        let fields = gtk::Stack::new();
        fields.set_hexpand(true);
        fields.add_child(&search);
        fields.add_child(&filter);
        header.set_title_widget(Some(&fields));
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        // The header's bottom line is the first of the band dividers.
        toolbar.set_top_bar_style(adw::ToolbarStyle::RaisedBorder);
        toolbar.add_bottom_bar(&footer);
        toolbar.set_bottom_bar_style(adw::ToolbarStyle::RaisedBorder);
        // Search and delivery stay in place while the space between them scrolls.
        let body = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&content)
            .build();
        toolbar.set_content(Some(&body));
        // The scrolling body has no natural height. Start at the engine's
        // default until fit_frame applies the saved preset and text scale.
        let initial = ibis_engine::picker::layout::picker_frame(Platform::Linux, PickerSize::default());
        let window = adw::ApplicationWindow::builder()
            .default_width(initial.width as i32)
            .default_height(initial.height as i32)
            .application(app)
            .title(word("picker-native-app"))
            .content(&toolbar)
            .width_request(layout_tokens::PICKER_MIN_WIDTH as i32)
            .height_request(layout_tokens::PICKER_MIN_HEIGHT as i32)
            .build();

        let compact = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            f64::from(layout_tokens::PICKER_COMPACT_DESKTOP_WIDTH),
            adw::LengthUnit::Sp,
        ));
        compact.add_setter(
            &results_page,
            "orientation",
            Some(&gtk::Orientation::Vertical.to_value()),
        );
        window.add_breakpoint(compact);
        let picker = Rc::new(Picker {
            report: crash::Report::latest(),
            search,
            fields,
            filter,
            results,
            list: scrolled.clone(),
            above,
            notice,
            shelf_home,
            shelf_expanded: Cell::default(),
            panel,
            format_page,
            detail_origin: RefCell::default(),
            paper,
            footer,
            status,
            composing: Cell::default(),
            assigning: Cell::default(),
            typed: Cell::default(),
            assigned: RefCell::default(),
            opening: Cell::default(),
            scene: RefCell::default(),
            menu_return: RefCell::default(),
            menu_coming: Cell::default(),
            commands_on_open: Cell::default(),
            held: RefCell::default(),
            numbering: Cell::default(),
            pending_speech: RefCell::default(),
            row_menu_open: Cell::default(),
            frame: Cell::default(),
            fitting: Cell::default(),
            list_layout: Cell::default(),
            filling: Cell::default(),
            search_icon: Cell::new(SearchIcon::Bird),
            picker_size: Cell::default(),
            placement: placement::Placement::default(),
            row_style: Cell::new((true, Density::Medium)),
            outside: Cell::default(),
            delivery: delivery::Delivery::default(),
            clipboard_changes: Rc::default(),
            escapes: Cell::default(),
            tasks: RefCell::default(),
            share: OnceCell::new(),
            pending_drag: RefCell::default(),
            active_drag: glib::WeakRef::new(),
            quick_look: glib::WeakRef::new(),
            screen_on_open: Cell::default(),
            clue: RefCell::default(),
            reading_clue: RefCell::default(),
            reader_page: RefCell::default(),
            process: RefCell::default(),
            sender: RefCell::default(),
            closed: Cell::default(),
            file: RefCell::new(file),
            library_file: RefCell::default(),
            library_extensions: RefCell::default(),
            offering_sources: Cell::default(),
            choose: Cell::default(),
            editor: RefCell::default(),
            writer_token: RefCell::default(),
            can_suggest_manuscript: Cell::default(),
            declaration: OnceCell::new(),
            settings: OnceCell::new(),
            welcome: OnceCell::new(),
            first_open: RefCell::default(),
            undo_offered: Cell::default(),
            told_newer_settings: Cell::default(),
            forms: RefCell::default(),
        });
        // Wait for GTK to lay the rows out before measuring their edges. Scroll
        // and allocation notifications can arrive together in one frame.
        let adjustment = scrolled.vadjustment();
        adjustment.connect_changed(glib::clone!(
            #[weak]
            picker,
            move |_| picker.queue_fit_rows()
        ));
        adjustment.connect_value_changed(glib::clone!(
            #[weak]
            picker,
            move |_| picker.queue_fit_rows()
        ));

        body.vadjustment().connect_value_changed(glib::clone!(
            #[weak]
            picker,
            move |_| if picker.numbering.get() {
                picker.queue_fit_rows();
            }
        ));

        // GTK follows the entry inside a row. Reveal its label and border too,
        // including when a wrapping citation shrinks the panel without moving focus.
        let panel = picker.panel.downgrade();
        let reveal = move || {
            let Some(panel) = panel.upgrade().filter(|panel| panel.is_mapped()) else {
                return;
            };
            glib::idle_add_local_once(move || {
                if let Some(view) = panel.child().and_downcast::<gtk::Viewport>()
                    && let Some(focus) = panel.root().and_then(|root| root.focus())
                    && let Some(row) = focus.ancestor(gtk::ListBoxRow::static_type())
                    && row.is_ancestor(&view)
                {
                    view.scroll_to(&row, None);
                }
            });
        };
        window.connect_focus_widget_notify({
            let reveal = reveal.clone();
            move |_| reveal()
        });
        picker.panel.vadjustment().connect_page_size_notify(move |_| reveal());

        // Losing focus before our deliberate hide ends the paste grant, even
        // when pinning keeps the picker open or focus comes straight back.
        let weak = Rc::downgrade(&picker);
        window.connect_is_active_notify(move |window| {
            if !window.is_active()
                && window.is_visible()
                && let Some(picker) = weak.upgrade()
            {
                let was_ready = picker.paste_ready();
                picker.delivery.focus.forget_target();
                // The button then says Copy, such as after citing from the Reader.
                if was_ready != picker.paste_ready() {
                    picker.paste_changed();
                }
                picker.hold_numbers(false);
            }
        });
        picker.bind_field();
        picker.bind_results();
        picker.install_keys(&window);
        picker.accept_drop(&window);
        let changes = picker.clipboard_changes.clone();
        let handle = picker
            .search
            .clipboard()
            .connect_changed(move |_| changes.set(changes.get().wrapping_add(1)));
        let clipboard = picker.search.clipboard();
        window.add_weak_ref_notify_local(move || clipboard.disconnect(handle));
        PickerWindow { window, picker }
    }

    fn bind_field(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.search.connect_changed(move |_| {
            if let Some(picker) = weak.upgrade()
                && !picker.assigning.get()
                && !picker.composing.get()
            {
                picker.send_text();
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_icon_release(move |_, position| {
            if position == gtk::EntryIconPosition::Secondary
                && let Some(picker) = weak.upgrade()
            {
                picker.enter_text("");
            }
        });
        self.watch_preedit(&self.search);
        self.watch_preedit(&self.filter);
        let weak = Rc::downgrade(self);
        self.filter.connect_changed(move |filter| {
            if let Some(picker) = weak.upgrade()
                && !picker.composing.get()
                && !picker.assigning.get()
                && filter.is_child_visible()
                && picker.menu_coming.get().is_none()
                && let Some(at) = picker.drawn()
            {
                picker.menu_return.take();
                picker.press(
                    at,
                    PickerTouch::Filter {
                        text: filter.text().into(),
                    },
                );
            }
        });
    }

    pub(super) fn watch_preedit(self: &Rc<Self>, field: &impl IsA<gtk::Editable>) {
        if let Some(text) = field.delegate().and_downcast::<gtk::Text>() {
            let weak = Rc::downgrade(self);
            self.install_text_keys(&text);
            text.connect_preedit_changed(move |_, preedit| {
                let Some(picker) = weak.upgrade() else { return };
                // Stop a drag and a held Return before the input method commits text.
                if !picker.composing.replace(!preedit.is_empty())
                    && !preedit.is_empty()
                    && let Some(at) = picker.drawn()
                {
                    picker.cancel_drag();
                    picker.menu_return.take();
                    picker.press(at, PickerTouch::Composing {});
                }
                // GTK commits the preedit after clearing it. Let that change take its
                // typing number before considering a replacement queued during composition.
                if preedit.is_empty() {
                    glib::idle_add_local_once(glib::clone!(
                        #[weak]
                        picker,
                        move || picker.assign_field()
                    ));
                }
            });
        }
    }

    pub(super) fn enter_text(&self, text: &str) {
        if self.composing.get() {
            return;
        }
        self.assigning.set(true);
        self.search.set_text(text);
        self.search.set_position(-1);
        self.assigning.set(false);
        self.send_text();
    }

    // The engine returns this opaque guard with work caused by the press.
    // Escape invalidates waiting work without faking a clipboard change.
    pub(super) fn press_guard(&self) -> u64 {
        self.clipboard_changes.get().wrapping_add(self.escapes.get())
    }

    pub(super) fn send_text(&self) {
        self.field_tools();
        self.cancel_drag();
        let number = self.typed.get() + 1;
        self.typed.set(number);
        self.send(Message::Typed {
            number,
            text: self.search.text().into(),
        });
    }

    pub(super) fn assign_field(&self) {
        if self.composing.get() {
            return;
        }
        let scene = self.scene.borrow();
        let Some(scene) = scene.as_deref() else { return };
        if self.opening.get() != Some(scene.opening) {
            return;
        }
        let prompt = &scene.field.prompt;
        if self.search.placeholder_text().as_deref() != Some(prompt) {
            self.search.set_placeholder_text(Some(prompt));
            self.search.update_property(&[gtk::accessible::Property::Label(prompt)]);
        }
        if let Some(set) = &scene.field.set
            && set.after == self.typed.get()
            && self.assigned.borrow_mut().insert(set.id)
        {
            self.assigning.set(true);
            self.search.set_text(&set.text);
            if set.selected {
                self.search.select_region(0, -1)
            } else {
                self.search.set_position(-1)
            }
            self.assigning.set(false);
            self.field_tools();
        }
    }

    fn field_tools(&self) {
        let typed = !self.search.text().is_empty();
        let pos = gtk::EntryIconPosition::Secondary;
        self.search
            .set_icon_from_icon_name(pos, typed.then_some("edit-clear-symbolic"));
        self.search
            .set_icon_tooltip_text(pos, typed.then_some(&word("picker-clear-search")));
    }

    fn update_search_icon(&self) {
        let icon = match self.search_icon.get() {
            SearchIcon::Bird => Some(icons::SYMBOLIC_NAME),
            SearchIcon::Magnifier => Some("system-search-symbolic"),
            SearchIcon::None => None,
        };
        if self.search_icon.get() == SearchIcon::Bird {
            self.search.add_css_class("ibis-search-bird");
        } else {
            self.search.remove_css_class("ibis-search-bird");
        }
        self.search
            .set_icon_from_icon_name(gtk::EntryIconPosition::Primary, icon);
    }

    pub(super) fn owns_focus(&self) -> bool {
        gtk::Window::list_toplevels()
            .iter()
            .filter_map(|widget| widget.downcast_ref::<gtk::Window>())
            .any(|window| window.is_visible() && window.is_active())
    }

    pub(super) fn reopen_pinned(self: &Rc<Self>) {
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        // Map without requesting activation or recapturing the writing app.
        if let Some(surface) = window.surface().and_downcast::<gdk4_x11::X11Surface>() {
            surface.set_user_time(0);
        }
        window.set_visible(true);
    }

    pub(super) fn queue_fit_rows(self: &Rc<Self>) {
        if !self.fitting.replace(true) {
            glib::idle_add_local_once(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move || {
                    picker.fitting.set(false);
                    picker.fit_rows();
                    if picker.numbering.get() {
                        picker.refresh_numbers();
                    }
                }
            ));
        }
    }

    fn fit_rows(&self) {
        let Some(view) = self.results.ancestor(gtk::ScrolledWindow::static_type()) else {
            return;
        };
        if !view.is_mapped() {
            return;
        }
        let available = view.height() + view.margin_bottom();
        // A resize or reflow can hide the selection. Ordinary scrolling
        // must still be free to take it off screen.
        // Rows added below the selection move nothing.
        let selected = self.results.selected_row();
        let place = selected.as_ref().and_then(|row| row.compute_bounds(&self.results));
        let layout = (available, place.map_or(0, |r| (r.y() + r.height()).ceil() as i32));
        if self.list_layout.replace(layout) != layout
            && let Some(row) = selected
        {
            self.reveal_row(&row);
        }
        let offset = self.results.adjustment().map_or(0, |a| a.value().round() as i32);
        // Measured in the list, which scrolling does not move. The offset is ahead of the rows' places in the view.
        let bounds = |i| self.results.row_at_index(i)?.compute_bounds(&self.results);
        // Its own padding stands above the first row.
        let above = self.results.compute_bounds(&self.results).map_or(0., |list| -list.y()) as i32;
        let end = |i| bounds(i).map(|r| (r.y() + r.height()).ceil() as i32);
        let first = self.results.row_at_y(offset).map_or(0, |row| row.index());
        let bottom = (first..)
            .map_while(|i| Some(end(i)? + above - offset))
            .take_while(|&y| y <= available)
            .last()
            .unwrap_or_default();
        // Leave spare pixels below the viewport, outside the scrolling list.
        let margin = if bottom > 0 && self.results.height() > available {
            available - bottom
        } else {
            0
        };
        if view.margin_bottom() != margin {
            view.set_margin_bottom(margin);
        }
    }

    /// The preset and text scale determine the opening size. A longer
    /// list takes the space between Search and the footer and scrolls.
    pub(super) fn fit_frame(&self) {
        let Some(window) = self.search.root().and_downcast::<adw::ApplicationWindow>() else {
            return;
        };
        let preset = self.picker_size.get();
        for (size, class) in icons::PICKER_TYPE_CLASSES {
            if preset == size {
                window.add_css_class(class);
            } else {
                window.remove_css_class(class);
            }
        }
        let frame =
            ibis_engine::picker::layout::picker_frame(ibis_engine::settings::declaration::Platform::Linux, preset);
        // The frame already scales with the preset. Grow it only for the
        // desktop or explicit reading size reflected in the window font.
        let type_scale = if window.has_css_class("ibis-text-smaller") || window.has_css_class("ibis-text-larger") {
            1.
        } else {
            icons::picker_type_scale(preset)
        };
        let scale = window
            .pango_context()
            .font_description()
            .filter(|font| font.is_size_absolute())
            .map_or(1., |font| {
                f64::from(font.size()) / (f64::from(pango::SCALE * design::ROW_TITLE_TEXT) * type_scale)
            });
        let height = (f64::from(frame.height) * scale.max(1.)).round() as i32;
        let size = (frame.width as i32, height);
        if self.frame.replace(Some(size)) != Some(size) {
            // The compositor can constrain the initial request before mapping.
            let monitor = window.surface().and_then(|s| s.display().monitor_at_surface(&s));
            let height = monitor.map_or(height, |monitor| height.min(monitor.geometry().height()));
            window.set_default_size(size.0, height);
        }
    }

    pub(super) fn apply_picker_preferences(&self, size: PickerSize, icon: SearchIcon) {
        self.picker_size.set(size);

        self.search_icon.set(icon);
        self.update_search_icon();
    }

    /// Appearance, accent, row density and text size, as Settings saves them.
    pub(super) fn apply_look(
        self: &Rc<Self>,
        appearance: Appearance,
        accent: Accent,
        density: Density,
        size: TextSize,
    ) {
        icons::use_look(appearance, accent);

        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        apply_result_style(&self.results, &window, density, size);
        self.fit_frame();
    }

    pub(super) fn set_status(&self, text: &str) {
        if self.status.text() != text {
            self.status.set_text(text);
        }
        self.status.set_vexpand(self.opening.get().is_none());
        self.status.set_visible(!text.is_empty());
    }
}

fn scroller() -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .visible(false)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build()
}

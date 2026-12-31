//! A whole picker screen, including all the targets of its pointer events.

use super::*;

impl Picker {
    /// Scroll by whole rows. GTK's clamp_page can leave half a tall title above the selection.
    pub(super) fn reveal_row(&self, row: &gtk::ListBoxRow) {
        let Some(view) = self.results.ancestor(gtk::ScrolledWindow::static_type()) else {
            return;
        };
        let Some(adjustment) = self.results.adjustment() else {
            return;
        };
        let Some(bounds) = row.compute_bounds(&view) else {
            return;
        };
        let end = bounds.y() + bounds.height();
        if adjustment.value() == 0. && bounds.y() >= 0. && end <= view.height() as f32 {
            return;
        }
        let mut top = bounds.y();
        if top > 0. {
            for index in (0..row.index()).rev() {
                let Some(previous) = self.results.row_at_index(index).and_then(|r| r.compute_bounds(&view)) else {
                    break;
                };
                if end - previous.y() > (view.height() + view.margin_bottom()) as f32 {
                    break;
                }
                top = previous.y();
                if top <= 0. {
                    break;
                }
            }
        }
        adjustment.set_value(adjustment.value() + f64::from(top));
    }

    pub(super) fn draw(self: &Rc<Self>, scene: Arc<PickerScene>) {
        if self.opening.get() != Some(scene.opening)
            || self
                .scene
                .borrow()
                .as_ref()
                .is_some_and(|old| old.opening == scene.opening && old.number >= scene.number)
        {
            return;
        }
        let old = self.scene.replace(Some(scene.clone()));
        self.remember_detail_origin(&scene, old.as_deref());
        if old.as_ref().is_some_and(|old| !drag::same_source(old, &scene)) {
            self.cancel_drag();
        }
        preview_window::picker_changed();
        if let Some(demo) = crate::demo_window::current() {
            demo.observe(&scene);
        }
        let resize = old.as_ref().is_none_or(|s| s.text_size != scene.text_size);
        if resize && let Some(window) = self.search.root().and_downcast::<gtk::Window>() {
            apply_text_size(&window, scene.text_size);
        }
        if self.picker_size.replace(scene.size) != scene.size || resize {
            self.fit_frame();
        }
        // A replacement engine has no record of the search still in GtkEntry.
        // Send it once unless this opening supplies its own text or the person
        // has already typed into the new opening.
        if old.is_none()
            && scene.field.set.is_none()
            && self.typed.get() == 0
            && !self.search.text().is_empty()
            && !self.composing.get()
        {
            self.send_text();
        }
        self.assign_field();
        self.set_status("");
        if old.is_none() {
            self.above.set_visible(true);
            self.shelf_home.set_visible(true);
            self.notice.set_visible(true);
            self.footer.set_visible(true);
        }
        let old = old.as_deref().filter(|s| s.opening == scene.opening);
        if !old.is_some_and(|s| {
            s.filters == scene.filters
                && s.search_tools == scene.search_tools
                && s.clue == scene.clue
                && inline_empty(s) == inline_empty(&scene)
                && inline_info(s) == inline_info(&scene)
                && same_buttons(
                    s,
                    &scene,
                    scene
                        .filters
                        .iter()
                        .map(|c| &c.button)
                        .chain(&scene.search_tools)
                        .chain(inline_empty(&scene).into_iter().flat_map(|card| &card.buttons))
                        .chain(scene.clue.iter().flat_map(|c| &c.buttons)),
                )
        }) {
            self.draw_above(&scene);
        }
        if !self.search.is_mapped() {
            for message in &scene.says {
                if let Some(text) = &message.outside
                    && !old.is_some_and(|s| s.says.iter().any(|m| m.id == message.id))
                {
                    crate::notify("picker-delivery", text);
                }
            }
        }
        self.draw_rows(&scene, old);
        self.draw_citation(&scene, old);
        if !old.is_some_and(|s| {
            s.says.first() == scene.says.first()
                && same_buttons(
                    s,
                    &scene,
                    scene
                        .says
                        .first()
                        .into_iter()
                        .flat_map(|say| say.buttons.iter().chain(&say.close)),
                )
        }) {
            self.draw_notice(&scene);
        }
        if !old.is_some_and(|s| {
            s.format == scene.format
                && s.format_button == scene.format_button
                && panels::format_menu(s.panel.as_ref()) == panels::format_menu(scene.panel.as_ref())
                && s.main == scene.main
                && s.footer == scene.footer
                && same_buttons(
                    s,
                    &scene,
                    scene.footer.iter().chain(&scene.main).chain(&scene.format_button),
                )
        }) {
            self.draw_footer(&scene, old);
        }
        self.draw_panel(&scene, old);
        // The menu has its own input method and cursor. Filtering must
        // never change the citation search or consume a typing number.
        let coming = self
            .menu_coming
            .get()
            .is_some_and(|(opening, _)| opening == scene.opening);
        if let Some(PickerPanel::Menu { title, filter, .. }) = &scene.panel {
            if coming {
                self.menu_coming.take();
                self.filter.set_placeholder_text(Some(title));
                self.filter.update_property(&[gtk::accessible::Property::Label(title)]);
                let typed = self.filter.text();
                if !typed.is_empty() && !self.composing.get() {
                    self.press(Drawn::new(&scene, self), PickerTouch::Filter { text: typed.into() });
                }
            } else if !self.filter.is_child_visible() || self.filter.placeholder_text().as_deref() != Some(title) {
                // Commands can switch directly to Attachments. Do not keep
                // the previous menu's filter, or send it back as new typing.
                self.assigning.set(true);
                self.filter.set_text(filter);
                self.assigning.set(false);
                self.filter.set_placeholder_text(Some(title));
                self.filter.update_property(&[gtk::accessible::Property::Label(title)]);
            }
            if !self.filter.is_child_visible() {
                self.fields.set_visible_child(&self.filter);
                self.filter.grab_focus();
            }
        } else if self.filter.is_child_visible() && !coming {
            self.menu_coming.take();
            let caret = self.search.position();
            self.fields.set_visible_child(&self.search);
            if !self.composing.get() && !matches!(scene.panel, Some(PickerPanel::Details { .. })) {
                self.search.grab_focus_without_selecting();
                // Hiding the filter may already have moved the focus here and selected
                // every word, which the next letter would replace.
                self.search.select_region(caret, caret);
            }
        }
        self.finish_menu_return(&scene);
        self.open_commands_if_requested(&scene);
        if let Some(change) = scene.announcement.as_ref() {
            let order = old
                .and_then(|s| s.citation.as_ref())
                .zip(scene.citation.as_ref())
                .and_then(|(before, after)| citation::new_order(before, after));
            self.announce_change(scene.field.typed, change, order);
        }
        // The tray opens a fresh picker. Ask for the same command as the menu,
        // once its first scene is ready, never through an earlier drawing.
        if !scene.searching
            && self.screen_on_open.replace(false)
            && self.typed.get() == 0
            && !self.composing.get()
            && self.search.is_mapped()
            && let Some(button) = scene
                .buttons
                .iter()
                .find(|b| b.id == "cmd-SearchFromScreen" && b.off.is_none())
        {
            self.press(
                Drawn::new(&scene, self),
                PickerTouch::Button {
                    id: button.id.clone(),
                    on: None,
                },
            );
        }
        if let Some(source) = self.clue.take()
            && self.can_take_clue()
        {
            let weak = Rc::downgrade(self);
            let at = Drawn::new(&scene, self);
            self.reading_clue.replace(Some(glib::spawn_future_local(async move {
                if let Some(fact) = source.read().await
                    && let Some(picker) = weak.upgrade()
                    && picker.can_take_clue()
                    && picker.opening.get() == Some(at.opening)
                    && picker
                        .search
                        .root()
                        .and_downcast::<gtk::Window>()
                        .is_some_and(|window| window.is_active())
                {
                    picker.press(at, fact);
                }
            })));
        }
        // The capture belongs to this open reply. Only a drawing can
        // receive it, and typing or composition takes precedence.
        if !scene.searching
            && let Some(page) = self.reader_page.take()
            && self.typed.get() == 0
            && !self.composing.get()
            && self.search.is_mapped()
        {
            self.press(Drawn::new(&scene, self), PickerTouch::Page { page: *page });
        }
    }

    pub(super) fn cancel_clue(&self) {
        self.clue.take();
        if let Some(read) = self.reading_clue.take() {
            read.abort();
        }
    }

    fn can_take_clue(&self) -> bool {
        !self.closed.get()
            && self.delivery.enabled.get()
            && self.typed.get() == 0
            && !self.composing.get()
            && self.search.is_mapped()
            && self.search.text().is_empty()
            && self.welcome.get().is_none_or(|w| !w.is_visible())
            && self
                .scene
                .borrow()
                .as_ref()
                .is_some_and(|s| s.panel.is_none() && s.citation.is_none())
    }

    fn draw_above(self: &Rc<Self>, scene: &PickerScene) {
        clear(&self.above);
        if !scene.search_tools.is_empty() {
            let tools = bar();
            self.actions(scene, &tools, &scene.search_tools);
            if tools.first_child().is_some() {
                self.above.append(&tools);
            }
        }
        if !scene.filters.is_empty() {
            let line = adw::WrapBox::builder()
                .child_spacing(design::GAP_TIGHT)
                .line_spacing(design::GAP_TIGHT)
                .build();
            for chip in &scene.filters {
                if let Some(button) = self.button(scene, &chip.button, None) {
                    button.set_label(&chip.label);
                    button.add_css_class("pill");
                    line.append(&button);
                }
            }
            self.above.append(&line);
        }
        let clue = scene.clue.as_ref().map(|c| (&c.title, c.detail.as_str(), &c.buttons));
        let miss = inline_empty(scene).map(|c| (&c.title, c.detail.as_deref().unwrap_or_default(), &c.buttons));
        for (title, detail, actions) in clue.into_iter().chain(miss) {
            let line = bar();
            let words = column();
            words.set_hexpand(true);
            words.append(&heading(title));
            if !detail.is_empty() {
                words.append(&label(detail));
            }
            line.append(&words);
            self.actions(scene, &line, actions);
            self.above.append(&line);
        }
        if inline_info(scene).is_some() {
            let line = bar();
            heading_info(&line, scene);
            self.above.append(&line);
        }
        let gap = if self.above.first_child().is_some() {
            design::GAP_RELATED
        } else {
            0
        };
        self.above.set_margin_top(gap);
        self.above.set_margin_bottom(gap);
    }

    pub(super) fn result_at(&self, x: f64, y: f64) -> Option<usize> {
        // A nested button owns its sequence. It must not select or drag the row.
        if self.row_menu_open.get()
            || self
                .results
                .pick(x, y, gtk::PickFlags::DEFAULT)
                .is_some_and(|hit| hit.is::<gtk::Button>() || hit.ancestor(gtk::Button::static_type()).is_some())
        {
            return None;
        }
        Some(self.results.row_at_y(y as i32)?.index() as usize)
    }

    pub(super) fn bind_results(self: &Rc<Self>) {
        self.bind_drag(&self.results, None);
        // A press belongs to the list. Even the row under it can change
        // before release. Save the hit and its scene together on pointer down.
        let tap = gtk::GestureClick::new();
        tap.set_propagation_phase(gtk::PropagationPhase::Capture);
        let hit = Rc::new(Cell::new(None));
        let down = hit.clone();
        let weak = Rc::downgrade(self);
        tap.connect_pressed(move |tap, n, x, y| {
            down.set(weak.upgrade().and_then(|picker| {
                let results = &picker.results;
                if tap
                    .current_event_device()
                    .is_some_and(|d| d.source() == gdk::InputSource::Touchscreen)
                {
                    results.add_css_class("ibis-touched");
                }
                let row = picker.result_at(x, y)?;
                let scene = picker.scene.borrow();
                let scene = scene.as_deref()?;
                let id = row_menu(scene, row).and_then(|menu| {
                    if tap.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) {
                        menu.toggle.as_ref()
                    } else if n == 2 {
                        menu.activate.as_ref()
                    } else {
                        None
                    }
                });
                let what = match id {
                    Some(id) => PickerTouch::Button {
                        id: id.clone(),
                        on: Some(PickerSpot::Row { row }),
                    },
                    None => PickerTouch::Row { row },
                };
                Some((picker.drawn()?, what))
            }));
        });
        let cancel = hit.clone();
        tap.connect_cancel(move |_, _| cancel.set(None));
        let weak = Rc::downgrade(self);
        tap.connect_released(move |tap, _, _, _| {
            if let Some((at, what)) = hit.take()
                && let Some(picker) = weak.upgrade()
            {
                tap.set_state(gtk::EventSequenceState::Claimed);
                picker.press(at, what);
            }
        });
        self.results.add_controller(tap);
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(|motion, _, _| {
            if motion
                .current_event_device()
                .is_some_and(|d| d.source() == gdk::InputSource::Mouse)
                && let Some(results) = motion.widget()
            {
                results.remove_css_class("ibis-touched");
            }
        });
        self.results.add_controller(motion);

        // GTK parents and measures section widgets inside its header callback.
        let weak = Rc::downgrade(self);
        self.results.set_header_func(move |row, _| {
            let Some(picker) = weak.upgrade() else { return };
            let scene = picker.scene.borrow();
            let header = scene
                .as_deref()
                .and_then(|scene| row_header(scene, row.index() as usize));
            row.set_header(header.as_ref());
        });
    }

    pub(super) fn row_style(self: &Rc<Self>, show_type: bool, density: Density) {
        let style = (show_type, density);
        if self.row_style.replace(style) != style
            && let Some(scene) = self.scene.borrow().as_deref()
        {
            self.draw_rows(scene, None);
        }
    }

    /// Add the rows below those `draw_rows` drew, a few at a time, so that a key or a frame can come between.
    fn queue_rest(self: &Rc<Self>) {
        if self.filling.replace(true) {
            return;
        }
        glib::idle_add_local(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::ControlFlow::Break,
            move || {
                let scene = picker.scene.borrow().clone();
                let drawn = (0..).take_while(|&i| picker.results.row_at_index(i).is_some()).count();
                let mut left = scene
                    .iter()
                    .flat_map(|s| s.sections.iter().flat_map(|s| &s.rows).map(move |row| (s, row)))
                    .enumerate()
                    .skip(drawn);
                for (place, (scene, row)) in left.by_ref().take(4) {
                    picker
                        .results
                        .insert(&picker.result_row(scene, place, row), place as i32);
                }
                if left.next().is_some() {
                    return glib::ControlFlow::Continue;
                }
                picker.filling.set(false);
                if picker.numbering.get() {
                    picker.queue_fit_rows();
                }
                glib::ControlFlow::Break
            }
        ));
    }

    fn result_row(self: &Rc<Self>, scene: &PickerScene, place: usize, row: &Row) -> gtk::ListBoxRow {
        let mark = cited(scene, row);
        let menu = row_menu(scene, place);
        let on = PickerSpot::Row { row: place };
        let (show_type, density) = self.row_style.get();
        let icon = show_type.then(|| icons::type_icon(row.kind, row.item_type.as_deref()));
        let (view, trailing) = reference_row(row, mark, icon, mark.is_some(), density);
        if menu.is_some() {
            add_keycap(&view);
        }
        if mark.is_some() {
            let check = gtk::Image::from_icon_name("object-select-symbolic");
            check.add_css_class("accent");
            check.set_tooltip_text(Some(&word("picker-native-cited")));
            trailing.append(&check);
        }
        if let Some(menu) = menu.filter(|m| !m.inline.is_empty()) {
            let actions = bar();
            actions.add_css_class("ibis-row-actions");
            if let Some(title) = &menu.drag_file {
                let handle = gtk::Button::from_icon_name("mail-attachment-symbolic");
                handle.add_css_class("flat");
                handle.set_focusable(false);
                handle.set_tooltip_text(Some(title));
                handle.update_property(&[gtk::accessible::Property::Label(title)]);
                self.bind_drag(&handle, Some(place));
                actions.append(&handle);
            }
            for id in &menu.inline {
                if let Some(button) = self.button(scene, id, Some(on)) {
                    button.set_focusable(false);
                    button.add_css_class("flat");
                    let icon = scene
                        .buttons
                        .iter()
                        .find(|b| &b.id == id)
                        .and_then(|b| b.symbol.as_deref());
                    if let Some(icon) = icon {
                        button.set_icon_name(icon);
                        button.add_css_class("circular");
                    }
                    actions.append(&button);
                }
            }
            trailing.append(&actions);
        }
        view.set_focusable(false);
        view.set_activatable(false);
        if let Some(menu) = menu.filter(|m| !m.groups.is_empty()) {
            self.row_menu(scene, &view, &menu.groups, on);
        }
        view
    }

    fn draw_rows(self: &Rc<Self>, scene: &PickerScene, old: Option<&PickerScene>) {
        let mut previous = old.into_iter().flat_map(|s| &s.sections).flat_map(|s| &s.rows);
        // Building 50 rows takes most of a second. Draw what the window can show, and the rest after it.
        let scrolled = self.results.adjustment().is_some_and(|a| a.value() > 0.);
        let same_list = old.is_none_or(|old| old.field.typed == scene.field.typed);
        let enough = if scrolled && same_list {
            usize::MAX
        } else {
            let height = self
                .results
                .ancestor(gtk::ScrolledWindow::static_type())
                .map_or(0, |view| view.height());
            scene.marked.map_or(0, |i| i + 1).max(8).max(height as usize / 40 + 1)
        };
        let mut index = 0;
        for row in scene.sections.iter().flat_map(|s| &s.rows) {
            let place = index;
            let mark = cited(scene, row);
            let menu = row_menu(scene, place);
            let view = self.results.row_at_index(place as i32);
            if previous.next() == Some(row)
                && view.is_some()
                && old.is_some_and(|old| {
                    cited(old, row) == mark
                        && row_menu(old, place) == menu
                        && menu.is_none_or(|menu| {
                            same_menu(old, scene, &menu.groups) && same_buttons(old, scene, menu.inline.iter())
                        })
                })
            {
                index += 1;
                continue;
            }
            if place >= enough {
                // The rows of the last search go now: a press on one would take another reference.
                self.queue_rest();
                break;
            }
            if let Some(view) = view {
                self.results.remove(&view);
            }
            self.results.insert(&self.result_row(scene, place, row), place as i32);
            index += 1;
        }
        while let Some(extra) = self.results.row_at_index(index as i32) {
            self.results.remove(&extra);
        }
        if !old.is_some_and(|s| headers(s).eq(headers(scene)) && info(s) == info(scene)) {
            self.results.invalidate_headers();
        }
        let selected = scene.marked.and_then(|i| self.results.row_at_index(i as i32));
        if self.numbering.get() {
            self.queue_fit_rows();
        }
        if self.results.selected_row() == selected && old.is_some_and(|s| s.marked == scene.marked) {
            return;
        }
        if let Some(row) = selected {
            self.results.select_row(Some(&row));
            self.search
                .update_relation(&[gtk::accessible::Relation::ActiveDescendant(row.upcast_ref())]);
            let weak = row.downgrade();
            self.results.add_tick_callback(glib::clone!(
                #[weak(rename_to=picker)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move |_, _| {
                    if let Some(row) = weak.upgrade()
                        && row.is_selected()
                    {
                        picker.reveal_row(&row);
                    }
                    glib::ControlFlow::Break
                }
            ));
        } else {
            self.results.unselect_all();
            self.search.reset_relation(gtk::AccessibleRelation::ActiveDescendant);
        }
    }

    fn draw_notice(self: &Rc<Self>, scene: &PickerScene) {
        clear(&self.notice);
        if let Some(say) = scene.says.first() {
            if say.kind == PickerSayKind::Offer {
                self.press(Drawn::new(scene, self), PickerTouch::Shown { say: say.id });
            }
            let line = bar();
            line.add_css_class("ibis-action-row");
            let text = label(&say.text);
            text.set_hexpand(true);
            if say.kind == PickerSayKind::Problem {
                text.add_css_class("error")
            }
            line.append(&text);
            self.actions(scene, &line, say.buttons.iter().chain(&say.close));
            if say.close.is_some() {
                let weak = Rc::downgrade(self);
                let at = Drawn::new(scene, self);
                let say = say.id;
                let state = Cell::new((false, false));
                let update = Rc::new(move |hover: Option<bool>, focus: Option<bool>| {
                    let (over, inside) = state.get();
                    let next = (hover.unwrap_or(over), focus.unwrap_or(inside));
                    state.set(next);
                    if let Some(picker) = weak.upgrade() {
                        picker.press(
                            at,
                            PickerTouch::PauseNotice {
                                say,
                                paused: next.0 || next.1,
                            },
                        );
                    }
                });
                let motion = gtk::EventControllerMotion::new();
                let enter = update.clone();
                motion.connect_enter(move |_, _, _| enter(Some(true), None));
                let leave = update.clone();
                motion.connect_leave(move |_| leave(Some(false), None));
                line.add_controller(motion);
                let focus = gtk::EventControllerFocus::new();
                let enter = update.clone();
                focus.connect_enter(move |_| enter(None, Some(true)));
                focus.connect_leave(move |_| update(None, Some(false)));
                line.add_controller(focus);
            }
            self.notice.append(&line);
        }
    }

    fn draw_footer(self: &Rc<Self>, scene: &PickerScene, old: Option<&PickerScene>) {
        let formats = panels::format_menu(scene.panel.as_ref());
        let format = self.footer.first_child().and_downcast::<gtk::Box>().unwrap_or_else(|| {
            let slot = bar();
            slot.set_hexpand(true);
            self.footer.prepend(&slot);
            slot
        });
        if formats {
            let mut last = None;
            for id in &scene.footer {
                if let Some(button) = self.place_button(&format, last.as_ref(), scene, id, None, old) {
                    button.add_css_class("flat");
                    last = Some(button.upcast::<gtk::Widget>());
                }
            }
            let mut extra = last
                .as_ref()
                .map_or_else(|| format.first_child(), gtk::Widget::next_sibling);
            while let Some(widget) = extra {
                extra = widget.next_sibling();
                format.remove(&widget);
            }
        } else if let Some(id) = &scene.format_button
            && let Some(button) = self.place_button(&format, None, scene, id, None, old)
        {
            button.add_css_class("flat");
            while let Some(other) = button.next_sibling() {
                format.remove(&other);
            }
        } else {
            let mark = format.first_child().and_downcast::<gtk::Label>().unwrap_or_else(|| {
                clear(&format);
                let mark = label("");
                mark.add_css_class("dim-label");
                mark.add_css_class("ibis-format-mark");
                mark.set_wrap(false);
                mark.set_ellipsize(pango::EllipsizeMode::End);
                format.append(&mark);
                mark
            });
            if mark.text() != scene.format {
                mark.set_text(&scene.format);
            }
        }
        let mut last: gtk::Widget = format.upcast();
        for id in scene.footer.iter().filter(|_| !formats).chain(&scene.main) {
            if let Some(button) = self.place_button(&self.footer, Some(&last), scene, id, None, old) {
                if scene.main.as_ref() == Some(id) {
                    button.add_css_class("suggested-action");
                } else {
                    button.remove_css_class("suggested-action");
                    if let Some(data) = scene.buttons.iter().find(|b| &b.id == id)
                        && let Some(icon) = &data.symbol
                        && button.icon_name().as_deref() != Some(icon)
                    {
                        button.set_icon_name(icon);
                        if let Some(key) = data.keys.first() {
                            button.set_tooltip_text(Some(&format!("{}  {}", data.label, keys::shown(key))));
                        }
                    }
                }
                last = button.upcast();
            }
        }
        while let Some(extra) = last.next_sibling() {
            self.footer.remove(&extra);
        }
    }

    pub(super) fn actions<'a>(
        self: &Rc<Self>,
        scene: &PickerScene,
        line: &gtk::Box,
        ids: impl IntoIterator<Item = &'a String>,
    ) {
        for id in ids {
            if let Some(button) = self.button(scene, id, None) {
                line.append(&button);
            }
        }
    }

    // Reorder existing widgets in place so focus and pointer grabs stay native.
    pub(super) fn place_button(
        self: &Rc<Self>,
        line: &gtk::Box,
        after: Option<&gtk::Widget>,
        scene: &PickerScene,
        id: &String,
        on: Option<PickerSpot>,
        old: Option<&PickerScene>,
    ) -> Option<gtk::Button> {
        let data = scene.buttons.iter().find(|b| &b.id == id)?;
        let next = match after {
            Some(w) => w.next_sibling(),
            None => line.first_child(),
        };
        let existing = std::iter::successors(next.clone(), gtk::Widget::next_sibling)
            .filter_map(|w| w.downcast::<gtk::Button>().ok())
            .find(|b| b.widget_name() == *id);
        if let Some(button) = existing {
            if old.is_none_or(|o| !same_buttons(o, scene, std::iter::once(id))) {
                paint_button(&button, scene, data);
            }
            if Some(button.upcast_ref()) != next.as_ref() {
                line.reorder_child_after(&button, after);
            }
            Some(button)
        } else {
            let button = self.button(scene, id, on)?;
            line.insert_child_after(&button, after);
            Some(button)
        }
    }

    pub(super) fn button(
        self: &Rc<Self>,
        scene: &PickerScene,
        id: &str,
        on: Option<PickerSpot>,
    ) -> Option<gtk::Button> {
        let data = scene.buttons.iter().find(|b| b.id == id)?;
        let button = gtk::Button::new();
        button.set_hexpand(false);
        button.set_focus_on_click(false);
        button.set_widget_name(id);
        paint_button(&button, scene, data);
        let down = self.pointer_scene(&button);
        let weak = Rc::downgrade(self);
        button.connect_clicked(move |button| {
            if let Some(picker) = weak.upgrade()
                && let Some(at) = down.take().or_else(|| picker.drawn())
            {
                let id = button.widget_name().to_string();
                picker.press(at, PickerTouch::Button { id: id.clone(), on });
                picker.press(
                    at,
                    PickerTouch::Used {
                        button: Some(id),
                        mouse: true,
                    },
                );
            }
            if let Some(pop) = button
                .ancestor(gtk::Popover::static_type())
                .and_downcast::<gtk::Popover>()
            {
                pop.popdown()
            }
        });
        Some(button)
    }

    pub(super) fn pointer_scene(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) -> Rc<Cell<Option<Drawn>>> {
        // Keyboard and accessibility activation have no pointer sequence.
        let down = Rc::new(Cell::new(None));
        let tap = gtk::GestureClick::new();
        tap.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        let start = down.clone();
        tap.connect_pressed(move |_, _, _, _| start.set(weak.upgrade().and_then(|p| p.drawn())));
        let cancel = down.clone();
        tap.connect_cancel(move |_, _| cancel.set(None));
        let end = down.clone();
        tap.connect_released(move |_, _, _, _| {
            let end = end.clone();
            glib::idle_add_local_once(move || end.set(None));
        });
        widget.add_controller(tap);
        down
    }
}

fn paint_button(button: &gtk::Button, scene: &PickerScene, data: &PickerButton) {
    let line = bar();
    if data.checked == Some(true) {
        line.append(&gtk::Image::from_icon_name("object-select-symbolic"));
    } else if let Some(icon) = &data.symbol {
        line.append(&gtk::Image::from_icon_name(icon));
    }
    let narrow = in_footer(scene, &data.id);
    let title = label(if scene.format_button.as_ref() == Some(&data.id) {
        &scene.format
    } else if narrow {
        data.short.as_deref().unwrap_or(&data.label)
    } else {
        &data.label
    });
    if (narrow && scene.main.as_ref() != Some(&data.id)) || scene.format_button.as_ref() == Some(&data.id) {
        title.set_wrap(false);
        title.set_ellipsize(pango::EllipsizeMode::End);
    }
    title.set_hexpand(true);
    line.append(&title);
    if let Some(key) = data.keys.first()
        && scene.format_button.as_ref() != Some(&data.id)
    {
        let key = gtk::Label::new(Some(&keys::shown(key)));
        if !narrow {
            key.add_css_class("dim-label");
        }
        key.add_css_class("caption");
        line.append(&key);
    }
    button.set_child(Some(&line));
    button.update_property(&[gtk::accessible::Property::Label(&data.label)]);
    button.set_tooltip_text(
        data.off
            .as_deref()
            .or(data.description.as_deref())
            .or(Some(&data.label)),
    );
    // A grey command can still be reached to read why, so a screen reader is told that it is off.
    button.update_state(&[gtk::accessible::State::Disabled(data.off.is_some())]);
    // The check mark is a picture.
    match data.checked {
        Some(on) => button.update_state(&[gtk::accessible::State::Checked(if on {
            gtk::AccessibleTristate::True
        } else {
            gtk::AccessibleTristate::False
        })]),
        None => button.reset_state(gtk::AccessibleState::Checked),
    }
    if data.off.is_some() {
        button.add_css_class("dim-label");
    } else {
        button.remove_css_class("dim-label");
    }
}

pub(super) fn column() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED)
}
pub(super) fn bar() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED)
}
pub(super) fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}
pub(super) fn label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .build()
}
pub(super) fn heading(text: &str) -> gtk::Label {
    let title = label(text);
    title.add_css_class("heading");
    title.set_accessible_role(gtk::AccessibleRole::Heading);
    title
}

fn in_footer(scene: &PickerScene, id: &String) -> bool {
    scene.footer.contains(id) || scene.main.as_ref() == Some(id)
}

pub(super) fn same_buttons<'a>(
    old: &PickerScene,
    scene: &PickerScene,
    mut ids: impl Iterator<Item = &'a String>,
) -> bool {
    ids.all(|id| {
        in_footer(old, id) == in_footer(scene, id)
            && (old.main.as_ref() == Some(id)) == (scene.main.as_ref() == Some(id))
            && (scene.format_button.as_ref() != Some(id) || old.format == scene.format)
            && old.buttons.iter().find(|b| &b.id == id) == scene.buttons.iter().find(|b| &b.id == id)
    })
}

pub(super) fn same_menu(old: &PickerScene, scene: &PickerScene, groups: &[PickerButtonGroup]) -> bool {
    same_buttons(old, scene, groups.iter().flat_map(|g| &g.buttons))
}

pub(super) fn row_menu(scene: &PickerScene, index: usize) -> Option<&PickerRowMenuPlace> {
    scene.row_menus.iter().find(|menu| menu.rows.contains(&index))
}

fn cited<'a>(scene: &'a PickerScene, row: &Row) -> Option<&'a str> {
    scene
        .citation
        .as_ref()?
        .references
        .iter()
        .find(|item| item.added && item.item == row.id)
        .map(|item| item.note.as_deref().unwrap_or_default())
}

fn headers(scene: &PickerScene) -> impl Iterator<Item = impl PartialEq + '_> {
    scene
        .sections
        .iter()
        .map(|s| (s.rows.len(), s.heading, s.kind, &s.title, &s.word, &s.more))
}

/// The library, the hint and the count above the results, and whether a search runs.
fn info(scene: &PickerScene) -> ([Option<&str>; 3], bool) {
    let library = scene.library.as_deref().filter(|_| scene.panel.is_none());
    (
        [library, scene.hint.as_deref(), scene.count.as_deref()],
        scene.searching,
    )
}

// A closest match can follow a no-match card. The empty panel replaces only a bare list.
fn inline_empty(scene: &PickerScene) -> Option<&PickerNothing> {
    scene
        .empty
        .as_ref()
        .filter(|_| scene.panel.is_none() && scene.sections.iter().any(|s| !s.rows.is_empty()))
}

fn inline_info(scene: &PickerScene) -> Option<([Option<&str>; 3], bool)> {
    (!scene.sections.iter().any(|s| s.heading && !s.rows.is_empty()) && info(scene) != ([None; 3], false))
        .then(|| info(scene))
}

fn row_header(scene: &PickerScene, mut index: usize) -> Option<gtk::Box> {
    let mut first = true;
    for section in scene.sections.iter().filter(|s| !s.rows.is_empty()) {
        if index == 0 && section.heading {
            let line = bar();
            line.set_margin_end(design::GAP_GROUP);
            let title = section_header(section.title.as_deref().or(section.word.as_deref())?);
            title.set_hexpand(true);
            title.set_ellipsize(pango::EllipsizeMode::End);
            line.append(&title);
            if first {
                heading_info(&line, scene);
            }
            if let Some(more) = &section.more {
                line.append(&label(more));
            }
            return Some(line);
        }
        index = index.checked_sub(section.rows.len())?;
        first &= !section.heading;
    }
    None
}

fn heading_info(line: &gtk::Box, scene: &PickerScene) {
    let (texts, searching) = info(scene);
    for text in texts.into_iter().flatten() {
        let caption = label(text);
        caption.add_css_class("caption");
        caption.add_css_class("dim-label");
        line.append(&caption);
    }
    if searching {
        line.append(&gtk::Spinner::builder().spinning(true).build());
    }
}

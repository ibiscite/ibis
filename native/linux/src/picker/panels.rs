//! Panels replace the list. Peek stands beside it.
use super::*;
use ibis_core::contract::citation::{CitationForm, Locator};
use ibis_core::contract::picker::{PickerDetailControl, PickerLocator};

pub(super) enum DetailOrigin {
    Citation(String),
    Control(glib::WeakRef<gtk::Widget>),
}

pub(super) fn row_popup(row: &gtk::ListBoxRow, x: f64, y: f64) {
    if let Some(pop) = row.last_child().and_downcast::<gtk::Popover>() {
        pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pop.popup();
    }
}

impl Picker {
    pub(super) fn remember_detail_origin(&self, scene: &PickerScene, old: Option<&PickerScene>) {
        let Some(old) = old.filter(|old| old.opening == scene.opening) else {
            self.detail_origin.take();
            return;
        };
        if matches!(scene.panel, Some(PickerPanel::Details { .. }))
            && !matches!(old.panel, Some(PickerPanel::Details { .. }))
        {
            let origin = if let Some(id) = self.focused_citation(old) {
                Some(DetailOrigin::Citation(id.into()))
            } else {
                self.search.root().and_then(|root| root.focus()).map(|focus| {
                    let control = focus
                        .ancestor(gtk::Popover::static_type())
                        .and_then(|popover| popover.parent())
                        .unwrap_or(focus);
                    DetailOrigin::Control(control.downgrade())
                })
            };
            self.detail_origin.replace(origin);
        }
    }

    pub(super) fn draw_panel(self: &Rc<Self>, scene: &PickerScene, old: Option<&PickerScene>) {
        let panel = scene.panel.as_ref();
        let previous = old.and_then(|s| s.panel.as_ref());
        let formats = format_menu(panel);
        let was_formats = format_menu(previous);
        let page = self.list.parent().and_downcast::<gtk::Box>().unwrap();
        let card = self.shelf_home.first_child().and_downcast::<gtk::Box>();
        let editor = card
            .as_ref()
            .filter(|_| matches!(panel, Some(PickerPanel::Details { .. })));
        let host = if formats {
            &self.format_page
        } else {
            editor.unwrap_or(&page)
        };
        let parent = self.panel.parent().and_downcast::<gtk::Box>();
        if parent.as_ref() != Some(host) {
            if let Some(parent) = parent {
                parent.remove(&self.panel);
            }
            if formats || editor.is_some() {
                host.prepend(&self.panel);
            } else {
                host.insert_child_after(&self.panel, Some(&self.list));
            }
        }
        // The chosen shelf becomes the editor, with the live quotation below it.
        self.fields.set_visible(editor.is_none());
        self.shelf_home.set_visible(!formats);
        self.shelf_home.set_vexpand(editor.is_some());
        if let Some(card) = card.as_ref() {
            card.set_vexpand(editor.is_some());
        }
        let beside = !formats && scene.peek.is_some();
        let has_rows = scene.sections.iter().any(|s| !s.rows.is_empty());
        let replacing = panel.is_some() || !has_rows && scene.empty.is_some();
        let results = !replacing && (has_rows || scene.searching || scene.citation.is_none());
        self.list.set_visible(results);
        self.panel.set_visible(replacing);
        self.format_page.set_visible(formats);
        page.set_visible(editor.is_none() && (replacing || beside || results));
        let paper_host = if formats { &self.format_page } else { &page };
        if let Some(parent) = self.paper.parent().and_downcast::<gtk::Box>()
            && &parent != paper_host
        {
            parent.remove(&self.paper);
            paper_host.append(&self.paper);
        }
        if formats != was_formats {
            self.paper.set_child(gtk::Widget::NONE);
        }
        if !formats {
            self.paper.set_visible(beside);
            if beside {
                self.draw_paper(scene, old.filter(|_| !was_formats));
            } else if self.paper.child().is_some() {
                self.paper.set_child(gtk::Widget::NONE);
            }
        }
        if matches!(previous, Some(PickerPanel::Details { .. })) && !matches!(panel, Some(PickerPanel::Details { .. }))
        {
            let origin = self.detail_origin.take();
            if !self.composing.get() {
                let control = match (panel, origin) {
                    (None, Some(DetailOrigin::Citation(id))) => scene
                        .citation
                        .as_ref()
                        .and_then(|line| line.references.iter().position(|item| item.id == id))
                        .and_then(|index| self.citation_chip(index)),
                    (None, Some(DetailOrigin::Control(control))) => control.upgrade(),
                    _ => None,
                };
                if !control.is_some_and(|control| control.is_mapped() && control.grab_focus()) {
                    self.search.grab_focus_without_selecting();
                }
            }
        }
        if !replacing {
            if self.panel.child().is_some() {
                self.panel.set_child(gtk::Widget::NONE);
            }
            return;
        }
        if panel.is_none()
            && let Some(nothing) = &scene.empty
        {
            if let Some(old) = old
                && previous.is_none()
                && old.sections.iter().all(|s| s.rows.is_empty())
                && old.empty == scene.empty
                && reply::same_buttons(old, scene, nothing.buttons.iter())
            {
                return;
            }
            let body = state_card(&nothing.title);
            if let Some(detail) = &nothing.detail {
                body.append(&label(detail));
            }
            let line = bar();
            self.actions(scene, &line, &nothing.buttons);
            if line.first_child().is_some() {
                body.append(&line);
            }
            self.panel.set_child(Some(&body));
            return;
        }
        let body = match panel {
            Some(PickerPanel::Menu {
                title,
                about,
                groups,
                marked,
                preview,
                ..
            }) => {
                let mut bibliography = None;
                let mut lines: Vec<_> = about.iter().filter(|_| !formats).cloned().collect();
                if let Some(preview) = preview
                    && let (Some(sample), Some(citation)) = (&preview.sample, &preview.citation)
                {
                    if let Some(mark) = &sample.note_mark {
                        lines.push(format!(
                            "{}{mark}{}\n{mark} {}",
                            sample.before, sample.after, citation.text
                        ));
                    } else {
                        lines.push(format!("{} {}{}", sample.before, citation.text, sample.after));
                    }
                    if let Some(entry) = &preview.entry {
                        lines.push(sample.heading.clone().unwrap_or_else(|| entry.label.clone()));
                        let shown = rows::display_markup(&entry.display, &entry.text)
                            .unwrap_or_else(|| glib::markup_escape_text(&entry.text).into());
                        bibliography = Some((shown, sample.hanging_indent));
                    }
                }
                let description = lines.join("\n");
                let (description, bibliography) = if formats {
                    self.draw_format_sample(&description, bibliography);
                    (about.clone().unwrap_or_default(), None)
                } else {
                    (description, bibliography)
                };
                if let Some(old) = old
                    && let Some(PickerPanel::Menu {
                        title: old_title,
                        groups: old_groups,
                        marked: old_marked,
                        ..
                    }) = previous
                    && let Some(body) = contents(&self.panel)
                {
                    if title != old_title {
                        body.first_child().and_downcast::<gtk::Label>().unwrap().set_text(title);
                    }
                    {
                        let detail = body
                            .first_child()
                            .unwrap()
                            .next_sibling()
                            .and_downcast::<gtk::Label>()
                            .unwrap();
                        detail.set_text(&description);
                        detail.set_visible(!description.is_empty());
                        let entry = detail.next_sibling().and_downcast::<gtk::TextView>().unwrap();
                        show_entry(&entry, bibliography);
                    }
                    if old_groups != groups || marked != old_marked || !reply::same_menu(old, scene, groups) {
                        let menu = body.last_child().and_downcast::<gtk::Box>().unwrap();
                        self.groups(&menu, scene, groups, None, marked.as_deref(), Some(old));
                    }
                    return;
                }
                let body = panel_box();
                body.append(&heading(title));
                let detail = label(&description);
                detail.add_css_class("dim-label");
                detail.set_visible(!description.is_empty());
                body.append(&detail);
                let entry = sample_entry();
                show_entry(&entry, bibliography);
                body.append(&entry);
                let menu = column();
                self.groups(&menu, scene, groups, None, marked.as_deref(), None);
                body.append(&menu);
                body
            }
            Some(PickerPanel::Details {
                reference,
                forms,
                locators,
                close,
                ..
            }) => {
                if let Some(item) = scene.citation.as_ref().and_then(|c| c.references.get(*reference)) {
                    // Keep the IM context, selection and caret in the native editor on echoes.
                    if let Some(old) = old
                        && let Some(PickerPanel::Details {
                            reference: i,
                            forms: previous,
                            locators: old_locators,
                            ..
                        }) = &old.panel
                        && old
                            .citation
                            .as_ref()
                            .and_then(|c| c.references.get(*i))
                            .is_some_and(|r| r.id == item.id)
                        && let Some(editor) = contents(&self.panel)
                    {
                        let title = editor.first_child().and_downcast::<gtk::Label>().unwrap();
                        if title.text() != item.label {
                            title.set_text(&item.label);
                        }
                        if !old_locators
                            .iter()
                            .map(|l| (l.term, &l.name))
                            .eq(locators.iter().map(|l| (l.term, &l.name)))
                            && let Some(rows) = title.next_sibling().and_downcast::<gtk::ListBox>()
                            && let Some(kind) = rows.row_at_index(0).and_downcast::<adw::ComboRow>()
                            && let Some(locator) = rows.row_at_index(1).and_downcast::<adw::EntryRow>()
                        {
                            self.assigning.set(true);
                            set_locators(&kind, &locator, item, locators);
                            self.assigning.set(false);
                        }
                        if previous != forms
                            && let Some(form) = title
                                .next_sibling()
                                .and_downcast::<gtk::ListBox>()
                                .and_then(|rows| rows.last_child())
                                .and_downcast::<adw::ComboRow>()
                        {
                            self.assigning.set(true);
                            self.set_forms(&form, item, forms);
                            self.assigning.set(false);
                        }
                        self.close_button(&editor, scene, close, Some(old));
                        return;
                    }
                    let body = panel_box();
                    let locator = self.details(&body, item, forms, locators);
                    self.close_button(&body, scene, close, None);
                    self.panel.set_child(Some(&body));
                    if let Some(viewport) = self.panel.child().and_downcast::<gtk::Viewport>() {
                        viewport.set_scroll_to_focus(true);
                    }
                    if !self.composing.get() {
                        locator.grab_focus();
                    }
                    return;
                }
                panel_box()
            }
            Some(PickerPanel::Ask {
                title,
                text,
                sends,
                changes,
                buttons,
            }) => {
                if let Some(old) = old
                    && let Some(PickerPanel::Ask {
                        title: old_title,
                        text: old_text,
                        sends: old_sends,
                        changes: old_changes,
                        buttons: old_buttons,
                    }) = previous
                    && title == old_title
                    && text == old_text
                    && sends == old_sends
                    && changes == old_changes
                    && buttons == old_buttons
                    && reply::same_buttons(old, scene, buttons.iter())
                {
                    return;
                }
                let body = state_card(title);
                body.set_spacing(design::GAP_GROUP);
                for paragraph in text {
                    body.append(&selectable(paragraph, false));
                }
                if let Some(exact) = sends {
                    body.append(&selectable(exact, true));
                }
                if let Some(change) = changes {
                    body.append(&heading(&change.file));
                    body.append(&label(&change.summary));
                    if change.diff.is_empty() {
                        for entry in &change.entries {
                            body.append(&heading(&entry.display_key));
                            for field in &entry.fields {
                                body.append(&label(&joined([&field.field, &field.comparison], "  ")));
                            }
                        }
                    } else {
                        body.append(&selectable(&change.diff, true));
                    }
                }
                let line = bar();
                self.actions(scene, &line, buttons);
                body.append(&line);
                body
            }
            None => return,
        };
        self.panel.set_child(Some(&body));
    }

    fn draw_format_sample(&self, description: &str, bibliography: Option<(String, bool)>) {
        self.paper
            .set_visible(!description.is_empty() || bibliography.is_some());
        let body = contents(&self.paper).unwrap_or_else(|| {
            let body = panel_box();
            body.append(&label(""));
            body.append(&sample_entry());
            self.paper.set_child(Some(&body));
            body
        });
        let detail = body.first_child().and_downcast::<gtk::Label>().unwrap();
        detail.set_text(description);
        detail.set_visible(!description.is_empty());
        let entry = body.last_child().and_downcast::<gtk::TextView>().unwrap();
        show_entry(&entry, bibliography);
    }

    pub(super) fn close_button(
        self: &Rc<Self>,
        body: &gtk::Box,
        scene: &PickerScene,
        id: &String,
        old: Option<&PickerScene>,
    ) {
        let Some(last) = body.last_child() else { return };
        let after = if last.is::<gtk::Button>() {
            last.prev_sibling()
        } else {
            Some(last)
        };
        let button = self.place_button(body, after.as_ref(), scene, id, None, old);
        if let Some(button) = &button {
            button.set_halign(gtk::Align::End);
        }
        let tail = button.map(|b| b.upcast()).or(after);
        if let Some(extra) = tail.and_then(|w| w.next_sibling()) {
            body.remove(&extra);
        }
    }

    fn groups(
        self: &Rc<Self>,
        menu: &gtk::Box,
        scene: &PickerScene,
        groups: &[PickerButtonGroup],
        on: Option<PickerSpot>,
        marked: Option<&str>,
        old: Option<&PickerScene>,
    ) {
        menu.set_spacing(0);
        // Keep focused buttons parented even when a menu is filtered or reordered.
        let mut next = menu.first_child();
        let mut last: Option<gtk::Widget> = None;
        for group in groups {
            if let Some(text) = &group.label {
                let title = next.clone().and_downcast::<gtk::Label>().unwrap_or_else(|| {
                    let title = heading(text);
                    title.set_css_classes(&["caption-heading", "dim-label", "ibis-menu-heading"]);
                    menu.insert_child_after(&title, last.as_ref());
                    title
                });
                if title.text() != *text {
                    title.set_text(text);
                }
                next = title.next_sibling();
                last = Some(title.upcast());
            }
            for id in &group.buttons {
                let Some(button) = self.place_button(menu, last.as_ref(), scene, id, on, old) else {
                    continue;
                };
                button.add_css_class("flat");
                button.add_css_class("ibis-menu-item");
                if Some(id.as_str()) == marked {
                    if !button.has_css_class("accent") {
                        button.add_css_class("accent");
                        button.update_state(&[gtk::accessible::State::Selected(Some(true))]);
                        button.add_tick_callback(|button, _| {
                            if let Some(scroll) = button
                                .ancestor(gtk::ScrolledWindow::static_type())
                                .and_downcast::<gtk::ScrolledWindow>()
                                && let Some(bounds) = button.compute_bounds(&scroll)
                                && button.has_css_class("accent")
                            {
                                let adjustment = scroll.vadjustment();
                                let top = adjustment.value() + f64::from(bounds.y());
                                adjustment.clamp_page(top, top + f64::from(bounds.height()));
                            }
                            glib::ControlFlow::Break
                        });
                    }
                } else if button.has_css_class("accent") {
                    button.remove_css_class("accent");
                    button.update_state(&[gtk::accessible::State::Selected(Some(false))]);
                }
                next = button.next_sibling();
                last = Some(button.upcast());
            }
        }
        while let Some(extra) = next {
            next = extra.next_sibling();
            menu.remove(&extra);
        }
    }

    pub(super) fn menu(
        self: &Rc<Self>,
        scene: &PickerScene,
        groups: &[PickerButtonGroup],
        on: PickerSpot,
    ) -> gtk::Popover {
        let menu = column();
        self.groups(&menu, scene, groups, Some(on), None, None);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&menu)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .max_content_height(self.list.height().max(280))
            .build();
        let pop = gtk::Popover::builder().child(&scroll).has_arrow(false).build();
        let weak = Rc::downgrade(self);
        pop.connect_map(move |_| {
            if let Some(picker) = weak.upgrade() {
                picker.row_menu_open.set(true);
            }
        });
        let weak = Rc::downgrade(self);
        pop.connect_unmap(move |_| {
            if let Some(picker) = weak.upgrade() {
                picker.row_menu_open.set(false);
            }
        });
        pop
    }

    pub(super) fn row_menu(
        self: &Rc<Self>,
        scene: &PickerScene,
        row: &gtk::ListBoxRow,
        groups: &[PickerButtonGroup],
        on: PickerSpot,
    ) {
        let pop = self.menu(scene, groups, on);
        // Rows are not focusable. Restore the typing position after using their menu.
        let weak = Rc::downgrade(self);
        pop.connect_closed(move |_| {
            if let Some(picker) = weak.upgrade()
                && picker.list.is_mapped()
                && !picker.composing.get()
            {
                picker.search.grab_focus_without_selecting();
            }
        });
        row.connect_map(move |row| pop.set_parent(row));
        row.connect_unmap(|row| {
            if let Some(pop) = row.last_child().and_downcast::<gtk::Popover>() {
                pop.popdown();
                pop.unparent();
            }
        });
        let right = gtk::GestureClick::new();
        right.set_button(3);
        right.connect_pressed(glib::clone!(
            #[weak]
            row,
            move |_, _, x, y| row_popup(&row, x, y)
        ));
        row.add_controller(right);
        let hold = gtk::GestureLongPress::new();
        hold.set_propagation_phase(gtk::PropagationPhase::Capture);
        hold.connect_pressed(glib::clone!(
            #[weak]
            row,
            move |gesture, x, y| {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                row_popup(&row, x, y)
            }
        ));
        row.add_controller(hold);
    }

    fn set_forms(&self, form: &adw::ComboRow, entry: &PickerReference, choices: &[CitationForm]) {
        let names = self.forms.borrow();
        let forms: Vec<_> = choices
            .iter()
            .filter_map(|choice| names.iter().find(|f| f.form == *choice))
            .collect();
        let names: Vec<_> = forms.iter().map(|option| option.name.as_str()).collect();
        form.set_model(Some(&gtk::StringList::new(&names)));
        let current = entry.details.form.unwrap_or_default();
        form.set_selected(forms.iter().position(|option| option.form == current).unwrap_or(0) as u32);
        form.set_visible(names.len() > 1);
    }

    fn details(
        self: &Rc<Self>,
        fields: &gtk::Box,
        entry: &PickerReference,
        choices: &[CitationForm],
        locators: &[PickerLocator],
    ) -> adw::EntryRow {
        fields.append(&heading(&entry.label));
        let rows = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let kind = adw::ComboRow::builder()
            .title(word("citation-details-locator-type"))
            .build();
        let locator = adw::EntryRow::new();
        set_locators(&kind, &locator, entry, locators);
        rows.append(&kind);
        if let Some(value) = &entry.details.locator {
            locator.set_text(&value.value);
        }
        rows.append(&locator);
        let before = adw::EntryRow::builder()
            .title(word("citation-details-prefix"))
            .text(entry.details.prefix.as_deref().unwrap_or_default())
            .tooltip_text(word("picker-native-before-example"))
            .build();
        rows.append(&before);
        let after = adw::EntryRow::builder()
            .title(word("citation-details-suffix"))
            .text(entry.details.suffix.as_deref().unwrap_or_default())
            .tooltip_text(word("picker-native-after-example"))
            .build();
        rows.append(&after);
        let form = adw::ComboRow::builder().title(word("citation-details-form")).build();
        self.set_forms(&form, entry, choices);
        rows.append(&form);
        fields.append(&rows);
        self.bind_detail_tabs(&rows);

        // A reply for a previous keystroke can still be on screen. Name
        // exactly the field that changed so the engine can merge this edit.
        let weak = Rc::downgrade(self);
        let changed = Rc::new(glib::clone!(
            #[weak]
            locator,
            #[weak]
            before,
            #[weak]
            after,
            #[weak]
            kind,
            #[weak]
            form,
            move |control: PickerDetailControl| {
                let Some(picker) = weak.upgrade() else { return };
                if picker.composing.get() || picker.assigning.get() || locator.root().is_none() {
                    return;
                }
                let drawn = picker.scene.borrow();
                let Some(scene) = drawn.as_deref() else { return };
                let Some(PickerPanel::Details {
                    reference,
                    forms,
                    locators,
                    ..
                }) = &scene.panel
                else {
                    return;
                };
                let Some(item) = scene.citation.as_ref().and_then(|c| c.references.get(*reference)) else {
                    return;
                };
                let selected = locators.get(kind.selected() as usize);
                let locator_kind = selected.map_or(item.locator_kind, |option| option.term);
                let mut details = item.details.clone();
                let value = |field: &adw::EntryRow| {
                    let text = field.text();
                    (!text.is_empty()).then(|| text.into())
                };
                match control {
                    PickerDetailControl::LocatorKind => {
                        let Some(option) = selected else { return };
                        locator.set_title(&option.name);
                        if let Some(page) = &mut details.locator {
                            page.term = locator_kind;
                        }
                    }
                    PickerDetailControl::LocatorValue => {
                        details.locator = value(&locator).map(|value| Locator {
                            term: locator_kind,
                            value,
                        });
                    }
                    PickerDetailControl::Prefix => details.prefix = value(&before),
                    PickerDetailControl::Suffix => details.suffix = value(&after),
                    PickerDetailControl::ShowAs => {
                        let names = picker.forms.borrow();
                        let Some(choice) = forms
                            .iter()
                            .filter(|choice| names.iter().any(|f| &f.form == *choice))
                            .nth(form.selected() as usize)
                        else {
                            return;
                        };
                        details.form = (*choice != CitationForm::Normal).then_some(*choice);
                    }
                }
                picker.press(
                    Drawn::new(scene, &picker),
                    PickerTouch::Details {
                        reference: *reference,
                        control,
                        locator_kind,
                        details,
                    },
                );
            }
        ));
        for (field, control) in [
            (&locator, PickerDetailControl::LocatorValue),
            (&before, PickerDetailControl::Prefix),
            (&after, PickerDetailControl::Suffix),
        ] {
            self.watch_preedit(field);
            let changed = changed.clone();
            field.connect_changed(move |_| changed(control));
        }
        let choose = changed.clone();
        kind.connect_selected_notify(move |_| choose(PickerDetailControl::LocatorKind));
        form.connect_selected_notify(move |_| changed(PickerDetailControl::ShowAs));
        locator
    }

    fn bind_detail_tabs(self: &Rc<Self>, rows: &gtk::ListBox) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let picker = Rc::downgrade(self);
        keys.connect_key_pressed(glib::clone!(
            #[weak]
            rows,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, mods| {
                use PickerDetailControl::*;
                use glib::Propagation::{Proceed, Stop};
                let Some(picker) = picker.upgrade() else { return Proceed };
                let mods = mods & gtk::accelerator_get_default_mod_mask();
                if picker.composing.get()
                    || !matches!(key, gdk::Key::Tab | gdk::Key::ISO_Left_Tab)
                    || !(mods - gdk::ModifierType::SHIFT_MASK).is_empty()
                    || rows
                        .root()
                        .and_then(|root| root.focus())
                        .is_some_and(|w| w.ancestor(gtk::Popover::static_type()).is_some())
                {
                    return Proceed;
                }
                let scene = picker.scene.borrow();
                let Some(PickerPanel::Details { tab_order, .. }) = scene.as_deref().and_then(|s| s.panel.as_ref())
                else {
                    return Proceed;
                };
                let Some(current) = rows.focus_child() else {
                    return Proceed;
                };
                let mut controls = tab_order
                    .iter()
                    .filter_map(|control| {
                        rows.row_at_index(match control {
                            LocatorKind => 0,
                            LocatorValue => 1,
                            Prefix => 2,
                            Suffix => 3,
                            ShowAs => 4,
                        })
                    })
                    .filter(|row| row.is_visible() && row.is_sensitive());
                let mut next = || {
                    if mods.is_empty() {
                        controls.next()
                    } else {
                        controls.next_back()
                    }
                };
                while let Some(row) = next() {
                    if row.upcast_ref::<gtk::Widget>() == &current {
                        let Some(target) = next() else { return Proceed };
                        target.grab_focus();
                        return Stop;
                    }
                }
                Proceed
            }
        ));
        rows.add_controller(keys);
    }
}

fn set_locators(kind: &adw::ComboRow, locator: &adw::EntryRow, item: &PickerReference, locators: &[PickerLocator]) {
    let names: Vec<_> = locators.iter().map(|l| l.name.as_str()).collect();
    kind.set_model(Some(&gtk::StringList::new(&names)));
    kind.set_sensitive(!names.is_empty());
    let selected = locators
        .iter()
        .position(|l| l.term == item.locator_kind)
        .unwrap_or_default();
    kind.set_selected(selected as u32);
    locator.set_title(names.get(selected).copied().unwrap_or_default());
}

fn state_card(title: &str) -> gtk::Box {
    let body = panel_box();
    body.add_css_class("card");
    body.add_css_class("ibis-state-card");
    body.set_valign(gtk::Align::Start);
    body.append(&heading(title));
    body
}

fn selectable(text: &str, monospace: bool) -> gtk::Label {
    let line = label(text);
    line.set_selectable(true);
    if monospace {
        line.add_css_class("monospace");
    }
    line
}

pub(super) fn panel_box() -> gtk::Box {
    let body = column();
    body.set_margin_start(layout_tokens::PICKER_INSET as i32);
    body.set_margin_end(layout_tokens::PICKER_INSET as i32);
    body.set_margin_top(design::GAP_GROUP);
    body.set_margin_bottom(design::GAP_GROUP);
    body
}

pub(super) fn contents(scroll: &gtk::ScrolledWindow) -> Option<gtk::Box> {
    scroll.child().and_downcast::<gtk::Viewport>()?.child().and_downcast()
}

pub(super) fn format_menu(panel: Option<&PickerPanel>) -> bool {
    matches!(panel, Some(PickerPanel::Menu { title, .. }) if title == &word("picker-format-label"))
}

fn sample_entry() -> gtk::TextView {
    gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .editable(false)
        .cursor_visible(false)
        .focusable(false)
        .css_classes(["dim-label", "ibis-sample-entry"])
        .build()
}

// A negative paragraph indent in Pango leaves the first line flush and
// indents wrapped lines at the leading edge, including for RTL text.
fn show_entry(view: &gtk::TextView, bibliography: Option<(String, bool)>) {
    view.set_visible(bibliography.is_some());
    let (markup, hanging) = bibliography.unwrap_or_default();
    view.set_indent(if hanging {
        -(design::ICON_LEAD + design::GAP_RELATED)
    } else {
        0
    });
    let buffer = view.buffer();
    buffer.set_text("");
    buffer.insert_markup(&mut buffer.start_iter(), &markup);
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn changing_the_sample_style_clears_the_hanging_indent() {
    let entry = gtk::TextView::new();
    let text = "An invented shoreline and its tides";
    show_entry(&entry, Some((text.into(), true)));
    assert!(entry.indent() < 0);
    show_entry(&entry, Some((text.into(), false)));
    assert_eq!(entry.indent(), 0);
    show_entry(&entry, None);
    assert!(!entry.is_visible());
    assert_eq!(entry.buffer().char_count(), 0);
}

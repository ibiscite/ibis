//! Panels replace the list except for Paper, which opens alongside it.
use super::*;
use ibis_core::contract::citation::{CitationForm, Locator};

impl Picker {
    pub(super) fn draw_panel(self: &Rc<Self>, scene: &PickerScene, old: Option<&PickerScene>) {
        let panel = scene.panel.as_ref();
        let beside = matches!(panel, Some(PickerPanel::Paper { .. }));
        let empty = scene.sections.iter().all(|s| s.rows.is_empty()) && scene.empty.is_some();
        let replacing = (!beside && panel.is_some()) || empty;
        self.list.set_visible(!replacing);
        self.panel.set_visible(replacing);
        self.paper.set_visible(beside);
        self.paper.set_child(gtk::Widget::NONE);
        let body = column();
        body.set_margin_start(layout_tokens::PICKER_INSET as i32);
        body.set_margin_end(layout_tokens::PICKER_INSET as i32);
        if (panel.is_none() || beside)
            && empty
            && let Some(nothing) = &scene.empty
        {
            body.append(&heading(&nothing.title));
            if let Some(detail) = &nothing.detail {
                body.append(&label(detail));
            }
            let line = bar();
            self.actions(scene, &line, &nothing.buttons);
            body.append(&line);
        }
        match panel {
            Some(PickerPanel::Menu {
                title,
                about,
                groups,
                marked,
            }) => {
                body.append(&heading(title));
                if let Some(text) = about {
                    body.append(&label(text));
                }
                let menu = self.groups(scene, groups, None, marked.as_deref());
                body.append(&menu);
            }
            Some(PickerPanel::Details {
                reference,
                forms,
                close,
            }) => {
                if let Some(item) = scene.citation.as_ref().and_then(|c| c.references.get(*reference)) {
                    // Keep the IM context, selection and caret in the native editor on echoes.
                    if let Some(old) = old
                        && old.opening == scene.opening
                        && let Some(PickerPanel::Details {
                            reference: i,
                            forms: previous,
                            ..
                        }) = &old.panel
                        && previous == forms
                        && old
                            .citation
                            .as_ref()
                            .and_then(|c| c.references.get(*i))
                            .is_some_and(|r| r.id == item.id)
                        && let Some(editor) = self
                            .panel
                            .child()
                            .and_downcast::<gtk::Viewport>()
                            .and_then(|v| v.child())
                            .and_downcast::<gtk::Box>()
                    {
                        if let Some(button) = editor.last_child().and_downcast::<gtk::Button>() {
                            editor.remove(&button);
                        }
                        if let Some(button) = self.button(scene, close, None) {
                            editor.append(&button);
                        }
                        return;
                    }
                    let locator = self.details(&body, item, forms);
                    if let Some(button) = self.button(scene, close, None) {
                        body.append(&button);
                    }
                    self.panel.set_child(Some(&body));
                    if !self.composing.get() {
                        locator.grab_focus();
                    }
                    return;
                }
            }
            Some(PickerPanel::Paper { paper, close, .. }) => {
                let card = column();
                if let Some(button) = self.button(scene, close, None) {
                    card.append(&button);
                }
                self.paper(&card, paper);
                self.paper.set_child(Some(&card));
            }
            Some(PickerPanel::Ask {
                title,
                text,
                sends,
                changes,
                buttons,
            }) => {
                body.append(&heading(title));
                for paragraph in text {
                    body.append(&label(paragraph));
                }
                if let Some(exact) = sends {
                    let text = label(exact);
                    text.set_selectable(true);
                    text.add_css_class("monospace");
                    body.append(&text);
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
                        let diff = label(&change.diff);
                        diff.add_css_class("monospace");
                        diff.set_selectable(true);
                        body.append(&diff);
                    }
                }
                let line = bar();
                self.actions(scene, &line, buttons);
                body.append(&line);
            }
            None => {}
        }
        self.panel.set_child(Some(&body));
        if old.is_some_and(|old| matches!(old.panel, Some(PickerPanel::Details { .. }))) && !self.composing.get() {
            self.search.grab_focus_without_selecting();
        }
    }

    fn groups(
        self: &Rc<Self>,
        scene: &PickerScene,
        groups: &[PickerButtonGroup],
        on: Option<PickerSpot>,
        marked: Option<&str>,
    ) -> gtk::Box {
        let menu = column();
        for group in groups {
            if let Some(text) = &group.label {
                menu.append(&heading(text));
            }
            for id in &group.buttons {
                if let Some(button) = self.button(scene, id, on) {
                    button.add_css_class("flat");
                    button.add_css_class("ibis-menu-item");
                    if Some(id.as_str()) == marked {
                        button.add_css_class("accent");
                        button.update_state(&[gtk::accessible::State::Selected(Some(true))]);
                        button.connect_map(|button| {
                            if let Some(scroll) = button
                                .ancestor(gtk::ScrolledWindow::static_type())
                                .and_downcast::<gtk::ScrolledWindow>()
                            {
                                let adjustment = scroll.vadjustment();
                                if let Some(bounds) = button.compute_bounds(&scroll) {
                                    let top = adjustment.value() + f64::from(bounds.y());
                                    adjustment.clamp_page(top, top + f64::from(bounds.height()));
                                }
                            }
                        });
                    }
                    menu.append(&button);
                }
            }
        }
        menu
    }

    pub(super) fn menu(
        self: &Rc<Self>,
        scene: &PickerScene,
        groups: &[PickerButtonGroup],
        on: PickerSpot,
    ) -> gtk::Popover {
        let menu = self.groups(scene, groups, Some(on), None);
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
        let show = Rc::new(glib::clone!(
            #[weak]
            row,
            move |x: f64, y: f64| {
                if pop.parent().is_none() {
                    pop.set_parent(&row);
                }
                pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
                pop.popup();
            }
        ));
        row.connect_unmap(|row| {
            if let Some(pop) = row.last_child().and_downcast::<gtk::Popover>() {
                pop.popdown();
                pop.unparent();
            }
        });
        let right = gtk::GestureClick::new();
        right.set_button(3);
        let open = show.clone();
        right.connect_pressed(move |_, _, x, y| open(x, y));
        row.add_controller(right);
        let hold = gtk::GestureLongPress::new();
        hold.set_propagation_phase(gtk::PropagationPhase::Capture);
        hold.connect_pressed(move |gesture, x, y| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            show(x, y)
        });
        row.add_controller(hold);
    }

    fn details(self: &Rc<Self>, fields: &gtk::Box, entry: &PickerReference, choices: &[CitationForm]) -> adw::EntryRow {
        let locators = self.locators.borrow();
        let names = self.forms.borrow();
        let forms: Vec<_> = choices
            .iter()
            .filter_map(|choice| names.iter().find(|f| f.form == *choice))
            .collect();
        fields.append(&heading(&entry.label));
        let rows = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let locator_names: Vec<_> = locators.iter().map(|option| option.name.as_str()).collect();
        let kind = adw::ComboRow::builder()
            .title(word("citation-details-locator-type"))
            .model(&gtk::StringList::new(&locator_names))
            .build();
        let kinds = locators.iter().position(|option| option.term == entry.locator_kind);
        kind.set_selected(kinds.unwrap_or(0) as u32);
        rows.append(&kind);
        let name = locator_names.get(kind.selected() as usize).copied().unwrap_or("");
        let locator = adw::EntryRow::builder().title(name).build();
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
        let names: Vec<_> = forms.iter().map(|option| option.name.as_str()).collect();
        let form = adw::ComboRow::builder()
            .title(word("citation-details-form"))
            .model(&gtk::StringList::new(&names))
            .build();
        let current = entry.details.form.unwrap_or_default();
        form.set_selected(forms.iter().position(|option| option.form == current).unwrap_or(0) as u32);
        // Always in the list: the other fields read it, so without it their changes would be lost.
        form.set_visible(names.len() > 1);
        rows.append(&form);
        fields.append(&rows);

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
            move || {
                let Some(picker) = weak.upgrade() else { return };
                if picker.composing.get() || locator.root().is_none() {
                    return;
                }
                let drawn = picker.scene.borrow();
                let Some(scene) = drawn.as_deref() else { return };
                let Some(PickerPanel::Details { reference, forms, .. }) = &scene.panel else {
                    return;
                };
                let Some(item) = scene.citation.as_ref().and_then(|c| c.references.get(*reference)) else {
                    return;
                };
                let mut details = item.details.clone();
                if let Some(term) = picker.locators.borrow().get(kind.selected() as usize) {
                    locator.set_title(&term.name);
                    details.locator = (!locator.text().is_empty()).then(|| Locator {
                        term: term.term,
                        value: locator.text().into(),
                    });
                }
                details.prefix = (!before.text().is_empty()).then(|| before.text().into());
                details.suffix = (!after.text().is_empty()).then(|| after.text().into());
                if let Some(choice) = forms
                    .iter()
                    .filter(|choice| picker.forms.borrow().iter().any(|f| &f.form == *choice))
                    .nth(form.selected() as usize)
                {
                    details.form = (*choice != CitationForm::Normal).then_some(*choice);
                }
                picker.press(
                    scene.into(),
                    PickerTouch::Details {
                        reference: *reference,
                        details,
                    },
                );
            }
        ));
        for field in [&locator, &before, &after] {
            self.watch_preedit(field);
            let changed = changed.clone();
            field.connect_changed(move |_| changed());
        }
        let choose = changed.clone();
        kind.connect_selected_notify(move |_| choose());
        form.connect_selected_notify(move |_| changed());
        locator
    }
}

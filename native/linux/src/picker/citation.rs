//! The citation being built: its references and the editor of each.

use super::*;

// The viewport already follows focus. If the list moves the same adjustment too,
// quick arrow presses can scroll past the focused row. Keep GTK's page step for PgUp/PgDn.
fn follow_focus(list: &gtk::ListBox) {
    if let Some(scroll) = list.adjustment() {
        let pages = gtk::Adjustment::default();
        scroll
            .bind_property("page-increment", &pages, "page-increment")
            .sync_create()
            .build();
        list.set_adjustment(Some(&pages));
    }
}

pub(super) fn current_occurrence(entries: &[PickerEntry], opened: &PickerEditTarget) -> Option<PickerEditTarget> {
    let occurrence = opened.occurrence?;
    entries
        .iter()
        .map(|row| &row.edit_target)
        .find(|target| target.item == opened.item && target.occurrence == Some(occurrence))
        .cloned()
}

impl Picker {
    pub(super) fn citation_clicked(self: &Rc<Self>) {
        // The shelf is a disclosure: a second click folds the references away again.
        if self.close_details() {
            return;
        }
        let shelf = self.shelf.borrow().clone();
        match shelf {
            Some(PickerShelf::Edit { target }) => self.enqueue(Input::EditReference {
                target,
                in_context: true,
            }),
            Some(PickerShelf::References {}) => self.show_references(0),
            None => {}
        }
    }

    pub(super) fn update_citation(self: &Rc<Self>, entries: Vec<PickerEntry>) {
        let previous = self.entries.replace(entries);
        if self.references_shown.get() && previous != *self.entries.borrow() {
            let index = restored_selection(&previous, &self.entries.borrow(), self.details_selection.get());
            // A late search reply refreshes the targets, but rebuilding the list would take
            // focus from the field. Rebuild with the new targets when the popover closes.
            if self.details_popover.borrow().is_some() {
                self.details_selection.set(index);
            } else {
                self.show_references(index);
            }
        }
    }

    /// The citation's references under the raised shelf. Already open, the list is rebuilt in place, so a
    /// move or removal shows at once and the shelf stays where it is.
    pub(super) fn show_references(self: &Rc<Self>, selection: usize) {
        let entries = self.entries.borrow();
        if entries.is_empty() {
            drop(entries);
            self.close_details();
            return;
        }
        let list = details::references(
            &entries,
            self.repeat_reference.borrow().as_deref(),
            self.show_item_type.get(),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |target| picker.enqueue(Input::EditReference {
                    target,
                    in_context: true
                })
            ),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |intent| picker.enqueue(Input::Edit(intent))
            ),
        );
        self.details_selection.set(selection);
        drop(entries);
        let open = self.details_open.borrow().clone().and_downcast::<gtk::ScrolledWindow>();
        match open {
            Some(scroller) if self.references_shown.get() => scroller.set_child(Some(&list)),
            _ => self.open_details(&list),
        }
        follow_focus(&list);
        self.references_shown.set(true);
        list.connect_row_selected(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, row| {
                if let Some(row) = row {
                    picker.details_selection.set(row.index() as usize);
                }
            }
        ));
        if let Some(row) = list.row_at_index(selection as i32) {
            list.select_row(Some(&row));
            row.grab_focus();
        }
    }

    pub(super) fn dismiss_citation_popover(&self) -> bool {
        let Some(popover) = self.details_popover.borrow().clone() else {
            return false;
        };
        popover.popdown();
        true
    }

    pub(super) fn close_details(&self) -> bool {
        self.references_shown.set(false);
        let dismissed = self.dismiss_citation_popover();
        let Some(child) = self.details_open.take() else {
            return dismissed;
        };
        self.details_item.take();
        self.update_footer();
        self.details_page.remove(&child);
        self.details_header.remove(&self.details_button);
        self.shelf_home.append(&self.details_button);
        self.result_stack.set_visible_child_name("results");
        self.shelf_chevron.set_icon_name(Some("pan-down-symbolic"));
        self.details_button
            .update_state(&[gtk::accessible::State::Expanded(Some(false))]);
        if !self.closed.get() && self.search.is_mapped() {
            self.search.grab_focus_without_selecting();
        }
        true
    }

    fn open_details(self: &Rc<Self>, child: &impl IsA<gtk::Widget>) {
        self.close_peek();
        self.close_details();
        self.references_shown.set(false);
        // Its key can come before the first preview, which fills the citation in once it is here.
        if self.palette.borrow().is_none() && !self.practice.get() && !self.format.is_open() {
            self.details_button.set_visible(true);
        }
        if !self.details_button.is_mapped() {
            return;
        }
        let scroller = gtk::ScrolledWindow::builder()
            .child(child)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .vexpand(true)
            .margin_start(crate::layout_tokens::PICKER_INSET as i32)
            .margin_end(crate::layout_tokens::PICKER_INSET as i32)
            .build();
        self.shelf_home.remove(&self.details_button);
        self.details_header.prepend(&self.details_button);
        self.details_page.append(&scroller);
        self.result_stack.set_visible_child_name("details");
        self.shelf_chevron.set_icon_name(Some("pan-up-symbolic"));
        // Screen readers hear the shelf as a disclosure, open or closed.
        self.details_button
            .update_state(&[gtk::accessible::State::Expanded(Some(true))]);
        self.details_open.replace(Some(scroller.upcast()));
        self.update_footer();
    }

    pub(super) fn open_editor(
        self: &Rc<Self>,
        target: &PickerEditTarget,
        in_context: bool,
        examples: Option<&ibis_core::contract::FormDetails>,
    ) {
        let entries = self.entries.borrow();
        let Some(entry) = entries.iter().find(|entry| &entry.edit_target == target) else {
            return;
        };
        let forms = self.forms.borrow();
        let offered = self.offered_forms.borrow();
        let choices: Vec<_> = forms
            .iter()
            .filter(|option| {
                offered.contains(&option.form)
                    && (option.form == entry.details.form.unwrap_or_default()
                        || examples.is_some_and(|examples| {
                            examples.forms.iter().any(|example| {
                                example.form == option.form
                                    && example.reason.is_none()
                                    && example.example.as_ref().is_some_and(|text| !text.is_empty())
                            })
                        }))
            })
            .collect();
        // Only an explicit acceptance sends the popover's draft. GTK dismisses it on Escape.
        let draft = Rc::new(RefCell::new(None));
        let opened = target.clone();
        let apply = glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[strong]
            draft,
            #[upgrade_or]
            false,
            move || {
                picker.close_details();
                if !in_context {
                    return true;
                }
                // Late results can change both the revision and index before the first edit.
                let Some(target) = current_occurrence(&picker.entries.borrow(), &opened) else {
                    return false;
                };
                if let Some(details) = draft.take() {
                    picker.enqueue(Input::Edit(PickerIntent::Details {
                        target,
                        details,
                        keep_search: None,
                    }));
                }
                true
            }
        );
        let (editor, locator) = details::editor(
            entry,
            &self.locators.borrow(),
            &choices,
            &self.details_tab_order.borrow(),
            glib::clone!(
                #[strong]
                apply,
                move || {
                    apply();
                }
            ),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |intent| match intent {
                    PickerIntent::Details { details, .. } if in_context => {
                        draft.replace(Some(details));
                    }
                    intent => picker.enqueue(Input::Edit(intent)),
                }
            ),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                #[strong]
                apply,
                move || {
                    if !in_context || apply() {
                        picker.submit(None, DeliveryVariant::Primary);
                    }
                }
            ),
        );
        if let Some(occurrence) = entry.edit_target.occurrence.filter(|_| entries.len() == 1) {
            let actions = adw::WrapBox::builder()
                .child_spacing(design::GAP_RELATED)
                .line_spacing(design::GAP_RELATED)
                .build();
            if let Some(label) = self.repeat_reference.borrow().as_deref() {
                let repeat = gtk::Button::with_label(label);
                repeat.connect_clicked(glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    #[strong]
                    apply,
                    move |_| {
                        if apply() {
                            picker.enqueue(Input::Edit(PickerIntent::Repeat { occurrence }));
                        }
                    }
                ));
                actions.append(&repeat);
            }
            let item = entry.row.id.clone();
            let remove = gtk::Button::with_label(&word("key-remove-from-citation"));
            remove.connect_clicked(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| {
                    picker.close_details();
                    picker.enqueue(Input::Edit(PickerIntent::Remove {
                        item: item.clone(),
                        occurrence: Some(occurrence),
                    }));
                }
            ));
            actions.append(&remove);
            editor.append(&actions);
        }
        if in_context {
            self.show_citation_popover(&editor, &entry.row.id, apply);
        } else {
            self.open_details(&editor);
            self.details_item.replace(Some(entry.row.id.clone()));
        }
        locator.grab_focus();
        locator.set_position(-1);
    }

    fn show_citation_popover(
        self: &Rc<Self>,
        editor: &gtk::Box,
        item: &ItemRef,
        apply: impl Fn() -> bool + Clone + 'static,
    ) {
        self.dismiss_citation_popover();
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
        actions.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label(&word("writing-cancel"));
        let done = gtk::Button::with_label(&word("picker-apply"));
        done.add_css_class("suggested-action");
        actions.append(&cancel);
        actions.append(&done);
        editor.append(&actions);
        let scroll = gtk::ScrolledWindow::builder()
            .child(editor)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_width(320)
            .max_content_height(420)
            .propagate_natural_height(true)
            .build();
        let popover = gtk::Popover::builder().child(&scroll).build();
        popover.set_parent(&self.details_button);
        // Keep a stable parent if the list redraws, but point to the chosen occurrence.
        let row = self
            .search
            .root()
            .and_then(|root| root.focus())
            .and_downcast::<gtk::ListBoxRow>();
        if let Some(bounds) = row.as_ref().and_then(|row| row.compute_bounds(&self.details_button)) {
            popover.set_pointing_to(Some(&gdk::Rectangle::new(
                bounds.x() as i32,
                bounds.y() as i32,
                bounds.width() as i32,
                bounds.height() as i32,
            )));
        }
        popover.update_property(&[gtk::accessible::Property::Label(&word("picker-edit-citation"))]);
        cancel.connect_clicked(glib::clone!(
            #[weak]
            popover,
            move |_| popover.popdown()
        ));
        done.connect_clicked(glib::clone!(
            #[strong]
            apply,
            move |_| {
                apply();
            }
        ));
        let item = item.clone();
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, code, modifiers| picker.citation_popover_key(key, code, modifiers, &item, &apply)
        ));
        keys.connect_key_released(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, _, code, _| {
                if picker.held_key.get() == Some(code) {
                    picker.held_key.set(None);
                }
            }
        ));
        popover.add_controller(keys);
        popover.connect_closed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |popover| {
                popover.unparent();
                if picker.details_popover.borrow().as_ref() != Some(popover) {
                    return;
                }
                picker.details_popover.take();
                picker
                    .details_button
                    .update_state(&[gtk::accessible::State::Expanded(Some(picker.references_shown.get()))]);
                if picker.references_shown.get() {
                    picker.show_references(picker.details_selection.get());
                } else if !picker.closed.get() && picker.search.is_mapped() {
                    picker.search.grab_focus_without_selecting();
                }
            }
        ));
        self.details_popover.replace(Some(popover.clone()));
        self.details_button
            .update_state(&[gtk::accessible::State::Expanded(Some(true))]);
        popover.popup();
    }
}

#[cfg(test)]
#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn rapid_citation_navigation_keeps_the_focused_row_visible() {
    let list = gtk::ListBox::new();
    for _ in 0..12 {
        list.append(&gtk::ListBoxRow::builder().height_request(54).build());
    }
    let view = gtk::ScrolledWindow::builder().child(&list).build();
    let window = gtk::Window::builder().child(&view).default_height(116).build();
    follow_focus(&list);
    window.present();
    let context = glib::MainContext::default();
    let until = Instant::now() + Duration::from_secs(2);
    while view.height() == 0 && Instant::now() < until {
        context.iteration(false);
    }

    // Move through several rows before GTK can draw the next frame.
    for index in 0..=5 {
        list.row_at_index(index).unwrap().grab_focus();
    }
    context.block_on(glib::timeout_future(Duration::from_millis(500)));
    let row = list.row_at_index(5).unwrap();
    let bounds = row.compute_bounds(&view).unwrap();
    assert!(row.has_focus());
    assert!(bounds.y() >= 0. && bounds.y() + bounds.height() <= view.height() as f32);
    window.destroy();
}

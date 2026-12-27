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

impl Picker {
    pub(super) fn citation_clicked(self: &Rc<Self>) {
        // The shelf is a disclosure: a second click folds the references away again.
        if self.close_details() {
            return;
        }
        let shelf = self.shelf.borrow().clone();
        match shelf {
            Some(PickerShelf::Edit { target }) => self.enqueue(Input::EditReference(target)),
            Some(PickerShelf::References {}) => self.show_references(0),
            None => {}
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
                move |target| picker.enqueue(Input::EditReference(target))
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

    pub(super) fn close_details(&self) -> bool {
        let Some(child) = self.details_open.take() else {
            return false;
        };
        self.references_shown.set(false);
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

    pub(super) fn open_editor(self: &Rc<Self>, index: usize, examples: Option<&ibis_core::contract::FormDetails>) {
        let entries = self.entries.borrow();
        let Some(entry) = entries.iter().find(|entry| entry.edit_target.index == index) else {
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
        let (editor, locator) = details::editor(
            entry,
            &self.locators.borrow(),
            &choices,
            &self.details_tab_order.borrow(),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move || {
                    picker.close_details();
                }
            ),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |intent| picker.enqueue(Input::Edit(intent))
            ),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move || picker.submit(None, DeliveryVariant::Primary)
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
                    move |_| {
                        picker.close_details();
                        picker.enqueue(Input::Edit(PickerIntent::Repeat { occurrence }));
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
        self.open_details(&editor);
        self.details_item.replace(Some(entry.row.id.clone()));
        locator.grab_focus();
        locator.set_position(-1);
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

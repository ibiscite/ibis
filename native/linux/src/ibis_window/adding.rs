//! What to add: pasted text, files or a folder. The engine answers with a card.
use super::*;
use ibis_core::contract::home::HomeLibraryChange;

impl Home {
    pub(super) fn intake_inputs(self: &Rc<Self>) {
        let drop = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
        let weak = Rc::downgrade(self);
        drop.connect_drop(move |_, value, _, _| {
            if let (Some(home), Ok(text)) = (weak.upgrade(), value.get::<String>())
                && !home.busy.get()
                && home.section.get() == HomeSection::Library
            {
                home.queue_files(HomeLibraryChange::ReadIntake { paths: vec![], text });
                return true;
            }
            false
        });
        self.window.add_controller(drop);
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, state| {
            if key == gdk::Key::v
                && state.contains(gdk::ModifierType::CONTROL_MASK)
                && let Some(home) = weak.upgrade()
                && home.section.get() == HomeSection::Library
                && !home.busy.get()
                && !GtkWindowExt::focus(&home.window).is_some_and(|f| f.is::<gtk::Text>() || f.is::<gtk::TextView>())
            {
                let source = home.library.source_generation.get();
                glib::spawn_future_local(async move {
                    let clip = home.window.clipboard();
                    if let Ok(value) = clip
                        .read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT)
                        .await
                        && let Ok(files) = value.get::<gdk::FileList>()
                        && source == home.library.source_generation.get()
                    {
                        home.import_paths(files.files().into_iter().filter_map(crate::local_path).collect());
                    } else if let Ok(Some(text)) = clip.read_text_future().await
                        && source == home.library.source_generation.get()
                    {
                        home.queue_files(HomeLibraryChange::ReadIntake {
                            paths: vec![],
                            text: text.into(),
                        });
                    }
                });
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.window.add_controller(keys);
    }

    pub(super) fn intake_dialog(self: &Rc<Self>) {
        let model = self.model.borrow();
        let Some(model) = model.as_ref() else { return };
        let dialog = adw::Dialog::builder()
            .title(&word("home-add-reference"))
            .content_width(712)
            .content_height(480)
            .build();
        let view = adw::ToolbarView::new();
        let header = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .show_end_title_buttons(false)
            .build();
        let cancel = button(&word("home-cancel"), false);
        cancel.connect_clicked(glib::clone!(
            #[weak(rename_to=home)]
            self,
            #[weak]
            dialog,
            move |_| {
                // The same button stops a long read, then closes the review.
                if !home.busy.get() {
                    dialog.close();
                } else if let Some(stop) = home.cancel_job.take() {
                    let _ = stop.send(());
                }
            }
        ));
        header.pack_start(&cancel);
        let save = button(&word("intake-review"), true);
        let apply_box = buttons();
        apply_box.append(&save);
        header.pack_end(&apply_box);
        view.add_top_bar(&header);
        let page = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        // While a job runs the review can't close, and only Cancel answers.
        for part in [page.upcast_ref::<gtk::Widget>(), apply_box.upcast_ref()] {
            dialog
                .bind_property("can-close", part, "sensitive")
                .sync_create()
                .build();
        }
        let error = sheet_body(&view, &page);
        let weak = dialog.downgrade();
        let apply = move |home: &Rc<Home>, change| {
            if let Some(dialog) = weak.upgrade() {
                home.save_from(dialog, error.clone(), HomeWork::LibraryChange { change });
            }
        };
        if let Some(current) = self.overview.borrow().as_ref() {
            header.set_title_widget(Some(&adw::WindowTitle::new(&word("home-add-reference"), &current.name)));
        }
        let input_page = adw::PreferencesPage::new();
        let group = adw::PreferencesGroup::new();
        input_page.add(&group);
        page.append(&input_page);
        let input = editor();
        input.update_property(&[gtk::accessible::Property::Label(&word("home-reference-input"))]);
        group.set_title(&word("home-reference-input"));
        group.add(&framed(&input, 160));
        let paths = Rc::new(RefCell::new(vec![]));
        let line = buttons();
        let names = dim("");
        let set = glib::clone!(
            #[strong]
            paths,
            #[weak]
            save,
            #[weak]
            names,
            move |files: Vec<String>| {
                names.set_text(&files.iter().map(|file| file_name(file)).collect::<Vec<_>>().join(", "));
                paths.replace(files);
                save.set_sensitive(true);
            }
        );
        if let Some(prompt) = self.import_label() {
            let choose = button(&prompt, false);
            let extensions = model.library_import_extensions.clone();
            let set = set.clone();
            self.on_click(&choose, move |home| home.pick_files(&prompt, &extensions, set.clone()));
            line.append(&choose);
        }
        let folder = button(&word("intake-folder"), false);
        self.on_click(&folder, move |home| {
            let set = set.clone();
            gtk::FileDialog::new().select_folder(Some(&home.window), gio::Cancellable::NONE, move |picked| {
                if let Some(path) = picked.ok().and_then(crate::local_path) {
                    set(vec![path]);
                }
            });
        });
        line.append(&folder);
        group.add(&line);
        group.add(&names);
        save.set_sensitive(false);
        input.buffer().connect_changed(glib::clone!(
            #[weak]
            save,
            #[strong]
            paths,
            move |b| save.set_sensitive(
                !paths.borrow().is_empty() || !b.text(&b.start_iter(), &b.end_iter(), false).trim().is_empty()
            )
        ));
        dialog.set_focus(Some(&input));
        self.on_click(&save, move |home| {
            apply(
                home,
                HomeLibraryChange::ReadIntake {
                    paths: paths.borrow().clone(),
                    text: Self::text(&input),
                },
            )
        });
        dialog.set_child(Some(&view));
        let owner = Rc::downgrade(self);
        dialog.connect_closed(move |dialog| {
            if let Some(home) = owner.upgrade() {
                let closed = home.library.intake.borrow_mut().take_if(|held| held == dialog);
                if closed.is_some() && !home.busy.get() {
                    home.resume_files();
                }
            }
        });
        self.library.intake.replace(Some(dialog.clone()));
        dialog.present(Some(&self.window));
    }
}

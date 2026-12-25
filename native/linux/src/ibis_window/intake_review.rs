//! A single native dialog for pasted references and the batch review.
use super::*;
use ibis_core::contract::home::{HomeLibraryChange, IntakeReview, IntakeState};

impl Home {
    pub(super) fn intake_inputs(self: &Rc<Self>) {
        let drop = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
        let weak = Rc::downgrade(self);
        drop.connect_drop(move |_, value, _, _| {
            if let (Some(home), Ok(text)) = (weak.upgrade(), value.get::<String>())
                && !home.busy.get()
                && home.section.get() == HomeSection::Library
            {
                home.change_library(HomeLibraryChange::ReadIntake { paths: vec![], text });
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
                glib::spawn_future_local(async move {
                    let clip = home.window.clipboard();
                    if let Ok(value) = clip
                        .read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT)
                        .await
                        && let Ok(files) = value.get::<gdk::FileList>()
                    {
                        home.import_paths(files.files().into_iter().filter_map(library::local_path).collect());
                    } else if let Ok(Some(text)) = clip.read_text_future().await {
                        home.change_library(HomeLibraryChange::ReadIntake {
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

    pub(super) fn intake_dialog(self: &Rc<Self>, review: Option<IntakeReview>) {
        let model = self.model.borrow();
        let Some(model) = model.as_ref() else { return };
        let words = &model.words;
        let dialog = adw::Dialog::builder()
            .title(&words.add_reference)
            .content_width(600)
            .content_height(540)
            .build();
        let view = adw::ToolbarView::new();
        let header = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .show_end_title_buttons(false)
            .build();
        let cancel = button(&words.cancel, false);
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
        let save = button(review.as_ref().map_or(&words.review_intake, |r| &r.save), true);
        let apply_box = buttons();
        apply_box.append(&save);
        header.pack_end(&apply_box);
        view.add_top_bar(&header);
        let page = adw::PreferencesPage::new();
        // While a job runs the review can't close, and only Cancel answers.
        for part in [page.upcast_ref::<gtk::Widget>(), apply_box.upcast_ref()] {
            dialog
                .bind_property("can-close", part, "sensitive")
                .sync_create()
                .build();
        }
        let group = adw::PreferencesGroup::new();
        page.add(&group);
        let error = sheet_body(&view, &page);
        let weak = dialog.downgrade();
        let apply = move |home: &Rc<Home>, change| {
            if let Some(dialog) = weak.upgrade() {
                home.save_from(dialog, error.clone(), change);
            }
        };
        if let Some(review) = review {
            group.set_description(review.message.as_deref());
            let list = gtk::ListBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .css_classes(["boxed-list"])
                .build();
            let mut controls = vec![];

            for (index, row) in review.rows.into_iter().enumerate() {
                let exp = adw::ExpanderRow::builder()
                    .use_markup(false)
                    .title(&row.title)
                    .subtitle(&row.reason)
                    .build();
                list.append(&exp);
                if let Some(item) = row.existing {
                    let open = button(&words.open_reference, false);
                    open.set_valign(gtk::Align::Center);
                    open.connect_clicked(glib::clone!(
                        #[weak(rename_to=home)]
                        self,
                        #[weak]
                        dialog,
                        move |_| {
                            dialog.close();
                            home.run(HomeWork::OpenReference { item: item.clone() });
                        }
                    ));
                    exp.add_suffix(&open);
                }
                let check = gtk::CheckButton::new();
                check.update_property(&[gtk::accessible::Property::Label(&row.title)]);
                exp.add_prefix(&check);
                check.set_sensitive(row.state != IntakeState::Blocked);
                check.set_active(row.state == IntakeState::Selected);
                let title = row.title_prompt.map(|prompt| {
                    let title = adw::EntryRow::builder().title(prompt).build();
                    exp.add_row(&title);
                    title
                });
                // Built when they are first shown: a review can list 1,000 works.
                exp.set_enable_expansion(title.is_some() || !row.details.is_empty());
                let details = RefCell::new(row.details);
                let show = move |exp: &adw::ExpanderRow| {
                    if exp.is_expanded() {
                        for detail in details.take() {
                            exp.add_row(
                                &adw::ActionRow::builder()
                                    .use_markup(false)
                                    .title(detail.label)
                                    .subtitle(detail.value)
                                    .build(),
                            );
                        }
                    }
                };
                exp.connect_expanded_notify(show);
                exp.set_expanded(title.is_some());
                controls.push((index, check, title));
            }
            group.add(&list);
            let revision = review.revision;
            let controls = Rc::new(controls);
            let refresh = {
                let controls = Rc::downgrade(&controls);
                let save = save.downgrade();
                let label = words.review_intake.clone();
                let done = review.save;
                Rc::new(move || {
                    let (Some(controls), Some(save)) = (controls.upgrade(), save.upgrade()) else {
                        return;
                    };
                    let selected = || controls.iter().filter(|(_, check, _)| check.is_active());
                    let pending = selected().any(|(_, _, title)| title.is_some());
                    save.set_label(if pending { &label } else { &done });
                    save.set_sensitive(
                        selected().next().is_some()
                            && selected().all(|(_, _, title)| {
                                title.as_ref().is_none_or(|entry| !entry.text().trim().is_empty())
                            }),
                    );
                })
            };
            for (_, check, title) in controls.iter() {
                let update = refresh.clone();
                check.connect_toggled(move |_| update());
                if let Some(title) = title {
                    let update = refresh.clone();
                    title.connect_changed(move |_| update());
                }
            }
            refresh();
            let rows = controls.clone();
            let picks = Rc::new(move || {
                rows.iter()
                    .filter(|(_, check, _)| check.is_active())
                    .map(|(index, _, _)| *index)
                    .collect::<Vec<_>>()
            });
            if let Some(label) = review.look_up {
                let look_up = button(&label, false);
                let (apply, picks) = (apply.clone(), picks.clone());
                self.on_click(&look_up, move |home| {
                    let picks = picks();
                    apply(home, HomeLibraryChange::LookUpIntake { revision, picks });
                });
                group.set_header_suffix(Some(&look_up));
            }
            self.on_click(&save, move |home| {
                let picks = picks();
                let change = if picks.iter().any(|&i| controls[i].2.is_some()) {
                    let titles = picks
                        .iter()
                        .map(|&i| {
                            controls[i]
                                .2
                                .as_ref()
                                .map(|entry| entry.text().to_string())
                                .unwrap_or_default()
                        })
                        .collect();
                    HomeLibraryChange::ReviewTitles {
                        revision,
                        picks,
                        titles,
                    }
                } else {
                    HomeLibraryChange::SaveIntake { revision, picks }
                };
                apply(home, change);
            });
        } else {
            let input = editor();
            input.update_property(&[gtk::accessible::Property::Label(&words.reference_input)]);
            group.set_title(&words.reference_input);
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
                    names.set_text(&files.join(", "));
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
            let folder = button(&words.choose_folder, false);
            self.on_click(&folder, move |home| {
                let set = set.clone();
                gtk::FileDialog::new().select_folder(Some(&home.window), gio::Cancellable::NONE, move |picked| {
                    if let Some(path) = picked.ok().and_then(library::local_path) {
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
        }
        dialog.set_child(Some(&view));
        dialog.present(Some(&self.window));
    }
}

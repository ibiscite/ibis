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

    pub(super) fn intake_dialog(self: &Rc<Self>, review: Option<IntakeReview>) {
        let model = self.model.borrow();
        let Some(model) = model.as_ref() else { return };
        let words = &model.words;
        let dialog = adw::Dialog::builder()
            .title(&words.add_reference)
            .content_width(712)
            .content_height(480)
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
        let save = button(&words.review_intake, true);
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
                home.save_from(dialog, error.clone(), change);
            }
        };
        if let Some(review) = review {
            let destination = label(&review.save);
            destination.add_css_class("heading");
            page.append(&destination);
            if let Some(message) = &review.message {
                page.append(&label(message));
            }
            let limit = label(&review.limit_message);
            page.append(&limit);
            let revision = review.revision;
            let rows = Rc::new(review.rows);
            let ticks: Rc<Vec<_>> = Rc::new(
                rows.iter()
                    .map(|r| Cell::new(r.state == IntakeState::Selected))
                    .collect(),
            );
            let titles = Rc::new(RefCell::new(rows.iter().map(|r| r.draft.clone()).collect::<Vec<_>>()));
            let picks = {
                let ticks = ticks.clone();
                move || (0..ticks.len()).filter(|&i| ticks[i].get()).collect::<Vec<_>>()
            };
            let refresh = {
                let (rows, titles, picks) = (rows.clone(), titles.clone(), picks.clone());
                let save = save.downgrade();
                let limit = limit.downgrade();
                let pending = words.review_intake.clone();
                let empty = words.add_reference.clone();
                Rc::new(move || {
                    let (Some(save), Some(limit)) = (save.upgrade(), limit.upgrade()) else {
                        return;
                    };
                    let selected = picks();
                    let count: usize = selected.iter().map(|&i| rows[i].weight).sum();
                    let mut missing = selected.iter().filter(|&&i| rows[i].title_prompt.is_some()).peekable();
                    let done = review.save_count.replace("%n", &count.to_string());
                    save.set_label(if count == 0 {
                        &empty
                    } else if missing.peek().is_some() {
                        &pending
                    } else {
                        &done
                    });
                    limit.set_visible(count > review.limit);
                    save.set_sensitive(
                        count > 0 && count <= review.limit && missing.all(|&i| !titles.borrow()[i].trim().is_empty()),
                    );
                })
            };
            refresh();
            let names = gtk::StringList::new(&[]);
            for row in rows.iter() {
                names.append(&row.title);
            }
            let selected = gtk::SingleSelection::new(Some(names));
            let factory = gtk::SignalListItemFactory::new();
            {
                let (rows, selected, refresh) = (rows.clone(), selected.downgrade(), refresh.clone());
                factory.connect_bind(move |_, obj| {
                    let Some(item) = obj.downcast_ref::<gtk::ListItem>() else {
                        return;
                    };
                    let i = item.position() as usize;
                    let row = &rows[i];
                    let line = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
                    if !row.heading.is_empty() {
                        let heading = label(&row.heading);
                        heading.add_css_class("heading");
                        line.append(&heading);
                    }
                    let check = gtk::CheckButton::new();
                    check.update_property(&[gtk::accessible::Property::Label(&row.title)]);
                    check.set_sensitive(row.state != IntakeState::Blocked);
                    check.set_active(ticks[i].get());
                    let (ticks, selected, refresh) = (ticks.clone(), selected.clone(), refresh.clone());
                    check.connect_toggled(move |check| {
                        ticks[i].set(check.is_active());
                        if let Some(selected) = selected.upgrade() {
                            selected.set_selected(i as u32);
                        }
                        refresh();
                    });
                    let paper = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
                    paper.append(&check);
                    let title = label(&row.title);
                    title.set_selectable(false);
                    paper.append(&title);
                    line.append(&paper);
                    if !row.reason.is_empty() {
                        line.append(&dim(&row.reason));
                    }
                    item.set_child(Some(&line));
                });
            }
            let list = gtk::ListView::new(Some(selected.clone()), Some(factory));
            let detail = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
            let scroll = |child: &gtk::Widget| {
                gtk::ScrolledWindow::builder()
                    .vexpand(true)
                    .hscrollbar_policy(gtk::PolicyType::Never)
                    .child(child)
                    .build()
            };
            if rows.len() == 1 {
                let form = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
                form.append(&list);
                form.append(&detail);
                page.append(&scroll(form.upcast_ref()));
            } else {
                let split = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
                split.set_homogeneous(true);
                split.append(&scroll(list.upcast_ref()));
                split.append(&scroll(detail.upcast_ref()));
                page.append(&split);
            }
            let inspect = {
                let (rows, titles) = (rows.clone(), titles.clone());
                let open = words.open_reference.clone();
                let library = words.library.clone();
                let weak = Rc::downgrade(self);
                move |selected: &gtk::SingleSelection| {
                    while let Some(child) = detail.first_child() {
                        detail.remove(&child);
                    }
                    let i = selected.selected() as usize;
                    let Some(row) = rows.get(i) else { return };
                    if let Some(prompt) = &row.title_prompt {
                        let entry = gtk::Entry::builder()
                            .placeholder_text(prompt)
                            .text(&titles.borrow()[i])
                            .build();
                        let (titles, refresh) = (titles.clone(), refresh.clone());
                        entry.connect_changed(move |entry| {
                            titles.borrow_mut()[i] = entry.text().into();
                            refresh();
                        });
                        detail.append(&entry);
                    }
                    for (heading, fields) in [(&library, &row.comparison), (&review.incoming, &row.details)] {
                        if fields.is_empty() {
                            continue;
                        }
                        let group = adw::PreferencesGroup::new();
                        group.set_title(&glib::markup_escape_text(heading));
                        for field in fields {
                            group.add(
                                &adw::ActionRow::builder()
                                    .use_markup(false)
                                    .title(&field.label)
                                    .subtitle(&field.value)
                                    .subtitle_selectable(true)
                                    .build(),
                            );
                        }
                        detail.append(&group);
                    }
                    if let Some(item) = row.existing.clone()
                        && let Some(home) = weak.upgrade()
                    {
                        let button = button(&open, false);
                        home.on_click(&button, move |home| {
                            home.run(HomeWork::OpenReference { item: item.clone() })
                        });
                        detail.append(&button);
                    }
                }
            };
            inspect(&selected);
            selected.connect_selected_notify(inspect);
            if let Some(lookup) = review.look_up {
                let look_up = button(&lookup, false);
                let (apply, picks, titles) = (apply.clone(), picks.clone(), titles.clone());
                self.on_click(&look_up, move |home| {
                    apply(
                        home,
                        HomeLibraryChange::LookUpIntake {
                            titles: titles.borrow().clone(),
                            revision,
                            picks: picks(),
                        },
                    );
                });
                page.insert_child_after(&look_up, Some(&limit));
            }
            self.on_click(&save, move |home| {
                let picks = picks();
                let change = if picks.iter().any(|&i| rows[i].title_prompt.is_some()) {
                    let titles = picks.iter().map(|&i| titles.borrow()[i].clone()).collect();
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
            if let Some(current) = self.overview.borrow().as_ref() {
                header.set_title_widget(Some(&adw::WindowTitle::new(&words.add_reference, &current.name)));
            }
            let input_page = adw::PreferencesPage::new();
            let group = adw::PreferencesGroup::new();
            input_page.add(&group);
            page.append(&input_page);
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
            let folder = button(&words.choose_folder, false);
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
        }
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

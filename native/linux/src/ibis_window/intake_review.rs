//! A single native dialog for pasted references and the batch review.
use super::*;
use ibis_core::contract::home::{HomeLibraryChange, IntakeChoice, IntakeOption, IntakePick, IntakeReview, IntakeState};

struct Choice(gtk::DropDown, Vec<IntakeOption>);
impl Choice {
    fn new(options: Vec<IntakeOption>, name: &str, parent: &gtk::Box) -> Self {
        let menu = gtk::DropDown::from_strings(&options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>());
        if !options.is_empty() {
            menu.update_property(&[gtk::accessible::Property::Label(name)]);
            parent.append(&menu);
        }
        Self(menu, options)
    }
    fn selected(&self) -> Option<IntakeChoice> {
        self.1.get(self.0.selected() as usize).map(|o| o.choice)
    }
}

impl Home {
    pub(super) fn intake_inputs(self: &Rc<Self>) {
        let drop = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
        let weak = Rc::downgrade(self);
        drop.connect_drop(move |_, value, _, _| {
            if let (Some(home), Ok(text)) = (weak.upgrade(), value.get::<String>())
                && !home.busy.get()
                && home.section.get() == HomeSection::Library
            {
                home.change_library(HomeLibraryChange::ReadIntake {
                    target: None,
                    paths: vec![],
                    text,
                });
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
                            target: None,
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
        let weak = dialog.downgrade();
        let apply = move |home: &Rc<Home>, change| {
            if let Some(dialog) = weak.upgrade() {
                dialog.set_can_close(false);
                home.library.saving.replace(Some(dialog));
                home.change_library(change);
            }
        };
        if let Some(review) = review {
            group.set_description(review.message.as_deref());
            let list = gtk::ListBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .css_classes(["boxed-list"])
                .build();
            let mut controls = vec![];
            let count = Rc::new(Cell::new(0usize));
            // A long list starts closed, so it can be looked over.
            let short = review.rows.len() <= 50;
            for (index, row) in review.rows.into_iter().enumerate() {
                let exp = adw::ExpanderRow::builder()
                    .use_markup(false)
                    .title(&row.title)
                    .subtitle(&row.reason)
                    .build();
                list.append(&exp);
                let check = gtk::CheckButton::new();
                check.update_property(&[gtk::accessible::Property::Label(&row.title)]);
                exp.add_prefix(&check);
                match row.state {
                    IntakeState::Unreadable => {
                        check.set_sensitive(false);
                        exp.set_enable_expansion(false);
                        continue;
                    }
                    IntakeState::Selected => {
                        check.set_active(true);
                        count.set(count.get() + 1);
                    }
                    IntakeState::Available => {}
                }
                check.connect_toggled(glib::clone!(
                    #[weak]
                    save,
                    #[strong]
                    count,
                    move |c| {
                        count.set(if c.is_active() {
                            count.get() + 1
                        } else {
                            count.get() - 1
                        });
                        save.set_sensitive(count.get() > 0);
                    }
                ));
                let menus = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
                let choice = Choice::new(row.choices, &row.reason, &menus);
                if menus.first_child().is_some() {
                    exp.add_row(&menus);
                    exp.set_expanded(short);
                }
                // Built when they are first shown: a review can list 1,000 works.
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
                show(&exp);
                exp.connect_expanded_notify(show);
                controls.push((index, check, choice));
            }
            group.add(&list);
            save.set_sensitive(count.get() > 0);
            let revision = review.revision;
            let picks = Rc::new(move || {
                controls
                    .iter()
                    .filter(|(_, check, _)| check.is_active())
                    .map(|(index, _, choice)| IntakePick {
                        index: *index,
                        choice: choice.selected(),
                    })
                    .collect()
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
                apply(home, HomeLibraryChange::SaveIntake { revision, picks });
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
                        target: None,
                        paths: paths.borrow().clone(),
                        text: Self::text(&input),
                    },
                )
            });
        }
        view.set_content(Some(&page));
        dialog.set_child(Some(&view));
        dialog.present(Some(&self.window));
    }
}

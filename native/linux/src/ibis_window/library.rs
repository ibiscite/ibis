//! Native controls for the engine's committed Library view.
use super::*;
use ibis_core::contract::home::{
    HomeLibraryChange, HomeLibraryPdf, HomeLibraryQuery, HomeLibraryRow, HomeLibrarySort, HomeLibraryView,
};

#[derive(Default)]
pub(super) struct Browser {
    pub query: RefCell<HomeLibraryQuery>,
    view: RefCell<Option<HomeLibraryView>>,
    search: RefCell<Option<gtk::SearchEntry>>,
    pub detail: Cell<bool>,
    focus_row: Cell<bool>,
    pub stale: Cell<bool>,
    pub reading: Cell<bool>,
    pub pending: RefCell<Vec<String>>,
    updating_search: Cell<bool>,
}

impl Browser {
    pub fn detach_search(&self) {
        if let Some(search) = self.search.borrow().as_ref()
            && let Some(parent) = search.parent().and_downcast::<gtk::Box>()
        {
            parent.remove(search);
        }
    }
}

pub(super) fn local_path(file: gio::File) -> Option<String> {
    file.path()?.into_os_string().into_string().ok()
}

impl Home {
    pub(super) fn drop_paths(self: &Rc<Self>, paths: Vec<String>) -> bool {
        let Some((imports, documents)) = self.model.borrow().as_ref().map(|model| {
            (
                model.library_import_extensions.clone(),
                model.document_extensions.clone(),
            )
        }) else {
            return false;
        };
        let accepts = |path: &str, extensions: &[String]| {
            PathBuf::from(path).extension().is_some_and(|extension| {
                extensions
                    .iter()
                    .any(|known| extension.eq_ignore_ascii_case(known.as_str()))
            })
        };
        if self.section.get() == HomeSection::Library
            && !paths.is_empty()
            && paths.iter().all(|path| accepts(path, &imports))
        {
            self.import_paths(paths);
            true
        } else if let [path] = paths.as_slice()
            && accepts(path, &documents)
        {
            self.open(path.clone());
            true
        } else {
            false
        }
    }

    fn import_paths(self: &Rc<Self>, paths: Vec<String>) {
        if self.busy.get() {
            self.library.pending.borrow_mut().extend(paths);
        } else {
            self.change_library(HomeLibraryChange::ImportFiles { paths });
        }
    }

    pub(super) fn change_library(self: &Rc<Self>, change: HomeLibraryChange) {
        self.run_in(HomeWork::LibraryChange { change }, HomeSection::Library);
    }

    pub(super) fn read_library(self: &Rc<Self>) {
        if self.busy.replace(true) {
            self.library.stale.set(true);
            return;
        }
        self.library.stale.set(false);
        self.library.reading.set(true);
        let query = self.library.query.borrow().clone();
        let restore_focus = self
            .library
            .search
            .borrow()
            .as_ref()
            .is_some_and(gtk::prelude::WidgetExt::has_focus);
        let home = self.clone();
        let destination = HomeSection::Library;
        glib::spawn_future_local(async move {
            let sent = query.clone();
            let source = home.library_file.borrow().clone();
            let browse = home.library_query();
            home.overview_stale.set(false);
            if home.library_page.borrow().is_none() {
                let page = home.call(|stream| stream.home_library(None, 0, vec![], vec![])).await;
                match page {
                    Ok(page) => {
                        home.library_page
                            .replace(Some((page.revision, home.library_browser(&page))));
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                    Err(error) => home.messages.borrow_mut()[slot(destination)] = Some(problem(&error)),
                }
            }
            let result = home
                .call(move |stream| {
                    let view = stream.home_browse(sent)?;
                    let overview = stream.home_overview(source, browse)?;
                    Ok((view, Some(overview)))
                })
                .await;
            home.library.reading.set(false);
            if query == *home.library.query.borrow() {
                match result {
                    Ok((view, overview)) => {
                        home.library.query.replace(view.query.clone());
                        if let Some(search) = home.library.search.borrow().as_ref()
                            && search.text() != view.query.query
                        {
                            home.library.updating_search.set(true);
                            search.set_text(&view.query.query);
                            home.library.updating_search.set(false);
                        }
                        home.library.view.replace(Some(view));
                        if let Some(overview) = overview {
                            home.overview.replace(Some(overview));
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                    Err(error) => home.messages.borrow_mut()[slot(destination)] = Some(problem(&error)),
                }
            } else {
                home.library.stale.set(true);
            }
            home.end(destination);
            if restore_focus
                && home.section.get() == destination
                && let Some(search) = home.library.search.borrow().as_ref()
                && search.parent().is_some()
            {
                search.grab_focus();
            }
        });
    }

    pub(super) fn library_section(self: &Rc<Self>, model: &HomeModel) {
        let view = self.library.view.borrow();
        let Some(view) = view.as_ref() else {
            if self.library.reading.get() {
                self.page.append(&gtk::Spinner::builder().spinning(true).build());
            }
            return;
        };
        let words = &view.words;
        let query = self.library.query.borrow();
        if self.library.detail.get()
            && let Some(row) = &view.selected
            && query.selected.as_ref() == Some(&row.item)
        {
            let back = button(&words.back, false);
            back.set_halign(gtk::Align::Start);
            self.on_click(&back, |home| {
                home.library.detail.set(false);
                home.library.focus_row.set(true);
                home.render();
            });
            self.page.append(&back);
            self.page.append(&label(&row.title));
            self.page.append(&dim(&[row.author.as_str(), row.year.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")));
            if !row.notes.is_empty() {
                let notes = label(&row.notes);
                notes.set_selectable(true);
                self.page.append(&notes);
            }
            let tools = adw::WrapBox::builder()
                .child_spacing(design::GAP_RELATED)
                .line_spacing(design::GAP_RELATED)
                .build();
            if query.trash {
                let restore = button(&words.restore, true);
                let row = row.clone();
                self.on_click(&restore, move |home| {
                    home.change_library(HomeLibraryChange::Restore {
                        item: row.item.clone(),
                        revision: row.revision.clone(),
                    })
                });
                tools.append(&restore);
            } else {
                let cite = button(&words.cite, true);
                let item = row.item.clone();
                self.on_click(&cite, move |home| {
                    home.run(HomeWork::CopyCitation {
                        items: vec![item.clone()],
                        app: None,
                    })
                });
                tools.append(&cite);
                let edit = button(&words.edit, false);
                let editing = row.clone();
                self.on_click(&edit, move |home| home.edit_library(Some(editing.clone())));
                tools.append(&edit);
                if row.has_pdf {
                    let pdf = button(&words.pdf, false);
                    let item = row.item.clone();
                    self.on_click(&pdf, move |home| {
                        home.run(HomeWork::OpenReference { item: item.clone() })
                    });
                    tools.append(&pdf);
                }
                let choices = view
                    .collections
                    .iter()
                    .filter(|choice| !row.collections.contains(&choice.id))
                    .collect::<Vec<_>>();
                if !choices.is_empty() {
                    let adding = row.clone();
                    let pick = self.dropdown(
                        &words.add_to_collection,
                        std::iter::once((None, words.add_to_collection.as_str())).chain(
                            choices
                                .iter()
                                .map(|choice| (Some(choice.id.clone()), choice.title.as_str())),
                        ),
                        &None,
                        move |home, collection| {
                            if let Some(collection) = collection {
                                home.change_library(HomeLibraryChange::AddToCollection {
                                    item: adding.item.clone(),
                                    revision: adding.revision.clone(),
                                    collection,
                                });
                            }
                        },
                    );
                    tools.append(&pick);
                }
                let trash = button(&words.move_to_trash, false);
                let row = row.clone();
                self.on_click(&trash, move |home| {
                    home.change_library(HomeLibraryChange::Trash {
                        item: row.item.clone(),
                        revision: row.revision.clone(),
                    })
                });
                tools.append(&trash);
            }
            self.page.append(&tools);
            return;
        }

        let search = self
            .library
            .search
            .borrow_mut()
            .get_or_insert_with(|| {
                let entry = gtk::SearchEntry::builder().hexpand(true).build();
                entry.set_text(&query.query);
                let home = Rc::downgrade(self);
                entry.connect_search_changed(move |entry| {
                    if let Some(home) = home.upgrade() {
                        home.filter_library(|query| query.query = entry.text().into());
                    }
                });
                entry
            })
            .clone();
        search.set_placeholder_text(Some(&words.search));
        search.update_property(&[gtk::accessible::Property::Label(&words.search)]);
        self.page.append(&search);

        let tools = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .build();
        let add = button(&words.add, true);
        self.on_click(&add, |home| home.edit_library(None));
        tools.append(&add);
        let import = button(&words.import_files, false);
        let prompt = words.import_files.clone();
        let extensions = model.library_import_extensions.clone();
        self.on_click(&import, move |home| home.choose_import(&prompt, &extensions));
        tools.append(&import);
        let new = button(&words.new_collection, false);
        self.on_click(&new, |home| home.name_library(false));
        tools.append(&new);
        let save = button(&words.save_search, false);
        save.set_sensitive(query.saved_search.is_none());
        self.on_click(&save, |home| home.name_library(true));
        tools.append(&save);
        let trash = gtk::ToggleButton::builder()
            .label(&words.trash)
            .active(query.trash)
            .build();
        let home = Rc::downgrade(self);
        trash.connect_toggled(move |toggle| {
            if let Some(home) = home.upgrade() {
                home.filter_library(|query| query.trash = toggle.is_active());
            }
        });
        tools.append(&trash);
        self.page.append(&tools);

        let filters = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .build();
        filters.append(&self.dropdown(
            &words.collections,
            filter_choices(&words.all, &view.collections),
            &query.collection,
            |home, choice| home.filter_library(|query| query.collection = choice),
        ));
        filters.append(&self.dropdown(
            &words.saved_searches,
            filter_choices(&words.all, &view.saved_searches),
            &query.saved_search,
            |home, choice| {
                home.library.query.borrow_mut().saved_search = choice;
                home.read_library();
            },
        ));
        filters.append(&self.dropdown(
            &words.pdf,
            [
                (None, words.all.as_str()),
                (Some(HomeLibraryPdf::With), words.with_pdf.as_str()),
                (Some(HomeLibraryPdf::Without), words.without_pdf.as_str()),
            ],
            &query.pdf,
            |home, value| home.filter_library(|query| query.pdf = value),
        ));
        let order = [
            (HomeLibrarySort::DateAdded, words.date_added.as_str()),
            (HomeLibrarySort::Title, &words.title),
            (HomeLibrarySort::Author, &words.author),
            (HomeLibrarySort::Year, &words.year),
            (HomeLibrarySort::Relevance, &words.relevance),
        ];
        let active = query.sort.unwrap_or(if query.query.trim().is_empty() {
            HomeLibrarySort::DateAdded
        } else {
            HomeLibrarySort::Relevance
        });
        filters.append(&self.dropdown(&words.sort, order, &active, |home, value| {
            home.filter_library(|query| query.sort = Some(value));
        }));
        self.page.append(&filters);
        self.page.append(&dim(&view.summary));

        let list = gtk::ListBox::builder()
            .css_classes(["boxed-list"])
            .selection_mode(gtk::SelectionMode::Single)
            .build();
        for row in &view.rows {
            let detail = [row.author.as_str(), row.year.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let entry = adw::ActionRow::builder()
                .title(&row.title)
                .subtitle(detail)
                .use_markup(false)
                .activatable(true)
                .build();
            entry.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            list.append(&entry);
            if query.selected.as_ref() == Some(&row.item) {
                list.select_row(Some(&entry));
            }
            let home = Rc::downgrade(self);
            let item = row.item.clone();
            entry.connect_activated(move |_| {
                if let Some(home) = home.upgrade() {
                    home.library.detail.set(true);
                    home.library.query.borrow_mut().selected = Some(item.clone());
                    home.read_library();
                }
            });
        }
        self.page.append(&list);
        if self.library.focus_row.take()
            && let Some(row) = list.selected_row()
        {
            row.grab_focus();
        }
    }

    fn dropdown<'a, T: Clone + PartialEq + 'static>(
        self: &Rc<Self>,
        name: &str,
        options: impl IntoIterator<Item = (T, &'a str)>,
        value: &T,
        changed: impl Fn(&Rc<Self>, T) + 'static,
    ) -> gtk::DropDown {
        let (values, labels): (Vec<_>, Vec<_>) = options.into_iter().unzip();
        let dropdown = gtk::DropDown::from_strings(&labels);
        dropdown.update_property(&[gtk::accessible::Property::Label(name)]);
        if let Some(index) = values.iter().position(|choice| choice == value) {
            dropdown.set_selected(index as u32);
        }
        let home = Rc::downgrade(self);
        dropdown.connect_selected_notify(move |dropdown| {
            if let (Some(home), Some(choice)) = (home.upgrade(), values.get(dropdown.selected() as usize)) {
                changed(&home, choice.clone());
            }
        });
        dropdown
    }

    fn filter_library(self: &Rc<Self>, filter: impl FnOnce(&mut HomeLibraryQuery)) {
        {
            let mut query = self.library.query.borrow_mut();
            let original = query.clone();
            filter(&mut query);
            if *query == original {
                return;
            }
            query.saved_search = None;
        }
        self.library.detail.set(false);
        self.read_library();
    }

    fn choose_import(self: &Rc<Self>, prompt: &str, extensions: &[String]) {
        let filter = gtk::FileFilter::new();
        for extension in extensions {
            filter.add_suffix(extension);
        }
        let dialog = gtk::FileDialog::builder().title(prompt).default_filter(&filter).build();
        let home = Rc::downgrade(self);
        dialog.open_multiple(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            if let (Some(home), Ok(files)) = (home.upgrade(), chosen) {
                let paths = files
                    .iter::<gio::File>()
                    .filter_map(Result::ok)
                    .filter_map(local_path)
                    .collect::<Vec<_>>();
                if !paths.is_empty() {
                    home.import_paths(paths);
                }
            }
        });
    }

    fn name_library(self: &Rc<Self>, search: bool) {
        let view = self.library.view.borrow();
        let Some(view) = view.as_ref() else {
            return;
        };
        let words = &view.words;
        let heading = if search {
            &words.save_search
        } else {
            &words.new_collection
        };
        let dialog = adw::AlertDialog::new(Some(heading), None);
        let name = field(&words.name, "");
        dialog.set_extra_child(Some(&name.0));
        responses(&dialog, &words.save, &words.cancel);
        let home = Rc::downgrade(self);
        dialog.choose(Some(&self.window), gio::Cancellable::NONE, move |response| {
            if response == "save"
                && let Some(home) = home.upgrade()
            {
                let name = name.1.text().into();
                let change = if search {
                    HomeLibraryChange::SaveSearch {
                        name,
                        query: home.library.query.borrow().clone(),
                    }
                } else {
                    HomeLibraryChange::CreateCollection { name }
                };
                home.change_library(change);
            }
        });
    }

    fn edit_library(self: &Rc<Self>, existing: Option<HomeLibraryRow>) {
        let view = self.library.view.borrow();
        let Some(view) = view.as_ref() else {
            return;
        };
        let words = &view.words;
        let dialog = adw::AlertDialog::new(Some(if existing.is_some() { &words.edit } else { &words.add }), None);
        let fields = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        let title = field(&words.title, existing.as_ref().map_or("", |row| &row.title));
        let author = field(&words.author, existing.as_ref().map_or("", |row| &row.author));
        let year = field(&words.year, existing.as_ref().map_or("", |row| &row.year));
        for holder in [&title.0, &author.0, &year.0] {
            fields.append(holder);
        }
        let notes = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .input_purpose(gtk::InputPurpose::FreeForm)
            .input_hints(gtk::InputHints::SPELLCHECK | gtk::InputHints::WORD_COMPLETION)
            .build();
        notes.buffer().set_enable_undo(true);
        notes.buffer().set_text(existing.as_ref().map_or("", |row| &row.notes));
        notes.update_property(&[gtk::accessible::Property::Label(&words.notes)]);
        fields.append(&label(&words.notes));
        fields.append(&framed(&notes, 84));
        dialog.set_extra_child(Some(&fields));
        responses(&dialog, &words.save, &words.cancel);
        dialog.set_response_enabled("save", !title.1.text().trim().is_empty());
        let watch = dialog.downgrade();
        title.1.connect_changed(move |entry| {
            if let Some(dialog) = watch.upgrade() {
                dialog.set_response_enabled("save", !entry.text().trim().is_empty());
            }
        });
        let home = Rc::downgrade(self);
        dialog.choose(Some(&self.window), gio::Cancellable::NONE, move |response| {
            if response == "save"
                && let Some(home) = home.upgrade()
            {
                let (title, author, year, notes) = (
                    title.1.text().into(),
                    author.1.text().into(),
                    year.1.text().into(),
                    Self::text(&notes),
                );
                let change = match &existing {
                    Some(row) => HomeLibraryChange::Edit {
                        item: row.item.clone(),
                        revision: row.revision.clone(),
                        title,
                        author,
                        year,
                        notes,
                    },
                    None => HomeLibraryChange::Add {
                        title,
                        author,
                        year,
                        notes,
                    },
                };
                home.change_library(change);
            }
        });
    }
}

fn filter_choices<'a>(
    all: &'a str,
    choices: &'a [ibis_core::contract::home::HomeLibraryChoice],
) -> impl Iterator<Item = (Option<String>, &'a str)> {
    std::iter::once((None, all)).chain(
        choices
            .iter()
            .map(|choice| (Some(choice.id.clone()), choice.title.as_str())),
    )
}

fn field(name: &str, value: &str) -> (gtk::Box, gtk::Entry) {
    let holder = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
    let entry = gtk::Entry::builder()
        .text(value)
        .input_hints(gtk::InputHints::NO_SPELLCHECK)
        .build();
    let title = label(name);
    title.set_mnemonic_widget(Some(&entry));
    entry.update_property(&[gtk::accessible::Property::Label(name)]);
    holder.append(&title);
    holder.append(&entry);
    (holder, entry)
}

fn responses(dialog: &adw::AlertDialog, save: &str, cancel: &str) {
    dialog.add_response("cancel", cancel);
    dialog.set_close_response("cancel");
    dialog.add_response("save", save);
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));
}

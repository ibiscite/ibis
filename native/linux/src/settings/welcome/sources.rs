//! Discovery leaves out the chosen file. Keep the discovered rows for this visit
//! so a check appears where the person clicked, even inside More Sources.
use super::*;

pub(super) struct Sources {
    pub group: adw::PreferencesGroup,
    current: adw::ActionRow,
    more: adw::ExpanderRow,
    rows: RefCell<Vec<Choice>>,
    pub selected: Cell<bool>,
    pub pending: Cell<bool>,
    discovered: Cell<bool>,
    select: Box<dyn Fn(LibraryChoice)>,
}

struct Choice {
    row: adw::ActionRow,
    icon: gtk::Image,
    id: Option<SettingsLibrarySourceId>,
    file: Option<String>,
    line: String,
    extra: bool,
}

impl Sources {
    pub fn new(title: &str, select: impl Fn(LibraryChoice) + 'static) -> Self {
        let current = adw::ActionRow::builder().use_markup(false).visible(false).build();
        current.add_prefix(&symbol_small("object-select-symbolic"));
        let group = adw::PreferencesGroup::new();
        group.add(&current);
        let more = adw::ExpanderRow::builder()
            .title(title)
            .use_markup(false)
            .visible(false)
            .build();
        Self {
            group,
            current,
            more,
            rows: RefCell::default(),
            selected: Cell::default(),
            pending: Cell::default(),
            discovered: Cell::default(),
            select: Box::new(select),
        }
    }

    pub fn refresh(&self) {
        self.discovered.set(false);
    }

    pub fn saved(&self, view: &Rc<Welcome>, state: &SettingsResult) {
        use SettingsLibrarySourceId::*;
        let library = state.libraries.first();
        self.selected.set(library.is_some());
        if let Some(sheet) = &state.library_sources
            && !self.discovered.replace(true)
        {
            let previous = self.rows.take();
            if !previous.is_empty() {
                self.group.remove(&self.more);
            }
            for choice in previous {
                if choice.extra {
                    self.more.remove(&choice.row);
                } else {
                    self.group.remove(&choice.row);
                }
            }
            self.more.set_expanded(false);
            let spec = &view.declaration.onboarding;
            let found = state.found_libraries.as_deref().unwrap_or_default();
            let first = sheet.sources.iter().filter(|source| source.first).count();
            let limit = spec.found_limit.saturating_sub(first);
            let unmatched = library.is_some_and(|saved| match &saved.file {
                Some(file) => !found.iter().take(limit).any(|item| item.file == *file),
                None => !sheet.sources.iter().any(|source| source.id == Zotero),
            });
            let limit = limit.saturating_sub(usize::from(unmatched));
            let offer = |source: &ibis_core::contract::settings::SettingsLibrarySource| {
                let id = source.id;
                let extra = spec.secondary_sources.contains(&id);
                let row = self.choice(source_icon(id), &source.label, &source.line, Some(id), None, extra);
                let ask = glib::clone!(
                    #[weak]
                    view,
                    #[strong(rename_to = extensions)]
                    state.library_extensions,
                    #[strong(rename_to = new_file)]
                    sheet.new_file,
                    move |folder: bool| {
                        let answer = glib::clone!(
                            #[weak]
                            view,
                            move |choice| match choice {
                                FileChoice::Selected(path) if id == NewFile =>
                                    view.choose_source(LibraryChoice::New(path)),
                                FileChoice::Selected(path) => view.choose_source(LibraryChoice::File(path)),
                                FileChoice::Dismissed => {}
                                FileChoice::Unavailable => view.problem(&word("settings-choice-failed")),
                            }
                        );
                        if folder {
                            choose_folder(&view.window, answer);
                        } else if id == NewFile {
                            start_file(&view.window, &new_file, answer);
                        } else {
                            choose_file(&view.window, &extensions, None, answer);
                        }
                    }
                );
                row.connect_activated(glib::clone!(
                    #[weak]
                    view,
                    #[strong]
                    ask,
                    move |_| match id {
                        Zotero => view.choose_source(LibraryChoice::Zotero),
                        PreviousZotero => view.choose_source(LibraryChoice::PreviousZotero),
                        ZoteroWeb => view.choose_source(LibraryChoice::ZoteroWeb),
                        File | NewFile => ask(false),
                    }
                ));
                if id == File {
                    folder_button(&row).connect_clicked(move |_| ask(true));
                }
            };
            sheet.sources.iter().filter(|source| source.first).for_each(offer);
            for (index, found) in found.iter().enumerate() {
                let row = self.choice(
                    "folder-documents-symbolic",
                    &found.name,
                    &found.found_in,
                    None,
                    Some(&found.file),
                    index >= limit,
                );
                row.connect_activated(glib::clone!(
                    #[weak]
                    view,
                    #[strong(rename_to = path)]
                    found.file,
                    move |_| view.choose_source(LibraryChoice::File(path.clone()))
                ));
            }
            sheet.sources.iter().filter(|source| !source.first).for_each(offer);
            self.more.set_visible(self.rows.borrow().iter().any(|item| item.extra));
            self.group.add(&self.more);
        }
        let mut matched = false;
        for item in self.rows.borrow().iter() {
            let chosen = library.filter(|library| match item.id {
                Some(id) => id == Zotero && library.file.is_none(),
                None => item.file == library.file,
            });
            item.icon.set_icon_name(Some(if chosen.is_some() {
                "object-select-symbolic"
            } else {
                "go-next-symbolic"
            }));
            item.row.set_activatable(chosen.is_none());
            item.row.set_subtitle(chosen.map_or(&item.line, |saved| &saved.status));
            matched |= chosen.is_some();
        }
        self.current.set_visible(library.is_some() && !matched);
        if let Some(saved) = library {
            self.current.set_title(&saved.name);
            self.current.set_subtitle(&saved.status);
            self.current.set_tooltip_text(saved.file.as_deref());
            if self.pending.get() {
                view.window.announce(
                    &format!("{}. {}", saved.name, saved.status),
                    gtk::AccessibleAnnouncementPriority::Medium,
                );
            }
        }
        self.complete();
    }

    fn choice(
        &self,
        icon: &str,
        title: &str,
        line: &str,
        id: Option<SettingsLibrarySourceId>,
        file: Option<&str>,
        extra: bool,
    ) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(line)
            .use_markup(false)
            .activatable(true)
            .receives_default(true)
            .build();
        row.set_tooltip_text(file);
        row.add_prefix(&symbol_small(icon));
        let icon = symbol_small("go-next-symbolic");
        row.add_suffix(&icon);
        if extra {
            self.more.add_row(&row);
        } else {
            self.group.add(&row);
        }
        self.rows.borrow_mut().push(Choice {
            row: row.clone(),
            icon,
            id,
            file: file.map(str::to_owned),
            line: line.to_owned(),
            extra,
        });
        row
    }

    pub fn complete(&self) {
        self.pending.set(false);
        self.group.set_sensitive(true);
    }
}

impl Welcome {
    fn choose_source(&self, choice: LibraryChoice) {
        if !matches!(choice, LibraryChoice::ZoteroWeb) {
            self.sources.pending.set(true);
            self.sources.group.set_sensitive(false);
            self.bar.set_sensitive(false);
        }
        self.error.set_visible(false);
        (self.sources.select)(choice);
    }
}

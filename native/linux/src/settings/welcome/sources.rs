use super::*;
use ibis_core::contract::settings::SettingsLibrarySource;

pub(super) struct Sources {
    pub group: adw::PreferencesGroup,
    window: adw::Window,
    declaration: Rc<Declaration>,
    select: Rc<dyn Fn(LibraryChoice)>,
    problem: adw::ActionRow,
    unmatched: adw::ActionRow,
    rows: RefCell<Vec<Source>>,
    discover: Rc<Cell<bool>>,
}

struct Source {
    row: adw::ActionRow,
    check: gtk::Image,
    line: String,
    target: Option<LibraryChoice>,
}

impl Sources {
    pub fn new(window: &adw::Window, declaration: &Rc<Declaration>, select: Rc<dyn Fn(LibraryChoice)>) -> Self {
        let group = adw::PreferencesGroup::builder()
            .title(text(&declaration.words, declaration.onboarding.choices_title))
            .build();
        let problem = adw::ActionRow::builder().use_markup(false).visible(false).build();
        let unmatched = adw::ActionRow::builder()
            .use_markup(false)
            .visible(false)
            .title_lines(1)
            .build();
        unmatched.add_suffix(&checkmark());
        group.add(&problem);
        group.add(&unmatched);
        // Discovery omits the chosen file. Keep its original row until the next opening.
        let discover = Rc::new(Cell::new(true));
        window.connect_hide(glib::clone!(
            #[strong]
            discover,
            move |_| discover.set(true)
        ));
        Self {
            group,
            window: window.clone(),
            declaration: declaration.clone(),
            select,
            problem,
            unmatched,
            rows: RefCell::default(),
            discover,
        }
    }

    pub fn saved(&self, state: &SettingsResult) {
        if !self.window.is_visible() {
            return;
        }
        self.problem.set_visible(false);
        if let Some(sheet) = &state.library_sources
            && self.discover.take()
        {
            self.list(state, sheet);
        }
        let saved = state.libraries.first();
        let mut matched = false;
        for source in self.rows.borrow().iter() {
            let selected = saved.filter(|library| match (&source.target, &library.file) {
                (Some(LibraryChoice::File(file)), Some(path)) => file == path,
                (Some(LibraryChoice::Zotero), None) => true,
                _ => false,
            });
            matched |= selected.is_some();
            source.check.set_visible(selected.is_some());
            source
                .row
                .set_subtitle(selected.map_or(&source.line, |library| &library.status));
            source
                .row
                .upcast_ref::<gtk::Widget>()
                .update_state(&[gtk::accessible::State::Selected(Some(selected.is_some()))]);
        }
        self.unmatched.set_visible(saved.is_some() && !matched);
        if let Some(library) = saved.filter(|_| !matched) {
            self.unmatched.set_title(&library.name);
            self.unmatched.set_subtitle(&library.status);
            self.unmatched.set_tooltip_text(library.file.as_deref());
            self.unmatched
                .upcast_ref::<gtk::Widget>()
                .update_state(&[gtk::accessible::State::Selected(Some(true))]);
        }
    }

    fn list(&self, state: &SettingsResult, sheet: &SettingsLibrarySources) {
        let extensions = state.library_extensions.as_slice();
        let found = state.found_libraries.as_deref().unwrap_or_default();
        for source in self.rows.take() {
            self.group.remove(&source.row);
        }
        let spec = &self.declaration.onboarding;
        let saved_file = state.libraries.first().and_then(|library| library.file.as_deref());
        // Zotero and the library in use take a found file's place, so the page never scrolls.
        let first = sheet
            .sources
            .iter()
            .filter(|source| source.first && !spec.secondary_sources.contains(&source.id));
        let limit = spec.found_limit.saturating_sub(first.count());
        let alone = saved_file.is_some_and(|path| !found.iter().take(limit).any(|file| file.file == path));
        let limit = limit.saturating_sub(usize::from(alone));
        let more = text(&self.declaration.words, spec.more_sources);
        let dialog = adw::Dialog::builder()
            .title(&more)
            .content_width(spec.column_width as i32)
            .build();
        let extra = adw::PreferencesGroup::new();
        let add = |source: Source, secondary: bool| {
            if secondary {
                extra.add(&source.row);
                source.row.connect_activated(glib::clone!(
                    #[weak]
                    dialog,
                    move |_| {
                        dialog.close();
                    }
                ));
            } else {
                self.group.add(&source.row);
                self.rows.borrow_mut().push(source);
            }
        };
        let offer = |source: &SettingsLibrarySource| {
            use SettingsLibrarySourceId::*;
            let id = source.id;
            let target = (id == Zotero).then_some(LibraryChoice::Zotero);
            let source = Source::new(source_icon(id), &source.label, &source.line, target);
            let select = self.select.clone();
            let ask = glib::clone!(
                #[weak(rename_to = window)]
                self.window,
                #[weak(rename_to = problem)]
                self.problem,
                #[strong]
                select,
                #[to_owned]
                extensions,
                #[strong(rename_to = new_file)]
                sheet.new_file,
                move |folder: bool| {
                    problem.set_visible(false);
                    let answer = glib::clone!(
                        #[weak]
                        problem,
                        #[strong]
                        select,
                        move |choice| match choice {
                            FileChoice::Selected(path) if id == NewFile => select(LibraryChoice::New(path)),
                            FileChoice::Selected(path) => select(LibraryChoice::File(path)),
                            FileChoice::Dismissed => {}
                            FileChoice::Unavailable => show_problem(&problem, "settings-choice-failed"),
                        }
                    );
                    if folder {
                        choose_folder(&window, answer);
                    } else if id == NewFile {
                        start_file(&window, &new_file, answer);
                    } else {
                        choose_file(&window, &extensions, None, answer);
                    }
                }
            );
            if id == File {
                folder_button(&source.row).connect_clicked(glib::clone!(
                    #[strong]
                    ask,
                    move |_| ask(true)
                ));
            }
            source.row.connect_activated(move |_| match id {
                Zotero => select(LibraryChoice::Zotero),
                PreviousZotero => select(LibraryChoice::PreviousZotero),
                ZoteroWeb => select(LibraryChoice::ZoteroWeb),
                File | NewFile => ask(false),
            });
            add(source, spec.secondary_sources.contains(&id));
        };
        sheet.sources.iter().filter(|source| source.first).for_each(offer);
        for (index, library) in found.iter().enumerate() {
            let file = library.file.clone();
            let source = Source::new(
                "folder-documents-symbolic",
                &library.name,
                &library.found_in,
                Some(LibraryChoice::File(file.clone())),
            );
            source.row.set_tooltip_text(Some(&file));
            let select = self.select.clone();
            source
                .row
                .connect_activated(move |_| select(LibraryChoice::File(file.clone())));
            add(source, index >= limit);
        }
        sheet.sources.iter().filter(|source| !source.first).for_each(offer);
        if found.len() <= limit && !sheet.sources.iter().any(|s| spec.secondary_sources.contains(&s.id)) {
            return;
        }
        let content = column();
        content.set_margin_start(design::GAP_GROUP);
        content.set_margin_end(design::GAP_GROUP);
        content.set_margin_bottom(design::GAP_GROUP);
        content.append(&extra);
        content.append(&manager_line(&sheet.manager));
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&content)
            .build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&scroll));
        dialog.set_child(Some(&toolbar));
        let source = Source::new("view-more-symbolic", &more, "", None);
        source.row.add_suffix(&symbol_small("go-next-symbolic"));
        source.row.connect_activated(glib::clone!(
            #[weak(rename_to = window)]
            self.window,
            #[strong]
            dialog,
            move |_| dialog.present(Some(&window))
        ));
        add(source, false);
    }

    pub fn reject(&self, message: &str) {
        self.problem.set_title(message);
        self.problem.set_visible(true);
        self.problem
            .upcast_ref::<gtk::Widget>()
            .announce(message, gtk::AccessibleAnnouncementPriority::Medium);
    }
}

impl Source {
    fn new(icon: &str, title: &str, line: &str, target: Option<LibraryChoice>) -> Self {
        let row = adw::ActionRow::builder()
            .title(title)
            .title_lines(1)
            .subtitle(line)
            .subtitle_lines(2)
            .use_markup(false)
            .activatable(true)
            .receives_default(false)
            .build();
        row.add_prefix(&symbol_small(icon));
        if !line.is_empty() {
            row.set_tooltip_text(Some(line));
        }
        let check = checkmark();
        check.set_visible(false);
        row.add_suffix(&check);
        Self {
            row,
            check,
            line: line.to_owned(),
            target,
        }
    }
}

fn checkmark() -> gtk::Image {
    let check = symbol_small("object-select-symbolic");
    check.add_css_class("accent");
    check
}

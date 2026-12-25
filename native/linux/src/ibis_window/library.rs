//! Native controls for the engine's committed Library view.
use super::*;
use ibis_core::contract::home::{
    HomeLibraryChange, HomeLibraryPdf, HomeLibraryQuery, HomeLibraryRow, HomeLibrarySort, HomeLibraryUndo,
    HomeLibraryView,
};

#[derive(Default)]
pub(super) struct Browser {
    pub query: RefCell<HomeLibraryQuery>,
    view: RefCell<Option<HomeLibraryView>>,
    widgets: std::cell::OnceCell<Widgets>,
    pub chosen: RefCell<std::collections::BTreeSet<ItemRef>>,
    /// Select All is on its way. A newer click on the list wins over it.
    choosing_all: Cell<bool>,
    updating: Cell<bool>,
    pub detail: Cell<bool>,
    pub stale: Cell<bool>,
    /// What a change did, until the list that offers its Undo is read.
    pub done: RefCell<Option<(String, Option<HomeLibraryUndo>)>>,
    /// The page asks again soon for what a read beside it finds.
    pub waiting: Cell<bool>,
    pub reading: Cell<bool>,
    pub pending: RefCell<Vec<String>>,
    pub saving: RefCell<Option<adw::Dialog>>,
    updating_search: Cell<bool>,
}

pub(super) type Run = Box<dyn Fn(&Rc<Home>)>;

/// Add a page to the rows before it, and say whether it had any new ones. The library can
/// change between two pages, which moves a row to the next page: it stays in the list once.
fn add_rows(rows: &mut Vec<HomeLibraryRow>, page: Vec<HomeLibraryRow>) -> bool {
    let before = rows.len();
    let known: std::collections::BTreeSet<_> = rows.iter().map(|row| row.item.clone()).collect();
    rows.extend(page.into_iter().filter(|row| !known.contains(&row.item)));
    rows.len() > before
}

struct Widgets {
    root: gtk::Box,
    search: gtk::SearchEntry,
    menus: gtk::Box,
    found: gtk::Box,
    rows: gtk::StringList,
    selection: gtk::MultiSelection,
    scroller: gtk::ScrolledWindow,
    bar: adw::WrapBox,
    row_menu: RefCell<Option<gio::Menu>>,
}
impl Browser {
    pub fn retains(&self, child: &gtk::Widget) -> bool {
        self.widgets.get().is_some_and(|w| w.root == *child)
    }
    pub(super) fn ids(&self) -> Vec<ItemRef> {
        self.chosen.borrow().iter().cloned().collect()
    }
}

pub(super) fn local_path(file: gio::File) -> Option<String> {
    file.path()?.into_os_string().into_string().ok()
}

impl Home {
    pub(super) fn accept_files(self: &Rc<Self>) {
        use ibis_core::contract::system_actions::{DropPlace, DroppedFiles};
        let (place, used) = (Rc::downgrade(self), Rc::downgrade(self));
        crate::drops::accept(
            &self.window,
            move || {
                let page = place.upgrade()?.section.get();
                let place = if page == HomeSection::Library {
                    DropPlace::Library
                } else {
                    DropPlace::Window
                };
                Some((place, page))
            },
            move |page, answer| {
                let Some(home) = used.upgrade().filter(|home| home.window.is_visible()) else {
                    return;
                };
                let refused = match answer {
                    Ok(DroppedFiles::Import { paths }) => return home.import_paths(paths),
                    Ok(DroppedFiles::OpenDocument { path }) => return home.open(path),
                    Ok(DroppedFiles::LookUpPdf { path }) => {
                        let library = home.library_file.borrow().clone();
                        return (home.hooks.look_up)(PickerIntent::LookupPdf { path }, library);
                    }
                    Ok(DroppedFiles::Refused { text }) => text,
                    Ok(DroppedFiles::OpenLibrary { .. }) => word("picker-native-request-failed"),
                    Err(error) => super::problem(&error),
                };
                home.messages.borrow_mut()[super::slot(page)] = Some(refused);
                home.render();
            },
        );
    }

    pub(super) fn import_paths(self: &Rc<Self>, paths: Vec<String>) {
        if self.busy.get() {
            self.library.pending.borrow_mut().extend(paths);
        } else {
            self.change_library(HomeLibraryChange::ReadIntake {
                paths,
                text: String::new(),
            });
        }
    }

    pub(super) fn change_library(self: &Rc<Self>, change: HomeLibraryChange) {
        self.run_in(HomeWork::LibraryChange { change }, HomeSection::Library);
    }

    pub(super) fn read_library(self: &Rc<Self>) {
        self.load_library(false, false, false)
    }

    /// Zotero is still being read: ask again once the engine expects more.
    fn read_library_again(self: &Rc<Self>, wait: u32) {
        if self.library.waiting.replace(true) {
            return;
        }
        let window = Rc::downgrade(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(wait.into()), move || {
            let Some(home) = window.upgrade() else { return };
            home.library.waiting.set(false);
            if home.section.get() != HomeSection::Library {
                home.overview_stale.set(true);
            } else if home.busy.get() {
                home.read_library_again(wait);
            } else {
                home.load_library(false, false, true);
            }
        });
    }

    fn load_library(self: &Rc<Self>, more: bool, all: bool, again: bool) {
        if self.busy.replace(true) {
            if !more {
                self.library.stale.set(true)
            }
            return;
        }
        self.library.stale.set(false);
        self.library.reading.set(true);
        self.library.choosing_all.set(all);
        let query = self.library.query.borrow().clone();
        let mut sent = query.clone();
        let loaded = self
            .library
            .view
            .borrow()
            .as_ref()
            .filter(|v| {
                v.query.query == query.query
                    && v.query.year == query.year
                    && v.query.source == query.source
                    && v.query.pdf == query.pdf
            })
            .map_or(0, |v| v.rows.len());
        if more {
            sent.offset = loaded
        }
        let home = self.clone();
        let source = self.library_file.borrow().clone();
        let asked = source.clone();
        let check = again
            || self.overview_stale.replace(false)
            || self.overview.borrow().is_none()
            || (!more && !all && self.library.view.borrow().as_ref().is_some_and(|v| v.query == query));
        glib::spawn_future_local(async move {
            let result = home
                .call(move |stream| {
                    let overview = check.then(|| stream.home_overview(source, again)).transpose()?;
                    if again && overview.as_ref().is_some_and(|overview| !overview.rows_changed) {
                        return Ok((None, overview));
                    }
                    let mut view = stream.home_browse(sent, all)?;
                    while !more && view.rows.len() < view.total.min(loaded) {
                        let mut next = view.query.clone();
                        next.offset = view.rows.len();
                        let page = stream.home_browse(next, false)?;
                        if !add_rows(&mut view.rows, page.rows) {
                            break;
                        }
                    }
                    Ok((Some(view), overview))
                })
                .await;
            home.library.reading.set(false);
            let destination = HomeSection::Library;
            if let Ok((_, Some(overview))) = &result
                && let Some(wait) = overview.read_again_ms
            {
                home.read_library_again(wait);
            }
            if query == *home.library.query.borrow() && asked == *home.library_file.borrow() {
                match result {
                    Ok((None, overview)) => {
                        home.overview.replace(overview);
                    }
                    Ok((Some(mut view), overview)) => {
                        if more && let Some(old) = home.library.view.take() {
                            let page = std::mem::replace(&mut view.rows, old.rows);
                            add_rows(&mut view.rows, page);
                            view.query.offset = 0;
                        }
                        if home.library.choosing_all.take() {
                            home.library.chosen.replace(view.selection.drain(..).collect());
                        }
                        if let Some(overview) = overview {
                            home.overview.replace(Some(overview));
                        }
                        home.library.query.replace(view.query.clone());
                        home.library.view.replace(Some(view));
                        home.update_rows();
                        if let Some((done, undo)) = home.library.done.take() {
                            // The change's own: another window may have saved since.
                            let offer = undo.as_ref().map(|HomeLibraryUndo { change, label }| {
                                let change = change.clone();
                                let run: Run = Box::new(move |home| {
                                    home.change_library(HomeLibraryChange::Undo { change: change.clone() })
                                });
                                (label.as_str(), run)
                            });
                            home.say(&done, offer);
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                    Err(error) => home.messages.borrow_mut()[slot(destination)] = Some(problem(&error)),
                }
            } else {
                home.library.stale.set(true)
            }
            home.end(destination);
        });
    }

    #[cfg(test)]
    pub(super) fn library_words_typed(self: &Rc<Self>, words: &str) -> String {
        self.library_widgets().search.set_text(words);
        self.library.query.replace(HomeLibraryQuery::default()).query
    }

    fn library_widgets(self: &Rc<Self>) -> Widgets {
        let root = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        let search = gtk::SearchEntry::new();
        let weak = Rc::downgrade(self);
        // At once, not after GTK's pause: the list can be drawn again in between, with the words from before.
        search.connect_changed(move |entry| {
            if let Some(h) = weak.upgrade()
                && !h.library.updating_search.get()
            {
                h.filter_library(|q| q.query = entry.text().into());
            }
        });
        let tools = buttons();
        let menus = buttons();
        let found = buttons();
        let rows = gtk::StringList::new(&[]);
        let selection = gtk::MultiSelection::new(Some(rows.clone()));
        let weak = Rc::downgrade(self);
        selection.connect_selection_changed(move |sel, start, n| {
            if let Some(h) = weak.upgrade()
                && !h.library.updating.get()
                && let Some(view) = h.library.view.borrow().as_ref()
            {
                h.library.choosing_all.set(false);
                let mut chosen = h.library.chosen.borrow_mut();
                for i in start..start + n {
                    if let Some(r) = view.rows.get(i as usize) {
                        if sel.is_selected(i) {
                            chosen.insert(r.item.clone());
                        } else {
                            chosen.remove(&r.item);
                        }
                    }
                }
                drop(chosen);
                h.library_bar();
            }
        });
        let factory = reference_rows(false);
        let list = gtk::ListView::new(Some(selection.clone()), Some(factory));
        list.add_css_class("navigation-sidebar");
        self.open_row_menus(&list, &root);
        // Tab leaves the list instead of stopping at every reference.
        list.set_tab_behavior(gtk::ListTabBehavior::Item);
        let weak = Rc::downgrade(self);
        list.connect_activate(move |_, i| {
            if let Some(h) = weak.upgrade()
                && let Some(view) = h.library.view.borrow().as_ref()
                && let Some(r) = view.rows.get(i as usize)
            {
                h.library.query.borrow_mut().selected = Some(r.item.clone());
                h.library.detail.set(true);
                h.read_library();
            }
        });
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .min_content_height(300)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .overflow(gtk::Overflow::Hidden)
            .css_classes(["card"])
            .build();
        let weak = Rc::downgrade(self);
        scroller.connect_edge_reached(move |_, edge| {
            if edge == gtk::PositionType::Bottom
                && let Some(h) = weak.upgrade()
                && h.library.view.borrow().as_ref().is_some_and(|v| v.rows.len() < v.total)
            {
                h.load_library(true, false, false);
            }
        });
        let bar = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .visible(false)
            .build();
        search.set_hexpand(true);
        tools.append(&search);
        tools.append(&menus);
        root.append(&tools);
        root.append(&found);
        root.append(&scroller);
        root.append(&bar);
        Widgets {
            root,
            search,
            menus,
            found,
            rows,
            selection,
            scroller,
            bar,
            row_menu: RefCell::default(),
        }
    }

    fn open_row_menus(self: &Rc<Self>, list: &gtk::ListView, root: &gtk::Box) {
        let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        let weak = Rc::downgrade(self);
        let place = root.clone();
        click.connect_pressed(move |click, _, x, y| {
            let (Some(home), Some(list)) = (weak.upgrade(), click.widget()) else {
                return;
            };
            let mut row = list.pick(x, y, gtk::PickFlags::DEFAULT);
            while let Some(parent) = row
                .as_ref()
                .and_then(|row| row.parent())
                .filter(|parent| *parent != list)
            {
                row = Some(parent);
            }
            let Some(row) = row.filter(|row| *row != list) else {
                return;
            };
            // As a file manager does: a row outside the selection becomes the selection.
            if !row.state_flags().contains(gtk::StateFlags::SELECTED) {
                let _ = row.activate_action("listitem.select", Some(&(false, false).to_variant()));
            }
            if let Some(at) = list.compute_point(&place, &gtk::graphene::Point::new(x as f32, y as f32)) {
                home.show_row_menu(at.x().into(), at.y().into());
            }
        });
        list.add_controller(click);
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        let place = root.clone();
        keys.connect_key_pressed(move |keys, key, _, modifiers| {
            let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
            // GTK's own Select All stops at the rows that are loaded.
            if modifiers == gdk::ModifierType::CONTROL_MASK && matches!(key, gdk::Key::a | gdk::Key::A) {
                if let Some(home) = weak.upgrade() {
                    home.select_all();
                }
                return glib::Propagation::Stop;
            }
            // Escape ends choosing, as Cancel does.
            if key == gdk::Key::Escape
                && modifiers.is_empty()
                && let Some(home) = weak.upgrade()
                && (home.library.choosing_all.get() || !home.library.chosen.borrow().is_empty())
            {
                home.choose_nothing();
                return glib::Propagation::Stop;
            }
            let asked = key == gdk::Key::Menu || key == gdk::Key::F10 && modifiers == gdk::ModifierType::SHIFT_MASK;
            let focus = keys.widget().and_then(|list| list.focus_child());
            if let (true, Some(home), Some(row)) = (asked, weak.upgrade(), focus)
                && let Some(at) = row.compute_bounds(&place)
            {
                home.show_row_menu((at.x() + at.width() / 2.0).into(), (at.y() + at.height()).into());
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        list.add_controller(keys);
    }

    fn choose_nothing(self: &Rc<Self>) {
        self.library.choosing_all.set(false);
        self.library.chosen.borrow_mut().clear();
        if let Some(w) = self.library.widgets.get() {
            w.selection.unselect_all();
        }
        self.library_bar();
    }

    /// Chooses every match, or says how many can be chosen at once.
    fn select_all(self: &Rc<Self>) {
        let state = self.library.view.borrow();
        let Some(view) = state.as_ref() else { return };
        if !view.can_select_all {
            if view.total > 0 {
                self.say(&view.words.select_all, None);
            }
            return;
        }
        drop(state);
        self.load_library(false, true, false);
    }

    fn update_rows(self: &Rc<Self>) {
        let w = self.library.widgets.get_or_init(|| self.library_widgets());
        let state = self.library.view.borrow();
        let Some(view) = state.as_ref() else { return };
        self.library.updating.set(true);
        // Commands act on what is chosen: never on a reference that is not in the list.
        let listed: std::collections::BTreeSet<_> = view.rows.iter().map(|row| &row.item).collect();
        self.library.chosen.borrow_mut().retain(|item| listed.contains(item));
        let labels = view
            .rows
            .iter()
            .map(|r| {
                let sources = view
                    .sources
                    .iter()
                    .filter(|s| r.sources.contains(&s.id))
                    .map(|s| s.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "{}\n{}",
                    r.title,
                    [&r.author, &r.year, &r.key, &sources]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(" · ")
                )
            })
            .collect::<Vec<_>>();
        let prefix = labels
            .iter()
            .enumerate()
            .take_while(|(i, s)| w.rows.string(*i as u32).as_deref() == Some(s.as_str()))
            .count() as u32;
        let suffix = labels
            .iter()
            .skip(prefix as usize)
            .map(String::as_str)
            .collect::<Vec<_>>();
        if !suffix.is_empty() || prefix < w.rows.n_items() {
            w.rows.splice(prefix, w.rows.n_items() - prefix, &suffix)
        }
        for (i, r) in view.rows.iter().enumerate() {
            let i = i as u32;
            let selected = self.library.chosen.borrow().contains(&r.item);
            if selected != w.selection.is_selected(i) {
                if selected {
                    w.selection.select_item(i, false);
                } else {
                    w.selection.unselect_item(i);
                }
            }
        }
        // The keyboard cannot stay in a list that goes away: Tab would then skip everything above it.
        let inside = |child: gtk::Widget| child == w.scroller || child == w.bar;
        if view.rows.is_empty() && w.root.focus_child().is_some_and(inside) {
            w.search.grab_focus();
        }
        w.scroller.set_visible(!view.rows.is_empty());
        self.library.updating.set(false);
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
        let w = self.library.widgets.get_or_init(|| self.library_widgets());
        if w.root.parent().is_none() {
            self.page.append(&w.root)
        }
        self.library
            .detail
            .set(self.library.detail.get() && view.selected.is_some());
        w.root.set_visible(!self.library.detail.get());
        while let Some(child) = w.menus.first_child() {
            w.menus.remove(&child)
        }
        while let Some(child) = w.found.first_child() {
            w.found.remove(&child)
        }
        self.library_bar();
        // The button that opened a form is gone after its save. The keyboard continues in the list.
        if gtk::prelude::GtkWindowExt::focus(&self.window).is_none()
            && let Some(list) = w.scroller.child()
        {
            list.grab_focus();
        }
        if self.library.detail.get()
            && let Some(row) = &view.selected
            && query.selected.as_ref() == Some(&row.item)
        {
            let back = button(&words.back, false);
            self.on_click(&back, |home| {
                home.library.detail.set(false);
                home.render();
                if let Some(w) = home.library.widgets.get()
                    && let Some(list) = w.scroller.child()
                {
                    list.grab_focus();
                }
            });
            // What a person does with a reference stays in sight above a long abstract.
            let tools = adw::WrapBox::builder()
                .child_spacing(design::GAP_RELATED)
                .line_spacing(design::GAP_RELATED)
                .build();
            tools.append(&back);
            let cite = button(&words.cite, false);
            let item = row.item.clone();
            self.on_click(&cite, move |home| {
                home.run(HomeWork::CopyCitation {
                    items: vec![item.clone()],
                    app: None,
                })
            });
            tools.append(&cite);
            if row.can_open {
                let open = button(&words.open, false);
                let item = row.item.clone();
                self.on_click(&open, move |home| {
                    home.run(HomeWork::OpenReference { item: item.clone() })
                });
                tools.append(&open);
            }
            if row.can_attach {
                let attach = button(&words.attach_pdf, false);
                let (item, prompt) = (row.item.clone(), words.attach_pdf.clone());
                self.on_click(&attach, move |home| home.attach_pdf(item.clone(), &prompt));
                tools.append(&attach);
            }
            // The reference is changed where it is kept.
            if let Some(edit) = &row.edit {
                tools.append(&self.home_action(edit, None));
            }
            self.page.append(&tools);
            let details = adw::PreferencesGroup::new();
            for property in &row.details {
                let line = adw::ActionRow::builder()
                    .use_markup(false)
                    .title(&property.label)
                    .css_classes(["property"])
                    .build();
                if let Some(link) = &property.link {
                    let open = gtk::LinkButton::with_label(link, &property.value);
                    open.set_valign(gtk::Align::Center);
                    if let Some(text) = open.child().and_downcast::<gtk::Label>() {
                        text.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                        text.set_max_width_chars(38);
                    }
                    line.add_suffix(&open);
                    line.set_activatable_widget(Some(&open));
                } else {
                    line.set_subtitle(&property.value);
                }
                details.add(&line);
            }
            self.page.append(&details);
            return;
        }

        let search = &w.search;
        search.set_placeholder_text(Some(&words.search));
        search.update_property(&[gtk::accessible::Property::Label(&words.search)]);
        if search.text() != query.query {
            self.library.updating_search.set(true);
            search.set_text(&query.query);
            self.library.updating_search.set(false);
        }
        let actions = gio::SimpleActionGroup::new();
        w.menus.insert_action_group("home", Some(&actions));
        let command = |menu: &gio::Menu, id: &str, label: &str, enabled: bool, run: Run| {
            self.action(&actions, id, run);
            if let Some(action) = actions.lookup_action(id).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(enabled);
            }
            menu.append(Some(label), Some(&format!("home.{id}")));
        };

        let filters = gio::Menu::new();
        let any = words.all.as_str();
        self.choices(
            (&filters, &actions),
            ("source", &words.source),
            std::iter::once((None, any)).chain(view.sources.iter().map(|s| (Some(s.id.clone()), s.name.as_str()))),
            &query.source,
            |home, id| home.filter_library(|query| query.source = id),
        );
        self.choices(
            (&filters, &actions),
            ("year", &words.year),
            std::iter::once((None, any)).chain(view.years.iter().map(|year| (Some(year.clone()), year.as_str()))),
            &query.year,
            |home, year| home.filter_library(|query| query.year = year),
        );
        if view.knows_pdfs {
            self.choices(
                (&filters, &actions),
                ("pdf", &words.files),
                [
                    (None, any),
                    (Some(HomeLibraryPdf::With), words.with_pdf.as_str()),
                    (Some(HomeLibraryPdf::Without), words.without_pdf.as_str()),
                ],
                &query.pdf,
                |home, value| home.filter_library(|query| query.pdf = value),
            );
        }
        w.menus.append(&spoken(
            gtk::MenuButton::builder()
                .label(&words.filter)
                .menu_model(&filters)
                .build(),
        ));

        let order = gio::Menu::new();
        self.choices(
            (&order, &actions),
            ("sort", ""),
            [
                (HomeLibrarySort::DateAdded, words.date_added.as_str()),
                (HomeLibrarySort::Title, &words.title),
                (HomeLibrarySort::Author, &words.author),
                (HomeLibrarySort::Year, &words.year),
                (HomeLibrarySort::Relevance, &words.relevance),
            ],
            &view.sort,
            |home, value| {
                home.library.query.borrow_mut().sort = Some(value);
                home.read_library();
            },
        );
        w.menus
            .append(&menu_button("view-sort-descending-symbolic", &words.sort, &order));

        let add = gio::Menu::new();
        command(
            &add,
            "add",
            &words.add,
            view.can_add,
            Box::new(|home| home.new_reference()),
        );
        command(
            &add,
            "start-references",
            &model.words.start_references,
            true,
            Box::new(|home| home.start_references()),
        );
        command(
            &add,
            "paste",
            &model.words.paste_to_add,
            view.can_add,
            Box::new(|home| home.intake_dialog(None)),
        );
        let (prompt, extensions) = (words.import_files.clone(), model.library_import_extensions.clone());
        command(
            &add,
            "import",
            &words.import_files,
            view.can_add,
            Box::new(move |home| home.choose_import(&prompt, &extensions)),
        );
        w.menus.append(&menu_button("list-add-symbolic", &words.add_menu, &add));

        let more = gio::Menu::new();
        command(
            &more,
            "all",
            &words.select_all,
            view.can_select_all,
            Box::new(|home| home.select_all()),
        );
        w.menus
            .append(&menu_button("view-more-symbolic", &word("picker-more"), &more));

        let matches = dim(&view.matches);
        matches.set_hexpand(true);
        w.found.append(&matches);
        let flat = |label: &str, run: Run| {
            let button = button(label, false);
            button.add_css_class("flat");
            self.on_click(&button, run);
            w.found.append(&button);
        };
        if let Some(undo) = &view.undo {
            let change = undo.change.clone();
            flat(
                &undo.label,
                Box::new(move |home| home.change_library(HomeLibraryChange::Undo { change: change.clone() })),
            );
        }
        let unfiltered = HomeLibraryQuery {
            sort: query.sort,
            selected: query.selected.clone(),
            offset: query.offset,
            ..Default::default()
        };
        if *query != unfiltered {
            flat(
                &words.clear_filters,
                Box::new(|home| home.filter_library(|query| *query = HomeLibraryQuery::default())),
            );
        }
    }

    fn library_bar(self: &Rc<Self>) {
        let Some(w) = self.library.widgets.get() else { return };
        let state = self.library.view.borrow();
        let Some(view) = state.as_ref() else { return };
        let words = &view.words;
        let n = self.library.chosen.borrow().len();
        self.share.set_sensitive(self.shown().is_some());
        let bar = &w.bar;
        bar.set_visible(n > 0);
        bar.remove_all();
        if n == 0 {
            return;
        }
        bar.append(&dim(&n.to_string()));
        // The row's own menu opens with what the bar shows, then the rest.
        let actions = gio::SimpleActionGroup::new();
        w.root.insert_action_group("home", Some(&actions));
        let (all, main) = (gio::Menu::new(), gio::Menu::new());
        all.append_section(None, &main);
        w.row_menu.replace(Some(all.clone()));
        let action = |id: &str, name: &str, run: fn(&Rc<Home>)| {
            let b = button(name, false);
            self.on_click(&b, run);
            bar.append(&b);
            if id != "clear" {
                self.action(&actions, id, run);
                main.append(Some(name), Some(&format!("home.{id}")));
            }
        };
        action("clear", &words.cancel, Self::choose_nothing);
        action("cite", &words.cite, |h| {
            h.run(HomeWork::CopyCitation {
                items: h.library.ids(),
                app: None,
            })
        });
        if n == 1
            && view
                .rows
                .iter()
                .any(|row| row.can_open && self.library.chosen.borrow().contains(&row.item))
        {
            action("open", &words.open, |h| {
                h.run(HomeWork::OpenReference {
                    item: h.library.ids().remove(0),
                })
            });
        }
        let menu = gio::Menu::new();
        let command = |menu: &gio::Menu, id: &str, label: &str, run: fn(&Rc<Home>)| {
            self.action(&actions, id, run);
            menu.append(Some(label), Some(&format!("home.{id}")));
        };
        if let Some(model) = self.model.borrow().as_ref() {
            let exports = gio::Menu::new();
            Self::append_exports(&exports, &model.exports, "library", |name, choice| {
                let choice = choice.clone();
                self.action(&actions, name, move |home| {
                    home.export_references(home.library.ids(), &choice)
                });
            });
            menu.append_submenu(Some(&words.export), &exports);
        }
        command(&menu, "share", &words.share, |h| {
            h.share_options(HomePackSource::Selection { items: h.library.ids() }, None)
        });
        all.append_section(None, &menu);
        bar.append(&menu_button("view-more-symbolic", &word("picker-more"), &menu));
    }

    /// Right-click, the Menu key or Shift+F10: the commands for the selected references.
    fn show_row_menu(self: &Rc<Self>, x: f64, y: f64) {
        let Some(w) = self.library.widgets.get() else { return };
        let Some(menu) = w.row_menu.borrow().clone().filter(|_| w.bar.is_visible()) else {
            return;
        };
        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        popover.connect_map(|menu| crate::name_menu_items(menu.upcast_ref()));
        popover.set_parent(&w.root);
        popover.set_has_arrow(false);
        popover.set_halign(gtk::Align::Start);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        // The chosen command runs after the menu closes, so it leaves on the next turn.
        popover.connect_closed(|popover| {
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
    }

    /// One choice among several, the current one marked: a submenu, or plain items without a label.
    fn choices<'a, T: Clone + PartialEq + 'static>(
        self: &Rc<Self>,
        (menu, actions): (&gio::Menu, &gio::SimpleActionGroup),
        (id, label): (&str, &str),
        options: impl IntoIterator<Item = (T, &'a str)>,
        value: &T,
        changed: impl Fn(&Rc<Self>, T) + 'static,
    ) {
        let (values, labels): (Vec<_>, Vec<_>) = options.into_iter().unzip();
        let current = values
            .iter()
            .position(|choice| choice == value)
            .map_or(-1, |index| index as i32);
        let action = gio::SimpleAction::new_stateful(id, Some(glib::VariantTy::INT32), &current.to_variant());
        let home = Rc::downgrade(self);
        action.connect_activate(move |_, chosen| {
            if let Some(home) = home.upgrade()
                && let Some(choice) = chosen
                    .and_then(|index| index.get::<i32>())
                    .and_then(|index| values.get(index as usize))
            {
                changed(&home, choice.clone());
            }
        });
        actions.add_action(&action);
        let items = gio::Menu::new();
        for (index, label) in labels.into_iter().enumerate() {
            // A menu reads one underscore as an access key.
            let item = gio::MenuItem::new(Some(&label.replace('_', "__")), None);
            item.set_action_and_target_value(Some(&format!("home.{id}")), Some(&(index as i32).to_variant()));
            items.append_item(&item);
        }
        if label.is_empty() {
            menu.append_section(None, &items);
        } else {
            menu.append_submenu(Some(label), &items);
        }
    }

    fn filter_library(self: &Rc<Self>, filter: impl FnOnce(&mut HomeLibraryQuery)) {
        {
            let mut query = self.library.query.borrow_mut();
            let original = query.clone();
            filter(&mut query);
            if *query == original {
                return;
            }
            query.offset = 0;
            query.selected = None;
            self.library.chosen.borrow_mut().clear();
        }
        self.library.detail.set(false);
        self.read_library();
    }

    pub(super) fn import_label(&self) -> Option<String> {
        self.library
            .view
            .borrow()
            .as_ref()
            .map(|v| v.words.import_files.clone())
    }

    fn choose_import(self: &Rc<Self>, prompt: &str, extensions: &[String]) {
        let weak = Rc::downgrade(self);
        self.pick_files(prompt, extensions, move |paths| {
            if let Some(home) = weak.upgrade() {
                home.import_paths(paths);
            }
        });
    }

    /// Names one PDF on this computer in the reference's entry.
    fn attach_pdf(self: &Rc<Self>, item: ItemRef, prompt: &str) {
        let prompt = prompt.trim_end_matches('…');
        let dialog = gtk::FileDialog::builder()
            .title(prompt)
            .accept_label(prompt)
            .default_filter(&crate::settings::files_named(&["pdf"]))
            .build();
        let home = Rc::downgrade(self);
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            if let Some(home) = home.upgrade()
                && let Some(path) = chosen.ok().and_then(local_path)
            {
                home.change_library(HomeLibraryChange::AttachPdf { item, path });
            }
        });
    }

    pub(super) fn pick_files(&self, prompt: &str, extensions: &[String], picked: impl FnOnce(Vec<String>) + 'static) {
        let filter = crate::settings::files_named(extensions);
        let dialog = gtk::FileDialog::builder().title(prompt).default_filter(&filter).build();
        dialog.open_multiple(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            if let Ok(files) = chosen {
                let paths = files
                    .iter::<gio::File>()
                    .filter_map(Result::ok)
                    .filter_map(local_path)
                    .collect::<Vec<_>>();
                if !paths.is_empty() {
                    picked(paths);
                }
            }
        });
    }
}

pub(super) fn menu_button(icon: &str, name: &str, menu: &gio::Menu) -> gtk::MenuButton {
    let shown = gtk::MenuButton::builder()
        .icon_name(icon)
        .tooltip_text(name)
        .menu_model(menu)
        .build();
    shown.update_property(&[gtk::accessible::Property::Label(name)]);
    spoken(shown)
}

/// Names the menu's items for screen readers each time it opens.
fn spoken(button: gtk::MenuButton) -> gtk::MenuButton {
    if let Some(menu) = button.popover() {
        menu.connect_map(|menu| crate::name_menu_items(menu.upcast_ref()));
    }
    button
}

pub(crate) fn reference_rows(wrap: bool) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, obj| {
        let lines = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .margin_top(design::GAP_RELATED)
            .margin_bottom(design::GAP_RELATED)
            .margin_start(design::GAP_RELATED)
            .margin_end(design::GAP_RELATED)
            .build();
        for classes in [vec![], vec!["dim-label", "caption"]] {
            lines.append(
                &gtk::Label::builder()
                    .xalign(0.0)
                    .wrap(wrap)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .ellipsize(if wrap {
                        gtk::pango::EllipsizeMode::None
                    } else {
                        gtk::pango::EllipsizeMode::End
                    })
                    .css_classes(classes)
                    .build(),
            );
        }
        if let Some(item) = obj.downcast_ref::<gtk::ListItem>() {
            item.set_child(Some(&lines));
        }
    });
    factory.connect_bind(|_, obj| {
        if let Some(item) = obj.downcast_ref::<gtk::ListItem>()
            && let Some(value) = item.item().and_downcast::<gtk::StringObject>()
            && let Some(title) = item
                .child()
                .and_then(|lines| lines.first_child())
                .and_downcast::<gtk::Label>()
            && let Some(detail) = title.next_sibling().and_downcast::<gtk::Label>()
        {
            let text = value.string();
            let (first, second) = text.split_once('\n').unwrap_or((&text, ""));
            title.set_label(first);
            detail.set_label(second);
            item.set_accessible_label(&text);
        }
    });
    factory
}

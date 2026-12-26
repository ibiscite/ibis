//! The Library: one list that fills the window. A reference's details, or what
//! Check Library found, stand beside it while they are wanted.
use super::*;
use ibis_core::contract::home::{
    HomeLibraryChange, HomeLibraryListId, HomeLibraryPdf, HomeLibraryQuery, HomeLibraryRow, HomeLibraryUndo,
    HomeLibraryView,
};

/// What stands beside the list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pane {
    Details,
    Check,
    /// A change to the library's file, shown before it is made.
    Review,
}

#[derive(Default)]
pub(super) struct Browser {
    pub query: RefCell<HomeLibraryQuery>,
    view: RefCell<Option<HomeLibraryView>>,
    widgets: std::cell::OnceCell<Widgets>,
    pub chosen: RefCell<std::collections::BTreeSet<ItemRef>>,
    /// Select All is on its way. A newer click on the list wins over it.
    choosing_all: Cell<bool>,
    select_after_read: RefCell<Option<HomeLibraryQuery>>,
    page_after_read: RefCell<Option<gtk::Adjustment>>,
    updating: Cell<bool>,
    pub pane: Cell<Option<Pane>>,
    pub stale: Cell<bool>,
    /// What a change did, until the list that offers its Undo is read.
    pub done: RefCell<Option<(String, Option<HomeLibraryUndo>)>>,
    /// An AI app asks before it adds: the request, its title and what it wants.
    asked: RefCell<Option<(String, String, String)>>,
    /// The page asks again soon for what a read beside it finds.
    pub waiting: Cell<bool>,
    pub reading: Cell<bool>,
    pub pending: RefCell<std::collections::VecDeque<HomeLibraryChange>>,
    pub source_generation: Cell<u64>,
    pub merge: RefCell<Option<Rc<super::merge_review::Sheet>>>,
    pub saves: RefCell<std::collections::VecDeque<(adw::Dialog, gtk::Label, HomeLibraryChange)>>,
    pub saving: RefCell<Option<(adw::Dialog, gtk::Label)>>,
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

/// One row as it is drawn. A row that did not change keeps its widgets.
#[derive(Clone, PartialEq)]
struct Line {
    title: String,
    detail: String,
    /// What Keep and Remove send, and which app added it.
    review: Option<(String, String)>,
    pdf: bool,
}

struct Widgets {
    root: adw::OverlaySplitView,
    list: adw::ToolbarView,
    banner: adw::Banner,
    strip: gtk::Box,
    show: gtk::MenuButton,
    showing: gtk::Label,
    search: gtk::SearchEntry,
    filter: gtk::MenuButton,
    sort: gtk::MenuButton,
    add: gtk::MenuButton,
    /// Above the rows: a done change, a question, a line about the list.
    notices: gtk::Box,
    pages: gtk::Stack,
    rows: gio::ListStore,
    lines: RefCell<Vec<Line>>,
    selection: gtk::MultiSelection,
    rows_view: gtk::ListView,
    empty: adw::StatusPage,
    /// For several references at once. One has its details and its menu.
    count: gtk::Label,
    cite: gtk::Button,
    more: gtk::MenuButton,
    cancel: gtk::Button,
    pane_title: adw::WindowTitle,
    pane_page: gtk::Box,
    /// The details now in the pane, so that reading them again changes nothing.
    drawn: RefCell<Option<String>>,
}

impl Browser {
    pub(super) fn clear_requests(&self) {
        self.select_after_read.take();
        self.page_after_read.take();
        self.choosing_all.set(false);
    }

    fn take_select_all(&self) -> bool {
        self.select_after_read
            .take()
            .is_some_and(|query| query == *self.query.borrow())
    }

    fn still_at_bottom(&self) -> bool {
        self.page_after_read
            .take()
            .is_some_and(|a| a.value() + a.page_size() >= a.upper())
    }

    pub(super) fn share_ids(&self) -> Vec<ItemRef> {
        if !self.chosen.borrow().is_empty() {
            return self.ids();
        }
        self.view
            .borrow()
            .iter()
            .flat_map(|view| &view.rows)
            .map(|row| row.item.clone())
            .collect()
    }

    pub(super) fn ids(&self) -> Vec<ItemRef> {
        self.chosen.borrow().iter().cloned().collect()
    }

    /// How many references the list has. An empty one says so in its place.
    pub(super) fn matches(&self) -> String {
        self.view
            .borrow()
            .as_ref()
            .filter(|view| !view.rows.is_empty())
            .map(|view| view.matches.clone())
            .unwrap_or_default()
    }

    /// The app this list was cited into, so a copy takes the shape it takes there.
    fn app(&self) -> Option<String> {
        let view = self.view.borrow();
        let id = self.query.borrow().list.clone()?;
        view.as_ref()?.lists.iter().find(|list| list.id == id)?.app.clone()
    }

    /// Whether words or a filter hide some of the list.
    fn filtered(&self) -> bool {
        let query = self.query.borrow();
        !query.query.is_empty() || query.source.is_some() || query.year.is_some() || query.pdf.is_some()
    }
}

/// One row of the menu for a list or a filter. A menu reads one underscore as an access key.
fn plain(label: &str) -> String {
    label.replace('_', "__")
}

impl Home {
    pub(super) fn library_root(self: &Rc<Self>) -> adw::OverlaySplitView {
        self.library.widgets.get_or_init(|| self.library_widgets()).root.clone()
    }

    /// Another library: nothing of the last one stays in the window or is acted on.
    pub(super) fn forget_library(&self) {
        self.library
            .source_generation
            .set(self.library.source_generation.get() + 1);
        self.dismiss_merge();
        self.toast.dismiss_all();
        self.library.done.take();
        self.library.pending.take();
        let index = slot(HomeSection::Library);
        self.reports.borrow_mut()[index] = None;
        self.messages.borrow_mut()[index] = None;
        self.library.pane.set(None);
        self.library.chosen.borrow_mut().clear();
        self.library.clear_requests();
        self.library.view.take();
        let mut query = self.library.query.borrow_mut();
        let list = query
            .list
            .take()
            .filter(|list| !matches!(list, HomeLibraryListId::CitedIn { .. }));
        *query = HomeLibraryQuery {
            list,
            sort: query.sort,
            ..Default::default()
        };
    }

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
                    Ok(DroppedFiles::Import { paths }) => {
                        return home.queue_files(HomeLibraryChange::DropFiles { paths });
                    }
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
        self.queue_files(HomeLibraryChange::ReadIntake {
            paths,
            text: String::new(),
        });
    }

    fn queue_files(self: &Rc<Self>, change: HomeLibraryChange) {
        self.library.pending.borrow_mut().push_back(change);
        if !self.busy.get() {
            self.resume_files();
        }
    }

    pub(super) fn next_files(&self) -> Option<HomeLibraryChange> {
        if self.library.merge.borrow().is_some() {
            return None;
        }
        self.library.pending.borrow_mut().pop_front()
    }

    pub(super) fn resume_files(self: &Rc<Self>) {
        if let Some(change) = self.next_files() {
            self.change_library(change);
        }
    }

    pub(super) fn change_library(self: &Rc<Self>, change: HomeLibraryChange) {
        self.run_in(HomeWork::LibraryChange { change }, HomeSection::Library);
    }

    /// Saves what a form or review holds, right away or after the work under way. The dialog stays until it is saved.
    pub(super) fn save_from(self: &Rc<Self>, dialog: adw::Dialog, error: gtk::Label, change: HomeLibraryChange) {
        dialog.set_can_close(false);
        if self.busy.get() {
            self.library.saves.borrow_mut().push_back((dialog, error, change));
            return;
        }
        self.library.saving.replace(Some((dialog, error)));
        self.change_library(change);
    }

    pub(super) fn read_library(self: &Rc<Self>) {
        self.load_library(false, false, false)
    }

    pub(super) fn resume_list(self: &Rc<Self>) {
        if self.section.get() != HomeSection::Library {
            self.library.clear_requests();
        } else if self.library.take_select_all() {
            self.load_library(false, true, false);
        } else if self.library.stale.get() || self.overview_stale.get() {
            self.read_library();
        } else if self.library.still_at_bottom() {
            self.more_rows();
        }
    }

    /// The next page, as the end of the list is on screen. Not when the list itself is to be read again.
    fn more_rows(self: &Rc<Self>) {
        let more = |view: &HomeLibraryView| view.rows.len() < view.total;
        if self.library.stale.get() || self.overview_stale.get() {
            self.read_library();
        } else if self.library.view.borrow().as_ref().is_some_and(more) {
            self.load_library(true, false, false);
        }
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
        // The window's first answer asks for the library itself.
        if self.model.borrow().is_none() || self.busy.replace(true) {
            if all {
                self.library
                    .select_after_read
                    .replace(Some(self.library.query.borrow().clone()));
            } else if !more {
                self.library.stale.set(true);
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
                    && v.query.list == query.list
                    && v.query.pdf == query.pdf
            })
            .map_or(0, |v| v.rows.len());
        if more {
            sent.offset = loaded
        }
        let additions = !more && query.list == Some(HomeLibraryListId::AddedByAi {});
        let home = self.clone();
        let source = self.library_file.borrow().clone();
        let asked = source.clone();
        let generation = self.generation.get();
        let check = again
            || self.overview_stale.replace(false)
            || self.overview.borrow().is_none()
            || (!more && !all && self.library.view.borrow().as_ref().is_some_and(|v| v.query == query));
        glib::spawn_future_local(async move {
            if generation != home.generation.get() {
                return;
            }
            let result = home
                .call(move |stream| {
                    let overview = check.then(|| stream.home_overview(source, again)).transpose()?;
                    if again && overview.as_ref().is_some_and(|overview| !overview.rows_changed) {
                        return Ok((None, overview, None));
                    }
                    let additions = additions.then(|| stream.ai_additions(0)).transpose()?;
                    let mut view = stream.home_browse(sent, all)?;
                    while !more && view.rows.len() < view.total.min(loaded) {
                        let mut next = view.query.clone();
                        next.offset = view.rows.len();
                        let page = stream.home_browse(next, false)?;
                        if !add_rows(&mut view.rows, page.rows) {
                            break;
                        }
                    }
                    Ok((Some(view), overview, additions))
                })
                .await;
            if generation != home.generation.get() {
                return;
            }
            home.library.reading.set(false);
            let destination = HomeSection::Library;
            if let Ok((_, Some(overview), _)) = &result
                && let Some(wait) = overview.read_again_ms
            {
                home.read_library_again(wait);
            }
            if query == *home.library.query.borrow() && asked == *home.library_file.borrow() {
                match result {
                    Ok((None, overview, _)) => {
                        home.overview.replace(overview);
                    }
                    Ok((Some(mut view), overview, additions)) => {
                        if more && let Some(old) = home.library.view.take() {
                            let page = std::mem::replace(&mut view.rows, old.rows);
                            add_rows(&mut view.rows, page);
                            view.query.offset = 0;
                        }
                        if home.library.choosing_all.take() {
                            home.library.chosen.replace(view.selection.drain(..).collect());
                            // One reference's details would hide that every other one is chosen too.
                            home.library.query.borrow_mut().selected = None;
                            view.query.selected = None;
                        }
                        home.library.asked.replace(
                            additions
                                .and_then(|state| state.confirmation)
                                .map(|request| (request.id, request.title, request.explanation)),
                        );
                        if let Some(overview) = overview {
                            home.overview.replace(Some(overview));
                        }
                        home.library.query.replace(view.query.clone());
                        home.library.view.replace(Some(view));
                        home.update_rows();
                        if home.library.done.borrow().is_some() {
                            home.show_chosen();
                        }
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
        let strip = gtk::Box::builder()
            .spacing(design::GAP_RELATED)
            .margin_top(design::GAP_RELATED)
            .margin_bottom(design::GAP_RELATED)
            .margin_start(design::GAP_GROUP)
            .margin_end(design::GAP_GROUP)
            .build();
        // A document can have a long name.
        let showing = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(20)
            .build();
        let show = gtk::MenuButton::builder()
            .child(&showing)
            .always_show_arrow(true)
            .build();
        let search = gtk::SearchEntry::builder().hexpand(true).width_chars(5).build();
        let weak = Rc::downgrade(self);
        // At once, not after GTK's pause: the list can be drawn again in between, with the words from before.
        search.connect_changed(move |entry| {
            if let Some(h) = weak.upgrade()
                && !h.library.updating_search.get()
            {
                h.filter_library(|q| q.query = entry.text().into());
            }
        });
        let filter = gtk::MenuButton::new();
        let sort = gtk::MenuButton::builder()
            .icon_name("view-sort-descending-symbolic")
            .build();
        let add = gtk::MenuButton::builder().icon_name("list-add-symbolic").build();
        strip.append(&show);
        strip.append(&search);
        for button in [&filter, &sort, &add] {
            strip.append(button);
        }
        let notices = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_GROUP)
            .margin_top(design::GAP_RELATED)
            .margin_bottom(design::GAP_RELATED)
            .margin_start(design::GAP_GROUP)
            .margin_end(design::GAP_GROUP)
            .build();

        let rows = gio::ListStore::new::<glib::BoxedAnyObject>();
        let selection = gtk::MultiSelection::new(Some(rows.clone()));
        let weak = Rc::downgrade(self);
        selection.connect_selection_changed(move |sel, start, n| {
            if let Some(h) = weak.upgrade()
                && !h.library.updating.get()
                && let Some(view) = h.library.view.borrow().as_ref()
            {
                h.library.select_after_read.take();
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
                h.chosen_changed();
            }
        });
        let list = gtk::ListView::new(Some(selection.clone()), Some(self.library_lines()));
        list.add_css_class("navigation-sidebar");
        self.open_row_menus(&list);
        // Tab leaves the list instead of stopping at every reference.
        list.set_tab_behavior(gtk::ListTabBehavior::Item);
        let weak = Rc::downgrade(self);
        list.connect_activate(move |_, i| {
            let Some(h) = weak.upgrade() else { return };
            let item = h
                .library
                .view
                .borrow()
                .as_ref()
                .and_then(|view| view.rows.get(i as usize).map(|row| row.item.clone()));
            if let Some(item) = item {
                h.library.query.borrow_mut().selected = Some(item);
                h.library.pane.set(Some(Pane::Details));
                h.read_library();
                h.render();
            }
        });
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let weak = Rc::downgrade(self);
        scroller.connect_edge_reached(move |scroller, edge| {
            if edge == gtk::PositionType::Bottom
                && let Some(h) = weak.upgrade()
            {
                if h.busy.get() {
                    h.library.page_after_read.replace(Some(scroller.vadjustment()));
                } else {
                    h.more_rows();
                }
            }
        });
        let empty = adw::StatusPage::builder()
            .icon_name(icon(HomeSection::Library))
            .css_classes(["compact"])
            .build();
        let loading = gtk::Spinner::builder()
            .spinning(true)
            .halign(gtk::Align::Center)
            .build();
        let pages = gtk::Stack::new();
        pages.add_named(&loading, Some("loading"));
        pages.add_named(&scroller, Some("rows"));
        pages.add_named(&empty, Some("empty"));
        pages.add_named(&gtk::Box::default(), Some("asked"));

        let count = gtk::Label::builder().css_classes(["numeric", "heading"]).build();
        let mark = gtk::Image::from_icon_name("object-select-symbolic");
        mark.set_accessible_role(gtk::AccessibleRole::Presentation);
        let cite = gtk::Button::new();
        self.on_click(&cite, Self::cite_chosen);
        let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").build();
        let cancel = gtk::Button::builder().css_classes(["flat"]).build();
        self.on_click(&cancel, Self::choose_nothing);
        let bar = gtk::ActionBar::new();
        let several = buttons();
        several.append(&mark);
        several.append(&count);
        several.set_margin_start(design::GAP_RELATED);
        bar.pack_start(&several);
        bar.pack_end(&cancel);
        bar.pack_end(&more);
        bar.pack_end(&cite);

        let banner = adw::Banner::builder().use_markup(false).build();
        let content = adw::ToolbarView::new();
        content.add_top_bar(&strip);
        content.add_top_bar(&banner);
        content.add_top_bar(&notices);
        content.set_content(Some(&pages));
        content.add_bottom_bar(&bar);
        content.set_reveal_bottom_bars(false);

        let pane_title = adw::WindowTitle::new("", "");
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        let name = word("picker-dismiss");
        close.set_tooltip_text(Some(&name));
        close.update_property(&[gtk::accessible::Property::Label(&name)]);
        self.on_click(&close, Self::close_pane);
        let pane_bar = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .show_end_title_buttons(false)
            .show_back_button(false)
            .title_widget(&pane_title)
            .build();
        pane_bar.pack_end(&close);
        let pane_page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_GROUP)
            .margin_top(design::GAP_RELATED)
            .margin_bottom(design::GAP_GROUP)
            .margin_start(design::GAP_GROUP)
            .margin_end(design::GAP_GROUP)
            .build();
        let pane = adw::ToolbarView::new();
        pane.add_top_bar(&pane_bar);
        pane.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .child(&pane_page)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .build(),
        ));
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape
                && let Some(home) = weak.upgrade()
            {
                home.close_pane();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        pane.add_controller(keys);

        let root = adw::OverlaySplitView::builder()
            .content(&content)
            .sidebar(&pane)
            .sidebar_position(gtk::PackType::End)
            .show_sidebar(false)
            // Only the button and a double click open it: the edge of the window is for scrolling.
            .enable_show_gesture(false)
            // A narrower window lays them over the list instead of closing them.
            .pin_sidebar(true)
            .min_sidebar_width(300.0)
            .max_sidebar_width(420.0)
            .sidebar_width_fraction(0.42)
            .build();
        let weak = Rc::downgrade(self);
        root.connect_show_sidebar_notify(move |split| {
            // A narrow window lets a click beside the pane close it.
            if let Some(home) = weak.upgrade()
                && !split.shows_sidebar()
                && home.library.pane.get().is_some()
            {
                home.close_pane();
            }
        });
        Widgets {
            root,
            list: content,
            banner,
            strip,
            show,
            showing,
            search,
            filter,
            sort,
            add,
            notices,
            pages,
            rows,
            lines: RefCell::default(),
            selection,
            rows_view: list,
            empty,
            count,
            cite,
            more,
            cancel,
            pane_title,
            pane_page,
            drawn: RefCell::default(),
        }
    }

    /// The list's rows: a title, a quiet line, and for what an AI app added, who added it, Keep and Remove.
    fn library_lines(self: &Rc<Self>) -> gtk::SignalListItemFactory {
        let factory = gtk::SignalListItemFactory::new();
        let weak = Rc::downgrade(self);
        factory.connect_setup(move |_, obj| {
            let Some(item) = obj.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let lines = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .hexpand(true)
                .valign(gtk::Align::Center)
                .build();
            for (count, classes) in [(2, vec![]), (1, vec!["dim-label", "caption"]), (2, vec!["caption"])] {
                lines.append(
                    &gtk::Label::builder()
                        .xalign(0.0)
                        .wrap(count > 1)
                        .wrap_mode(gtk::pango::WrapMode::WordChar)
                        .lines(count)
                        .ellipsize(gtk::pango::EllipsizeMode::End)
                        .css_classes(classes)
                        .build(),
                );
            }
            let row = gtk::Box::builder()
                .spacing(design::GAP_GROUP)
                .margin_top(design::GAP_RELATED)
                .margin_bottom(design::GAP_RELATED)
                .margin_start(design::GAP_RELATED)
                .margin_end(design::GAP_RELATED)
                .build();
            row.append(&lines);
            row.append(
                &gtk::Image::builder()
                    .icon_name("x-office-document-symbolic")
                    .css_classes(["dim-label"])
                    .build(),
            );
            let decisions = buttons();
            for (label, remove) in [("ai-add-keep", false), ("ai-add-remove", true)] {
                let button = button(&word(label), false);
                button.set_valign(gtk::Align::Center);
                let (weak, item) = (weak.clone(), item.downgrade());
                button.connect_clicked(move |_| {
                    let line = item
                        .upgrade()
                        .and_then(|item| item.item())
                        .and_downcast::<glib::BoxedAnyObject>()
                        .map(|line| line.borrow::<Line>().clone());
                    if let (Some(home), Some(line)) = (weak.upgrade(), line)
                        && let Some((id, detail)) = line.review
                    {
                        if remove {
                            home.confirm_removal(id, &line.title, &detail);
                        } else {
                            home.review_addition(AiAdditionDecision::Keep { id });
                        }
                    }
                });
                decisions.append(&button);
            }
            row.append(&decisions);
            item.set_child(Some(&row));
        });
        factory.connect_bind(|_, obj| {
            let Some(item) = obj.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let Some(line) = item.item().and_downcast::<glib::BoxedAnyObject>() else {
                return;
            };
            let line = line.borrow::<Line>();
            let review = line.review.as_ref().map(|(_, detail)| detail.as_str());
            let mut parts = std::iter::successors(item.child().and_then(|row| row.first_child()), |part| {
                part.next_sibling()
            });
            let labels = parts.next().and_then(|lines| lines.first_child());
            for (label, text) in std::iter::successors(labels, |label| label.next_sibling()).zip([
                Some(line.title.as_str()),
                Some(line.detail.as_str()),
                review,
            ]) {
                label.set_visible(text.is_some_and(|text| !text.is_empty()));
                if let Some(label) = label.downcast_ref::<gtk::Label>() {
                    label.set_label(text.unwrap_or_default());
                }
            }
            if let Some(pdf) = parts.next() {
                pdf.set_visible(line.pdf);
            }
            if let Some(decisions) = parts.next() {
                decisions.set_visible(review.is_some());
            }
            let spoken: Vec<_> = [line.title.as_str(), &line.detail].into_iter().chain(review).collect();
            item.set_accessible_label(&spoken.join("\n"));
        });
        factory
    }

    fn open_row_menus(self: &Rc<Self>, list: &gtk::ListView) {
        let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        let weak = Rc::downgrade(self);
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
            home.show_row_menu(&list, x, y);
        });
        list.add_controller(click);
        // GTK's Select All stops at loaded rows. Refresh keeps focus after a click.
        for widget in [list.upcast_ref::<gtk::Widget>(), self.refresh.upcast_ref()] {
            let keys = gtk::ShortcutController::new();
            let weak = Rc::downgrade(self);
            keys.set_propagation_phase(gtk::PropagationPhase::Capture);
            keys.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string("<Control>a"),
                Some(gtk::CallbackAction::new(move |_, _| {
                    if let Some(home) = weak.upgrade()
                        && home.section.get() == HomeSection::Library
                    {
                        home.select_all();
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                })),
            ));
            widget.add_controller(keys);
        }
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |keys, key, _, modifiers| {
            let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
            // Escape takes away what stands beside the list, then ends choosing.
            if key == gdk::Key::Escape
                && modifiers.is_empty()
                && let Some(home) = weak.upgrade()
                && home.library.pane.get().is_some()
            {
                home.close_pane();
                return glib::Propagation::Stop;
            }
            if key == gdk::Key::Escape
                && modifiers.is_empty()
                && let Some(home) = weak.upgrade()
                && (home.library.choosing_all.get()
                    || home.library.select_after_read.borrow().is_some()
                    || !home.library.chosen.borrow().is_empty())
            {
                home.choose_nothing();
                return glib::Propagation::Stop;
            }
            let asked = key == gdk::Key::Menu || key == gdk::Key::F10 && modifiers == gdk::ModifierType::SHIFT_MASK;
            let focus = keys.widget().and_then(|list| list.focus_child());
            if let (true, Some(home), Some(list), Some(row)) = (asked, weak.upgrade(), keys.widget(), focus)
                && let Some(at) = row.compute_bounds(&list)
            {
                home.show_row_menu(&list, (at.x() + at.width() / 2.0).into(), (at.y() + at.height()).into());
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        list.add_controller(keys);
    }

    /// The keyboard in the search field, with its words selected to type over.
    pub(super) fn find_in_library(&self) {
        if let Some(widgets) = self.library.widgets.get() {
            widgets.search.grab_focus();
        }
    }

    fn choose_nothing(self: &Rc<Self>) {
        self.library.select_after_read.take();
        self.library.choosing_all.set(false);
        self.library.chosen.borrow_mut().clear();
        if let Some(w) = self.library.widgets.get() {
            self.library.updating.set(true);
            w.selection.unselect_all();
            self.library.updating.set(false);
        }
        self.chosen_changed();
        self.focus_list();
    }

    /// The details follow the one reference that is chosen, and leave for none or several.
    fn chosen_changed(self: &Rc<Self>) {
        let one = match self.library.ids().as_slice() {
            [item] => Some(item.clone()),
            _ => None,
        };
        let same = self.library.query.borrow().selected == one;
        self.library.query.borrow_mut().selected = one.clone();
        match self.library.pane.get() {
            Some(Pane::Details) if one.is_some() && !same => self.read_library(),
            Some(Pane::Details) if one.is_none() => self.library.pane.set(None),
            Some(Pane::Check) => self.library.pane.set(None),
            _ => {}
        }
        self.draw_chosen();
        self.draw_pane();
    }

    pub(super) fn close_pane(self: &Rc<Self>) {
        if self.library.pane.take() == Some(Pane::Review) {
            self.reviewing.take();
        }
        self.draw_pane();
        if !self.details.has_focus() {
            self.focus_list();
        }
    }

    /// The keyboard goes on from the chosen reference.
    fn focus_list(&self) {
        let (Some(w), Some(view)) = (self.library.widgets.get(), &*self.library.view.borrow()) else {
            return;
        };
        let chosen = self.library.chosen.borrow();
        match view.rows.iter().position(|row| chosen.contains(&row.item)) {
            Some(at) => w.rows_view.scroll_to(at as u32, gtk::ListScrollFlags::FOCUS, None),
            None => {
                w.rows_view.grab_focus();
            }
        }
    }

    /// The Details button: what stands beside the list goes, or the chosen reference's details come.
    pub(super) fn toggle_pane(self: &Rc<Self>) {
        if self.library.pane.get().is_some() {
            return self.close_pane();
        }
        if self.library.query.borrow().selected.is_some() {
            self.library.pane.set(Some(Pane::Details));
            self.read_library();
        }
        self.draw_pane();
    }

    pub(super) fn show_check(self: &Rc<Self>) {
        self.library.pane.set(Some(Pane::Check));
        self.draw_pane();
    }

    /// A list of the library by itself, as the picker and the panel's menu ask for one.
    pub(super) fn show_list(self: &Rc<Self>, list: HomeLibraryListId) {
        self.filter_library(|query| {
            *query = HomeLibraryQuery {
                list: Some(list),
                ..Default::default()
            }
        });
    }

    fn cite_chosen(self: &Rc<Self>) {
        self.run(HomeWork::CopyCitation {
            items: self.library.ids(),
            app: self.library.app(),
        });
    }

    fn review_addition(self: &Rc<Self>, decision: AiAdditionDecision) {
        if self.after_reading(|| {
            let decision = decision.clone();
            Box::new(move |home| home.review_addition(decision.clone()))
        }) {
            return;
        }
        self.busy.set(true);
        let destination = HomeSection::Library;
        self.messages.borrow_mut()[slot(destination)] = None;
        self.render();
        let home = self.clone();
        glib::spawn_future_local(async move {
            let change = SystemReferenceChange::ReviewAiAddition { decision };
            let result = home
                .call(move |stream| {
                    stream.change_reference(&change)?;
                    stream.ai_additions(0)
                })
                .await;
            match result {
                Ok(state) => crate::tray::set_ai_additions(&state),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                Err(error) => home.messages.borrow_mut()[slot(destination)] = Some(problem(&error)),
            }
            // Removing one changes how many references there are.
            home.overview_stale.set(true);
            home.library.stale.set(true);
            home.end(destination);
        });
    }

    fn confirm_removal(self: &Rc<Self>, id: String, title: &str, detail: &str) {
        let dialog = adw::AlertDialog::new(Some(title), Some(detail));
        dialog.set_heading_use_markup(false);
        dialog.set_body_use_markup(false);
        dialog.add_responses(&[("cancel", &word("writing-cancel")), ("remove", &word("ai-add-remove"))]);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        let home = self.clone();
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&home.window)).await == "remove" {
                home.review_addition(AiAdditionDecision::Remove { id });
            }
        });
    }

    /// Chooses every match, or says how many can be chosen at once.
    pub(super) fn select_all(self: &Rc<Self>) {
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
        let several = view.sources.len() > 1;
        let lines = view
            .rows
            .iter()
            .map(|r| {
                let sources = view
                    .sources
                    .iter()
                    .filter(|s| several && r.sources.contains(&s.id))
                    .map(|s| s.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                Line {
                    title: r.title.clone(),
                    detail: [&r.author, &r.year, &r.key, &sources]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(" · "),
                    review: r
                        .to_review
                        .as_ref()
                        .map(|review| (review.id.clone(), review.detail.clone())),
                    pdf: r.has_pdf,
                }
            })
            .collect::<Vec<_>>();
        let before = w.lines.replace(lines);
        let lines = w.lines.borrow();
        let same = lines.iter().zip(&before).take_while(|(new, old)| new == old).count();
        if same < lines.len() || same < before.len() {
            let new: Vec<_> = lines[same..].iter().cloned().map(glib::BoxedAnyObject::new).collect();
            w.rows.splice(same as u32, (before.len() - same) as u32, &new);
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
        if view.rows.is_empty() && w.pages.focus_child().is_some() {
            w.search.grab_focus();
        }
        self.library.updating.set(false);
    }

    /// Scroll to the reference that a change left chosen.
    fn show_chosen(&self) {
        let (Some(w), Some(view)) = (self.library.widgets.get(), &*self.library.view.borrow()) else {
            return;
        };
        let chosen = self.library.chosen.borrow();
        if let Some(at) = view.rows.iter().position(|row| chosen.contains(&row.item)) {
            w.rows_view.scroll_to(at as u32, gtk::ListScrollFlags::NONE, None);
        }
    }

    /// Draw the Library from the window's state. Its widgets stay, so nothing jumps while it is read.
    pub(super) fn library_page(self: &Rc<Self>, model: &HomeModel) -> gtk::Widget {
        let w = self.library.widgets.get_or_init(|| self.library_widgets());
        let overview = self.overview.borrow();
        let message = self.messages.borrow()[slot(HomeSection::Library)].clone();
        // An empty page says the problem itself.
        let said = |text: &String| {
            let view = self.library.view.borrow();
            view.as_ref()
                .is_some_and(|view| view.rows.is_empty() && view.matches == *text)
        };
        let shown = message.or_else(|| overview.as_ref()?.problem.clone().filter(|text| !said(text)));
        if let Some(text) = &shown {
            w.banner.set_title(text);
        }
        w.banner.set_revealed(shown.is_some());
        while let Some(child) = w.notices.first_child() {
            w.notices.remove(&child);
        }
        if let Some(receipt) = self.receipt.borrow().as_ref() {
            w.notices.append(&self.receipt_row(&model.words, receipt));
        }
        let view = self.library.view.borrow();
        w.strip.set_sensitive(view.is_some());
        if let Some(view) = view.as_ref() {
            self.draw_strip(w, model, view);
            self.draw_notes(w, view);
            self.draw_empty(w, view);
        }
        w.notices.set_visible(w.notices.first_child().is_some());
        w.pages.set_visible_child_name(match view.as_ref() {
            None => "loading",
            // A question about an addition stands alone: there is nothing to list yet.
            Some(view) if view.rows.is_empty() && self.library.asked.borrow().is_some() => "asked",
            Some(view) if view.rows.is_empty() => "empty",
            Some(_) => "rows",
        });
        drop(view);
        self.draw_chosen();
        self.draw_pane();
        // The button that opened a form can be gone after its save. The keyboard continues in the list.
        if GtkWindowExt::focus(&self.window).is_none() {
            self.focus_list();
        }
        w.root.clone().upcast()
    }

    /// Which list, the search in it, how it is filtered and sorted, and what can be added.
    fn draw_strip(self: &Rc<Self>, w: &Widgets, model: &HomeModel, view: &HomeLibraryView) {
        let words = &view.words;
        let query = self.library.query.borrow();
        let search = &w.search;
        search.set_placeholder_text(Some(&words.search));
        search.update_property(&[gtk::accessible::Property::Label(&words.search)]);
        if search.text() != query.query {
            self.library.updating_search.set(true);
            search.set_text(&query.query);
            self.library.updating_search.set(false);
        }
        let actions = gio::SimpleActionGroup::new();
        let command = |menu: &gio::Menu, id: &str, label: &str, enabled: bool, run: Run| {
            self.action(&actions, id, run);
            if let Some(action) = actions.lookup_action(id).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(enabled);
            }
            menu.append(Some(label), Some(&format!("home.{id}")));
        };
        let any = words.all.as_str();

        let lists = gio::Menu::new();
        let titles: Vec<_> = view
            .lists
            .iter()
            .map(|list| (Some(list.id.clone()), format!("{} ({})", list.title, list.count)))
            .collect();
        self.choices(
            (&lists, &actions),
            ("show", ""),
            std::iter::once((None, any)).chain(titles.iter().map(|(id, title)| (id.clone(), title.as_str()))),
            &query.list,
            |home, id| home.filter_library(|query| query.list = id),
        );
        let list = view.lists.iter().find(|list| Some(&list.id) == query.list.as_ref());
        let list_known = list.is_some() || query.list.is_none();
        let list = list.map_or(any, |list| &list.title);
        // A document that left the history keeps its name over the empty list.
        if list_known {
            w.showing.set_label(list);
            // Beside open details a short name stays whole, and a long one keeps its start.
            w.showing.set_width_chars(list.chars().count().min(7) as i32);
        }
        name_button(&w.show, &format!("{}, {}", words.show, w.showing.label()));
        w.show.set_tooltip_text(Some(&words.show));

        let filters = gio::Menu::new();
        if view.sources.len() > 1 {
            self.choices(
                (&filters, &actions),
                ("source", &words.source),
                std::iter::once((None, any)).chain(view.sources.iter().map(|s| (Some(s.id.clone()), s.name.as_str()))),
                &query.source,
                |home, id| home.filter_library(|query| query.source = id),
            );
        }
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
        let clear = gio::Menu::new();
        command(
            &clear,
            "clear",
            &words.clear_filters,
            self.library.filtered(),
            Box::new(Self::clear_filters),
        );
        filters.append_section(None, &clear);
        w.filter.set_label(&words.filter);
        // A filter that hides references shows that it is on.
        if query.source.is_some() || query.year.is_some() || query.pdf.is_some() {
            w.filter.add_css_class("accent");
        } else {
            w.filter.remove_css_class("accent");
        }

        let order = gio::Menu::new();
        self.choices(
            (&order, &actions),
            ("sort", ""),
            view.sorts.iter().map(|row| (row.sort, row.title.as_str())),
            &view.sort,
            |home, value| {
                home.library.query.borrow_mut().sort = Some(value);
                home.read_library();
            },
        );
        w.sort.set_tooltip_text(Some(&words.sort));
        name_button(&w.sort, &words.sort);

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
        w.add.set_tooltip_text(Some(&words.add_menu));
        name_button(&w.add, &words.add_menu);
        w.strip.insert_action_group("home", Some(&actions));
        for (button, menu) in [
            (&w.show, &lists),
            (&w.filter, &filters),
            (&w.sort, &order),
            (&w.add, &add),
        ] {
            refill(button, menu);
        }
    }

    /// Above the rows, only while there is something to say or to answer.
    fn draw_notes(self: &Rc<Self>, w: &Widgets, view: &HomeLibraryView) {
        if let Some((id, title, text)) = self.library.asked.borrow().as_ref() {
            let line = adw::ActionRow::builder()
                .title(title)
                .subtitle(text)
                .use_markup(false)
                .build();
            for (label, add) in [("ai-add-confirm-yes", true), ("ai-add-confirm-no", false)] {
                let answer = button(&word(label), false);
                answer.set_valign(gtk::Align::Center);
                let id = id.clone();
                self.on_click(&answer, move |home| {
                    let id = id.clone();
                    home.review_addition(if add {
                        AiAdditionDecision::Add { id }
                    } else {
                        AiAdditionDecision::DontAdd { id }
                    })
                });
                line.add_suffix(&answer);
            }
            let group = adw::PreferencesGroup::new();
            group.add(&line);
            w.notices.append(&group);
        }
        if view.note.is_some() || view.keep_all.is_some() {
            let line = buttons();
            let note = dim(view.note.as_deref().unwrap_or_default());
            note.set_hexpand(true);
            line.append(&note);
            if let Some(batch) = view.keep_all.clone() {
                let keep = button(&word("ai-add-keep-all"), false);
                keep.set_valign(gtk::Align::Center);
                self.on_click(&keep, move |home| home.review_addition(batch.clone()));
                line.append(&keep);
            }
            w.notices.append(&line);
        }
    }

    fn draw_empty(self: &Rc<Self>, w: &Widgets, view: &HomeLibraryView) {
        w.empty.set_title(&glib::markup_escape_text(&view.matches));
        let (label, run): (&str, fn(&Rc<Self>)) = if self.library.filtered() {
            (&view.words.clear_filters, Self::clear_filters)
        } else if view.can_add && self.library.query.borrow().list.is_none() {
            (&view.words.add, Self::new_reference)
        } else {
            return w.empty.set_child(gtk::Widget::NONE);
        };
        if w.empty
            .child()
            .and_downcast::<gtk::Button>()
            .and_then(|now| now.label())
            .as_deref()
            == Some(label)
        {
            return;
        }
        let next = button(label, false);
        next.add_css_class("pill");
        next.set_halign(gtk::Align::Center);
        self.on_click(&next, run);
        w.empty.set_child(Some(&next));
    }

    fn clear_filters(self: &Rc<Self>) {
        self.filter_library(|query| {
            *query = HomeLibraryQuery {
                list: query.list.take(),
                sort: query.sort,
                ..Default::default()
            }
        });
    }

    /// What can be done with `items`, the same in every menu.
    fn reference_menu(
        self: &Rc<Self>,
        view: &HomeLibraryView,
        items: &[ItemRef],
    ) -> (gio::Menu, gio::SimpleActionGroup) {
        let words = &view.words;
        let actions = gio::SimpleActionGroup::new();
        let (all, main, rest) = (gio::Menu::new(), gio::Menu::new(), gio::Menu::new());
        let command = |menu: &gio::Menu, id: &str, label: &str, run: Run| {
            self.action(&actions, id, run);
            menu.append(Some(label), Some(&format!("refs.{id}")));
        };
        command(&main, "cite", &words.cite, Box::new(Self::cite_chosen));
        if let [item] = items
            && let Some(row) = view.rows.iter().find(|row| row.item == *item)
        {
            if row.can_open {
                let item = item.clone();
                command(
                    &main,
                    "open",
                    &words.open,
                    Box::new(move |home| home.run(HomeWork::OpenReference { item: item.clone() })),
                );
            }
            if row.can_attach {
                let (row, prompt) = (row.clone(), words.attach_pdf.clone());
                command(
                    &main,
                    "attach",
                    &words.attach_pdf,
                    Box::new(move |home| home.attach_pdf(&row, &prompt)),
                );
            }
        }
        if let Some(model) = self.model.borrow().as_ref() {
            let chosen = items.to_vec();
            command(
                &rest,
                "bibliography",
                &model.words.copy_bibliography,
                Box::new(move |home| {
                    home.run(HomeWork::ReviewBibliography {
                        items: chosen.clone(),
                        style: None,
                    })
                }),
            );
            let exports = gio::Menu::new();
            for (index, export) in model.exports.iter().enumerate() {
                let (items, choice) = (items.to_vec(), export.clone());
                command(
                    &exports,
                    &format!("export{index}"),
                    &export.label,
                    Box::new(move |home| home.export_references(items.clone(), &choice)),
                );
            }
            rest.append_submenu(Some(&words.export), &exports);
        }
        let chosen = items.to_vec();
        command(
            &rest,
            "share",
            &words.share,
            Box::new(move |home| home.share_options(HomePackSource::Selection { items: chosen.clone() }, None)),
        );
        all.append_section(None, &main);
        all.append_section(None, &rest);
        (all, actions)
    }

    /// The bar for several references, and the header's buttons that need a chosen one.
    fn draw_chosen(self: &Rc<Self>) {
        self.share.set_sensitive(self.shown().is_some());
        let Some(w) = self.library.widgets.get() else { return };
        let state = self.library.view.borrow();
        let Some(view) = state.as_ref() else { return };
        let ids = self.library.ids();
        w.list.set_reveal_bottom_bars(ids.len() > 1);
        if ids.len() < 2 {
            return;
        }
        w.count.set_label(&ids.len().to_string());
        w.cite.set_label(&view.words.cite);
        w.cancel.set_label(&view.words.cancel);
        let name = word("picker-more");
        w.more.set_tooltip_text(Some(&name));
        name_button(&w.more, &name);
        let (menu, actions) = self.reference_menu(view, &ids);
        w.more.insert_action_group("refs", Some(&actions));
        refill(&w.more, &menu);
    }

    /// The reference's details, what a check found, or a change to read before it is made.
    pub(super) fn draw_pane(self: &Rc<Self>) {
        let Some(w) = self.library.widgets.get() else { return };
        let index = slot(HomeSection::Library);
        let selected = self.library.query.borrow().selected.clone();
        let gone = match self.library.pane.get() {
            Some(Pane::Details) => selected.is_none(),
            Some(Pane::Check) => self.reports.borrow()[index].is_none(),
            Some(Pane::Review) => self.reviewing.borrow().is_none(),
            None => false,
        };
        if gone {
            self.library.pane.set(None);
        }
        let pane = self.library.pane.get();
        let library = self.section.get() == HomeSection::Library;
        self.details.set_active(library && pane.is_some());
        self.details
            .set_sensitive(library && (pane.is_some() || selected.is_some()));
        if w.root.shows_sidebar() != pane.is_some() {
            w.root.set_show_sidebar(pane.is_some());
        }
        let (state, model) = (self.library.view.borrow(), self.model.borrow());
        let (Some(view), Some(model), Some(pane)) = (state.as_ref(), model.as_ref(), pane) else {
            // Opened again, it never shows the reference from last time first.
            w.pane_page.set_sensitive(false);
            w.drawn.take();
            return;
        };
        let check = word("home-check-library");
        w.pane_title.set_title(match pane {
            Pane::Details => &view.words.details,
            Pane::Check => &check,
            Pane::Review => &model.words.review_changes,
        });
        let row = view
            .selected
            .as_ref()
            .filter(|row| Some(&row.item) == selected.as_ref());
        let drawn = match (pane, row) {
            (Pane::Details, Some(row)) => serde_json::to_string(row).ok(),
            // The last reference's details stay until the next one's are here.
            (Pane::Details, None) if self.busy.get() && w.drawn.borrow().is_some() => {
                w.pane_page.set_sensitive(false);
                return;
            }
            _ => None,
        };
        w.pane_page.set_sensitive(true);
        if drawn.is_some() && *w.drawn.borrow() == drawn {
            return;
        }
        w.drawn.replace(drawn);
        while let Some(child) = w.pane_page.first_child() {
            w.pane_page.remove(&child);
        }
        match pane {
            Pane::Details => {
                if let Some(row) = row {
                    self.draw_details(w, view, row);
                }
            }
            Pane::Check => {
                if let Some(report) = &self.reports.borrow()[index] {
                    let actions = gio::SimpleActionGroup::new();
                    w.pane_page.insert_action_group("home", Some(&actions));
                    self.report(&w.pane_page, model, &actions, report, false);
                }
            }
            Pane::Review => {
                if let Some(review) = self.inline_review(model, None) {
                    w.pane_page.append(&review);
                }
            }
        }
    }

    // Recheck the button when the read finishes. A changed selection disables or removes it.
    pub(super) fn defer_details(&self, button: &gtk::Button) -> bool {
        self.library.pane.get() == Some(Pane::Details)
            && self
                .library
                .widgets
                .get()
                .is_some_and(|w| button.is_ancestor(&w.pane_page))
            && self.after_reading(|| {
                let button = button.downgrade();
                Box::new(move |home| {
                    if let Some(button) = button.upgrade().filter(|b| b.is_sensitive() && b.root().is_some()) {
                        button.emit_clicked();
                    } else if home.library.stale.get() {
                        home.refresh();
                    }
                })
            })
    }

    fn draw_details(self: &Rc<Self>, w: &Widgets, view: &HomeLibraryView, row: &HomeLibraryRow) {
        let words = &view.words;
        // What a person does with a reference stays in sight above a long abstract.
        let tools = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .justify(adw::JustifyMode::Fill)
            .justify_last_line(true)
            .build();
        let cite = button(&words.cite, false);
        let item = row.item.clone();
        self.on_click(&cite, move |home| {
            home.run(HomeWork::CopyCitation {
                items: vec![item.clone()],
                app: home.library.app(),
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
            let (row, prompt) = (row.clone(), words.attach_pdf.clone());
            self.on_click(&attach, move |home| home.attach_pdf(&row, &prompt));
            tools.append(&attach);
        }
        // The reference is changed where it is kept.
        if let Some(edit) = &row.edit {
            tools.append(&self.home_action(edit, None));
        }
        w.pane_page.append(&tools);
        let details = adw::PreferencesGroup::new();
        for property in &row.details {
            let line = adw::ActionRow::builder()
                .use_markup(false)
                .title(&property.label)
                .css_classes(["property"])
                .build();
            if let Some(link) = &property.link {
                let open = gtk::LinkButton::with_label(link, &property.value);
                open.connect_activate_link(|link| (!link.is_sensitive() || link.root().is_none()).into());
                open.set_valign(gtk::Align::Center);
                if let Some(text) = open.child().and_downcast::<gtk::Label>() {
                    text.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                    text.set_max_width_chars(30);
                }
                line.add_suffix(&open);
                line.set_activatable_widget(Some(&open));
            } else {
                line.set_subtitle(&property.value);
                line.set_subtitle_selectable(true);
            }
            details.add(&line);
        }
        w.pane_page.append(&details);
    }

    /// The window's menu while the Library shows: what can be done with all of it, then Ibis's own.
    pub(super) fn library_menu(self: &Rc<Self>, menu: &gio::Menu) {
        let state = self.library.view.borrow();
        let Some(view) = state.as_ref() else { return };
        let actions = gio::SimpleActionGroup::new();
        let command = |menu: &gio::Menu, id: &str, label: &str, enabled: bool, run: Run| {
            self.action(&actions, id, run);
            if let Some(action) = actions.lookup_action(id).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(enabled);
            }
            menu.append(Some(label), Some(&format!("library.{id}")));
        };
        let list = gio::Menu::new();
        command(
            &list,
            "all",
            &view.words.select_all,
            view.can_select_all,
            Box::new(Self::select_all),
        );
        if let Some(undo) = &view.undo {
            let change = undo.change.clone();
            command(
                &list,
                "undo",
                &undo.label,
                true,
                Box::new(move |home| home.change_library(HomeLibraryChange::Undo { change: change.clone() })),
            );
        }
        menu.append_section(None, &list);
        if let Some(overview) = self.overview.borrow().as_ref().filter(|now| !now.actions.is_empty()) {
            let tools = gio::Menu::new();
            for (index, action) in overview.actions.iter().enumerate() {
                let run = action.clone();
                command(
                    &tools,
                    &format!("tool{index}"),
                    &action.label,
                    true,
                    Box::new(move |home| {
                        home.library.pane.set(None);
                        home.activate_home_action(run.clone(), None)
                    }),
                );
            }
            if self.reports.borrow()[slot(HomeSection::Library)].is_some() {
                command(
                    &tools,
                    "results",
                    &view.words.check_results,
                    true,
                    Box::new(Self::show_check),
                );
            }
            menu.append_section(Some(&plain(&overview.checked)), &tools);
        }
        self.menu.insert_action_group("library", Some(&actions));
    }

    /// Right-click, the Menu key or Shift+F10: the commands for the chosen references.
    fn show_row_menu(self: &Rc<Self>, list: &gtk::Widget, x: f64, y: f64) {
        let state = self.library.view.borrow();
        let ids = self.library.ids();
        let Some(view) = state.as_ref().filter(|_| !ids.is_empty()) else {
            return;
        };
        let (menu, actions) = self.reference_menu(view, &ids);
        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        popover.insert_action_group("refs", Some(&actions));
        popover.connect_map(|menu| crate::name_menu_items(menu.upcast_ref()));
        popover.set_parent(list);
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
            let item = gio::MenuItem::new(Some(&plain(label)), None);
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
            self.library.clear_requests();
            query.offset = 0;
            query.selected = None;
            self.library.chosen.borrow_mut().clear();
        }
        if self.library.pane.get() != Some(Pane::Review) {
            self.library.pane.set(None);
        }
        // The first read waits for the window's words.
        if self.model.borrow().is_some() {
            self.read_library();
            self.render();
        }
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
    fn attach_pdf(self: &Rc<Self>, row: &HomeLibraryRow, prompt: &str) {
        let prompt = prompt.trim_end_matches('…');
        let dialog = gtk::FileDialog::builder()
            .title(prompt)
            .accept_label(prompt)
            .default_filter(&crate::settings::files_named(&["pdf"]))
            .build();
        let home = Rc::downgrade(self);
        let (item, title) = (row.item.clone(), row.title.clone());
        let (author, year) = (row.author.clone(), row.year.clone());
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            if let Some(home) = home.upgrade()
                && let Some(path) = chosen.ok().and_then(crate::local_path)
            {
                home.change_library(HomeLibraryChange::AttachPdf {
                    item,
                    title,
                    author,
                    year,
                    path,
                });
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
                    .filter_map(crate::local_path)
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

/// Gives a button the menu as it is now. One that is open stays as the person sees it.
pub(super) fn refill(button: &gtk::MenuButton, menu: &gio::Menu) {
    if button.popover().is_none_or(|open| !open.is_visible()) {
        button.set_menu_model(Some(menu));
        spoken(button.clone());
    }
}

fn name_button(button: &gtk::MenuButton, name: &str) {
    button.update_property(&[gtk::accessible::Property::Label(name)]);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_all_only_follows_the_same_query() {
        let library = Browser::default();
        library.select_after_read.replace(Some(library.query.borrow().clone()));
        assert!(library.take_select_all());
        library.select_after_read.replace(Some(library.query.borrow().clone()));
        library.query.borrow_mut().query = "DNA".into();
        assert!(!library.take_select_all());
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn paging_stops_if_the_reader_scrolled_back() {
        let library = Browser::default();
        let scroll = gtk::Adjustment::new(90.0, 0.0, 100.0, 1.0, 10.0, 10.0);
        library.page_after_read.replace(Some(scroll.clone()));
        assert!(library.still_at_bottom());
        assert!(!library.still_at_bottom());
        library.page_after_read.replace(Some(scroll.clone()));
        scroll.set_value(50.0);
        assert!(!library.still_at_bottom());
    }
}

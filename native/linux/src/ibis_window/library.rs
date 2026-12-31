//! The Library: one list that fills the window. A reference's details, or what
//! Check Library found, stand beside it while they are wanted.
use super::*;
use ibis_core::contract::home::{
    HomeBasis, HomeLibraryChange, HomeLibraryListId, HomeLibraryOverview, HomeLibraryPdf, HomeLibraryQuery, HomeLibraryRow, HomeLibraryView, UndoOffer,
};
use ibis_core::contract::system_actions::AiAdditionConfirmation;

/// What stands beside the list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pane {
    Details,
    Card,
    Check,
    /// A change to the library's file, shown before it is made.
    Review,
}

#[derive(Default)]
pub(super) struct Browser {
    pub query: RefCell<HomeLibraryQuery>,
    pub form_destination: RefCell<Option<HomeLibraryOverview>>,
    view: RefCell<Option<HomeLibraryView>>,
    widgets: std::cell::OnceCell<Widgets>,
    pub chosen: RefCell<std::collections::BTreeSet<ItemRef>>,
    /// Select All is on its way. A newer click on the list wins over it.
    choosing_all: Cell<bool>,
    select_after_read: RefCell<Option<HomeLibraryQuery>>,
    page_after_read: RefCell<Option<gtk::Adjustment>>,
    updating: Cell<bool>,
    pub pane: Cell<Option<Pane>>,
    pub page: RefCell<Option<Box<ibis_core::contract::home::HomeCard>>>,
    pub stale: Cell<bool>,
    /// What a change did, until the list that offers its Undo is read.
    pub done: RefCell<Option<(String, Option<Fingerprint>, bool)>>,
    pub problem: RefCell<Option<String>>,
    /// Each AI request carries the actions offered for this review.
    asked: RefCell<Vec<AiAdditionConfirmation>>,
    /// The page asks again soon for what a read beside it finds.
    pub waiting: Cell<bool>,
    pub reading: Cell<bool>,
    pub pending: RefCell<std::collections::VecDeque<HomeLibraryChange>>,
    pub source_generation: Cell<u64>,
    /// The message shown is the receipt of a file just written.
    pub wrote: Cell<bool>,
    /// Of the rows on the page. It outlives the overview, which goes before the rows do.
    pub basis: RefCell<Option<HomeBasis>>,
    pub card: RefCell<Option<Rc<super::card::Sheet>>>,
    pub intake: RefCell<Option<adw::Dialog>>,
    pub saves: RefCell<std::collections::VecDeque<(adw::Dialog, gtk::Label, HomeWork)>>,
    pub saving: RefCell<Option<(adw::Dialog, gtk::Label)>>,
    updating_search: Cell<bool>,
}

pub(super) type Run = Box<dyn Fn(&Rc<Home>)>;

fn attachment(row: HomeLibraryRow, path: String) -> HomeLibraryChange {
    HomeLibraryChange::AttachPdf {
        item: row.item,
        title: row.title,
        author: row.author,
        year: row.year,
        path,
    }
}

fn undo_action(undo: &UndoOffer) -> Run {
    let change = undo.change.clone();
    Box::new(move |home| home.change_library(HomeLibraryChange::Undo { change: change.clone() }))
}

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
    item: ItemRef,
    title: String,
    detail: String,
    show_key: bool,
    /// What Keep and Remove send, and which app added it.
    review: Option<(String, String)>,
    pdf: bool,
    last: bool,
}

struct Widgets {
    root: adw::OverlaySplitView,
    strip: gtk::Box,
    search: gtk::SearchEntry,
    filter: gtk::MenuButton,
    add: gtk::MenuButton,
    /// Requests can outnumber the references already added. Both lists scroll.
    notices: gtk::ScrolledWindow,
    pages: gtk::Stack,
    rows: gio::ListStore,
    lines: RefCell<Vec<Line>>,
    selection: gtk::MultiSelection,
    rows_view: gtk::ListView,
    empty: adw::StatusPage,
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
        self.select_after_read.take().is_some_and(|mut query| {
            // Select All waits for the new reading. Switching libraries clears the queue.
            let current = self.query.borrow();
            query.revision = current.revision;
            query == *current
        })
    }

    fn still_at_bottom(&self) -> bool {
        self.page_after_read
            .take()
            .is_some_and(|a| a.value() + a.page_size() >= a.upper())
    }

    /// The question behind the list, once it has rows.
    pub(super) fn listed(&self) -> Option<HomeLibraryQuery> {
        self.view.borrow().as_ref().filter(|view| !view.rows.is_empty())?;
        Some(self.query.borrow().clone())
    }

    pub(super) fn ids(&self) -> Vec<ItemRef> {
        self.chosen.borrow().iter().cloned().collect()
    }

    /// How many references the list has. An empty one says so in its place.
    pub(super) fn matches(&self) -> String {
        let state = self.view.borrow();
        let Some(view) = state.as_ref() else {
            return String::new();
        };
        let count = self.chosen.borrow().len();
        let mut title = if count == 0 {
            view.matches.clone()
        } else {
            view.selection_label.replace("%n", &count.to_string())
        };
        for part in [Some(&view.scope), view.note.as_ref()]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
        {
            title.push_str(" · ");
            title.push_str(part);
        }
        title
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
        !query.query.is_empty() || self.view.borrow().as_ref().is_some_and(|view| !view.scope.is_empty())
    }
}

/// One row of the menu for a list or a filter. A menu reads one underscore as an access key.
fn plain(label: &str) -> String {
    label.replace('_', "__")
}

impl Home {
    pub(super) fn library_strip(self: &Rc<Self>) -> gtk::Box {
        self.library
            .widgets
            .get_or_init(|| self.library_widgets())
            .strip
            .clone()
    }

    pub(super) fn library_root(self: &Rc<Self>) -> adw::OverlaySplitView {
        self.library.widgets.get_or_init(|| self.library_widgets()).root.clone()
    }

    /// Another library: nothing of the last one stays in the window or is acted on.
    pub(super) fn forget_library(&self) {
        self.library
            .source_generation
            .set(self.library.source_generation.get() + 1);
        self.library.basis.take();
        // Files can be waiting behind any of the dialogs we are about to close.
        let had_files = !self.library.pending.take().is_empty();
        let ended = had_files
            || self.saving()
            || self.library.card.borrow().is_some()
            || self.library.intake.borrow().is_some();
        self.dismiss_card();
        if let Some(dialog) = self.library.intake.take() {
            dialog.force_close();
        }
        self.library.asked.take();
        self.library.problem.take();
        for (dialog, _, _) in self.library.saves.take() {
            dialog.force_close();
        }
        if let Some((dialog, _)) = self.library.saving.take() {
            dialog.force_close();
        }
        let index = slot(HomeSection::Library);
        self.reports.borrow_mut()[index] = None;
        self.messages.borrow_mut()[index] = ended.then(|| word("home-library-switched"));
        self.library.pane.set(None);
        self.library.page.take();
        self.library.chosen.borrow_mut().clear();
        self.library.clear_requests();
        self.library.view.take();
        self.library.done.take();
        // A file that was written stays, and so does its receipt.
        if !self.library.wrote.get() {
            self.toast.dismiss_all();
        }
        let mut query = self.library.query.borrow_mut();
        let list = query.list.take().filter(|list| {
            !matches!(
                list,
                HomeLibraryListId::CitedIn { .. } | HomeLibraryListId::Collection { .. }
            )
        });
        *query = HomeLibraryQuery {
            list,
            sort: query.sort,
            ..Default::default()
        };
    }

    /// Whether a file dialog or menu belongs to the library still shown, and says so if not.
    pub(super) fn still_shows(self: &Rc<Self>, source: u64) -> bool {
        let same = source == self.library.source_generation.get();
        if !same {
            self.toast_message(&word("home-library-switched"), None, 0);
        }
        same
    }

    /// The same file or choice can hold another library, as when Settings names another one.
    fn show_overview(self: &Rc<Self>, overview: HomeLibraryOverview) {
        let before = self.library.basis.take();
        if before.is_some_and(|old| old.library != overview.basis.library) {
            self.forget_library();
        }
        if let Some(wait) = overview.read_again_ms {
            self.read_library_again(wait);
        }
        self.library.basis.replace(Some(overview.basis.clone()));
        self.overview.replace(Some(overview));
    }

    pub(super) fn accept_files(self: &Rc<Self>) {
        self.accept_files_on(&self.window, None);
    }

    fn accept_files_on(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>, item: Option<&gtk::ListItem>) {
        use ibis_core::contract::system_actions::{DropPlace, DroppedFiles};
        let (place, used, linked) = (Rc::downgrade(self), Rc::downgrade(self), Rc::downgrade(self));
        let target = item.map(|item| item.downgrade());
        let hovered = Rc::new(RefCell::new(None));
        let at_drop = hovered.clone();
        let drop = crate::drops::accept(
            widget,
            move || {
                let home = place.upgrade()?;
                let page = home.section.get();
                // The list recycles its widgets. Keep the bound reference while
                // the engine reads the drop, never a position or the selection.
                let row = if let Some(target) = &target {
                    let item = target.upgrade()?;
                    let line = item.item().and_downcast::<glib::BoxedAnyObject>()?;
                    let view = home.library.view.borrow();
                    let row = view.as_ref()?.rows.get(item.position() as usize)?;
                    if page != HomeSection::Library
                        || row.item != line.borrow::<Line>().item
                        || !at_drop.borrow().as_ref().is_some_and(|(generation, id)| {
                            *generation == home.library.source_generation.get() && id == &row.item
                        })
                    {
                        return None;
                    }
                    Some(row.clone())
                } else {
                    None
                };
                let place = if page == HomeSection::Library {
                    DropPlace::Library
                } else {
                    DropPlace::Window
                };
                Some((place, (page, home.library.source_generation.get(), row)))
            },
            move |(page, source, row), answer| {
                let Some(home) = used.upgrade().filter(|home| home.window.is_visible()) else {
                    return;
                };
                if page == HomeSection::Library && source != home.library.source_generation.get() {
                    return;
                }
                let refused = match answer {
                    Ok(DroppedFiles::Import { paths }) => {
                        if let Some(row) = row.filter(|row| row.can_attach)
                            && let [path] = paths.as_slice()
                            && std::path::Path::new(path)
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
                        {
                            return home.queue_files(attachment(row, path.clone()));
                        }
                        return home.queue_files(HomeLibraryChange::DropFiles { paths });
                    }
                    Ok(DroppedFiles::OpenDocument { path }) => return home.open(path),
                    Ok(DroppedFiles::LookUpPdf { path }) => {
                        let library = home.library_file.borrow().clone();
                        return (home.hooks.look_up)(path, library);
                    }
                    Ok(DroppedFiles::Refused { text }) => text,
                    Ok(DroppedFiles::OpenLibrary { .. }) => word("picker-native-request-failed"),
                    Err(error) => super::problem(&error),
                };
                home.messages.borrow_mut()[super::slot(page)] = Some(refused);
                home.render();
            },
            move |text| linked.upgrade().is_some_and(|home| home.drop_text(text)),
        );
        if let Some(item) = item {
            // A refresh can rebind a stationary target before GTK delivers its files.
            // Keep the row target active: rejecting it here sends the PDF to window import.
            let item = item.downgrade();
            let home = Rc::downgrade(self);
            let remember = move |_: &gtk::DropTarget, _: f64, _: f64| {
                *hovered.borrow_mut() = (|| {
                    let line = item.upgrade()?.item().and_downcast::<glib::BoxedAnyObject>()?;
                    Some((
                        home.upgrade()?.library.source_generation.get(),
                        line.borrow::<Line>().item.clone(),
                    ))
                })();
                gdk::DragAction::COPY
            };
            drop.connect_enter(remember.clone());
            drop.connect_motion(remember);
        }
    }

    pub(super) fn import_paths(self: &Rc<Self>, paths: Vec<String>) {
        self.queue_files(HomeLibraryChange::ReadIntake {
            paths,
            text: String::new(),
        });
    }

    pub(super) fn queue_files(self: &Rc<Self>, change: HomeLibraryChange) {
        self.library.pending.borrow_mut().push_back(change);
        if !self.busy.get() {
            self.resume_files();
        }
    }

    pub(super) fn next_files(&self) -> Option<HomeLibraryChange> {
        if self.library.card.borrow().is_some() || self.library.intake.borrow().is_some() {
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

    pub(super) fn saving(&self) -> bool {
        !self.library.saves.borrow().is_empty() || self.library.saving.borrow().is_some()
    }

    /// Saves what a form or review holds, right away or after the work under way. The dialog stays until it is saved.
    pub(super) fn save_from(self: &Rc<Self>, dialog: adw::Dialog, error: gtk::Label, work: HomeWork) {
        crate::forms::set_working(&dialog, true);
        if self.busy.get() {
            self.library.saves.borrow_mut().push_back((dialog, error, work));
            return;
        }
        self.library.saving.replace(Some((dialog, error)));
        self.run_in(work, HomeSection::Library);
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
        if more {
            sent.offset = self.library.view.borrow().as_ref().map_or(0, |v| v.rows.len());
        }
        let wanted = self.library.ids();
        let chosen = wanted.clone();
        let additions = !more && query.list == Some(HomeLibraryListId::AddedByAi {});
        let home = self.clone();
        let source = self.library_file.borrow().clone();
        let asked = source.clone();
        let source_generation = self.library.source_generation.get();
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
                    let mut view = stream.home_browse(sent, all, (!more).then_some(wanted))?;
                    while !more && view.positions.last().is_some_and(|&at| at >= view.rows.len()) {
                        let mut next = view.query.clone();
                        next.offset = view.rows.len();
                        let page = stream.home_browse(next, false, None)?;
                        if page.query.revision != view.query.revision {
                            return Err(io::Error::other(word("home-report-changed")));
                        }
                        if !add_rows(&mut view.rows, page.rows) {
                            break;
                        }
                    }
                    if !more
                        && view
                            .positions
                            .iter()
                            .zip(&view.selection)
                            .any(|(&i, id)| view.rows.get(i).is_none_or(|r| r.item != *id))
                    {
                        return Err(io::Error::other(word("home-report-changed")));
                    }
                    Ok((Some(view), overview, additions))
                })
                .await;
            if generation != home.generation.get() {
                return;
            }
            home.library.reading.set(false);
            let destination = HomeSection::Library;
            // The overview may itself switch libraries. Retire the old query and selection
            // before deciding whether this page still belongs on screen.
            let current =
                || source_generation == home.library.source_generation.get() && asked == *home.library_file.borrow();
            let result = result.map(|(view, overview, additions)| {
                if current()
                    && let Some(overview) = overview
                {
                    home.show_overview(overview);
                }
                (view, additions)
            });
            if current() && query == *home.library.query.borrow() && (more || home.library.ids() == chosen) {
                match result {
                    Ok((None, _)) => {}
                    Ok((Some(view), _)) if more && view.query.revision != query.revision => {
                        home.library.stale.set(true);
                    }
                    Ok((Some(mut view), additions)) => {
                        if more && let Some(old) = home.library.view.take() {
                            let page = std::mem::replace(&mut view.rows, old.rows);
                            add_rows(&mut view.rows, page);
                            view.query.offset = 0;
                        }
                        home.library.choosing_all.set(false);
                        if !more {
                            home.library.chosen.replace(view.selection.iter().cloned().collect());
                            let requests = additions.into_iter().flat_map(|state| state.confirmations).collect();
                            home.show_requests(requests);
                        }
                        home.library.query.replace(view.query.clone());
                        home.library.view.replace(Some(view));
                        home.update_rows();
                        if let Some((done, undo, problem)) = home.library.done.take() {
                            home.scroll_to_chosen(gtk::ListScrollFlags::NONE);
                            let state = home.library.view.borrow();
                            let offer = state
                                .as_ref()
                                .and_then(|v| v.undo.as_ref())
                                .filter(|u| Some(&u.change) == undo.as_ref())
                                .map(|u| (u.label.as_str(), undo_action(u)));
                            let seconds = if problem {
                                0
                            } else if offer.is_some() {
                                6
                            } else {
                                3
                            };
                            home.toast_message(&done, offer, seconds);
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                    Err(error) => {
                        home.pending_picker_check.take();
                        home.messages.borrow_mut()[slot(destination)] = Some(problem(&error));
                    }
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
        let strip = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
        let search = gtk::SearchEntry::builder().width_chars(12).build();
        let weak = Rc::downgrade(self);
        // At once, not after GTK's pause: the list can be drawn again in between, with the words from before.
        search.connect_changed(move |entry| {
            if let Some(h) = weak.upgrade()
                && !h.library.updating_search.get()
            {
                h.filter_library(|q| q.query = entry.text().into());
            }
        });
        let filter = gtk::MenuButton::builder().icon_name("ibis-filter-symbolic").build();
        let add = gtk::MenuButton::builder().icon_name("list-add-symbolic").build();
        strip.append(&search);
        for button in [&filter, &add] {
            strip.append(button);
        }
        let notices = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .visible(false)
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

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.set_homogeneous(true);
        content.append(&notices);
        content.append(&pages);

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
        let back = button(&word("home-local-back"), false);
        self.on_click(&back, Self::close_pane);
        pane_bar.pack_start(&back);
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
        let weak = Rc::downgrade(self);
        self.window.connect_is_active_notify(move |window| {
            if window.is_active()
                && let Some(home) = weak.upgrade()
                && home.library.pane.get() == Some(Pane::Card)
                && home.section.get() == HomeSection::Library
                && !home.busy.get()
            {
                let revision = home.library.page.borrow().as_ref().map(|card| card.base);
                if let Some(revision) = revision {
                    home.run(HomeWork::Card {
                        revision,
                        act: ibis_core::contract::home::CardAct::Refresh {},
                        typed: vec![],
                    });
                }
            }
        });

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
        root.bind_property("collapsed", &back, "visible").sync_create().build();
        root.bind_property("collapsed", &close, "visible")
            .invert_boolean()
            .sync_create()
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
            strip,
            search,
            filter,
            add,
            notices,
            pages,
            rows,
            lines: RefCell::default(),
            selection,
            rows_view: list,
            empty,
            pane_title,
            pane_page,
            drawn: RefCell::default(),
        }
    }

    /// The list's rows: a title, a quiet line, and for what an AI app added, who added it, Keep and Remove.
    fn library_lines(self: &Rc<Self>) -> gtk::SignalListItemFactory {
        let factory = gtk::SignalListItemFactory::new();
        let weak = Rc::downgrade(self);
        let clearance = self.clearance.clone();
        factory.connect_setup(move |_, obj| {
            let Some(item) = obj.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let lines = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .hexpand(true)
                .valign(gtk::Align::Center)
                .build();
            for (count, classes) in [
                (2, vec!["heading"]),
                (1, vec!["dim-label", "caption"]),
                (2, vec!["caption"]),
            ] {
                lines.append(
                    &gtk::Label::builder()
                        .xalign(0.0)
                        .wrap(count > 1)
                        .wrap_mode(gtk::pango::WrapMode::WordChar)
                        .lines(count)
                        .ellipsize(gtk::pango::EllipsizeMode::End)
                        .css_classes(classes)
                        // The row says all of it, and a reader would say the title twice.
                        .accessible_role(gtk::AccessibleRole::Presentation)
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
            if let Some(home) = weak.upgrade() {
                home.accept_files_on(&row, Some(item));
            }
            let spacer = gtk::Box::default();
            clearance.add_widget(&spacer);
            lines.append(&spacer);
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
            let Some(lines) = parts.next() else { return };
            if let Some(spacer) = lines.last_child() {
                spacer.set_visible(line.last);
            }
            let labels = std::iter::successors(lines.first_child(), |label| label.next_sibling());
            let texts = [Some(line.title.as_str()), Some(line.detail.as_str()), review];
            for (i, (label, text)) in labels.zip(texts).enumerate() {
                if let Some(label) = label.downcast_ref::<gtk::Label>() {
                    let text = text.unwrap_or_default();
                    label.set_visible(!text.is_empty());
                    label.set_label(text);
                    if i == 1 {
                        label.set_wrap(line.show_key);
                        label.set_lines(if line.show_key { -1 } else { 1 });
                    }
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
        // GTK's own shortcut would still select just the loaded rows after a remap.
        list.action_set_enabled("list.select-all", false);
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
        self.scroll_to_chosen(gtk::ListScrollFlags::FOCUS);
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
            self.scroll_to_chosen(gtk::ListScrollFlags::FOCUS);
        }
    }

    /// The keyboard goes on from the chosen reference.
    fn scroll_to_chosen(&self, flags: gtk::ListScrollFlags) {
        let (Some(w), Some(view)) = (self.library.widgets.get(), &*self.library.view.borrow()) else {
            return;
        };
        let chosen = self.library.chosen.borrow();
        match view.rows.iter().position(|row| chosen.contains(&row.item)) {
            Some(at) => w.rows_view.scroll_to(at as u32, flags, None),
            None if flags.contains(gtk::ListScrollFlags::FOCUS) => {
                w.rows_view.grab_focus();
            }
            None => {}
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

    pub(super) fn cite_chosen(self: &Rc<Self>) {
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
                Ok(state) => crate::tray::set_ai_additions(crate::tray::ai_additions_label(&state)),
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
                self.say(&word("home-local-select-all"), None);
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
        let lines = view
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| Line {
                item: r.item.clone(),
                title: r.title.clone(),
                detail: r.metadata.clone(),
                show_key: r.show_key,
                review: r
                    .to_review
                    .as_ref()
                    .map(|review| (review.id.clone(), review.detail.clone())),
                pdf: r.has_pdf,
                last: i + 1 == view.total,
            })
            .collect::<Vec<_>>();
        let before = w.lines.replace(lines);
        let lines = w.lines.borrow();
        let same = lines.iter().zip(&before).take_while(|(new, old)| new == old).count();
        if same < lines.len() || same < before.len() {
            let new: Vec<_> = lines[same..].iter().cloned().map(glib::BoxedAnyObject::new).collect();
            w.rows.splice(same as u32, (before.len() - same) as u32, &new);
        }
        let selected = gtk::Bitset::new_empty();
        let chosen = self.library.chosen.borrow();
        for (i, row) in view.rows.iter().enumerate() {
            if chosen.contains(&row.item) {
                selected.add(i as u32);
            }
        }
        w.selection
            .set_selection(&selected, &gtk::Bitset::new_range(0, lines.len() as u32));
        // The keyboard cannot stay in a list that goes away: Tab would then skip everything above it.
        if view.rows.is_empty() && w.pages.focus_child().is_some() {
            w.search.grab_focus();
        }
        self.library.updating.set(false);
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
        if self.library.problem.replace(shown.clone()) != shown {
            if shown.is_none() {
                self.toast.dismiss_all();
            } else if let Some(text) = &shown {
                self.toast_message(text, Some((&word("home-refresh"), Box::new(Self::refresh))), 0);
            }
        }
        let view = self.library.view.borrow();
        w.strip.set_sensitive(view.is_some());
        if let Some(view) = view.as_ref() {
            self.draw_strip(w, model, view);
            self.draw_empty(w, view);
        }
        let pending = view.is_some() && !self.library.asked.borrow().is_empty();
        w.notices.set_visible(pending);
        w.pages
            .set_visible(!pending || view.as_ref().is_some_and(|v| !v.rows.is_empty()));
        w.pages.set_visible_child_name(match view.as_ref() {
            None => "loading",
            Some(view) if view.rows.is_empty() => "empty",
            Some(_) => "rows",
        });
        drop(view);
        self.draw_chosen();
        self.draw_pane();
        // The button that opened a form can be gone after its save. The keyboard continues in the list.
        if GtkWindowExt::focus(&self.window).is_none() {
            self.scroll_to_chosen(gtk::ListScrollFlags::FOCUS);
        }
        w.root.clone().upcast()
    }

    fn commands<'a>(
        self: &'a Rc<Self>,
        actions: &'a gio::SimpleActionGroup,
        prefix: &'static str,
    ) -> impl Fn(&gio::Menu, &str, &str, bool, Run) + 'a {
        move |menu, id, label, enabled, run| {
            self.action(actions, id, run);
            if let Some(action) = actions.lookup_action(id).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(enabled);
            }
            menu.append(Some(label), Some(&format!("{prefix}.{id}")));
        }
    }

    /// Which list, the search in it, how it is filtered and sorted, and what can be added.
    fn draw_strip(self: &Rc<Self>, w: &Widgets, model: &HomeModel, view: &HomeLibraryView) {
        let query = self.library.query.borrow();
        let search = &w.search;
        search.set_placeholder_text(Some(&word("picker-search-label")));
        search.update_property(&[gtk::accessible::Property::Label(&word("picker-search-label"))]);
        if search.text() != query.query {
            self.library.updating_search.set(true);
            search.set_text(&query.query);
            self.library.updating_search.set(false);
        }
        let actions = gio::SimpleActionGroup::new();
        let command = self.commands(&actions, "home");
        let all = word("home-local-all");
        let any = all.as_str();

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
        let filters = gio::Menu::new();
        filters.append_section(None, &lists);
        if view.sources.len() > 1 {
            self.choices(
                (&filters, &actions),
                ("source", &word("local-origin")),
                std::iter::once((None, any)).chain(view.sources.iter().map(|s| (Some(s.id.clone()), s.name.as_str()))),
                &query.source,
                |home, id| home.filter_library(|query| query.source = id),
            );
        }
        self.choices(
            (&filters, &actions),
            ("year", &word("home-local-year")),
            std::iter::once((None, any)).chain(view.years.iter().map(|year| (Some(year.clone()), year.as_str()))),
            &query.year,
            |home, year| home.filter_library(|query| query.year = year),
        );
        if view.knows_pdfs {
            self.choices(
                (&filters, &actions),
                ("pdf", &word("picker-row-files")),
                [
                    (None, any),
                    (Some(HomeLibraryPdf::With), word("home-local-with-pdf").as_str()),
                    (Some(HomeLibraryPdf::Without), word("home-local-without-pdf").as_str()),
                ],
                &query.pdf,
                |home, value| home.filter_library(|query| query.pdf = value),
            );
        }
        let clear = gio::Menu::new();
        let active = self.library.filtered();
        command(
            &clear,
            "clear",
            &word("home-local-clear-filters"),
            active,
            Box::new(Self::clear_filters),
        );
        name_button(&w.filter, &word("home-local-filter"));
        w.filter.set_tooltip_text(Some(&word("home-local-filter")));
        // A filter that hides references shows that it is on.
        w.filter.set_css_classes(if active { &["accent"] } else { &[] });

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
        filters.append_submenu(Some(&word("home-local-sort")), &order);
        filters.append_section(None, &clear);

        let add = gio::Menu::new();
        let can = view.can_add;
        command(
            &add,
            "add",
            &word("home-add-reference"),
            can,
            Box::new(Self::new_reference),
        );
        let start: Run = Box::new(Self::start_references);
        command(&add, "start-references", &word("home-start-references"), true, start);
        let paste = |home: &Rc<Self>| home.intake_dialog();
        command(&add, "paste", &word("home-paste-to-add"), can, Box::new(paste));
        let (prompt, extensions) = (word("home-local-import"), model.library_import_extensions.clone());
        let import = move |home: &Rc<Self>| home.choose_import(&prompt, &extensions);
        command(&add, "import", &word("home-local-import"), can, Box::new(import));
        let folder: Run = Box::new(Self::choose_import_folder);
        command(&add, "import-folder", &word("intake-folder"), can, folder);
        w.add.set_tooltip_text(Some(&word("verify-add")));
        name_button(&w.add, &word("verify-add"));
        w.strip.insert_action_group("home", Some(&actions));
        refill(&w.filter, &filters);
        refill(&w.add, &add);
    }

    fn show_requests(self: &Rc<Self>, requests: Vec<AiAdditionConfirmation>) {
        // Rereading the Library must not move the keyboard off a decision.
        if *self.library.asked.borrow() == requests {
            return;
        }
        let w = self.library.widgets.get_or_init(|| self.library_widgets());
        let group = adw::PreferencesGroup::builder()
            .margin_top(design::GAP_RELATED)
            .margin_bottom(design::GAP_RELATED)
            .margin_start(design::GAP_GROUP)
            .margin_end(design::GAP_GROUP)
            .build();
        for request in &requests {
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(design::GAP_RELATED)
                .margin_top(design::GAP_GROUP)
                .margin_bottom(design::GAP_GROUP)
                .margin_start(design::GAP_GROUP)
                .margin_end(design::GAP_GROUP)
                .build();
            let heading = label(&request.title);
            heading.add_css_class("heading");
            let explanation = label(&request.explanation);
            row.append(&heading);
            row.append(&explanation);
            let actions = buttons();
            actions.set_halign(gtk::Align::End);
            for choice in &request.choices {
                let answer = button(&choice.label, false);
                answer.update_relation(&[gtk::accessible::Relation::DescribedBy(&[
                    heading.upcast_ref(),
                    explanation.upcast_ref(),
                ])]);
                let decision = choice.decision.clone();
                self.on_click(&answer, move |home| home.review_addition(decision.clone()));
                actions.append(&answer);
            }
            row.append(&actions);
            group.add(&row);
        }
        // Leave the last decision reachable above a persistent error toast.
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&group);
        let spacer = gtk::Box::default();
        self.clearance.add_widget(&spacer);
        content.append(&spacer);
        w.notices.set_child(Some(&content));
        self.library.asked.replace(requests);
    }

    fn draw_empty(self: &Rc<Self>, w: &Widgets, view: &HomeLibraryView) {
        w.empty.set_title(&glib::markup_escape_text(&view.matches));
        let (label, run): (String, fn(&Rc<Self>)) = if self.library.filtered() {
            (word("home-local-clear-filters"), Self::clear_filters)
        } else if view.can_add && self.library.query.borrow().list.is_none() {
            (word("home-add-reference"), Self::new_reference)
        } else {
            return w.empty.set_child(gtk::Widget::NONE);
        };
        if w.empty
            .child()
            .and_downcast::<gtk::Button>()
            .and_then(|now| now.label())
            .as_deref()
            == Some(&label)
        {
            return;
        }
        let next = button(&label, false);
        next.add_css_class("pill");
        next.set_halign(gtk::Align::Center);
        self.on_click(&next, run);
        w.empty.set_child(Some(&next));
    }

    fn clear_filters(self: &Rc<Self>) {
        self.filter_library(|query| *query = HomeLibraryQuery::default());
    }

    /// What can be done with `items`, the same in every menu.
    fn reference_menu(
        self: &Rc<Self>,
        view: &HomeLibraryView,
        items: &[ItemRef],
    ) -> (gio::Menu, gio::Menu, gio::SimpleActionGroup) {
        let actions = gio::SimpleActionGroup::new();
        let (main, rest) = (gio::Menu::new(), gio::Menu::new());
        let model = self.model.borrow();
        let Some(model) = model.as_ref() else {
            return (main, rest, actions);
        };
        let generation = self.library.source_generation.get();
        let command = |menu: &gio::Menu, id: &str, label: &str, run: Run| {
            if let Some(limit) = view.limit.clone().filter(|_| items.is_empty()) {
                self.action(&actions, id, move |home| home.toast_message(&limit, None, 0));
            } else {
                self.action(&actions, id, move |home| {
                    if home.still_shows(generation) {
                        run(home);
                    }
                });
            }
            menu.append(Some(label), Some(&format!("refs.{id}")));
        };
        if !items.is_empty() {
            command(&main, "cite", &word("home-local-cite"), Box::new(Self::cite_chosen));
        }
        if let [item] = items
            && let Some(row) = view.rows.iter().find(|row| row.item == *item)
        {
            if row.can_open {
                let item = item.clone();
                let open = move |home: &Rc<Self>| home.run(HomeWork::OpenReference { item: item.clone() });
                command(&main, "open", &word("home-open-reference"), Box::new(open));
            }
            if row.can_attach {
                let (row, prompt) = (row.clone(), view.attach_pdf.clone());
                let attach = move |home: &Rc<Self>| home.attach_pdf(&row, &prompt);
                command(&main, "attach", &view.attach_pdf, Box::new(attach));
            }
        }
        for ability in view.on_references.iter().filter(|_| !items.is_empty()) {
            let (id, items) = (ability.id.clone(), items.to_vec());
            let run = move |home: &Rc<Self>| {
                home.run(HomeWork::Ability {
                    id: id.clone(),
                    items: items.clone(),
                })
            };
            command(&main, &format!("ability-{}", ability.id), &ability.title, Box::new(run));
        }
        let section = HomeSection::Library;
        let chosen = items.to_vec();
        let query = items.is_empty().then(|| view.query.clone());
        let source = match query.clone() {
            Some(query) => HomePackSource::Shown { query },
            None => HomePackSource::Selection { items: chosen.clone() },
        };
        let copy = move |home: &Rc<Self>| {
            home.run(HomeWork::ReviewBibliography {
                view: query.clone(),
                items: chosen.clone(),
                style: home.styles.borrow()[slot(section)].clone(),
            })
        };
        command(&rest, "bibliography", &word("session-copy"), Box::new(copy));
        let styles = gio::Menu::new();
        let default_style = word("settings-format-default");
        let options = std::iter::once((None, default_style.as_str())).chain(
            model
                .styles
                .iter()
                .map(|style| (Some(style.id.clone()), style.label.as_str())),
        );
        self.choices(
            (&styles, &actions),
            ("style", ""),
            options,
            &self.styles.borrow()[slot(HomeSection::Library)],
            |home, style| {
                home.styles.borrow_mut()[slot(HomeSection::Library)] = style;
                home.draw_menu();
            },
        );
        rest.append_submenu(Some(&word("home-citation-style")), &styles);
        let share = move |home: &Rc<Self>| home.share_card(source.clone(), Some(section));
        command(&rest, "share", &word("home-share-action"), Box::new(share));
        let exports = gio::Menu::new();
        for (index, export) in model.exports.iter().enumerate() {
            let (items, choice) = (items.to_vec(), export.clone());
            let save = move |home: &Rc<Self>| home.export_references(items.clone(), &choice);
            command(&exports, &format!("export{index}"), &export.label, Box::new(save));
        }
        rest.append_submenu(Some(&word("home-export-references")), &exports);
        (main, rest, actions)
    }

    fn draw_chosen(self: &Rc<Self>) {
        self.title.set_subtitle(&self.library.matches());
        self.cite.set_sensitive(!self.library.chosen.borrow().is_empty());
        if self.library.view.borrow().is_some() {
            let cite = word("home-local-cite");
            self.cite.set_tooltip_text(Some(&cite));
            self.cite.update_property(&[gtk::accessible::Property::Label(&cite)]);
        }
        self.draw_menu();
    }

    /// The reference's details, what a check found, or a change to read before it is made.
    pub(super) fn draw_pane(self: &Rc<Self>) {
        let Some(w) = self.library.widgets.get() else { return };
        let index = slot(HomeSection::Library);
        let selected = self.library.query.borrow().selected.clone();
        let gone = match self.library.pane.get() {
            Some(Pane::Details) => selected.is_none(),
            Some(Pane::Card) => self.library.page.borrow().is_none(),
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
        let (Some(view), Some(_), Some(pane)) = (state.as_ref(), model.as_ref(), pane) else {
            // Opened again, it never shows the reference from last time first.
            w.pane_page.set_sensitive(false);
            w.drawn.take();
            return;
        };
        let title = match pane {
            Pane::Details => word("home-local-details"),
            Pane::Card => String::new(),
            Pane::Check => word("home-check-library"),
            Pane::Review => word("home-review-changes"),
        };
        w.pane_title.set_title(&title);
        let row = view
            .selected
            .as_ref()
            .filter(|row| Some(&row.item) == selected.as_ref());
        let drawn = match (pane, row) {
            (Pane::Card, _) => self
                .library
                .page
                .borrow()
                .as_ref()
                .map(|card| card.revision.to_string()),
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
            Pane::Card => {
                if let Some(card) = self.library.page.borrow().as_deref() {
                    w.pane_page.append(&self.inline_card(card));
                }
            }
            Pane::Check => {
                if let Some(report) = &self.reports.borrow()[index] {
                    let actions = gio::SimpleActionGroup::new();
                    w.pane_page.insert_action_group("home", Some(&actions));
                    self.report(&w.pane_page, &actions, report, false);
                }
            }
            Pane::Review => {
                if let Some(review) = self.inline_review(None) {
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
        // What a person does with a reference stays in sight above a long abstract.
        let tools = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .justify(adw::JustifyMode::Fill)
            .justify_last_line(true)
            .build();
        let cite = button(&word("home-local-cite"), false);
        let item = row.item.clone();
        self.on_click(&cite, move |home| {
            home.run(HomeWork::CopyCitation {
                items: vec![item.clone()],
                app: home.library.app(),
            })
        });
        tools.append(&cite);
        if row.can_open {
            let open = button(&word("home-open-reference"), false);
            let item = row.item.clone();
            self.on_click(&open, move |home| {
                home.run(HomeWork::OpenReference { item: item.clone() })
            });
            tools.append(&open);
        }
        if row.can_attach {
            let attach = button(&view.attach_pdf, false);
            let (row, prompt) = (row.clone(), view.attach_pdf.clone());
            self.on_click(&attach, move |home| home.attach_pdf(&row, &prompt));
            tools.append(&attach);
        }
        // The reference is changed where it is kept.
        if let Some(edit) = &row.edit {
            tools.append(&self.home_action(edit, None));
        }
        let title = label(&row.title);
        title.add_css_class("heading");
        title.set_selectable(true);
        w.pane_page.append(&title);
        w.pane_page.append(&tools);
        let details = adw::PreferencesGroup::new();
        let title = word("home-local-title");
        for property in row.details.iter().filter(|p| p.label != title) {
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
        let command = self.commands(&actions, "library");
        let list = gio::Menu::new();
        if let Some(batch) = view.keep_all.clone() {
            let keep = move |home: &Rc<Self>| home.review_addition(batch.clone());
            command(&list, "keep", &word("ai-add-keep-all"), true, Box::new(keep));
        }
        let (chosen, whole, refs) = self.reference_menu(view, &self.library.ids());
        list.append_section(None, &chosen);
        self.menu.insert_action_group("refs", Some(&refs));
        let select_all: Run = Box::new(Self::select_all);
        command(
            &list,
            "all",
            &word("home-local-select-all"),
            view.can_select_all,
            select_all,
        );
        if let Some(undo) = &view.undo {
            command(&list, "undo", &undo.label, true, undo_action(undo));
        }
        menu.append_section(None, &list);
        if !view.rows.is_empty() {
            menu.append_section(None, &whole);
        }
        if let Some(overview) = self.overview.borrow().as_ref().filter(|now| !now.actions.is_empty()) {
            let tools = gio::Menu::new();
            for (index, action) in overview.actions.iter().enumerate() {
                let run = action.clone();
                let invoke = move |home: &Rc<Self>| {
                    home.library.pane.set(None);
                    home.activate_home_action(run.clone(), None)
                };
                command(&tools, &format!("tool{index}"), &action.label, true, Box::new(invoke));
            }
            if self.reports.borrow()[slot(HomeSection::Library)].is_some() {
                let results: Run = Box::new(Self::show_check);
                command(&tools, "results", &word("home-check-results"), true, results);
            }
            menu.append_section(Some(&plain(&overview.checked)), &tools);
        }
        for ability in &view.abilities {
            let id = ability.id.clone();
            let run = move |home: &Rc<Self>| {
                home.run(HomeWork::Ability {
                    id: id.clone(),
                    items: Vec::new(),
                })
            };
            command(
                menu,
                &format!("ability-{}", ability.id),
                &ability.title,
                true,
                Box::new(run),
            );
        }
        command(menu, "refresh", &word("home-refresh"), true, Box::new(Self::refresh));
        self.menu.insert_action_group("library", Some(&actions));
    }

    /// Right-click, the Menu key or Shift+F10: the commands for the chosen references.
    fn show_row_menu(self: &Rc<Self>, list: &gtk::Widget, x: f64, y: f64) {
        let state = self.library.view.borrow();
        let ids = self.library.ids();
        let Some(view) = state.as_ref().filter(|_| !ids.is_empty()) else {
            return;
        };
        let (menu, rest, actions) = self.reference_menu(view, &ids);
        menu.append_section(None, &rest);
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
            let group = if id == "style" { "refs" } else { "home" };
            item.set_action_and_target_value(Some(&format!("{group}.{id}")), Some(&(index as i32).to_variant()));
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
        self.library.view.borrow().as_ref().map(|_| word("home-local-import"))
    }

    fn choose_import(self: &Rc<Self>, prompt: &str, extensions: &[String]) {
        let weak = Rc::downgrade(self);
        let source = self.library.source_generation.get();
        self.pick_files(prompt, extensions, move |paths| {
            if let Some(home) = weak.upgrade()
                && home.window.is_visible()
                && home.still_shows(source)
            {
                home.import_paths(paths);
            }
        });
    }

    fn choose_import_folder(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let source = self.library.source_generation.get();
        self.pick_folder(move |path| {
            if let Some(home) = weak.upgrade()
                && home.window.is_visible()
                && home.still_shows(source)
            {
                home.import_paths(vec![path]);
            }
        });
    }

    pub(super) fn pick_folder(&self, picked: impl FnOnce(String) + 'static) {
        let dialog = gtk::FileDialog::builder()
            .title(word("intake-folder").trim_end_matches('…'))
            .build();
        dialog.select_folder(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            if let Some(path) = chosen.ok().and_then(crate::local_path) {
                picked(path);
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
        let source = self.library.source_generation.get();
        let row = row.clone();
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            if let Some(home) = home.upgrade()
                && home.window.is_visible()
                && home.still_shows(source)
                && let Some(path) = chosen.ok().and_then(crate::local_path)
            {
                home.change_library(attachment(row, path));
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
pub(super) fn spoken(button: gtk::MenuButton) -> gtk::MenuButton {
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
                    .accessible_role(gtk::AccessibleRole::Presentation)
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
        library.query.borrow_mut().revision = Some(1);
        assert!(library.take_select_all());
        library.select_after_read.replace(Some(library.query.borrow().clone()));
        library.clear_requests();
        assert!(!library.take_select_all());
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

//! The Ibis window uses native navigation for Library, documents, citation history and review.
//! The engine owns the sections, words and jobs. The window draws updates from the shared relay.
//! A single entry is reviewed beside its finding or tool. Review Changes shows a batch for one file.
use crate::engine::{Notice, Process, Stream};
use crate::layout_tokens::design;
use crate::word;
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use ibis_core::contract::change::{ChangePresentation, ChangeSet};
use ibis_core::contract::home::{
    HomeBrowsePage, HomeCitedGroup, HomeCitedScope, HomeDocument, HomeExport, HomeJobState, HomeLibraryOverview,
    HomeLibraryPage, HomeModel, HomePackOptions, HomePackSource, HomeReference, HomeReport, HomeResult, HomeSection,
    HomeSourceQuery, HomeWords, HomeWork, LibraryCommand,
};
use ibis_core::contract::system_actions::{AiAdditionDecision, AiAdditionState, SystemReferenceChange};
use ibis_core::contract::{Fingerprint, ItemRef};
use ibis_engine::request::BibRequest;
use ibis_engine::write::bibtools::BibResult;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use tokio::sync::oneshot;

mod document_tools;
mod findings;
mod library;
mod share;

/// What the window asks of the rest of Ibis.
pub struct Hooks {
    pub preview_reference: Box<dyn Fn(ItemRef, Option<String>)>,
    pub open_picker: Box<dyn Fn()>,
    pub look_up_reference: Box<dyn Fn(String, Option<String>)>,
    pub use_library: Box<dyn Fn(String)>,
}

/// The reviewed request already holds its fingerprint. Its row number is
/// meaningful only while this report remains on screen.
struct InlineReview {
    changes: ChangeSet,
    request: BibRequest,
    finding: Option<usize>,
    recheck: Option<String>,
}

struct Receipt {
    text: String,
    undo: Undo,
}

struct Bibliography {
    text: String,
    html: Option<String>,
    rtf: Option<String>,
}

enum Undo {
    Manuscript {
        path: String,
        token: Fingerprint,
    },
    Bib {
        path: PathBuf,
        token: Fingerprint,
        recheck: Option<String>,
    },
}

const SECTIONS: [HomeSection; 4] = [
    HomeSection::Library,
    HomeSection::ThisDocument,
    HomeSection::Cited,
    HomeSection::AddedByAi,
];

fn slot(section: HomeSection) -> usize {
    section as usize
}

fn icon(section: HomeSection) -> &'static str {
    match section {
        HomeSection::Library => "accessories-dictionary-symbolic",
        HomeSection::ThisDocument => "x-office-document-symbolic",
        HomeSection::Cited => "document-open-recent-symbolic",
        HomeSection::AddedByAi => "applications-science-symbolic",
    }
}

pub struct IbisWindow(Rc<Home>);

struct Home {
    window: adw::ApplicationWindow,
    sidebar: gtk::ListBox,
    title: adw::WindowTitle,
    choose: gtk::Button,
    refresh: gtk::Button,
    busy_bar: gtk::Box,
    job_status: gtk::Label,
    cancel: gtk::Button,
    page: gtk::Box,
    /// Kept across redraws so typing is never lost.
    input: gtk::TextView,
    hooks: Hooks,
    model: RefCell<Option<HomeModel>>,
    section: Cell<HomeSection>,
    document: RefCell<Option<HomeDocument>>,
    groups: RefCell<Vec<HomeCitedGroup>>,
    scopes: RefCell<Vec<HomeCitedScope>>,
    scope: Cell<usize>,
    evidence: Cell<Option<usize>>,
    bibliographies: RefCell<[Option<Bibliography>; 4]>,
    styles: RefCell<[Option<String>; 4]>,
    cited_refresh_pending: Cell<bool>,
    /// Cited lists only what was cited since Ibis opened, as Cited Since Opening asks.
    since_opening: Cell<bool>,
    /// Add Reference asked for the input's focus; it takes it once the box is on screen.
    focus_input: Cell<bool>,
    ai_additions: RefCell<Option<AiAdditionState>>,
    ai_offset: Cell<usize>,
    library: library::Browser,
    reports: RefCell<[Option<HomeReport>; 4]>,
    output_reports: RefCell<[Option<HomeReport>; 4]>,
    recent_documents: RefCell<Vec<String>>,
    overview: RefCell<Option<HomeLibraryOverview>>,
    // Preserve unsubmitted local fields and checks when a source query redraws the page.
    editing_library: Cell<bool>,
    library_page: RefCell<Option<(u64, adw::PreferencesGroup)>>,
    library_checks: RefCell<Vec<(String, gtk::CheckButton)>>,
    /// A job changed the library, so the Library page reads it again.
    overview_stale: Cell<bool>,
    messages: RefCell<[Option<String>; SECTIONS.len()]>,
    job: RefCell<Option<HomeJobState>>,
    busy: Cell<bool>,
    cancel_job: RefCell<Option<oneshot::Sender<()>>>,
    pending_share: RefCell<Option<HomePackSource>>,
    pack_edit: RefCell<Option<(HomePackSource, HomePackOptions)>>,
    draft: RefCell<Vec<ItemRef>>,
    library_file: RefCell<Option<String>>,
    reviewing: RefCell<Option<Rc<InlineReview>>>,
    receipt: RefCell<Option<Receipt>>,
    pending_document: RefCell<Option<String>>,
    paste_open: Cell<bool>,
    input_blank: Cell<bool>,
    process: RefCell<Option<Process>>,
    stream: Cell<Option<Stream>>,
    /// Bumped when the window closes, so a late answer from its old connection is dropped.
    generation: Cell<u64>,
}

fn editor() -> gtk::TextView {
    gtk::TextView::builder()
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(8)
        .bottom_margin(8)
        .left_margin(8)
        .right_margin(8)
        .build()
}

fn framed(view: &gtk::TextView, height: i32) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(view)
        .min_content_height(height)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .css_classes(["card"])
        .build()
}

fn label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .selectable(true)
        .build()
}

fn dim(text: &str) -> gtk::Label {
    let shown = label(text);
    shown.add_css_class("dim-label");
    shown
}

fn button(text: &str, accent: bool) -> gtk::Button {
    let shown = gtk::Button::with_label(text);
    if accent {
        shown.add_css_class("suggested-action");
    }
    shown
}

fn buttons() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED)
}

fn problem(error: &io::Error) -> String {
    if error.kind() == io::ErrorKind::InvalidInput {
        error.to_string()
    } else {
        word("picker-native-request-failed")
    }
}

fn document_check(work: &HomeWork) -> bool {
    matches!(
        work,
        HomeWork::OpenDocument { .. }
            | HomeWork::CheckDocument { .. }
            | HomeWork::CheckDocumentLocal { .. }
            | HomeWork::RenameKey { .. }
            | HomeWork::UndoRename { .. }
    )
}

impl IbisWindow {
    pub fn new(app: &adw::Application, hooks: Hooks) -> Self {
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(word("picker-native-app"))
            .default_width(900)
            .default_height(600)
            .width_request(560)
            .height_request(480)
            .hide_on_close(true)
            .build();
        let sidebar = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Browse)
            .css_classes(["navigation-sidebar"])
            .build();
        sidebar.update_property(&[gtk::accessible::Property::Label(&word("picker-native-app"))]);
        let title = adw::WindowTitle::new(&word("picker-native-app"), "");
        let choose = gtk::Button::from_icon_name("document-open-symbolic");
        let refresh = gtk::Button::from_icon_name("view-refresh-symbolic");
        let job_status = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["dim-label"])
            .build();
        let cancel = gtk::Button::new();
        let busy_bar = gtk::Box::builder().spacing(design::GAP_GROUP).visible(false).build();
        busy_bar.append(&gtk::Spinner::builder().spinning(true).build());
        busy_bar.append(&job_status);
        busy_bar.append(&cancel);
        let page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_SECTION)
            .build();
        let home = Rc::new(Home {
            window,
            sidebar,
            title,
            choose,
            refresh,
            busy_bar,
            job_status,
            cancel,
            page,
            input: editor(),
            hooks,
            model: RefCell::default(),
            section: Cell::new(HomeSection::Library),
            library: library::Browser::default(),
            document: RefCell::default(),
            groups: RefCell::default(),
            scopes: RefCell::default(),
            scope: Cell::default(),
            evidence: Cell::default(),
            bibliographies: RefCell::default(),
            styles: RefCell::default(),
            cited_refresh_pending: Cell::new(false),
            ai_additions: RefCell::default(),
            ai_offset: Cell::new(0),
            reports: RefCell::default(),
            output_reports: RefCell::default(),
            recent_documents: RefCell::default(),
            overview: RefCell::default(),
            editing_library: Cell::new(false),
            library_page: RefCell::default(),
            library_checks: RefCell::default(),
            overview_stale: Cell::new(false),
            messages: RefCell::default(),
            job: RefCell::default(),
            busy: Cell::new(false),
            cancel_job: RefCell::default(),
            pending_share: RefCell::default(),
            pack_edit: RefCell::default(),
            draft: RefCell::default(),
            library_file: RefCell::default(),
            reviewing: RefCell::default(),
            receipt: RefCell::default(),
            pending_document: RefCell::default(),
            paste_open: Cell::new(false),
            since_opening: Cell::new(false),
            focus_input: Cell::new(false),
            input_blank: Cell::new(true),
            process: RefCell::default(),
            stream: Cell::new(None),
            generation: Cell::new(0),
        });
        home.build();
        Self(home)
    }

    /// Bring the window forward with the picker's draft, and with references to share or a section to show.
    pub fn present(&self, draft: Vec<ItemRef>, references: Vec<HomeReference>, section: Option<HomeSection>) {
        let home = &self.0;
        home.draft.replace(draft);
        let share = !references.is_empty();
        if share {
            home.pending_share.replace(Some(HomePackSource::Selection {
                items: references.into_iter().map(|reference| reference.item).collect(),
            }));
        }
        home.window.present();
        if home.model.borrow().is_none() {
            home.load();
        } else if let Some(section) = section.filter(|section| home.section.get() != *section) {
            home.select(section);
        } else if !share && !home.busy.get() {
            home.refresh();
        }
        if let Some(section) = section {
            home.section.set(section);
        }
        home.render();
        home.show_pending_share();
    }

    /// Cited, filtered to what was cited since Ibis opened, as the picker's Cited Since Opening asks.
    pub fn show_cited_since_opening(&self) {
        self.0.set_since_opening(true);
    }

    /// The Library page with Paste to Add open and its box focused, as Add Reference asks.
    pub fn open_add_reference(&self) {
        let home = &self.0;
        home.library.detail.set(false);
        home.paste_open.set(true);
        home.focus_input.set(true);
        home.select(HomeSection::Library);
        home.render();
    }

    pub fn set_library_file(&self, file: Option<String>) {
        if self.0.library_file.borrow().as_ref() != file.as_ref() {
            self.0.reviewing.take();
            self.0.library_file.replace(file);
            self.0.overview.take();
        }
    }

    /// A citation was delivered: Cited reads its history again when it shows.
    pub fn cited_changed(&self) {
        let home = &self.0;
        if home.window.is_visible() && home.section.get() == HomeSection::Cited {
            if home.busy.get() {
                home.cited_refresh_pending.set(true);
            } else {
                home.refresh();
            }
        }
    }
}

impl Home {
    fn build(self: &Rc<Self>) {
        let side = adw::ToolbarView::new();
        side.add_top_bar(&adw::HeaderBar::builder().show_end_title_buttons(false).build());
        side.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .child(&self.sidebar)
                .build(),
        ));
        let header = adw::HeaderBar::builder().title_widget(&self.title).build();
        header.pack_start(&self.choose);
        let share = gtk::Button::from_icon_name("send-to-symbolic");
        let title = word("home-share-action");
        share.set_tooltip_text(Some(&title));
        share.update_property(&[gtk::accessible::Property::Label(&title)]);
        self.on_click(&share, |home| {
            let items = home.draft.borrow().clone();
            home.share_options(HomePackSource::Draft { items }, None);
        });
        header.pack_end(&share);
        header.pack_end(&self.refresh);
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_SECTION)
            .margin_top(design::GAP_PAGE)
            .margin_bottom(design::GAP_PAGE)
            .margin_start(design::GAP_PAGE)
            .margin_end(design::GAP_PAGE)
            .build();
        body.append(&self.busy_bar);
        body.append(&self.page);
        let content = adw::ToolbarView::new();
        content.add_top_bar(&header);
        content.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .child(&adw::Clamp::builder().maximum_size(720).child(&body).build())
                .build(),
        ));
        let split = adw::NavigationSplitView::builder()
            .sidebar(
                &adw::NavigationPage::builder()
                    .title(word("picker-native-app"))
                    .child(&side)
                    .build(),
            )
            .content(
                &adw::NavigationPage::builder()
                    .title(word("picker-native-app"))
                    .child(&content)
                    .build(),
            )
            .min_sidebar_width(200.0)
            .max_sidebar_width(200.0)
            .show_content(true)
            .build();
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            680.0,
            adw::LengthUnit::Sp,
        ));
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        self.window.add_breakpoint(narrow);
        self.window.set_content(Some(&split));

        let navigation = split.downgrade();
        self.sidebar.connect_row_activated(move |_, _| {
            if let Some(split) = navigation.upgrade() {
                split.set_show_content(true);
            }
        });
        let home = Rc::downgrade(self);
        let content = split.downgrade();
        self.sidebar.connect_row_activated(move |_, _| {
            if let Some(split) = content.upgrade() {
                split.set_show_content(true);
            }
        });
        self.sidebar.connect_row_selected(move |_, row| {
            if let (Some(home), Some(row)) = (home.upgrade(), row)
                && let Some(model) = home.model.borrow().as_ref()
                && let Some(item) = model.sections.get(row.index() as usize)
            {
                home.select(item.section);
            }
        });
        let home = Rc::downgrade(self);
        self.choose.connect_clicked(move |_| {
            if let Some(home) = home.upgrade() {
                home.choose_document();
            }
        });
        let home = Rc::downgrade(self);
        self.refresh.connect_clicked(move |_| {
            if let Some(home) = home.upgrade() {
                home.refresh();
            }
        });
        let home = Rc::downgrade(self);
        self.cancel.connect_clicked(move |button| {
            if let Some(home) = home.upgrade() {
                if let Some(cancel) = home.cancel_job.take() {
                    let _ = cancel.send(());
                }
                button.set_sensitive(false);
            }
        });
        let home = Rc::downgrade(self);
        self.input.buffer().connect_changed(move |_| {
            if let Some(home) = home.upgrade() {
                home.input_changed();
            }
        });
        // Closing ends the window's connection, which stops its job.
        let home = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(home) = home.upgrade() {
                home.generation.set(home.generation.get() + 1);
                home.cancel_job.take();
                home.stream.take();
                if let Some(process) = home.process.take() {
                    process.close();
                }
                home.busy.set(false);
                home.job.replace(None);
                home.pending_document.take();
                home.library.pending.take();
                home.library.reading.set(false);
                home.pending_share.take();
                home.reviewing.take();
                home.receipt.take();
                home.library_page.take();
                home.library_checks.take();
                home.cited_refresh_pending.set(false);
            }
            glib::Propagation::Proceed
        });

        // Number keys pick the window destinations in sidebar order.
        let keys = gtk::ShortcutController::new();
        keys.set_scope(gtk::ShortcutScope::Managed);
        for (index, section) in SECTIONS.into_iter().enumerate() {
            let home = Rc::downgrade(self);
            keys.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(&format!("<Control>{}", index + 1)),
                Some(gtk::CallbackAction::new(move |_, _| {
                    if let Some(home) = home.upgrade() {
                        home.select(section);
                    }
                    glib::Propagation::Stop
                })),
            ));
        }
        self.window.add_controller(keys);
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let home = Rc::downgrade(self);
        drop.connect_drop(move |_, value, _, _| {
            let (Some(home), Ok(files)) = (home.upgrade(), value.get::<gdk::FileList>()) else {
                return false;
            };
            let paths: Vec<_> = files.files().into_iter().filter_map(library::local_path).collect();
            home.drop_paths(paths)
        });
        self.window.add_controller(drop);
        self.render();
    }

    /// One engine call on the window's own connection, off the main thread.
    async fn call<T: Send + 'static>(
        self: &Rc<Self>,
        turn: impl FnOnce(&mut Stream) -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let generation = self.generation.get();
        let mut stream = match self.stream.take() {
            Some(stream) => stream,
            None => {
                let (process, stream) = Process::start()?;
                if let Some(old) = self.process.replace(Some(process)) {
                    old.close();
                }
                stream
            }
        };
        let (stream, result) = gio::spawn_blocking(move || {
            let result = turn(&mut stream);
            (stream, result)
        })
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
        if generation != self.generation.get() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        match &result {
            Err(error) if error.kind() != io::ErrorKind::InvalidInput => {
                if let Some(process) = self.process.take() {
                    process.close();
                }
            }
            _ => self.stream.set(Some(stream)),
        }
        result
    }

    fn load(self: &Rc<Self>) {
        let home = self.clone();
        glib::spawn_future_local(async move {
            match home.call(|stream| stream.home_model()).await {
                Ok(model) => {
                    home.sidebar.remove_all();
                    let keys = gtk::ShortcutController::new();
                    keys.set_scope(gtk::ShortcutScope::Managed);
                    for (index, row) in model.sections.iter().enumerate() {
                        let window = Rc::downgrade(&home);
                        let section = row.section;
                        keys.add_shortcut(gtk::Shortcut::new(
                            gtk::ShortcutTrigger::parse_string(&format!("<Control>{}", index + 1)),
                            Some(gtk::CallbackAction::new(move |_, _| {
                                if let Some(home) = window.upgrade() {
                                    home.select(section);
                                }
                                glib::Propagation::Stop
                            })),
                        ));
                        let line = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
                        line.append(&gtk::Image::from_icon_name(icon(row.section)));
                        let title = if row.section == HomeSection::ThisDocument {
                            &model.words.documents
                        } else {
                            &row.title
                        };
                        line.append(&gtk::Label::builder().label(title).xalign(0.0).build());
                        let item = gtk::ListBoxRow::builder().child(&line).build();
                        item.update_property(&[gtk::accessible::Property::Label(title)]);
                        home.sidebar.append(&item);
                    }
                    home.window.add_controller(keys);
                    home.choose.set_tooltip_text(Some(&model.words.choose_document));
                    home.choose
                        .update_property(&[gtk::accessible::Property::Label(&model.words.choose_document)]);
                    home.refresh.set_tooltip_text(Some(&model.words.refresh));
                    home.refresh
                        .update_property(&[gtk::accessible::Property::Label(&model.words.refresh)]);
                    home.cancel.set_label(&model.words.cancel);
                    home.model.replace(Some(model));
                    home.messages.borrow_mut()[slot(home.section.get())] = None;
                    home.select_sidebar(home.section.get());
                    if !home.busy.get() {
                        if let Some(path) = home.pending_document.take() {
                            home.open(path);
                        } else if home.pending_share.borrow().is_none() {
                            home.refresh();
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                Err(error) => home.messages.borrow_mut()[slot(home.section.get())] = Some(problem(&error)),
            }
            home.render();
            home.show_pending_share();
        });
    }

    /// Switches Cited's filter. The old list goes at once, so a failed read never leaves
    /// older citations to act on under the new filter.
    fn set_since_opening(self: &Rc<Self>, since: bool) {
        if self.since_opening.replace(since) == since {
            return;
        }
        self.groups.borrow_mut().clear();
        self.scopes.borrow_mut().clear();
        if self.section.get() == HomeSection::Cited && self.model.borrow().is_some() {
            // A read already running is followed by this one.
            if self.busy.get() {
                self.cited_refresh_pending.set(true);
            } else {
                self.refresh();
            }
        }
    }

    fn select_sidebar(&self, section: HomeSection) {
        let index = self
            .model
            .borrow()
            .as_ref()
            .and_then(|model| model.sections.iter().position(|row| row.section == section));
        let row = index.and_then(|index| self.sidebar.row_at_index(index as i32));
        if self.sidebar.selected_row() != row {
            self.sidebar.select_row(row.as_ref());
        }
    }

    fn select(self: &Rc<Self>, section: HomeSection) {
        if self.model.borrow().is_none() {
            return;
        }
        self.select_sidebar(section);
        if self.section.get() == section {
            return;
        }
        self.reviewing.take();
        self.section.set(section);
        if !self.busy.get() {
            self.refresh();
        }
        self.render();
    }

    fn refresh(self: &Rc<Self>) {
        match self.section.get() {
            HomeSection::Cited if self.since_opening.get() => self.run(HomeWork::CitedSinceOpening {}),
            HomeSection::Cited => self.run(HomeWork::Cited {}),
            HomeSection::AddedByAi => self.read_ai_additions(self.ai_offset.get(), None),
            HomeSection::Library => self.read_library(),
            HomeSection::ThisDocument => {}
        }
    }

    /// The Library page: a quick read, not a window job.
    fn library_query(&self) -> Option<HomeSourceQuery> {
        Some(self.overview.borrow().as_ref()?.page.as_ref()?.query.clone())
    }

    fn read_overview(self: &Rc<Self>, browse: Option<HomeSourceQuery>) {
        self.read_editor(None, Vec::new(), browse);
    }

    fn read_editor(
        self: &Rc<Self>,
        command: Option<LibraryCommand>,
        values: Vec<String>,
        browse: Option<HomeSourceQuery>,
    ) {
        if self.busy.replace(true) {
            return;
        }
        let destination = HomeSection::Library;
        let revision = self.library_page.borrow().as_ref().map_or(0, |(revision, _)| *revision);
        let selected = self
            .library_checks
            .borrow()
            .iter()
            .filter(|(_, check)| check.is_active())
            .map(|(id, _)| id.clone())
            .collect();
        let refresh_local = browse.is_none();
        self.overview_stale.set(false);
        let query = browse.or_else(|| self.library_query());
        self.messages.borrow_mut()[slot(destination)] = None;
        self.render();
        let home = self.clone();
        let library = self.library_file.borrow().clone();
        glib::spawn_future_local(async move {
            if refresh_local {
                match home
                    .call(move |stream| stream.home_library(command, revision, values, selected))
                    .await
                {
                    Ok(mut page) => {
                        if let Some(text) = page.copy.take() {
                            home.window.clipboard().set_text(&text);
                        }
                        home.library_page
                            .replace(Some((page.revision, home.library_browser(&page))));
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                    Err(error) => home.messages.borrow_mut()[slot(destination)] = Some(problem(&error)),
                }
            }
            if matches!(
                command,
                Some(
                    LibraryCommand::Apply
                        | LibraryCommand::Save
                        | LibraryCommand::Trash
                        | LibraryCommand::Restore
                        | LibraryCommand::Undo
                        | LibraryCommand::Import
                )
            ) {
                home.library.stale.set(true);
            }
            if command.is_none() {
                match home.call(move |stream| stream.home_overview(library, query)).await {
                    Ok(overview) => {
                        if overview.problem.is_some()
                            || home
                                .overview
                                .borrow()
                                .as_ref()
                                .is_some_and(|old| old.name != overview.name || old.path != overview.path)
                        {
                            home.reports.borrow_mut()[slot(destination)] = None;
                        }
                        home.overview.replace(Some(overview));
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                    Err(error) => {
                        home.overview.take();
                        home.reports.borrow_mut()[slot(destination)] = None;
                        home.messages.borrow_mut()[slot(destination)] = Some(problem(&error));
                    }
                }
            }
            home.end(destination);
        });
    }

    fn read_ai_additions(self: &Rc<Self>, offset: usize, change: Option<SystemReferenceChange>) {
        if self.busy.replace(true) {
            return;
        }
        let destination = HomeSection::AddedByAi;
        self.messages.borrow_mut()[slot(destination)] = None;
        if change.is_some() {
            self.ai_additions.take();
        }
        self.render();
        let home = self.clone();
        glib::spawn_future_local(async move {
            let result = home
                .call(move |stream| {
                    if let Some(change) = change {
                        stream.change_reference(&change)?;
                    }
                    stream.ai_additions(offset)
                })
                .await;
            match result {
                Ok(state) => {
                    crate::tray::set_ai_additions(&state);
                    home.ai_additions.replace(Some(state));
                    home.ai_offset.set(offset);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                Err(error) => home.messages.borrow_mut()[slot(destination)] = Some(problem(&error)),
            };
            home.end(destination);
        });
    }

    fn open(self: &Rc<Self>, path: String) {
        if self.busy.get() || self.model.borrow().is_none() {
            self.pending_document.replace(Some(path));
        } else {
            self.section.set(HomeSection::ThisDocument);
            self.select_sidebar(HomeSection::ThisDocument);
            self.run(HomeWork::OpenDocument { path });
        }
    }

    fn input_changed(self: &Rc<Self>) {
        let blank = Self::text(&self.input).trim().is_empty();
        if self.input_blank.replace(blank) != blank {
            self.render();
            self.input.grab_focus();
        }
    }

    fn text(view: &gtk::TextView) -> String {
        let buffer = view.buffer();
        buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).into()
    }

    fn choose_document(self: &Rc<Self>) {
        let Some(model) = self
            .model
            .borrow()
            .as_ref()
            .map(|model| (model.words.choose_document.clone(), model.document_extensions.clone()))
        else {
            return;
        };
        if self.busy.get() {
            return;
        }
        let (prompt, extensions) = model;
        let filter = gtk::FileFilter::new();
        for extension in &extensions {
            filter.add_suffix(extension);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title(prompt.trim_end_matches('…'))
            .accept_label(prompt.trim_end_matches('…'))
            .filters(&filters)
            .default_filter(&filter)
            .build();
        let home = self.clone();
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            let Some(path) = chosen
                .ok()
                .and_then(|file| file.path())
                .and_then(|path| path.into_os_string().into_string().ok())
            else {
                return;
            };
            home.open(path);
        });
    }

    fn save(self: &Rc<Self>, name: String, work: impl FnOnce(String) -> HomeWork + 'static) {
        if self.busy.get() {
            return;
        }
        let dialog = gtk::FileDialog::builder().initial_name(name).build();
        let home = self.clone();
        let generation = self.generation.get();
        let section = self.section.get();
        dialog.save(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            if generation == home.generation.get()
                && let Some(path) = chosen
                    .ok()
                    .and_then(|file| file.path())
                    .and_then(|path| path.into_os_string().into_string().ok())
            {
                home.run_in(work(path), section);
            }
        });
    }

    fn words<T>(&self, read: impl FnOnce(&ibis_core::contract::home::HomeWords) -> T) -> Option<T> {
        self.model.borrow().as_ref().map(|model| read(&model.words))
    }

    fn start_references(self: &Rc<Self>) {
        if let Some(name) = self.words(|words| words.references_filename.clone()) {
            self.save(format!("{name}.bib"), |destination| HomeWork::StartReferences {
                destination,
            });
        }
    }

    fn launch_result(self: &Rc<Self>) -> impl FnOnce(Result<(), glib::Error>) + 'static {
        let home = self.clone();
        let destination = self.section.get();
        move |result| {
            if result.is_err() {
                home.messages.borrow_mut()[slot(destination)] = Some(word("picker-native-request-failed"));
                home.render();
            }
        }
    }

    fn reveal(self: &Rc<Self>, path: &str) {
        gtk::FileLauncher::new(Some(&gio::File::for_path(path))).open_containing_folder(
            Some(&self.window),
            gio::Cancellable::NONE,
            self.launch_result(),
        );
    }

    fn launch_file(self: &Rc<Self>, path: &str) {
        gtk::FileLauncher::new(Some(&gio::File::for_path(path))).launch(
            Some(&self.window),
            gio::Cancellable::NONE,
            self.launch_result(),
        );
    }

    fn set_document(&self, document: HomeDocument) {
        self.reviewing.take();
        if self
            .receipt
            .borrow()
            .as_ref()
            .is_some_and(|receipt| match &receipt.undo {
                Undo::Manuscript { path, .. }
                | Undo::Bib {
                    recheck: Some(path), ..
                } => *path != document.path,
                Undo::Bib { recheck: None, .. } => false,
            })
        {
            self.receipt.take();
        }
        let index = slot(HomeSection::ThisDocument);
        if self
            .document
            .borrow()
            .as_ref()
            .is_none_or(|open| open.path != document.path)
        {
            self.styles.borrow_mut()[index] = None;
        }
        self.document.replace(Some(document));
        self.clear_document_report();
        self.messages.borrow_mut()[index] = None;
    }

    fn clear_document_report(&self) {
        let index = slot(HomeSection::ThisDocument);
        self.reports.borrow_mut()[index] = None;
        self.bibliographies.borrow_mut()[index] = None;
        self.output_reports.borrow_mut()[index] = None;
    }

    fn run(self: &Rc<Self>, work: HomeWork) {
        self.run_in(work, self.section.get());
    }

    fn run_in(self: &Rc<Self>, work: HomeWork, destination: HomeSection) {
        if self.busy.get() || self.model.borrow().is_none() {
            return;
        }
        self.reviewing.take();
        let share_work = matches!(
            work,
            HomeWork::Share { .. } | HomeWork::AcknowledgePack { .. } | HomeWork::Upload { .. }
        );
        // A check or a new library changes what the Library page says.
        if matches!(work, HomeWork::CheckLibrary {} | HomeWork::StartReferences { .. }) {
            self.overview_stale.set(true);
        }
        self.busy.set(true);
        self.job.replace(None);
        if !share_work {
            self.messages.borrow_mut()[slot(destination)] = None;
            self.output_reports.borrow_mut()[slot(destination)] = None;
        }
        if matches!(work, HomeWork::Cited {} | HomeWork::CitedSinceOpening {}) {
            self.bibliographies.borrow_mut()[slot(destination)] = None;
            self.cited_refresh_pending.set(false);
        }
        self.render();
        let home = self.clone();
        let generation = self.generation.get();
        glib::spawn_future_local(async move {
            if generation != home.generation.get() {
                return;
            }
            let library = if matches!(work, HomeWork::LibraryChange { .. })
                || destination == HomeSection::Library
                    && matches!(work, HomeWork::CopyCitation { .. } | HomeWork::OpenReference { .. })
            {
                None
            } else {
                home.library_file.borrow().clone()
            };
            if matches!(work, HomeWork::Cited {} | HomeWork::CitedSinceOpening {}) {
                let library = library.clone();
                let query = home.library_query();
                match home.call(move |stream| stream.home_overview(library, query)).await {
                    Ok(overview) => {
                        home.overview.replace(Some(overview));
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                    Err(_) => {
                        home.overview.take();
                    }
                }
            }
            let answer = home.run_job(library, work.clone(), generation).await;
            if generation != home.generation.get() {
                return;
            }
            home.cancel_job.take();
            match answer {
                Ok(state) => home.complete(state, work, destination),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => {
                    if document_check(&work) {
                        home.clear_document_report();
                    }
                    let message = problem(&error);
                    if let HomeWork::Share { source, options } = work {
                        home.resume_share(source, options, &message);
                    } else if matches!(work, HomeWork::Upload { .. }) {
                        home.end(destination);
                        if let Some(model) = home.model.borrow().as_ref() {
                            home.upload_result(&model.words, &model.words.upload_unknown, None);
                        }
                    } else {
                        home.messages.borrow_mut()[slot(destination)] = Some(message);
                        home.end(destination);
                    }
                }
            }
        });
    }

    async fn run_job(
        self: &Rc<Self>,
        library: Option<String>,
        work: HomeWork,
        generation: u64,
    ) -> io::Result<HomeJobState> {
        use futures_util::{FutureExt, select_biased};

        let mut job = self.call(move |stream| stream.home_start(library, work)).await?;
        let (send, cancel) = oneshot::channel();
        let mut cancel = cancel.fuse();
        self.cancel_job.replace(Some(send));
        loop {
            if !job.running {
                return Ok(job);
            }
            let id = job.id;
            self.job.replace(Some(job.clone()));
            self.show_busy();
            'waiting: loop {
                let mut stream = self.stream.take().ok_or(io::ErrorKind::BrokenPipe)?;
                let changes = stream.changes.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
                let notices = select_biased! {
                    _ = cancel => None,
                    batch = changes.recv().fuse() => Some(batch.ok_or(io::ErrorKind::BrokenPipe)?),
                };
                if generation != self.generation.get() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                self.stream.set(Some(stream));
                let Some(notices) = notices else {
                    job = self.call(move |stream| stream.home_cancel(id)).await?;
                    break;
                };
                for notice in notices {
                    match notice {
                        Notice::Job(state) if state.id == id => {
                            job = std::sync::Arc::unwrap_or_clone(state);
                            break 'waiting;
                        }
                        Notice::Resync => self.call(Stream::subscribe).await?,
                        Notice::Job(_) | Notice::Settings | Notice::Opened(_) | Notice::Worker(_) => {}
                    }
                }
            }
        }
    }

    fn complete(self: &Rc<Self>, answer: HomeJobState, work: HomeWork, destination: HomeSection) {
        if let Some(document) = answer.opened_document {
            self.set_document(document);
        }
        let Some(result) = answer.result else {
            if document_check(&work) {
                self.clear_document_report();
            }
            if let HomeWork::Share { source, options } = work {
                self.resume_share(source, options, &answer.status);
                return;
            }
            if matches!(work, HomeWork::Upload { .. }) {
                self.end(destination);
                if let Some(model) = self.model.borrow().as_ref() {
                    self.upload_result(&model.words, &answer.status, None);
                }
                return;
            }
            self.messages.borrow_mut()[slot(destination)] = Some(answer.status);
            self.end(destination);
            return;
        };
        let say = |text: String| self.messages.borrow_mut()[slot(destination)] = Some(text);
        // A library check contributes one preview for its file.
        let fixes = match &result {
            HomeResult::Report { report } if !report.fixes.is_empty() => report
                .fixes_file
                .clone()
                .map(|path| (PathBuf::from(path), report.fixes.clone())),
            _ => None,
        };
        let mut bibliography_items = Vec::new();
        match result {
            HomeResult::Document { document } => self.set_document(document),
            HomeResult::Report { report } if matches!(work, HomeWork::Upload { .. }) => {
                self.end(destination);
                if let Some(model) = self.model.borrow().as_ref() {
                    self.upload_result(&model.words, &report.message, report.link.as_deref());
                }
                return;
            }
            HomeResult::Report { report }
                if matches!(
                    work,
                    HomeWork::ExportDocument { .. }
                        | HomeWork::ExportReferences { .. }
                        | HomeWork::FinishDocument { .. }
                ) =>
            {
                self.output_reports.borrow_mut()[slot(destination)] = Some(report);
            }
            HomeResult::Report { report } => {
                if let Some(append) = report.project_append.as_deref() {
                    crate::tray::set_append(append.clone());
                }
                if let Some(tools) = &report.tools {
                    self.evidence.set(None);
                    bibliography_items.clone_from(&tools.items);
                    self.bibliographies.borrow_mut()[slot(destination)] = None;
                    if matches!(work, HomeWork::OpenDocument { .. }) {
                        self.remember_document(&tools.path);
                    }
                }
                if let Some(undo) = &report.undo {
                    self.receipt.replace(Some(Receipt {
                        text: undo.text.clone(),
                        undo: Undo::Manuscript {
                            path: undo.path.clone(),
                            token: undo.token.clone(),
                        },
                    }));
                }
                self.reports.borrow_mut()[slot(destination)] = Some(report);
            }
            HomeResult::Pack { pack } => {
                self.end(destination);
                let edit = match work {
                    HomeWork::Share { source, options } => Some((source, options)),
                    HomeWork::AcknowledgePack { .. } => self.pack_edit.take(),
                    _ => None,
                };
                if let Some((source, options)) = edit {
                    self.review_pack(pack, source, options);
                }
                return;
            }
            HomeResult::Cited {
                groups,
                message,
                scopes,
            } => {
                if groups.is_empty() {
                    say(message);
                }
                self.groups.replace(groups);
                self.scopes.replace(scopes);
                self.scope.set(0);
                bibliography_items = self.cited_items();
            }
            HomeResult::Copied {
                text,
                html,
                rtf,
                message,
            } => {
                // GNOME lets only the focused app set the clipboard; this window is in front.
                self.window
                    .clipboard()
                    .set_content(Some(&crate::citation_content(&text, html.as_deref(), rtf.as_deref())))
                    .map_or_else(|_| say(word("picker-native-request-failed")), |()| say(message));
            }
            HomeResult::Bibliography { text, html, rtf } => {
                if (destination != HomeSection::Cited || !self.cited_refresh_pending.get()) && !text.trim().is_empty() {
                    self.bibliographies.borrow_mut()[slot(destination)] = Some(Bibliography { text, html, rtf });
                }
            }
            HomeResult::LibraryChanged { item } => {
                if let Some(item) = item {
                    self.library.query.borrow_mut().selected = Some(item);
                }
                self.library.stale.set(true);
                if !self.editing_library.get() {
                    self.library_page.take();
                }
            }
            HomeResult::Open { uri } => {
                gtk::UriLauncher::new(&uri).launch(Some(&self.window), gio::Cancellable::NONE, self.launch_result());
            }
            HomeResult::Library { path, message } => {
                self.library_file.replace(Some(path.clone()));
                self.overview.take();
                (self.hooks.use_library)(path);
                say(message);
                self.overview_stale.set(true);
            }
        }
        if !bibliography_items.is_empty()
            && self.pending_document.borrow().is_none()
            && (destination != HomeSection::Cited
                || (self.section.get() == destination && !self.cited_refresh_pending.get()))
        {
            self.busy.set(false);
            self.review_bibliography(destination, bibliography_items);
        } else if let Some((path, set)) = fixes
            && self.section.get() == destination
            && self.pending_document.borrow().is_none()
        {
            self.busy.set(false);
            self.job.take();
            self.preview(None, None, move |apply| BibRequest::Fix {
                path: path.clone(),
                keys: None,
                documents: Vec::new(),
                journals: false,
                capitals: false,
                sort: false,
                files: false,
                pdfs: false,
                set: set.clone(),
                apply,
            });
        } else {
            self.end(destination);
        }
    }

    fn preview_library_tool(self: &Rc<Self>, path: String, tidy: bool, files: bool, pdfs: bool) {
        let path = PathBuf::from(path);
        self.preview(None, None, move |apply| BibRequest::Fix {
            path: path.clone(),
            keys: None,
            documents: Vec::new(),
            journals: tidy,
            capitals: tidy,
            sort: false,
            files,
            pdfs,
            set: Vec::new(),
            apply,
        });
    }

    /// Reserve the connection synchronously, before a second activation
    /// can queue another preview, Apply or Undo.
    fn begin_bib(self: &Rc<Self>) {
        self.reviewing.take();
        self.busy.set(true);
        self.messages.borrow_mut()[slot(self.section.get())] = None;
        self.render();
    }

    async fn bib(self: &Rc<Self>, request: BibRequest, destination: HomeSection) -> Option<BibResult> {
        let answer = self.call(move |stream| stream.bib(&request)).await;
        let failed = match answer {
            Ok(BibResult::Refused { .. }) => word("picker-native-request-failed"),
            Ok(result) => return Some(result),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => return None,
            Err(error) => problem(&error),
        };
        self.messages.borrow_mut()[slot(destination)] = Some(failed);
        self.end(destination);
        None
    }

    fn preview(
        self: &Rc<Self>,
        finding: Option<usize>,
        recheck: Option<String>,
        request: impl Fn(Option<Fingerprint>) -> BibRequest + 'static,
    ) {
        if self.busy.get() {
            return;
        }
        let destination = self.section.get();
        self.begin_bib();
        let home = self.clone();
        glib::spawn_future_local(async move {
            let Some(result) = home.bib(request(None), destination).await else {
                return;
            };
            if home.section.get() != destination || home.pending_document.borrow().is_some() {
                home.end(destination);
                return;
            }
            if let BibResult::Preview(preview) = result {
                let changes = preview.changes;
                match changes.presentation {
                    ChangePresentation::Unchanged => {
                        home.messages.borrow_mut()[slot(destination)] = Some(changes.summary);
                    }
                    ChangePresentation::Inline | ChangePresentation::Diff => {
                        home.reviewing.replace(Some(Rc::new(InlineReview {
                            request: request(Some(changes.confirm.clone())),
                            changes,
                            finding,
                            recheck,
                        })));
                    }
                    ChangePresentation::Batch => {
                        // Keep the connection available for Apply while the modal dialog is up.
                        home.busy.set(false);
                        home.render();
                        let confirmed = request(Some(changes.confirm.clone()));
                        let weak = Rc::downgrade(&home);
                        home.words(|words| {
                            crate::review::present(&home.window, &changes, words, move || {
                                if let Some(home) = weak.upgrade() {
                                    home.apply(confirmed, recheck);
                                }
                            });
                        });
                        return;
                    }
                }
            }
            home.end(destination);
        });
    }

    fn inline_review(self: &Rc<Self>, model: &HomeModel, finding: Option<usize>) -> Option<gtk::Box> {
        let review = self
            .reviewing
            .borrow()
            .clone()
            .filter(|review| review.finding == finding)?;
        let weak = Rc::downgrade(self);
        let pending = review.clone();
        Some(crate::review::inline(&review.changes, &model.words, move |apply| {
            let Some(home) = weak.upgrade() else { return };
            if home.busy.get()
                || !home
                    .reviewing
                    .borrow()
                    .as_ref()
                    .is_some_and(|now| Rc::ptr_eq(now, &pending))
            {
                return;
            }
            home.reviewing.take();
            if apply {
                home.apply(pending.request.clone(), pending.recheck.clone());
            } else {
                home.render();
            }
        }))
    }

    fn apply(self: &Rc<Self>, request: BibRequest, recheck: Option<String>) {
        if self.busy.get() {
            return;
        }
        let path = match &request {
            BibRequest::Fix { path, .. } | BibRequest::Add { path, .. } => path.clone(),
            _ => return,
        };
        let destination = self.section.get();
        self.begin_bib();
        let home = self.clone();
        glib::spawn_future_local(async move {
            let Some(result) = home.bib(request, destination).await else {
                return;
            };
            if let BibResult::Applied(change) = result {
                home.receipt.replace(change.undo.map(|token| Receipt {
                    text: format!("{} · {}", change.changes.file, change.changes.summary),
                    undo: Undo::Bib {
                        path: path.clone(),
                        token,
                        recheck: recheck.clone(),
                    },
                }));
                home.bib_changed(path, recheck, destination);
            } else {
                home.end(destination);
            }
        });
    }

    fn bib_changed(self: &Rc<Self>, path: PathBuf, recheck: Option<String>, destination: HomeSection) {
        if let Some(path) = recheck {
            self.reports.borrow_mut()[slot(HomeSection::ThisDocument)] = None;
            if self.pending_document.borrow().is_none() {
                self.busy.set(false);
                self.run_in(HomeWork::CheckDocument { path }, HomeSection::ThisDocument);
                return;
            }
        } else {
            self.overview_stale.set(true);
            (self.hooks.use_library)(path.to_string_lossy().into_owned());
        }
        self.end(destination);
    }

    fn undo_receipt(self: &Rc<Self>) {
        if self.busy.get() {
            return;
        }
        let Some(receipt) = self.receipt.take() else { return };
        match receipt.undo {
            Undo::Manuscript { path, token } => {
                self.run_in(HomeWork::UndoRename { path, token }, HomeSection::ThisDocument);
            }
            Undo::Bib { path, token, recheck } => {
                let destination = self.section.get();
                self.begin_bib();
                let home = self.clone();
                glib::spawn_future_local(async move {
                    let request = BibRequest::Undo {
                        path: path.clone(),
                        token,
                    };
                    if let Some(result) = home.bib(request, destination).await {
                        if matches!(result, BibResult::Undone {}) {
                            home.bib_changed(path, recheck, destination);
                        } else {
                            home.end(destination);
                        }
                    }
                });
            }
        }
    }

    fn end(self: &Rc<Self>, destination: HomeSection) {
        self.busy.set(false);
        self.job.replace(None);
        let paths = self.library.pending.take();
        if !paths.is_empty() {
            self.change_library(ibis_core::contract::home::HomeLibraryChange::ImportFiles { paths });
        } else if let Some(path) = self.pending_document.take() {
            self.open(path);
        } else if self.section.get() != destination
            || (destination == HomeSection::Cited && self.cited_refresh_pending.get())
            || (self.section.get() == HomeSection::Library && (self.library.stale.get() || self.overview_stale.get()))
        {
            self.refresh();
        }
        self.render();
        self.show_pending_share();
    }

    fn show_busy(&self) {
        self.busy_bar.set_visible(self.busy.get());
        let job = self.job.borrow();
        self.cancel.set_visible(job.is_some());
        self.job_status
            .set_label(job.as_ref().map_or("", |job| job.status.as_str()));
        self.cancel
            .set_sensitive(self.cancel_job.borrow().is_some() && job.as_ref().is_some_and(|job| job.cancellable));
        self.page.set_sensitive(!self.busy.get() || self.library.reading.get());
    }

    /// Draw the section from the window's state.
    fn render(self: &Rc<Self>) {
        let had_focus = GtkWindowExt::focus(&self.window).is_some_and(|focus| focus.is_ancestor(&self.page));
        // The box gets a new frame on every draw, so the old one lets it go first.
        self.library.detach_search();
        if let Some(frame) = self.input.parent().and_downcast::<gtk::ScrolledWindow>() {
            frame.set_child(gtk::Widget::NONE);
        }
        while let Some(child) = self.page.first_child() {
            self.page.remove(&child);
        }
        self.show_busy();
        let section = self.section.get();
        self.refresh.set_visible(matches!(
            section,
            HomeSection::Library | HomeSection::Cited | HomeSection::AddedByAi
        ));
        self.choose.set_visible(self.model.borrow().is_some());
        let model = self.model.borrow();
        let Some(model) = model.as_ref() else {
            if let Some(message) = &self.messages.borrow()[slot(section)] {
                self.page.append(&label(message));
                let again = button(&word("setup-try-again"), false);
                again.set_halign(gtk::Align::Start);
                let home = Rc::downgrade(self);
                again.connect_clicked(move |_| {
                    if let Some(home) = home.upgrade() {
                        home.load();
                    }
                });
                self.page.append(&again);
            } else {
                self.page.append(
                    &gtk::Spinner::builder()
                        .spinning(true)
                        .halign(gtk::Align::Center)
                        .build(),
                );
            }
            return;
        };
        if section == HomeSection::ThisDocument && self.document.borrow().is_none() {
            self.title.set_title(&model.words.documents);
        } else if let Some(row) = model.sections.iter().find(|row| row.section == section) {
            self.title.set_title(&row.title);
        }
        if let Some(message) = &self.messages.borrow()[slot(section)] {
            self.page.append(&dim(message));
        }
        if let Some(receipt) = self.receipt.borrow().as_ref() {
            self.page.append(&self.receipt_row(&model.words, receipt));
        }
        let actions = gio::SimpleActionGroup::new();
        self.page.insert_action_group("home", Some(&actions));
        if let Some(output) = &self.output_reports.borrow()[slot(section)] {
            self.report(model, &actions, output, true);
        }
        match section {
            HomeSection::Library => self.library_page(model),
            HomeSection::ThisDocument => self.document_section(model, &actions),
            HomeSection::Cited => self.cited_section(model, &actions),
            HomeSection::AddedByAi => self.additions_section(),
        }
        if let Some(report) = &self.reports.borrow()[slot(section)] {
            self.report(model, &actions, report, false);
        }
        if had_focus && GtkWindowExt::focus(&self.window).is_none() {
            self.page.child_focus(gtk::DirectionType::TabForward);
        }
    }

    /// A named action on the page for one menu item.
    fn action(self: &Rc<Self>, actions: &gio::SimpleActionGroup, name: &str, run: impl Fn(&Rc<Self>) + 'static) {
        let action = gio::SimpleAction::new(name, None);
        let home = Rc::downgrade(self);
        action.connect_activate(move |_, _| {
            if let Some(home) = home.upgrade() {
                run(&home);
            }
        });
        actions.add_action(&action);
    }

    fn on_click(self: &Rc<Self>, button: &gtk::Button, run: impl Fn(&Rc<Self>) + 'static) {
        let home = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            if let Some(home) = home.upgrade() {
                run(&home);
            }
        });
    }

    fn append_exports(menu: &gio::Menu, exports: &[HomeExport], prefix: &str, mut bind: impl FnMut(&str, &HomeExport)) {
        for (index, export) in exports.iter().enumerate() {
            let name = format!("{prefix}-export{index}");
            menu.append(Some(&export.label), Some(&format!("home.{name}")));
            bind(&name, export);
        }
    }

    fn export_menu(
        self: &Rc<Self>,
        actions: &gio::SimpleActionGroup,
        words: &HomeWords,
        prefix: &str,
        exports: &[HomeExport],
        export: impl Fn(&Rc<Self>, &HomeExport) + Clone + 'static,
    ) -> gtk::MenuButton {
        let menu = gio::Menu::new();
        Self::append_exports(&menu, exports, prefix, |name, choice| {
            let (export, choice) = (export.clone(), choice.clone());
            self.action(actions, name, move |home| export(home, &choice));
        });
        gtk::MenuButton::builder()
            .label(&words.export_references)
            .menu_model(&menu)
            .valign(gtk::Align::Center)
            .build()
    }

    fn library_page(self: &Rc<Self>, model: &HomeModel) {
        let words = &model.words;
        self.library_section(model);
        if self.library.detail.get() {
            return;
        }
        if let Some((_, editor)) = self.library_page.borrow().as_ref() {
            self.page.append(editor);
        }
        let library = adw::PreferencesGroup::builder().title(&words.library).build();
        if let Some(action) = gio::Application::default().and_then(|app| app.lookup_action("sync-review")) {
            let review = adw::ActionRow::builder()
                .title(word("sync-alert-title"))
                .action_name("app.sync-review")
                .activatable(true)
                .build();
            action
                .bind_property("state", &review, "visible")
                .transform_to(|_, value: glib::Variant| value.get::<bool>())
                .sync_create()
                .build();
            library.add(&review);
        }
        if let Some(overview) = self.overview.borrow().as_ref() {
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&overview.name).as_str())
                .subtitle(glib::markup_escape_text(overview.path.as_deref().unwrap_or(&overview.kind)).as_str())
                .subtitle_lines(1)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name(if overview.path.is_some() {
                "x-office-document-symbolic"
            } else {
                "accessories-dictionary-symbolic"
            }));
            if let Some(references) = &overview.references {
                row.add_suffix(
                    &gtk::Label::builder()
                        .label(references)
                        .css_classes(["dim-label"])
                        .build(),
                );
            }
            library.add(&row);
            if let Some(problem) = &overview.problem {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(problem).as_str())
                    .build();
                row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
                library.add(&row);
            } else {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&overview.checked).as_str())
                    .build();
                library.add(&row);
            }
            if !overview.actions.is_empty() {
                library.add(&self.library_tools(&overview.actions));
            }
        } else {
            library.add(
                &adw::ActionRow::builder()
                    .child(&gtk::Spinner::builder().spinning(true).build())
                    .build(),
            );
        }
        self.page.append(&library);
        if let Some(review) = self.inline_review(model, None) {
            self.page.append(&review);
        }

        self.reference_input(words);
        if let Some(page) = self
            .overview
            .borrow()
            .as_ref()
            .and_then(|overview| overview.page.as_ref())
        {
            self.browser(words, page);
        }
    }

    fn document_list(self: &Rc<Self>, model: &HomeModel) {
        let words = &model.words;
        let documents = adw::PreferencesGroup::builder()
            .title(&words.documents)
            .description(&words.drop_document)
            .build();
        let recent = self.recent_documents(&model.document_extensions);
        for local in &recent {
            let path = std::path::Path::new(local);
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let location = if recent
                .iter()
                .any(|other| other != local && std::path::Path::new(other).file_name() == path.file_name())
            {
                path.parent().and_then(|dir| dir.to_str()).unwrap_or_default()
            } else {
                ""
            };
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&name).as_str())
                .subtitle(glib::markup_escape_text(location).as_str())
                .subtitle_lines(1)
                .activatable(true)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("x-office-document-symbolic"));
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            let home = Rc::downgrade(self);
            let path = local.to_owned();
            row.connect_activated(move |_| {
                if let Some(home) = home.upgrade() {
                    home.open(path.clone());
                }
            });
            documents.add(&row);
        }
        let choose = button(&words.choose_document, false);
        choose.set_halign(gtk::Align::Start);
        choose.set_margin_top(design::GAP_RELATED);
        self.on_click(&choose, |home| home.choose_document());
        documents.add(&choose);
        self.page.append(&documents);
    }

    fn library_browser(self: &Rc<Self>, page: &HomeLibraryPage) -> adw::PreferencesGroup {
        self.editing_library.set(
            !page
                .buttons
                .iter()
                .any(|button| button.command == LibraryCommand::Search),
        );
        let browser = adw::PreferencesGroup::builder().title(&page.heading).build();
        browser.set_description(page.message.as_deref());
        let mut inputs: Vec<Box<dyn Fn() -> String>> = Vec::new();
        for field in &page.fields {
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&field.label).as_str())
                .build();
            if field.choices.is_empty() {
                let entry = gtk::Entry::builder()
                    .text(&field.value)
                    .valign(gtk::Align::Center)
                    .build();
                entry.update_property(&[gtk::accessible::Property::Label(&field.label)]);
                row.add_suffix(&entry);
                row.set_activatable_widget(Some(&entry));
                inputs.push(Box::new(move || entry.text().into()));
            } else {
                let choices: Vec<_> = field.choices.iter().map(String::as_str).collect();
                let dropdown = gtk::DropDown::from_strings(&choices);
                dropdown.set_valign(gtk::Align::Center);
                dropdown.set_selected(
                    choices
                        .iter()
                        .position(|value| *value == field.value.as_str())
                        .map_or(gtk::INVALID_LIST_POSITION, |i| i as u32),
                );
                dropdown.update_property(&[gtk::accessible::Property::Label(&field.label)]);
                row.add_suffix(&dropdown);
                row.set_activatable_widget(Some(&dropdown));
                let choices = field.choices.clone();
                inputs.push(Box::new(move || {
                    choices.get(dropdown.selected() as usize).cloned().unwrap_or_default()
                }));
            }
            browser.add(&row);
        }
        let inputs = Rc::new(inputs);
        let actions = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .build();
        for action in &page.buttons {
            let control = button(&action.label, false);
            let inputs = inputs.clone();
            let command = action.command;
            self.on_click(&control, move |home| {
                home.read_editor(Some(command), inputs.iter().map(|read| read()).collect(), None);
            });
            actions.append(&control);
        }
        browser.add(&actions);
        let mut checks = self.library_checks.borrow_mut();
        checks.clear();
        for item in &page.rows {
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&item.title).as_str())
                .subtitle(glib::markup_escape_text(&item.detail).as_str())
                .build();
            let check = gtk::CheckButton::builder()
                .active(item.selected)
                .valign(gtk::Align::Center)
                .build();
            check.update_property(&[gtk::accessible::Property::Label(&item.title)]);
            row.add_prefix(&check);
            row.set_activatable_widget(Some(&check));
            browser.add(&row);
            checks.push((item.id.clone(), check));
        }
        browser
    }

    fn browser(self: &Rc<Self>, words: &HomeWords, page: &HomeBrowsePage) {
        let search = gtk::SearchEntry::builder()
            .placeholder_text(&words.search_references)
            .build();
        search.set_text(&page.query.text);
        search.update_property(&[gtk::accessible::Property::Label(&words.search_references)]);
        let home = Rc::downgrade(self);
        let year = page.query.year.clone();
        search.connect_activate(move |entry| {
            if let Some(home) = home.upgrade() {
                home.read_overview(Some(HomeSourceQuery {
                    text: entry.text().into(),
                    year: year.clone(),
                    ..Default::default()
                }));
            }
        });
        self.page.append(&search);

        let choices = std::iter::once(words.all_references.as_str())
            .chain(page.years.iter().map(String::as_str))
            .collect::<Vec<_>>();
        let years = gtk::DropDown::from_strings(&choices);
        years.update_property(&[gtk::accessible::Property::Label(&words.year)]);
        years.set_tooltip_text(Some(&words.year));
        if let Some(n) = page
            .years
            .iter()
            .position(|year| Some(year) == page.query.year.as_ref())
        {
            years.set_selected(n as u32 + 1);
        }
        let options = page.years.clone();
        let home = Rc::downgrade(self);
        years.connect_selected_notify(move |choice| {
            if let Some(home) = home.upgrade() {
                let year = choice
                    .selected()
                    .checked_sub(1)
                    .and_then(|n| options.get(n as usize))
                    .cloned();
                home.read_overview(Some(HomeSourceQuery {
                    text: search.text().into(),
                    year,
                    ..Default::default()
                }));
            }
        });
        let line = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .build();
        line.append(&years);
        line.append(&label(&page.matches));
        for (text, offset) in [(&words.previous, page.previous), (&words.next, page.next)] {
            let control = button(text, false);
            if let Some(offset) = offset {
                let query = HomeSourceQuery {
                    offset,
                    selected: None,
                    ..page.query.clone()
                };
                self.on_click(&control, move |home| home.read_overview(Some(query.clone())));
            } else {
                control.set_sensitive(false);
            }
            line.append(&control);
        }
        self.page.append(&line);
        let results = adw::PreferencesGroup::new();
        for entry in &page.rows {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(&entry.title)
                .subtitle(&entry.byline)
                .activatable(true)
                .tooltip_text(&words.peek)
                .build();
            let home = Rc::downgrade(self);
            let item = entry.item.clone();
            row.connect_activated(move |_| {
                if let Some(home) = home.upgrade()
                    && let Some(mut query) = home.library_query()
                {
                    query.selected = Some(item.clone());
                    home.read_overview(Some(query));
                }
            });
            results.add(&row);
            if page.query.selected.as_ref() == Some(&entry.item)
                && let Some(peek) = &page.peek
            {
                row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                let details = adw::ActionRow::builder()
                    .use_markup(false)
                    .title(&words.peek)
                    .subtitle(peek)
                    .subtitle_selectable(true)
                    .build();
                results.add(&details);
                results.add(&self.library_tools(&page.actions));
            }
        }
        self.page.append(&results);
    }

    fn library_tools(self: &Rc<Self>, actions: &[ibis_core::contract::home::HomeAction]) -> adw::WrapBox {
        let tools = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .margin_top(design::GAP_GROUP)
            .build();
        for action in actions {
            tools.append(&self.home_action(action, None));
        }
        tools
    }

    fn document_section(self: &Rc<Self>, model: &HomeModel, actions: &gio::SimpleActionGroup) {
        let words = &model.words;
        if !self.draft.borrow().is_empty() {
            let share = button(&words.current_draft, false);
            share.set_tooltip_text(Some(&words.share_pack));
            share.set_halign(gtk::Align::Start);
            self.on_click(&share, |home| {
                let items = home.draft.borrow().clone();
                home.share_options(HomePackSource::Draft { items }, None);
            });
            self.page.append(&share);
        } else if self.document.borrow().is_none() {
            let choose = button(&words.choose_references, false);
            choose.set_halign(gtk::Align::Start);
            self.on_click(&choose, |home| (home.hooks.open_picker)());
            self.page.append(&choose);
        }
        if let Some(document) = self.document.borrow().as_ref() {
            let group = adw::PreferencesGroup::new();
            let row = adw::ActionRow::builder()
                .title(&document.name)
                .use_markup(false)
                .title_selectable(true)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("x-office-document-symbolic"));
            group.add(&row);
            self.page.append(&group);
            let line = adw::WrapBox::builder()
                .child_spacing(design::GAP_RELATED)
                .line_spacing(design::GAP_RELATED)
                .build();
            for action in &document.actions {
                line.append(&self.home_action(action, None));
            }
            let reports = self.reports.borrow();
            let tools = reports[slot(HomeSection::ThisDocument)]
                .as_ref()
                .and_then(|report| report.tools.as_deref())
                .filter(|tools| tools.path == document.path);
            if let Some(tools) = tools {
                if let Some(source) = tools.pack.clone() {
                    let share = button(&words.share_pack, false);
                    self.on_click(&share, move |home| {
                        home.share_options(source.clone(), Some(HomeSection::ThisDocument))
                    });
                    line.append(&share);
                }
                self.document_tools(model, actions, &line, tools);
            }
            self.page.append(&line);
            if let Some(tools) = tools
                && !tools.summary.is_empty()
            {
                self.page.append(&dim(&tools.summary));
            }
        } else {
            self.document_list(model);
        }
    }

    fn reference_input(self: &Rc<Self>, words: &HomeWords) {
        let line = buttons();
        let start = button(&words.start_references, false);
        self.on_click(&start, |home| home.start_references());
        line.append(&start);
        let paste = gtk::ToggleButton::builder()
            .label(&words.paste_to_add)
            .active(self.paste_open.get())
            .build();
        let home = Rc::downgrade(self);
        paste.connect_toggled(move |paste| {
            if let Some(home) = home.upgrade() {
                home.paste_open.set(paste.is_active());
                home.render();
                if paste.is_active() {
                    home.input.grab_focus();
                }
            }
        });
        line.append(&paste);
        self.page.append(&line);
        if self.paste_open.get() {
            let holder = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(design::GAP_GROUP)
                .build();
            holder.append(&dim(&words.reference_input));
            self.input
                .update_property(&[gtk::accessible::Property::Label(&words.reference_input)]);
            holder.append(&framed(&self.input, 72));
            let lookup = button(&words.add_reference, true);
            lookup.set_sensitive(!self.input_blank.get());
            self.on_click(&lookup, |home| {
                let input = Self::text(&home.input);
                (home.hooks.look_up_reference)(input.trim().to_owned(), home.library_file.borrow().clone());
            });
            let actions = buttons();
            actions.append(&lookup);
            // With no file to add to, offer to start one.
            if self.library_file.borrow().is_none() {
                let start = button(&words.start_references, false);
                self.on_click(&start, |home| home.start_references());
                actions.append(&start);
            }
            holder.append(&actions);
            self.page.append(&holder);
            if self.focus_input.take() {
                self.input.grab_focus();
            }
        }
    }

    fn cited_items(&self) -> Vec<ItemRef> {
        self.scopes
            .borrow()
            .get(self.scope.get())
            .map(|scope| scope.items.clone())
            .unwrap_or_default()
    }

    fn receipt_row(self: &Rc<Self>, words: &ibis_core::contract::home::HomeWords, receipt: &Receipt) -> gtk::Widget {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&format!("{} {}", words.applied, receipt.text)).as_str())
            .css_classes(["ibis-receipt"])
            .build();
        // A done change reads as done: the success colour, as Windows shows a success InfoBar.
        row.add_prefix(
            &gtk::Image::builder()
                .icon_name("object-select-symbolic")
                .css_classes(["success"])
                .build(),
        );
        let undo = gtk::Button::builder()
            .label(&words.undo)
            .valign(gtk::Align::Center)
            .build();
        undo.set_sensitive(!self.busy.get());
        self.on_click(&undo, |home| home.undo_receipt());
        row.add_suffix(&undo);
        let close = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .valign(gtk::Align::Center)
            .tooltip_text(word("picker-native-close-window"))
            .css_classes(["flat"])
            .build();
        close.update_property(&[gtk::accessible::Property::Label(&word("picker-native-close-window"))]);
        self.on_click(&close, |home| {
            home.receipt.take();
            home.render();
        });
        row.add_suffix(&close);
        let group = adw::PreferencesGroup::new();
        group.add(&row);
        group.upcast()
    }

    fn cited_controls(
        self: &Rc<Self>,
        model: &HomeModel,
        actions: &gio::SimpleActionGroup,
        prefix: &str,
        items: Vec<ItemRef>,
    ) -> gtk::Box {
        let words = &model.words;
        let controls = buttons();
        let selected = items.clone();
        let share = button(&words.share_pack, false);
        self.on_click(&share, move |home| {
            home.share_options(
                HomePackSource::Selection {
                    items: selected.clone(),
                },
                Some(HomeSection::Cited),
            )
        });
        controls.append(&share);
        controls.append(
            &self.export_menu(actions, words, prefix, &model.exports, move |home, export| {
                home.export_references(items.clone(), export);
            }),
        );
        controls
    }

    fn cited_section(self: &Rc<Self>, model: &HomeModel, actions: &gio::SimpleActionGroup) {
        let words = &model.words;
        if let Some(overview) = self
            .overview
            .borrow()
            .as_ref()
            .filter(|overview| !overview.actions.is_empty())
        {
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&overview.name).as_str())
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("accessories-dictionary-symbolic"));
            let group = adw::PreferencesGroup::new();
            group.add(&row);
            group.add(&self.library_tools(&overview.actions));
            self.page.append(&group);
        }
        if let Some(review) = self.inline_review(model, None) {
            self.page.append(&review);
        }
        // The history's filter, as on Windows: everything, or what was cited since Ibis opened.
        let filter = adw::ToggleGroup::builder().valign(gtk::Align::Center).build();
        filter.add(adw::Toggle::builder().name("all").label(&words.history_all).build());
        filter.add(
            adw::Toggle::builder()
                .name("since-opening")
                .label(&words.history_since_opening)
                .build(),
        );
        filter.set_active_name(Some(if self.since_opening.get() {
            "since-opening"
        } else {
            "all"
        }));
        filter
            .upcast_ref::<gtk::Widget>()
            .update_property(&[gtk::accessible::Property::Label(&words.history)]);
        filter.set_sensitive(!self.busy.get());
        let home = Rc::downgrade(self);
        filter.connect_active_name_notify(move |filter| {
            let since = filter.active_name().as_deref() == Some("since-opening");
            if let Some(home) = home.upgrade() {
                home.set_since_opening(since);
            }
        });
        let history = adw::ActionRow::builder().title(&words.history).build();
        history.add_suffix(&filter);
        let holder = adw::PreferencesGroup::new();
        holder.add(&history);
        self.page.append(&holder);
        let scopes = self.scopes.borrow();
        if scopes.len() > 1 {
            let titles: Vec<_> = scopes.iter().map(|scope| scope.title.as_str()).collect();
            let selection = adw::ComboRow::builder()
                .title(&words.bibliography)
                .model(&gtk::StringList::new(&titles))
                .selected(self.scope.get() as u32)
                .sensitive(!self.busy.get())
                .build();
            let home = Rc::downgrade(self);
            selection.connect_selected_notify(move |row| {
                if let Some(home) = home.upgrade() {
                    home.scope.set(row.selected() as usize);
                    home.review_bibliography(HomeSection::Cited, home.cited_items());
                }
            });
            holder.add(&selection);
        }
        let items = self.cited_items();
        if !items.is_empty() {
            self.show_style(model, HomeSection::Cited, items.clone());
            self.page.append(&self.cited_controls(model, actions, "cited", items));
        }
        for (group_index, group) in self.groups.borrow().iter().enumerate() {
            let shown = adw::PreferencesGroup::builder().title(&group.title).build();
            let prefix = format!("group{group_index}");
            let items: Vec<_> = group
                .references
                .iter()
                .map(|reference| reference.item.clone())
                .collect();
            shown.set_header_suffix(Some(&self.cited_controls(model, actions, &prefix, items)));
            for (index, reference) in group.references.iter().enumerate() {
                let row = adw::ActionRow::builder().title(&reference.title).title_lines(2).build();
                let copy = gtk::Button::builder()
                    .label(&words.recopy)
                    .valign(gtk::Align::Center)
                    .build();
                let (item, app) = (reference.item.clone(), group.app.clone());
                self.on_click(&copy, move |home| {
                    if !home.busy.get() {
                        home.run(HomeWork::CopyCitation {
                            items: vec![item.clone()],
                            app: app.clone(),
                        });
                    }
                });
                row.add_suffix(&copy);
                let name = format!("ref{group_index}-{index}");
                let menu = gio::Menu::new();
                menu.append(
                    Some(&word("preview-open-window")),
                    Some(&format!("home.{name}-preview")),
                );
                menu.append(Some(&words.open_reference), Some(&format!("home.{name}-open")));
                menu.append(Some(&words.share_pack), Some(&format!("home.{name}-share")));
                let selected = reference.item.clone();
                self.action(actions, &format!("{name}-share"), move |home| {
                    home.share_options(
                        HomePackSource::Selection {
                            items: vec![selected.clone()],
                        },
                        Some(HomeSection::Cited),
                    );
                });
                Self::append_exports(&menu, &model.exports, &name, |action, export| {
                    let (item, export) = (reference.item.clone(), export.clone());
                    self.action(actions, action, move |home| {
                        home.export_references(vec![item.clone()], &export)
                    });
                });
                let more = gtk::MenuButton::builder()
                    .icon_name("view-more-symbolic")
                    .menu_model(&menu)
                    .valign(gtk::Align::Center)
                    .tooltip_text(word("palette-actions-title"))
                    .css_classes(["flat"])
                    .build();
                more.update_property(&[gtk::accessible::Property::Label(&word("palette-actions-title"))]);
                row.add_suffix(&more);
                let item = reference.item.clone();
                self.action(actions, &format!("{name}-open"), move |home| {
                    home.run(HomeWork::OpenReference { item: item.clone() });
                });
                let item = reference.item.clone();
                self.action(actions, &format!("{name}-preview"), move |home| {
                    (home.hooks.preview_reference)(item.clone(), home.library_file.borrow().clone());
                });
                shown.add(&row);
            }
            self.page.append(&shown);
        }
        self.show_bibliography(words, HomeSection::Cited);
    }

    fn addition_button(self: &Rc<Self>, label: &str, decide: impl Fn() -> AiAdditionDecision + 'static) -> gtk::Button {
        let button = button(&word(label), false);
        button.set_valign(gtk::Align::Center);
        self.on_click(&button, move |home| {
            let change = SystemReferenceChange::ReviewAiAddition { decision: decide() };
            home.read_ai_additions(home.ai_offset.get(), Some(change));
        });
        button
    }

    fn additions_section(self: &Rc<Self>) {
        let state = self.ai_additions.borrow();
        let Some(state) = state.as_ref() else { return };
        self.page.append(&label(&state.label));
        if let Some(request) = &state.confirmation {
            self.page.append(&label(&request.title));
            self.page.append(&label(&request.explanation));
            let line = buttons();
            let id = request.id.clone();
            line.append(
                &self.addition_button("ai-add-confirm-yes", move || AiAdditionDecision::Add { id: id.clone() }),
            );
            let id = request.id.clone();
            line.append(
                &self.addition_button("ai-add-confirm-no", move || AiAdditionDecision::DontAdd {
                    id: id.clone(),
                }),
            );
            self.page.append(&line);
        }
        if let Some(batch) = state.keep_all.clone() {
            let keep_all = self.addition_button("ai-add-keep-all", move || batch.clone());
            keep_all.set_halign(gtk::Align::Start);
            self.page.append(&keep_all);
        }
        if !state.unreviewed.is_empty() {
            let group = adw::PreferencesGroup::new();
            for entry in &state.unreviewed {
                let row = adw::ActionRow::builder()
                    .title(&entry.title)
                    .subtitle(&entry.detail)
                    .use_markup(false)
                    .build();
                let id = entry.id.clone();
                row.add_suffix(
                    &self.addition_button("ai-add-keep", move || AiAdditionDecision::Keep { id: id.clone() }),
                );
                let id = entry.id.clone();
                let remove = button(&word("ai-add-remove"), false);
                remove.set_valign(gtk::Align::Center);
                let (title, detail) = (entry.title.clone(), entry.detail.clone());
                self.on_click(&remove, move |home| {
                    let dialog = adw::AlertDialog::new(Some(&title), Some(&detail));
                    dialog.set_heading_use_markup(false);
                    dialog.set_body_use_markup(false);
                    dialog.add_responses(&[("cancel", &word("writing-cancel")), ("remove", &word("ai-add-remove"))]);
                    dialog.set_default_response(Some("cancel"));
                    dialog.set_close_response("cancel");
                    dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
                    let (home, id) = (home.clone(), id.clone());
                    glib::spawn_future_local(async move {
                        if dialog.choose_future(Some(&home.window)).await == "remove" {
                            let decision = AiAdditionDecision::Remove { id };
                            home.read_ai_additions(
                                home.ai_offset.get(),
                                Some(SystemReferenceChange::ReviewAiAddition { decision }),
                            );
                        }
                    });
                });
                remove.add_css_class("destructive-action");
                row.add_suffix(&remove);
                group.add(&row);
            }
            self.page.append(&group);
        }
        let line = buttons();
        for (offset, text) in [
            (state.previous, "ai-add-review-previous"),
            (state.next, "ai-add-review-next"),
        ] {
            if let Some(offset) = offset {
                let page = button(&word(text), false);
                self.on_click(&page, move |home| home.read_ai_additions(offset, None));
                line.append(&page);
            }
        }
        if state.authorize_zotero {
            let authorize = button(&word("ai-add-zotero-authorize"), false);
            self.on_click(&authorize, |home| {
                home.read_ai_additions(
                    home.ai_offset.get(),
                    Some(SystemReferenceChange::AuthorizeZoteroAdds {}),
                );
            });
            line.append(&authorize);
        }
        if line.first_child().is_some() {
            self.page.append(&line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_menu_preserves_the_engine_order_and_save_details() {
        let mut exports = ibis_engine::home::model(ibis_core::contract::home::HomeReadRequest {
            language: ibis_engine::catalogue::language(),
        })
        .exports;
        // Five reference files and three reading lists share the same menu.
        assert_eq!(
            exports
                .iter()
                .map(|item| item.file.extension.as_str())
                .collect::<Vec<_>>(),
            ["bib", "ris", "json", "csv", "cff", "html", "md", "txt"]
        );
        exports.reverse();
        let menu = gio::Menu::new();
        let mut bound = Vec::new();
        Home::append_exports(&menu, &exports, "document", |name, export| {
            bound.push((format!("home.{name}"), serde_json::to_value(export).unwrap()));
        });
        assert_eq!(bound.len(), exports.len());
        assert_eq!(menu.n_items() as usize, bound.len());
        for (i, (action, export)) in bound.iter().enumerate() {
            let attribute = |name| {
                menu.item_attribute_value(i as i32, name, None)
                    .unwrap()
                    .get::<String>()
                    .unwrap()
            };
            assert_eq!(attribute("action"), *action);
            assert_eq!(attribute("label"), exports[i].label);
            assert_eq!(*export, serde_json::to_value(&exports[i]).unwrap());
        }
        assert_eq!(
            bound.iter().map(|(action, _)| action).collect::<HashSet<_>>().len(),
            bound.len()
        );
    }
}

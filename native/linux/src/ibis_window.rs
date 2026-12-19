//! The Ibis window, for jobs that take minutes: This Document, Cited, Added by AI and Share in an
//! AdwNavigationSplitView, as GNOME Settings lays out its pages. The engine owns the sections, their words
//! and every job; this window draws them and runs each job on its own engine connection, as the Mac does.
//! Ctrl+1 to 4 pick a section; dropping a document on the window opens This Document.
//! A single entry is reviewed beside its finding or tool. Review Changes shows a batch for one file.
use crate::engine::{Process, Stream};
use crate::layout_tokens::design;
use crate::word;
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use ibis_core::contract::{Fingerprint, ItemRef};
use ibis_core::contract::change::{ChangePresentation, ChangeSet};
use ibis_core::contract::home::{
    HomeCitedGroup, HomeDocument, HomeExportFormat, HomeFix, HomeJobState, HomeLibraryOverview, HomeModel,
    HomePackSource, HomeReference, HomeReport, HomeResult, HomeSection, HomeWords, HomeWork,
};
use ibis_core::contract::system_actions::{AiAdditionDecision, AiAdditionState, SystemReferenceChange};
use ibis_engine::request::{BibRequest, CitedAs, ItemSelector};
use ibis_engine::write::bibtools::BibResult;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShareSource {
    Draft,
    Document,
    Chosen,
}

const SECTIONS: [HomeSection; 4] =
    [HomeSection::ThisDocument, HomeSection::Cited, HomeSection::AddedByAi, HomeSection::Share];

fn slot(section: HomeSection) -> usize {
    SECTIONS.iter().position(|known| *known == section).unwrap_or(0)
}

fn icon(section: HomeSection) -> &'static str {
    match section {
        HomeSection::ThisDocument => "x-office-document-symbolic",
        HomeSection::Cited => "document-open-recent-symbolic",
        HomeSection::AddedByAi => "applications-science-symbolic",
        HomeSection::Share => "send-to-symbolic",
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
    cited_bibliography: RefCell<Option<String>>,
    cited_refresh_pending: Cell<bool>,
    /// Cited lists only what was cited since Ibis opened, as Cited Since Opening asks.
    since_opening: Cell<bool>,
    /// Add Reference asked for the input's focus; it takes it once the box is on screen.
    focus_input: Cell<bool>,
    ai_additions: RefCell<Option<AiAdditionState>>,
    ai_offset: Cell<usize>,
    reports: RefCell<[Option<HomeReport>; 4]>,
    /// The Library page's account of the library, shown while no document is open.
    overview: RefCell<Option<HomeLibraryOverview>>,
    /// A job changed the library, so the Library page reads it again.
    overview_stale: Cell<bool>,
    messages: RefCell<[Option<String>; 4]>,
    job: RefCell<Option<HomeJobState>>,
    busy: Cell<bool>,
    cancel_requested: Cell<bool>,
    chosen: RefCell<Vec<HomeReference>>,
    share_source: Cell<ShareSource>,
    include_pdfs: Cell<bool>,
    include_reference_files: Cell<bool>,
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

/// The file name without its extension.
fn stem(name: &str) -> &str {
    std::path::Path::new(name).file_stem().and_then(|stem| stem.to_str()).unwrap_or(name)
}

fn extension(format: HomeExportFormat) -> &'static str {
    match format {
        HomeExportFormat::Bibtex => "bib",
        HomeExportFormat::Ris => "ris",
        HomeExportFormat::CslJson => "json",
        HomeExportFormat::Csv => "csv",
        HomeExportFormat::CitationCff => "cff",
        HomeExportFormat::ReadingListHtml => "html",
        HomeExportFormat::ReadingListMarkdown => "md",
        HomeExportFormat::ReadingListText => "txt",
    }
}

fn problem(error: &io::Error) -> String {
    if error.kind() == io::ErrorKind::InvalidInput {
        error.to_string()
    } else {
        word("picker-native-request-failed")
    }
}

impl IbisWindow {
    pub fn new(app: &adw::Application, hooks: Hooks) -> Self {
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(word("picker-native-app"))
            .default_width(900)
            .default_height(600)
            .width_request(720)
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
        let job_status = gtk::Label::builder().xalign(0.0).hexpand(true).css_classes(["dim-label"]).build();
        let cancel = gtk::Button::new();
        let busy_bar = gtk::Box::builder().spacing(design::GAP_GROUP).visible(false).build();
        busy_bar.append(&gtk::Spinner::builder().spinning(true).build());
        busy_bar.append(&job_status);
        busy_bar.append(&cancel);
        let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(design::GAP_SECTION).build();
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
            section: Cell::new(HomeSection::ThisDocument),
            document: RefCell::default(),
            groups: RefCell::default(),
            cited_bibliography: RefCell::default(),
            cited_refresh_pending: Cell::new(false),
            ai_additions: RefCell::default(),
            ai_offset: Cell::new(0),
            reports: RefCell::default(),
            overview: RefCell::default(),
            overview_stale: Cell::new(false),
            messages: RefCell::default(),
            job: RefCell::default(),
            busy: Cell::new(false),
            cancel_requested: Cell::new(false),
            chosen: RefCell::default(),
            share_source: Cell::new(ShareSource::Draft),
            include_pdfs: Cell::new(false),
            include_reference_files: Cell::new(false),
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
        if *home.draft.borrow() != draft {
            home.draft.replace(draft);
            if home.share_source.get() == ShareSource::Draft {
                home.clear_share_report();
            }
        }
        home.window.present();
        if home.model.borrow().is_none() {
            home.load();
        } else if let Some(section) = section.filter(|section| home.section.get() != *section) {
            home.select(section);
        } else if !home.busy.get() {
            home.refresh();
        }
        if let Some(section) = section {
            home.section.set(section);
        }
        if !references.is_empty() {
            home.chosen.replace(references);
            home.share_source.set(ShareSource::Chosen);
            home.clear_share_report();
            home.select(HomeSection::Share);
        }
        home.render();
    }

    /// Cited, filtered to what was cited since Ibis opened, as the picker's Cited Since Opening asks.
    pub fn show_cited_since_opening(&self) {
        self.0.set_since_opening(true);
    }

    /// The Library page with Paste to Add open and its box focused, as Add Reference asks.
    pub fn open_add_reference(&self) {
        let home = &self.0;
        home.paste_open.set(true);
        home.focus_input.set(true);
        home.select(HomeSection::ThisDocument);
        home.render();
    }

    pub fn set_library_file(&self, file: Option<String>) {
        if self.0.library_file.borrow().as_ref() != file.as_ref() {
            self.0.reviewing.take();
            self.0.library_file.replace(file);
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
            .sidebar(&adw::NavigationPage::builder().title(word("picker-native-app")).child(&side).build())
            .content(&adw::NavigationPage::builder().title(word("picker-native-app")).child(&content).build())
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

        let home = Rc::downgrade(self);
        self.sidebar.connect_row_selected(move |_, row| {
            if let (Some(home), Some(row)) = (home.upgrade(), row)
                && let Some(section) = SECTIONS.get(row.index() as usize)
            {
                home.select(*section);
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
                home.cancel_requested.set(true);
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
                home.stream.take();
                if let Some(process) = home.process.take() {
                    process.close();
                }
                home.busy.set(false);
                home.job.replace(None);
                home.pending_document.take();
                home.reviewing.take();
                home.receipt.take();
                home.cited_refresh_pending.set(false);
            }
            glib::Propagation::Proceed
        });

        // Ctrl+1 to 4 pick a section.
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
        // A document dropped anywhere on the window opens This Document.
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let home = Rc::downgrade(self);
        drop.connect_drop(move |_, value, _, _| {
            let file = value
                .get::<gdk::FileList>()
                .ok()
                .and_then(|files| files.files().into_iter().find_map(|file| file.path()));
            match (home.upgrade(), file.and_then(|path| path.into_os_string().into_string().ok())) {
                (Some(home), Some(path)) => {
                    home.open(path);
                    true
                }
                _ => false,
            }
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
                    for row in &model.sections {
                        let line = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
                        line.append(&gtk::Image::from_icon_name(icon(row.section)));
                        line.append(&gtk::Label::builder().label(&row.title).xalign(0.0).build());
                        let item = gtk::ListBoxRow::builder().child(&line).build();
                        item.update_property(&[gtk::accessible::Property::Label(&row.title)]);
                        home.sidebar.append(&item);
                    }
                    home.choose.set_tooltip_text(Some(&model.words.choose_document));
                    home.choose.update_property(&[gtk::accessible::Property::Label(&model.words.choose_document)]);
                    home.refresh.set_tooltip_text(Some(&model.words.refresh));
                    home.refresh.update_property(&[gtk::accessible::Property::Label(&model.words.refresh)]);
                    home.cancel.set_label(&model.words.cancel);
                    home.model.replace(Some(model));
                    home.messages.borrow_mut()[slot(home.section.get())] = None;
                    home.sidebar.select_row(home.sidebar.row_at_index(slot(home.section.get()) as i32).as_ref());
                    if !home.busy.get() {
                        if let Some(path) = home.pending_document.take() {
                            home.open(path);
                        } else {
                            home.refresh();
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                Err(error) => home.messages.borrow_mut()[slot(home.section.get())] = Some(problem(&error)),
            }
            home.render();
        });
    }

    /// Switches Cited's filter. The old list goes at once, so a failed read never leaves
    /// older citations to act on under the new filter.
    fn set_since_opening(self: &Rc<Self>, since: bool) {
        if self.since_opening.replace(since) == since {
            return;
        }
        self.groups.borrow_mut().clear();
        if self.section.get() == HomeSection::Cited && self.model.borrow().is_some() {
            // A read already running is followed by this one.
            if self.busy.get() {
                self.cited_refresh_pending.set(true);
            } else {
                self.refresh();
            }
        }
    }

    fn select(self: &Rc<Self>, section: HomeSection) {
        if self.model.borrow().is_none() {
            return;
        }
        let row = self.sidebar.row_at_index(slot(section) as i32);
        if self.sidebar.selected_row() != row {
            self.sidebar.select_row(row.as_ref());
        }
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
            HomeSection::ThisDocument if self.document.borrow().is_none() => self.read_overview(),
            HomeSection::ThisDocument | HomeSection::Share => {}
        }
    }

    /// The Library page: a quick read, not a window job.
    fn read_overview(self: &Rc<Self>) {
        if self.busy.replace(true) {
            return;
        }
        let destination = HomeSection::ThisDocument;
        self.render();
        let home = self.clone();
        let library = self.library_file.borrow().clone();
        glib::spawn_future_local(async move {
            match home.call(move |stream| stream.home_overview(library)).await {
                Ok(overview) => {
                    home.overview.replace(Some(overview));
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                Err(error) => home.messages.borrow_mut()[slot(destination)] = Some(problem(&error)),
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
            self.sidebar.select_row(self.sidebar.row_at_index(0).as_ref());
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
        let Some(model) = self.model.borrow().as_ref().map(|model| {
            (model.words.choose_document.clone(), model.document_extensions.clone())
        }) else {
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
        let sharing = self.section.get() == HomeSection::Share && self.share_source.get() == ShareSource::Document;
        let home = self.clone();
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            let Some(path) = chosen.ok().and_then(|file| file.path()).and_then(|path| path.into_os_string().into_string().ok())
            else {
                return;
            };
            if sharing {
                home.run(HomeWork::ChooseDocument { path });
            } else {
                home.open(path);
            }
        });
    }

    fn save(self: &Rc<Self>, name: String, work: impl FnOnce(String) -> HomeWork + 'static) {
        if self.busy.get() {
            return;
        }
        let dialog = gtk::FileDialog::builder().initial_name(name).build();
        let home = self.clone();
        dialog.save(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            if let Some(path) =
                chosen.ok().and_then(|file| file.path()).and_then(|path| path.into_os_string().into_string().ok())
            {
                home.run(work(path));
            }
        });
    }

    fn words<T>(&self, read: impl FnOnce(&ibis_core::contract::home::HomeWords) -> T) -> Option<T> {
        self.model.borrow().as_ref().map(|model| read(&model.words))
    }

    fn finish_document(self: &Rc<Self>) {
        let Some(document) = self.document.borrow().clone() else {
            return;
        };
        let (Some(extension), Some(suffix)) =
            (document.finish_extension.clone(), self.words(|words| words.finished_suffix.clone()))
        else {
            return;
        };
        let path = document.path.clone();
        self.save(format!("{}-{suffix}.{extension}", stem(&document.name)), move |destination| {
            HomeWork::FinishDocument { path, destination, style: None }
        });
    }

    fn export_document(self: &Rc<Self>, format: HomeExportFormat) {
        let Some(document) = self.document.borrow().clone() else {
            return;
        };
        let path = document.path.clone();
        self.save(format!("{}.{}", stem(&document.name), extension(format)), move |destination| {
            HomeWork::ExportDocument { path, format, destination }
        });
    }

    fn export_references(self: &Rc<Self>, items: Vec<ItemRef>, format: HomeExportFormat) {
        if let Some(name) = self.words(|words| words.references_filename.clone()) {
            self.save(format!("{name}.{}", extension(format)), move |destination| {
                HomeWork::ExportReferences { items, format, destination }
            });
        }
    }

    fn start_references(self: &Rc<Self>) {
        if let Some(name) = self.words(|words| words.references_filename.clone()) {
            self.save(format!("{name}.bib"), |destination| HomeWork::StartReferences { destination });
        }
    }

    fn pack_source(&self) -> Option<HomePackSource> {
        match self.share_source.get() {
            ShareSource::Draft => Some(match self.draft.borrow().as_slice() {
                [] => HomePackSource::Draft {},
                items => HomePackSource::Selection { items: items.to_vec() },
            }),
            ShareSource::Document => {
                self.document.borrow().as_ref().map(|document| HomePackSource::Document { path: document.path.clone() })
            }
            ShareSource::Chosen => {
                let chosen = self.chosen.borrow();
                (!chosen.is_empty()).then(|| HomePackSource::Selection {
                    items: chosen.iter().map(|reference| reference.item.clone()).collect(),
                })
            }
        }
    }

    fn pack(self: &Rc<Self>) {
        let Some(source) = self.pack_source() else {
            return;
        };
        let pdfs = self.include_pdfs.get();
        let reference_files = self.include_reference_files.get();
        if let Some(name) = self.words(|words| words.references_filename.clone()) {
            self.save(format!("{name}.zip"), move |destination| HomeWork::Share {
                source,
                pdfs,
                reference_files,
                destination: Some(destination),
                style: None,
                folder: false,
                numbered: false,
            });
        }
    }

    fn reveal(&self, path: &str) {
        gtk::FileLauncher::new(Some(&gio::File::for_path(path))).open_containing_folder(
            Some(&self.window),
            gio::Cancellable::NONE,
            |_| {},
        );
    }

    fn launch_document(self: &Rc<Self>, path: &str) {
        let home = self.clone();
        gtk::FileLauncher::new(Some(&gio::File::for_path(path))).launch(
            Some(&self.window),
            gio::Cancellable::NONE,
            move |opened| {
                if opened.is_err() {
                    home.messages.borrow_mut()[slot(HomeSection::ThisDocument)] = Some(word("picker-native-request-failed"));
                    home.render();
                }
            },
        );
    }

    fn clear_share_report(&self) {
        self.reports.borrow_mut()[slot(HomeSection::Share)] = None;
        self.messages.borrow_mut()[slot(HomeSection::Share)] = None;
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
        self.document.replace(Some(document));
        self.reports.borrow_mut()[slot(HomeSection::ThisDocument)] = None;
        self.messages.borrow_mut()[slot(HomeSection::ThisDocument)] = None;
        self.clear_share_report();
    }

    fn run(self: &Rc<Self>, work: HomeWork) {
        self.run_in(work, self.section.get());
    }

    fn run_in(self: &Rc<Self>, work: HomeWork, destination: HomeSection) {
        if self.busy.get() || self.model.borrow().is_none() {
            return;
        }
        self.reviewing.take();
        // A check or a new library changes what the Library page says.
        if self.document.borrow().is_none() {
            self.overview_stale.set(true);
        }
        self.busy.set(true);
        self.cancel_requested.set(false);
        self.job.replace(None);
        self.messages.borrow_mut()[slot(destination)] = None;
        if matches!(work, HomeWork::Cited {} | HomeWork::CitedSinceOpening {}) {
            self.cited_bibliography.take();
            self.cited_refresh_pending.set(false);
        }
        self.render();
        let home = self.clone();
        let generation = self.generation.get();
        glib::spawn_future_local(async move {
            if generation != home.generation.get() {
                return;
            }
            let library = home.library_file.borrow().clone();
            let start = work.clone();
            let mut answer = home.call(move |stream| stream.home_start(library, start)).await;
            let mut selected = false;
            while let Ok(state) = &answer {
                let opened = state.opened_document.as_ref().filter(|_| !selected);
                if let Some(document) = opened {
                    home.set_document(document.clone());
                    selected = true;
                }
                if !state.running {
                    break;
                }
                home.job.replace(Some(state.clone()));
                if opened.is_some() {
                    home.render();
                } else {
                    home.show_busy();
                }
                glib::timeout_future(Duration::from_millis(220)).await;
                // The window may have closed while the poll was waiting.
                if generation != home.generation.get() {
                    return;
                }
                let (id, cancel) = (state.id, home.cancel_requested.get() && state.cancellable);
                answer = home.call(move |stream| stream.home_job(id, cancel)).await;
            }
            match answer {
                Ok(state) => home.complete(state, work, destination),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => {
                    home.messages.borrow_mut()[slot(destination)] = Some(problem(&error));
                    home.end(destination);
                }
            }
        });
    }

    fn complete(self: &Rc<Self>, answer: HomeJobState, work: HomeWork, destination: HomeSection) {
        let Some(result) = answer.result else {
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
        match result {
            HomeResult::Document { document } => self.set_document(document),
            HomeResult::Report { report } => {
                if let Some(append) = report.project_append.as_deref() {
                    crate::tray::set_append(append.clone());
                }
                let stale = match &work {
                    HomeWork::Share { destination: None, pdfs, source, .. } => {
                        *pdfs != self.include_pdfs.get()
                            || serde_json::to_value(source).ok()
                                != self.pack_source().and_then(|now| serde_json::to_value(now).ok())
                    }
                    _ => false,
                };
                if !stale {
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
            }
            HomeResult::Cited { groups, message } => {
                if groups.is_empty() {
                    say(message);
                }
                self.groups.replace(groups);
                let items = self.cited_items();
                if !items.is_empty()
                    && self.section.get() == destination
                    && self.pending_document.borrow().is_none()
                    && !self.cited_refresh_pending.get()
                    && !self.cancel_requested.get()
                {
                    self.busy.set(false);
                    self.run(HomeWork::ReviewBibliography { items, style: None });
                    return;
                }
            }
            HomeResult::Copied { text, html, rtf, message } => {
                // GNOME lets only the focused app set the clipboard; this window is in front.
                self.window
                    .clipboard()
                    .set_content(Some(&crate::citation_content(&text, html.as_deref(), rtf.as_deref())))
                    .map_or_else(|_| say(word("picker-native-request-failed")), |()| say(message));
            }
            HomeResult::Bibliography { text, .. } => {
                if destination == HomeSection::Cited
                    && self.section.get() == destination
                    && !self.cited_refresh_pending.get()
                    && !text.trim().is_empty()
                {
                    self.cited_bibliography.replace(Some(text));
                }
            }
            HomeResult::Open { uri } => {
                let home = self.clone();
                gtk::UriLauncher::new(&uri).launch(Some(&self.window), gio::Cancellable::NONE, move |opened| {
                    if opened.is_err() {
                        home.messages.borrow_mut()[slot(destination)] = Some(word("picker-native-request-failed"));
                        home.render();
                    }
                });
            }
            HomeResult::Library { path, message } => {
                self.library_file.replace(Some(path.clone()));
                (self.hooks.use_library)(path);
                say(message);
                self.overview_stale.set(true);
            }
        }
        if let Some((path, set)) = fixes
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

    /// The library, when it is a `.bib` file Ibis may tidy.
    fn bib_file(&self) -> Option<PathBuf> {
        let file = self.library_file.borrow().clone().or_else(|| {
            let overview = self.overview.borrow();
            overview.as_ref().filter(|overview| overview.bib).and_then(|overview| overview.path.clone())
        });
        let path = PathBuf::from(file.as_deref()?);
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("bib"))
            .then_some(path)
    }

    /// Tidy the `.bib`: journal names and protected capitals, shown first.
    fn tidy_library(self: &Rc<Self>) {
        let Some(path) = self.bib_file() else { return };
        self.preview(None, None, move |apply| BibRequest::Fix {
            path: path.clone(),
            keys: None,
            documents: Vec::new(),
            journals: true,
            capitals: true,
            sort: false,
            files: false,
            pdfs: false,
            set: Vec::new(),
            apply,
        });
    }

    /// Rename the `.bib`'s attached files after their references, shown first.
    fn rename_files(self: &Rc<Self>) {
        let Some(path) = self.bib_file() else { return };
        self.preview(None, None, move |apply| BibRequest::Fix {
            path: path.clone(),
            keys: None,
            documents: Vec::new(),
            journals: false,
            capitals: false,
            sort: false,
            files: true,
            pdfs: false,
            set: Vec::new(),
            apply,
        });
    }

    /// Save free PDFs beside the `.bib` and attach them, shown first.
    fn free_pdfs(self: &Rc<Self>) {
        let Some(path) = self.bib_file() else { return };
        self.preview(None, None, move |apply| BibRequest::Fix {
            path: path.clone(),
            keys: None,
            documents: Vec::new(),
            journals: false,
            capitals: false,
            sort: false,
            files: false,
            pdfs: true,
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
        if let Some(path) = self.pending_document.take() {
            self.open(path);
        } else if self.section.get() != destination
            || (destination == HomeSection::Cited && self.cited_refresh_pending.get())
            || (self.overview_stale.take() && self.section.get() == HomeSection::ThisDocument)
        {
            self.refresh();
        }
        self.render();
    }

    fn show_busy(&self) {
        self.busy_bar.set_visible(self.busy.get());
        let job = self.job.borrow();
        self.cancel.set_visible(job.is_some());
        self.job_status.set_label(job.as_ref().map_or("", |job| job.status.as_str()));
        self.cancel
            .set_sensitive(!self.cancel_requested.get() && job.as_ref().is_none_or(|job| job.cancellable));
        self.page.set_sensitive(!self.busy.get());
    }

    /// Draw the section from the window's state.
    fn render(self: &Rc<Self>) {
        let had_focus = GtkWindowExt::focus(&self.window).is_some_and(|focus| focus.is_ancestor(&self.page));
        // The box gets a new frame on every draw, so the old one lets it go first.
        if let Some(frame) = self.input.parent().and_downcast::<gtk::ScrolledWindow>() {
            frame.set_child(gtk::Widget::NONE);
        }
        while let Some(child) = self.page.first_child() {
            self.page.remove(&child);
        }
        self.show_busy();
        let section = self.section.get();
        self.refresh.set_visible(matches!(section, HomeSection::Cited | HomeSection::AddedByAi));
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
                self.page.append(&gtk::Spinner::builder().spinning(true).halign(gtk::Align::Center).build());
            }
            return;
        };
        if section == HomeSection::ThisDocument && self.document.borrow().is_none() {
            // With no document, the window starts on its Library page.
            self.title.set_title(&model.words.library);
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
        match section {
            HomeSection::ThisDocument => self.document_section(model, &actions),
            HomeSection::Cited => self.cited_section(model, &actions),
            HomeSection::AddedByAi => self.additions_section(),
            HomeSection::Share => self.share_section(model),
        }
        if let Some(report) = &self.reports.borrow()[slot(section)] {
            self.report(model, report);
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

    fn append_exports(
        menu: &gio::Menu,
        words: &HomeWords,
        prefix: &str,
        mut bind: impl FnMut(&str, HomeExportFormat),
    ) {
        use HomeExportFormat::*;
        let reading = gio::Menu::new();
        for (target, label, format) in [
            (menu, &words.export_bibtex, Bibtex),
            (menu, &words.export_ris, Ris),
            (menu, &words.export_csl_json, CslJson),
            (menu, &words.export_csv, Csv),
            (menu, &words.export_cff, CitationCff),
            (&reading, &words.export_html, ReadingListHtml),
            (&reading, &words.export_markdown, ReadingListMarkdown),
            (&reading, &words.export_text, ReadingListText),
        ] {
            let name = format!("{prefix}-{}", extension(format));
            target.append(Some(label), Some(&format!("home.{name}")));
            bind(&name, format);
        }
        menu.append_submenu(Some(&words.reading_list), &reading);
    }

    fn export_menu(
        self: &Rc<Self>,
        actions: &gio::SimpleActionGroup,
        words: &HomeWords,
        prefix: &str,
        export: impl Fn(&Rc<Self>, HomeExportFormat) + Clone + 'static,
    ) -> gtk::MenuButton {
        let menu = gio::Menu::new();
        Self::append_exports(&menu, words, prefix, |name, format| {
            let export = export.clone();
            self.action(actions, name, move |home| export(home, format));
        });
        gtk::MenuButton::builder()
            .label(&words.export_references)
            .menu_model(&menu)
            .valign(gtk::Align::Center)
            .build()
    }

    /// The page the window starts on with no document: the library and what can be done
    /// to it, then the documents opened before, as GNOME's own apps start on their recents.
    fn library_page(self: &Rc<Self>, model: &HomeModel) {
        let words = &model.words;
        let library = adw::PreferencesGroup::builder().title(&words.library).build();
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
                row.add_suffix(&gtk::Label::builder().label(references).css_classes(["dim-label"]).build());
            }
            library.add(&row);
            if let Some(problem) = &overview.problem {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(problem).as_str())
                    .build();
                row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
                library.add(&row);
            } else {
                // Check Library reports what to fix; Tidy File shows its changes first.
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&overview.checked).as_str())
                    .build();
                if overview.bib {
                    let tidy = gtk::Button::builder().label(&words.tidy_file).valign(gtk::Align::Center).build();
                    self.on_click(&tidy, |home| home.tidy_library());
                    row.add_suffix(&tidy);
                }
                let check = gtk::Button::builder().label(&words.check_library).valign(gtk::Align::Center).build();
                self.on_click(&check, |home| home.run(HomeWork::CheckLibrary {}));
                row.add_suffix(&check);
                library.add(&row);
            }
        } else {
            library.add(&adw::ActionRow::builder().child(&gtk::Spinner::builder().spinning(true).build()).build());
        }
        self.page.append(&library);
        if let Some(review) = self.inline_review(model, None) {
            self.page.append(&review);
        }

        let documents = adw::PreferencesGroup::builder()
            .title(&words.documents)
            .description(&words.drop_document)
            .build();
        let readable = &model.document_extensions;
        let recent = gtk::RecentManager::default()
            .items()
            .into_iter()
            .filter_map(|item| gio::File::for_uri(&item.uri()).path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|ext| readable.iter().any(|known| ext.eq_ignore_ascii_case(known.as_str())))
                    && path.exists()
            })
            .take(8);
        for path in recent {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&name).as_str())
                .subtitle(glib::markup_escape_text(&path.parent().map(|dir| dir.to_string_lossy().into_owned()).unwrap_or_default()).as_str())
                .subtitle_lines(1)
                .activatable(true)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("x-office-document-symbolic"));
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            let home = Rc::downgrade(self);
            let path = path.to_string_lossy().into_owned();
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

    fn document_section(self: &Rc<Self>, model: &HomeModel, actions: &gio::SimpleActionGroup) {
        let words = &model.words;
        if let Some(document) = self.document.borrow().as_ref() {
            let group = adw::PreferencesGroup::new();
            let row = adw::ActionRow::builder().title(&document.name).use_markup(false).title_selectable(true).build();
            row.add_prefix(&gtk::Image::from_icon_name("x-office-document-symbolic"));
            let open = button(&words.open_document, false);
            open.set_valign(gtk::Align::Center);
            let path = document.path.clone();
            self.on_click(&open, move |home| home.launch_document(&path));
            row.add_suffix(&open);
            group.add(&row);
            self.page.append(&group);
            let line = buttons();
            let check = button(&words.check_document, true);
            self.on_click(&check, |home| {
                if let Some(path) = home.document.borrow().as_ref().map(|document| document.path.clone()) {
                    home.run(HomeWork::CheckDocument { path });
                }
            });
            line.append(&check);
            line.append(&self.export_menu(actions, words, "document", Self::export_document));
            if document.finish_extension.is_some() {
                let finish = button(&words.finish_document, false);
                self.on_click(&finish, |home| home.finish_document());
                line.append(&finish);
            }
            self.page.append(&line);
        } else {
            self.library_page(model);
        }
        let line = buttons();
        let start = button(&words.start_references, false);
        self.on_click(&start, |home| home.start_references());
        line.append(&start);
        let paste = gtk::ToggleButton::builder().label(&words.paste_to_add).active(self.paste_open.get()).build();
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
            let holder = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(design::GAP_GROUP).build();
            holder.append(&dim(&words.reference_input));
            self.input.update_property(&[gtk::accessible::Property::Label(&words.reference_input)]);
            holder.append(&framed(&self.input, 72));
            let lookup = button(&words.add_reference, true);
            lookup.set_halign(gtk::Align::Start);
            lookup.set_sensitive(!self.input_blank.get());
            self.on_click(&lookup, |home| {
                let input = Self::text(&home.input);
                (home.hooks.look_up_reference)(input.trim().to_owned(), home.library_file.borrow().clone());
            });
            holder.append(&lookup);
            self.page.append(&holder);
            if self.focus_input.take() {
                self.input.grab_focus();
            }
        }
    }

    fn cited_items(&self) -> Vec<ItemRef> {
        let groups = self.groups.borrow();
        let mut seen = HashSet::new();
        groups
            .iter()
            .flat_map(|group| &group.references)
            .map(|reference| &reference.item)
            .filter(|&item| seen.insert(item))
            .cloned()
            .collect()
    }

    fn receipt_row(self: &Rc<Self>, words: &ibis_core::contract::home::HomeWords, receipt: &Receipt) -> gtk::Widget {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&format!("{} {}", words.applied, receipt.text)).as_str())
            .css_classes(["ibis-receipt"])
            .build();
        // A done change reads as done: the success colour, as Windows shows a success InfoBar.
        row.add_prefix(&gtk::Image::builder().icon_name("object-select-symbolic").css_classes(["success"]).build());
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

    fn cited_section(self: &Rc<Self>, model: &HomeModel, actions: &gio::SimpleActionGroup) {
        let words = &model.words;
        if let Some(file) = self.bib_file() {
            let name = file
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&name).as_str())
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("accessories-dictionary-symbolic"));
            // Four buttons beside the name crushed it on a narrow window, so they wrap below it.
            let tools = adw::WrapBox::builder()
                .child_spacing(6)
                .line_spacing(6)
                .margin_top(design::GAP_GROUP)
                .build();
            let tidy = gtk::Button::builder()
                .label(&words.tidy_file)
                .valign(gtk::Align::Center)
                .build();
            self.on_click(&tidy, |home| home.tidy_library());
            tools.append(&tidy);
            let rename = gtk::Button::builder()
                .label(&words.rename_files)
                .valign(gtk::Align::Center)
                .build();
            self.on_click(&rename, |home| home.rename_files());
            tools.append(&rename);
            let free = gtk::Button::builder()
                .label(&words.free_pdfs)
                .valign(gtk::Align::Center)
                .build();
            self.on_click(&free, |home| home.free_pdfs());
            tools.append(&free);
            let check = gtk::Button::builder()
                .label(&words.check_library)
                .valign(gtk::Align::Center)
                .build();
            self.on_click(&check, |home| home.run(HomeWork::CheckLibrary {}));
            tools.append(&check);
            let group = adw::PreferencesGroup::new();
            group.add(&row);
            group.add(&tools);
            self.page.append(&group);
        }
        if let Some(review) = self.inline_review(model, None) {
            self.page.append(&review);
        }
        // The history's filter, as on Windows: everything, or what was cited since Ibis opened.
        let filter = adw::ToggleGroup::builder().valign(gtk::Align::Center).build();
        filter.add(adw::Toggle::builder().name("all").label(&words.history_all).build());
        filter.add(adw::Toggle::builder().name("since-opening").label(&words.history_since_opening).build());
        filter.set_active_name(Some(if self.since_opening.get() { "since-opening" } else { "all" }));
        filter.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(&words.history)]);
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
        for (group_index, group) in self.groups.borrow().iter().enumerate() {
            let shown = adw::PreferencesGroup::builder().title(&group.title).build();
            let prefix = format!("group{group_index}");
            let items: Vec<_> = group.references.iter().map(|reference| reference.item.clone()).collect();
            let menu = self.export_menu(actions, words, &prefix, move |home, format| {
                home.export_references(items.clone(), format);
            });
            menu.add_css_class("flat");
            shown.set_header_suffix(Some(&menu));
            for (index, reference) in group.references.iter().enumerate() {
                let row = adw::ActionRow::builder().title(&reference.title).title_lines(2).build();
                let copy = gtk::Button::builder().label(&words.recopy).valign(gtk::Align::Center).build();
                let (item, app) = (reference.item.clone(), group.app.clone());
                self.on_click(&copy, move |home| {
                    if !home.busy.get() {
                        home.run(HomeWork::CopyCitation { items: vec![item.clone()], app: app.clone() });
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
                Self::append_exports(&menu, words, &name, |action, format| {
                    let item = reference.item.clone();
                    self.action(actions, action, move |home| home.export_references(vec![item.clone()], format));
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
        if let Some(text) = self.cited_bibliography.borrow().as_deref() {
            let shown = adw::PreferencesGroup::builder().title(&words.bibliography).build();
            let row = adw::ActionRow::builder().title(text).title_selectable(true).use_markup(false).build();
            shown.add(&row);
            self.page.append(&shown);
        }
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
            line.append(&self.addition_button("ai-add-confirm-yes", move || AiAdditionDecision::Add { id: id.clone() }));
            let id = request.id.clone();
            line.append(&self.addition_button("ai-add-confirm-no", move || AiAdditionDecision::DontAdd { id: id.clone() }));
            self.page.append(&line);
        }
        if !state.unreviewed.is_empty() {
            let keep_all = self.addition_button("ai-add-keep-all", || AiAdditionDecision::KeepAll {});
            keep_all.set_halign(gtk::Align::Start);
            self.page.append(&keep_all);
            let group = adw::PreferencesGroup::new();
            for entry in &state.unreviewed {
                let row = adw::ActionRow::builder()
                    .title(&entry.title)
                    .subtitle(format!("{} · {}", entry.app, entry.library))
                    .use_markup(false)
                    .build();
                let id = entry.id.clone();
                row.add_suffix(&self.addition_button("ai-add-keep", move || AiAdditionDecision::Keep { id: id.clone() }));
                let id = entry.id.clone();
                let remove = self.addition_button("ai-add-remove", move || AiAdditionDecision::Remove { id: id.clone() });
                remove.add_css_class("destructive-action");
                row.add_suffix(&remove);
                group.add(&row);
            }
            self.page.append(&group);
        }
        let line = buttons();
        for (offset, text) in [(state.previous, "ai-add-review-previous"), (state.next, "ai-add-review-next")] {
            if let Some(offset) = offset {
                let page = button(&word(text), false);
                self.on_click(&page, move |home| home.read_ai_additions(offset, None));
                line.append(&page);
            }
        }
        if state.authorize_zotero {
            let authorize = button(&word("ai-add-zotero-authorize"), false);
            self.on_click(&authorize, |home| {
                home.read_ai_additions(home.ai_offset.get(), Some(SystemReferenceChange::AuthorizeZoteroAdds {}));
            });
            line.append(&authorize);
        }
        if line.first_child().is_some() {
            self.page.append(&line);
        }
    }

    fn share_section(self: &Rc<Self>, model: &HomeModel) {
        let words = &model.words;
        let source = self.share_source.get();
        let switcher = gtk::Box::builder().css_classes(["linked"]).halign(gtk::Align::Start).build();
        switcher.update_property(&[gtk::accessible::Property::Label(&words.chosen_references)]);
        let document = self.document.borrow().as_ref().map(|document| document.name.clone());
        let mut first: Option<gtk::ToggleButton> = None;
        for (choice, text) in [
            (ShareSource::Draft, words.current_draft.clone()),
            (ShareSource::Document, document.unwrap_or_else(|| words.choose_document.clone())),
            (ShareSource::Chosen, words.chosen_references.clone()),
        ] {
            let toggle = gtk::ToggleButton::builder().label(text).active(source == choice).build();
            if let Some(first) = &first {
                toggle.set_group(Some(first));
            } else {
                first = Some(toggle.clone());
            }
            let home = Rc::downgrade(self);
            toggle.connect_toggled(move |toggle| {
                if let Some(home) = home.upgrade()
                    && toggle.is_active()
                    && home.share_source.get() != choice
                {
                    home.share_source.set(choice);
                    home.clear_share_report();
                    // Redraw once this click has finished with its button.
                    glib::idle_add_local_once(move || home.render());
                }
            });
            switcher.append(&toggle);
        }
        self.page.append(&switcher);
        match source {
            ShareSource::Chosen => {
                let chosen = self.chosen.borrow();
                if !chosen.is_empty() {
                    let group = adw::PreferencesGroup::new();
                    for reference in chosen.iter() {
                        group.add(&adw::ActionRow::builder().title(&reference.title).title_lines(2).build());
                    }
                    self.page.append(&group);
                }
                let choose = button(&words.choose_references, false);
                choose.set_halign(gtk::Align::Start);
                self.on_click(&choose, |home| (home.hooks.open_picker)());
                self.page.append(&choose);
            }
            ShareSource::Document if self.document.borrow().is_none() => {
                let choose = button(&words.choose_document, false);
                choose.set_halign(gtk::Align::Start);
                self.on_click(&choose, |home| home.choose_document());
                self.page.append(&choose);
            }
            _ => {}
        }
        let options = adw::PreferencesGroup::new();
        let pdfs = adw::SwitchRow::builder().title(&words.include_pdfs).active(self.include_pdfs.get()).build();
        let home = Rc::downgrade(self);
        pdfs.connect_active_notify(move |pdfs| {
            if let Some(home) = home.upgrade()
                && home.include_pdfs.get() != pdfs.is_active()
            {
                home.include_pdfs.set(pdfs.is_active());
                home.clear_share_report();
                glib::idle_add_local_once(move || home.render());
            }
        });
        options.add(&pdfs);
        let files = adw::SwitchRow::builder()
            .title(&words.include_reference_files)
            .active(self.include_reference_files.get())
            .build();
        let home = Rc::downgrade(self);
        files.connect_active_notify(move |files| {
            if let Some(home) = home.upgrade()
                && home.include_reference_files.get() != files.is_active()
            {
                home.include_reference_files.set(files.is_active());
                home.clear_share_report();
                glib::idle_add_local_once(move || home.render());
            }
        });
        options.add(&files);
        self.page.append(&options);
        let line = buttons();
        line.set_sensitive(self.pack_source().is_some());
        let save = button(&words.save_pack, true);
        self.on_click(&save, |home| home.pack());
        line.append(&save);
        self.page.append(&line);
    }

    fn report(self: &Rc<Self>, model: &HomeModel, report: &HomeReport) {
        let words = &model.words;
        self.page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let line = buttons();
        let message = label(&report.message);
        message.set_hexpand(true);
        line.append(&message);
        if let Some(path) = report.saved.clone() {
            let reveal = button(&words.reveal_file, false);
            reveal.set_valign(gtk::Align::Center);
            self.on_click(&reveal, move |home| home.reveal(&path));
            line.append(&reveal);
        }
        self.page.append(&line);
        if let Some(note) = &report.note {
            self.page.append(&label(note));
        }
        if let Some(additions) = report.additions.as_deref().filter(|offered| offered.batch)
            && let Some(document) = self.document.borrow().as_ref()
        {
            let path = document.path.clone();
            let file = PathBuf::from(&additions.file);
            let entries: Vec<_> = additions
                .entries
                .iter()
                .map(|entry| CitedAs {
                    key: entry.key.clone(),
                    item: ItemSelector::Id(entry.item.clone()),
                })
                .collect();
            let keys = entries
                .iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&file.file_name().unwrap_or_default().to_string_lossy()).as_str())
                .subtitle(glib::markup_escape_text(&keys).as_str())
                .build();
            let batch = button(&words.review_changes, false);
            batch.set_valign(gtk::Align::Center);
            self.on_click(&batch, move |home| {
                let (file, entries) = (file.clone(), entries.clone());
                home.preview(None, Some(path.clone()), move |apply| BibRequest::Add {
                    path: file.clone(),
                    entries: entries.clone(),
                    apply,
                });
            });
            row.add_suffix(&batch);
            let group = adw::PreferencesGroup::new();
            group.add(&row);
            self.page.append(&group);
            if let Some(review) = self.inline_review(model, None) {
                self.page.append(&review);
            }
        }
        if !report.findings.is_empty() {
            let group = adw::PreferencesGroup::new();
            for (index, finding) in report.findings.iter().enumerate() {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&finding.text).as_str())
                    .title_selectable(true)
                    .build();
                if let Some(location) = &finding.location {
                    row.set_subtitle(&glib::markup_escape_text(location));
                }
                // A library check's finding may name a page, such as a free copy, and no document.
                if let Some(link) = finding.link.clone() {
                    let open = gtk::Button::builder()
                        .icon_name("adw-external-link-symbolic")
                        .valign(gtk::Align::Center)
                        .tooltip_text(&link)
                        .css_classes(["flat"])
                        .build();
                    open.update_property(&[gtk::accessible::Property::Label(&finding.text)]);
                    self.on_click(&open, move |home| {
                        gtk::UriLauncher::new(&link).launch(Some(&home.window), gio::Cancellable::NONE, |_| {});
                    });
                    row.add_suffix(&open);
                }
                if let Some(review) = self.inline_review(model, Some(index)) {
                    group.add(&row);
                    review.set_margin_top(design::GAP_RELATED);
                    review.set_margin_bottom(design::GAP_RELATED);
                    review.set_margin_start(design::GAP_GROUP);
                    review.set_margin_end(design::GAP_GROUP);
                    group.add(&adw::PreferencesRow::builder().child(&review).build());
                    continue;
                }
                if let Some(HomeFix::Add { label, file, key, item }) = finding.fix.clone() {
                    let fix = gtk::Button::builder().label(&label).valign(gtk::Align::Center).build();
                    let document = finding.document.clone();
                    self.on_click(&fix, move |home| {
                        let (file, key, item) = (file.clone(), key.clone(), item.clone());
                        home.preview(Some(index), Some(document.clone()), move |apply| BibRequest::Add {
                            path: PathBuf::from(&file),
                            entries: vec![CitedAs {
                                key: key.clone(),
                                item: ItemSelector::Id(item.clone()),
                            }],
                            apply,
                        });
                    });
                    row.add_suffix(&fix);
                } else if let Some(HomeFix::Rename {
                    label,
                    line,
                    from,
                    to,
                    before,
                    after,
                }) = finding.fix.clone()
                {
                    // The one change, before and after, as a two-line diff under the finding.
                    let place = finding.location.clone().map(|location| location + "\n").unwrap_or_default();
                    row.set_subtitle(&glib::markup_escape_text(&format!("{place}− {before}\n+ {after}")));
                    let fix = gtk::Button::builder().label(&label).valign(gtk::Align::Center).build();
                    let path = finding.document.clone();
                    self.on_click(&fix, move |home| {
                        home.run(HomeWork::RenameKey {
                            path: path.clone(),
                            line,
                            from: from.clone(),
                            to: to.clone(),
                        });
                    });
                    row.add_suffix(&fix);
                } else if !finding.document.is_empty() {
                    let open = gtk::Button::builder()
                        .label(&words.open_document)
                        .valign(gtk::Align::Center)
                        .build();
                    let document = finding.document.clone();
                    self.on_click(&open, move |home| home.launch_document(&document));
                    row.add_suffix(&open);
                }
                group.add(&row);
            }
            self.page.append(&group);
        }
        for file in &report.files {
            self.page.append(&label(file));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_menu_wires_reference_files_and_reading_lists() {
        let model = ibis_engine::home::model(ibis_core::contract::home::HomeReadRequest {
            language: ibis_engine::catalogue::language(),
        });
        let menu = gio::Menu::new();
        let mut bound = Vec::new();
        Home::append_exports(&menu, &model.words, "document", |name, _| bound.push(format!("home.{name}")));
        let actions = |menu: &gio::MenuModel| {
            (0..menu.n_items())
                .filter_map(|i| menu.item_attribute_value(i, "action", None)?.get::<String>())
                .collect::<Vec<_>>()
        };
        let files = actions(menu.upcast_ref());
        assert_eq!(files.len(), 5);
        let reading = menu.item_link(menu.n_items() - 1, "submenu").unwrap();
        let lists = actions(&reading);
        assert_eq!(lists.len(), 3);
        assert_eq!(bound, [files, lists].concat());
        assert_eq!(bound.iter().collect::<HashSet<_>>().len(), 8);
    }
}

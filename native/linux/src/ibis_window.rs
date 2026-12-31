//! The Ibis window uses native navigation for the Library, documents and review.
//! The engine owns the sections, words and jobs. The window draws updates from the engine.
//! A single entry is reviewed beside its finding or tool. Review Changes shows a batch for one file.
use crate::engine::{Process, Saved, Stream};
use crate::layout_tokens::design;
use crate::saves::Save;
use crate::word;
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use ibis_core::contract::change::{ChangePresentation, ChangeSet};
use ibis_core::contract::events::Event;
use ibis_core::contract::home::{
    HomeAction, HomeBasis, HomeChange, HomeChangeResult, HomeCommand, HomeDocument, HomeExport, HomeFinding, HomeJobState,
    HomeLibraryListId, HomeLibraryOverview, HomeModel, HomeOffer, HomePackSource, HomeReport, HomeResult, HomeSection,
    HomeTarget, HomeWork,
};
use ibis_core::contract::system_actions::{AiAdditionDecision, SystemReferenceChange};
use ibis_core::contract::{Fingerprint, ItemRef};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use tokio::sync::oneshot;

mod adding;
mod card;
mod document_tools;
mod findings;
mod library;
mod record_fields;
use library::Run;
pub(crate) use library::reference_rows;

/// What the window asks of the rest of Ibis.
pub struct Hooks {
    pub preview_reference: Box<dyn Fn(ItemRef, Option<String>)>,
    pub open_picker: Box<dyn Fn()>,
    pub look_up: Box<dyn Fn(String, Option<String>)>,
    pub use_library: Box<dyn Fn(String)>,
    /// Offers the ways to a library, or starts a new file with this name.
    pub choose_library: Box<dyn Fn(Option<String>)>,
}

/// `apply` makes exactly the change shown. Its row number is
/// meaningful only while this report remains on screen.
struct InlineReview {
    changes: ChangeSet,
    apply: HomeChange,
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

#[derive(Clone)]
enum Undo {
    Manuscript { path: String, change: Fingerprint },
    Bib { undo: HomeChange, recheck: String },
}

const SECTIONS: [HomeSection; 2] = [HomeSection::Library, HomeSection::ThisDocument];

fn slot(section: HomeSection) -> usize {
    section as usize
}

fn icon(section: HomeSection) -> &'static str {
    match section {
        HomeSection::Library => "accessories-dictionary-symbolic",
        HomeSection::ThisDocument => "x-office-document-symbolic",
    }
}

/// The desktop may have an offer before the Library is first opened.
#[derive(Default)]
pub struct QuoteBar {
    slot: adw::Bin,
    offer: Rc<Cell<Option<String>>>,
}

impl QuoteBar {
    pub fn clear(&self) {
        self.offer.take();
        self.slot.set_child(gtk::Widget::NONE);
        self.slot.set_visible(false);
    }

    pub fn show(&self, offer: String, label: &str, open: impl Fn(String) + 'static) {
        self.clear();
        self.offer.set(Some(offer));
        // Replace the button too. A delayed keyboard activation of the old one
        // must never accept the new offer, even if the labels are identical.
        let button = gtk::Button::with_label(label);
        button.set_halign(gtk::Align::Center);
        if let Some(text) = button.child().and_downcast::<gtk::Label>() {
            text.set_wrap(true);
        }
        let pending = self.offer.clone();
        button.connect_clicked(move |button| {
            let Some(slot) = button.parent().and_downcast::<adw::Bin>() else {
                return;
            };
            let Some(offer) = pending.take() else { return };
            slot.set_child(gtk::Widget::NONE);
            slot.set_visible(false);
            open(offer);
        });
        self.slot.set_child(Some(&button));
        self.slot.set_visible(true);
        if button.is_mapped() {
            button.announce(label, gtk::AccessibleAnnouncementPriority::Low);
        }
    }
}

pub struct IbisWindow(Rc<Home>);

struct Home {
    window: adw::ApplicationWindow,
    sidebar: gtk::ListBox,
    title: adw::WindowTitle,
    /// The header keeps the same buttons on both pages. One that does not apply is off.
    choose: gtk::Button,
    cite: gtk::Button,
    details: gtk::ToggleButton,
    menu: gtk::MenuButton,
    /// In the header, so that what is on the page stays where it is.
    spinner: gtk::Spinner,
    /// Below the page: what a longer job is doing, and Cancel.
    job_bar: gtk::Box,
    job_status: gtk::Label,
    cancel: gtk::Button,
    /// The Library's list, or a page that scrolls.
    pages: gtk::Stack,
    page: gtk::Box,
    toast: adw::ToastOverlay,
    clearance: gtk::SizeGroup,
    warning: RefCell<Option<adw::Toast>>,
    hooks: Hooks,
    model: RefCell<Option<HomeModel>>,
    section: Cell<HomeSection>,
    document: RefCell<Option<HomeDocument>>,
    evidence: Cell<Option<usize>>,
    bibliographies: RefCell<[Option<Bibliography>; SECTIONS.len()]>,
    styles: RefCell<[Option<String>; SECTIONS.len()]>,
    pending_add: Cell<bool>,
    checking_for: Cell<Option<glib::WeakRef<adw::ApplicationWindow>>>,
    /// The library generation requested by the picker, even while another job runs.
    pending_picker_check: Cell<Option<u64>>,
    library: library::Browser,
    reports: RefCell<[Option<HomeReport>; SECTIONS.len()]>,
    output_reports: RefCell<[Option<HomeReport>; SECTIONS.len()]>,
    recent_documents: RefCell<Vec<String>>,
    overview: RefCell<Option<HomeLibraryOverview>>,
    /// A job changed the library, so the Library page reads it again.
    overview_stale: Cell<bool>,
    messages: RefCell<[Option<String>; SECTIONS.len()]>,
    job: RefCell<Option<HomeJobState>>,
    busy: Cell<bool>,
    /// Work shows only once it has taken a moment, so a quick answer never flashes.
    slow: RefCell<Option<glib::SourceId>>,
    slow_shown: Cell<bool>,
    /// Asked for while the list was being read: it runs right after.
    next: RefCell<Option<Run>>,
    cancel_job: RefCell<Option<oneshot::Sender<()>>>,
    pending_share: RefCell<Option<HomePackSource>>,
    draft: RefCell<Vec<ItemRef>>,
    library_file: RefCell<Option<String>>,
    reviewing: RefCell<Option<Rc<InlineReview>>>,
    receipt: RefCell<Option<Receipt>>,
    pending_document: RefCell<Option<HomeWork>>,
    /// The checked document was saved again. Its list is read again once nothing else runs.
    saved_document: RefCell<Option<String>>,
    /// The message shown is about a document read again by itself.
    unread: Cell<bool>,
    /// The list on screen is being read again, with the place it was left at once the newer one is drawn.
    refreshing: Cell<bool>,
    place: Cell<Option<f64>>,
    process: RefCell<Option<Process>>,
    stream: Cell<Option<Stream>>,
    /// Questions wait for each other: the connection answers one at a time, and a whole job counts as one.
    turn: tokio::sync::Semaphore,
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

// Keep the message above the scrollable fields, even after a retry.
fn sheet_body(view: &adw::ToolbarView, page: &impl IsA<gtk::Widget>) -> gtk::Label {
    let body = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
    let problem = label("");
    problem.add_css_class("error");
    problem.set_margin_start(design::GAP_GROUP);
    problem.set_margin_end(design::GAP_GROUP);
    problem.set_visible(false);
    body.append(&problem);
    page.set_vexpand(true);
    body.append(page);
    view.set_content(Some(&body));
    problem
}

fn sheet_problem(problem: &gtk::Label, message: &str) {
    problem.set_label(message);
    problem.set_visible(true);
    problem.announce(message, gtk::AccessibleAnnouncementPriority::High);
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

fn file_name(path: &str) -> &str {
    std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
}

fn row_titled(part: &gtk::Widget, title: &str) -> Option<adw::ActionRow> {
    if let Some(row) = part.downcast_ref::<adw::ActionRow>()
        && row.title() == title
    {
        return Some(row.clone());
    }
    let mut child = part.first_child();
    while let Some(part) = child {
        if let Some(row) = row_titled(&part, title) {
            return Some(row);
        }
        child = part.next_sibling();
    }
    None
}

fn document_check(work: &HomeWork) -> bool {
    matches!(
        work,
        HomeWork::OpenDocument { .. }
            | HomeWork::CheckDocument { .. }
            | HomeWork::RecheckDocument { .. }
            | HomeWork::CheckDocumentForShortcut { .. }
            | HomeWork::UndoRename { .. }
    )
}

impl IbisWindow {
    pub fn new(app: &adw::Application, hooks: Hooks, quote: &QuoteBar) -> Self {
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(word("picker-native-app"))
            .default_width(980)
            .default_height(600)
            .width_request(560)
            .height_request(480)
            .hide_on_close(true)
            .build();
        let sidebar = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Browse)
            .css_classes(["navigation-sidebar"])
            .tab_behavior(gtk::ListTabBehavior::Item)
            .build();
        sidebar.update_property(&[gtk::accessible::Property::Label(&word("picker-native-app"))]);
        let title = adw::WindowTitle::new(&word("picker-native-app"), "");
        let choose = gtk::Button::from_icon_name("document-open-symbolic");
        let job_status = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["dim-label"])
            .build();
        let cancel = gtk::Button::new();
        let job_bar = gtk::Box::builder().css_classes(["toolbar"]).visible(false).build();
        job_bar.append(&job_status);
        job_bar.append(&cancel);
        let page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_SECTION)
            .margin_top(design::GAP_PAGE)
            .margin_bottom(design::GAP_PAGE)
            .margin_start(design::GAP_PAGE)
            .margin_end(design::GAP_PAGE)
            .build();
        let home = Rc::new(Home {
            window,
            sidebar,
            title,
            choose,
            cite: gtk::Button::from_icon_name("edit-copy-symbolic"),
            details: gtk::ToggleButton::builder()
                .icon_name("sidebar-show-right-symbolic")
                .build(),
            menu: library::menu_button(
                "open-menu-symbolic",
                &word("picker-native-main-menu"),
                &gio::Menu::new(),
            ),
            spinner: gtk::Spinner::builder().spinning(true).visible(false).build(),
            job_bar,
            job_status,
            cancel,
            pages: gtk::Stack::new(),
            page,
            toast: adw::ToastOverlay::new(),
            clearance: gtk::SizeGroup::new(gtk::SizeGroupMode::Vertical),
            warning: RefCell::default(),
            hooks,
            model: RefCell::default(),
            section: Cell::new(HomeSection::Library),
            library: library::Browser::default(),
            document: RefCell::default(),
            evidence: Cell::default(),
            bibliographies: RefCell::default(),
            styles: RefCell::default(),
            reports: RefCell::default(),
            output_reports: RefCell::default(),
            recent_documents: RefCell::default(),
            overview: RefCell::default(),
            overview_stale: Cell::new(false),
            messages: RefCell::default(),
            job: RefCell::default(),
            busy: Cell::new(false),
            slow: RefCell::default(),
            slow_shown: Cell::new(false),
            next: RefCell::default(),
            cancel_job: RefCell::default(),
            pending_share: RefCell::default(),
            draft: RefCell::default(),
            library_file: RefCell::default(),
            reviewing: RefCell::default(),
            receipt: RefCell::default(),
            pending_document: RefCell::default(),
            saved_document: RefCell::default(),
            unread: Cell::default(),
            refreshing: Cell::default(),
            place: Cell::default(),
            pending_add: Cell::new(false),
            checking_for: Cell::default(),
            pending_picker_check: Cell::default(),
            process: RefCell::default(),
            stream: Cell::new(None),
            generation: Cell::new(0),
            turn: tokio::sync::Semaphore::new(1),
        });
        let details = word("home-local-details");
        home.details.set_tooltip_text(Some(&details));
        home.details
            .update_property(&[gtk::accessible::Property::Label(&details)]);
        home.build(quote);
        Self(home)
    }

    /// Bring the window forward with the picker's draft, and with references to share or a section to show.
    pub fn present(&self, draft: Vec<ItemRef>, references: Vec<ItemRef>, section: Option<HomeSection>) {
        let home = &self.0;
        home.draft.replace(draft);
        let share = !references.is_empty();
        if share {
            home.pending_share
                .replace(Some(HomePackSource::Draft { items: references }));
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

    /// A reference is being saved, or waits for its turn.
    pub fn saving(&self) -> bool {
        self.0.saving()
    }

    /// Brings an open form to the front, and says whether there is one.
    pub fn show_form(&self) -> bool {
        let open = self.0.window.visible_dialog().is_some();
        if open {
            self.0.window.present();
        }
        open
    }

    /// One of the library's lists, as Cited Since Opening and Review AI Additions ask.
    pub fn show_list(&self, list: HomeLibraryListId) {
        self.0.select(HomeSection::Library);
        self.0.show_list(list);
    }

    /// Present starts the first read even when the window still needs its model.
    pub fn check_library_from_picker(&self, picker: &adw::ApplicationWindow) {
        let home = &self.0;
        home.checking_for.set(Some(picker.downgrade()));
        home.pending_picker_check
            .set(Some(home.library.source_generation.get()));
        home.resume_picker_check();
    }

    pub fn return_from_library_check(&self, token: Option<&str>) -> bool {
        let Some(picker) = self.0.checking_for.take().and_then(|window| window.upgrade()) else {
            return false;
        };
        if let Some(token) = token {
            picker.set_startup_id(token);
        }
        picker.present();
        true
    }

    pub fn open_document(&self, path: String) {
        self.0.open(path);
    }

    /// The Library page with Paste to Add open and its box focused, as Add Reference asks.
    pub fn open_add_reference(&self) {
        self.0.add_reference();
    }

    /// `read` says that this library was chosen just now, or was still being read when the window
    /// last asked for it. Zotero has no file, so a new choice can look the same.
    pub fn set_library_file(&self, file: Option<String>, read: bool) {
        let other = self.0.library_file.borrow().as_ref() != file.as_ref();
        if other {
            self.0.reviewing.take();
            self.0.library_file.replace(file);
            self.0.forget_library();
            if let Some(stop) = self.0.cancel_job.take() {
                let _ = stop.send(());
            }
            // The report was made with the last library, and its buttons would only refuse.
            let report = self.0.reports.borrow()[slot(HomeSection::ThisDocument)]
                .as_ref()
                .and_then(|report| Some(report.tools.as_ref()?.path.clone()));
            if report.is_some() {
                self.0.saved_document.replace(report);
                self.0.read_saved_document();
            }
        }
        if other || read {
            self.0.overview.take();
        }
        if other || read {
            self.0.overview_stale.set(true);
            if self.0.window.is_visible() && !self.0.busy.get() && self.0.section.get() == HomeSection::Library {
                self.0.refresh();
                self.0.render();
            }
        }
    }

    /// A citation was delivered, or an AI app added a reference: the lists of both follow.
    pub fn lists_changed(&self) {
        let home = &self.0;
        if home.window.is_visible() && home.section.get() == HomeSection::Library {
            home.read_library();
        }
    }
}

impl Home {
    fn build(self: &Rc<Self>, quote: &QuoteBar) {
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
        header.pack_start(&self.spinner);
        self.on_click(&self.cite, Self::cite_chosen);
        self.on_click(self.details.upcast_ref(), Self::toggle_pane);
        header.pack_end(&self.menu);
        header.pack_end(&self.details);
        header.pack_end(&self.cite);
        header.pack_end(&self.library_strip());
        let content = adw::ToolbarView::new();
        content.add_top_bar(&header);
        quote.slot.add_css_class("toolbar");
        quote.slot.set_visible(quote.slot.child().is_some());
        content.add_top_bar(&quote.slot);

        let library = self.library_root();
        self.pages.add_child(&library);
        self.pages.add_named(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .child(&adw::Clamp::builder().maximum_size(720).child(&self.page).build())
                .build(),
            Some("page"),
        );
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&self.pages));
        self.job_bar.set_valign(gtk::Align::End);
        overlay.add_overlay(&self.job_bar);
        content.set_content(Some(&overlay));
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
        // Where the details no longer fit beside the list they slide over it. The narrower one comes last, so it wins.
        for (width, sidebar) in [(860.0, false), (680.0, true)] {
            let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
                adw::BreakpointConditionLengthType::MaxWidth,
                width,
                adw::LengthUnit::Sp,
            ));
            narrow.add_setter(&library, "collapsed", Some(&true.to_value()));
            narrow.add_setter(&library, "sidebar-width-fraction", Some(&1.0f64.to_value()));
            narrow.add_setter(&library, "max-sidebar-width", Some(&860.0f64.to_value()));
            if sidebar {
                narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
            }
            self.window.add_breakpoint(narrow);
        }
        self.toast.set_child(Some(&split));
        self.window.set_content(Some(&self.toast));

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
        self.on_click(&self.choose, Self::choose_document);
        self.on_click(&self.cancel, |home| {
            if let Some(cancel) = home.cancel_job.take() {
                let _ = cancel.send(());
            }
            home.cancel.set_sensitive(false);
        });
        let home = Rc::downgrade(self);
        self.window.connect_hide(move |_| {
            if let Some(home) = home.upgrade() {
                IbisWindow(home).return_from_library_check(None);
            }
        });
        // Closing ends the window's connection, which stops its job.
        let home = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(home) = home.upgrade() {
                if home.saving() || crate::forms::hold_in(home.window.upcast_ref()) {
                    return glib::Propagation::Stop;
                }
                home.dismiss_card();
                if let Some(dialog) = home.library.intake.take() {
                    dialog.force_close();
                }
                home.library.clear_requests();
                home.generation.set(home.generation.get() + 1);
                home.cancel_job.take();
                home.stream.take();
                drop(home.process.take());
                home.busy.set(false);
                home.job.replace(None);
                home.pending_document.take();
                home.saved_document.take();
                home.refreshing.set(false);
                home.place.take();
                home.pending_picker_check.take();
                home.library.pending.take();
                home.library.reading.set(false);
                home.pending_share.take();
                home.reviewing.take();
                home.receipt.take();
                home.next.take();
                home.show_busy();
            }
            glib::Propagation::Proceed
        });

        // Text keeps its own keys, so Select All, Undo and Paste stay with the list and the window.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let home = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, code, modifiers| {
            let Some(home) = home.upgrade().filter(|home| home.window.visible_dialog().is_none()) else {
                return glib::Propagation::Proceed;
            };
            let Some((command, at)) = crate::keys::home_command(key, code, modifiers) else {
                return glib::Propagation::Proceed;
            };
            let library = home.section.get() == HomeSection::Library && !home.busy.get();
            let editing =
                GtkWindowExt::focus(&home.window).is_some_and(|f| f.is::<gtk::Text>() || f.is::<gtk::TextView>());
            match command {
                HomeCommand::SelectAll if library && !editing => home.select_all(),
                HomeCommand::UndoChange if library && !editing => {
                    let _ = home.menu.activate_action("library.undo", None);
                }
                HomeCommand::PasteReferences if library && !editing => home.paste_references(),
                HomeCommand::FindReferences => {
                    home.select(HomeSection::Library);
                    home.find_in_library();
                }
                HomeCommand::NewReference => home.add_reference(),
                HomeCommand::ShowDetails if library => home.toggle_pane(),
                HomeCommand::RefreshLibrary if library => home.refresh(),
                // The key's number is the page's place in the sidebar.
                HomeCommand::ShowPage if let Some(&section) = SECTIONS.get(at) => home.select(section),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.window.add_controller(keys);
        self.accept_files();
        self.intake_inputs();
        self.render();
    }

    /// One engine call on the window's own connection, off the main thread.
    async fn call<T: Send + 'static>(
        self: &Rc<Self>,
        turn: impl FnOnce(&mut Stream) -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let _turn = self.wait_turn().await?;
        self.ask(turn).await
    }

    async fn wait_turn(&self) -> io::Result<tokio::sync::SemaphorePermit<'_>> {
        let generation = self.generation.get();
        let turn = self.turn.acquire().await.map_err(|_| io::ErrorKind::BrokenPipe)?;
        // The window closed meanwhile.
        if generation != self.generation.get() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(turn)
    }

    /// For whoever has the turn.
    async fn ask<T: Send + 'static>(
        self: &Rc<Self>,
        turn: impl FnOnce(&mut Stream) -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let generation = self.generation.get();
        let mut stream = match self.stream.take() {
            Some(stream) if !self.process.borrow().as_ref().is_some_and(Process::lost) => stream,
            _ => {
                let (process, stream) = Process::start()?;
                drop(self.process.replace(Some(process)));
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
                drop(self.process.take());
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
                        let title = if row.section == HomeSection::ThisDocument {
                            &word("home-documents")
                        } else {
                            &row.title
                        };
                        line.append(&gtk::Label::builder().label(title).xalign(0.0).build());
                        let item = gtk::ListBoxRow::builder().child(&line).build();
                        item.update_property(&[gtk::accessible::Property::Label(title)]);
                        home.sidebar.append(&item);
                    }
                    home.choose.set_tooltip_text(Some(&word("home-choose-document")));
                    home.choose
                        .update_property(&[gtk::accessible::Property::Label(&word("home-choose-document"))]);
                    home.cancel.set_label(&word("home-cancel"));
                    home.model.replace(Some(model));
                    home.messages.borrow_mut()[slot(home.section.get())] = None;
                    home.select_sidebar(home.section.get());
                    if !home.busy.get() {
                        if let Some(work) = home.pending_document.take() {
                            home.select_document(work);
                        } else if home.pending_share.borrow().is_none() {
                            home.refresh();
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return,
                Err(error) => {
                    home.pending_picker_check.take();
                    home.messages.borrow_mut()[slot(home.section.get())] = Some(problem(&error));
                }
            }
            home.resume_picker_check();
            home.render();
            home.show_pending_share();
        });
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

    fn add_reference(self: &Rc<Self>) {
        self.pending_add.set(true);
        self.select(HomeSection::Library);
        self.render();
    }

    fn refresh(self: &Rc<Self>) {
        match self.section.get() {
            HomeSection::Library => self.read_library(),
            HomeSection::ThisDocument => {}
        }
    }

    /// A document job may have kept Present from starting the first library
    /// read. Keep this request separate from actions deferred by the list.
    fn resume_picker_check(self: &Rc<Self>) {
        let Some(source) = self.pending_picker_check.get() else {
            return;
        };
        if source != self.library.source_generation.get() || self.section.get() != HomeSection::Library {
            self.pending_picker_check.take();
            return;
        }
        if self.busy.get() || self.sharing() || self.model.borrow().is_none() {
            return;
        }
        let overview = self.overview.borrow();
        let Some(library) = overview.as_ref().filter(|_| !self.overview_stale.get()) else {
            drop(overview);
            self.read_library();
            return;
        };
        if library.problem.is_none() && library.references.is_none() && library.read_again_ms.is_some() {
            // load_library has already scheduled the engine's next read.
            return;
        }
        self.pending_picker_check.take();
        if let Some(check) = library
            .actions
            .iter()
            .find(|action| matches!(action.target, HomeTarget::LibraryReport { .. }))
            .cloned()
        {
            drop(overview);
            self.activate_home_action(check, None);
        } else {
            let reason = if library.kind.is_empty() {
                "reason-no-library-chosen"
            } else {
                "picker-native-request-failed"
            };
            self.messages.borrow_mut()[slot(HomeSection::Library)] =
                Some(library.problem.clone().unwrap_or_else(|| word(reason)));
        }
    }

    /// The open document's own check: Refresh reads the file again.
    fn document_check(&self) -> Option<HomeAction> {
        let document = self.document.borrow();
        let document = document
            .as_ref()
            .filter(|_| self.section.get() == HomeSection::ThisDocument)?;
        document
            .actions
            .iter()
            .find(|action| matches!(action.target, HomeTarget::CheckDocument { .. }))
            .cloned()
    }

    fn open(self: &Rc<Self>, path: String) {
        self.select_document(HomeWork::OpenDocument { path });
    }

    fn select_document(self: &Rc<Self>, work: HomeWork) {
        if self.busy.get() || self.sharing() || self.model.borrow().is_none() {
            self.pending_document.replace(Some(work));
        } else {
            self.section.set(HomeSection::ThisDocument);
            self.select_sidebar(HomeSection::ThisDocument);
            self.run(work);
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
            .map(|model| (word("home-choose-document"), model.document_extensions.clone()))
        else {
            return;
        };
        if self.busy.get() {
            return;
        }
        let (prompt, extensions) = model;
        let filter = crate::settings::files_named(&extensions);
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
            let Some(path) = chosen.ok().and_then(crate::local_path) else {
                return;
            };
            home.open(path);
        });
    }

    fn save(self: &Rc<Self>, name: String, work: impl FnOnce(String, bool) -> HomeWork + 'static) {
        if self.busy.get() {
            return;
        }
        let dialog = gtk::FileDialog::builder().initial_name(name).build();
        let home = self.clone();
        let generation = self.generation.get();
        let section = self.section.get();
        let basis = self.basis(section);
        dialog.save(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            if generation == home.generation.get()
                && let Some(path) = chosen.ok().and_then(crate::local_path)
            {
                // The system asked before it gave the name of a file that is there.
                let replace = std::path::Path::new(&path).exists();
                home.run_from(work(path, replace), section, basis);
            }
        });
    }

    fn start_references(self: &Rc<Self>) {
        if self.model.borrow().is_some() {
            let name = format!("{}.bib", word("home-references-filename"));
            (self.hooks.choose_library)(Some(name));
        }
    }

    /// In place of an empty list while nothing is chosen.
    fn library_offer(self: &Rc<Self>) {
        let choose = gtk::Button::builder()
            .label(word("picker-choose-library-menu"))
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        self.on_click(&choose, |home| (home.hooks.choose_library)(None));
        self.page.append(
            &adw::StatusPage::builder()
                .icon_name("folder-open-symbolic")
                .title(word("settings-welcome-choices-title"))
                .description(word("picker-native-choose-hint"))
                .child(&choose)
                .vexpand(true)
                .build(),
        );
    }

    fn launch_result(self: &Rc<Self>) -> impl FnOnce(Result<(), glib::Error>) + 'static {
        let home = self.clone();
        let destination = self.section.get();
        move |result| {
            if result.is_err_and(|problem| !crate::dismissed(&problem)) {
                home.messages.borrow_mut()[slot(destination)] = Some(word("picker-native-not-opened"));
                home.render();
            }
        }
    }

    /// What was done, for a moment, over any page. `offer` is what the person can do next.
    fn say(self: &Rc<Self>, text: &str, offer: Option<(&str, Run)>) {
        self.toast_message(text, offer, 3);
    }

    fn toast_message(self: &Rc<Self>, text: &str, offer: Option<(&str, Run)>, seconds: u32) {
        let toast = adw::Toast::builder()
            .title(text)
            .use_markup(false)
            .timeout(seconds)
            .build();
        if let Some((label, run)) = offer {
            toast.set_button_label(Some(label));
            let home = Rc::downgrade(self);
            toast.connect_button_clicked(move |_| {
                if let Some(home) = home.upgrade() {
                    run(&home);
                }
            });
        }
        // A newer result replaces an older one instead of waiting behind it.
        self.warning.take();
        self.library.wrote.set(false);
        self.toast.dismiss_all();
        if seconds == 0 {
            self.warning.replace(Some(toast.clone()));
            let weak = Rc::downgrade(self);
            toast.connect_dismissed(move |toast| {
                if let Some(home) = weak.upgrade() {
                    home.warning.borrow_mut().take_if(|current| current == toast);
                }
            });
        }
        self.toast.add_toast(toast);
        if let Some(banner) = self
            .toast
            .last_child()
            .filter(|w| Some(w) != self.toast.child().as_ref())
        {
            self.clearance.add_widget(&banner);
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
        let file = gio::File::for_path(path);
        let home = self.clone();
        glib::spawn_future_local(async move {
            let access = file
                .query_info_future(
                    gio::FILE_ATTRIBUTE_ACCESS_CAN_WRITE,
                    gio::FileQueryInfoFlags::NONE,
                    glib::Priority::DEFAULT,
                )
                .await;
            let launcher = gtk::FileLauncher::new(Some(&file));
            // A sandboxed word processor otherwise gets the document read-only, so nothing could be corrected in it.
            launcher.set_writable(access.is_ok_and(|info| info.boolean(gio::FILE_ATTRIBUTE_ACCESS_CAN_WRITE)));
            launcher.launch(Some(&home.window), gio::Cancellable::NONE, home.launch_result());
        });
    }

    fn set_document(&self, document: HomeDocument) {
        self.reviewing.take();
        if self
            .receipt
            .borrow()
            .as_ref()
            .is_some_and(|receipt| match &receipt.undo {
                Undo::Manuscript { path, .. } | Undo::Bib { recheck: path, .. } => *path != document.path,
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

    /// Whether the window is at work. What is asked for while the list is read runs right after it.
    fn after_reading(&self, run: impl FnOnce() -> Run) -> bool {
        if self.busy.get() && self.library.reading.get() {
            self.next.replace(Some(run()));
        }
        self.busy.get()
    }

    fn show_pending_share(self: &Rc<Self>) {
        if !self.busy.get()
            && self.model.borrow().is_some()
            && self.library.card.borrow().is_none()
            && let Some(source) = self.pending_share.take()
        {
            self.share_card(source, None);
        }
    }

    fn share_card(self: &Rc<Self>, source: HomePackSource, section: Option<HomeSection>) {
        let style = section.and_then(|section| self.styles.borrow()[slot(section)].clone());
        // The picker's draft was drawn from no page here.
        let basis = match source {
            HomePackSource::Draft { .. } => None,
            _ => self.basis(self.section.get()),
        };
        self.run_from(HomeWork::ShareCard { source, style, way: None }, self.section.get(), basis);
    }

    fn run(self: &Rc<Self>, work: HomeWork) {
        self.run_in(work, self.section.get());
    }

    fn run_in(self: &Rc<Self>, work: HomeWork, destination: HomeSection) {
        self.run_from(work, destination, self.basis(destination));
    }

    /// What the page a press stands on was drawn from.
    fn basis(&self, section: HomeSection) -> Option<HomeBasis> {
        match section {
            HomeSection::Library => self.library.basis.borrow().clone(),
            HomeSection::ThisDocument => (self.reports.borrow()[slot(section)].as_ref())
                .and_then(|report| Some(report.tools.as_ref()?.basis.clone())),
        }
    }

    /// `basis` is the page as it was at the press. The engine compares it, so a save
    /// dialog or a list read can outlive the library whose rows the work names.
    fn run_from(self: &Rc<Self>, work: HomeWork, destination: HomeSection, basis: Option<HomeBasis>) {
        if self.model.borrow().is_none()
            || self.after_reading(|| {
                let (work, basis) = (work.clone(), basis.clone());
                Box::new(move |home| home.run_from(work.clone(), destination, basis.clone()))
            })
        {
            return;
        }
        self.reviewing.take();
        let sharing = matches!(work, HomeWork::ShareCard { .. }) || self.sharing();
        // Like a refresh, a check reads the library. Keep the list and Add menu usable.
        if destination == HomeSection::Library && matches!(work, HomeWork::Offered { .. }) {
            self.library.reading.set(true);
            self.overview_stale.set(true);
        }
        // The list on screen stays usable too, until the newer one takes its place.
        if self.refreshing.get() {
            self.library.reading.set(true);
        }
        self.busy.set(true);
        self.job.replace(None);
        // Reading the document again by itself is no answer to what was last said:
        // a switched library, or the file just written.
        let unread = self.unread.take();
        if !sharing && (unread || !self.refreshing.get()) {
            if destination != HomeSection::Library || self.warning.borrow().is_none() {
                self.messages.borrow_mut()[slot(destination)] = None;
            }
            self.output_reports.borrow_mut()[slot(destination)] = None;
        }
        if sharing || matches!(work, HomeWork::CheckDocumentLocal { .. }) {
            self.show_busy();
        } else {
            self.render();
        }
        let home = self.clone();
        let generation = self.generation.get();
        let save = Save::of_work(&work);
        glib::spawn_future_local(async move {
            if generation != home.generation.get() {
                return;
            }
            let answer = home.run_job(work.clone(), generation, basis).await;
            if let Some(save) = save {
                save.end(&answer);
            }
            if generation != home.generation.get() {
                return;
            }
            home.library.reading.set(false);
            home.cancel_job.take();
            match answer {
                Ok(_) if sharing && !matches!(work, HomeWork::ShareCard { .. }) && !home.sharing() => {
                    home.end(destination)
                }
                Ok(_) if (sharing || home.preparing_card()) && !home.library.saves.borrow().is_empty() => {
                    home.end(destination)
                }
                Ok(HomeJobState {
                    result: Some(HomeResult::Delivery { action, title, payload }),
                    ..
                }) => {
                    home.deliver(action, &title, payload).await;
                    if generation == home.generation.get() {
                        home.end(destination);
                    }
                }
                Ok(state) => home.complete(state, work, destination),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => {
                    if document_check(&work) {
                        home.clear_document_report();
                    }
                    if sharing && home.sharing() {
                        home.share_error(&work, problem(&error), error.kind() != io::ErrorKind::InvalidInput);
                    } else if !sharing || matches!(work, HomeWork::ShareCard { .. }) {
                        let message = home.lost_card(&work).unwrap_or_else(|| problem(&error));
                        home.refused(destination, message);
                    }
                    home.end(destination);
                }
            }
        });
    }

    async fn run_job(
        self: &Rc<Self>,
        work: HomeWork,
        generation: u64,
        basis: Option<HomeBasis>,
    ) -> io::Result<HomeJobState> {
        use futures_util::{FutureExt, select_biased};

        let _turn = self.wait_turn().await?;
        // A reconnected watcher has no authority over a previous review.
        if self.share_lost() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let library = self.library_file.borrow().clone();
        let asked = library.clone();
        let mut job = self
            .ask(move |stream| stream.home_start(library, basis, work))
            .await?;
        let mut told = false;
        self.follow_saves();
        let (send, cancel) = oneshot::channel();
        let mut cancel = cancel.fuse();
        self.cancel_job.replace(Some(send));
        loop {
            let id = job.id;
            // The library was switched while the engine answered or worked.
            if !told && *self.library_file.borrow() != asked {
                told = true;
                job = self.ask(move |stream| stream.home_cancel(id, true)).await?;
            }
            if !job.running {
                return Ok(job);
            }
            self.card_progress(&job);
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
                    if *self.library_file.borrow() != asked {
                        break;
                    }
                    job = self.ask(move |stream| stream.home_cancel(id, false)).await?;
                    break;
                };
                for notice in notices {
                    if let Event::Job { job: state } = notice
                        && state.id == id
                    {
                        job = std::sync::Arc::unwrap_or_clone(state);
                        break 'waiting;
                    }
                }
            }
        }
    }

    /// Listens for as long as the window's connection lasts.
    fn follow_saves(self: &Rc<Self>) {
        let Some(mut stream) = self.stream.take() else { return };
        let saved = stream.saved.take();
        self.stream.set(Some(stream));
        let Some(mut saved) = saved else { return };
        let home = Rc::downgrade(self);
        let generation = self.generation.get();
        glib::spawn_future_local(async move {
            use tokio::sync::broadcast::error::RecvError;
            loop {
                let written = match saved.recv().await {
                    Ok(written) => written,
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => {
                        // The old job and its cancel id ended with this connection.
                        // Renew only the subscription. Keep the form and any unsent text.
                        if let Some(home) = home.upgrade().filter(|home| home.generation.get() == generation) {
                            // A running press has its own, possibly uncertain, outcome.
                            if !home.busy.get() && home.share_lost() {
                                home.share_report(&word("picker-native-request-failed"), None);
                            }
                            if home.call(Stream::follow_home).await.is_ok() {
                                home.follow_saves();
                            }
                        }
                        return;
                    }
                };
                let Some(home) = home.upgrade().filter(|home| home.generation.get() == generation) else {
                    return;
                };
                match written {
                    Saved::Document(path) => {
                        home.saved_document.replace(Some(path));
                        home.read_saved_document();
                    }
                    Saved::Library => {
                        home.overview_stale.set(true);
                        if !home.busy.get() && home.section.get() == HomeSection::Library {
                            home.read_library();
                        }
                    }
                }
            }
        });
    }

    /// Asks nothing online, and leaves any other report or an open review alone.
    fn read_saved_document(self: &Rc<Self>) {
        if self.busy.get() || self.reviewing.borrow().is_some() || self.sharing() {
            return;
        }
        let Some(path) = self.saved_document.take() else { return };
        let shown = self.reports.borrow()[slot(HomeSection::ThisDocument)]
            .as_ref()
            .and_then(|report| report.tools.as_ref())
            .is_some_and(|tools| tools.path == path);
        if shown {
            self.refreshing.set(true);
            self.run_in(HomeWork::CheckDocumentLocal { path }, HomeSection::ThisDocument);
        }
    }

    /// Draw the newer list with the place read and the keyboard where they were.
    fn redraw_in_place(self: &Rc<Self>, draw: impl FnOnce()) {
        let place = self
            .page
            .ancestor(gtk::ScrolledWindow::static_type())
            .and_downcast::<gtk::ScrolledWindow>()
            .map(|scroll| scroll.vadjustment());
        if self.place.get().is_none() {
            self.place.set(place.as_ref().map(|place| place.value()));
        }
        let line = GtkWindowExt::focus(&self.window)
            .filter(|focus| focus.is_ancestor(&self.page))
            .and_then(|focus| focus.ancestor(adw::ActionRow::static_type()))
            .and_downcast::<adw::ActionRow>()
            .map(|row| row.title());
        draw();
        if let Some(row) = line.and_then(|title| row_titled(self.page.upcast_ref(), &title)) {
            row.child_focus(gtk::DirectionType::TabForward);
        }
        let (Some(place), Some(at)) = (place, self.place.get()) else {
            return;
        };
        // The new list has its height only after it is laid out, which moving the focus can scroll.
        let laid_out = Cell::new(false);
        self.page.add_tick_callback(move |_, _| {
            if !laid_out.replace(true) {
                return glib::ControlFlow::Continue;
            }
            place.set_value(at);
            glib::ControlFlow::Break
        });
    }

    /// Every press gets its answer, also when it is the one the last press got.
    fn refused(&self, destination: HomeSection, message: String) {
        if destination == HomeSection::Library {
            self.library.problem.take();
        }
        self.messages.borrow_mut()[slot(destination)] = Some(message);
        self.unread.set(self.refreshing.get());
    }

    fn complete(self: &Rc<Self>, answer: HomeJobState, work: HomeWork, destination: HomeSection) {
        if let Some(document) = answer.opened_document {
            self.set_document(document);
        }
        let Some(result) = answer.result else {
            if document_check(&work) {
                self.clear_document_report();
            }
            if self.sharing() {
                self.share_error(&work, answer.status, false);
                return self.end(destination);
            }
            self.refused(destination, answer.status);
            if matches!(work, HomeWork::LibraryChange { .. }) {
                // Refused when the reference changed: show it as it is now.
                self.library.stale.set(true);
            }
            self.end(destination);
            return;
        };
        if matches!(work, HomeWork::UndoRename { .. }) {
            self.receipt.take();
        }
        // A library check contributes one preview for its file.
        let fixes = match &result {
            HomeResult::Report { report } => report.fixes,
            _ => None,
        };
        let mut bibliography_items = Vec::new();
        match result {
            HomeResult::Document { document } => {
                let path = document.path.clone();
                self.set_document(document);
                if matches!(work, HomeWork::ChooseDocument { .. }) {
                    return self.recheck(path);
                }
            }
            HomeResult::Report { report } if self.sharing() => {
                self.share_report(&report.message, report.link.as_deref());
            }
            HomeResult::Report { report }
                if matches!(work, HomeWork::ExportReferences { .. } | HomeWork::SaveRevision { .. }) =>
            {
                let mut message = report.message;
                let shown = self.model.borrow().as_ref().map(|_| word("home-reveal-file"));
                let offer = report.saved.zip(shown.as_deref()).map(|(path, label)| {
                    message.push_str(" · ");
                    message.push_str(file_name(&path));
                    let run: Run = Box::new(move |home| home.reveal(&path));
                    (label, run)
                });
                let seconds = if offer.is_some() && report.findings.is_empty() {
                    3
                } else {
                    0
                };
                for finding in report.findings {
                    message.push(' ');
                    message.push_str(&finding.text);
                }
                self.toast_message(&message, offer, seconds);
                self.library.wrote.set(true);
            }
            HomeResult::Report { report }
                if matches!(
                    work,
                    HomeWork::ExportDocument { .. } | HomeWork::FinishDocument { .. } | HomeWork::Card { .. }
                ) =>
            {
                self.output_reports.borrow_mut()[slot(destination)] = Some(report);
            }
            HomeResult::Report { report } => {
                if let Some(tools) = &report.tools {
                    let earlier = self.reports.borrow_mut()[slot(destination)]
                        .take()
                        .filter(|_| self.refreshing.get());
                    // The chosen line stays chosen while it is still there.
                    let chosen = self
                        .evidence
                        .take()
                        .and_then(|at| earlier.as_ref()?.findings.get(at))
                        .and_then(|old| {
                            let same = |new: &HomeFinding| new.text == old.text;
                            report.findings.iter().position(same)
                        });
                    self.evidence.set(chosen);
                    if earlier.is_some_and(|earlier| earlier.message != report.message) {
                        self.page
                            .announce(&report.message, gtk::AccessibleAnnouncementPriority::Medium);
                    }
                    bibliography_items.clone_from(&tools.items);
                    self.bibliographies.borrow_mut()[slot(destination)] = None;
                    if matches!(work, HomeWork::OpenDocument { .. }) {
                        self.remember_document(&tools.path);
                    }
                }
                if let (Some(undo), Some(document)) = (&report.undo, &*self.document.borrow()) {
                    self.receipt.replace(Some(Receipt {
                        text: undo.label.clone(),
                        undo: Undo::Manuscript {
                            path: document.path.clone(),
                            change: undo.change.clone(),
                        },
                    }));
                }
                self.reports.borrow_mut()[slot(destination)] = Some(report);
                if destination == HomeSection::Library {
                    self.library.pane.set(Some(library::Pane::Check));
                }
            }
            HomeResult::Delivery { .. } => unreachable!("delivered before ending the job"),
            HomeResult::Share { .. } => unreachable!("the engine draws it as a card"),
            HomeResult::Copied {
                text,
                html,
                rtf,
                message,
            } => self.copy(&text, html.as_deref(), rtf.as_deref(), &message, destination),
            HomeResult::Bibliography { text, html, rtf } => {
                if text.trim().is_empty() {
                } else if destination == HomeSection::Library {
                    let done = word("picker-native-bibliography-copied");
                    self.copy(&text, html.as_deref(), rtf.as_deref(), &done, destination);
                } else {
                    self.bibliographies.borrow_mut()[slot(destination)] = Some(Bibliography { text, html, rtf });
                }
            }
            HomeResult::Card { card } if matches!(work, HomeWork::ShareCard { .. }) => self.show_card(*card, true),
            HomeResult::Card { card } if destination == HomeSection::ThisDocument => {
                if let Some(report) = &mut self.reports.borrow_mut()[slot(destination)] {
                    report.card = Some(card);
                }
            }
            HomeResult::Card { card } => self.show_card(*card, false),
            HomeResult::RecordProblems { form } => {
                if let Some((dialog, _)) = self.library.saving.borrow().as_ref() {
                    dialog.set_sensitive(true);
                    self.draw_record(dialog, *form);
                }
            }
            HomeResult::LibraryChanged {
                items,
                message,
                undo,
                problem,
            } => {
                if let Some((dialog, _)) = self.library.saving.take() {
                    dialog.force_close();
                }
                self.reports.borrow_mut()[slot(HomeSection::Library)] = None;
                if matches!(
                    self.library.pane.get(),
                    Some(library::Pane::Check | library::Pane::Review)
                ) {
                    self.library.pane.set(None);
                }
                self.library
                    .done
                    .replace(Some((message, undo.map(|u| u.change), problem)));
                if !items.is_empty() {
                    self.library.chosen.replace(items.into_iter().collect());
                }
                self.library.stale.set(true);
                self.overview_stale.set(true);
            }
            HomeResult::Page { card } => {
                if matches!(work, HomeWork::Ability { .. }) || self.library.pane.get() == Some(library::Pane::Card) {
                    self.library.page.replace(Some(card));
                    self.library.pane.set(Some(library::Pane::Card));
                }
            }
            HomeResult::Open { uri } => {
                gtk::UriLauncher::new(&uri).launch(Some(&self.window), gio::Cancellable::NONE, self.launch_result());
            }
            HomeResult::Read { item } => {
                let file = self.library_file.borrow().clone();
                (self.hooks.preview_reference)(item, file);
            }
        }
        if !bibliography_items.is_empty() && self.pending_document.borrow().is_none() {
            self.busy.set(false);
            self.review_bibliography(destination, bibliography_items);
        } else if let Some(offer) = fixes
            && self.library.saves.borrow().is_empty()
            && self.section.get() == destination
            && self.pending_document.borrow().is_none()
        {
            self.busy.set(false);
            self.job.take();
            self.preview(None, None, offer);
        } else {
            self.end(destination);
        }
    }

    /// GNOME lets only the focused app set the clipboard; this window is in front.
    fn copy(self: &Rc<Self>, text: &str, html: Option<&str>, rtf: Option<&str>, done: &str, destination: HomeSection) {
        let content = crate::citation_content(text, html, rtf);
        if self.window.clipboard().set_content(Some(&content)).is_ok() {
            self.say(done, None);
        } else {
            self.messages.borrow_mut()[slot(destination)] = Some(word("picker-native-request-failed"));
        }
    }

    /// Reserve the connection synchronously, before a second activation
    /// can queue another preview, Apply or Undo.
    fn begin_bib(self: &Rc<Self>) {
        self.reviewing.take();
        self.busy.set(true);
        self.messages.borrow_mut()[slot(self.section.get())] = None;
        self.render();
    }

    async fn bib(self: &Rc<Self>, request: HomeChange, destination: HomeSection) -> Option<HomeChangeResult> {
        // It can wait for its turn on the window's connection.
        let save = Save::begin();
        let answer = self.call(move |stream| stream.bib(&request)).await;
        save.end(&answer);
        let failed = match answer {
            Ok(HomeChangeResult::Refused { message }) => message,
            Ok(result) => return Some(result),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => return None,
            Err(error) => {
                // The library's tools may no longer be on offer: read them again.
                self.overview_stale.set(true);
                problem(&error)
            }
        };
        self.messages.borrow_mut()[slot(destination)] = Some(failed);
        self.end(destination);
        None
    }

    fn preview(self: &Rc<Self>, finding: Option<usize>, recheck: Option<String>, offer: HomeOffer) {
        if self.after_reading(|| {
            let recheck = recheck.clone();
            Box::new(move |home| home.preview(finding, recheck.clone(), offer))
        }) {
            return;
        }
        let destination = self.section.get();
        self.begin_bib();
        let home = self.clone();
        glib::spawn_future_local(async move {
            let Some(result) = home.bib(HomeChange::Offered { offer, apply: None }, destination).await else {
                return;
            };
            if home.section.get() != destination || home.pending_document.borrow().is_some() {
                home.end(destination);
                return;
            }
            if let HomeChangeResult::Preview { changes, apply } = result {
                match changes.presentation {
                    ChangePresentation::Unchanged => {
                        home.messages.borrow_mut()[slot(destination)] = Some(changes.summary);
                    }
                    ChangePresentation::Inline | ChangePresentation::Diff => {
                        home.reviewing.replace(Some(Rc::new(InlineReview {
                            changes,
                            apply,
                            finding,
                            recheck,
                        })));
                        if destination == HomeSection::Library && home.library.pane.get() != Some(library::Pane::Check)
                        {
                            home.library.pane.set(Some(library::Pane::Review));
                        }
                    }
                    ChangePresentation::Batch => {
                        // Keep the connection available for Apply while the modal dialog is up.
                        home.busy.set(false);
                        home.render();
                        let weak = Rc::downgrade(&home);
                        crate::review::present(&home.window, &changes, move || {
                            if let Some(home) = weak.upgrade() {
                                home.apply(apply, recheck);
                            }
                        });
                        return;
                    }
                }
            }
            home.end(destination);
        });
    }

    fn inline_review(self: &Rc<Self>, finding: Option<usize>) -> Option<gtk::Box> {
        let review = self
            .reviewing
            .borrow()
            .clone()
            .filter(|review| review.finding == finding)?;
        let weak = Rc::downgrade(self);
        let pending = review.clone();
        Some(crate::review::inline(&review.changes, move |apply| {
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
                home.apply(pending.apply.clone(), pending.recheck.clone());
            } else {
                home.render();
                home.read_saved_document();
            }
        }))
    }

    fn apply(self: &Rc<Self>, change: HomeChange, recheck: Option<String>) {
        if self.busy.get() {
            return;
        }
        let destination = self.section.get();
        self.begin_bib();
        let home = self.clone();
        glib::spawn_future_local(async move {
            let Some(result) = home.bib(change, destination).await else {
                return;
            };
            if let HomeChangeResult::Applied { changes, undo } = result {
                let text = format!("{} · {}", file_name(&changes.file), changes.summary);
                if let Some(path) = recheck {
                    home.receipt.replace(undo.map(|undo| Receipt {
                        text,
                        undo: Undo::Bib {
                            undo,
                            recheck: path.clone(),
                        },
                    }));
                    home.recheck(path);
                } else {
                    let (file, token) = match undo {
                        Some(HomeChange::Undo { path, token }) => (Some(path), Some(token)),
                        _ => (home.overview.borrow().as_ref().and_then(|o| o.path.clone()), None),
                    };
                    home.library.done.replace(Some((text, token, false)));
                    home.overview_stale.set(true);
                    if let Some(path) = file {
                        (home.hooks.use_library)(path);
                    }
                    home.end(destination);
                }
            } else {
                home.end(destination);
            }
        });
    }

    fn recheck(self: &Rc<Self>, path: String) {
        self.reports.borrow_mut()[slot(HomeSection::ThisDocument)] = None;
        if self.pending_document.borrow().is_none() {
            self.busy.set(false);
            self.run_in(HomeWork::RecheckDocument { path }, HomeSection::ThisDocument);
        } else {
            self.end(HomeSection::ThisDocument);
        }
    }

    fn undo_receipt(self: &Rc<Self>) {
        if self.busy.get() {
            return;
        }
        // A refused Undo stays on offer. One that worked takes its row away.
        let Some(undo) = self.receipt.borrow().as_ref().map(|receipt| receipt.undo.clone()) else {
            return;
        };
        match undo {
            Undo::Manuscript { change, .. } => {
                self.run_in(HomeWork::UndoRename { change }, HomeSection::ThisDocument);
            }
            Undo::Bib { undo, recheck } => {
                let destination = self.section.get();
                self.begin_bib();
                let home = self.clone();
                glib::spawn_future_local(async move {
                    if let Some(result) = home.bib(undo, destination).await {
                        if let HomeChangeResult::Undone { message } = result {
                            home.receipt.take();
                            if let Some(message) = message {
                                home.say(&message, None);
                            }
                            home.recheck(recheck);
                        } else {
                            home.end(destination);
                        }
                    }
                });
            }
        }
    }

    fn end(self: &Rc<Self>, destination: HomeSection) {
        if let Some((dialog, error)) = self.library.saving.take() {
            crate::forms::set_working(&dialog, false);
            dialog.set_sensitive(true);
            if !self.sharing()
                && let Some(message) = self.messages.borrow_mut()[slot(destination)].take()
            {
                error.add_css_class("error");
                sheet_problem(&error, &message);
            }
        }
        self.busy.set(false);
        self.job.replace(None);
        let save = self.library.saves.borrow_mut().pop_front();
        if let Some((dialog, error, work)) = save {
            self.save_from(dialog, error, work);
        } else if self.sharing() {
            self.show_busy();
            return;
        } else if let Some(change) = self.next_files() {
            self.change_library(change);
        } else if let Some(work) = self.pending_document.take() {
            self.select_document(work);
        } else if let Some(run) = self.next.take() {
            run(self);
        } else {
            if self.section.get() != destination {
                self.library.stale.set(true);
            }
            self.resume_list();
        }
        self.resume_picker_check();
        self.render();
        self.refreshing.set(false);
        self.place.take();
        self.show_pending_share();
        self.read_saved_document();
    }

    fn show_busy(self: &Rc<Self>) {
        let busy = self.busy.get();
        if !busy {
            self.slow_shown.set(false);
            if let Some(wait) = self.slow.take() {
                wait.remove();
            }
        } else if !self.slow_shown.get() && self.slow.borrow().is_none() {
            let home = Rc::downgrade(self);
            let wait = glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                if let Some(home) = home.upgrade() {
                    home.slow.take();
                    home.slow_shown.set(true);
                    home.show_busy();
                }
            });
            self.slow.replace(Some(wait));
        }
        let job = self.job.borrow();
        let busy = busy && self.slow_shown.get();
        self.spinner.set_visible(busy);
        self.job_bar.set_visible(busy && job.is_some());
        self.job_status
            .set_label(job.as_ref().map_or("", |job| job.status.as_str()));
        self.cancel
            .set_sensitive(self.cancel_job.borrow().is_some() && job.as_ref().is_some_and(|job| job.cancellable));
        self.pages.set_sensitive(!busy || self.library.reading.get());
    }

    /// Draw the section from the window's state.
    fn render(self: &Rc<Self>) {
        if self.refreshing.get() && self.section.get() == HomeSection::ThisDocument {
            self.redraw_in_place(|| self.draw());
        } else {
            self.draw();
        }
    }

    fn draw(self: &Rc<Self>) {
        self.show_busy();
        let section = self.section.get();
        let model = self.model.borrow();
        self.choose.set_sensitive(model.is_some());
        let library = section == HomeSection::Library;
        // Documents has no use for the Library's controls, and they would squeeze its title.
        for control in [
            self.library_strip().upcast_ref::<gtk::Widget>(),
            self.cite.upcast_ref(),
            self.details.upcast_ref(),
        ] {
            control.set_visible(library);
        }
        self.library_strip()
            .set_sensitive(library && self.library.listed().is_some());
        self.cite
            .set_sensitive(library && !self.library.chosen.borrow().is_empty());
        self.draw_menu();
        // Without a library the overview has no kind of one.
        let chosen = self
            .overview
            .borrow()
            .as_ref()
            .is_none_or(|overview| !overview.kind.is_empty());
        if let Some(model) = model.as_ref()
            && section == HomeSection::Library
            && chosen
        {
            self.title.set_title(
                self.overview
                    .borrow()
                    .as_ref()
                    .map_or(&word("home-library"), |o| &o.name),
            );
            self.title.set_subtitle(&self.library.matches());
            let page = self.library_page(model);
            self.pages.set_visible_child(&page);
            if !self.busy.get() && self.pending_add.take() {
                self.intake_dialog();
            }
            return;
        }
        self.pages.set_visible_child_name("page");
        self.title.set_subtitle("");
        self.draw_pane();
        let had_focus = GtkWindowExt::focus(&self.window).is_some_and(|focus| focus.is_ancestor(&self.page));
        while let Some(child) = self.page.first_child() {
            self.page.remove(&child);
        }
        let Some(model) = model.as_ref() else {
            if let Some(message) = &self.messages.borrow()[slot(section)] {
                self.page.append(&label(message));
                let again = button(&word("setup-try-again"), false);
                again.set_halign(gtk::Align::Start);
                self.on_click(&again, Self::load);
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
        if section == HomeSection::Library {
            self.title.set_title(&word("home-library"));
        } else if self.document.borrow().is_none() {
            self.title.set_title(&word("home-documents"));
        } else if let Some(document) = self.document.borrow().as_ref() {
            self.title.set_title(&document.name);
        }
        if let Some(message) = &self.messages.borrow()[slot(section)] {
            self.page.append(
                &adw::Banner::builder()
                    .title(message)
                    .use_markup(false)
                    .revealed(true)
                    .build(),
            );
        }
        if !library && let Some(receipt) = self.receipt.borrow().as_ref() {
            self.page.append(&self.receipt_row(receipt));
        }
        if section == HomeSection::Library {
            self.pending_add.set(false);
            self.library_offer();
        } else {
            let actions = gio::SimpleActionGroup::new();
            self.page.insert_action_group("home", Some(&actions));
            if let Some(output) = &self.output_reports.borrow()[slot(section)] {
                self.page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                self.report(&self.page, &actions, output, true);
            }
            self.document_section(model, &actions);
            if let Some(report) = &self.reports.borrow()[slot(section)] {
                self.page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                self.report(&self.page, &actions, report, false);
            }
        }
        if had_focus && GtkWindowExt::focus(&self.window).is_none() {
            self.page.child_focus(gtk::DirectionType::TabForward);
        }
    }

    /// The window's menu: the Library's own commands while it shows, then Ibis's.
    fn draw_menu(self: &Rc<Self>) {
        let menu = gio::Menu::new();
        if self.section.get() == HomeSection::Library {
            self.library_menu(&menu);
        } else {
            let actions = gio::SimpleActionGroup::new();
            if let Some((source, style)) = self.document_share() {
                self.action(&actions, "share", move |home| home.share_card(source.clone(), style));
                menu.append(Some(&word("home-share-action")), Some("doc.share"));
            }
            if let Some(check) = self.document_check() {
                menu.append(Some(&check.label), Some("doc.check"));
                self.action(&actions, "check", move |home| {
                    home.activate_home_action(check.clone(), None)
                });
            }
            self.menu.insert_action_group("doc", Some(&actions));
        }
        let app = gio::Menu::new();
        for (id, action) in [
            ("shortcuts-command-settings", "app.settings"),
            ("picker-keyboard-help", "app.shortcuts"),
            ("onboarding-title", "app.welcome"),
            ("demo-title", "app.demo"),
            ("settings-about", "app.about"),
        ] {
            app.append(Some(&word(id)), Some(action));
        }
        menu.append_section(None, &app);
        library::refill(&self.menu, &menu);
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
        button.connect_clicked(move |button| {
            let Some(home) = home.upgrade() else { return };
            if button.is_sensitive() && button.root().is_some() && !home.defer_details(button) {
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
        prefix: &str,
        exports: &[HomeExport],
        export: impl Fn(&Rc<Self>, &HomeExport) + Clone + 'static,
    ) -> gtk::MenuButton {
        let menu = gio::Menu::new();
        Self::append_exports(&menu, exports, prefix, |name, choice| {
            let (export, choice) = (export.clone(), choice.clone());
            self.action(actions, name, move |home| export(home, &choice));
        });
        library::spoken(
            gtk::MenuButton::builder()
                .label(word("home-export-references"))
                .menu_model(&menu)
                .valign(gtk::Align::Center)
                .build(),
        )
    }

    fn document_list(self: &Rc<Self>, model: &HomeModel) {
        let documents = adw::PreferencesGroup::builder()
            .title(word("home-documents"))
            .description(word("home-drop-document"))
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
        let choose = button(&word("home-choose-document"), false);
        choose.set_halign(gtk::Align::Start);
        choose.set_margin_top(design::GAP_RELATED);
        self.on_click(&choose, |home| home.choose_document());
        documents.add(&choose);
        self.page.append(&documents);
    }

    fn document_section(self: &Rc<Self>, model: &HomeModel, actions: &gio::SimpleActionGroup) {
        if !self.draft.borrow().is_empty() {
            let share = button(&word("home-current-draft"), false);
            share.set_tooltip_text(Some(&word("home-share-pack")));
            share.set_halign(gtk::Align::Start);
            self.on_click(&share, |home| {
                let items = home.draft.borrow().clone();
                home.share_card(HomePackSource::Draft { items }, None);
            });
            self.page.append(&share);
        } else if self.document.borrow().is_none() {
            let choose = button(&word("home-choose-references"), false);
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
                // What only finds the file sits on its own row. The line below is for the work on it.
                let icon = match action.target {
                    HomeTarget::OpenDocument { .. } => "document-edit-symbolic",
                    HomeTarget::Reveal { .. } => "folder-open-symbolic",
                    _ => {
                        line.append(&self.home_action(action, None));
                        continue;
                    }
                };
                let control = gtk::Button::builder()
                    .icon_name(icon)
                    .tooltip_text(&action.label)
                    .valign(gtk::Align::Center)
                    .css_classes(["flat"])
                    .build();
                control.update_property(&[
                    gtk::accessible::Property::Label(&action.label),
                    gtk::accessible::Property::Description(&action.help),
                ]);
                let action = action.clone();
                self.on_click(&control, move |home| home.activate_home_action(action.clone(), None));
                row.add_suffix(&control);
            }
            let reports = self.reports.borrow();
            let tools = reports[slot(HomeSection::ThisDocument)]
                .as_ref()
                .and_then(|report| report.tools.as_deref())
                .filter(|tools| tools.path == document.path);
            if let Some(tools) = tools {
                if let Some(source) = tools.pack.clone() {
                    let share = button(&word("home-share-pack"), false);
                    self.on_click(&share, move |home| {
                        home.share_card(source.clone(), Some(HomeSection::ThisDocument))
                    });
                    line.append(&share);
                }
                row.set_subtitle(&tools.summary);
                self.document_tools(model, actions, &group, &line, tools);
            }
            self.page.append(&line);
        } else {
            self.document_list(model);
        }
    }

    fn document_share(&self) -> Option<(HomePackSource, Option<HomeSection>)> {
        if let Some(document) = self.document.borrow().as_ref() {
            let reports = self.reports.borrow();
            let tools = reports[slot(HomeSection::ThisDocument)].as_ref()?.tools.as_deref()?;
            let pack = tools.pack.clone().filter(|_| tools.path == document.path)?;
            Some((pack, Some(HomeSection::ThisDocument)))
        } else {
            let items = self.draft.borrow().clone();
            (!items.is_empty()).then_some((HomePackSource::Draft { items }, None))
        }
    }

    fn receipt_row(self: &Rc<Self>, receipt: &Receipt) -> gtk::Widget {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&format!("{} {}", word("home-applied"), receipt.text)).as_str())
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
            .label(word("picker-undo"))
            .valign(gtk::Align::Center)
            .build();
        undo.set_sensitive(!self.busy.get());
        self.on_click(&undo, |home| home.undo_receipt());
        row.add_suffix(&undo);
        let close = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .valign(gtk::Align::Center)
            .tooltip_text(word("picker-native-notice-dismiss"))
            .css_classes(["flat"])
            .build();
        close.update_property(&[gtk::accessible::Property::Label(&word("picker-native-notice-dismiss"))]);
        self.on_click(&close, |home| {
            home.receipt.take();
            home.render();
        });
        row.add_suffix(&close);
        let group = adw::PreferencesGroup::new();
        group.add(&row);
        group.upcast()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn a_quote_needs_one_click_on_the_current_button() {
        adw::init().unwrap();
        let bar = QuoteBar::default();
        let opened = Rc::new(RefCell::new(Vec::new()));
        let show = |id: &str| {
            let seen = opened.clone();
            bar.show(id.to_owned(), "Read quotation", move |id| seen.borrow_mut().push(id));
            bar.slot.child().and_downcast::<gtk::Button>().unwrap()
        };
        let replaced = show("first");
        let current = show("second");
        assert_eq!(current.label().as_deref(), Some("Read quotation"));
        assert!(current.is_focusable() && current.action_name().is_none());
        replaced.emit_clicked();
        assert!(opened.borrow().is_empty());
        current.emit_clicked();
        current.emit_clicked();
        assert!(bar.slot.child().is_none());
        let withdrawn = show("third");
        bar.clear();
        withdrawn.emit_clicked();
        assert!(!bar.slot.get_visible());
        assert_eq!(opened.borrow().as_slice(), ["second"]);
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn sheet_errors_keep_the_title_and_the_whole_message() {
        adw::init().unwrap();
        let dialog = adw::Dialog::builder().title("Add references").build();
        let view = adw::ToolbarView::new();
        let error = sheet_body(&view, &adw::PreferencesPage::new());
        dialog.set_child(Some(&view));
        let message = "The entry on line 24 is never closed. ".repeat(5);
        sheet_problem(&error, &message);
        let shown = view
            .content()
            .unwrap()
            .first_child()
            .and_downcast::<gtk::Label>()
            .unwrap();
        assert_eq!(dialog.title(), "Add references");
        assert!(shown.wraps() && shown.get_visible());
        assert_eq!(shown.label(), message);
    }

    pub(super) fn new_home(id: &str) -> (adw::Application, Rc<Home>) {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id(id)
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let home = IbisWindow::new(
            &app,
            Hooks {
                preview_reference: Box::new(|_, _| unreachable!()),
                open_picker: Box::new(|| unreachable!()),
                look_up: Box::new(|_, _| unreachable!()),
                use_library: Box::new(|_| unreachable!()),
                choose_library: Box::new(|_| unreachable!()),
            },
            &QuoteBar::default(),
        )
        .0;
        (app, home)
    }

    fn test_home(id: &str) -> (adw::Application, Rc<Home>) {
        let (app, home) = new_home(id);
        home.model.replace(Some(ibis_engine::home::model(
            ibis_core::contract::home::HomeReadRequest {
                language: ibis_engine::catalogue::language(),
            },
        )));
        home.window.present();
        (app, home)
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn typed_words_in_a_form_hold_quit_until_it_is_cancelled() {
        let (_app, home) = test_home("org.ibiscite.Test.FormHoldsQuit");
        let until = |done: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !done() {
                assert!(std::time::Instant::now() < deadline, "the window did not follow");
                glib::MainContext::default().iteration(false);
            }
        };
        let words = || home.window.visible_dialog().unwrap();
        home.new_reference();
        until(&|| home.window.visible_dialog().is_some());
        assert!(!crate::forms::hold(), "an untouched form holds nothing back");
        let entry = |from: &adw::Dialog| {
            fn find(widget: gtk::Widget) -> Option<adw::EntryRow> {
                if let Ok(row) = widget.clone().downcast::<adw::EntryRow>() {
                    return Some(row);
                }
                let children = std::iter::successors(widget.first_child(), gtk::Widget::next_sibling);
                children.into_iter().find_map(find)
            }
            find(from.clone().upcast()).unwrap()
        };
        entry(&words()).set_text("Invented Tides");
        assert!(crate::forms::hold());
        home.window.close();
        assert!(home.window.is_visible(), "closing the window keeps the words too");
        assert_eq!(entry(&words()).text(), "Invented Tides");
        words().force_close();
        until(&|| home.window.visible_dialog().is_none());
        assert!(!crate::forms::hold());
        home.intake_dialog();
        let input = || GtkWindowExt::focus(&home.window).and_downcast::<gtk::TextView>();
        until(&|| input().is_some());
        assert!(!crate::forms::hold());
        let input = input().unwrap();
        input.buffer().set_text("10.5555/tides");
        assert!(crate::forms::hold());
        words().force_close();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn library_edit_keys_follow_remaps_and_leave_text_alone() {
        use ibis_core::destination::System;
        let (_app, home) = test_home("org.ibiscite.Test.LibraryKeys");
        home.section.set(HomeSection::Library);
        // These three currently have fixed defaults. Exercise the shell with
        // different chords supplied on the same Settings wire.
        let defaults = ibis_engine::keys::home_shortcuts(&Default::default(), System::Linux);
        let mut remapped = defaults.clone();
        for row in &mut remapped {
            if matches!(
                row.command,
                HomeCommand::SelectAll | HomeCommand::PasteReferences | HomeCommand::UndoChange
            ) {
                row.keys[0]
                    .modifiers
                    .push(ibis_core::contract::picker::KeyModifier::Alt);
            }
        }
        crate::keys::set_home(&remapped);
        let pressed = |key: gdk::Key, modifiers: gdk::ModifierType| {
            home.window
                .observe_controllers()
                .iter::<glib::Object>()
                .filter_map(|c| c.ok()?.downcast::<gtk::EventControllerKey>().ok())
                .any(|controller| controller.emit_by_name::<bool>("key-pressed", &[&key, &0u32, &modifiers]))
        };
        let control = gdk::ModifierType::CONTROL_MASK;
        let changed = control | gdk::ModifierType::ALT_MASK;
        let entry = gtk::Entry::new();
        home.page.append(&entry);
        for key in [gdk::Key::a, gdk::Key::z, gdk::Key::v] {
            entry.grab_focus();
            assert!(!pressed(key, changed));
            GtkWindowExt::set_focus(&home.window, None::<&gtk::Widget>);
            assert!(!pressed(key, control));
            assert!(pressed(key, changed));
        }
        crate::keys::set_home(&defaults);
        home.window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn a_picker_check_waits_for_the_overview_after_another_job() {
        let (app, home) = test_home("org.ibiscite.Test.PendingCheck");
        let picker = adw::ApplicationWindow::builder().application(&app).build();
        let window = IbisWindow(home.clone());
        home.section.set(HomeSection::Library);
        home.busy.set(true);
        window.check_library_from_picker(&picker);
        home.end(HomeSection::ThisDocument);
        assert!(home.busy.get() && home.library.reading.get());
        assert_eq!(
            home.pending_picker_check.get(),
            Some(home.library.source_generation.get())
        );

        // Supply the read's answer before the main loop can contact the engine.
        home.generation.set(home.generation.get() + 1);
        home.library.reading.set(false);
        home.overview.replace(Some(
            serde_json::from_value(serde_json::json!({
                "name": "Lanterns", "kind": "File", "references": "12 references",
                "checked": "Never", "rows_changed": true, "basis": {"library": "0".repeat(64)},
                "actions": [{"target": {"command": "library-report", "offer": {"revision": 1, "number": 0}}, "label_id": "home-check-library",
                             "label": "Check Library", "help": "Check identifiers"}]
            }))
            .unwrap(),
        ));
        home.end(HomeSection::Library);
        assert!(home.pending_picker_check.get().is_none());
        assert!(home.busy.get() && home.overview_stale.get(), "the check started");
        home.window.close();
        picker.destroy();
        home.window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn a_refused_share_is_told_each_time_and_a_written_file_keeps_its_receipt() {
        let (_app, home) = test_home("org.ibiscite.Test.Receipts");
        home.section.set(HomeSection::Library);
        let answer = |status: &str, result: Option<HomeResult>| HomeJobState {
            id: 1,
            running: false,
            cancellable: false,
            status: status.into(),
            opened_document: None,
            result,
        };
        for time in ["first", "second"] {
            let work = HomeWork::ShareCard {
                source: HomePackSource::Selection { items: vec![] },
                way: None,
                style: None,
            };
            home.complete(answer("“Lanterns” changed", None), work, HomeSection::Library);
            assert!(home.warning.borrow().is_some(), "the {time} press got no answer");
            home.toast.dismiss_all();
            assert!(home.warning.borrow().is_none());
        }

        // The choice of library changes while a file is written. The file stays.
        home.messages.borrow_mut()[slot(HomeSection::Library)] = None;
        home.render();
        home.library.basis.replace(Some(HomeBasis {
            library: ibis_core::contract::Fingerprint::of_bytes(b"first"),
            check: None,
        }));
        let report = serde_json::from_value(serde_json::json!({
            "message": "Saved", "findings": [{"kind": "citation", "text": "No year", "place": null, "action": null}],
            "files": [], "saved": "/invented/marsh.bib",
        }))
        .unwrap();
        let export = HomeWork::ExportReferences {
            view: None,
            items: vec![],
            format: ibis_core::contract::home::HomeExportFormat::Bibtex,
            destination: "/invented/marsh.bib".into(),
            style: None,
            replace: false,
        };
        home.complete(
            answer("Done.", Some(HomeResult::Report { report })),
            export,
            HomeSection::Library,
        );
        home.forget_library();
        home.render();
        assert!(home.warning.borrow().is_some(), "the receipt went with the library");
        home.toast_message("Another", None, 0);
        home.forget_library();
        assert!(home.warning.borrow().is_none());
        home.window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn a_saved_document_keeps_its_list_until_the_newer_one_is_there() {
        let (_app, home) = test_home("org.ibiscite.Test.SavedDocument");
        let (path, index) = ("/invented/Marsh.md", slot(HomeSection::ThisDocument));
        let report = |message: &str, lines: &[&str]| -> HomeReport {
            let findings: Vec<_> = lines
                .iter()
                .map(|line| serde_json::json!({"kind": "citation", "text": line, "place": null, "action": null}))
                .collect();
            let evidence: Vec<_> = lines
                .iter()
                .map(|_| serde_json::json!({"primary": {"kind": "recheck", "label": "Check Again"}}))
                .collect();
            serde_json::from_value(serde_json::json!({
                "message": message, "findings": findings, "files": [], "saved": null,
                "tools": {"path": path, "summary": "", "items": [], "exports": [],
                          "basis": {"library": "0".repeat(64), "check": 1},
                          "review": {"primary": {"kind": "recheck", "label": "Check Again"}, "evidence": evidence}},
            }))
            .unwrap()
        };
        home.section.set(HomeSection::ThisDocument);
        home.reports.borrow_mut()[index] = Some(report("Two", &["First lantern", "Second lantern"]));
        home.evidence.set(Some(1));
        home.render();

        // Another document's save changes nothing.
        home.saved_document.replace(Some("/invented/Dunes.md".into()));
        home.read_saved_document();
        assert!(!home.busy.get());

        // What was said about a switch or a written file outlives the reading that follows by itself.
        home.messages.borrow_mut()[index] = Some("Switched".into());
        home.output_reports.borrow_mut()[index] = Some(report("Saved", &[]));
        home.saved_document.replace(Some(path.into()));
        home.read_saved_document();
        assert!(home.busy.get() && home.reports.borrow()[index].is_some());
        assert_eq!(home.messages.borrow()[index].as_deref(), Some("Switched"));
        assert!(home.output_reports.borrow()[index].is_some());
        // Supply the answer before the main loop can contact the engine.
        home.generation.set(home.generation.get() + 1);
        home.library.reading.set(false);
        let answer = |report: Option<HomeReport>| HomeJobState {
            id: 1,
            running: false,
            cancellable: false,
            status: "Can't read Marsh.md".into(),
            opened_document: None,
            result: report.map(|report| HomeResult::Report { report }),
        };
        let work = || HomeWork::CheckDocumentLocal { path: path.into() };
        home.complete(answer(None), work(), HomeSection::ThisDocument);
        assert!(home.reports.borrow()[index].is_some(), "a failed read keeps the list");
        assert!(home.messages.borrow()[index].is_some());
        // The next reading takes that message away again.
        home.saved_document.replace(Some(path.into()));
        home.read_saved_document();
        assert!(home.busy.get() && home.messages.borrow()[index].is_none());
        home.generation.set(home.generation.get() + 1);
        home.library.reading.set(false);
        home.complete(
            answer(Some(report("One", &["Second lantern"]))),
            work(),
            HomeSection::ThisDocument,
        );
        assert_eq!(home.evidence.get(), Some(0), "the chosen line stays chosen");
        assert!(row_titled(home.page.upcast_ref(), "Second lantern").is_some());
        assert!(row_titled(home.page.upcast_ref(), "First lantern").is_none());
        assert!(!home.refreshing.get() && !home.busy.get());
        home.window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn the_library_keeps_typed_words_and_its_buttons_stay_in_place() {
        let (app, home) = test_home("org.ibiscite.Test.Library");
        assert!(gtk::test_accessible_has_property(
            &home.details,
            gtk::AccessibleProperty::Label
        ));
        home.toast_message("Invented missing PDF", None, 0);
        home.say("Copied", None);
        assert!(home.warning.borrow().is_none());
        assert!(
            home.clearance
                .widgets()
                .iter()
                .any(|w| w.parent().as_ref() == Some(home.toast.upcast_ref::<gtk::Widget>()))
        );
        // Typed words are the search at once: a list drawn right after a key must not bring back the words from before.
        home.busy.set(true);
        assert_eq!(home.library_words_typed("DNA"), "DNA");
        home.new_reference();
        let form = home.window.visible_dialog().unwrap();
        assert!(form.is_sensitive());
        home.library.reading.set(true);
        use ibis_core::contract::home::{HomeLibraryChange, RecordDraft, RecordValue};
        let change = HomeLibraryChange::Save {
            library: None,
            draft: RecordDraft {
                item_type: "book".into(),
                people: vec![],
                values: vec![RecordValue {
                    id: "title".into(),
                    value: "Invented reference".into(),
                }],
            },
        };
        home.save_from(form.clone(), gtk::Label::new(None), HomeWork::LibraryChange { change });
        home.after_reading(|| Box::new(|_| {}));
        home.window.close();
        assert!(home.window.is_visible());
        assert!(home.library.saving.borrow().is_none());
        let (_, _, work) = home.library.saves.borrow_mut().pop_front().unwrap();
        assert!(
            matches!(work, HomeWork::LibraryChange { change: HomeLibraryChange::Save { draft, .. } } if draft.values[0].value == "Invented reference")
        );
        home.next.take();
        // A whole-list export left waiting for a read must not follow an identical query to another library.
        let export = HomeWork::ExportReferences {
            view: Some(Default::default()),
            items: vec![],
            format: ibis_core::contract::home::HomeExportFormat::Bibtex,
            destination: "invented.bib".into(),
            style: None,
            replace: false,
        };
        let basis = |library: &[u8]| HomeBasis {
            library: ibis_core::contract::Fingerprint::of_bytes(library),
            check: None,
        };
        home.library.basis.replace(Some(basis(b"first")));
        home.run_in(export, HomeSection::Library);
        home.forget_library();
        home.library.basis.replace(Some(basis(b"second")));
        // Still reading: it waits again, and still names the page it was pressed on.
        home.next.take().unwrap()(&home);
        assert!(home.next.take().is_some());
        home.library.reading.set(false);
        form.force_close();
        home.busy.set(false);
        for section in SECTIONS {
            home.section.set(section);
            home.render();
            let buttons: [&gtk::Widget; 4] = [
                home.choose.upcast_ref(),
                home.cite.upcast_ref(),
                home.details.upcast_ref(),
                home.menu.upcast_ref(),
            ];
            // Documents has no use for the Library's own.
            let library = section == HomeSection::Library;
            assert_eq!(
                buttons.map(|button| button.is_visible()),
                [true, library, library, true]
            );
            assert!(!home.details.is_sensitive());
        }
        // A close hands back the same window exactly once.
        let picker = adw::ApplicationWindow::builder().application(&app).build();
        let library = IbisWindow(home.clone());
        library.check_library_from_picker(&picker);
        home.window.close();
        assert!(picker.is_visible());
        assert!(!library.return_from_library_check(None));
        picker.destroy();
        home.window.destroy();
    }

    #[test]
    fn export_menu_preserves_the_engine_order_and_save_details() {
        let mut exports = ibis_engine::home::model(ibis_core::contract::home::HomeReadRequest {
            language: ibis_engine::catalogue::language(),
        })
        .exports;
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

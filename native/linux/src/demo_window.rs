//! The Demo's window: pretend documents the real picker cites into, a tour
//! beside them, and the same scenes as a full-screen talk. The engine owns
//! every word, the tabs, the tour and the talk's order (ibis_engine::demo);
//! demo.rs starts this process on a settings folder of its own.
use crate::{
    application, design, desktop_focus,
    engine::{Process, Stream},
    keys,
    picker::PickerApplication,
    word, word_with,
};
use adw::prelude::*;
use gtk::{gdk, gio, glib, pango};
use ibis_core::contract::{
    events::Event,
    home::{
        HomeCitation, HomeJobState, HomePackSource, HomeReport, HomeResult, HomeShare, HomeShareAs, HomeShareChoice,
        HomeWork,
    },
    picker::PickerState,
};
use ibis_core::destination::System;
use ibis_engine::demo::{
    self, Demo, DemoEvent, DemoExplainer, DemoExplainerKind, DemoRole, DemoTab, DemoTabId, DemoTalkStop,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    io::{BufRead, Write},
    path::PathBuf,
    process::ExitCode,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub const FLAG: &str = "--demo";
pub const IN_FRONT: &str = "in-front";
pub const BEHIND: &str = "behind";
pub const LIBRARY: &str = "library";

/// A comfortable page, its tour beside it, and the talk's larger text.
const WIDTH: i32 = 1000;
const HEIGHT: i32 = 700;
const PAGE: i32 = 640;
const PRESENTED_PAGE: i32 = 1100;

static DEMO: AtomicBool = AtomicBool::new(false);
thread_local! {
    static CURRENT: RefCell<Option<Rc<DemoWindow>>> = const { RefCell::new(None) };
}

/// Whether this process is the Demo rather than the person's Ibis.
pub fn is_demo() -> bool {
    DEMO.load(Ordering::Relaxed)
}

pub fn current() -> Option<Rc<DemoWindow>> {
    is_demo().then(|| CURRENT.with_borrow(Clone::clone)).flatten()
}

/// One line to the Ibis that started this Demo.
fn say(line: &str) {
    let mut output = std::io::stdout().lock();
    let _ = writeln!(output, "{line}").and_then(|()| output.flush());
}

pub fn run(shortcut: &str) -> ExitCode {
    DEMO.store(true, Ordering::Relaxed);
    let (app, picker) = crate::application(gio::ApplicationFlags::NON_UNIQUE);
    let shortcut = (!shortcut.is_empty()).then(|| shortcut.to_owned());
    app.connect_activate(move |app: &application::Application| {
        if current().is_none() {
            let window = DemoWindow::new(app.upcast_ref(), Rc::clone(&picker), shortcut.clone());
            CURRENT.set(Some(Rc::clone(&window)));
            window.listen();
            window.window.present();
        }
    });
    app.run_with_args(&["ibis-gtk"]).into()
}

/// What the open picker shows, for the tour's ticks.
#[derive(Default)]
struct Cited {
    entry: Option<String>,
    references: usize,
    locator: bool,
    format: Option<String>,
}

pub struct DemoWindow {
    app: adw::Application,
    picker: Rc<PickerApplication>,
    demo: Demo,
    shortcut: Option<String>,
    folder: PathBuf,
    window: adw::ApplicationWindow,
    view: adw::ToolbarView,
    split: adw::OverlaySplitView,
    toasts: adw::ToastOverlay,
    stage: adw::Bin,
    scenes: gtk::DropDown,
    /// The scene's own buttons: above the document, and under the talk's stage.
    above: gtk::Box,
    under: gtk::Box,
    footer: gtk::Box,
    progress: gtk::ProgressBar,
    back: gtk::Button,
    forward: gtk::Button,
    buffers: Vec<(DemoTabId, gtk::TextBuffer)>,
    editor: RefCell<Option<gtk::TextView>>,
    selected: Cell<DemoTabId>,
    /// The tab the open picker cites into.
    target: Cell<DemoTabId>,
    /// The text size to go back to after the talk.
    dpi: Cell<Option<i32>>,
    /// The talk's stop while presenting.
    stop: Cell<Option<usize>>,
    turns: Cell<usize>,
    working: Cell<bool>,
    /// Rises when a scene starts over, so a late answer is dropped.
    revision: Cell<u64>,
    /// Each draft's citations, by its file name.
    citations: RefCell<BTreeMap<String, Vec<HomeCitation>>>,
    report: RefCell<Option<HomeReport>>,
    pack: RefCell<Option<HomeShare>>,
    cited: RefCell<Cited>,
    done: RefCell<BTreeSet<DemoEvent>>,
    marks: OnceCell<Vec<(DemoEvent, gtk::Image, adw::ActionRow)>>,
    tour_progress: gtk::Label,
    tour_done: gtk::Label,
    notes: OnceCell<(gtk::Window, gtk::Label, gtk::Label)>,
}

fn label(content: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .label(content)
        .wrap(true)
        .natural_wrap_mode(gtk::NaturalWrapMode::None)
        .xalign(0.)
        .css_classes(classes)
        .build()
}

fn column(gap: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, gap)
}

fn row(gap: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, gap)
}

fn picture(name: &str, size: i32, classes: &[&str]) -> gtk::Image {
    gtk::Image::builder()
        .icon_name(name)
        .pixel_size(size)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .css_classes(classes)
        .build()
}

fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn clamp(child: &impl IsA<gtk::Widget>, width: i32) -> adw::Clamp {
    adw::Clamp::builder()
        .maximum_size(width)
        .tightening_threshold(width)
        .child(child)
        .margin_start(design::GAP_PAGE)
        .margin_end(design::GAP_PAGE)
        .build()
}

/// A document as a card: a bar that names it, then what it holds.
fn card(name: &str, icon: &str, trailing: Option<&gtk::Widget>, content: &impl IsA<gtk::Widget>) -> gtk::Box {
    let bar = row(design::GAP_GROUP);
    bar.add_css_class("ibis-document-bar");
    bar.append(&picture(icon, design::ICON_LEAD, &[]));
    let title = label(name, &[]);
    title.set_hexpand(true);
    bar.append(&title);
    if let Some(trailing) = trailing {
        bar.append(trailing);
    }
    let card = column(0);
    card.add_css_class("card");
    card.set_overflow(gtk::Overflow::Hidden);
    card.append(&bar);
    card.append(content);
    card
}

fn heading(title: &str, line: &str, large: bool) -> gtk::Box {
    let content = column(design::GAP_GROUP);
    let title = label(title, &[if large { "title-1" } else { "title-2" }]);
    let line = label(line, &["dim-label"]);
    for label in [&title, &line] {
        label.set_xalign(0.5);
        label.set_justify(gtk::Justification::Center);
        content.append(label);
    }
    content
}

fn tab_icon(id: DemoTabId) -> &'static str {
    match id {
        DemoTabId::Latex => "text-x-generic-symbolic",
        DemoTabId::Markdown => "document-edit-symbolic",
        DemoTabId::Word => "x-office-document-symbolic",
        DemoTabId::Check => "object-select-symbolic",
        DemoTabId::Share => "emblem-shared-symbolic",
        DemoTabId::Ai => "system-users-symbolic",
    }
}

fn explainer_icon(kind: DemoExplainerKind) -> &'static str {
    match kind {
        DemoExplainerKind::Library => "system-file-manager-symbolic",
        DemoExplainerKind::Ibis => crate::icons::SYMBOLIC_NAME,
        DemoExplainerKind::Editors => "document-edit-symbolic",
        DemoExplainerKind::AiApp => "system-users-symbolic",
        DemoExplainerKind::Offline => "computer-symbolic",
        DemoExplainerKind::Online => "network-workgroup-symbolic",
        DemoExplainerKind::Shortcut => "input-keyboard-symbolic",
        DemoExplainerKind::Pane => "open-menu-symbolic",
    }
}

/// The emphasis of a formatted citation as Pango markup; every other tag goes.
fn emphasis(html: &str) -> Option<String> {
    let mut markup = String::new();
    let mut rest = html;
    while let Some((before, tagged)) = rest.split_once('<') {
        markup.push_str(before);
        let (tag, after) = tagged.split_once('>')?;
        let (slash, name) = tag.strip_prefix('/').map_or(("", tag), |name| ("/", name));
        match name.split(' ').next() {
            Some("i" | "em") => markup.push_str(&format!("<{slash}i>")),
            Some("b" | "strong") => markup.push_str(&format!("<{slash}b>")),
            _ => {}
        }
        rest = after;
    }
    markup.push_str(rest);
    let markup = markup.trim().to_owned();
    pango::parse_markup(&markup, '\0').is_ok().then_some(markup)
}

/// A draft with each citation's key tinted: gray until a check, then
/// green for one the library has and orange for one it lacks.
fn tinted(draft: &str, citations: &[HomeCitation], checked: bool) -> String {
    let mut markup = glib::markup_escape_text(draft.trim_end()).to_string();
    for citation in citations {
        let color = match (checked, citation.works.is_empty()) {
            (false, _) => "#9a9996",
            (true, false) => "#2ec27e",
            (true, true) => "#ff7800",
        };
        for key in citation.text.split("; ").filter(|key| !key.is_empty()) {
            let key = glib::markup_escape_text(key);
            markup = markup.replacen(
                key.as_str(),
                &format!("<span background=\"{color}\" bgalpha=\"30%\">{key}</span>"),
                1,
            );
        }
    }
    markup
}

/// Runs one Home job of the Demo's own engine to its end.
async fn home_job(work: HomeWork) -> Option<HomeJobState> {
    let started = gio::spawn_blocking(move || {
        let (process, mut stream) = Process::start()?;
        let job = stream.home_start(None, work)?;
        Ok::<(Process, Stream, HomeJobState), std::io::Error>((process, stream, job))
    });
    let (_process, mut stream, mut job) = started.await.ok()?.ok()?;
    while job.running {
        for notice in stream.changes.as_mut()?.recv().await? {
            match notice {
                Event::Job { job: state } if state.id == job.id => job = std::sync::Arc::unwrap_or_clone(state),
                _ => {}
            }
        }
    }
    Some(job)
}

impl DemoWindow {
    fn new(app: &adw::Application, picker: Rc<PickerApplication>, shortcut: Option<String>) -> Rc<Self> {
        let demo = demo::demo(System::Linux);
        let buffers = demo
            .tabs
            .iter()
            .filter(|tab| tab.app.is_some())
            .map(|tab| (tab.id, gtk::TextBuffer::new(None)))
            .collect();
        let names: Vec<String> = demo.tabs.iter().map(|tab| word(tab.title)).collect();
        let scenes = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        scenes.set_tooltip_text(Some(&word(demo.scene)));
        scenes.update_property(&[gtk::accessible::Property::Label(&word(demo.scene))]);
        let header = adw::HeaderBar::builder().title_widget(&scenes).build();
        let menu = gio::Menu::new();
        let library = gio::Menu::new();
        library.append(Some(&word(demo.library)), Some("demo.samples"));
        library.append(Some(&word(demo.choose_library_copy)), Some("demo.import"));
        menu.append_section(None, &library);
        let end = gio::Menu::new();
        end.append(Some(&word(demo.reset)), Some("demo.reset"));
        end.append(Some(&word(demo.end)), Some("window.close"));
        menu.append_section(None, &end);
        header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .menu_model(&menu)
                .primary(true)
                .tooltip_text(word("picker-native-main-menu"))
                .build(),
        );
        let present = gtk::Button::builder()
            .label(word(demo.present))
            .action_name("demo.present")
            .build();
        header.pack_end(&present);
        let above = row(design::GAP_RELATED);
        header.pack_start(&above);

        let stage = adw::Bin::builder().hexpand(true).vexpand(true).build();
        let step = |icon: &str, label: &str, action: &str| {
            gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(word(label))
                .action_name(action)
                .css_classes(["circular"])
                .build()
        };
        let back = step("go-previous-symbolic", demo.previous_scene, "demo.back");
        let forward = step("go-next-symbolic", demo.next_scene, "demo.forward");
        let under = row(design::GAP_RELATED);
        let controls = row(design::GAP_GROUP);
        controls.set_halign(gtk::Align::Center);
        controls.append(&back);
        controls.append(&under);
        controls.append(&step(
            "document-properties-symbolic",
            demo.presenter_notes,
            "demo.notes",
        ));
        controls.append(&step("view-restore-symbolic", demo.end_presentation, "demo.present"));
        controls.append(&forward);
        let progress = gtk::ProgressBar::builder()
            .halign(gtk::Align::Center)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        progress.set_size_request(PAGE / 2, -1);
        let footer = column(design::GAP_GROUP);
        footer.set_margin_bottom(design::GAP_PAGE);
        footer.set_margin_top(design::GAP_GROUP);
        footer.append(&controls);
        footer.append(&progress);
        footer.set_visible(false);
        let content = column(0);
        content.append(&stage);
        content.append(&footer);

        let split = adw::OverlaySplitView::builder()
            .sidebar_position(gtk::PackType::End)
            .max_sidebar_width(360.)
            .min_sidebar_width(300.)
            .content(&content)
            .build();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&split));
        let view = adw::ToolbarView::builder().content(&toasts).build();
        view.add_top_bar(&header);
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(word(demo.title))
            .default_width(WIDTH)
            .default_height(HEIGHT)
            .width_request(360)
            .height_request(320)
            .content(&view)
            .build();
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            760.,
            adw::LengthUnit::Sp,
        ));
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(narrow);

        let this = Rc::new(Self {
            app: app.clone(),
            picker,
            shortcut,
            folder: std::env::var_os("IBIS_CONFIG_DIR")
                .map(PathBuf::from)
                .unwrap_or_default(),
            window,
            view,
            split,
            toasts,
            stage,
            scenes,
            above,
            under,
            footer,
            progress,
            back,
            forward,
            buffers,
            editor: RefCell::default(),
            selected: Cell::new(demo.tabs[0].id),
            target: Cell::new(demo.tabs[0].id),
            stop: Cell::new(None),
            dpi: Cell::new(None),
            turns: Cell::new(1),
            working: Cell::new(false),
            revision: Cell::new(0),
            citations: RefCell::default(),
            report: RefCell::default(),
            pack: RefCell::default(),
            cited: RefCell::default(),
            done: RefCell::default(),
            marks: OnceCell::new(),
            tour_progress: label("", &["dim-label"]),
            tour_done: label(&word(demo.tour_done), &["dim-label"]),
            notes: OnceCell::new(),
            demo,
        });
        for tab in &this.demo.tabs {
            this.fill(tab);
        }
        this.split.set_sidebar(Some(&this.tour()));
        this.actions();
        this.connect();
        this.show();
        this
    }

    fn tab(&self, id: DemoTabId) -> &DemoTab {
        self.demo
            .tabs
            .iter()
            .find(|tab| tab.id == id)
            .unwrap_or(&self.demo.tabs[0])
    }

    fn actions(self: &Rc<Self>) {
        let actions = gio::SimpleActionGroup::new();
        let add = |name: &str, run: fn(&Rc<Self>)| {
            let action = gio::SimpleAction::new(name, None);
            let owner = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(owner) = owner.upgrade() {
                    run(&owner);
                }
            });
            actions.add_action(&action);
        };
        add("present", |demo| {
            let on = demo.stop.get().is_none();
            demo.go(on.then_some(0));
        });
        add("back", |demo| demo.step(false));
        add("forward", |demo| demo.step(true));
        add("notes", Self::toggle_notes);
        add("reset", Self::reset);
        add("cite", |demo| demo.cite(None));
        add("run", Self::run_scene);
        add("import", Self::import);
        add("samples", |_| say(LIBRARY));
        self.window.insert_action_group("demo", Some(&actions));
    }

    fn connect(self: &Rc<Self>) {
        self.scenes.connect_selected_notify(glib::clone!(
            #[weak(rename_to = demo)]
            self,
            move |scenes| {
                let Some(tab) = demo.demo.tabs.get(scenes.selected() as usize) else {
                    return;
                };
                if tab.id != demo.selected.get() {
                    demo.selected.set(tab.id);
                    demo.show();
                }
            }
        ));
        self.window.connect_close_request(glib::clone!(
            #[weak(rename_to = demo)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_| {
                demo.app.quit();
                glib::Propagation::Proceed
            }
        ));
        // The shortcut belongs to whichever Ibis is in front: say when this one is.
        let front = Rc::new(Cell::new(false));
        self.app.connect_window_added(move |app, window| {
            let front = Rc::clone(&front);
            let app = app.downgrade();
            window.connect_is_active_notify(move |_| {
                let Some(app) = app.upgrade() else { return };
                let now = app.windows().iter().any(|window| window.is_active());
                if front.replace(now) != now {
                    say(if now { IN_FRONT } else { BEHIND });
                }
            });
        });
        // `new` made the window before anyone listened for added ones.
        self.window.set_application(None::<&gtk::Application>);
        self.window.set_application(Some(&self.app));
        // A talk's keys, as slides and clickers use them, before the text sees them.
        let talk = gtk::EventControllerKey::new();
        talk.set_propagation_phase(gtk::PropagationPhase::Capture);
        talk.connect_key_pressed(glib::clone!(
            #[weak(rename_to = demo)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| {
                if demo.stop.get().is_none() || !(modifiers & gtk::accelerator_get_default_mod_mask()).is_empty() {
                    return glib::Propagation::Proceed;
                }
                match key {
                    gdk::Key::Right | gdk::Key::Page_Down | gdk::Key::space => demo.step(true),
                    gdk::Key::Left | gdk::Key::Page_Up => demo.step(false),
                    gdk::Key::Escape => demo.go(None),
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        self.window.add_controller(talk);
        // Leaving full screen by the desktop's own key ends the talk as well.
        self.window.connect_fullscreened_notify(glib::clone!(
            #[weak(rename_to = demo)]
            self,
            move |window| {
                if !window.is_fullscreen() && demo.stop.get().is_some() {
                    demo.go(None);
                }
            }
        ));
    }

    /// What Ibis says over this process's input. Its end is the Demo's end.
    fn listen(self: &Rc<Self>) {
        let (send, mut lines) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    return;
                }
            }
        });
        let demo = Rc::clone(self);
        glib::spawn_future_local(async move {
            while let Some(line) = lines.recv().await {
                match line.split_once(' ').unwrap_or((&line, "")) {
                    ("cite", token) => demo.cite((!token.is_empty()).then_some(token)),
                    ("present", _) => demo.window.present(),
                    ("import-failed", _) => demo.toast(demo.demo.library_import_failed),
                    _ => break,
                }
            }
            demo.window.close();
        });
    }

    fn toast(&self, id: &str) {
        self.toasts.add_toast(adw::Toast::new(&word(id)));
    }

    // The documents

    /// Puts the tab's starting text back, with the cursor at its end.
    fn fill(&self, tab: &DemoTab) {
        if let Some((_, buffer)) = self.buffers.iter().find(|(id, _)| *id == tab.id) {
            buffer.begin_irreversible_action();
            buffer.set_text(&tab.text.map(word).unwrap_or_default());
            buffer.place_cursor(&buffer.end_iter());
            buffer.end_irreversible_action();
        }
    }

    /// The app the picker treats the document as.
    pub fn app(&self) -> Option<desktop_focus::App> {
        let tab = self.tab(self.target.get());
        Some(desktop_focus::App {
            id: tab.app?.to_owned(),
            name: Some(word(tab.title)),
        })
    }

    /// Opens the picker over the document in front.
    fn cite(self: &Rc<Self>, token: Option<&str>) {
        let tab = self.tab(self.selected.get());
        if tab.app.is_none() || self.slide().is_some() {
            return self.window.present();
        }
        self.target.set(tab.id);
        self.cited.take();
        self.picker.show(&self.app, None, token, false);
    }

    /// Takes a granted citation at the cursor, as a paste into that app would.
    pub fn insert(self: &Rc<Self>, citation: &str, html: Option<&str>) {
        let id = self.target.get();
        let Some((_, buffer)) = self.buffers.iter().find(|(tab, _)| *tab == id) else {
            return;
        };
        let cited = self.cited.take();
        let entry = cited.entry.as_deref() == Some(citation);
        buffer.begin_user_action();
        buffer.delete_selection(true, true);
        let mut at = buffer.iter_at_mark(&buffer.get_insert());
        let mut before = at;
        let last = before.backward_char().then(|| before.char());
        buffer.insert(&mut at, demo::separator(last, entry));
        let start = buffer.create_mark(None, &at, true);
        match html.filter(|_| id == DemoTabId::Word).and_then(emphasis) {
            Some(markup) => buffer.insert_markup(&mut at, &markup),
            None => buffer.insert(&mut at, citation),
        }
        buffer.end_user_action();
        buffer.place_cursor(&at);
        if entry {
            self.record(DemoEvent::Bibliography);
        } else {
            self.record(DemoEvent::Cite);
            if cited.references > 1 {
                self.record(DemoEvent::Add);
            }
            if cited.locator {
                self.record(DemoEvent::Locator);
            }
        }
        if self.selected.get() != id {
            self.selected.set(id);
            self.show();
        }
        self.window.present();
        if let Some(editor) = self.editor.borrow().as_ref() {
            editor.grab_focus();
            editor.scroll_mark_onscreen(&buffer.get_insert());
        }
        if self.stop.get().is_some() {
            Self::flash(buffer, &start);
        }
        buffer.delete_mark(&start);
    }

    /// Shows an audience where the citation landed.
    fn flash(buffer: &gtk::TextBuffer, start: &gtk::TextMark) {
        let accent = adw::StyleManager::default().accent_color_rgba();
        let tag = gtk::TextTag::builder().background_rgba(&accent.with_alpha(0.3)).build();
        buffer.tag_table().add(&tag);
        buffer.apply_tag(
            &tag,
            &buffer.iter_at_mark(start),
            &buffer.iter_at_mark(&buffer.get_insert()),
        );
        let buffer = buffer.clone();
        glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            buffer.tag_table().remove(&tag);
        });
    }

    // The tour

    pub fn observe(&self, state: &PickerState) {
        if state.palette.is_some() {
            self.record(DemoEvent::Commands);
        }
        let changed = {
            let mut cited = self.cited.borrow_mut();
            let before = cited.format.clone();
            *cited = Cited {
                entry: (state.screen.preview.as_ref())
                    .and_then(|preview| preview.entry.as_ref())
                    .map(|entry| entry.text.clone()),
                references: state.citation.len(),
                locator: state.citation.iter().any(|entry| entry.details.locator.is_some()),
                format: state.format.clone().or_else(|| before.clone()),
            };
            before.is_some() && cited.format != before
        };
        if changed {
            self.record(DemoEvent::Format);
        }
    }

    pub fn record(&self, event: DemoEvent) {
        if self.done.borrow_mut().insert(event) {
            self.show_tour();
        }
    }

    fn show_tour(&self) {
        let done = self.done.borrow();
        for (event, mark, row) in self.marks.get().into_iter().flatten() {
            let ticked = done.contains(event);
            mark.set_icon_name(Some(if ticked {
                "object-select-symbolic"
            } else {
                "radio-symbolic"
            }));
            mark.set_css_classes(&[if ticked { "accent" } else { "dim-label" }]);
            let ticked = if ticked {
                gtk::AccessibleTristate::True
            } else {
                gtk::AccessibleTristate::False
            };
            row.upcast_ref::<gtk::Widget>()
                .update_state(&[gtk::accessible::State::Checked(ticked)]);
        }
        let steps = self.demo.steps.len();
        self.tour_progress.set_text(&word_with(
            self.demo.tour_progress,
            &[("value", &done.len().to_string()), ("count", &steps.to_string())],
        ));
        self.tour_done.set_visible(done.len() == steps);
    }

    fn tour(&self) -> gtk::ScrolledWindow {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let mut marks = Vec::new();
        for step in &self.demo.steps {
            let row = adw::ActionRow::builder()
                .title(word(step.title))
                .subtitle(word(step.hint))
                .use_markup(false)
                .accessible_role(gtk::AccessibleRole::Checkbox)
                .build();
            let mark = picture("radio-symbolic", design::ICON_LEAD, &["dim-label"]);
            row.add_prefix(&mark);
            if let Some(key) = step.keys.as_ref().map(keys::shown).or_else(|| self.shortcut.clone()) {
                row.add_suffix(
                    &gtk::Label::builder()
                        .label(key)
                        .valign(gtk::Align::Center)
                        .css_classes(["ibis-keycap"])
                        .build(),
                );
            }
            list.append(&row);
            marks.push((step.id, mark, row));
        }
        let _ = self.marks.set(marks);
        let title = row(design::GAP_GROUP);
        let name = label(&word(self.demo.tour_title), &["heading"]);
        name.set_hexpand(true);
        title.append(&name);
        title.append(&self.tour_progress);
        let again = gtk::Button::builder()
            .label(word(self.demo.reset))
            .tooltip_text(word(self.demo.reset_line))
            .action_name("demo.reset")
            .halign(gtk::Align::Start)
            .build();
        let content = column(design::GAP_GROUP);
        content.add_css_class("ibis-demo-tour");
        content.append(&label(&word(self.demo.line), &["dim-label"]));
        content.append(&title);
        content.append(&list);
        content.append(&self.tour_done);
        content.append(&again);
        self.show_tour();
        gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&content)
            .build()
    }

    fn reset(self: &Rc<Self>) {
        self.done.borrow_mut().clear();
        self.show_tour();
        for tab in &self.demo.tabs {
            self.fill(tab);
        }
        self.start_over();
        self.selected.set(self.demo.tabs[0].id);
        self.show();
    }

    fn start_over(&self) {
        self.revision.set(self.revision.get() + 1);
        self.turns.set(1);
        self.report.take();
        self.pack.take();
    }

    // The talk

    /// The drawn slide the talk is on; none while a scene is live.
    fn slide(&self) -> Option<DemoTalkStop> {
        let stop = *self.demo.talk.get(self.stop.get()?)?;
        (!matches!(stop, DemoTalkStop::Scene { .. })).then_some(stop)
    }

    fn step(self: &Rc<Self>, forward: bool) {
        let Some(now) = self.stop.get() else { return };
        let next = if forward {
            now.checked_add(1)
        } else {
            now.checked_sub(1)
        };
        if let Some(next) = next.filter(|next| *next < self.demo.talk.len()) {
            self.go(Some(next));
        }
    }

    /// Moves the talk to a stop, starting it if need be; none ends it.
    fn go(self: &Rc<Self>, stop: Option<usize>) {
        self.stop.set(stop);
        if let Some(DemoTalkStop::Scene { tab }) = stop.map(|stop| self.demo.talk[stop]) {
            self.selected.set(tab);
        }
        let presenting = stop.is_some();
        self.view.set_reveal_top_bars(!presenting);
        self.split.set_show_sidebar(!presenting);
        self.footer.set_visible(presenting);
        if presenting {
            self.window.add_css_class("ibis-demo-talk");
            self.enlarge();
            if !self.window.is_fullscreen() {
                self.window.fullscreen();
            }
        } else {
            self.window.remove_css_class("ibis-demo-talk");
            if let (Some(dpi), Some(settings)) = (self.dpi.take(), gtk::Settings::default()) {
                settings.set_gtk_xft_dpi(dpi);
            }
            self.window.unfullscreen();
            if let Some((notes, ..)) = self.notes.get() {
                notes.set_visible(false);
            }
        }
        self.show();
    }

    /// The talk's text fills the screen it is on, the picker's too, so the back row can read it.
    fn enlarge(&self) {
        let Some(settings) = gtk::Settings::default().filter(|_| self.dpi.get().is_none()) else {
            return;
        };
        let screen = self
            .window
            .surface()
            .and_then(|surface| surface.display().monitor_at_surface(&surface));
        let Some(screen) = screen.map(|screen| screen.geometry()) else {
            return;
        };
        let scale = f64::min(
            f64::from(screen.width()) / f64::from(WIDTH),
            f64::from(screen.height()) / f64::from(HEIGHT),
        );
        let dpi = settings.gtk_xft_dpi();
        self.dpi.set(Some(dpi));
        settings.set_gtk_xft_dpi((f64::from(dpi) * scale.clamp(1., 2.)) as i32);
    }

    /// The scene's prompt for the person presenting, in a window to keep on another screen.
    fn toggle_notes(self: &Rc<Self>) {
        let (window, ..) = self.notes.get_or_init(|| {
            let scene = label("", &["heading"]);
            let cue = label("", &[]);
            let replay = gtk::Button::builder()
                .label(word(self.demo.replay_scene))
                .halign(gtk::Align::End)
                .valign(gtk::Align::End)
                .vexpand(true)
                .build();
            replay.connect_clicked(glib::clone!(
                #[weak(rename_to = demo)]
                self,
                move |_| {
                    demo.start_over();
                    demo.fill(demo.tab(demo.selected.get()));
                    demo.show();
                }
            ));
            let content = column(design::GAP_GROUP);
            content.add_css_class("ibis-demo-tour");
            content.append(&scene);
            content.append(&cue);
            content.append(&replay);
            let view = adw::ToolbarView::builder().content(&content).build();
            view.add_top_bar(&adw::HeaderBar::new());
            let window = adw::Window::builder()
                .application(&self.app)
                .title(word(self.demo.presenter_notes))
                .default_width(420)
                .default_height(280)
                .hide_on_close(true)
                .content(&view)
                .build();
            (window.upcast(), scene, cue)
        });
        if window.is_visible() {
            window.set_visible(false);
        } else {
            window.present();
        }
    }

    // What is on the stage

    fn show(self: &Rc<Self>) {
        self.editor.take();
        let tab = self.tab(self.selected.get());
        let index = self.demo.tabs.iter().position(|other| other.id == tab.id);
        self.scenes.set_selected(index.unwrap_or_default() as u32);
        let content = match self.slide() {
            Some(stop) => self.drawn(stop),
            None => self.live(tab),
        };
        self.stage.set_child(Some(&content));
        for (buttons, shown) in [
            (&self.above, self.stop.get().is_none()),
            (&self.under, self.stop.get().is_some() && self.slide().is_none()),
        ] {
            clear(buttons);
            if shown {
                self.scene_buttons(buttons, tab);
            }
        }
        if let Some(stop) = self.stop.get() {
            let stops = self.demo.talk.len();
            self.progress.set_fraction((stop + 1) as f64 / stops as f64);
            self.back.set_sensitive(stop > 0);
            self.forward.set_sensitive(stop + 1 < stops);
        }
        if let Some((_, scene, cue)) = self.notes.get() {
            scene.set_text(&word(tab.title));
            cue.set_text(&word(tab.cue));
        }
        if let Some(editor) = self.editor.borrow().as_ref() {
            editor.grab_focus();
        }
    }

    fn scene_buttons(&self, buttons: &gtk::Box, tab: &DemoTab) {
        if tab.app.is_some() {
            let cite = gtk::Button::builder()
                .label(word(self.demo.cite))
                .action_name("demo.cite")
                .css_classes(["suggested-action"])
                .build();
            cite.set_tooltip_text(self.shortcut.as_deref());
            buttons.append(&cite);
        }
        if let Some(action) = tab.action {
            let run = gtk::Button::builder()
                .label(word(action))
                .action_name("demo.run")
                .build();
            if self.working.get() {
                run.set_child(Some(&adw::Spinner::new()));
                run.set_action_name(None);
                run.set_sensitive(false);
                run.update_property(&[gtk::accessible::Property::Label(&word(action))]);
            }
            buttons.append(&run);
        }
        if tab.id == DemoTabId::Ai && self.stop.get().is_some() && self.turns.get() < self.demo.conversation.len() {
            buttons.append(
                &gtk::Button::builder()
                    .label(word(self.demo.example_continue))
                    .action_name("demo.run")
                    .css_classes(["suggested-action"])
                    .build(),
            );
        }
    }

    fn drawn(&self, stop: DemoTalkStop) -> gtk::Widget {
        let content = column(2 * design::GAP_PAGE);
        content.set_valign(gtk::Align::Center);
        match stop {
            DemoTalkStop::Intro => content.append(&heading(
                &word(self.demo.intro_title),
                &word(self.demo.intro_line),
                true,
            )),
            DemoTalkStop::Outro => content.append(&heading(
                &word(self.demo.outro_title),
                &word(self.demo.outro_line),
                true,
            )),
            DemoTalkStop::Explainer { index } => {
                let explainer = &self.demo.explainers[index];
                content.append(&heading(&word(explainer.title), &word(explainer.line), true));
                content.append(&Self::boxes(explainer));
            }
            DemoTalkStop::Scene { .. } => {}
        }
        clamp(&content, PRESENTED_PAGE).upcast()
    }

    /// Cards in a row, joined by arrows when they are a flow.
    fn boxes(explainer: &DemoExplainer) -> gtk::Box {
        let cards = row(design::GAP_GROUP);
        for (index, step) in explainer.steps.iter().enumerate() {
            if index > 0 && explainer.joined {
                cards.append(&picture("go-next-symbolic", design::GAP_PAGE, &["dim-label"]));
            }
            let content = heading(&word(step.title), &word(step.line), false);
            let classes: &[&str] = if matches!(step.kind, DemoExplainerKind::Ibis) {
                &["ibis-mark"]
            } else {
                &["accent"]
            };
            content.prepend(&picture(explainer_icon(step.kind), 2 * design::GAP_PAGE, classes));
            let card = adw::Bin::builder().child(&content).hexpand(true).build();
            card.add_css_class("card");
            card.add_css_class("ibis-demo-box");
            cards.append(&card);
        }
        cards
    }

    /// A tab as it works, under its heading in the talk.
    fn live(self: &Rc<Self>, tab: &DemoTab) -> gtk::Widget {
        let presenting = self.stop.get().is_some();
        let scene: gtk::Widget = match tab.id {
            DemoTabId::Ai => self.conversation().upcast(),
            DemoTabId::Check | DemoTabId::Share => self.manuscript(tab).upcast(),
            _ => self.document(tab).upcast(),
        };
        let content = column(design::GAP_PAGE);
        content.set_margin_top(design::GAP_PAGE);
        content.set_margin_bottom(design::GAP_PAGE);
        if presenting {
            content.append(&heading(&word(tab.slide_title), &word(tab.slide_line), true));
            content.set_valign(gtk::Align::Center);
        }
        content.append(&scene);
        let width = match (presenting, tab.manuscript.is_some()) {
            (true, _) => PRESENTED_PAGE,
            (false, true) => WIDTH,
            (false, false) => PAGE,
        };
        gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&clamp(&content, width))
            .build()
            .upcast()
    }

    fn document(&self, tab: &DemoTab) -> gtk::Box {
        let buffer = self
            .buffers
            .iter()
            .find(|(id, _)| *id == tab.id)
            .map(|(_, buffer)| buffer);
        let editor = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .monospace(tab.id != DemoTabId::Word)
            .left_margin(design::GAP_PAGE)
            .right_margin(design::GAP_PAGE)
            .top_margin(design::GAP_PAGE)
            .bottom_margin(design::GAP_PAGE)
            .pixels_inside_wrap(design::GAP_TIGHT)
            .accepts_tab(false)
            .height_request(if self.stop.get().is_some() {
                HEIGHT / 3
            } else {
                HEIGHT / 4
            })
            .build();
        editor.set_buffer(buffer);
        editor.add_css_class("ibis-demo-document");
        if tab.id == DemoTabId::Word {
            editor.add_css_class("ibis-sample");
        }
        editor.update_property(&[gtk::accessible::Property::Label(&word(tab.title))]);
        self.editor.replace(Some(editor.clone()));
        card(&word(tab.title), tab_icon(tab.id), None, &editor)
    }

    /// An invented conversation in which an AI app asks Ibis. The talk shows it turn by turn.
    fn conversation(&self) -> gtk::Box {
        let turns = column(design::GAP_GROUP);
        turns.add_css_class("ibis-document");
        let shown = if self.stop.get().is_some() {
            self.turns.get()
        } else {
            turns.append(&label(&word(self.demo.example_line), &["dim-label"]));
            self.demo.conversation.len()
        };
        for turn in self.demo.conversation.iter().take(shown) {
            let said = label(&word(turn.text), &[]);
            match turn.role {
                DemoRole::Person => {
                    said.set_halign(gtk::Align::End);
                    said.add_css_class("ibis-demo-person");
                    turns.append(&said);
                }
                DemoRole::Tool => {
                    let tool = column(design::GAP_TIGHT);
                    tool.add_css_class("ibis-demo-tool");
                    tool.append(&label(
                        &format!("ibis · {}", turn.tool.unwrap_or_default()),
                        &["monospace"],
                    ));
                    said.add_css_class("dim-label");
                    tool.append(&said);
                    turns.append(&tool);
                }
                DemoRole::Assistant => turns.append(&said),
            }
        }
        card(&word(self.demo.example), tab_icon(DemoTabId::Ai), None, &turns)
    }

    /// A draft and what Ibis makes of it, side by side.
    fn manuscript(self: &Rc<Self>, tab: &DemoTab) -> gtk::Box {
        let name = tab.manuscript.unwrap_or_default();
        let draft = std::fs::read_to_string(self.folder.join(name)).unwrap_or_default();
        let report = self.report.borrow();
        let report = report.as_ref().filter(|_| tab.id == DemoTabId::Check);
        let pack = self.pack.borrow();
        let pack = pack.as_ref().filter(|_| tab.id == DemoTabId::Share);
        let citations = self.citations.borrow();
        let read = citations.get(name).map(Vec::as_slice).unwrap_or_default();
        let shown = report.map_or(read, |report| report.citations.as_slice());
        let source = label("", &["monospace", "ibis-document", "ibis-demo-document"]);
        source.set_markup(&tinted(&draft, shown, report.is_some()));
        source.set_selectable(true);
        let outcome = column(design::GAP_GROUP);
        outcome.add_css_class("ibis-document");
        let line = |icon: &str, class: &str, words: &str| {
            let line = row(design::GAP_GROUP);
            let mark = picture(icon, design::ICON_LEAD, &[class]);
            mark.set_valign(gtk::Align::Start);
            line.append(&mark);
            line.append(&label(words, &[]));
            line
        };
        if let Some(report) = report {
            outcome.append(&label(&report.message, &["heading"]));
            for finding in &report.findings {
                outcome.append(&line("dialog-warning-symbolic", "warning", &finding.text));
            }
            for work in report.citations.iter().flat_map(|citation| &citation.works) {
                outcome.append(&line("object-select-symbolic", "success", work));
            }
        } else if let Some(pack) = pack {
            outcome.append(&label(&pack.scope, &["heading"]));
            for entry in &pack.preview {
                outcome.append(&line("x-office-document-symbolic", "accent", entry));
            }
            if let Some(detail) = &pack.detail {
                outcome.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                outcome.append(&label(detail, &["dim-label"]));
            }
        } else {
            let waiting = picture(tab_icon(tab.id), 2 * design::GAP_PAGE, &["dim-label"]);
            waiting.set_vexpand(true);
            outcome.append(&waiting);
        }
        if read.is_empty() {
            self.read_citations(name);
        }
        let cards = row(design::GAP_PAGE);
        cards.set_homogeneous(true);
        cards.append(&card(name, "document-edit-symbolic", None, &source));
        cards.append(&card(&word(tab.title), tab_icon(tab.id), None, &outcome));
        cards
    }

    // What the scenes run

    fn path(&self, name: &str) -> String {
        self.folder.join(name).to_string_lossy().into_owned()
    }

    /// Reads both drafts' citations once, so the scene can mark them before anything runs.
    fn read_citations(self: &Rc<Self>, name: &str) {
        let work = HomeWork::CheckDocumentLocal { path: self.path(name) };
        let demo = Rc::clone(self);
        let name = name.to_owned();
        glib::spawn_future_local(async move {
            let Some(HomeResult::Report { report }) = home_job(work).await.and_then(|job| job.result) else {
                return;
            };
            if report.citations.is_empty() {
                return;
            }
            demo.citations.borrow_mut().insert(name.clone(), report.citations);
            if demo.tab(demo.selected.get()).manuscript == Some(name.as_str()) {
                demo.show();
            }
        });
    }

    fn run_scene(self: &Rc<Self>) {
        let tab = self.tab(self.selected.get());
        if tab.id == DemoTabId::Ai {
            self.turns.set(self.turns.get() + 1);
            return self.show();
        }
        if self.working.replace(true) {
            return;
        }
        self.show();
        let revision = self.revision.get();
        let demo = Rc::clone(self);
        let (id, manuscript) = (tab.id, tab.manuscript);
        glib::spawn_future_local(async move {
            let done = match manuscript {
                Some(name) => demo.make(id, name, revision).await,
                None => demo.render(id).await,
            };
            demo.working.set(false);
            if let Err(problem) = done {
                demo.toast(problem);
            }
            demo.show();
        });
    }

    async fn make(&self, id: DemoTabId, name: &str, revision: u64) -> Result<(), &'static str> {
        let path = self.path(name);
        let work = if id == DemoTabId::Check {
            HomeWork::CheckDocumentLocal { path }
        } else {
            HomeWork::PrepareShare {
                choice: HomeShareChoice {
                    way: Some(HomeShareAs::Pack),
                    reference_files: true,
                    ..Default::default()
                },
                source: HomePackSource::Document { path },
            }
        };
        let result = home_job(work).await.and_then(|job| job.result);
        if revision != self.revision.get() {
            return Ok(());
        }
        match result {
            Some(HomeResult::Report { report }) => drop(self.report.replace(Some(report))),
            Some(HomeResult::Share { share }) => drop(self.pack.replace(Some(share))),
            _ => return Err("picker-native-request-failed"),
        }
        Ok(())
    }

    /// The draft as Pandoc or LaTeX makes it, in the app that opens such files.
    async fn render(&self, id: DemoTabId) -> Result<(), &'static str> {
        let failed = self.demo.external_failed;
        let (kind, missing) = match id {
            DemoTabId::Markdown => ("markdown", self.demo.markdown_unavailable),
            _ => ("latex", self.demo.latex_unavailable),
        };
        let Some((_, buffer)) = self.buffers.iter().find(|(tab, _)| *tab == id) else {
            return Err(failed);
        };
        let draft = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
        let binary = std::env::current_exe().map_err(|_| failed)?.with_file_name("ibis");
        let arguments = [
            binary.as_os_str(),
            OsStr::new("__demo_render"),
            self.folder.as_os_str(),
            OsStr::new(kind),
        ];
        let flags = gio::SubprocessFlags::STDIN_PIPE | gio::SubprocessFlags::STDOUT_PIPE;
        let process = gio::Subprocess::newv(&arguments, flags).map_err(|_| failed)?;
        let (made, _) = process
            .communicate_utf8_future(Some(draft.to_string()))
            .await
            .map_err(|_| failed)?;
        match (process.exit_status(), made) {
            (0, Some(made)) => {
                let file = gio::File::for_path(made.trim_end());
                gtk::FileLauncher::new(Some(&file))
                    .launch_future(Some(&self.window))
                    .await
                    .or_else(|error| if crate::dismissed(&error) { Ok(()) } else { Err(failed) })
            }
            (4, _) => Err(missing),
            _ => Err(failed),
        }
    }

    fn import(self: &Rc<Self>) {
        let demo = Rc::clone(self);
        let filter = gtk::FileFilter::new();
        for extension in ["bib", "json", "csljson"] {
            filter.add_suffix(extension);
        }
        let dialog = gtk::FileDialog::builder()
            .title(word(self.demo.choose_library_copy))
            .default_filter(&filter)
            .build();
        glib::spawn_future_local(async move {
            if let Ok(file) = dialog.open_future(Some(&demo.window)).await
                && let Some(path) = crate::local_path(file).filter(|path| !path.contains('\n'))
            {
                say(&format!("{LIBRARY} {path}"));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formatted_citation_keeps_only_its_emphasis() {
        assert_eq!(
            emphasis("<div class=\"csl-entry\">Vale, <i>A &amp; B</i></div>").as_deref(),
            Some("Vale, <i>A &amp; B</i>")
        );
        assert_eq!(emphasis("<i>x</b>"), None);
        assert_eq!(emphasis("unclosed <i"), None);
    }
}

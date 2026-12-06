mod about;
mod delivery;
mod desktop_focus;
mod details;
mod engine;
mod fitted;
mod format;
mod icons;
mod keys;
#[allow(dead_code)]
mod layout_tokens;
mod portal;
mod settings;
mod shortcut;
mod tray;

use adw::prelude::*;
use engine::{Preview, Process, Reply, Row, Stream, Turn, action, row_date};
use gtk::{gdk, gio, glib, pango};
use ibis_core::contract::ItemRef;
use ibis_core::contract::citation::{DisplayTree, Script};
use ibis_core::contract::diagnostics::ShellFacts;
use ibis_core::contract::picker::{
    DeliveryAction, DeliveryEffect, DeliveryIntent, NoticeFeedback, NoticePrompt, PasteUncertainty, PickerAction,
    PickerActionId, PickerChangeFormatRequest, PickerDeliveryReceiptRequest, PickerEntry, PickerForm,
    PickerFormsRequest, PickerIntent, PickerLibraryCondition, PickerLocator, PickerNotice, PickerNoticeKind,
    PickerPalette, PickerPaletteEffect, PickerPeek, PickerPeekRequest, PickerPracticeRequest, PickerSection,
    PickerSectionKind, PickerState, PickerStatusKind,
};
use ibis_core::contract::settings::{Appearance, Density, Preference, PreferenceValue, SettingsResult, TextSize};
use ibis_core::destination::{CopyReason, PASTE_DEADLINE_MS};
use ibis_engine::settings::declaration::{self, Declaration, Platform};
use ibis_engine::{catalogue, keys::Binding};
use ibis_native::shortcut_portal::{Event, Failure};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

fn word(id: &str) -> String {
    catalogue::text(id, None, &[]).unwrap_or_default()
}

fn application_id() -> &'static str {
    env!("IBIS_GTK_APPLICATION_ID")
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments.len() == 1 && arguments[0] == "--application-id" {
        println!("{}", application_id());
        return ExitCode::SUCCESS;
    }
    if arguments.len() == 1 && arguments[0] == "--version" {
        println!("{}", ibis_core::VERSION);
        return ExitCode::SUCCESS;
    }
    let preferred = glib::language_names();
    catalogue::use_language(ibis_core::contract::Language::negotiate(
        preferred.iter().map(|name| name.as_str()),
    ));
    let file = match arguments.as_slice() {
        [] => None,
        [path] if !path.as_encoded_bytes().starts_with(b"-") => match engine::absolute_filename(path) {
            Ok(path) => Some(path),
            Err(_) => {
                eprintln!("The library path must be valid UTF-8.");
                return ExitCode::FAILURE;
            }
        },
        _ => {
            eprintln!("Usage: ibis-gtk [BIBTEX_FILE]");
            return ExitCode::FAILURE;
        }
    };
    let app = adw::Application::builder()
        .application_id(application_id())
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    let picker = Rc::new(PickerApplication::default());
    app.connect_startup(glib::clone!(
        #[strong]
        picker,
        move |app| picker.start(app)
    ));
    app.connect_activate(glib::clone!(
        #[strong]
        picker,
        move |app| picker.show(app, None, None, false)
    ));
    app.connect_open(move |app, files, _| {
        if let [file] = files
            && let Some(path) = file.path()
            && let Ok(file) = engine::absolute_filename(path.as_os_str())
        {
            picker.show(app, Some(file), None, false);
        }
    });
    let mut arguments = vec!["ibis-gtk".to_string()];
    arguments.extend(file);
    app.run_with_args(&arguments).into()
}

#[derive(Default)]
struct PickerApplication {
    window: RefCell<Option<Rc<PickerWindow>>>,
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
    shortcut_started: Cell<bool>,
    shortcut_status: RefCell<Option<String>>,
    live_shortcut: RefCell<Option<String>>,
    tray_available: Cell<bool>,
}

impl PickerApplication {
    fn start(self: &Rc<Self>, app: &adw::Application) {
        icons::register();
        self.wait_for_editors(app);
        let state = Rc::downgrade(self);
        let application = app.downgrade();
        glib::spawn_future_local(async move {
            let Ok(Some((_connection, mut actions, panel))) = tray::start().await else {
                return;
            };
            if let (Some(owner), Some(app)) = (state.upgrade(), application.upgrade()) {
                let panel = Cell::new(panel);
                app.connect_shutdown(move |_| drop(panel.take()));
                owner.tray_available.set(true);
                if owner.hold.borrow().is_none() {
                    owner.hold.replace(Some(app.hold()));
                }
            }
            while let Some(action) = actions.recv().await {
                let (Some(state), Some(app)) = (state.upgrade(), application.upgrade()) else {
                    break;
                };
                match action {
                    tray::Action::Open => state.show(&app, None, None, false),
                    tray::Action::ChooseLibrary => {
                        state.show(&app, None, None, false);
                        if let Some(window) = state.window.borrow().as_ref() {
                            window.picker.choose_library.emit_clicked();
                        }
                    }
                    tray::Action::Settings => app.activate_action("settings", None),
                    tray::Action::LocateLibrary => {
                        state.show(&app, None, None, false);
                        if let Some(window) = state.window.borrow().as_ref() {
                            window.picker.run_command(PickerActionId::LocateLibrary);
                        }
                    }
                    tray::Action::OpenLibrary => {
                        if let Some(window) = state.window.borrow().as_ref() {
                            window.picker.run_command(PickerActionId::OpenSource);
                        }
                    }
                    tray::Action::About => app.activate_action("about", None),
                    tray::Action::CopyDiagnostics => app.activate_action("copy-diagnostics", None),
                    tray::Action::Quit => app.activate_action("quit", None),
                }
            }
        });
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(glib::clone!(
            #[weak]
            app,
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                state.close();
                state.hold.take();
                app.quit();
            }
        ));
        app.add_action(&quit);
        app.set_accels_for_action("app.quit", &["<Primary>q"]);

        let dismiss = gio::SimpleAction::new("dismiss", None);
        dismiss.connect_activate(glib::clone!(
            #[weak]
            app,
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                if state
                    .window
                    .borrow()
                    .as_ref()
                    .is_some_and(|window| window.window.is_active() && window.picker.escape())
                {
                    return;
                }
                if let Some(window) = app.active_window() {
                    window.close();
                }
            }
        ));
        app.add_action(&dismiss);
        app.set_accels_for_action("app.dismiss", &["Escape"]);

        let settings = gio::SimpleAction::new("settings", None);
        settings.connect_activate(glib::clone!(
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                if let Some(window) = state.window.borrow().as_ref() {
                    window
                        .picker
                        .show_settings(&window.window, state.shortcut_status.borrow().as_deref());
                }
            }
        ));
        app.add_action(&settings);

        let welcome = gio::SimpleAction::new("welcome", None);
        welcome.connect_activate(glib::clone!(
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                if let Some(window) = state.window.borrow().as_ref() {
                    window.picker.show_welcome(
                        &window.window,
                        state.live_shortcut.borrow().as_deref(),
                        state.shortcut_status.borrow().as_deref(),
                    );
                }
            }
        ));
        app.add_action(&welcome);
        let about = gio::SimpleAction::new("about", None);
        about.connect_activate(glib::clone!(
            #[weak]
            app,
            move |_, _| {
                about::show(&app, ibis_core::VERSION, ibis_engine::about::BUILD_COMMIT);
            }
        ));
        app.add_action(&about);
        let diagnostics = gio::SimpleAction::new("copy-diagnostics", None);
        diagnostics.connect_activate(glib::clone!(
            #[weak]
            app,
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                state.show(&app, None, None, false);
                let shortcut = state.live_shortcut.borrow().is_some();
                if let Some(window) = state.window.borrow().as_ref() {
                    window.picker.enqueue(Input::Diagnostics(shortcut));
                }
            }
        ));
        app.add_action(&diagnostics);

        // Buttons the engine gives keys; each reply sets them (see `keys::ACTIONS`).
        let copy = gio::SimpleAction::new("copy", None);
        copy.connect_activate(glib::clone!(
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                if let Some(window) = state.window.borrow().as_ref()
                    && window.picker.copy.is_sensitive()
                {
                    window.picker.submit(None, true);
                }
            }
        ));
        app.add_action(&copy);
        let choose = gio::SimpleAction::new("choose-library", None);
        choose.connect_activate(glib::clone!(
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                if let Some(window) = state.window.borrow().as_ref() {
                    let button = &window.picker.choose_library;
                    if button.is_visible() && button.is_sensitive() {
                        button.emit_clicked();
                    }
                }
            }
        ));
        app.add_action(&choose);
        let peek = gio::SimpleAction::new("peek", None);
        peek.connect_activate(glib::clone!(
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                if let Some(window) = state.window.borrow().as_ref()
                    && window.picker.search.is_mapped()
                {
                    window.picker.toggle_peek();
                }
            }
        ));
        app.add_action(&peek);
        for (name, step) in [("larger-text", 1), ("smaller-text", -1), ("reset-text-size", 0)] {
            let size = gio::SimpleAction::new(name, None);
            size.connect_activate(glib::clone!(
                #[weak(rename_to = state)]
                self,
                move |_, _| {
                    if let Some(window) = state.window.borrow().as_ref()
                        && window.picker.search.is_mapped()
                    {
                        if step == 0 {
                            window.picker.save_text_size(TextSize::Default);
                        } else {
                            window.picker.step_text_size(step);
                        }
                    }
                }
            ));
            app.add_action(&size);
        }
        let actions = gio::SimpleAction::new("actions", None);
        actions.connect_activate(glib::clone!(
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                if let Some(window) = state.window.borrow().as_ref()
                    && window.picker.search.is_mapped()
                {
                    let picker = &window.picker;
                    picker.enqueue(Input::RecordUse(Some(PickerActionId::Actions), false));
                    picker.search.grab_focus();
                    let intent = if picker.palette.borrow().is_some() {
                        PickerIntent::ClosePalette
                    } else {
                        PickerIntent::OpenPalette
                    };
                    picker.enqueue(Input::Edit(intent));
                }
            }
        ));
        app.add_action(&actions);
        let help = gio::SimpleAction::new("keyboard-help", None);
        help.connect_activate(glib::clone!(
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                if let Some(window) = state
                    .window
                    .borrow()
                    .as_ref()
                    .filter(|window| window.window.is_active())
                {
                    window.picker.show_keyboard_help();
                }
            }
        ));
        app.add_action(&help);
    }

    fn start_shortcut(self: &Rc<Self>, app: &adw::Application, window: &impl IsA<gtk::Window>) {
        if self.shortcut_started.replace(true) {
            return;
        }
        let surface = window.upcast_ref::<gtk::Window>().surface();
        let state = Rc::downgrade(self);
        let app = app.downgrade();
        glib::spawn_future_local(async move {
            let parent = match surface {
                Some(surface) => shortcut::Parent::export(surface).await,
                None => None,
            };
            let Some(parent) = parent else {
                if let (Some(state), Some(app)) = (state.upgrade(), app.upgrade()) {
                    state.update_shortcut(&app, None, word("shortcuts-parent-unavailable"));
                }
                return;
            };
            let Ok(mut updates) = shortcut::start(application_id(), &parent) else {
                if let (Some(state), Some(app)) = (state.upgrade(), app.upgrade()) {
                    state.update_shortcut(&app, None, word("shortcuts-failed"));
                }
                return;
            };
            let mut parent = Some(parent);
            while let Some(update) = updates.recv().await {
                let (Some(state), Some(app)) = (state.upgrade(), app.upgrade()) else {
                    break;
                };
                if !matches!(update, Ok(Event::WaitingForApproval)) {
                    parent.take();
                }
                match update {
                    Ok(Event::WaitingForApproval) => {
                        state.update_shortcut(&app, None, word("shortcuts-awaiting-approval"));
                    }
                    Ok(Event::Trigger(Some(trigger))) => {
                        let status = catalogue::text("app-tray-open-shortcut", None, &[("shortcut", &trigger)])
                            .unwrap_or_else(|| trigger.clone());
                        state.update_shortcut(&app, Some(trigger), status);
                    }
                    Ok(Event::Trigger(None)) => state.update_shortcut(&app, None, word("shortcuts-not-assigned")),
                    Ok(Event::Activated(token)) if state.hold.borrow().is_some() => {
                        state.show(&app, None, token.as_deref(), true);
                    }
                    Ok(Event::Activated(_)) => {}
                    Err(Failure::NeedsLauncher) => {
                        state.update_shortcut(&app, None, word("shortcuts-open-from-launcher"));
                    }
                    Err(Failure::Denied) => state.update_shortcut(&app, None, word("shortcuts-not-assigned")),
                    Err(Failure::Unavailable) => {
                        state.update_shortcut(&app, None, word("shortcuts-refusal-unavailable"))
                    }
                }
            }
        });
    }

    fn wait_for_editors(self: &Rc<Self>, app: &adw::Application) {
        let owner = Rc::downgrade(self);
        // The wait blocks a worker thread for up to 15 seconds, so quitting stops its relay itself.
        let relay = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        app.connect_shutdown(glib::clone!(
            #[strong]
            relay,
            move |_| match relay.swap(0, std::sync::atomic::Ordering::AcqRel) {
                0 => {}
                id => engine::terminate(id),
            }
        ));
        let app = app.downgrade();
        glib::spawn_future_local(async move {
            let mut connection = None;
            let mut generation = 0;
            let mut shown = None;
            loop {
                let holder = relay.clone();
                let reply = gio::spawn_blocking(move || {
                    let (process, mut stream) = match connection {
                        Some(connection) => connection,
                        None => Process::start()?,
                    };
                    holder.store(process.id(), std::sync::atomic::Ordering::Release);
                    let reply = stream.wait_for_editor(generation)?;
                    Ok::<_, std::io::Error>(((process, stream), reply))
                })
                .await;
                let (Some(owner), Some(app)) = (owner.upgrade(), app.upgrade()) else {
                    return;
                };
                let waiting = if let Ok(Ok((connected, reply))) = reply {
                    connection = Some(connected);
                    if generation == reply.generation && reply.request.is_none() {
                        continue;
                    }
                    generation = reply.generation;
                    reply.request
                } else {
                    // The failed wait dropped its relay, which has exited.
                    relay.store(0, std::sync::atomic::Ordering::Release);
                    connection = None;
                    generation = 0;
                    None
                };
                let current = owner.window.borrow().clone();
                if let Some(window) = &current
                    && let Some(editor) = window.picker.editor.get()
                    && Some(editor) != waiting
                    && !window.picker.editor_delivering.get()
                {
                    window.picker.editor.set(None);
                    if window.window.is_visible() {
                        window.window.close();
                    }
                }
                if shown != waiting {
                    shown = None;
                    if let Some(request) = waiting
                        && current.as_ref().is_none_or(|window| {
                            !window.picker.settings.get().is_some_and(|view| view.is_visible())
                                && !window.picker.welcome.get().is_some_and(|view| view.is_visible())
                        })
                    {
                        owner.show_for(&app, None, None, false, Some(request));
                        shown = waiting;
                    }
                }
                if connection.is_none() {
                    glib::timeout_future(Duration::from_secs(2)).await;
                }
            }
        });
    }

    fn show(self: &Rc<Self>, app: &adw::Application, file: Option<String>, token: Option<&str>, from_shortcut: bool) {
        self.show_for(app, file, token, from_shortcut, None);
    }

    fn show_for(
        self: &Rc<Self>,
        app: &adw::Application,
        file: Option<String>,
        token: Option<&str>,
        from_shortcut: bool,
        editor: Option<u64>,
    ) {
        let current = self.window.borrow().clone();
        match current {
            Some(window)
                if file
                    .as_ref()
                    .is_none_or(|file| window.picker.file.borrow().as_ref() == Some(file)) =>
            {
                if let Some(welcome) = window.picker.welcome.get().filter(|welcome| welcome.is_visible()) {
                    if from_shortcut && welcome.waiting_for_shortcut() {
                        welcome.hide();
                    } else {
                        welcome.present(
                            self.live_shortcut.borrow().as_deref(),
                            self.shortcut_status.borrow().as_deref(),
                        );
                        return;
                    }
                }
                window.picker.editor.set(editor);
                if editor.is_none() {
                    window.picker.delivery.focus.capture(&window.window);
                } else {
                    window.picker.applying_query.set(true);
                    window.picker.search.set_text("");
                    window.picker.applying_query.set(false);
                }
                window.present(token);
                window.picker.summoned();
            }
            _ => {
                self.close();
                let may_show_welcome = file.is_none() && editor.is_none();
                let window = Rc::new(Picker::new_window(app, file));
                window.set_shortcut_status(self.shortcut_status.borrow().as_deref());
                let picker = Rc::clone(&window.picker);
                let state = Rc::downgrade(self);
                window.window.connect_close_request(move |window| {
                    if let Some(state) = state.upgrade() {
                        if state.hold.borrow().is_some() {
                            picker.editor.set(None);
                            picker.hide();
                            window.set_visible(false);
                            if !picker.practice.get() {
                                picker.enqueue(Input::Edit(PickerIntent::Dismiss));
                            }
                            return glib::Propagation::Stop;
                        }
                        state.window.take();
                    }
                    picker.close();
                    glib::Propagation::Proceed
                });
                self.window.replace(Some(window.clone()));
                window.picker.editor.set(editor);
                if editor.is_none() {
                    window.picker.delivery.focus.capture(&window.window);
                }
                if may_show_welcome {
                    let owner = Rc::downgrade(self);
                    let weak_window = Rc::downgrade(&window);
                    let stay_open = app.hold();
                    let app = app.downgrade();
                    let token = token.map(str::to_owned);
                    window.picker.first_open.replace(Some(Box::new(move |no_library| {
                        let _hold = stay_open;
                        if let (Some(owner), Some(window), Some(app)) =
                            (owner.upgrade(), weak_window.upgrade(), app.upgrade())
                        {
                            if no_library {
                                let welcome = window.picker.show_welcome(
                                    &window.window,
                                    owner.live_shortcut.borrow().as_deref(),
                                    owner.shortcut_status.borrow().as_deref(),
                                );
                                owner.start_shortcut(&app, welcome.window());
                            } else {
                                window.present(token.as_deref());
                                owner.start_shortcut(&app, &window.window);
                            }
                        }
                    })));
                } else {
                    window.present(token);
                    self.start_shortcut(app, &window.window);
                }
                window.picker.start(true);
            }
        }
    }

    fn update_shortcut(&self, app: &adw::Application, shortcut: Option<String>, status: String) {
        if shortcut.is_some() || self.tray_available.get() {
            if self.hold.borrow().is_none() {
                self.hold.replace(Some(app.hold()));
            }
        } else {
            self.hold.take();
            let hidden = self.window.borrow().as_ref().is_some_and(|window| {
                !window.window.is_visible()
                    && window.picker.welcome.get().is_none_or(|welcome| !welcome.is_visible())
                    && window.picker.first_open.borrow().is_none()
            });
            if hidden {
                self.close();
            }
        }
        if let Some(window) = self.window.borrow().as_ref() {
            window.set_shortcut_status(Some(&status));
            if let Some(welcome) = window.picker.welcome.get() {
                welcome.set_shortcut(shortcut.as_deref(), Some(&status));
            }
        }
        tray::set_shortcut(shortcut.as_deref());
        self.shortcut_status.replace(Some(status));
        self.live_shortcut.replace(shortcut);
    }

    fn close(&self) {
        if let Some(window) = self.window.take() {
            window.picker.close();
            window.window.destroy();
        }
    }
}

struct PickerWindow {
    window: adw::ApplicationWindow,
    picker: Rc<Picker>,
}

impl PickerWindow {
    fn present(&self, token: Option<&str>) {
        if let Some(token) = token {
            self.window.set_startup_id(token);
        }
        gtk::prelude::GtkWindowExt::set_focus(&self.window, Some(&self.picker.search));
        // Each summon opens at the fitted height again, as the Mac's panel does.
        self.picker.fit_height();
        self.window.present();
        self.picker.search.grab_focus();
    }

    fn set_shortcut_status(&self, status: Option<&str>) {
        self.picker.shortcut_status.set_text(status.unwrap_or_default());
        self.picker.shortcut_status.set_visible(status.is_some());
        if let Some(settings) = self.picker.settings.get() {
            settings.set_shortcut(status);
        }
    }
}

enum Input {
    /// A summon of the open window: opens again on the same connection.
    Open(Option<u64>),
    Reload,
    ReadSettings,
    SetPreference(Preference, PreferenceValue),
    SetEditorEndpoint(bool),
    SetKey(PickerActionId, Option<String>),
    OpenSettingsFile,
    ResetSettings,
    UndoReset(u64),
    RecordUse(Option<PickerActionId>, bool),
    NoticeShown(u64, NoticePrompt),
    ChooseLibrary(String),
    ChooseZotero,
    Discover,
    Command(PickerActionId),
    Edit(PickerIntent),
    EditReference(usize),
    StartPractice,
    Search(String),
    Move(i32),
    Highlight(ItemRef),
    UseFormat(String),
    FormatPreview,
    WhyFormat,
    /// The engine's formatted citation and entry for the reference Peek shows.
    Peek(ItemRef),
    /// Copy the diagnostics report, as the Mac's Help menu does, with whether the shortcut is live.
    Diagnostics(bool),
    ChangeFormat(PickerChangeFormatRequest),
    Online(PickerActionId),
    /// Return or row activation, resolved after queued search and navigation.
    Submit {
        seen: Option<ItemRef>,
        activated_row: bool,
        copy_only: bool,
        shown: Option<(DeliveryAction, Option<CopyReason>)>,
    },
}

type FirstOpen = Box<dyn FnOnce(bool)>;

struct Picker {
    search: gtk::Entry,
    results: gtk::ListBox,
    preview: gtk::Label,
    /// "N References" under the citation once it holds more than one.
    reference_count: gtk::Label,
    details_button: gtk::Button,
    details_popup: RefCell<Option<gtk::Popover>>,
    /// Peek: the reference it shows and its popover beside that row.
    peek: RefCell<Option<(ItemRef, gtk::Popover)>>,
    /// The state revision Peek last asked the engine about.
    peek_revision: Cell<Option<u64>>,
    /// The part of the Peek card the engine fills: the citation and its entry.
    peek_section: RefCell<Option<gtk::Box>>,
    revision: Cell<u64>,
    /// The saved text size, which the size keys step from.
    text_size: Cell<TextSize>,
    entries: RefCell<Vec<PickerEntry>>,
    locators: RefCell<Vec<PickerLocator>>,
    forms: RefCell<Vec<PickerForm>>,
    offered_forms: RefCell<Vec<ibis_core::contract::CitationForm>>,
    section_heads: RefCell<Vec<(usize, PickerSectionKind)>>,
    /// The rows drawn with the citation's check, with their locators.
    marked: RefCell<Vec<(ItemRef, Option<String>)>>,
    /// The result count screen readers last heard.
    count_label: RefCell<Option<String>>,
    action_keys: RefCell<Vec<(PickerActionId, Vec<Binding>)>>,
    keyboard_help: RefCell<Vec<ibis_core::contract::picker::PickerKey>>,
    row_item_type: Cell<bool>,
    applying_query: Cell<bool>,
    practice: Cell<bool>,
    practice_action: RefCell<Option<(PickerActionId, bool)>>,
    /// Try Sample References, the empty list's primary action.
    sample_button: gtk::Button,
    empty_others: [gtk::Button; 2],
    empty_other_actions: [Cell<Option<PickerActionId>>; 2],
    /// The library button finds a missing file rather than choosing another.
    locating: Cell<bool>,
    /// The chosen library's file, for Locate and Open Library.
    library_file: RefCell<Option<String>>,
    /// Practice Citation, the bar's action while practising.
    practice_button: gtk::Button,
    practice_status: gtk::Label,
    practice_can_complete: Cell<bool>,
    ordering: Cell<Option<bool>>,
    delivery: delivery::Delivery,
    delivery_shown: Cell<Option<(DeliveryAction, Option<CopyReason>)>>,
    copy_keys: RefCell<Vec<Binding>>,
    status: gtk::Label,
    /// The notice's one fix and its Dismiss, as on the Mac.
    notice_fix: gtk::Button,
    notice_dismiss: gtk::Button,
    notice: RefCell<Option<PickerNotice>>,
    empty_title: gtk::Label,
    empty_detail: gtk::Label,
    hint: gtk::Label,
    menu: gtk::MenuButton,
    /// The engine's commands for the highlighted reference, first in the one Actions menu.
    online_actions: gtk::Box,
    copy: gtk::Button,
    format: Rc<format::Selector>,
    start_over: gio::SimpleAction,
    choose_library: gtk::Button,
    toast: adw::ToastOverlay,
    shortcut_status: gtk::Label,
    declaration: OnceCell<Rc<Declaration>>,
    settings: OnceCell<settings::Settings>,
    welcome: OnceCell<settings::Welcome>,
    first_open: RefCell<Option<FirstOpen>>,
    shown_notice: Cell<Option<(u64, NoticePrompt)>>,
    file: RefCell<Option<String>>,
    editor: Cell<Option<u64>>,
    editor_delivering: Cell<bool>,
    library_extensions: RefCell<Vec<String>>,
    process: RefCell<Option<Process>>,
    stream: Cell<Option<Stream>>,
    rows: RefCell<Vec<Row>>,
    pending: RefCell<VecDeque<Input>>,
    search_revision: Cell<u64>,
    ticket: RefCell<Option<Preview>>,
    palette: RefCell<Option<PickerPalette>>,
    submit_keys: RefCell<Vec<Binding>>,
    online_result: RefCell<Option<String>>,
    accept_row_input: Cell<bool>,
    citation_decided: Cell<bool>,
    closed: Cell<bool>,
    /// The row the engine last highlighted.
    highlighted: RefCell<Option<ItemRef>>,
    /// A lost connection was started again and has not opened yet.
    restarted: Cell<bool>,
    /// The look the results band was last measured for.
    band: Cell<Option<(Density, TextSize)>>,
    density: Cell<Density>,
    /// The next opening is the first on a new engine connection.
    new_connection: Cell<bool>,
    presentation: Cell<u64>,
}

impl Picker {
    fn new_window(app: &adw::Application, file: Option<String>) -> PickerWindow {
        let search_label = word("picker-search-label");
        let search = gtk::Entry::builder()
            .placeholder_text(&search_label)
            .hexpand(true)
            .build();
        search.set_max_width_chars(64);
        search.update_property(&[gtk::accessible::Property::Label(&search_label)]);
        search.set_icon_activatable(gtk::EntryIconPosition::Primary, false);
        search.set_icon_tooltip_text(gtk::EntryIconPosition::Secondary, Some(&word("picker-clear-search")));
        search.connect_icon_release(|search, position| {
            if position == gtk::EntryIconPosition::Secondary {
                search.set_text("");
                search.grab_focus();
            }
        });
        // The flat bird at the start of Search, as on the Mac and Windows.
        search.set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some(icons::SYMBOLIC_NAME));
        search.add_css_class("ibis-search");
        let results = gtk::ListBox::builder()
            .activate_on_single_click(false)
            .focusable(false)
            .selection_mode(gtk::SelectionMode::Browse)
            .css_classes(["navigation-sidebar", "ibis-results"])
            .build();
        results.update_property(&[gtk::accessible::Property::Label(&word("picker-results"))]);
        search.update_relation(&[gtk::accessible::Relation::Controls(&[results.upcast_ref()])]);
        // Search drives keyboard selection, so Tab skips the whole results subtree.
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&results)
            .can_focus(false)
            .hscrollbar_policy(gtk::PolicyType::Never)
            // Eight compact rows until the first results are measured.
            .min_content_height(480)
            .vexpand(true)
            .build();

        results.set_adjustment(Some(&scrolled.vadjustment()));

        // The citation as Return delivers it, in two lines at most, and how many references it holds.
        let preview = gtk::Label::builder()
            .wrap(true)
            .lines(2)
            .ellipsize(pango::EllipsizeMode::End)
            .xalign(0.0)
            .hexpand(true)
            .build();
        let reference_count = gtk::Label::builder()
            .xalign(0.0)
            .visible(false)
            .css_classes(["caption", "dim-label"])
            .build();
        let citation = gtk::Box::new(gtk::Orientation::Vertical, 2);
        citation.append(&preview);
        citation.append(&reference_count);
        let details_button = gtk::Button::builder()
            .child(&citation)
            .hexpand(true)
            .visible(false)
            .build();
        details_button.set_tooltip_text(Some(&word("picker-citation-details")));
        let status = gtk::Label::builder().wrap(true).xalign(0.0).build();
        // With no rows, the list's own space says why and offers the one fix, so nothing below it moves.
        let empty_title = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .visible(false)
            .css_classes(["title-4"])
            .build();
        let empty_detail = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .visible(false)
            .css_classes(["dim-label"])
            .build();
        let hint = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).build();
        let copy = gtk::Button::builder()
            .label(word("picker-native-copy-citation"))
            .sensitive(false)
            .css_classes(["suggested-action"])
            .build();
        let format = format::Selector::new(&search);
        let start_over = gio::SimpleAction::new("start-over", None);
        start_over.set_enabled(false);
        let choose_library = gtk::Button::builder()
            .label(word("picker-choose-library-menu"))
            .halign(gtk::Align::Center)
            .margin_top(6)
            .visible(false)
            .css_classes(["pill"])
            .build();
        let placeholder = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .valign(gtk::Align::Center)
            .margin_start(24)
            .margin_end(24)
            .margin_top(12)
            .margin_bottom(12)
            .build();
        let sample_button = gtk::Button::builder()
            .halign(gtk::Align::Center)
            .margin_top(6)
            .visible(false)
            .css_classes(["pill", "suggested-action"])
            .build();
        // The engine's other ways out, such as Open Library or Clear Search.
        let empty_others = [(); 2].map(|_| {
            gtk::Button::builder()
                .halign(gtk::Align::Center)
                .visible(false)
                .css_classes(["pill"])
                .build()
        });
        placeholder.append(&empty_title);
        placeholder.append(&empty_detail);
        placeholder.append(&sample_button);
        placeholder.append(&choose_library);
        for button in &empty_others {
            placeholder.append(button);
        }
        results.set_placeholder(Some(&placeholder));
        let practice_button = gtk::Button::builder()
            .visible(false)
            .valign(gtk::Align::Center)
            .css_classes(["suggested-action"])
            .build();
        let practice_status = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .hexpand(true)
            .visible(false)
            .build();
        let delivery = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        format.button.set_valign(gtk::Align::Center);
        copy.set_valign(gtk::Align::Center);
        delivery.append(&format.button);
        delivery.append(&details_button);
        delivery.append(&practice_status);
        delivery.append(&copy);
        delivery.append(&practice_button);
        // Actions is the footer's last control, as on the Mac and Windows; it never moves.

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        content.append(&scrolled);
        content.append(&hint);
        status.set_hexpand(true);
        let notice_fix = gtk::Button::builder().valign(gtk::Align::Center).visible(false).build();
        let dismiss = word("picker-native-notice-dismiss");
        let notice_dismiss = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(&dismiss)
            .valign(gtk::Align::Center)
            .visible(false)
            .css_classes(["flat", "circular"])
            .build();
        notice_dismiss.update_property(&[gtk::accessible::Property::Label(&dismiss)]);
        let notice_line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        notice_line.append(&status);
        notice_line.append(&notice_fix);
        notice_line.append(&notice_dismiss);
        content.append(&notice_line);
        content.append(&delivery);
        let shortcut_status = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .visible(false)
            .css_classes(["dim-label"])
            .build();
        content.append(&shortcut_status);

        let online_actions = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .visible(false)
            .build();
        let actions = actions_menu(app, &start_over, &online_actions);
        // Closing Actions hands the keyboard back to Search, as every picker surface does.
        actions.connect_closed(glib::clone!(
            #[weak]
            search,
            move |_| {
                // After GTK returns focus to the menu button.
                glib::idle_add_local_once(move || {
                    if search.is_mapped() {
                        search.grab_focus_without_selecting();
                    }
                });
            }
        ));
        actions.set_position(gtk::PositionType::Top);
        let menu_button = gtk::MenuButton::builder()
            .icon_name("view-more-symbolic")
            .tooltip_text(word("palette-actions-title"))
            .direction(gtk::ArrowType::Up)
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .popover(&actions)
            .build();
        delivery.append(&menu_button);
        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&search));
        header.set_decoration_layout(Some(":close"));
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&content));
        let toast = adw::ToastOverlay::new();
        toast.set_child(Some(&toolbar));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(if cfg!(feature = "nightly") {
                "Ibis Nightly"
            } else {
                "Ibis"
            })
            .default_width(layout_tokens::PICKER_DESKTOP_WIDTH as i32)
            .content(&toast)
            .build();
        window.add_action(&start_over);
        let picker = Rc::new(Self {
            search,
            results,
            preview,
            reference_count,
            notice_fix,
            notice_dismiss,
            notice: RefCell::default(),
            details_button,
            details_popup: RefCell::default(),
            peek: RefCell::default(),
            peek_revision: Cell::new(None),
            peek_section: RefCell::default(),
            revision: Cell::new(0),
            text_size: Cell::new(TextSize::Default),
            entries: RefCell::default(),
            locators: RefCell::default(),
            forms: RefCell::default(),
            offered_forms: RefCell::default(),
            section_heads: RefCell::default(),
            marked: RefCell::default(),
            count_label: RefCell::default(),
            action_keys: RefCell::default(),
            keyboard_help: RefCell::default(),
            row_item_type: Cell::default(),
            applying_query: Cell::default(),
            practice: Cell::default(),
            practice_action: RefCell::default(),
            sample_button,
            empty_others,
            empty_other_actions: Default::default(),
            locating: Cell::new(false),
            library_file: RefCell::default(),
            practice_button,
            practice_status,
            practice_can_complete: Cell::default(),
            ordering: Cell::default(),
            delivery: delivery::Delivery::default(),
            delivery_shown: Cell::default(),
            copy_keys: RefCell::default(),
            status,
            empty_title,
            empty_detail,
            hint,
            menu: menu_button,
            online_actions,
            copy,
            format,
            start_over,
            choose_library,
            toast,
            shortcut_status,
            declaration: OnceCell::new(),
            settings: OnceCell::new(),
            welcome: OnceCell::new(),
            first_open: RefCell::default(),
            shown_notice: Cell::default(),
            file: RefCell::new(file),
            editor: Cell::new(None),
            editor_delivering: Cell::new(false),
            library_extensions: RefCell::new(Vec::new()),
            process: RefCell::new(None),
            stream: Cell::new(None),
            rows: RefCell::new(Vec::new()),
            pending: RefCell::new(VecDeque::new()),
            search_revision: Cell::new(0),
            ticket: RefCell::new(None),
            palette: RefCell::new(None),
            submit_keys: RefCell::new(Vec::new()),
            online_result: RefCell::new(None),
            accept_row_input: Cell::new(false),
            citation_decided: Cell::new(false),
            closed: Cell::new(false),
            highlighted: RefCell::default(),
            restarted: Cell::new(false),
            band: Cell::new(None),
            density: Cell::new(Density::Compact),
            new_connection: Cell::new(false),
            presentation: Cell::new(0),
        });
        picker.bind();
        PickerWindow { window, picker }
    }

    fn start(self: &Rc<Self>, summoned: bool) {
        match Process::start() {
            Ok((process, stream)) => {
                self.process.replace(Some(process));
                self.new_connection.set(true);
                self.request(
                    Turn::Open {
                        editor: self.editor.get(),
                        file: self.file.borrow().clone(),
                        reload: false,
                        summoned,
                        paste_ready: self.paste_ready(),
                    },
                    stream,
                );
            }
            Err(_) => self.disconnected(),
        }
    }

    /// A summon of a hidden window opens again on the warm engine, which
    /// checks the library for changes and resumes the search. A connection
    /// that ended while hidden starts again and resumes there.
    fn summoned(self: &Rc<Self>) {
        // A copy granted before the window was hidden or minimized never lands now.
        self.presentation.set(self.presentation.get().wrapping_add(1));
        self.pending
            .borrow_mut()
            .retain(|input| !matches!(input, Input::Submit { .. }));
        if self.process.borrow().is_none() {
            self.start(true);
            return;
        }
        let mut pending = self.pending.borrow_mut();
        let editor = self.editor.get();
        if !pending
            .iter()
            .any(|input| matches!(input, Input::Open(id) if *id == editor))
        {
            pending.push_back(Input::Open(editor));
        }
        drop(pending);
        self.next();
    }

    /// The connection ended: start once more when a summon found it gone,
    /// never replaying a copy or a settings change.
    fn connection_lost(self: &Rc<Self>, summoned: bool) {
        let summoned = summoned
            || self
                .pending
                .borrow()
                .iter()
                .any(|input| matches!(input, Input::Open(_)));
        self.disconnected();
        if summoned && !self.restarted.replace(true) {
            self.start(true);
        }
    }

    fn bind(self: &Rc<Self>) {
        self.results.set_header_func(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |row, _| {
                let heading = picker
                    .section_heads
                    .borrow()
                    .iter()
                    .find(|(index, _)| Some(*index) == usize::try_from(row.index()).ok())
                    .map(|(_, kind)| section_header(*kind, picker.palette.borrow().is_some()));
                row.set_header(heading.as_ref());
            }
        ));
        self.details_button.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.citation_clicked()
        ));
        self.practice_button.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                if picker.practice.get() && !picker.practice_can_complete.get() {
                    // After the practice citation, the bar's next step is your own library.
                    picker.choose_library.emit_clicked();
                } else if picker.practice.get() {
                    picker.submit(None, false);
                } else {
                    picker.enqueue(Input::StartPractice);
                }
            }
        ));
        self.sample_button.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                if picker.practice.get() {
                    picker.submit(None, false);
                } else {
                    picker.enqueue(Input::StartPractice);
                }
            }
        ));
        for (widget, action) in [
            (self.search.upcast_ref::<gtk::Widget>(), None),
            (self.menu.upcast_ref(), Some(PickerActionId::Actions)),
        ] {
            let click = gtk::GestureClick::new();
            click.set_button(1);
            click.set_propagation_phase(gtk::PropagationPhase::Capture);
            click.connect_pressed(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |gesture, _, _, _| {
                    if gesture
                        .current_event_device()
                        .is_some_and(|device| device.source() == gdk::InputSource::Mouse)
                    {
                        picker.enqueue(Input::RecordUse(action, true));
                    }
                }
            ));
            widget.add_controller(click);
        }
        let picker = Rc::downgrade(self);
        self.format.connect_select(move |id| {
            if let Some(picker) = picker.upgrade() {
                picker.enqueue(Input::UseFormat(id));
            }
        });
        let picker = Rc::downgrade(self);
        self.format.connect_why(move || {
            if let Some(picker) = picker.upgrade() {
                picker.enqueue(Input::WhyFormat);
            }
        });
        self.start_over.connect_activate(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, _| picker.enqueue(Input::Command(PickerActionId::StartOver))
        ));
        self.notice_fix.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.answer_notice()
        ));
        self.notice_dismiss.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.dismiss_notice()
        ));
        self.choose_library.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.open_chooser(picker.locating.get())
        ));
        for (index, button) in self.empty_others.iter().enumerate() {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| {
                    if let Some(action) = picker.empty_other_actions[index].get() {
                        picker.run_command(action);
                    }
                }
            ));
        }
        self.search.connect_changed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |search| {
                let clear = (!search.text().is_empty()).then_some("edit-clear-symbolic");
                search.set_icon_from_icon_name(gtk::EntryIconPosition::Secondary, clear);
                if !picker.applying_query.get() {
                    picker.search_changed();
                }
            }
        ));
        // Let the entry finish its own input method before it emits activation.
        self.search.connect_activate(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                if picker.practice_action.borrow().as_ref().is_some_and(|(_, runs)| *runs)
                    || picker.practice.get()
                    || keys::matches(
                        &picker.submit_keys.borrow(),
                        gdk::Key::Return,
                        gdk::ModifierType::empty(),
                    )
                {
                    picker.submit(None, false);
                }
            }
        ));
        self.copy.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.submit(None, false)
        ));
        self.results.connect_row_selected(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, row| {
                if let Some(item) = row.and_then(|row| picker.row_id(row)) {
                    picker.enqueue(Input::Highlight(item));
                }
            }
        ));
        self.results.connect_row_activated(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, row| {
                if let Some(item) = picker.row_id(row) {
                    picker.enqueue(Input::Highlight(item.clone()));
                    picker.submit(Some(item), false);
                }
            }
        ));

        let pressed = gtk::EventControllerKey::new();
        pressed.set_propagation_phase(gtk::PropagationPhase::Capture);
        let held_submit = Rc::new(Cell::new(None));
        pressed.connect_key_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[strong]
            held_submit,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, code, modifiers| {
                if held_submit.get() == Some(code) {
                    return glib::Propagation::Stop;
                }
                let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
                if !picker.practice.get()
                    && modifiers == gdk::ModifierType::SHIFT_MASK
                    && matches!(key, gdk::Key::Return | gdk::Key::KP_Enter)
                {
                    held_submit.set(Some(code));
                    picker.enqueue(Input::Edit(PickerIntent::Add));
                    return glib::Propagation::Stop;
                }
                if keys::matches(&picker.copy_keys.borrow(), key, modifiers) {
                    held_submit.set(Some(code));
                    picker.submit(None, true);
                    return glib::Propagation::Stop;
                }
                let command = picker
                    .action_keys
                    .borrow()
                    .iter()
                    .find(|(_, keys)| keys::matches(keys, key, modifiers))
                    .map(|(command, _)| *command);
                if let Some(command) = command {
                    held_submit.set(Some(code));
                    picker.run_command(command);
                    return glib::Propagation::Stop;
                }
                if keys::matches(&picker.submit_keys.borrow(), key, modifiers) {
                    held_submit.set(Some(code));
                    if modifiers.is_empty() && matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
                        return glib::Propagation::Proceed;
                    }
                    picker.submit(None, false);
                    return glib::Propagation::Stop;
                }
                if !modifiers.is_empty() {
                    return glib::Propagation::Proceed;
                }
                let step = match key {
                    gdk::Key::Up => -1,
                    gdk::Key::Down => 1,
                    _ => return glib::Propagation::Proceed,
                };
                picker.enqueue(Input::Move(step));
                glib::Propagation::Stop
            }
        ));
        pressed.connect_key_released(glib::clone!(
            #[strong]
            held_submit,
            move |_, _, code, _| {
                if held_submit.get() == Some(code) {
                    held_submit.set(None);
                }
            }
        ));
        self.search.add_controller(pressed);
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(move |_| held_submit.set(None));
        self.search.add_controller(focus);
    }

    fn show_settings(self: &Rc<Self>, window: &adw::ApplicationWindow, shortcut: Option<&str>) {
        self.hide();
        let view = self.settings.get_or_init(|| {
            let view = settings::Settings::new(
                window,
                self.settings_declaration().clone(),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |choice| picker.choose_library_source(choice)
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |key, value| picker.set_preference(key, value)
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |command, binding| picker.enqueue(Input::SetKey(command, binding))
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |act| picker.enqueue(match act {
                        settings::SettingsAct::OpenFile => Input::OpenSettingsFile,
                        settings::SettingsAct::Reset => Input::ResetSettings,
                        settings::SettingsAct::Undo(token) => Input::UndoReset(token),
                        settings::SettingsAct::SetEditorEndpoint(on) => Input::SetEditorEndpoint(on),
                    })
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |window| picker.allow_paste(window)
                ),
            );
            view.connect_hidden(glib::clone!(
                #[weak]
                window,
                #[weak(rename_to = picker)]
                self,
                move || {
                    if !picker.closed.get() && window.is_visible() {
                        if picker.choose_library.is_visible() && picker.choose_library.is_sensitive() {
                            gtk::prelude::GtkWindowExt::set_focus(&window, Some(&picker.choose_library));
                        } else if picker.search.is_sensitive() {
                            gtk::prelude::GtkWindowExt::set_focus(&window, Some(&picker.search));
                        }
                    }
                }
            ));
            view
        });
        view.present(shortcut);
        self.leave_practice();
        self.enqueue(Input::Discover);
        if self.process.borrow().is_none() {
            self.start(false);
        }
    }

    fn settings_declaration(&self) -> &Rc<Declaration> {
        self.declaration.get_or_init(|| {
            Rc::new(
                declaration::compile(Platform::Linux, catalogue::language()).unwrap_or_else(|error| panic!("{error}")),
            )
        })
    }

    fn show_welcome(
        self: &Rc<Self>,
        window: &adw::ApplicationWindow,
        shortcut: Option<&str>,
        status: Option<&str>,
    ) -> &settings::Welcome {
        self.hide();
        let view = self.welcome.get_or_init(|| {
            settings::Welcome::new(
                window,
                self.settings_declaration(),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |choice| picker.choose_library_source(choice)
                ),
                glib::clone!(
                    #[weak]
                    window,
                    #[weak(rename_to = picker)]
                    self,
                    move || {
                        window.present();
                        picker.search.grab_focus();
                        picker.summoned();
                    }
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |key, value| picker.set_preference(key, value)
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |window| picker.allow_paste(window)
                ),
            )
        });
        view.present(shortcut, status);
        self.leave_practice();
        self.enqueue(Input::Discover);
        if self.process.borrow().is_none() {
            self.start(false);
        }
        view
    }

    fn settings_saved(self: &Rc<Self>, state: &SettingsResult) {
        self.delivery.configured(state, &self.search.display());
        let saved = &state.preferences;
        if self.row_item_type.replace(saved.row_item_type) != saved.row_item_type {
            self.marked.borrow_mut().clear();
            self.section_heads.borrow_mut().clear();
        }
        self.apply_look(saved.appearance, saved.density, saved.text_size);
        if let Some(view) = self.settings.get() {
            view.saved(state);
        }
        if let Some(view) = self.welcome.get() {
            view.saved(state);
        }
        self.update_paste_access();
        if state.preferences.paste
            && self.delivery.wanted.replace(false)
            && let Some(window) = gio::Application::default()
                .and_downcast::<gtk::Application>()
                .and_then(|app| app.active_window())
        {
            self.allow_paste(&window);
        }
    }

    fn set_preference(self: &Rc<Self>, key: Preference, value: PreferenceValue) {
        if key == Preference::Paste {
            self.delivery.wanted.set(value == PreferenceValue::Switch(true));
            if value == PreferenceValue::Switch(false) {
                self.delivery.stop();
                self.delivery_shown.set(None);
            }
        }
        self.enqueue(Input::SetPreference(key, value));
    }

    fn allow_paste(self: &Rc<Self>, window: &gtk::Window) {
        self.delivery.ask(
            window,
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |keyboard| {
                    picker.delivery.finish_request(keyboard);
                    picker.update_paste_access();
                }
            ),
        );
    }

    fn update_paste_access(&self) {
        let enabled = self.delivery.enabled.get();
        let ready = self.delivery.ready(&self.search.display());
        if let Some(settings) = self.settings.get() {
            settings.paste_access(enabled, ready);
        }
        if let Some(welcome) = self.welcome.get() {
            welcome.paste_access(enabled, ready);
        }
    }

    fn paste_ready(&self) -> bool {
        self.delivery.available(&self.search.display()) && self.delivery.focus.captured()
    }

    fn leave_practice(self: &Rc<Self>) {
        if self.practice.replace(false) {
            self.practice_status.set_visible(false);
            self.practice_button.set_visible(false);
            self.sample_button.set_visible(false);
            self.search.set_text("");
            self.pending.borrow_mut().push_front(Input::Open(self.editor.get()));
        }
    }

    fn choose_source(self: &Rc<Self>, path: String) {
        self.choose_library_source(settings::LibraryChoice::File(path));
    }

    fn choose_library_source(self: &Rc<Self>, choice: settings::LibraryChoice) {
        if !self.closed.get() {
            self.leave_practice();
            self.choose_library.set_sensitive(false);
            self.enqueue(match choice {
                settings::LibraryChoice::File(path) => Input::ChooseLibrary(path),
                settings::LibraryChoice::Zotero => Input::ChooseZotero,
            });
        }
    }

    fn show_library_problem(&self, text: &str) {
        self.choose_library.set_sensitive(true);
        self.choose_library.grab_focus();
        self.set_status(text);
    }

    fn close(&self) {
        self.closed.set(true);
        self.close_details();
        self.delivery.stop();
        self.first_open.take();
        drop(self.stream.take());
        if let Some(process) = self.process.take() {
            process.close();
        }
    }

    fn hide(&self) {
        self.format.dismiss();
        self.close_details();
        self.close_peek();
        self.presentation.set(self.presentation.get().wrapping_add(1));
        self.pending
            .borrow_mut()
            .retain(|input| !matches!(input, Input::Submit { .. }));
    }

    fn escape(self: &Rc<Self>) -> bool {
        if self.close_peek() || self.format.dismiss() || self.close_details() {
            return true;
        }
        if !self.search.has_focus()
            && self.search.is_sensitive()
            && self
                .search
                .root()
                .and_downcast::<gtk::Window>()
                .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window))
                .is_some_and(|focus| focus != self.search && !focus.is_ancestor(&self.search))
        {
            self.search.grab_focus();
            return true;
        }
        if self.palette.borrow().is_some() {
            self.enqueue(Input::Edit(PickerIntent::ClosePalette));
            self.search.grab_focus();
            return true;
        }
        if !self.practice.get() && !self.search.text().is_empty() {
            self.search.set_text("");
            self.search.grab_focus();
            return true;
        }
        false
    }

    fn row_id(&self, row: &gtk::ListBoxRow) -> Option<ItemRef> {
        if !self.accept_row_input.get() {
            return None;
        }
        self.rows.borrow().get(row.index() as usize).map(|row| row.id.clone())
    }

    fn search_changed(self: &Rc<Self>) {
        self.format.dismiss();
        self.search_revision.set(self.search_revision.get().wrapping_add(1));
        self.accept_row_input.set(false);
        self.ticket.take();
        self.palette.take();
        self.online_result.take();
        self.online_actions.set_visible(false);
        self.preview.set_text("");
        self.details_button.set_visible(false);
        self.copy.set_sensitive(false);
        self.pending.borrow_mut().retain(|input| {
            matches!(
                input,
                Input::Open(_)
                    | Input::Reload
                    | Input::ReadSettings
                    | Input::UseFormat(_)
                    | Input::ChangeFormat(_)
                    | Input::ChooseLibrary(_)
                    | Input::ChooseZotero
                    | Input::Discover
                    | Input::Edit(_)
                    | Input::SetPreference(..)
                    | Input::SetKey(..)
                    | Input::OpenSettingsFile
                    | Input::ResetSettings
                    | Input::UndoReset(_)
                    | Input::NoticeShown(..)
            )
        });
        self.enqueue(Input::Search(self.search.text().to_string()));
    }

    fn enqueue(self: &Rc<Self>, input: Input) {
        self.pending.borrow_mut().push_back(input);
        self.next();
    }

    fn queue_format_preview(self: &Rc<Self>) {
        let mut pending = self.pending.borrow_mut();
        if !pending.iter().any(|input| matches!(input, Input::FormatPreview)) {
            pending.push_back(Input::FormatPreview);
        }
        drop(pending);
        self.next();
    }

    fn submit(self: &Rc<Self>, row: Option<ItemRef>, copy_only: bool) {
        let activated_row = row.is_some();
        let seen = row.or_else(|| {
            self.accept_row_input
                .get()
                .then(|| self.highlighted.borrow().clone())
                .flatten()
        });
        self.enqueue(Input::Submit {
            seen,
            activated_row,
            copy_only,
            shown: self.delivery_shown.get(),
        });
    }

    fn next(self: &Rc<Self>) {
        let Some(stream) = self.stream.take() else {
            return;
        };
        loop {
            let Some(input) = self.pending.borrow_mut().pop_front() else {
                self.stream.set(Some(stream));
                return;
            };
            let turn = match input {
                Input::Open(_) | Input::Reload => Turn::Open {
                    editor: match input {
                        Input::Open(editor) => editor,
                        _ => self.editor.get(),
                    },
                    file: self.file.borrow().clone(),
                    reload: matches!(input, Input::Reload),
                    summoned: matches!(input, Input::Open(_)),
                    paste_ready: self.paste_ready(),
                },
                Input::ReadSettings => Turn::ReadSettings,
                Input::SetPreference(key, value) => Turn::SetPreference(key, value),
                Input::SetEditorEndpoint(on) => Turn::SetEditorEndpoint(on),
                Input::SetKey(command, binding) => Turn::SetKey(command, binding),
                Input::OpenSettingsFile => Turn::OpenSettingsFile,
                Input::ResetSettings => Turn::ResetSettings,
                Input::UndoReset(token) => Turn::UndoReset(token),
                Input::RecordUse(_, _) if self.practice.get() => continue,
                Input::RecordUse(action, mouse) => Turn::InputUsed(action, mouse),
                Input::NoticeShown(opening, prompt) => Turn::NoticeShown(opening, prompt),
                Input::ChooseLibrary(path) => Turn::ChooseLibrary(path),
                Input::ChooseZotero => Turn::ChooseZotero,
                Input::Discover => Turn::Discover,
                Input::StartPractice => {
                    if self.practice.get() || !self.sample_button.is_visible() {
                        continue;
                    }
                    self.practice.set(true);
                    self.sample_button.set_visible(false);
                    self.applying_query.set(true);
                    self.search.set_text("");
                    self.applying_query.set(false);
                    Turn::PracticeOpen
                }
                Input::Edit(intent) => Turn::Edit(intent),
                Input::EditReference(index) => {
                    if self.entries.borrow().get(index).is_none() {
                        continue;
                    }
                    let Some(ticket) = self.ticket.borrow().as_ref().map(|preview| PickerFormsRequest {
                        ticket: preview.ticket.clone(),
                        content_hash: preview.content_hash.clone(),
                        item: index,
                    }) else {
                        self.open_editor(index, None);
                        continue;
                    };
                    Turn::Forms(ticket)
                }
                Input::Command(command) => match command {
                    PickerActionId::Page => {
                        if self.close_details() {
                            continue;
                        }
                        let len = self.entries.borrow().len();
                        if len > 0 {
                            self.pending.borrow_mut().push_front(Input::EditReference(len - 1));
                        }
                        continue;
                    }
                    PickerActionId::Toggle => {
                        let Some(item) = self.highlighted.borrow().clone() else {
                            continue;
                        };
                        Turn::Edit(PickerIntent::Toggle { item })
                    }
                    PickerActionId::Undo => Turn::Edit(PickerIntent::Undo),
                    PickerActionId::Redo => Turn::Edit(PickerIntent::Redo),
                    PickerActionId::StartOver if self.start_over.is_enabled() => Turn::Edit(PickerIntent::StartOver),
                    PickerActionId::KeepOrder => {
                        let Some(on) = self.ordering.get() else { continue };
                        Turn::Edit(PickerIntent::KeepOrder { on: !on })
                    }
                    _ => continue,
                },
                Input::Search(query) if self.practice.get() => Turn::Practice(PickerPracticeRequest::Type { query }),
                Input::Move(step) if self.practice.get() => Turn::Practice(PickerPracticeRequest::Move { step }),
                Input::Highlight(item) if self.practice.get() => {
                    Turn::Practice(PickerPracticeRequest::Highlight { item })
                }
                Input::Search(query) => Turn::Search(query),
                Input::Move(step) => Turn::Move(step),
                Input::Highlight(item) => Turn::Highlight(item),
                Input::UseFormat(id) => Turn::UseFormat(id),
                Input::FormatPreview => {
                    let Some(request) = self.format.preview_request() else {
                        continue;
                    };
                    Turn::FormatPreview(request)
                }
                Input::WhyFormat => {
                    let Some(request) = self.format.why_request() else {
                        continue;
                    };
                    Turn::WhyFormat(request)
                }
                Input::Peek(item) => {
                    if self.peek.borrow().as_ref().is_none_or(|(shown, _)| *shown != item) {
                        continue;
                    }
                    Turn::Peek(PickerPeekRequest {
                        revision: self.revision.get(),
                        item,
                    })
                }
                Input::Diagnostics(shortcut) => Turn::Diagnostics(shell_facts(shortcut)),
                Input::ChangeFormat(request) => Turn::ChangeFormat(request),
                Input::Online(PickerActionId::CopyOnlineResult) => {
                    self.copy_online_result();
                    continue;
                }
                Input::Online(command) => Turn::Online(command),
                Input::Submit {
                    seen,
                    activated_row,
                    copy_only,
                    shown,
                } => {
                    if self.practice.get() {
                        if !copy_only && self.practice_can_complete.get() {
                            self.request(Turn::Practice(PickerPracticeRequest::Complete), stream);
                            return;
                        }
                        continue;
                    }
                    // A summon's reply can replace the rows a double-click chose from.
                    let seen_now = seen.is_some() && *self.highlighted.borrow() == seen;
                    if activated_row && !seen_now {
                        continue;
                    }
                    if !copy_only && self.palette.borrow().is_some() {
                        self.request(Turn::RunPalette(seen.filter(|_| activated_row)), stream);
                        return;
                    }
                    if !copy_only && let Some((primary, true)) = *self.practice_action.borrow() {
                        match primary {
                            PickerActionId::Practice => self.pending.borrow_mut().push_front(Input::StartPractice),
                            PickerActionId::ChooseLibrary | PickerActionId::LocateLibrary => {
                                self.choose_library.emit_clicked()
                            }
                            _ => self.announce_status(),
                        }
                        continue;
                    }
                    if !seen_now && !self.citation_decided.get() {
                        self.announce_status();
                        continue;
                    }
                    let Some(ticket) = self.ticket.take() else {
                        self.announce_status();
                        continue;
                    };
                    let (shown, shown_reason) = shown.unwrap_or((DeliveryAction::Copy, None));
                    let intent = if copy_only {
                        DeliveryIntent::Copy {}
                    } else {
                        DeliveryIntent::Return {
                            shown,
                            shown_reason,
                            refusal: (!self.paste_ready()).then_some(CopyReason::PasteUnavailable),
                        }
                    };
                    Turn::Copy(ticket, glib::uuid_string_random().replace('-', ""), intent)
                }
            };
            self.request(turn, stream);
            return;
        }
    }

    fn request(self: &Rc<Self>, turn: Turn, mut stream: Stream) {
        let submitted_query = self.search.text();
        let submitted_revision = self.search_revision.get();
        let summoning = matches!(turn, Turn::Open { summoned: true, .. });
        let choosing_library = matches!(turn, Turn::ChooseLibrary(_) | Turn::ChooseZotero);
        let sets_query = matches!(turn, Turn::RunPalette(_) | Turn::Edit(_));
        let reading_settings = matches!(turn, Turn::ReadSettings | Turn::Discover);
        let previewing_format = matches!(turn, Turn::FormatPreview(_) | Turn::WhyFormat(_));
        let editing = match &turn {
            Turn::Forms(request) => Some(request.item),
            _ => None,
        };
        let changing_preference = matches!(
            turn,
            Turn::SetPreference(..)
                | Turn::SetEditorEndpoint(_)
                | Turn::SetKey(..)
                | Turn::OpenSettingsFile
                | Turn::ResetSettings
                | Turn::UndoReset(_)
        );
        let presentation = self.presentation.get();
        if !choosing_library && !reading_settings && !changing_preference && !previewing_format && editing.is_none() {
            self.ticket.take();
            self.copy.set_sensitive(false);
        }
        let picker = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let started = Instant::now();
            let reply = gio::spawn_blocking(move || {
                let reply = stream.turn(turn);
                (stream, reply)
            })
            .await;
            let Some(picker) = picker.upgrade().filter(|picker| !picker.closed.get()) else {
                return;
            };
            let Ok((mut stream, reply)) = reply else {
                picker.connection_lost(summoning);
                return;
            };
            match reply {
                Ok(Reply::Copy(grant)) => {
                    let to_editor = grant.editor.is_some();
                    picker.editor_delivering.set(to_editor);
                    let pasting = grant.plan.action == DeliveryAction::Paste;
                    let text = grant.text;
                    // The engine holds its checked delivery only through the ack deadline.
                    let current = picker.presentation.get() == presentation
                        && picker.search_revision.get() == submitted_revision
                        && started.elapsed() < Duration::from_millis(PASTE_DEADLINE_MS);
                    let copied = current
                        && grant.editor.as_ref().is_none_or(|editor| editor.copy)
                        && !text.contains('\0')
                        && picker
                            .search
                            .clipboard()
                            .set_content(Some(&citation_content(
                                &text,
                                grant.html.as_deref(),
                                grant.rtf.as_deref(),
                            )))
                            .is_ok();
                    let accepted = copied || current && grant.plan.action == DeliveryAction::SendToEditor;
                    let mut receipt_presentation = presentation;
                    let mut hid = false;
                    let mut effect = if copied {
                        DeliveryEffect::Copied {
                            reason: if pasting {
                                Some(CopyReason::PasteUnavailable)
                            } else {
                                grant.plan.reason
                            },
                        }
                    } else {
                        DeliveryEffect::WriteFailed {}
                    };
                    if copied
                        && pasting
                        && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                    {
                        picker.hide();
                        let keyboard = picker.delivery.keyboard.borrow().clone();
                        let display = picker.search.display();
                        picker.delivery.focus.handoff();
                        window.set_visible(false);
                        hid = true;
                        receipt_presentation = picker.presentation.get();
                        let pasted = picker
                            .delivery
                            .focus
                            .paste(
                                &display,
                                keyboard.as_deref(),
                                started + Duration::from_millis(PASTE_DEADLINE_MS),
                                || {
                                    !window.is_visible()
                                        && !picker.closed.get()
                                        && picker.delivery.enabled.get()
                                        && picker.presentation.get() == receipt_presentation
                                },
                            )
                            .await;
                        // Nothing sent leaves only a copy; keys sent in part may have pasted.
                        effect = match pasted {
                            desktop_focus::Paste::Sent => DeliveryEffect::PasteSent {},
                            desktop_focus::Paste::Refused(reason) => DeliveryEffect::Copied { reason: Some(reason) },
                            desktop_focus::Paste::Partial => DeliveryEffect::Unknown {
                                uncertainty: PasteUncertainty::PartialInput,
                            },
                        };
                    }
                    let ack = gio::spawn_blocking(move || {
                        let request = (!to_editor).then(|| PickerDeliveryReceiptRequest {
                            effect,
                            attempted_paste: pasting,
                            target_label: grant.plan.target_label,
                            language: catalogue::language(),
                        });
                        let receipt = stream.acknowledge(accepted, request);
                        (stream, receipt)
                    })
                    .await;
                    if picker.closed.get() {
                        return;
                    }
                    let same_presentation = picker.presentation.get() == receipt_presentation;
                    if to_editor {
                        picker.editor_delivering.set(false);
                        picker.editor.set(None);
                        match ack {
                            Ok((stream, Ok(_))) => {
                                if same_presentation
                                    && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                                {
                                    picker.hide();
                                    window.set_visible(false);
                                }
                                if picker.search_revision.get() == submitted_revision {
                                    picker.search.set_text("");
                                }
                                picker.stream.set(Some(stream));
                                picker.next();
                            }
                            Ok((stream, Err(error))) if error.kind() == io::ErrorKind::InvalidInput => {
                                if same_presentation {
                                    picker.toast.add_toast(adw::Toast::new(&error.to_string()));
                                    picker.search_changed();
                                }
                                picker.stream.set(Some(stream));
                                picker.next();
                            }
                            _ => picker.connection_lost(false),
                        }
                        return;
                    }
                    if picker.search_revision.get() == submitted_revision {
                        if copied && !submitted_query.is_empty() {
                            picker.search.set_text("");
                        } else {
                            picker.search_changed();
                        }
                        if copied && same_presentation {
                            picker.search.grab_focus();
                        }
                    }
                    if let Ok((stream, Ok(receipt))) = ack {
                        if same_presentation && let Some(receipt) = receipt {
                            picker.toast.add_toast(adw::Toast::new(&receipt.text));
                            if hid
                                && !matches!(receipt.effect, DeliveryEffect::PasteSent {})
                                && let Some(app) = gio::Application::default()
                            {
                                let notice = gio::Notification::new(&word("picker-native-app"));
                                notice.set_body(Some(&receipt.text));
                                app.send_notification(Some("delivery"), &notice);
                            }
                        }
                        picker.stream.set(Some(stream));
                        picker.next();
                    } else {
                        picker.connection_lost(false);
                    }
                }
                Ok(Reply::Settings(saved)) => {
                    picker.settings_saved(&saved);
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::SettingsFile(file)) => {
                    if let Some(view) = picker.settings.get() {
                        view.open_file(&file);
                    }
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::Opened(opened, saved)) => {
                    picker.practice.set(false);
                    picker.practice_status.set_visible(false);
                    picker.delivery.enabled.set(opened.paste_enabled);
                    picker.apply_look(opened.appearance, opened.density, opened.text_size);
                    tray::set_library(opened.libraries.first().map(|library| {
                        if library.condition == PickerLibraryCondition::Ready {
                            tray::Library::Ready {
                                name: library.name.clone(),
                                opens: library.file.is_some(),
                            }
                        } else {
                            let missing = library.condition == PickerLibraryCondition::Missing;
                            let fallback = if missing {
                                catalogue::text("picker-native-library-missing", None, &[("name", &library.name)])
                            } else {
                                catalogue::text("picker-native-library-unreadable", None, &[("name", &library.name)])
                            };
                            tray::Library::Problem {
                                text: opened
                                    .status
                                    .iter()
                                    .find(|status| status.kind == PickerStatusKind::Library)
                                    .map(|status| status.text.clone())
                                    .or(fallback)
                                    .unwrap_or_else(|| library.name.clone()),
                                missing: missing.then(|| library.name.clone()),
                            }
                        }
                    }));
                    picker
                        .library_file
                        .replace(opened.libraries.first().and_then(|library| library.file.clone()));
                    picker.restarted.set(false);
                    let new_connection = picker.new_connection.replace(false);
                    // Settings open beside the picker show what the engine now reads.
                    let refresh = saved.is_none() && picker.settings.get().is_some_and(|view| view.is_visible());
                    let needs_library = opened
                        .libraries
                        .first()
                        .is_none_or(|library| library.condition != PickerLibraryCondition::Ready);
                    if let Some(saved) = saved {
                        picker.file.take();
                        picker.pending.borrow_mut().retain(|input| {
                            matches!(
                                input,
                                Input::ReadSettings
                                    | Input::SetPreference(..)
                                    | Input::SetEditorEndpoint(_)
                                    | Input::SetKey(..)
                                    | Input::OpenSettingsFile
                                    | Input::ResetSettings
                                    | Input::UndoReset(_)
                            )
                        });
                        picker.search.set_text("");
                        picker.settings_saved(&saved);
                    }
                    if refresh {
                        picker.enqueue(Input::ReadSettings);
                    }
                    picker.search.set_sensitive(true);
                    if picker.row_item_type.replace(opened.row_item_type) != opened.row_item_type {
                        picker.section_heads.borrow_mut().clear();
                    }
                    picker.library_extensions.replace(opened.library_extensions);
                    picker.locators.replace(opened.locators);
                    picker.forms.replace(opened.forms);
                    picker.format.load(
                        &opened.formats,
                        glib::clone!(
                            #[weak]
                            picker,
                            move || picker.queue_format_preview()
                        ),
                    );
                    picker.choose_library.set_visible(needs_library);
                    picker.choose_library.set_sensitive(true);
                    if picker.settings.get().is_none_or(|view| !view.is_visible())
                        && picker.welcome.get().is_none_or(|view| !view.is_visible())
                    {
                        if needs_library
                            && !opened.state.screen.empty.as_ref().is_some_and(|empty| {
                                empty
                                    .primary
                                    .as_ref()
                                    .is_some_and(|primary| primary.id == PickerActionId::Practice)
                            })
                        {
                            picker.choose_library.grab_focus();
                        } else if choosing_library || summoning {
                            picker.search.grab_focus();
                        }
                    }
                    // A warm engine decides what an opening resumes, an old search or none.
                    // A new connection lost the search, so it is sent again. Text typed
                    // while it opened is the person's and is sent after.
                    let searching = picker
                        .pending
                        .borrow()
                        .iter()
                        .any(|input| matches!(input, Input::Search(_)));
                    if summoning && !searching && picker.search.text() != opened.state.query {
                        if new_connection {
                            picker.search_changed();
                        } else {
                            picker.applying_query.set(true);
                            picker.search.set_text(&opened.state.query);
                            picker.search.set_position(-1);
                            picker.applying_query.set(false);
                        }
                    }
                    if let Some(first_open) = picker.first_open.take() {
                        let no_library = opened.libraries.is_empty();
                        first_open(no_library);
                        picker.enqueue(Input::ReadSettings);
                    }
                    picker.present_reply(opened.state, stream);
                }
                Ok(Reply::State(mut state)) => {
                    let current =
                        picker.search_revision.get() == submitted_revision && picker.presentation.get() == presentation;
                    if !current {
                        state.palette_effect = None;
                    }
                    if sets_query && current && picker.search.text() != state.query {
                        picker.applying_query.set(true);
                        picker.search.set_text(&state.query);
                        picker.applying_query.set(false);
                    }
                    picker.present_reply(*state, stream);
                }
                Ok(Reply::Practice(result)) => {
                    if !picker.practice.get() {
                        picker.stream.set(Some(stream));
                        picker.next();
                        return;
                    }
                    if picker.search.text() == result.state.query {
                        let show = result
                            .completed
                            .as_deref()
                            .or_else(|| result.preview.as_ref().map(|preview| preview.text.as_str()));
                        let label = word(if result.completed.is_some() {
                            "picker-native-practice-result"
                        } else {
                            "setup-sample-title"
                        });
                        let line = show.map_or(label.clone(), |text| format!("{label}\n{text}"));
                        picker.practice_status.set_text(&line);
                        picker.practice_status.set_visible(true);
                        let can_complete = result.preview.is_some() && result.completed.is_none();
                        picker.practice_can_complete.set(can_complete);
                        let done = result.completed.is_some();
                        picker.practice_button.set_label(&word(if done {
                            "setup-own-library"
                        } else {
                            "picker-native-practice-confirm"
                        }));
                        picker.practice_button.set_visible(can_complete || done);
                        picker.choose_library.set_label(&word("setup-own-library"));
                        picker.choose_library.set_visible(true);
                    }
                    picker.present_reply(result.state, stream);
                }
                Ok(Reply::Forms(forms)) => {
                    if let Some(index) = editing.filter(|_| {
                        picker.search_revision.get() == submitted_revision && picker.presentation.get() == presentation
                    }) {
                        picker.open_editor(index, Some(&forms));
                    }
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::FormatPreview(request, result)) => {
                    picker.format.show_preview(
                        &request,
                        result.citation.as_ref().map(|citation| citation.text.as_str()),
                    );
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::Diagnostics(text)) => {
                    // GNOME lets only the focused app set the clipboard, so the picker shows first.
                    let copied = picker
                        .search
                        .root()
                        .and_downcast::<gtk::Window>()
                        .is_some_and(|window| {
                            window.is_visible() && {
                                picker.search.display().clipboard().set_text(&text);
                                true
                            }
                        });
                    picker.toast.add_toast(adw::Toast::new(&word(if copied {
                        "picker-native-diagnostics-copied"
                    } else {
                        "picker-native-request-failed"
                    })));
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::Peek(request, result)) => {
                    let current = picker.revision.get() == request.revision
                        && picker
                            .peek
                            .borrow()
                            .as_ref()
                            .is_some_and(|(shown, _)| *shown == request.item);
                    if current && result.pending {
                        // The citation is still rendering: ask again for the same revision.
                        let item = request.item.clone();
                        glib::timeout_add_local_once(
                            Duration::from_millis(35),
                            glib::clone!(
                                #[weak]
                                picker,
                                move || picker.enqueue(Input::Peek(item))
                            ),
                        );
                    } else if current {
                        picker.show_peek_text(&result);
                    }
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::WhyFormat(request, result)) => {
                    if picker.presentation.get() == presentation && picker.search_revision.get() == submitted_revision {
                        picker.format.show_why(
                            request,
                            result,
                            glib::clone!(
                                #[weak]
                                picker,
                                move |id| picker.enqueue(Input::Edit(PickerIntent::UseFormat { id }))
                            ),
                            glib::clone!(
                                #[weak]
                                picker,
                                move |request| picker.enqueue(Input::ChangeFormat(request))
                            ),
                        );
                    }
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                    picker.stream.set(Some(stream));
                    if let Some(index) = editing {
                        if picker.search_revision.get() == submitted_revision
                            && picker.presentation.get() == presentation
                        {
                            picker.open_editor(index, None);
                        }
                    } else if reading_settings {
                        if let Some(view) = picker.settings.get() {
                            view.unavailable();
                        }
                        if let Some(view) = picker.welcome.get() {
                            view.unavailable();
                        }
                    } else if changing_preference {
                        if let Some(view) = picker.settings.get() {
                            view.rejected_preference();
                        }
                    } else if choosing_library {
                        picker.choose_library.set_sensitive(true);
                        if let Some(view) = picker.welcome.get().filter(|view| view.is_visible()) {
                            view.library.reject(&error.to_string());
                        } else if let Some(view) = picker.settings.get().filter(|view| view.is_visible()) {
                            view.library.reject(&error.to_string());
                        } else {
                            picker.show_library_problem(&error.to_string());
                        }
                    } else if !previewing_format && picker.search.text() == submitted_query {
                        // The engine's own words for what it refused.
                        picker.set_status(&error.to_string());
                    }
                    picker.next();
                }
                Err(_) => picker.connection_lost(summoning),
            }
        });
    }

    fn present_reply(self: &Rc<Self>, mut state: PickerState, stream: Stream) {
        if self.search.text() != state.query {
            self.stream.set(Some(stream));
            self.next();
            return;
        }

        self.format.show_ranked(
            state.format_choices.as_ref(),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move || picker.queue_format_preview()
            ),
        );
        self.format
            .confirm(state.format.as_deref(), &state.screen, state.revision);
        self.revision.set(state.revision);
        self.keyboard_help.replace(std::mem::take(&mut state.screen.keys));
        self.search.set_placeholder_text(state.screen.search_prompt.as_deref());
        if self.format.preview_request().is_some() {
            self.queue_format_preview();
        }
        self.start_over
            .set_enabled(action(&state.screen, PickerActionId::StartOver).is_some_and(|action| action.enabled));
        self.citation_decided.set(state.citation_decided);
        self.ordering.set(
            action(&state.screen, PickerActionId::KeepOrder)
                .filter(|action| action.enabled)
                .map(|_| state.keep_order),
        );
        self.delivery_shown.set(Some((
            state.screen.delivery_plan.action,
            state.screen.delivery_plan.reason,
        )));
        let empty = state.screen.empty.as_ref();
        self.practice_action.replace(empty.and_then(|empty| {
            empty.primary.as_ref().map(|primary| {
                (
                    primary.id,
                    matches!(
                        state.screen.enter_action,
                        Some(ibis_core::contract::picker::PickerEnterAction::Recovery)
                    ),
                )
            })
        }));
        if !self.practice.get() {
            let sample = empty
                .and_then(|empty| empty.primary.as_ref())
                .filter(|primary| primary.id == PickerActionId::Practice);
            self.sample_button.set_visible(sample.is_some());
            if let Some(sample) = sample {
                self.sample_button.set_label(&sample.label);
            }
            let offered: Vec<&PickerAction> = empty
                .into_iter()
                .flat_map(|empty| [empty.primary.as_ref(), empty.secondary.as_ref()])
                .flatten()
                .filter(|action| action.id != PickerActionId::Practice)
                .collect();
            let choose = offered
                .iter()
                .find(|action| matches!(action.id, PickerActionId::ChooseLibrary | PickerActionId::LocateLibrary));
            self.choose_library.set_visible(choose.is_some());
            if let Some(action) = choose {
                self.choose_library.set_label(&action.label);
                self.locating.set(action.id == PickerActionId::LocateLibrary);
            }
            // The engine's other choices, as on the Mac: Choose beside Locate, Open Library, Clear Search.
            let mut others = offered
                .iter()
                .filter(|action| choose.is_none_or(|choose| choose.id != action.id) && runs_from_empty(action.id));
            for (button, slot) in self.empty_others.iter().zip(&self.empty_other_actions) {
                let other = others.next();
                button.set_visible(other.is_some());
                slot.set(other.map(|action| action.id));
                if let Some(action) = other {
                    button.set_label(&action.label);
                    button.set_sensitive(action.enabled);
                }
            }
        }
        self.copy_keys.replace(
            action(&state.screen, PickerActionId::Copy)
                .into_iter()
                .flat_map(|copy| &copy.keys)
                .filter_map(|key| Binding::parse(key))
                .collect(),
        );
        self.action_keys.replace(
            // Escape's steps stay with Escape, and the keys in `keys::ACTIONS` are the app's.
            [
                PickerActionId::Page,
                PickerActionId::Toggle,
                PickerActionId::Undo,
                PickerActionId::Redo,
                PickerActionId::KeepOrder,
                PickerActionId::StartOver,
                PickerActionId::Format,
                PickerActionId::Reload,
                PickerActionId::LocateLibrary,
            ]
            .into_iter()
            .filter_map(|id| {
                action(&state.screen, id)
                    .filter(|action| action.enabled)
                    .map(|action| (id, action.keys.iter().filter_map(|key| Binding::parse(key)).collect()))
            })
            .collect(),
        );
        self.submit_keys.replace(
            action(&state.screen, PickerActionId::Deliver)
                .into_iter()
                .flat_map(|deliver| &deliver.keys)
                .filter_map(|key| Binding::parse(key))
                .collect(),
        );
        self.show_online_actions(&state);
        self.details_button
            .set_visible(!self.practice.get() && !state.citation.is_empty());
        let added = state.citation.len();
        self.reference_count.set_visible(added > 1);
        if added > 1 {
            self.reference_count.set_text(
                &catalogue::text("picker-native-reference-count", None, &[("count", &added.to_string())])
                    .unwrap_or_default(),
            );
        }
        self.entries.replace(state.citation);
        self.offered_forms.replace(state.forms);
        let palette = state.palette.is_some();
        self.palette.replace(state.palette);
        let notice = state.screen.notice.clone();
        if let Some(notice) = &notice
            && let Some(prompt) = notice.prompt
            && self.search.is_mapped()
            && self.welcome.get().is_none_or(|view| !view.is_visible())
            && self.settings.get().is_none_or(|view| !view.is_visible())
            && self.shown_notice.get() != Some((notice.opening, prompt))
        {
            self.shown_notice.set(Some((notice.opening, prompt)));
            self.pending
                .borrow_mut()
                .push_front(Input::NoticeShown(notice.opening, prompt));
        }
        let remark = notice
            .as_ref()
            .is_some_and(|notice| matches!(notice.kind, PickerNoticeKind::Remark));
        self.show_notice_controls(notice.as_ref());
        let notice = notice.map(|notice| notice.text);
        let highlight_changed = *self.highlighted.borrow() != state.highlight;
        self.highlighted.replace(state.highlight.clone());
        let (rows, heads) = section_rows(std::mem::take(&mut state.screen.sections));
        let highlight = state.highlight.and_then(|id| rows.iter().position(|row| row.id == id));
        self.accept_row_input.set(false);
        // An added row shows a check, as on the Mac.
        let marked: Vec<(ItemRef, Option<String>)> = self
            .entries
            .borrow()
            .iter()
            .filter(|entry| entry.added)
            .map(|entry| (entry.row.id.clone(), entry.note.clone()))
            .collect();
        let results_changed =
            *self.rows.borrow() != rows || *self.section_heads.borrow() != heads || *self.marked.borrow() != marked;
        if results_changed {
            while let Some(row) = self.results.row_at_index(0) {
                self.results.remove(&row);
            }
            self.section_heads.replace(heads);
            for row in &rows {
                let mark = marked.iter().find(|(id, _)| *id == row.id).filter(|_| !palette);
                self.results.append(&make_row(
                    row,
                    palette,
                    mark.is_some(),
                    mark.and_then(|(_, note)| note.as_deref()),
                    !palette && self.row_item_type.get(),
                ));
            }
            self.rows.replace(rows);
            self.marked.replace(marked);
            if !palette {
                self.fit_band();
            }
        }
        let row = highlight.and_then(|index| self.results.row_at_index(index as i32));
        self.results.select_row(row.as_ref());
        // Peek follows the highlight, as Quick Look follows the selection.
        if self.peek.borrow().is_some() {
            self.show_peek();
        }
        self.accept_row_input.set(true);
        if results_changed || highlight_changed {
            if let Some(row) = &row {
                self.search
                    .update_relation(&[gtk::accessible::Relation::ActiveDescendant(row.upcast_ref())]);
            } else {
                self.search.reset_relation(gtk::AccessibleRelation::ActiveDescendant);
            }
        }
        if let Some((bounds, adjustment)) = row
            .and_then(|row| row.compute_bounds(&self.results))
            .zip(self.results.adjustment())
        {
            adjustment.clamp_page(f64::from(bounds.y()), f64::from(bounds.y() + bounds.height()));
        }

        let changed_notice = notice.as_deref().filter(|text| self.status.text() != *text);
        let hint = state
            .reads_as
            .as_deref()
            .filter(|text| Some(*text) != notice.as_deref());
        let changed_hint = hint.filter(|text| self.hint.text() != *text);
        if self.hint.text() != hint.unwrap_or_default() {
            self.hint.set_text(hint.unwrap_or_default());
            self.hint.set_visible(hint.is_some());
        }
        self.set_status(notice.as_deref().unwrap_or_default());
        let empty_title = state
            .screen
            .empty
            .as_ref()
            .map(|empty| empty.title.as_str())
            // The empty screen keeps its heading under a footer status, as on the Mac.
            .filter(|title| notice.as_deref() != Some(*title));
        self.empty_title.set_text(empty_title.unwrap_or_default());
        self.empty_title.set_visible(empty_title.is_some());
        let detail = state
            .screen
            .empty
            .as_ref()
            .and_then(|empty| empty.detail.as_deref())
            .filter(|detail| notice.as_deref() != Some(*detail));
        self.empty_detail.set_text(detail.unwrap_or_default());
        self.empty_detail.set_visible(detail.is_some());
        // Screen readers hear how many results a new search found, as on the Mac.
        let count = state.count_label.filter(|_| !palette);
        let changed_count = (*self.count_label.borrow() != count).then(|| count.clone()).flatten();
        self.count_label.replace(count);
        self.announce(
            &changed_notice
                .into_iter()
                .chain(changed_hint)
                .chain(changed_count.as_deref())
                .collect::<Vec<_>>()
                .join("\n"),
        );
        if remark && changed_notice.is_some() {
            let status = self.status.downgrade();
            let text = self.status.text();
            glib::timeout_add_seconds_local_once(8, move || {
                if let Some(status) = status.upgrade().filter(|status| status.text() == text) {
                    status.set_text("");
                    status.set_visible(false);
                }
            });
        }
        let preview_text = state
            .screen
            .preview
            .as_ref()
            .map_or("", |preview| preview.text.as_str());
        // Italic titles and other styling show as they will paste, as on the Mac.
        match state
            .screen
            .preview
            .as_ref()
            .and_then(|preview| display_markup(&preview.display, &preview.text))
        {
            Some(markup) => self.preview.set_markup(&markup),
            None => self.preview.set_text(preview_text),
        }
        let warnings = state.screen.preview.as_ref().map(|preview| {
            preview
                .warnings
                .iter()
                .map(|warning| warning.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        });
        let warnings = warnings.as_deref().unwrap_or_default();
        self.preview
            .set_tooltip_text((!warnings.is_empty()).then_some(warnings));
        self.details_button.update_property(&[
            gtk::accessible::Property::Label(preview_text),
            gtk::accessible::Property::Description(warnings),
        ]);
        if let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() {
            for (id, name) in keys::ACTIONS {
                let accels: Vec<String> = action(&state.screen, id)
                    .map(|action| action.keys.iter().filter_map(|key| keys::accelerator(key)).collect())
                    .unwrap_or_default();
                let accels: Vec<&str> = accels.iter().map(String::as_str).collect();
                app.set_accels_for_action(name, &accels);
            }
        }
        let copy = action(&state.screen, PickerActionId::Copy);
        if let Some(deliver) = action(&state.screen, PickerActionId::Deliver) {
            self.copy.set_label(&deliver.label);
        }
        let ticket = state.screen.preview.filter(|_| copy.is_some_and(|copy| copy.enabled));
        self.copy.set_sensitive(ticket.is_some());
        // Before any library, the empty list holds the choices; the bar has nothing to send.
        let bar = !self.practice.get() && state.screen.show_action_row;
        self.copy.set_visible(bar && ticket.is_some());
        self.format.button.set_visible(bar);
        self.menu.set_visible(bar);
        self.ticket.replace(ticket);
        self.stream.set(Some(stream));
        if let Some(effect) = state.palette_effect {
            self.perform_palette_effect(effect);
        }
        self.next();
    }

    fn perform_palette_effect(self: &Rc<Self>, effect: PickerPaletteEffect) {
        use PickerActionId::*;
        if let Some(uri) = effect.uri {
            if gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>).is_err() {
                self.set_status(&word("picker-native-request-failed"));
            }
            return;
        }
        match effect.action {
            Copy | Deliver => self.pending.borrow_mut().push_front(Input::Submit {
                seen: self.highlighted.borrow().clone(),
                activated_row: false,
                copy_only: effect.action == Copy,
                shown: self.delivery_shown.get(),
            }),
            CopyOnlineResult => self.copy_online_result(),
            Settings => {
                if let Some(app) = gio::Application::default() {
                    app.activate_action("settings", None);
                }
            }
            Page => self.pending.borrow_mut().push_front(Input::Command(Page)),
            Format | WhyFormat => {
                if self.format.button.is_sensitive() {
                    self.format.button.popup();
                    if effect.action == WhyFormat {
                        self.pending.borrow_mut().push_front(Input::WhyFormat);
                    }
                }
            }
            Reload => self.pending.borrow_mut().push_front(Input::Reload),
            _ => self.run_command(effect.action),
        }
    }

    fn show_online_actions(self: &Rc<Self>, state: &PickerState) {
        self.online_result.replace(
            state
                .screen
                .notice
                .as_ref()
                .filter(|notice| matches!(notice.kind, PickerNoticeKind::OnlineResult))
                .filter(|_| action(&state.screen, PickerActionId::CopyOnlineResult).is_some_and(|copy| copy.enabled))
                .map(|notice| notice.text.clone()),
        );
        while let Some(child) = self.online_actions.first_child() {
            self.online_actions.remove(&child);
        }
        // Every command that can run now, grouped as the engine groups them, as the Mac's Actions menu.
        let mut group = None;
        for action in state
            .screen
            .actions
            .iter()
            .filter(|action| action.enabled && runs_from_menu(action.id))
        {
            if action.group != group {
                if self.online_actions.first_child().is_some() {
                    self.online_actions
                        .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                }
                if let Some(name) = &action.group {
                    self.online_actions.append(
                        &gtk::Label::builder()
                            .label(name)
                            .xalign(0.0)
                            .accessible_role(gtk::AccessibleRole::Heading)
                            .css_classes(["caption-heading", "dim-label", "ibis-menu-heading"])
                            .build(),
                    );
                }
                group = action.group.clone();
            }
            let key = action.keys.first().map(|key| keys::shown(key));
            let button = menu_item_with_key(&action.label, key.as_deref());
            let command = action.id;
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| {
                    picker.menu.popdown();
                    picker.search.grab_focus();
                    picker.run_command(command);
                }
            ));
            self.online_actions.append(&button);
        }
        let visible = self.online_actions.first_child().is_some();
        if visible {
            self.online_actions
                .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
        self.online_actions.set_visible(visible);
    }

    /// A notice's fix, when it names a command this picker runs, and Dismiss when the engine allows it.
    fn show_notice_controls(&self, notice: Option<&PickerNotice>) {
        let fix = notice
            .filter(|notice| notice.command.is_some_and(runs_from_notice))
            .map(|notice| {
                notice.action_label.clone().unwrap_or_else(|| {
                    notice
                        .command
                        .map(|command| word(ibis_engine::keys::label_id(command)))
                        .unwrap_or_default()
                })
            })
            .filter(|label| !label.is_empty());
        self.notice_fix.set_visible(fix.is_some());
        if let Some(label) = fix {
            self.notice_fix.set_label(&label);
        }
        let dismissible = notice.is_some_and(|notice| {
            notice.dismissible && (notice.prompt.is_some() || matches!(notice.kind, PickerNoticeKind::OnlineResult))
        });
        self.notice_dismiss.set_visible(dismissible);
        self.notice.replace(notice.cloned());
    }

    fn answer_notice(self: &Rc<Self>) {
        let Some(notice) = self.notice.borrow().clone() else {
            return;
        };
        if let Some(prompt) = notice.prompt {
            self.enqueue(Input::Edit(PickerIntent::NoticeFeedback {
                opening: notice.opening,
                prompt,
                feedback: NoticeFeedback::Answered,
            }));
        }
        if let Some(command) = notice.command {
            self.run_command(command);
        }
        self.search.grab_focus();
    }

    fn dismiss_notice(self: &Rc<Self>) {
        let Some(notice) = self.notice.borrow().clone() else {
            return;
        };
        if matches!(notice.kind, PickerNoticeKind::OnlineResult) {
            self.enqueue(Input::Edit(PickerIntent::DismissOnlineResult));
        } else if let Some(prompt) = notice.prompt {
            self.enqueue(Input::Edit(PickerIntent::NoticeFeedback {
                opening: notice.opening,
                prompt,
                feedback: NoticeFeedback::Dismissed,
            }));
        }
        self.search.grab_focus();
    }

    fn show_keyboard_help(&self) {
        let text = self
            .keyboard_help
            .borrow()
            .iter()
            .map(|row| {
                let keys = row
                    .keys
                    .iter()
                    .map(|key| keys::shown(key))
                    .collect::<Vec<_>>()
                    .join(" / ");
                format!("{}    {keys}", row.label)
            })
            .collect::<Vec<_>>()
            .join("\n");
        let dialog = adw::AlertDialog::new(Some(&word("picker-keyboard-help")), Some(&text));
        dialog.add_response("close", &word("picker-native-close-window"));
        dialog.set_close_response("close");
        if let Some(window) = self.search.root().and_downcast::<gtk::Window>() {
            dialog.present(Some(&window));
        }
    }

    /// Run one engine command chosen from Actions, as its key would.
    fn run_command(self: &Rc<Self>, command: PickerActionId) {
        use PickerActionId::*;
        match command {
            _ if PickerActionId::ONLINE.contains(&command) => self.enqueue(Input::Online(command)),
            Page | Toggle | Undo | Redo | KeepOrder | StartOver => self.enqueue(Input::Command(command)),
            Peek => self.toggle_peek(),
            KeyboardHelp => self.show_keyboard_help(),
            Format => self.format.button.popup(),
            ClearSearch => self.search.set_text(""),
            ChooseLibrary => self.open_chooser(false),
            LocateLibrary => self.open_chooser(true),
            OpenSource => self.open_source(),
            Reload => self.enqueue(Input::Reload),
            LargerText => self.step_text_size(1),
            SmallerText => self.step_text_size(-1),
            ResetTextSize => self.save_text_size(TextSize::Default),
            _ => {}
        }
    }

    /// Choose a library file. Locating a missing one starts in its old folder.
    fn open_chooser(self: &Rc<Self>, locate: bool) {
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let folder = locate
            .then(|| self.library_file.borrow().clone())
            .flatten()
            .and_then(|file| std::path::Path::new(&file).parent().map(gio::File::for_path))
            .filter(|folder| folder.query_exists(gio::Cancellable::NONE));
        settings::choose_file(
            &window,
            &self.library_extensions.borrow(),
            folder.as_ref(),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |choice| match choice {
                    settings::FileChoice::Selected(path) => picker.choose_source(path),
                    settings::FileChoice::Unavailable =>
                        picker.show_library_problem(&word("picker-native-request-failed")),
                    settings::FileChoice::Dismissed => {
                        picker.choose_library.grab_focus();
                    }
                }
            ),
        );
    }

    /// Open the library file in its own app, or Zotero when the library is Zotero's.
    fn open_source(&self) {
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        if let Some(file) = self.library_file.borrow().as_ref() {
            gtk::FileLauncher::new(Some(&gio::File::for_path(file))).launch(
                Some(&window),
                gio::Cancellable::NONE,
                |_| {},
            );
        } else if let Some(zotero) = gio::AppInfo::all().into_iter().find(|app| {
            app.id()
                .is_some_and(|id| ["zotero.desktop", "org.zotero.Zotero.desktop"].contains(&id.as_str()))
        }) {
            let context = gtk::prelude::WidgetExt::display(&window).app_launch_context();
            let _ = zotero.launch(&[], Some(&context));
        }
    }

    /// Room for eight rows under two headings, whatever the results hold, so the
    /// picker keeps one height while it is open and never ends on part of a row.
    fn fit_band(&self) {
        let look = (self.density.get(), self.text_size.get());
        if self.band.get() == Some(look) || self.results.row_at_index(0).is_none() {
            return;
        }
        let height = |widget: &gtk::Widget| widget.measure(gtk::Orientation::Vertical, -1).1;
        let (mut rows, mut row, mut heading) = (0, i32::MAX, 0);
        let mut index = 0;
        while let Some(item) = self.results.row_at_index(index) {
            let own = height(item.upcast_ref());
            row = row.min(own);
            rows += own;
            if let Some(header) = item.header() {
                heading = heading.max(height(&header));
                rows += height(&header);
            }
            index += 1;
        }
        let inset = (height(self.results.upcast_ref()) - rows).max(0);
        let band = 8 * row + 2 * heading.max(row / 2) + inset;
        let Some(scrolled) = self.results.ancestor(gtk::ScrolledWindow::static_type()) else {
            return;
        };
        let scrolled = scrolled.downcast::<gtk::ScrolledWindow>().expect("results scroll");
        self.band.set(Some(look));
        if scrolled.min_content_height() != band {
            scrolled.set_min_content_height(band);
            self.fit_height();
        }
    }

    /// Open at the band's height; a person who resizes keeps their size until the next summon.
    fn fit_height(&self) {
        if let Some(window) = self.search.root().and_downcast::<gtk::Window>() {
            let width = window.default_width();
            let height = window.measure(gtk::Orientation::Vertical, width).1;
            window.set_default_size(width, height);
        }
    }

    /// Appearance, row density and text size, as Settings saves them.
    fn apply_look(self: &Rc<Self>, appearance: Appearance, density: Density, size: TextSize) {
        adw::StyleManager::default().set_color_scheme(match appearance {
            Appearance::System => adw::ColorScheme::Default,
            Appearance::Light => adw::ColorScheme::ForceLight,
            Appearance::Dark => adw::ColorScheme::ForceDark,
        });
        self.density.set(density);
        if density == Density::Comfortable {
            self.results.add_css_class("ibis-comfortable");
        } else {
            self.results.remove_css_class("ibis-comfortable");
        }
        self.text_size.set(size);
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let (class, scale) = match size {
            TextSize::Smaller => (Some("ibis-text-smaller"), 0.85),
            TextSize::Default => (None, 1.0),
            TextSize::Larger => (Some("ibis-text-larger"), 1.5),
        };
        for known in ["ibis-text-smaller", "ibis-text-larger"] {
            if Some(known) != class {
                window.remove_css_class(known);
            }
        }
        if let Some(class) = class
            && !window.has_css_class(class)
        {
            window.add_css_class(class);
        }
        // The window grows with its text, as the Mac's grid scales.
        let width = (f64::from(layout_tokens::PICKER_DESKTOP_WIDTH) * scale) as i32;
        if window.default_width() != width {
            window.set_default_size(width, -1);
        }
        // Measure on the frame after the new look is styled.
        let ticks = Cell::new(0);
        window.add_tick_callback(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::ControlFlow::Break,
            move |_, _| {
                ticks.set(ticks.get() + 1);
                if ticks.get() < 2 {
                    return glib::ControlFlow::Continue;
                }
                picker.fit_band();
                glib::ControlFlow::Break
            }
        ));
    }

    /// Larger or smaller text, one step along the order Settings lists.
    fn step_text_size(self: &Rc<Self>, step: i32) {
        const SIZES: [TextSize; 3] = [TextSize::Smaller, TextSize::Default, TextSize::Larger];
        let here = SIZES.iter().position(|size| *size == self.text_size.get()).unwrap_or(1) as i32;
        let next = SIZES[(here + step).clamp(0, 2) as usize];
        self.save_text_size(next);
    }

    fn save_text_size(self: &Rc<Self>, size: TextSize) {
        if size != self.text_size.get() {
            self.text_size.set(size);
            self.set_preference(Preference::TextSize, PreferenceValue::Choice(size.id().to_owned()));
        }
    }

    fn toggle_peek(self: &Rc<Self>) {
        if !self.close_peek() {
            self.show_peek();
        }
    }

    fn close_peek(&self) -> bool {
        let Some((_, popover)) = self.peek.take() else {
            return false;
        };
        self.peek_section.take();
        self.peek_revision.set(None);
        popover.popdown();
        popover.unparent();
        true
    }

    /// Peek, as the Mac's Quick Look shows a file: a popover beside the highlighted
    /// row that never takes the keyboard, so typing goes on.
    fn show_peek(self: &Rc<Self>) {
        let rows = self.rows.borrow();
        let Some((index, row)) = self
            .results
            .selected_row()
            .and_then(|view| usize::try_from(view.index()).ok())
            .and_then(|index| rows.get(index).map(|row| (index, row)))
        else {
            drop(rows);
            self.close_peek();
            return;
        };
        if self.peek.borrow().as_ref().is_some_and(|(shown, _)| *shown == row.id) {
            // The same reference in a new state: its citation may read differently now.
            if self.peek_revision.get() != Some(self.revision.get()) {
                self.peek_revision.set(Some(self.revision.get()));
                let id = row.id.clone();
                drop(rows);
                self.enqueue(Input::Peek(id));
            }
            return;
        }
        let Some(anchor) = self.results.row_at_index(index as i32) else {
            return;
        };
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .width_request(280)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .build();
        let line = |text: &str, classes: &[&str]| {
            gtk::Label::builder()
                .label(text)
                .wrap(true)
                .xalign(0.0)
                .max_width_chars(36)
                .css_classes(classes.to_vec())
                .build()
        };
        card.append(&line(&row.kind_label, &["caption", "dim-label"]));
        card.append(&line(&row.title, &["heading"]));
        if !row.authors.is_empty() {
            card.append(&line(&row.authors.join(", "), &[]));
        }
        let source = [row.journal.as_deref(), row.year.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ");
        if !source.is_empty() {
            card.append(&line(&source, &["dim-label"]));
        }
        if let Some(key) = &row.citation_key {
            let key = line(key, &["dim-label", "monospace"]);
            key.set_selectable(true);
            key.set_can_focus(false);
            card.append(&key);
        }
        let section = gtk::Box::new(gtk::Orientation::Vertical, 4);
        card.append(&section);
        card.update_property(&[gtk::accessible::Property::Label(&row.title)]);
        let id = row.id.clone();
        drop(rows);
        self.close_peek();
        self.peek_section.replace(Some(section));
        self.peek_revision.set(Some(self.revision.get()));
        let popover = gtk::Popover::builder()
            .child(&card)
            .position(gtk::PositionType::Right)
            .autohide(false)
            .can_focus(false)
            .build();
        popover.set_parent(&anchor);
        popover.popup();
        self.peek.replace(Some((id.clone(), popover)));
        self.enqueue(Input::Peek(id));
    }

    /// The engine's citation and reference-list entry for the reference Peek shows,
    /// in the chosen format and with its styling.
    fn show_peek_text(&self, peek: &PickerPeek) {
        let Some(section) = self.peek_section.borrow().clone() else {
            return;
        };
        while let Some(child) = section.first_child() {
            section.remove(&child);
        }
        for shown in [peek.citation.as_ref(), peek.entry.as_ref()].into_iter().flatten() {
            section.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            section.append(
                &gtk::Label::builder()
                    .label(&shown.label)
                    .xalign(0.0)
                    .css_classes(["caption-heading", "dim-label"])
                    .build(),
            );
            let text = gtk::Label::builder()
                .wrap(true)
                .xalign(0.0)
                .max_width_chars(36)
                .selectable(true)
                .can_focus(false)
                .build();
            match display_markup(&shown.display, &shown.text) {
                Some(markup) => text.set_markup(&markup),
                None => text.set_text(&shown.text),
            }
            section.append(&text);
        }
        if let Some(note) = &peek.note {
            section.append(
                &gtk::Label::builder()
                    .label(note)
                    .wrap(true)
                    .xalign(0.0)
                    .max_width_chars(36)
                    .css_classes(["caption", "dim-label"])
                    .build(),
            );
        }
    }

    fn citation_clicked(self: &Rc<Self>) {
        let entries = self.entries.borrow();
        if entries.len() == 1 && !entries[0].added {
            self.enqueue(Input::EditReference(0));
        } else if !entries.is_empty() {
            let list = details::menu(
                &entries,
                self.ordering.get(),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |index| {
                        picker.close_details();
                        picker.enqueue(Input::EditReference(index));
                    }
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |intent| {
                        picker.close_details();
                        picker.enqueue(Input::Edit(intent));
                    }
                ),
            );
            self.open_details(&list);
        }
    }

    fn close_details(&self) -> bool {
        let Some(popup) = self.details_popup.take() else {
            return false;
        };
        popup.popdown();
        if popup.parent().is_some() {
            popup.unparent();
        }
        if !self.closed.get() && self.search.is_mapped() {
            self.search.grab_focus();
        }
        true
    }

    fn open_details(self: &Rc<Self>, child: &impl IsA<gtk::Widget>) {
        self.close_details();
        if !self.details_button.is_mapped() {
            return;
        }
        let popup = gtk::Popover::builder()
            .child(child)
            .position(gtk::PositionType::Top)
            .build();
        popup.set_parent(&self.details_button);
        popup.connect_closed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |popup| {
                if picker.details_popup.borrow().as_ref() == Some(popup) {
                    picker.details_popup.take();
                    if picker.search.is_mapped() {
                        picker.search.grab_focus();
                    }
                }
                if popup.parent().is_some() {
                    popup.unparent();
                }
            }
        ));
        self.details_popup.replace(Some(popup.clone()));
        popup.popup();
    }

    fn open_editor(self: &Rc<Self>, index: usize, examples: Option<&ibis_core::contract::FormDetails>) {
        let entries = self.entries.borrow();
        let Some(entry) = entries.get(index) else { return };
        let forms = self.forms.borrow();
        let offered = self.offered_forms.borrow();
        let choices: Vec<_> = forms
            .iter()
            .filter(|option| {
                offered.contains(&option.form)
                    && (option.form == entry.details.form.unwrap_or_default()
                        || examples.is_some_and(|examples| {
                            examples.forms.iter().any(|example| {
                                example.form == option.form
                                    && example.reason.is_none()
                                    && example.example.as_ref().is_some_and(|text| !text.is_empty())
                            })
                        }))
            })
            .collect();
        let (editor, locator) = details::editor(
            entry,
            &self.locators.borrow(),
            &choices,
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |intent| picker.enqueue(Input::Edit(intent))
            ),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move || {
                    picker.close_details();
                }
            ),
        );
        self.open_details(&editor);
        locator.grab_focus();
        locator.set_position(-1);
    }

    fn copy_online_result(&self) {
        if let Some(text) = self.online_result.borrow().as_deref() {
            self.search.clipboard().set_text(text);
        }
    }

    fn announce_status(&self) {
        let status = self.status.text();
        let hint = self.hint.text();
        let text = [hint, status, self.empty_title.text()]
            .into_iter()
            .find(|text| !text.is_empty());
        self.announce(text.as_deref().unwrap_or_default());
    }

    fn announce(&self, text: &str) {
        if !text.is_empty()
            && self.search.is_mapped()
            && self
                .search
                .root()
                .and_downcast::<gtk::Window>()
                .is_some_and(|window| window.is_active())
        {
            self.search.announce(text, gtk::AccessibleAnnouncementPriority::Medium);
        }
    }

    fn set_status(&self, text: &str) {
        if self.status.text() != text {
            self.status.set_text(text);
        }
        self.status.set_visible(!text.is_empty());
    }

    fn disconnected(&self) {
        if let Some(first_open) = self.first_open.take() {
            first_open(false);
        }
        drop(self.stream.take());
        if let Some(process) = self.process.take() {
            process.close();
        }
        self.pending.borrow_mut().clear();
        self.ticket.take();
        self.palette.take();
        self.online_result.take();
        self.online_actions.set_visible(false);
        self.preview.set_text("");
        self.empty_title.set_visible(false);
        self.empty_detail.set_visible(false);
        for button in &self.empty_others {
            button.set_visible(false);
        }
        self.hint.set_text("");
        self.hint.set_visible(false);
        self.submit_keys.borrow_mut().clear();
        self.action_keys.borrow_mut().clear();
        self.start_over.set_enabled(false);
        self.shown_notice.take();
        self.copy.set_sensitive(false);
        if let Some(view) = self.settings.get() {
            view.unavailable();
        }
        if let Some(view) = self.welcome.get() {
            view.unavailable();
        }
        self.choose_library.set_sensitive(false);
        self.search.set_sensitive(false);
        self.format.button.set_sensitive(false);
        self.set_status(&word("picker-native-engine-disconnected"));
    }
}

fn section_rows(sections: Vec<PickerSection>) -> (Vec<Row>, Vec<(usize, PickerSectionKind)>) {
    let mut rows = Vec::new();
    let mut heads = Vec::new();
    for section in sections.into_iter().filter(|section| !section.rows.is_empty()) {
        heads.push((rows.len(), section.kind));
        rows.extend(section.rows);
    }
    (rows, heads)
}

fn section_header(kind: PickerSectionKind, palette: bool) -> gtk::Label {
    // The command palette lists actions, not matches.
    let label = match kind {
        _ if palette => word("palette-actions-title"),
        PickerSectionKind::Chosen => word("picker-chosen-references"),
        PickerSectionKind::Best => word("picker-best-matches"),
        PickerSectionKind::Closest => word("picker-closest-matches"),
        PickerSectionKind::Pasted => word("picker-pasted-list"),
        PickerSectionKind::CitedHere | PickerSectionKind::RecentlyAdded => {
            let state = if kind == PickerSectionKind::CitedHere {
                "cited"
            } else {
                "added"
            };
            catalogue::text("picker-recent-heading", None, &[("state", state)]).unwrap_or_default()
        }
    };
    gtk::Label::builder()
        .label(label)
        .accessible_role(gtk::AccessibleRole::Heading)
        .xalign(0.0)
        .css_classes(["caption-heading", "dim-label", "ibis-results-heading"])
        .build()
}

fn make_row(row: &Row, palette: bool, added: bool, note: Option<&str>, show_kind: bool) -> gtk::ListBoxRow {
    let byline = row.bylines.first().map_or("", String::as_str);
    let byline = if palette && Binding::parse(byline).is_some() {
        keys::shown(byline)
    } else {
        byline.to_owned()
    };
    let date = row_date(row);
    // Every result row keeps one height, as on the Mac: the title stays on one line.
    let title = gtk::Label::builder()
        .label(&row.title)
        .wrap(palette)
        .ellipsize(if palette {
            pango::EllipsizeMode::None
        } else {
            pango::EllipsizeMode::End
        })
        .xalign(0.0)
        .build();
    // The locator follows the people and venue, as on the Mac.
    let shown_byline = match note {
        Some(note) if byline.is_empty() => note.to_owned(),
        Some(note) => format!("{byline} · {note}"),
        None => byline.clone(),
    };
    // The longest author and venue line that fits, as on the Mac; the locator stays on each.
    let options = if palette {
        vec![shown_byline.clone()]
    } else {
        row.bylines
            .iter()
            .map(|byline| match note {
                Some(note) if byline.is_empty() => note.to_owned(),
                Some(note) => format!("{byline} · {note}"),
                None => byline.clone(),
            })
            .collect()
    };
    let byline_label = fitted::FittedLabel::new(if options.is_empty() {
        vec![shown_byline.clone()]
    } else {
        options
    });
    byline_label.add_css_class("dim-label");
    // Why the row matched, in italics after the byline, as on the Mac.
    let reasons = row.match_reasons.join(" · ");
    let reasons_label = gtk::Label::builder()
        .label(&reasons)
        .ellipsize(pango::EllipsizeMode::End)
        .xalign(0.0)
        .visible(!reasons.is_empty())
        .css_classes(["dim-label", "ibis-match-reason"])
        .build();
    let fill = gtk::Box::builder().hexpand(true).build();
    let date_label = gtk::Label::builder()
        .label(date.unwrap_or_default())
        .ellipsize(pango::EllipsizeMode::End)
        .max_width_chars(20)
        .visible(date.is_some())
        .css_classes(["dim-label", "numeric"])
        .build();
    if let Some(date) = date {
        date_label.set_tooltip_text(Some(date));
    }
    let metadata = gtk::Box::builder()
        .spacing(12)
        .visible(!shown_byline.is_empty() || !reasons.is_empty() || date.is_some())
        .build();
    metadata.append(&byline_label);
    metadata.append(&reasons_label);
    metadata.append(&fill);
    metadata.append(&date_label);
    let content = gtk::Box::builder()
        .accessible_role(gtk::AccessibleRole::Presentation)
        .orientation(gtk::Orientation::Vertical)
        .margin_top(4)
        .margin_bottom(4)
        .margin_start(12)
        .margin_end(12)
        .build();
    let heading = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    if show_kind {
        use ibis_core::contract::picker::PickerRowKind::*;
        let icon = match row.kind {
            Web => "web-browser-symbolic",
            Book | Chapter => "help-contents-symbolic",
            _ => "x-office-document-symbolic",
        };
        heading.append(
            &gtk::Image::builder()
                .icon_name(icon)
                .tooltip_text(&row.kind_label)
                .build(),
        );
    }
    title.set_hexpand(true);
    heading.append(&title);
    let cited = word("picker-native-cited");
    if added {
        let check = gtk::Image::builder()
            .icon_name("object-select-symbolic")
            .accessible_role(gtk::AccessibleRole::Presentation)
            .valign(gtk::Align::Start)
            .tooltip_text(&cited)
            .css_classes(["accent"])
            .build();
        heading.append(&check);
    }
    content.append(&heading);
    content.append(&metadata);
    let view = gtk::ListBoxRow::builder().focusable(false).child(&content).build();
    let name = [
        row.title.as_str(),
        &shown_byline,
        &reasons,
        date.unwrap_or_default(),
        if added { cited.as_str() } else { "" },
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    view.update_property(&[gtk::accessible::Property::Label(&name)]);
    if !palette {
        // The whole record a cut row leaves out, as the Mac's help tag.
        let tooltip = [
            row.title.as_str(),
            &row.full_byline,
            &reasons,
            row.citation_key.as_deref().unwrap_or_default(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
        view.set_tooltip_text(Some(&tooltip));
    }
    view
}

/// The citation for the clipboard: plain text, and the rich text the engine
/// granted for a formatted style, so a word processor keeps its italics.
fn citation_content(text: &str, html: Option<&str>, rtf: Option<&str>) -> gdk::ContentProvider {
    let mut kinds = vec![gdk::ContentProvider::for_value(&text.to_value())];
    if let Some(html) = html {
        kinds.push(gdk::ContentProvider::for_bytes(
            "text/html",
            &glib::Bytes::from(html.as_bytes()),
        ));
    }
    if let Some(rtf) = rtf {
        let bytes = glib::Bytes::from(rtf.as_bytes());
        kinds.push(gdk::ContentProvider::for_bytes("text/rtf", &bytes));
        kinds.push(gdk::ContentProvider::for_bytes("application/rtf", &bytes));
    }
    gdk::ContentProvider::new_union(&kinds)
}

/// The notice fixes this picker runs itself.
/// What the engine cannot see about this app and system: versions, never library data.
fn shell_facts(shortcut_registered: bool) -> ShellFacts {
    use ibis_core::contract::diagnostics::{ShellSystem, Token};
    let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let field = |name: &str| {
        os.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .map(|value| value.trim_matches('"').to_owned())
    };
    let os_version = [field("ID"), field("VERSION_ID")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("-");
    ShellFacts {
        system: ShellSystem::Linux,
        app_version: Token::new(ibis_core::VERSION),
        app_build: Token::new(ibis_engine::about::BUILD_COMMIT.unwrap_or("unknown")),
        os_version: Token::new(if os_version.is_empty() { "unknown" } else { &os_version }),
        last_connection_error: None,
        paste_permission: None,
        secure_input: None,
        shortcut_registered: Some(shortcut_registered),
        updates: None,
        deliveries: Vec::new(),
    }
}

/// Pango markup for a rich citation, or None when its runs do not spell the plain text.
fn display_markup(display: &DisplayTree, text: &str) -> Option<String> {
    let runs = || display.nodes.iter().flat_map(|node| &node.content);
    if runs().map(|run| run.text.as_str()).collect::<String>() != text
        || runs()
            .all(|run| !run.italic && !run.bold && !run.small_caps && !run.underline && run.script == Script::Normal)
    {
        return None;
    }
    Some(
        runs()
            .map(|run| {
                let mut markup = glib::markup_escape_text(&run.text).to_string();
                for (on, open, close) in [
                    (run.italic, "<i>", "</i>"),
                    (run.bold, "<b>", "</b>"),
                    (run.underline, "<u>", "</u>"),
                    (run.small_caps, "<span font_variant=\"small-caps\">", "</span>"),
                    (run.script == Script::Superscript, "<sup>", "</sup>"),
                    (run.script == Script::Subscript, "<sub>", "</sub>"),
                ] {
                    if on {
                        markup = format!("{open}{markup}{close}");
                    }
                }
                markup
            })
            .collect(),
    )
}

/// The empty screen's choices the picker runs itself; Practice has its own button.
fn runs_from_empty(id: PickerActionId) -> bool {
    use PickerActionId::*;
    matches!(id, ChooseLibrary | LocateLibrary | OpenSource | ClearSearch | Reload)
}

fn runs_from_notice(command: PickerActionId) -> bool {
    use PickerActionId::*;
    matches!(
        command,
        ChooseLibrary | LocateLibrary | OpenSource | Reload | ClearSearch | Format | Undo
    )
}

/// The engine commands this picker runs from its Actions menu. Start Over,
/// Settings and the app's own items are fixed rows below them.
fn runs_from_menu(command: PickerActionId) -> bool {
    use PickerActionId::*;
    PickerActionId::ONLINE.contains(&command)
        || matches!(
            command,
            Page | Toggle
                | Undo
                | Redo
                | KeepOrder
                | Peek
                | Format
                | ClearSearch
                | ChooseLibrary
                | LocateLibrary
                | OpenSource
                | Reload
                | LargerText
                | SmallerText
                | ResetTextSize
                | KeyboardHelp
        )
}

/// A menu row as GTK draws one: the name, then its key, dim and plain.
fn menu_item_with_key(name: &str, key: Option<&str>) -> gtk::Button {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row.append(
        &gtk::Label::builder()
            .label(name)
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .max_width_chars(36)
            .build(),
    );
    let button = gtk::Button::builder()
        .accessible_role(gtk::AccessibleRole::MenuItem)
        .css_classes(["flat", "ibis-menu-item"])
        .tooltip_text(name)
        .child(&row)
        .build();
    button.update_property(&[gtk::accessible::Property::Label(name)]);
    if let Some(key) = key {
        row.append(
            &gtk::Label::builder()
                .label(key)
                .accessible_role(gtk::AccessibleRole::Presentation)
                .css_classes(["dim-label"])
                .build(),
        );
        button.update_property(&[gtk::accessible::Property::KeyShortcuts(key)]);
    }
    button
}

fn actions_menu(app: &adw::Application, start_over: &gio::SimpleAction, online: &gtk::Box) -> gtk::PopoverMenu {
    let items = [
        ("picker-native-start-over", "win.start-over"),
        ("picker-settings", "app.settings"),
        ("onboarding-title", "app.welcome"),
        ("settings-about", "app.about"),
        ("picker-native-copy-diagnostics", "app.copy-diagnostics"),
        ("shortcuts-command-quit", "app.quit"),
    ];
    let model = gio::Menu::new();
    let slot = gio::MenuItem::new(None, None);
    slot.set_attribute_value("custom", Some(&"online".to_variant()));
    model.append_item(&slot);
    for (_, action) in items {
        let item = gio::MenuItem::new(None, None);
        item.set_attribute_value("custom", Some(&action.to_variant()));
        model.append_item(&item);
    }
    let menu = gtk::PopoverMenu::from_model(Some(&model));
    assert!(menu.add_child(online, "online"));
    for (label, action) in items {
        let name = word(label);
        let label = gtk::Label::builder().label(&name).hexpand(true).xalign(0.0).build();
        let shortcut = gtk::Label::builder()
            .accessible_role(gtk::AccessibleRole::Presentation)
            .css_classes(["dim-label"])
            .build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        row.append(&label);
        row.append(&shortcut);
        let button = gtk::Button::builder()
            .accessible_role(gtk::AccessibleRole::MenuItem)
            .action_name(action)
            .css_classes(["flat", "ibis-menu-item"])
            .child(&row)
            .build();
        button.update_property(&[gtk::accessible::Property::Label(&name)]);
        if action == "win.start-over" {
            start_over
                .bind_property("enabled", &button, "visible")
                .sync_create()
                .build();
        }
        button.connect_clicked(glib::clone!(
            #[weak]
            menu,
            move |_| menu.popdown()
        ));
        assert!(menu.add_child(&button, action));
        menu.connect_show(glib::clone!(
            #[weak]
            app,
            move |_| {
                let keys = app.accels_for_action(action);
                if let Some((key, modifiers)) = keys.first().and_then(gtk::accelerator_parse) {
                    let shown = gtk::accelerator_get_label(key, modifiers);
                    shortcut.set_text(&shown);
                    button.update_property(&[gtk::accessible::Property::KeyShortcuts(&shown)]);
                } else {
                    shortcut.set_text("");
                    button.reset_property(gtk::AccessibleProperty::KeyShortcuts);
                }
            }
        ));
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::citation::{DisplayNode, DisplayRun};

    #[test]
    fn rich_preview_marks_styled_runs_and_escapes_text() {
        let run = |text: &str, italic| DisplayRun {
            text: text.to_owned(),
            italic,
            ..DisplayRun::default()
        };
        let display = DisplayTree {
            nodes: vec![DisplayNode {
                item: Some(0),
                content: vec![
                    run("Reed & Vale, ", false),
                    run("Maps <new>", true),
                    run(", 2025", false),
                ],
                blocks: Vec::new(),
            }],
        };
        assert_eq!(
            display_markup(&display, "Reed & Vale, Maps <new>, 2025").as_deref(),
            Some("Reed &amp; Vale, <i>Maps &lt;new&gt;</i>, 2025")
        );
        assert_eq!(display_markup(&display, "different text"), None);
        let plain = DisplayTree {
            nodes: vec![DisplayNode {
                item: None,
                content: vec![run("(Reed, 2025)", false)],
                blocks: Vec::new(),
            }],
        };
        assert_eq!(display_markup(&plain, "(Reed, 2025)"), None);
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn actions_menu_exposes_named_items_and_their_shortcuts() {
        adw::init().unwrap();
        let app = adw::Application::new(Some("org.ibiscite.Test.Actions"), gio::ApplicationFlags::NON_UNIQUE);
        app.register(gio::Cancellable::NONE).unwrap();
        app.set_accels_for_action("app.settings", &["<Control>comma"]);
        app.set_accels_for_action("app.quit", &["<Control>q"]);
        let window = gtk::ApplicationWindow::new(&app);
        let start_over = gio::SimpleAction::new("start-over", None);
        window.add_action(&start_over);
        let online = gtk::Box::new(gtk::Orientation::Vertical, 0);
        online.append(&menu_item_with_key("Check for Retraction or Correction", None));
        let menu = actions_menu(&app, &start_over, &online);
        let opener = gtk::MenuButton::builder().popover(&menu).build();
        window.set_child(Some(&opener));
        for action in ["settings", "welcome", "about", "copy-diagnostics", "quit"] {
            app.add_action(&gio::SimpleAction::new(action, None));
        }
        window.present();
        opener.popup();

        fn menu_items(widget: &gtk::Widget, items: &mut Vec<gtk::Button>) {
            if widget.accessible_role() == gtk::AccessibleRole::MenuItem {
                items.push(widget.clone().downcast().unwrap());
            }
            let mut child = widget.first_child();
            while let Some(widget) = child {
                menu_items(&widget, items);
                child = widget.next_sibling();
            }
        }

        let mut items = Vec::new();
        menu_items(menu.upcast_ref(), &mut items);
        assert_eq!(items.len(), 7);
        for (item, (name, shortcut)) in items.into_iter().zip([
            ("Check for Retraction or Correction", false),
            ("Start Over", false),
            ("Settings…", true),
            ("Welcome to Ibis", false),
            ("About Ibis", false),
            ("Copy Diagnostics", false),
            ("Quit Ibis", true),
        ]) {
            let label = item
                .child()
                .unwrap()
                .first_child()
                .and_downcast::<gtk::Label>()
                .unwrap();
            assert_eq!(label.text(), name);
            assert!(gtk::test_accessible_has_property(&item, gtk::AccessibleProperty::Label));
            assert_eq!(
                gtk::test_accessible_has_property(&item, gtk::AccessibleProperty::KeyShortcuts),
                shortcut
            );
        }
        window.close();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn tabs_to_the_footer_without_stopping_in_the_results() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let window = Picker::new_window(&app, None);
        let picker = &window.picker;
        picker.format.button.set_popover(Some(&gtk::Popover::new()));
        picker.format.button.set_sensitive(true);
        window.present(None);
        let focus = || gtk::prelude::GtkWindowExt::focus(&window.window).unwrap();
        let tab = |direction: gtk::DirectionType| window.window.emit_by_name::<()>("move-focus", &[&direction]);
        // As on the Mac: Tab from Search reaches the footer's first control, Shift+Tab its last, Actions.
        assert!(focus().is_ancestor(&picker.search));
        tab(gtk::DirectionType::TabForward);
        assert!(
            focus().is_ancestor(&picker.format.button),
            "focus stayed on {}",
            focus().type_().name()
        );
        picker.search.grab_focus();
        tab(gtk::DirectionType::TabBackward);
        assert!(
            focus().is_ancestor(&picker.menu),
            "focus stayed on {}",
            focus().type_().name()
        );
        window.window.close();
    }

    fn invented_row(date: &str) -> Row {
        serde_json::from_value(serde_json::json!({
            "id": { "library": "invented", "key": "lanterns" },
            "cite": "0".repeat(64),
            "title": "Lantern gardens",
            "authors": ["Imani Vale"],
            "first_author": "Vale",
            "author_count": 1,
            "year": null,
            "date_text": date,
            "journal": null,
            "item_type": null,
            "kind": "article",
            "kind_label": "Article",
            "citation_key": "lanterns",
            "full_byline": "Imani Vale",
            "bylines": ["Imani Vale"],
            "match_reasons": [],
        }))
        .unwrap()
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn details_translates_the_engine_named_form_choices_into_intents() {
        use ibis_core::contract::CitationForm;

        let forms = [
            PickerForm {
                form: CitationForm::Normal,
                name: word("form-normal"),
            },
            PickerForm {
                form: CitationForm::AuthorOnly,
                name: word("form-author-only"),
            },
            PickerForm {
                form: CitationForm::YearOnly,
                name: word("form-year-only"),
            },
        ];
        let entry = PickerEntry {
            row: invented_row("2024"),
            details: Default::default(),
            added: true,
            note: None,
        };
        let item = entry.row.id.clone();
        let intents = Rc::new(RefCell::new(Vec::new()));
        let sent = intents.clone();
        let (editor, _) = details::editor(
            &entry,
            &[],
            &forms.iter().collect::<Vec<_>>(),
            move |intent| sent.borrow_mut().push(intent),
            || {},
        );
        let choices = editor
            .last_child()
            .and_then(|rows| rows.last_child())
            .and_downcast::<adw::ComboRow>()
            .unwrap();
        assert_eq!(choices.title(), word("citation-details-form"));
        let model = choices.model().unwrap();
        for (index, form) in forms.iter().enumerate() {
            let option = model.item(index as u32).and_downcast::<gtk::StringObject>().unwrap();
            assert_eq!(option.string(), form.name);
        }
        choices.set_selected(1);
        choices.set_selected(2);
        assert_eq!(intents.borrow().len(), 2);
        for (intent, expected) in intents
            .take()
            .into_iter()
            .zip([CitationForm::AuthorOnly, CitationForm::YearOnly])
        {
            let PickerIntent::Details { item: actual, details } = intent else {
                panic!("expected citation details")
            };
            assert_eq!(actual, item);
            assert_eq!(details.form, Some(expected));
        }
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn row_ellipsizes_a_long_literal_date_but_keeps_the_full_label_and_tooltip() {
        let literal_date = "The first week of spring in the year the imaginary city opened its lantern gardens";
        let reference = invented_row(literal_date);
        let row = make_row(&reference, false, false, None, false);
        let date = row
            .child()
            .unwrap()
            .last_child()
            .unwrap()
            .last_child()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        let (_, width, _, _) = date.measure(gtk::Orientation::Horizontal, -1);
        let (_, height, _, _) = date.measure(gtk::Orientation::Vertical, width);
        date.allocate(width, height, -1, None);

        assert!(date.layout().is_ellipsized());
        assert_eq!(date.text(), literal_date);
        assert_eq!(date.tooltip_text().as_deref(), Some(literal_date));
        assert!(gtk::test_accessible_has_property(&row, gtk::AccessibleProperty::Label));
        assert!(gtk::test_accessible_has_role(
            &row.child().unwrap(),
            gtk::AccessibleRole::Presentation
        ));

        let mut command = reference;
        command.title = "Reload Library".into();
        command.date_text = None;
        for (binding, label) in [
            ("Escape", "Escape"),
            ("Control+Shift+f", "Shift+Ctrl+F"),
            ("Control+Shift+o", "Shift+Ctrl+O"),
            ("Control+r", "Ctrl+R"),
            ("Control+,", "Ctrl+,"),
            ("Control++", "Ctrl++"),
            ("Choose a library first.", "Choose a library first."),
        ] {
            command.bylines = vec![binding.into()];
            let row = make_row(&command, true, false, None, false);
            let byline = row
                .child()
                .unwrap()
                .last_child()
                .unwrap()
                .first_child()
                .and_then(|fitted| fitted.first_child())
                .and_downcast::<gtk::Label>()
                .unwrap();
            assert_eq!(byline.text(), label);
            assert!(gtk::test_accessible_has_property(&row, gtk::AccessibleProperty::Label));
        }
    }
}

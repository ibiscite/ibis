mod about;
mod application;
mod compositor;
mod delivery;
mod desktop_focus;
mod details;
mod drops;
mod engine;
mod format;
mod google_docs;
mod hyprland;
mod ibis_window;
mod icons;
mod keys;
mod kwin;
mod layout_tokens;
mod portal;
mod preview_client;
mod preview_page;
mod preview_window;
mod quick_look;
mod receipt;
mod review;
mod screen_text;
mod settings;
mod shortcut;
mod suggestion;
mod system_search;
mod tray;
mod verification;

use adw::prelude::*;
use compositor::Compositor;
use engine::{Preview, Process, Reply, Row, Stream, Turn, action, row_date};
use gtk::{gdk, gio, glib, pango};
use ibis_core::contract::citation::{DisplayTree, Script};
use ibis_core::contract::diagnostics::ShellFacts;
use ibis_core::contract::home::{HomeLibraryListId, HomeSection};
use ibis_core::contract::picker::{
    DeliveryAction, DeliveryEffect, DeliveryId, DeliveryVariant, NoticeFeedback, NoticePrompt, PasteUncertainty,
    PickerAction, PickerActionId, PickerAdditionReview, PickerAnnouncement, PickerChangeFormatRequest, PickerDelivery,
    PickerDeliveryReceiptRequest, PickerDragRequest, PickerEditTarget, PickerEffect, PickerEmptyKind,
    PickerEnterAction, PickerEntry, PickerEscapeStep, PickerForm, PickerFormsRequest, PickerIntent,
    PickerLibraryCondition, PickerLocator, PickerNotice, PickerNoticeKind, PickerOpenResult, PickerPalette, PickerPeek,
    PickerPeekRequest, PickerPracticeRequest, PickerResultAnnouncement, PickerRowMenu, PickerSection,
    PickerSectionKind, PickerShelf, PickerState, PickerStayRule, PickerSuggestionKind, TrayLibraryCommand,
};
use ibis_core::contract::settings::{
    Accent, Appearance, Density, PickerSize, Preference, PreferenceValue, SearchIcon, SettingsResult, TextSize,
};
use ibis_core::contract::system_actions::RecentAction;
use ibis_core::contract::{Direction, ErrorReason, ItemRef};
use ibis_core::destination::{CopyReason, PASTE_DEADLINE_MS};
use ibis_engine::settings::declaration::{self, Declaration, Platform};
use ibis_engine::{catalogue, keys::Binding};
use ibis_native::paste::untouched_since_press;
use ibis_native::shortcut_portal::{Event, Failure};
use layout_tokens::design;
use receipt::Receipt;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn timing_start() -> Option<Instant> {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    ENABLED
        .get_or_init(|| std::env::var_os("IBIS_PICKER_TIMING").is_some_and(|value| value == "1"))
        .then(Instant::now)
}

fn timing_end(boundary: &str, started: Option<Instant>) {
    if let Some(started) = started
        && matches!(boundary, "input-to-rows" | "return-to-grant" | "effect-to-receipt")
    {
        eprintln!(
            r#"{{"event":"picker-timing","lane":"standard","phase":"{boundary}","ms":{:.3}}}"#,
            started.elapsed().as_secs_f64() * 1_000.0
        );
    }
}

/// A desktop notification; the next one with the same `id` replaces it.
fn notify(id: &str, text: &str) {
    if let Some(app) = gio::Application::default() {
        let notice = gio::Notification::new(&word("picker-native-app"));
        notice.set_body(Some(text));
        app.send_notification(Some(id), &notice);
    }
}

fn word(id: &str) -> String {
    catalogue::text(id, None, &[]).unwrap_or_default()
}

fn word_with(id: &str, args: &[(&str, &str)]) -> String {
    catalogue::text(id, None, args).unwrap_or_default()
}

fn application_id() -> &'static str {
    if ibis_engine::updates::Installation::running().is_some() {
        "org.ibiscite.Ibis"
    } else {
        env!("IBIS_GTK_APPLICATION_ID")
    }
}

/// The command that opens Ibis, as its desktop entry starts it, such as
/// `ibis-gtk` or `ibis-nightly`.
fn launcher() -> String {
    if let Some(installed) = ibis_engine::updates::Installation::running() {
        return installed.picker().display().to_string();
    }
    let desktop = format!("{}.desktop", application_id());
    gio::AppInfo::all()
        .into_iter()
        .find(|app| app.id().is_some_and(|id| id == desktop))
        .and_then(|app| app.executable())
        .filter(|program| !program.as_os_str().is_empty())
        .or_else(|| std::env::args_os().next().map(std::path::PathBuf::from))
        .and_then(|program| program.file_name().map(|name| name.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "ibis-gtk".to_owned())
}

/// Says why this build does not open, until the person closes it.
fn show_refusal(refusal: &str) {
    let ended = glib::MainLoop::new(None, false);
    let close = ended.clone();
    let dialog = gtk::AlertDialog::builder().message(refusal).build();
    dialog.choose(None::<&gtk::Window>, gio::Cancellable::NONE, move |_| close.quit());
    ended.run();
}

/// The person's languages, best first, as gettext reads them: `LANGUAGE`'s
/// list, unless the locale is C, then the locale of `LC_ALL`, `LC_MESSAGES` or
/// `LANG`. Not GLib's expanded list, whose bare `zh` after `zh_TW` would pick
/// Simplified Chinese for someone who reads Traditional.
fn preferred_languages(variable: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let set = |name: &str| variable(name).filter(|value| !value.is_empty());
    let locale = set("LC_ALL").or_else(|| set("LC_MESSAGES")).or_else(|| set("LANG"));
    let plain = locale
        .as_deref()
        .is_none_or(|locale| matches!(locale.split(['.', '@']).next(), Some("C" | "POSIX")));
    // As gettext: a nonempty LANGUAGE list replaces the locale, unless the
    // locale is C, where only the source language (English) is used.
    let listed = set("LANGUAGE")
        .filter(|_| !plain)
        .map(|list| {
            list.split(':')
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|list| !list.is_empty());
    listed.unwrap_or_else(|| locale.into_iter().collect())
}

#[derive(Default)]
struct PreviewOptions {
    library: Option<String>,
    page: Option<String>,
    find: Option<String>,
}

fn preview_options(args: &[std::ffi::OsString]) -> Option<PreviewOptions> {
    let mut options = PreviewOptions::default();
    let (switches, remainder) = args.as_chunks::<2>();
    for [flag, value] in switches {
        let field = match flag.to_str()? {
            "--file" => &mut options.library,
            "--page" => &mut options.page,
            "--find" => &mut options.find,
            _ => return None,
        };
        if field.replace(value.to_str()?.to_owned()).is_some() {
            return None;
        }
    }
    remainder.is_empty().then_some(options)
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
    let preferred = preferred_languages(|name| std::env::var(name).ok());
    catalogue::use_language(ibis_native::language::for_shell(preferred.iter().map(String::as_str)));
    // D-Bus starts Ibis as a service for GNOME's search (system_search.rs):
    // GApplication runs it without a window until something asks for one.
    let service = arguments.len() == 1 && arguments[0] == "--gapplication-service";
    if let Some(refusal) = ibis_os::paths::refusal() {
        if !service && gtk::init().is_ok() {
            show_refusal(refusal);
        }
        return ExitCode::FAILURE;
    }
    let walker = arguments.len() == 1 && arguments[0] == "--walker";
    let preview = arguments.first().is_some_and(|argument| argument == "--preview");
    let file = match arguments.as_slice() {
        [] => None,
        _ if service || preview || walker => None,
        [url] if url.to_str().is_some_and(is_picker_scheme) => url.to_str().map(str::to_owned),
        [url] if url.as_encoded_bytes().starts_with(b"file:") => {
            let Some(path) = gio::File::for_uri(&url.to_string_lossy()).path() else {
                return ExitCode::FAILURE;
            };
            let Ok(path) = engine::absolute_filename(path.as_os_str()) else {
                return ExitCode::FAILURE;
            };
            Some(path)
        }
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
    let mut flags = gio::ApplicationFlags::HANDLES_OPEN | gio::ApplicationFlags::HANDLES_COMMAND_LINE;
    // A test build of the Nightly has its application ID: it never hands a file
    // to the person's own running Ibis, nor takes theirs. Checks have a bus of their own.
    if !ibis_os::own::may_touch()
        && !ibis_os::paths::test_profile()
        && application_id() != "org.ibiscite.Ibis.Development"
    {
        flags |= gio::ApplicationFlags::NON_UNIQUE;
    }
    let app = application::Application::new(application_id(), flags);
    let picker = Rc::new(PickerApplication::default());
    app.connect_shutdown(|_| engine::shutdown());
    app.connect_startup(glib::clone!(
        #[strong]
        picker,
        move |app| {
            // GTK took its direction from the system's locale when it started;
            // lay out in the interface language's.
            gtk::Widget::set_default_direction(match catalogue::direction() {
                Direction::LeftToRight => gtk::TextDirection::Ltr,
                Direction::RightToLeft => gtk::TextDirection::Rtl,
            });
            // A message that can be copied is not highlighted when it takes the focus.
            if let Some(settings) = gtk::Settings::default() {
                settings.set_gtk_label_select_on_focus(false);
            }
            picker.start(app.upcast_ref())
        }
    ));
    app.connect_activate(glib::clone!(
        #[strong]
        picker,
        move |app| picker.launch(app.upcast_ref(), None)
    ));
    app.connect_open(glib::clone!(
        #[strong]
        picker,
        move |app, files, _| {
            if let [file] = files {
                if let Some(path) = file.path()
                    && let Ok(file) = engine::absolute_filename(path.as_os_str())
                {
                    picker.launch(app.upcast_ref(), Some(file));
                } else if let Some(query) = ibis_engine::picker_link(&file.uri()) {
                    picker.open_query(app.upcast_ref(), &query);
                }
            }
        }
    ));
    app.connect_command_line(glib::clone!(
        #[strong]
        picker,
        move |app, command| {
            let arguments = command.arguments();
            let args = arguments.get(1..).unwrap_or_default();
            let args = if args.first().is_some_and(|argument| argument == "--") {
                &args[1..]
            } else {
                args
            };
            if args.len() == 1 && args[0] == "--walker" {
                system_search::walker(app.upcast_ref());
            } else if args.first().is_some_and(|argument| argument == "--preview") {
                let Some(target) = args.get(1).and_then(|target| target.to_str()) else {
                    return glib::ExitCode::FAILURE;
                };
                let Some(PreviewOptions { library, page, find }) = preview_options(&args[2..]) else {
                    return glib::ExitCode::FAILURE;
                };
                let path = std::path::Path::new(target);
                let path = command
                    .cwd()
                    .map(|cwd| cwd.join(path))
                    .unwrap_or_else(|| path.to_path_buf());
                let target = if path.is_file()
                    || target.starts_with(['.', '/'])
                    || target.to_ascii_lowercase().ends_with(".pdf")
                {
                    ibis_engine::preview::contract::PreviewTargetRequest::File {
                        path: path.to_string_lossy().into_owned(),
                    }
                } else {
                    ibis_engine::preview::contract::PreviewTargetRequest::Key {
                        key: target.to_string(),
                    }
                };
                picker.open_preview_target(app.upcast_ref(), target, library, page, find);
            } else if let [file] = args {
                if let Some(url) = file.to_str().filter(|s| is_picker_scheme(s)) {
                    let Some(query) = ibis_engine::picker_link(url) else {
                        return glib::ExitCode::FAILURE;
                    };
                    picker.open_query(app.upcast_ref(), &query);
                } else {
                    app.open(&[gio::File::for_path(file)], "");
                }
            } else {
                app.activate();
            }
            glib::ExitCode::SUCCESS
        }
    ));
    // A service stays a while after its last search, so the overview's
    // follow-up calls find it running. A normal launch quits as before.
    if service {
        app.set_inactivity_timeout(30_000);
    }
    let mut arguments = vec!["ibis-gtk".to_string()];
    if preview || walker {
        // Stop GApplication's local option parser so the primary instance gets
        // the preview arguments, including options used only by the reader.
        arguments.push("--".into());
        let utf8: Result<Vec<_>, _> = std::env::args_os()
            .skip(1)
            .map(std::ffi::OsString::into_string)
            .collect();
        let Ok(utf8) = utf8 else {
            eprintln!("The preview arguments must be valid UTF-8.");
            return ExitCode::FAILURE;
        };
        arguments.extend(utf8);
    } else {
        arguments.extend(file);
    }
    if service {
        arguments.push("--gapplication-service".into());
    }
    app.run_with_args(&arguments).into()
}

#[derive(Default)]
struct PickerApplication {
    kwin: tokio::sync::OnceCell<Option<Rc<kwin::Windows>>>,
    window: RefCell<Option<Rc<PickerWindow>>>,
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
    shortcut_started: Cell<bool>,
    shortcut_status: RefCell<Option<String>>,
    live_shortcut: RefCell<Option<String>>,
    tray_available: Cell<bool>,
    tray_session: RefCell<Option<Process>>,
    ibis_window: RefCell<Option<ibis_window::IbisWindow>>,
}

fn is_picker_scheme(value: &str) -> bool {
    value.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("ibis:"))
}

impl PickerApplication {
    fn open_query(self: &Rc<Self>, app: &adw::Application, query: &str) {
        self.show(app, None, None, false);
        if let Some(window) = self.window.borrow().as_ref() {
            window.picker.search.set_text(query);
            window.picker.search.set_position(-1);
        }
    }

    fn start(self: &Rc<Self>, app: &adw::Application) {
        Compositor::current();
        icons::register();
        google_docs::start();
        self.desktop_changes(app);
        if std::env::var_os("IBIS_CONFIRM_START").is_some()
            && let Ok(exe) = std::env::current_exe()
        {
            glib::idle_add_local_once(move || {
                let _ = std::fs::write(exe.with_file_name(".ibis-started"), []);
            });
        }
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
                if let Some(window) = owner.window.borrow().as_ref() {
                    window.picker.enqueue(Input::ReadSettings);
                } else {
                    owner.follow_tray();
                }
                if owner.hold.borrow().is_none() {
                    owner.hold.replace(Some(app.hold()));
                }
            }
            while let Some(action) = actions.recv().await {
                let (Some(state), Some(app)) = (state.upgrade(), application.upgrade()) else {
                    break;
                };
                // The picker runs these, and it does not exist until Ibis was first opened.
                if matches!(
                    action,
                    tray::Action::Library(..)
                        | tray::Action::AllowPaste
                        | tray::Action::PausePaste(_)
                        | tray::Action::PauseAi(_)
                        | tray::Action::CopyRecent(_)
                ) {
                    state.with_picker(&app);
                }
                match action {
                    tray::Action::Open => state.show(&app, None, None, false),
                    tray::Action::Settings => app.activate_action("settings", None),
                    tray::Action::Library(command, file) => {
                        use TrayLibraryCommand::*;
                        if matches!(command, Choose | Locate | AllowFileAccess) {
                            state.show(&app, None, None, false);
                        }
                        if let Some(window) = state.window.borrow().as_ref() {
                            let picker = &window.picker;
                            match command {
                                Choose => picker.open_chooser(false),
                                Locate | AllowFileAccess => picker.open_file_chooser(file.as_deref()),
                                Open => picker.open_source(file.as_deref()),
                                Reload => picker.enqueue(Input::Reload),
                            }
                        }
                    }
                    tray::Action::Help(command) => state.run_help(&app, command),
                    tray::Action::IbisWindow => app.activate_action("ibis-window", None),
                    tray::Action::AddReference => app.activate_action("add-reference", None),
                    tray::Action::SearchFromScreen => {
                        state.show(&app, None, None, false);
                        if let Some(window) = state.window.borrow().as_ref() {
                            window.picker.run_command(PickerActionId::SearchFromScreen);
                        }
                    }
                    tray::Action::ReviewAiAdditions => {
                        state.show_library_list(&app, HomeLibraryListId::AddedByAi {});
                    }
                    tray::Action::OpenPreview => preview_window::choose_file(&app),
                    tray::Action::OpenRecentPreview(target, library) => {
                        state.open_preview_target(&app, target, library, None, None);
                    }
                    tray::Action::Quit => app.activate_action("quit", None),
                    tray::Action::AllowPaste => {
                        if let Some(window) = state.window.borrow().as_ref() {
                            window.picker.request_paste(None);
                        }
                    }
                    tray::Action::PausePaste(paused) => {
                        if let Some(window) = state.window.borrow().as_ref() {
                            window
                                .picker
                                .set_preference(Preference::Paste, PreferenceValue::Switch(!paused));
                        }
                    }
                    tray::Action::UndoProjectAppend(append) => {
                        glib::spawn_future_local(async move {
                            let message = match engine::system_call(move |stream| stream.undo_project(&append)).await {
                                Ok(result) => result.message,
                                Err(message) => message,
                            };
                            let notice = gio::Notification::new(&word("picker-native-app"));
                            notice.set_body(Some(&message));
                            app.send_notification(Some("project-undo"), &notice);
                        });
                    }
                    tray::Action::DecideProject(request) => {
                        glib::spawn_future_local(async move {
                            match engine::system_call(move |stream| stream.decide_project(&request)).await {
                                Ok(Some(query)) => system_search::open(query, None),
                                Ok(None) => {}
                                Err(message) => {
                                    let notice = gio::Notification::new(&word("picker-native-app"));
                                    notice.set_body(Some(&message));
                                    app.send_notification(Some("project-additions"), &notice);
                                }
                            }
                        });
                    }
                    tray::Action::PauseAi(paused) => {
                        if let Some(window) = state.window.borrow().as_ref() {
                            window.picker.enqueue(Input::PauseAi(paused));
                        }
                    }
                    tray::Action::CopyRecent(copy) => {
                        // Wayland only grants clipboard ownership to a focused client.
                        if let Some(window) = state.window.borrow().as_ref() {
                            if Compositor::current() != Compositor::X11 {
                                window.present(None);
                            }
                            window.picker.enqueue(Input::CopyRecent(copy));
                        }
                    }
                }
            }
        });
        // Desktop results always refer to the saved library.
        let opener = Rc::downgrade(self);
        let application = app.downgrade();
        system_search::on_open(move |query, token| {
            let (Some(state), Some(app)) = (opener.upgrade(), application.upgrade()) else {
                return;
            };
            state.show_for(&app, None, token.as_deref(), false, None, Some(query));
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

        let settings = gio::SimpleAction::new("settings", None);
        settings.connect_activate(glib::clone!(
            #[weak]
            app,
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                state.with_picker(&app);
                if let Some(window) = state.window.borrow().as_ref() {
                    window
                        .picker
                        .show_settings(&window.window, state.shortcut_status.borrow().as_deref());
                    if let Some(settings) = window.picker.settings.get() {
                        settings.set_live_shortcut(state.live_shortcut.borrow().as_deref());
                    }
                }
            }
        ));
        app.add_action(&settings);

        let welcome = gio::SimpleAction::new("welcome", None);
        welcome.connect_activate(glib::clone!(
            #[weak]
            app,
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                state.with_picker(&app);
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
        let configure_shortcut = gio::SimpleAction::new("welcome-shortcut", None);
        configure_shortcut.connect_activate(glib::clone!(
            #[weak]
            app,
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                if let Some(window) = state.window.borrow().as_ref()
                    && let Some(welcome) = window.picker.welcome.get().filter(|welcome| welcome.is_visible())
                {
                    state.configure_shortcut(&app, welcome.window());
                }
            }
        ));
        app.add_action(&configure_shortcut);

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

        // Every picker key, grouped as Settings > Shortcuts groups them, on Ctrl+?.
        let shortcuts = gio::SimpleAction::new("shortcuts", None);
        shortcuts.connect_activate(glib::clone!(
            #[weak]
            app,
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                let over = app.active_window();
                state.with_picker(&app);
                if let Some(window) = state.window.borrow().as_ref() {
                    window
                        .picker
                        .show_key_help(over.as_ref().unwrap_or(window.window.upcast_ref()));
                }
            }
        ));
        app.add_action(&shortcuts);
        // The Ibis window, from Actions, the tray and Ctrl+Shift+L.
        let window = gio::SimpleAction::new("ibis-window", None);
        window.connect_activate(glib::clone!(
            #[weak]
            app,
            #[weak(rename_to = state)]
            self,
            move |_, _| state.show_ibis_window(&app, Vec::new(), None)
        ));
        app.add_action(&window);
        let document = gio::SimpleAction::new("open-document", Some(glib::VariantTy::STRING));
        document.connect_activate(glib::clone!(
            #[weak]
            app,
            #[weak(rename_to = state)]
            self,
            move |_, path| {
                let Some(path) = path.and_then(glib::Variant::get) else {
                    return;
                };
                let shown = state.window.borrow().clone();
                if let Some(shown) = shown
                    && shown.window.is_visible()
                {
                    shown.picker.step_aside(&shown.window);
                }
                state.show_ibis_window(&app, Vec::new(), None);
                if let Some(window) = state.ibis_window.borrow().as_ref() {
                    window.open_document(path);
                }
            }
        ));
        app.add_action(&document);
        // Cited Since Opening and Add Reference: the picker steps aside for the Ibis window, as on the Mac and Windows.
        for (name, add) in [("cited-since-opening", false), ("add-reference", true)] {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(glib::clone!(
                #[weak]
                app,
                #[weak(rename_to = state)]
                self,
                move |_, _| {
                    // Cloned first: hiding runs GTK handlers that may borrow the picker slot again.
                    let shown = state.window.borrow().clone();
                    if let Some(shown) = shown
                        && shown.window.is_visible()
                    {
                        shown.picker.step_aside(&shown.window);
                    }
                    if !add {
                        return state.show_library_list(&app, HomeLibraryListId::CitedSinceOpening {});
                    }
                    state.show_ibis_window(&app, Vec::new(), Some(HomeSection::Library));
                    if let Some(window) = state.ibis_window.borrow().as_ref() {
                        window.open_add_reference();
                    }
                }
            ));
            app.add_action(&action);
        }
        // A delivered citation joins the Library's cited lists.
        let cited = gio::SimpleAction::new("cited-changed", None);
        cited.connect_activate(glib::clone!(
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                if let Some(window) = state.ibis_window.borrow().as_ref() {
                    window.lists_changed();
                }
            }
        ));
        app.add_action(&cited);
        // The Ibis window follows the picker's library: its commands change that file.
        // It hears `true` once a library is chosen, or one that was still being read is there.
        let library = gio::SimpleAction::new("library-changed", Some(glib::VariantTy::BOOLEAN));
        library.connect_activate(glib::clone!(
            #[weak(rename_to = state)]
            self,
            move |_, read| {
                if let (Some(window), Some(picker)) =
                    (state.ibis_window.borrow().as_ref(), state.window.borrow().as_ref())
                {
                    let read = read.and_then(glib::Variant::get).unwrap_or_default();
                    window.set_library_file(picker.picker.open_library(), read);
                }
            }
        ));
        app.add_action(&library);
        app.set_accels_for_action("app.ibis-window", &["<Control><Shift>l"]);
        app.set_accels_for_action("app.shortcuts", &["<Control>question"]);
        app.set_accels_for_action("app.settings", &["<Control>comma"]);
    }

    fn configure_shortcut(self: &Rc<Self>, app: &adw::Application, window: &impl IsA<gtk::Window>) {
        if !self.shortcut_started.get() {
            self.start_shortcut(app, window);
            return;
        }
        let surface = window.upcast_ref::<gtk::Window>().surface();
        let state = Rc::downgrade(self);
        let app = app.downgrade();
        glib::spawn_future_local(async move {
            if !shortcut::change(surface).await
                && let (Some(state), Some(app)) = (state.upgrade(), app.upgrade())
            {
                state.update_shortcut(&app, None, word("shortcuts-configure-failed"));
            }
        });
    }

    fn start_shortcut(self: &Rc<Self>, app: &adw::Application, window: &impl IsA<gtk::Window>) {
        if self.shortcut_started.replace(true) {
            return;
        }
        if Compositor::current() == Compositor::Hyprland {
            let hint = word_with("shortcuts-hyprland", &[("binding", hyprland::binding())]);
            self.update_shortcut(app, None, hint);
            return;
        }
        let surface = window.upcast_ref::<gtk::Window>().surface();
        let state = Rc::downgrade(self);
        let app = app.downgrade();
        // The desktop's question takes the focus; that is no click away.
        let mut asking = self.window.borrow().as_ref().map(|window| Outside::new(&window.picker));
        glib::spawn_future_local(async move {
            let parent = match surface {
                Some(surface) => shortcut::Parent::export(surface).await,
                None => None,
            };
            let Some(parent) = parent else {
                if let (Some(state), Some(app)) = (state.upgrade(), app.upgrade()) {
                    state.shortcut_started.set(false);
                    state.update_shortcut(&app, None, word("shortcuts-parent-unavailable"));
                }
                return;
            };
            let Ok(mut updates) = shortcut::start(application_id(), &parent) else {
                if let (Some(state), Some(app)) = (state.upgrade(), app.upgrade()) {
                    state.shortcut_started.set(false);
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
                    asking.take();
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
                        state.shortcut_started.set(false);
                        state.update_shortcut(&app, None, word("shortcuts-open-from-launcher"));
                    }
                    Err(Failure::Denied) => {
                        state.shortcut_started.set(false);
                        state.update_shortcut(&app, None, word("shortcuts-not-assigned"));
                    }
                    Err(Failure::Unavailable) => {
                        state.shortcut_started.set(false);
                        state.update_shortcut(&app, None, word("shortcuts-refusal-unavailable"))
                    }
                }
            }
        });
    }

    // A search-provider or Preview launch can register the tray without
    // opening a picker. Retire this subscription before the picker takes over.
    fn follow_tray(self: &Rc<Self>) {
        let owner = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let Ok(Ok((process, mut stream))) = gio::spawn_blocking(Process::start_picker).await else {
                return;
            };
            let Some(mut changes) = stream.changes.take() else {
                return;
            };
            let Some(state) = owner.upgrade().filter(|state| state.window.borrow().is_none()) else {
                return;
            };
            let id = process.id();
            state.tray_session.replace(Some(process));
            drop(state);
            let mut turn = Turn::ResyncChanges;
            loop {
                let Ok(Ok((next, reply))) = gio::spawn_blocking(move || {
                    let reply = stream.turn(turn)?;
                    Ok::<_, io::Error>((stream, reply))
                })
                .await
                else {
                    return;
                };
                stream = next;
                let Some(state) = owner.upgrade() else { return };
                if state.tray_session.borrow().as_ref().map(Process::id) != Some(id) {
                    return;
                }
                if let Reply::Settings(saved) = reply {
                    tray::settings(&saved);
                }
                drop(state);
                let Some(notices) = changes.recv().await else { return };
                turn = if notices.iter().any(|n| matches!(n, engine::Notice::Resync)) {
                    Turn::ResyncChanges
                } else {
                    Turn::ReadSettings
                };
            }
        });
    }

    fn desktop_changes(self: &Rc<Self>, app: &adw::Application) {
        use ibis_core::contract::events::Event;
        let owner = Rc::downgrade(self);
        let app = app.downgrade();
        glib::spawn_future_local(async move {
            let mut shown = None;
            let mut told = None;
            let mut noticed = 0;
            while owner.upgrade().is_some() {
                let connected = gio::spawn_blocking(|| {
                    let (process, mut stream) = Process::start_picker()?;
                    stream.subscribe_desktop()?;
                    Ok::<_, std::io::Error>((process, stream))
                })
                .await;
                if let Ok(Ok((_process, mut stream))) = connected {
                    let Some(mut changes) = stream.changes.take() else {
                        return;
                    };
                    'subscription: while let Some(notices) = changes.recv().await {
                        for notice in notices {
                            let change = match notice {
                                engine::Notice::Worker(change) => change,
                                engine::Notice::Resync => break 'subscription,
                                _ => continue,
                            };
                            let (Some(owner), Some(app)) = (owner.upgrade(), app.upgrade()) else {
                                return;
                            };
                            match change.event {
                                Event::Editor { request } => owner.editor_changed(&app, request, &mut shown),
                                Event::AiAdditions { state } => {
                                    tray::set_ai_additions(&state);
                                    if let Some(window) = owner.ibis_window.borrow().as_ref() {
                                        window.lists_changed();
                                    }
                                }
                                Event::ProjectAdditions { undo, open, notice } => {
                                    if let Some(notice) = notice.filter(|notice| notice.id > noticed) {
                                        noticed = notice.id;
                                        let alert = gio::Notification::new(&word("picker-native-app"));
                                        alert.set_body(Some(&notice.text));
                                        app.send_notification(Some("project-additions"), &alert);
                                    }
                                    tray::set_project_additions(undo, open);
                                }
                                Event::Update { result } => settings::updates::changed(&app, &result, &mut told),
                                _ => {}
                            }
                        }
                    }
                }
                if let (Some(owner), Some(app)) = (owner.upgrade(), app.upgrade()) {
                    owner.editor_changed(&app, None, &mut shown);
                }
                glib::timeout_future(Duration::from_secs(2)).await;
            }
        });
    }

    fn editor_changed(self: &Rc<Self>, app: &adw::Application, waiting: Option<String>, shown: &mut Option<String>) {
        let owner = self;
        let current = owner.window.borrow().clone();
        if let Some(window) = &current
            && window
                .picker
                .editor
                .borrow()
                .as_ref()
                .is_some_and(|id| waiting.as_ref() != Some(id))
            && !window.picker.editor_delivering.get()
        {
            window.picker.editor.replace(None);
            if window.window.is_visible() {
                window.window.close();
            }
        }
        if *shown != waiting {
            *shown = None;
            if let Some(request) = waiting
                && current.as_ref().is_none_or(|window| {
                    !window.picker.settings.get().is_some_and(|view| view.is_visible())
                        && !window.picker.welcome.get().is_some_and(|view| view.is_visible())
                })
            {
                owner.show_for(app, None, None, false, Some(request.clone()), None);
                *shown = Some(request);
            }
        }
    }

    /// One Help item, as the engine declares Help for every system.
    fn run_help(self: &Rc<Self>, app: &adw::Application, command: declaration::HelpCommand) {
        use declaration::HelpCommand::*;
        let open = |uri: &str| {
            let parent = self
                .window
                .borrow()
                .as_ref()
                .map(|window| window.window.clone().upcast::<gtk::Window>());
            gtk::UriLauncher::new(uri).launch(parent.as_ref(), gio::Cancellable::NONE, |_| {});
        };
        match command {
            Welcome => app.activate_action("welcome", None),
            KeyboardShortcuts => {
                self.show(app, None, None, false);
                app.activate_action("shortcuts", None);
            }
            WhatsNew { url } => open(url),
            Feedback { form, .. } => open(&about::feedback(form)),
            CopyDiagnostics => app.activate_action("copy-diagnostics", None),
            About => app.activate_action("about", None),
            // The Demo window is the Mac's; GNOME's Help does not list it.
            Demo => unreachable!("macOS only"),
        }
    }

    /// The Ibis window with the picker's draft, and with references to share or a section to show.
    fn show_ibis_window(
        self: &Rc<Self>,
        app: &adw::Application,
        references: Vec<ItemRef>,
        section: Option<HomeSection>,
    ) {
        let (draft, file, references) = match self.window.borrow().as_ref() {
            Some(window) => {
                let picker = &window.picker;
                let draft: Vec<_> = (picker.entries.borrow().iter())
                    .filter(|entry| entry.added)
                    .map(|entry| entry.row.id.clone())
                    .collect();
                let shared = picker.share.take();
                (
                    draft,
                    picker.open_library(),
                    if references.is_empty() { shared } else { references },
                )
            }
            None => (Vec::new(), None, references),
        };
        let mut shown = self.ibis_window.borrow_mut();
        let window = shown.get_or_insert_with(|| ibis_window::IbisWindow::new(app, self.home_hooks(app)));
        window.set_library_file(file, false);
        window.present(draft, references, section);
    }

    /// The Library with one of its lists.
    fn show_library_list(self: &Rc<Self>, app: &adw::Application, list: HomeLibraryListId) {
        self.show_ibis_window(app, Vec::new(), Some(HomeSection::Library));
        if let Some(window) = self.ibis_window.borrow().as_ref() {
            window.show_list(list);
        }
    }

    fn open_preview_target(
        &self,
        app: &adw::Application,
        target: ibis_engine::preview::contract::PreviewTargetRequest,
        library: Option<String>,
        printed: Option<String>,
        find: Option<String>,
    ) {
        let picker = self
            .window
            .borrow()
            .as_ref()
            .filter(|window| window.window.is_visible())
            .map(|window| Rc::clone(&window.picker));
        let client = picker
            .as_ref()
            .map_or_else(preview_client::Client::standalone, Picker::preview_client);
        let picker = picker.as_ref().map(Rc::downgrade);
        let location = preview_window::Location {
            printed,
            query: find,
            ..Default::default()
        };
        preview_window::open(app, client, target, library, location, move || {
            if let Some(picker) = picker.as_ref().and_then(std::rc::Weak::upgrade) {
                picker.enqueue(Input::Edit(PickerIntent::Preview));
            }
        });
    }

    fn home_hooks(self: &Rc<Self>, app: &adw::Application) -> ibis_window::Hooks {
        let (state, application) = (Rc::downgrade(self), app.downgrade());
        let (opener, picker_app) = (state.clone(), application.clone());
        let (library, library_app) = (state.clone(), application.clone());
        let (changed, lookup) = (state.clone(), state.clone());
        let (preview_owner, preview_app) = (state.clone(), application.clone());
        ibis_window::Hooks {
            preview_reference: Box::new(move |item, file| {
                if let (Some(state), Some(app)) = (preview_owner.upgrade(), preview_app.upgrade()) {
                    state.open_preview_target(&app, preview_client::item_target(&item), file, None, None);
                }
            }),
            open_picker: Box::new(move || {
                if let (Some(state), Some(app)) = (opener.upgrade(), picker_app.upgrade()) {
                    state.show(&app, None, None, false);
                }
            }),
            look_up: Box::new(move |clue, file| {
                if let (Some(state), Some(app)) = (lookup.upgrade(), application.upgrade()) {
                    state.show(&app, file, None, false);
                    if let Some(window) = state.window.borrow().as_ref() {
                        window.picker.enqueue(Input::Edit(clue));
                    }
                }
            }),
            use_library: Box::new(move |path| {
                if let Some(state) = changed.upgrade()
                    && let Some(window) = state.window.borrow().as_ref()
                {
                    window.picker.choose_source(path);
                }
            }),
            choose_library: Box::new(move |new_file| {
                if let (Some(state), Some(app)) = (library.upgrade(), library_app.upgrade()) {
                    state.with_picker(&app);
                    if let Some(window) = state.window.borrow().as_ref() {
                        match new_file {
                            Some(name) => window.picker.start_library(&name),
                            None => window.picker.open_chooser(false),
                        }
                    }
                }
            }),
        }
    }

    fn launch(self: &Rc<Self>, app: &adw::Application, file: Option<String>) {
        if Compositor::current() == Compositor::Kwin && !self.kwin.initialized() {
            let (state, app, hold) = (Rc::clone(self), app.clone(), app.hold());
            glib::spawn_future_local(async move {
                let _hold = hold;
                state.kwin.get_or_init(|| kwin::watch(&app)).await;
                state.show(&app, file, None, false);
            });
        } else {
            // Hyprland's binding activates the launcher, including during practice.
            let from_binding = file.is_none() && Compositor::current() == Compositor::Hyprland;
            self.show(app, file, None, from_binding);
        }
    }

    /// Settings, Welcome and the list of keys belong to the picker, which can be closed.
    /// It is then made again without being shown, except that a first run still opens Welcome.
    fn with_picker(self: &Rc<Self>, app: &adw::Application) {
        if self.window.borrow().is_some() {
            return;
        }
        self.show(app, None, None, false);
        if let Some(window) = self.window.borrow().as_ref()
            && let Some(open) = window.picker.first_open.take()
        {
            window.picker.first_open.replace(Some(Box::new(move |first_run| {
                if first_run {
                    open(first_run);
                }
            })));
        }
    }

    fn show(self: &Rc<Self>, app: &adw::Application, file: Option<String>, token: Option<&str>, from_shortcut: bool) {
        self.show_for(app, file, token, from_shortcut, None, None);
    }

    fn show_for(
        self: &Rc<Self>,
        app: &adw::Application,
        file: Option<String>,
        token: Option<&str>,
        from_shortcut: bool,
        editor: Option<String>,
        desktop_query: Option<String>,
    ) {
        let pdf = preview_window::active_title();
        let current = self.window.borrow().clone();
        match current {
            Some(window)
                if file
                    .as_ref()
                    .is_none_or(|file| window.picker.file.borrow().as_ref() == Some(file)) =>
            {
                if let Some(welcome) = window.picker.welcome.get().filter(|welcome| welcome.is_visible()) {
                    if from_shortcut && welcome.waiting_for_shortcut() {
                        // Welcome's practice pages: the real shortcut opens the practice picker over sample papers.
                        window.present(token);
                        window.picker.enqueue(Input::WelcomePractice);
                        return;
                    } else {
                        welcome.present(
                            self.live_shortcut.borrow().as_deref(),
                            self.shortcut_status.borrow().as_deref(),
                        );
                        return;
                    }
                }
                if desktop_query.is_some() {
                    window.picker.file.take();
                }
                window.picker.editor.replace(editor.clone());
                if editor.is_none() {
                    let focus = &window.picker.delivery.focus;
                    focus.watch(self.kwin.get().and_then(Option::as_ref));
                    focus.capture(&window.window);
                } else {
                    window.picker.applying_query.set(true);
                    window.picker.search.set_text("");
                    window.picker.applying_query.set(false);
                }
                window.present(token);
                window.picker.summoned();
                if editor.is_none() && desktop_query.is_none() {
                    if let Some(text) = pdf {
                        window.picker.enqueue(Input::Edit(PickerIntent::Suggest {
                            source: PickerSuggestionKind::Pdf,
                            text,
                        }));
                    } else {
                        window.picker.seed_from_selection();
                    }
                }
            }
            _ => {
                self.close();
                self.tray_session.take();
                let may_show_welcome = file.is_none() && editor.is_none();
                let window = Rc::new(Picker::new_window(app, file));
                window
                    .picker
                    .delivery
                    .focus
                    .watch(self.kwin.get().and_then(Option::as_ref));
                window.set_shortcut_status(self.shortcut_status.borrow().as_deref());
                window.picker.accept_files(&window.window);
                let picker = Rc::clone(&window.picker);
                let state = Rc::downgrade(self);
                window.window.connect_close_request(move |window| {
                    if let Some(state) = state.upgrade() {
                        if state.hold.borrow().is_some() || picker.keep_open.get() {
                            picker.step_aside(window);
                            return glib::Propagation::Stop;
                        }
                        state.window.take();
                    }
                    picker.close();
                    glib::Propagation::Proceed
                });
                // GTK and the input method still get the first press. Repeats cannot
                // run the next dismissal step before the key is released.
                let escape = gtk::EventControllerKey::new();
                escape.set_propagation_phase(gtk::PropagationPhase::Capture);
                escape.connect_key_pressed(glib::clone!(
                    #[weak(rename_to = picker)]
                    window.picker,
                    #[upgrade_or]
                    glib::Propagation::Proceed,
                    move |_, key, _, modifiers| {
                        if key == gdk::Key::Escape
                            && (modifiers & gtk::accelerator_get_default_mod_mask()).is_empty()
                            && picker.escape_held.replace(true)
                            && !picker.composing.get()
                        {
                            return glib::Propagation::Stop;
                        }
                        glib::Propagation::Proceed
                    }
                ));
                escape.connect_key_released(glib::clone!(
                    #[weak(rename_to = picker)]
                    window.picker,
                    move |_, key, _, _| {
                        if key == gdk::Key::Escape {
                            picker.escape_held.set(false);
                        }
                    }
                ));
                window.window.add_controller(escape);
                window.picker.window_keys(&window.window);
                // Clicking another app hides the picker, as on the Mac and Windows. GTK settles
                // the newly active window after this notification, so the check waits a turn.
                let click_away = Rc::downgrade(&window.picker);
                window.window.connect_is_active_notify(move |shown| {
                    if shown.is_active() {
                        if let Some(picker) = click_away.upgrade() {
                            picker.escape_held.set(false);
                        }
                        return;
                    }
                    if let Some(picker) = click_away.upgrade() {
                        picker.cancel_speech();
                        if picker.keep_open.get() && picker.suggestion.row.is_visible() {
                            picker.enqueue(Input::Edit(PickerIntent::DismissSuggestion));
                        }
                    }
                    if !shown.is_visible() {
                        return;
                    }
                    let (shown, picker) = (shown.clone(), click_away.clone());
                    glib::idle_add_local_once(move || {
                        if let Some(picker) = picker.upgrade()
                            && shown.is_visible()
                            && !shown.is_active()
                            && !picker.stays_on_click_away(&shown)
                        {
                            picker.step_aside(&shown);
                        }
                    });
                });
                self.window.replace(Some(window.clone()));
                window.picker.editor.replace(editor.clone());
                if editor.is_none() {
                    window.picker.delivery.focus.capture(&window.window);
                }
                // Welcome asks for the shortcut where it is first tried; without
                // Welcome, or if that closed early, the picker asks as it appears.
                window.window.connect_map({
                    let owner = Rc::downgrade(self);
                    let app = app.downgrade();
                    let picker = Rc::downgrade(&window.picker);
                    move |window| {
                        if let (Some(owner), Some(app), Some(picker)) =
                            (owner.upgrade(), app.upgrade(), picker.upgrade())
                            && picker.welcome.get().is_none_or(|welcome| !welcome.is_visible())
                        {
                            owner.start_shortcut(&app, window);
                        }
                    }
                });
                if may_show_welcome {
                    let owner = Rc::downgrade(self);
                    let weak_window = Rc::downgrade(&window);
                    let stay_open = app.hold();
                    let app = app.downgrade();
                    let token = token.map(str::to_owned);
                    window.picker.first_open.replace(Some(Box::new(move |first_run| {
                        let _hold = stay_open;
                        if let (Some(owner), Some(window), Some(app)) =
                            (owner.upgrade(), weak_window.upgrade(), app.upgrade())
                        {
                            if first_run {
                                owner.show_ibis_window(&app, Vec::new(), Some(HomeSection::Library));
                                window.picker.show_welcome(
                                    &window.window,
                                    owner.live_shortcut.borrow().as_deref(),
                                    owner.shortcut_status.borrow().as_deref(),
                                );
                            } else {
                                window.present(token.as_deref());
                            }
                        }
                    })));
                } else {
                    window.present(token);
                }
                window.picker.start(true);
                if editor.is_none()
                    && let Some(text) = pdf
                {
                    window.picker.enqueue(Input::Edit(PickerIntent::Suggest {
                        source: PickerSuggestionKind::Pdf,
                        text,
                    }));
                }
            }
        }
        if let Some(query) = desktop_query
            && let Some(window) = self.window.borrow().as_ref()
        {
            let picker = &window.picker;
            picker.format.dismiss();
            picker.applying_query.set(true);
            picker.search.set_text(&query);
            picker.search.set_position(-1);
            picker.applying_query.set(false);
            picker.search_changed();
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
            if let Some(settings) = window.picker.settings.get() {
                settings.set_live_shortcut(shortcut.as_deref());
            }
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
        self.picker.fit_frame();
        self.window.present();
        self.picker.search.grab_focus();
    }

    fn set_shortcut_status(&self, status: Option<&str>) {
        self.picker.shortcut_status.set_text(status.unwrap_or_default());
        if let Some(settings) = self.picker.settings.get() {
            settings.set_shortcut(status);
        }
    }
}

/// A system window is open for the picker, which stays until this is dropped.
struct Outside(std::rc::Weak<Picker>);

impl Outside {
    fn new(picker: &Rc<Picker>) -> Self {
        picker.outside.set(picker.outside.get() + 1);
        Self(Rc::downgrade(picker))
    }
}

impl Drop for Outside {
    fn drop(&mut self) {
        if let Some(picker) = self.0.upgrade() {
            picker.outside.set(picker.outside.get().saturating_sub(1));
        }
    }
}

enum Input {
    /// A summon of the open window: opens again on the same connection.
    Open(Option<String>),
    Reload,
    /// Undo switched the library back.
    ReopenLibrary,
    LibraryChanged(Box<PickerOpenResult>),
    ResyncChanges,
    Worker(Box<ibis_core::contract::events::Change>),
    ReadSettings,
    CopyRecent(RecentAction),
    SetPreference(Preference, PreferenceValue),
    SetEditorEndpoint(bool),
    ChooseWritingPlaces(Vec<ibis_core::contract::settings::WritingPlace>),
    UseRecommended(bool, bool),
    SetUnpaywallEmail(Option<String>),
    SetKey(PickerActionId, Option<String>),
    OpenSettingsFile,
    ResetSettings,
    ClearHistory,
    UndoReset(u64),
    PauseAi(bool),
    RecordUse(Option<PickerActionId>, bool),
    NoticeShown(u64, NoticePrompt),
    ChooseLibrary(String),
    ChooseZotero,
    StartLibrary(String),
    RestoreNightly,
    Discover,
    Command(PickerActionId),
    Edit(PickerIntent),
    EditReference(PickerEditTarget),
    StartPractice,
    /// Welcome's Try it page: practice over sample papers, whatever the picker shows.
    WelcomePractice,
    ShowRowMenu(Option<ItemRef>),
    UseFormat(String),
    FormatMenu,
    FormatPreview,
    WhyFormat,
    /// The engine's formatted citation and entry for the reference Peek shows.
    Peek(ItemRef, u64),
    PreviewTurn(
        u64,
        &'static str,
        serde_json::Value,
        tokio::sync::oneshot::Sender<preview_client::Result>,
    ),
    /// Copy the diagnostics report, as the Mac's Help menu does, with whether the shortcut is live.
    Diagnostics(bool),
    ChangeFormat(PickerChangeFormatRequest),
    CopyOnlineResult,
    /// Return, the main button or a chosen row: the input it was made at, and what the engine is asked.
    Press(u64, PickerIntent),
    /// The engine answered a press with a delivery.
    Deliver(Box<PickerDelivery>),
    /// Show what the engine kept after it refused an input, with its words.
    Recover(String),
}

type FirstOpen = Box<dyn FnOnce(bool)>;

struct PendingSpeech {
    query: String,
    results: PickerResultAnnouncement,
    timer: glib::SourceId,
}

struct Picker {
    search: gtk::Entry,
    search_icon: Cell<SearchIcon>,
    format_mark: gtk::Label,
    search_prompt: RefCell<Option<String>>,
    /// Small tools beside an empty Search.
    clipboard_tool: gtk::Button,
    search_tools: [(PickerActionId, gtk::Button); 2],
    reading_screen: Cell<bool>,
    escape_steps: RefCell<Vec<PickerEscapeStep>>,
    stay_rules: RefCell<Vec<PickerStayRule>>,
    escape_held: Cell<bool>,
    /// The pin and size on the engine's latest screen.
    keep_open: Cell<bool>,
    copy_confirmation: RefCell<Option<String>>,
    screen_size: Cell<Option<PickerSize>>,
    /// A dialog of another process (the file chooser portal) is open over the picker.
    outside: Cell<u32>,
    /// The one suggestion row above the results.
    suggestion: suggestion::SuggestionRow,
    results: gtk::ListBox,
    preview: gtk::Label,
    /// "N References" under the citation once it holds more than one.
    reference_count: gtk::Label,
    details_button: gtk::Button,
    /// The shelf's disclosure: down at rest, up while its references show.
    shelf_chevron: gtk::Image,
    /// Results, or the citation's references opened in their place.
    result_stack: gtk::Stack,
    /// The opened citation: the shelf on top, its references or editor below, as on the Mac.
    details_page: gtk::Box,
    /// The reference whose editor is open.
    details_item: RefCell<Option<ItemRef>>,
    details_header: gtk::Box,
    /// The citation's own commands, as the engine lists them.
    citation_options: gtk::MenuButton,
    citation_menu: gio::Menu,
    citation_commands: RefCell<Vec<(PickerActionId, String, Option<bool>)>>,
    details_selection: Cell<usize>,
    /// Where the shelf rests while closed: after the notice line.
    shelf_home: gtk::Box,
    details_open: RefCell<Option<gtk::Widget>>,
    /// The open citation lists its references, so the list follows each change.
    references_shown: Cell<bool>,
    shelf: RefCell<Option<PickerShelf>>,
    /// Peek shares the results area and leaves keyboard focus in Search.
    peek_pane: gtk::ScrolledWindow,
    peek: RefCell<Option<ItemRef>>,
    peek_enabled: Cell<bool>,
    peek_target: RefCell<Option<Row>>,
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
    section_heads: RefCell<Vec<SectionHead>>,
    /// The rows drawn with the citation's check, with their locators.
    marked: RefCell<Vec<(ItemRef, Option<String>)>>,
    pending_speech: RefCell<Option<PendingSpeech>>,
    action_keys: RefCell<Vec<(PickerActionId, Vec<Binding>)>>,
    applying_query: Cell<bool>,
    /// The selected text last used as the query, so a selection left behind is used once.
    used_selection: RefCell<Option<String>>,
    /// An input method, such as Japanese or Chinese, is composing text not committed yet.
    composing: Cell<bool>,
    practice: Cell<bool>,
    /// Try Sample References, the empty list's primary action.
    sample_button: gtk::Button,
    empty_others: [gtk::Button; 2],
    empty_other_actions: [Cell<Option<PickerActionId>>; 2],
    empty_icon: gtk::Image,
    empty_card: gtk::Box,
    empty_actions: adw::WrapBox,
    /// The settings change Undo was last offered for.
    undo_offered: Cell<u64>,
    /// The library button finds a missing file rather than choosing another.
    locating: Cell<bool>,
    /// The chosen library's file, for Locate and Open Library.
    library_file: RefCell<Option<String>>,
    /// Practice Citation, the bar's action while practising.
    practice_button: gtk::Button,
    practice_status: gtk::Label,
    practice_can_complete: Cell<bool>,
    repeat_reference: RefCell<Option<String>>,
    delivery: delivery::Delivery,
    /// Return pastes, so Copy is worth a button of its own.
    pastes: Cell<bool>,
    copy_keys: RefCell<Vec<Binding>>,
    /// The engine's Tab-to-add key, present only while it adds.
    add_key: RefCell<Option<Binding>>,
    /// The selection in the search field is one Ibis made, not the person's.
    seeded: Cell<bool>,
    /// The key whose press ran a command. GTK reports a held key as new presses.
    held_key: Cell<Option<u32>>,
    /// Backspace is held since there was text to delete, so it removes no reference.
    deleting: Cell<bool>,
    status: gtk::Label,
    /// The notice's one fix and its Dismiss, as on the Mac.
    notice_fix: gtk::Button,
    notice_dismiss: gtk::Button,
    /// Shown while Keep Window Open is on, as the Mac's pin; pressing it lets the picker hide again.
    pin: gtk::ToggleButton,
    notice: RefCell<Option<PickerNotice>>,
    notice_timer: RefCell<Option<glib::SourceId>>,
    notice_paused: Cell<Option<u64>>,
    notice_hovered: Cell<bool>,
    notice_focused: Cell<bool>,
    empty_title: gtk::Label,
    empty_detail: gtk::Label,
    hint: gtk::Label,
    commands: gtk::Button,
    footer: adw::WrapBox,
    footer_shown: Cell<bool>,
    add_reference: gtk::Button,
    details_copy: gtk::Button,
    copy: gtk::Button,
    format: Rc<format::Selector>,
    choose_library: gtk::Button,
    /// The picker's frame, held to the preset's width.
    frame: Cell<Option<(i32, i32)>>,
    /// A delivery's receipt, in the action row beside Copy for a few seconds.
    receipt: Receipt,
    shortcut_status: gtk::Label,
    declaration: OnceCell<Rc<Declaration>>,
    settings: OnceCell<settings::Settings>,
    welcome: OnceCell<settings::Welcome>,
    first_open: RefCell<Option<FirstOpen>>,
    shown_notice: Cell<Option<(u64, NoticePrompt)>>,
    /// The backup copy this Ibis last said was waiting.
    told_newer_settings: Cell<Option<ibis_core::contract::Fingerprint>>,
    file: RefCell<Option<String>>,
    editor: RefCell<Option<String>>,
    editor_delivering: Cell<bool>,
    library_extensions: RefCell<Vec<String>>,
    /// Choose Library waits for a discovery read before offering its sheet.
    offering_sources: Cell<bool>,
    process: RefCell<Option<Process>>,
    stream: Cell<Option<Stream>>,
    rows: RefCell<Vec<Row>>,
    /// The commands on the latest screen, for the row menu.
    row_actions: RefCell<Vec<PickerAction>>,
    /// The engine targets a visible result or the chosen shelf entry.
    row_menu_target: RefCell<Option<ItemRef>>,
    /// Each row's own commands: copy its key, DOI or entry, open its PDF.
    row_menus: RefCell<Vec<PickerRowMenu>>,
    /// A row's menu is open; it sits under Search, so Search's keys leave it alone.
    row_menu_open: Cell<bool>,
    /// The references Share These References hands to the Ibis window.
    share: RefCell<Vec<ItemRef>>,
    pending: RefCell<VecDeque<Input>>,
    search_revision: Cell<u64>,
    /// A refused search leaves the engine and the search field on different input.
    search_started: Cell<Option<Instant>>,
    loading: Cell<Option<u64>>,
    ticket: RefCell<Option<Preview>>,
    palette: RefCell<Option<PickerPalette>>,
    submit_keys: RefCell<Vec<Binding>>,
    online_result: RefCell<Option<String>>,
    reviewing_addition: Cell<bool>,
    accept_row_input: Cell<bool>,
    /// When the last press was made, to time its delivery.
    pressed: Cell<Option<Instant>>,
    /// How often the clipboard has changed, and how often it had at the last press.
    clipboard_changes: Rc<Cell<u64>>,
    clipboard_at_press: Cell<u64>,
    input_revision: Cell<u64>,
    closed: Cell<bool>,
    /// A lost connection was started again and has not opened yet.
    restarted: Cell<bool>,
    /// Alt held alone for a moment: the visible rows show the Alt+number that delivers them.
    numbers: RefCell<Option<glib::SourceId>>,
    numbering: Cell<bool>,
    picker_size: Cell<PickerSize>,
    double_click_sends: Cell<bool>,
    /// The next opening is the first on a new engine connection.
    new_connection: Cell<bool>,
    presentation: Cell<u64>,
    /// Settings > Citing > Show item type: a reference row leads with what it is, as on the Mac and Windows.
    show_item_type: Cell<bool>,
    /// The value the shown rows were built with, so a change rebuilds them.
    shown_item_type: Cell<bool>,
    shown_practice: Cell<bool>,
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
            .min_content_height(layout_tokens::PICKER_ROW as i32)
            .focusable(false)
            .propagate_natural_height(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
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
        // How many references the citation holds, a round badge beside the chevron, as on the Mac.
        let reference_count = gtk::Label::builder()
            .valign(gtk::Align::Center)
            .visible(false)
            .css_classes(["caption", "ibis-count"])
            .build();
        // The shelf: the Ibis quote marks, the citation, the count and a chevron, on a libadwaita card that
        // takes clicks, so it reads as something that opens, as the Mac's glass shelf does.
        let quote = gtk::Image::builder()
            .icon_name("ibis-quote-symbolic")
            .pixel_size(design::ICON_LEAD)
            .valign(gtk::Align::Center)
            .css_classes(["ibis-quote"])
            .build();
        quote.set_accessible_role(gtk::AccessibleRole::Presentation);
        let chevron = gtk::Image::builder()
            .icon_name("pan-down-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["dim-label"])
            .build();
        chevron.set_accessible_role(gtk::AccessibleRole::Presentation);
        let shelf = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
        shelf.append(&quote);
        shelf.append(&preview);
        shelf.append(&reference_count);
        shelf.append(&chevron);
        let details_button = gtk::Button::builder()
            .child(&shelf)
            .hexpand(true)
            .visible(false)
            .css_classes(["card", "ibis-shelf"])
            .build();
        details_button.set_tooltip_text(Some(&word("picker-citation-details")));
        details_button.update_state(&[gtk::accessible::State::Expanded(Some(false))]);
        let status = gtk::Label::builder().wrap(true).xalign(0.0).build();
        let empty_title = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .accessible_role(gtk::AccessibleRole::Heading)
            .css_classes(["heading"])
            .build();
        let empty_detail = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .build();
        let hint = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).build();
        let copy = gtk::Button::builder()
            .label(word("picker-native-copy-citation"))
            .sensitive(false)
            .css_classes(["suggested-action"])
            .build();
        let format = format::Selector::new(&search);
        let choose_library = gtk::Button::builder()
            .label(word("picker-choose-library-menu"))
            .visible(false)
            .css_classes(["pill"])
            .build();
        let empty_card = gtk::Box::builder()
            .spacing(design::GAP_GROUP)
            .valign(gtk::Align::Start)
            .margin_top(design::GAP_RELATED)
            .margin_bottom(design::GAP_RELATED)
            .css_classes(["card", "ibis-state-card"])
            .visible(false)
            .build();
        let empty_icon = gtk::Image::builder()
            .valign(gtk::Align::Start)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        let empty_text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_TIGHT)
            .hexpand(true)
            .build();
        empty_card.append(&empty_icon);
        empty_card.append(&empty_text);
        let sample_button = gtk::Button::builder().visible(false).css_classes(["pill"]).build();
        // The engine's other ways out, such as Open Library or Clear Search.
        let empty_others = [(); 2].map(|_| gtk::Button::builder().visible(false).css_classes(["pill"]).build());
        let empty_actions = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .halign(gtk::Align::Start)
            .margin_top(design::GAP_TIGHT)
            .build();
        empty_actions.append(&sample_button);
        empty_actions.append(&choose_library);
        for button in &empty_others {
            empty_actions.append(button);
        }
        empty_text.append(&empty_title);
        empty_text.append(&empty_detail);
        empty_text.append(&empty_actions);
        results.set_placeholder(Some(&empty_card));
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
        // Format leads, with Commands and the primary action together at the trailing edge.
        let delivery = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .css_classes(["ibis-action-row"])
            .build();
        format.button.set_valign(gtk::Align::Center);
        copy.set_valign(gtk::Align::Center);
        copy.set_visible(false);
        let add_reference = gtk::Button::with_label(&word("picker-details-add"));
        add_reference.set_valign(gtk::Align::Center);
        add_reference.set_visible(false);
        let details_copy = gtk::Button::with_label(&word("picker-native-copy"));
        details_copy.set_valign(gtk::Align::Center);
        details_copy.set_visible(false);
        let commands = gtk::Button::builder()
            .label(word("picker-commands"))
            .valign(gtk::Align::Center)
            .build();
        delivery.append(&format.button);
        delivery.append(&add_reference);
        // The gap holds a delivery's receipt, so a receipt never covers the list or moves a control.
        let receipt = Receipt::new();
        receipt.line.set_hexpand(true);
        delivery.append(&receipt.line);
        delivery.append(&practice_status);
        delivery.append(&commands);
        delivery.append(&details_copy);
        delivery.append(&copy);
        delivery.append(&practice_button);

        // Full-width dividers part the bands, as on the Mac: header, list, preview strip, action row.
        // The shelf has its own card inset. Applying the band inset too would indent it twice.
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        let divider = |band: &gtk::Widget| {
            let line = gtk::Separator::new(gtk::Orientation::Horizontal);
            band.bind_property("visible", &line, "visible").sync_create().build();
            line
        };
        for band in [
            scrolled.upcast_ref::<gtk::Widget>(),
            hint.upcast_ref(),
            delivery.upcast_ref(),
        ] {
            band.set_margin_start(crate::layout_tokens::PICKER_INSET as i32);
            band.set_margin_end(crate::layout_tokens::PICKER_INSET as i32);
        }
        hint.set_margin_top(design::GAP_RELATED);
        hint.set_margin_bottom(design::GAP_RELATED);
        let suggestion = suggestion::SuggestionRow::new();
        // Opening the citation shows its references where the results were, under the shelf, so the
        // list opens downward from the citation on every system.
        let details_page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_RELATED)
            .margin_top(design::GAP_RELATED)
            .build();
        let details_header = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let citation_menu = gio::Menu::new();
        let options_label = word("picker-citation-details");
        let citation_options = gtk::MenuButton::builder()
            .menu_model(&citation_menu)
            .icon_name("view-more-symbolic")
            .tooltip_text(&options_label)
            .css_classes(["flat"])
            .valign(gtk::Align::Center)
            .margin_end(layout_tokens::PICKER_INSET as i32)
            .visible(false)
            .build();
        citation_options.update_property(&[gtk::accessible::Property::Label(&options_label)]);
        details_header.append(&citation_options);
        details_page.append(&details_header);
        let result_stack = gtk::Stack::builder()
            .vexpand(true)
            .vhomogeneous(false)
            .transition_type(gtk::StackTransitionType::None)
            .build();
        let results_page = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        scrolled.set_hexpand(true);
        results_page.append(&scrolled);
        let peek_pane = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .width_request(280)
            .min_content_height(layout_tokens::PICKER_MIN_HEIGHT as i32)
            .can_focus(false)
            .visible(false)
            .build();
        let separator = gtk::Separator::new(gtk::Orientation::Vertical);
        peek_pane
            .bind_property("visible", &separator, "visible")
            .sync_create()
            .build();
        results_page.append(&separator);
        results_page.append(&peek_pane);
        result_stack.add_named(&results_page, Some("results"));
        result_stack.add_named(&details_page, Some("details"));
        result_stack.add_named(&format.page, Some("format"));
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
        let notice_line = gtk::Box::builder()
            .spacing(design::GAP_RELATED)
            .margin_start(crate::layout_tokens::PICKER_INSET as i32)
            .margin_end(crate::layout_tokens::PICKER_INSET as i32)
            .margin_top(design::GAP_TIGHT)
            .margin_bottom(design::GAP_TIGHT)
            .build();
        notice_line.append(&status);
        status
            .bind_property("visible", &notice_line, "visible")
            .sync_create()
            .build();
        notice_line.append(&notice_fix);
        notice_line.append(&notice_dismiss);
        use ibis_engine::picker::layout::{PICKER_FOOTER, PickerFooterBand};
        let shelf_home = gtk::Box::new(gtk::Orientation::Vertical, 0);
        shelf_home.append(&details_button);
        content.append(&suggestion.row);
        content.append(&divider(suggestion.row.upcast_ref()));
        content.append(&hint);
        content.append(&result_stack);
        for band in PICKER_FOOTER {
            match band {
                PickerFooterBand::Notice => content.append(&notice_line),
                PickerFooterBand::Citation => content.append(&shelf_home),
                PickerFooterBand::Actions => {
                    content.append(&divider(delivery.upcast_ref()));
                    content.append(&delivery);
                    content.append(&divider(format.footer.upcast_ref()));
                    content.append(&format.footer);
                }
            }
        }
        // Standing state is no notice: the shortcut's status lives in Settings and Welcome.
        let shortcut_status = gtk::Label::builder().visible(false).build();

        let header = adw::HeaderBar::new();
        header.add_css_class("ibis-header");
        // A launcher has only Close, on the side this desktop puts it.
        if let Some(settings) = gtk::Settings::default() {
            settings
                .bind_property("gtk-decoration-layout", &header, "decoration-layout")
                .transform_to(|_, layout: Option<&str>| Some(only_close(layout.unwrap_or_default())))
                .sync_create()
                .build();
        }
        let format_mark = gtk::Label::builder()
            .label("Aa")
            .accessible_role(gtk::AccessibleRole::Presentation)
            .css_classes(["dim-label", "ibis-format-mark"])
            .visible(false)
            .build();
        let search_line = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
        search_line.append(&format_mark);
        search_line.append(&search);
        let tools = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
        search_line.append(&tools);
        let label = word("picker-native-suggest-clipboard");
        let clipboard_tool = gtk::Button::builder()
            .icon_name("edit-paste-symbolic")
            .tooltip_text(&label)
            .css_classes(["flat"])
            .visible(false)
            .focus_on_click(false)
            .build();
        clipboard_tool.update_property(&[gtk::accessible::Property::Label(&label)]);
        tools.append(&clipboard_tool);
        let search_tools = [
            (PickerActionId::SearchFromScreen, "applets-screenshooter-symbolic"),
            (PickerActionId::ChooseLibrary, "folder-open-symbolic"),
        ]
        .map(|(id, icon)| {
            let button = gtk::Button::builder()
                .icon_name(icon)
                .css_classes(["flat"])
                .focus_on_click(false)
                .visible(false)
                .build();
            tools.append(&button);
            (id, button)
        });
        header.set_title_widget(Some(&search_line));
        let keep_open = word(ibis_engine::keys::label_id(PickerActionId::KeepOpen));
        let pin = gtk::ToggleButton::builder()
            .icon_name("view-pin-symbolic")
            .tooltip_text(&keep_open)
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .focus_on_click(false)
            .visible(false)
            .build();
        pin.update_property(&[gtk::accessible::Property::Label(&keep_open)]);
        header.pack_end(&pin);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        // The header's bottom line is the first of the band dividers.
        toolbar.set_top_bar_style(adw::ToolbarStyle::RaisedBorder);
        // Keep Search anchored. Let the body scroll if even the list minimum
        // and wrapped actions together are taller than the work area.
        let body = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&content)
            .build();
        toolbar.set_content(Some(&body));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(if cfg!(feature = "nightly") {
                "Ibis Nightly"
            } else {
                "Ibis"
            })
            .content(&toolbar)
            .width_request(layout_tokens::PICKER_MIN_WIDTH as i32)
            .height_request(layout_tokens::PICKER_MIN_HEIGHT as i32)
            .build();
        // Tools are duplicates of named Commands. Collapse their container,
        // leaving the live eligibility and focus state of each button alone.
        let compact = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            f64::from(layout_tokens::PICKER_COMPACT_DESKTOP_WIDTH),
            adw::LengthUnit::Sp,
        ));
        use ibis_engine::picker::layout::{COLLAPSE_ORDER, CollapseRole};
        for role in COLLAPSE_ORDER {
            match role {
                CollapseRole::Tools => compact.add_setter(&tools, "visible", Some(&false.to_value())),
                CollapseRole::Sample => compact.add_setter(
                    &format.menu,
                    "orientation",
                    Some(&gtk::Orientation::Vertical.to_value()),
                ),
                CollapseRole::Sidebar => {
                    compact.add_setter(
                        &results_page,
                        "orientation",
                        Some(&gtk::Orientation::Vertical.to_value()),
                    );
                    compact.add_setter(
                        &separator,
                        "orientation",
                        Some(&gtk::Orientation::Horizontal.to_value()),
                    );
                }
                // The native scroller already yields only when needed.
                CollapseRole::Content => {}
            }
        }
        window.add_breakpoint(compact);
        let picker = Rc::new(Self {
            clipboard_tool,
            search_tools,
            reading_screen: Cell::new(false),
            escape_steps: RefCell::default(),
            stay_rules: RefCell::default(),
            escape_held: Cell::default(),
            keep_open: Cell::new(false),
            copy_confirmation: RefCell::default(),
            screen_size: Cell::default(),
            outside: Cell::new(0),
            search,
            search_icon: Cell::new(SearchIcon::Bird),
            format_mark,
            search_prompt: RefCell::new(Some(search_label)),
            suggestion,
            results,
            preview,
            reference_count,
            notice_fix,
            notice_dismiss,
            pin,
            notice: RefCell::default(),
            notice_timer: RefCell::default(),
            notice_paused: Cell::default(),
            notice_hovered: Cell::default(),
            notice_focused: Cell::default(),
            details_button,
            shelf_chevron: chevron,
            result_stack,
            details_page,
            details_item: RefCell::default(),
            details_header,
            citation_options,
            citation_menu,
            citation_commands: RefCell::default(),
            details_selection: Cell::new(0),
            shelf_home,
            details_open: RefCell::default(),
            references_shown: Cell::new(false),
            shelf: RefCell::default(),
            peek_pane,
            peek: RefCell::default(),
            peek_enabled: Cell::new(false),
            peek_target: RefCell::default(),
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
            pending_speech: RefCell::default(),
            action_keys: RefCell::default(),
            applying_query: Cell::default(),
            used_selection: RefCell::default(),
            composing: Cell::default(),
            practice: Cell::default(),
            sample_button,
            empty_others,
            empty_other_actions: Default::default(),
            empty_icon,
            empty_card,
            empty_actions,
            undo_offered: Cell::default(),
            locating: Cell::new(false),
            library_file: RefCell::default(),
            practice_button,
            practice_status,
            practice_can_complete: Cell::default(),
            repeat_reference: RefCell::default(),
            delivery: delivery::Delivery::default(),
            pastes: Cell::default(),
            copy_keys: RefCell::default(),
            add_key: RefCell::default(),
            seeded: Cell::default(),
            held_key: Cell::default(),
            deleting: Cell::default(),
            status,
            empty_title,
            empty_detail,
            hint,
            commands,
            footer: delivery,
            footer_shown: Cell::new(true),
            add_reference,
            details_copy,
            copy,
            format,
            choose_library,
            frame: Cell::default(),
            receipt,
            shortcut_status,
            declaration: OnceCell::new(),
            settings: OnceCell::new(),
            welcome: OnceCell::new(),
            first_open: RefCell::default(),
            shown_notice: Cell::default(),
            told_newer_settings: Cell::default(),
            file: RefCell::new(file),
            editor: RefCell::new(None),
            editor_delivering: Cell::new(false),
            library_extensions: RefCell::new(Vec::new()),
            offering_sources: Cell::new(false),
            process: RefCell::new(None),
            stream: Cell::new(None),
            rows: RefCell::new(Vec::new()),
            pending: RefCell::new(VecDeque::new()),
            search_revision: Cell::new(0),
            search_started: Cell::new(None),
            loading: Cell::new(None),
            ticket: RefCell::new(None),
            palette: RefCell::new(None),
            submit_keys: RefCell::new(Vec::new()),
            online_result: RefCell::new(None),
            reviewing_addition: Cell::new(false),
            accept_row_input: Cell::new(false),
            pressed: Cell::default(),
            clipboard_changes: Rc::default(),
            clipboard_at_press: Cell::default(),
            input_revision: Cell::default(),
            closed: Cell::new(false),
            row_actions: RefCell::default(),
            row_menu_target: RefCell::default(),
            row_menus: RefCell::default(),
            row_menu_open: Cell::default(),
            share: RefCell::default(),
            restarted: Cell::new(false),
            numbers: RefCell::default(),
            numbering: Cell::default(),
            picker_size: Cell::new(PickerSize::default()),
            double_click_sends: Cell::new(true),
            new_connection: Cell::new(false),
            presentation: Cell::new(0),
            show_item_type: Cell::new(true),
            shown_item_type: Cell::new(true),
            shown_practice: Cell::new(false),
        });
        picker.bind();
        picker.install_keys(app, &window);
        PickerWindow { window, picker }
    }

    /// Keys that work in this window only. The Reader and the main window have their own.
    fn install_keys(self: &Rc<Self>, app: &adw::Application, window: &adw::ApplicationWindow) {
        let add = |name: &str, run: fn(&Rc<Self>)| {
            let action = gio::SimpleAction::new(name, None);
            let picker = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(picker) = picker.upgrade().filter(|picker| picker.search.is_mapped()) {
                    run(&picker);
                }
            });
            window.add_action(&action);
        };
        // Each reply sets the keys of these (see `keys::ACTIONS`).
        add("choose-library", |picker| {
            let button = &picker.choose_library;
            if button.is_visible() && button.is_sensitive() {
                button.emit_clicked();
            }
        });
        add("peek", |picker| picker.toggle_peek());
        add("actions", |picker| picker.toggle_commands(false));
        add("larger-text", |picker| picker.step_text_size(1));
        add("smaller-text", |picker| picker.step_text_size(-1));
        add("reset-text-size", |picker| picker.save_text_size(TextSize::Default));
        add("dismiss", |picker| {
            if let Some(window) = picker.search.root().and_downcast::<adw::ApplicationWindow>() {
                picker.escape(&window);
            }
        });
        app.set_accels_for_action("win.dismiss", &["Escape"]);
    }

    fn start(self: &Rc<Self>, summoned: bool) {
        match Process::start_picker() {
            Ok((process, mut stream)) => {
                let id = process.id();
                self.loading.set(None);
                self.process.replace(Some(process));
                if let Some(mut changes) = stream.changes.take() {
                    let picker = Rc::downgrade(self);
                    glib::spawn_future_local(async move {
                        while let Some(notices) = changes.recv().await {
                            let Some(picker) = picker.upgrade() else { return };
                            if picker.closed.get() || picker.process.borrow().as_ref().map(Process::id) != Some(id) {
                                return;
                            }
                            for notice in notices {
                                match notice {
                                    engine::Notice::Job(_) => {} // Home has its own session.
                                    engine::Notice::Opened(opened) => picker.enqueue(Input::LibraryChanged(opened)),
                                    engine::Notice::Settings => picker.enqueue(Input::ReadSettings),
                                    engine::Notice::Worker(change) => picker.enqueue(Input::Worker(change)),
                                    engine::Notice::Resync => picker.enqueue(Input::ResyncChanges),
                                }
                            }
                        }
                        let Some(picker) = picker.upgrade() else { return };
                        let current = picker.process.borrow().as_ref().map(Process::id) == Some(id);
                        if current && !picker.closed.get() && picker.stream_is_idle() {
                            picker.connection_lost(true);
                        }
                    });
                }
                self.new_connection.set(true);
                self.request(
                    Turn::Open {
                        editor: self.editor.borrow().clone(),
                        file: self.file.borrow().clone(),
                        reload: false,
                        summoned,
                        paste_ready: self.paste_ready(),
                        app: self.delivery.focus.app(),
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
        self.cancel_return();
        if self.process.borrow().is_none() {
            self.start(true);
            return;
        }
        let mut pending = self.pending.borrow_mut();
        let editor = self.editor.borrow().clone();
        if !pending
            .iter()
            .any(|input| matches!(input, Input::Open(id) if id == &editor))
        {
            pending.push_back(Input::Open(editor));
        }
        drop(pending);
        self.next();
    }

    fn stream_is_idle(&self) -> bool {
        let stream = self.stream.take();
        let idle = stream.is_some();
        self.stream.set(stream);
        idle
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
                    .find(|(index, ..)| Some(*index) == usize::try_from(row.index()).ok())
                    .map(|(_, kind, title)| section_header(*kind, title.as_deref(), picker.palette.borrow().is_some()));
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
                    picker.submit(None, DeliveryVariant::Primary);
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
                    picker.submit(None, DeliveryVariant::Primary);
                } else {
                    picker.enqueue(Input::StartPractice);
                }
            }
        ));
        self.commands.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.toggle_commands(true)
        ));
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
                    picker.enqueue(Input::RecordUse(None, true));
                }
            }
        ));
        self.search.add_controller(click);
        let picker = Rc::downgrade(self);
        self.format.connect_select(move |choice| {
            if let Some(picker) = picker.upgrade() {
                picker.enqueue(match choice {
                    format::Choice::Once(Some(id)) => Input::UseFormat(id),
                    format::Choice::Once(None) => Input::Edit(PickerIntent::UseFormat { id: None }),
                    format::Choice::Change(request) => Input::ChangeFormat(request),
                });
            }
        });
        let picker = Rc::downgrade(self);
        self.format.connect_menu(move || {
            if let Some(picker) = picker.upgrade() {
                picker.queue_format_read(Input::FormatMenu);
            }
        });
        // The chooser takes the picker's middle while open; the citation and results return after.
        let picker = Rc::downgrade(self);
        self.format.connect_toggled(move |open, query| {
            let Some(picker) = picker.upgrade() else { return };
            picker.applying_query.set(true);
            if open {
                picker.close_details();
                picker.close_peek();
                picker.details_button.set_visible(false);
                picker.result_stack.set_visible_child_name("format");
                picker.search.reset_relation(gtk::AccessibleRelation::ActiveDescendant);
                picker.search.reset_relation(gtk::AccessibleRelation::Controls);
            } else {
                picker.result_stack.set_visible_child_name("results");
                picker
                    .details_button
                    .set_visible(!picker.practice.get() && !picker.entries.borrow().is_empty());
                picker
                    .search
                    .update_relation(&[gtk::accessible::Relation::Controls(&[picker.results.upcast_ref()])]);
                if let Some(row) = picker.results.selected_row() {
                    picker
                        .search
                        .update_relation(&[gtk::accessible::Relation::ActiveDescendant(row.upcast_ref())]);
                }
            }
            picker.search.set_text(query);
            picker.applying_query.set(false);
            picker.update_search_header();
            picker.update_footer();
            if picker.search.is_mapped() {
                picker.search.grab_focus_without_selecting();
                picker.search.set_position(-1);
            }
            picker.fit_frame();
        });
        let picker = Rc::downgrade(self);
        self.format.connect_why(move || {
            if let Some(picker) = picker.upgrade() {
                picker.enqueue(Input::WhyFormat);
            }
        });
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
        let notice_line = self.status.parent().expect("notice line");
        let hover = gtk::EventControllerMotion::new();
        hover.connect_contains_pointer_notify(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |hover| {
                picker.notice_hovered.set(hover.contains_pointer());
                picker.notice_interaction();
            }
        ));
        notice_line.add_controller(hover);
        let focus = gtk::EventControllerFocus::new();
        focus.connect_contains_focus_notify(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |focus| {
                picker.notice_focused.set(focus.contains_focus());
                picker.notice_interaction();
            }
        ));
        notice_line.add_controller(focus);
        // Pressing the pin turns Keep Window Open off again.
        self.pin.connect_toggled(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |pin| {
                if !pin.is_active() && picker.keep_open.get() {
                    picker.enqueue(Input::Edit(PickerIntent::SetKeepOpen { on: false }));
                    picker.search.grab_focus_without_selecting();
                }
            }
        ));
        self.clipboard_tool.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                let opening = picker.presentation.get();
                let input = picker.input_revision.get();
                let weak = Rc::downgrade(&picker);
                let clipboard = picker.search.clipboard();
                glib::spawn_future_local(async move {
                    let text = if clipboard.formats().contains_type(gdk::FileList::static_type()) {
                        let files = clipboard
                            .read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT)
                            .await
                            .ok()
                            .and_then(|value| value.get::<gdk::FileList>().ok())
                            .map_or_else(Vec::new, |list| list.files());
                        match files.as_slice() {
                            [file] => file.path().and_then(|path| path.into_os_string().into_string().ok()),
                            _ => None,
                        }
                    } else {
                        clipboard
                            .read_text_future()
                            .await
                            .ok()
                            .flatten()
                            .map(|text| text.to_string())
                    }
                    .filter(|text| text.len() <= 2048)
                    .unwrap_or_default();
                    if let Some(picker) = weak.upgrade()
                        && picker.presentation.get() == opening
                        && picker.input_revision.get() == input
                    {
                        picker.enqueue(Input::Edit(PickerIntent::Suggest {
                            source: PickerSuggestionKind::Clipboard,
                            text,
                        }));
                    }
                });
            }
        ));
        self.suggestion.dismiss.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.enqueue(Input::Edit(PickerIntent::DismissSuggestion))
        ));
        self.suggestion.cite.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.enqueue(Input::Edit(PickerIntent::CiteSuggestion))
        ));
        self.choose_library.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.open_chooser(picker.locating.get())
        ));
        self.add_reference.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                picker.close_details();
            }
        ));
        self.details_copy.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.submit(None, DeliveryVariant::Copy)
        ));
        for (command, button) in &self.search_tools {
            let command = *command;
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| picker.run_command(command)
            ));
        }
        self.search
            .set_icon_activatable(gtk::EntryIconPosition::Secondary, true);
        self.search.connect_icon_press(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, position| {
                if position == gtk::EntryIconPosition::Secondary {
                    picker.run_command(PickerActionId::ClearSearch);
                }
            }
        ));
        self.search.connect_changed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.update_search_tools()
        ));
        let changes = Rc::clone(&self.clipboard_changes);
        self.search
            .clipboard()
            .connect_changed(move |_| changes.set(changes.get().wrapping_add(1)));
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
            move |_| {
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
                if picker.format.is_open() {
                    picker.format.use_once();
                    return;
                }
                picker.submit(None, DeliveryVariant::Primary);
            }
        ));
        self.copy.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.press(None, DeliveryVariant::Primary, false)
        ));
        if let Some(view) = self.results.adjustment() {
            view.connect_value_changed(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| picker.refresh_numbers()
            ));
            view.connect_changed(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| picker.refresh_numbers()
            ));
        }
        self.results.connect_row_selected(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, row| {
                if let Some(item) = row.and_then(|row| picker.row_id(row)) {
                    picker.enqueue(Input::Edit(PickerIntent::Highlight { item }));
                }
            }
        ));
        self.results.connect_row_activated(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, row| {
                if (picker.double_click_sends.get() || picker.palette.borrow().is_some())
                    && let Some(item) = picker.row_id(row)
                {
                    picker.enqueue(Input::Edit(PickerIntent::Highlight { item: item.clone() }));
                    picker.submit(Some(item), DeliveryVariant::Primary);
                }
            }
        ));

        // Drag the whole shelf or one result row.
        for (widget, row_only) in [
            (self.details_button.upcast_ref::<gtk::Widget>(), false),
            (self.results.upcast_ref(), true),
        ] {
            let drag = gtk::DragSource::builder().actions(gdk::DragAction::COPY).build();
            drag.connect_prepare(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                #[upgrade_or]
                None,
                move |_, _, y| {
                    let item = if row_only {
                        let row = picker.results.row_at_y(y as i32)?;
                        Some(picker.row_id(&row)?)
                    } else {
                        None
                    };
                    picker.drag_content(item)
                }
            ));
            widget.add_controller(drag);
        }

        let secondary = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        secondary.connect_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |gesture, _, _, y| {
                if let Some(row) = picker.results.row_at_y(y as i32) {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    picker.open_row_menu(&row);
                }
            }
        ));
        self.results.add_controller(secondary);
        // After Add the target can be on the shelf with no result row.
        let shelf_menu = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        shelf_menu.connect_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |gesture, _, _, _| {
                if picker.results.selected_row().is_none() && picker.row_menu_target.borrow().is_some() {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    picker.run_command(PickerActionId::RowMenu);
                }
            }
        ));
        self.details_button.add_controller(shelf_menu);
        // Touch has no right button: press and hold opens the same row menu, as GNOME apps do.
        let hold = gtk::GestureLongPress::builder().touch_only(true).build();
        hold.connect_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |gesture, _, y| {
                if let Some(row) = picker.results.row_at_y(y as i32) {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    picker.open_row_menu(&row);
                }
            }
        ));
        self.results.add_controller(hold);

        // GTK keeps the composing text out of the entry's text, so only committed text searches.
        // Its keys go to the input method too: Return picks a candidate, arrows move through them.
        if let Some(text) = self.search.delegate().and_downcast::<gtk::Text>() {
            text.connect_preedit_changed(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_, preedit| {
                    if !preedit.is_empty() && !picker.composing.get() {
                        picker.cancel_return();
                    }
                    picker.composing.set(!preedit.is_empty());
                }
            ));
        }
        let pressed = gtk::EventControllerKey::new();
        pressed.set_propagation_phase(gtk::PropagationPhase::Capture);
        pressed.connect_key_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, code, modifiers| {
                if picker.row_menu_open.get() {
                    return glib::Propagation::Proceed;
                }
                let key = keys::latin(key, code, modifiers);
                if picker.format.is_open() {
                    if picker.composing.get() {
                        return glib::Propagation::Proceed;
                    }
                    let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
                    if picker
                        .action_keys
                        .borrow()
                        .iter()
                        .any(|(id, binding)| *id == PickerActionId::Format && keys::matches(binding, key, modifiers))
                    {
                        picker.format.dismiss();
                        return glib::Propagation::Stop;
                    }
                    if modifiers.is_empty() && picker.format.move_choice(key) {
                        return glib::Propagation::Stop;
                    }
                    return glib::Propagation::Proceed;
                }
                if modifiers & gtk::accelerator_get_default_mod_mask() == gdk::ModifierType::CONTROL_MASK
                    && key == gdk::Key::a
                {
                    picker.seeded.set(false);
                }
                // The opened citation's list and editor take plain keys, as its popover did; Ctrl and
                // Alt commands still run, as on the Mac.
                if picker.details_open.borrow().is_some()
                    && !(modifiers & gtk::accelerator_get_default_mod_mask())
                        .intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK)
                    && !picker.adds(key, modifiers & gtk::accelerator_get_default_mod_mask())
                {
                    return glib::Propagation::Proceed;
                }
                if picker.composing.get() {
                    if matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
                        picker.held_key.set(Some(code));
                    }
                    return glib::Propagation::Proceed;
                }
                if picker.held_key.get() == Some(code) {
                    return glib::Propagation::Stop;
                }
                let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
                // Holding Alt alone, as the Mac holds Command, shows which Alt+number delivers each row.
                // Any other key, such as the number itself, ends the wait.
                picker.hold_numbers(modifiers.is_empty() && matches!(key, gdk::Key::Alt_L | gdk::Key::Alt_R));
                if picker.adds(key, modifiers) {
                    picker.held_key.set(Some(code));
                    picker.add_found();
                    return glib::Propagation::Stop;
                }
                if modifiers.is_empty()
                    && key == gdk::Key::Tab
                    && picker.format.button.is_mapped()
                    && picker.format.button.grab_focus()
                {
                    return glib::Propagation::Stop;
                }
                if keys::matches(&picker.copy_keys.borrow(), key, modifiers) {
                    if picker.search.selection_bounds().is_some() && !picker.seeded.get() {
                        return glib::Propagation::Proceed;
                    }
                    picker.held_key.set(Some(code));
                    picker.copy_shown();
                    return glib::Propagation::Stop;
                }
                let command = picker
                    .action_keys
                    .borrow()
                    .iter()
                    .find(|(id, keys)| keys::matches_command(*id, keys, key, modifiers))
                    .map(|(command, _)| *command);
                if let Some(command) = command {
                    // The menu takes the key release. Its own open flag guards repeats.
                    if command != PickerActionId::RowMenu
                        && !picker
                            .row_actions
                            .borrow()
                            .iter()
                            .any(|a| a.id == command && a.may_repeat)
                    {
                        picker.held_key.set(Some(code));
                    }
                    picker.run_command(command);
                    return glib::Propagation::Stop;
                }
                if modifiers.is_empty() && matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
                    picker.held_key.set(Some(code));
                    return glib::Propagation::Proceed;
                }
                if keys::matches(&picker.submit_keys.borrow(), key, modifiers) {
                    picker.held_key.set(Some(code));
                    picker.submit(None, DeliveryVariant::Primary);
                    return glib::Propagation::Stop;
                }
                // Alt+1 to 9 deliver that visible row, as Command+number does on the Mac.
                if modifiers == gdk::ModifierType::ALT_MASK
                    && let Some(number) = key.to_unicode().and_then(|typed| typed.to_digit(10)).filter(|n| *n > 0)
                {
                    if picker.quick_pick(number as usize) {
                        picker.held_key.set(Some(code));
                    }
                    return glib::Propagation::Stop;
                }
                if !modifiers.is_empty() {
                    return glib::Propagation::Proceed;
                }
                if key == gdk::Key::BackSpace {
                    if !picker.search.text().is_empty() {
                        picker.deleting.set(true);
                    } else if !picker.deleting.get() && picker.remove_last() {
                        picker.held_key.set(Some(code));
                        return glib::Propagation::Stop;
                    }
                    return glib::Propagation::Proceed;
                }
                let step = match key {
                    gdk::Key::Up => -1,
                    gdk::Key::Down => 1,
                    _ => return glib::Propagation::Proceed,
                };
                picker.enqueue(Input::Edit(PickerIntent::Move { step }));
                glib::Propagation::Stop
            }
        ));
        pressed.connect_key_released(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, key, code, _| {
                if matches!(key, gdk::Key::Alt_L | gdk::Key::Alt_R) {
                    picker.hold_numbers(false);
                }
                if key == gdk::Key::BackSpace {
                    picker.deleting.set(false);
                }
                if picker.held_key.get() == Some(code) {
                    picker.held_key.set(None);
                }
            }
        ));
        self.search.add_controller(pressed);
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                // The details take the rest of a press that opened them.
                if picker.details_open.borrow().is_none() {
                    picker.held_key.set(None);
                }
                picker.hold_numbers(false);
                picker.deleting.set(false);
            }
        ));
        self.search.add_controller(focus);
        self.details_keys();
    }

    /// Whether this press is the key that adds what was found.
    fn adds(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
        keys::matches(self.add_key.borrow().as_slice(), key, modifiers)
    }

    /// Keeps what was found, or what the open details say, and goes on searching. An in-flight
    /// search can establish pending references before Add runs, and typing before the reply
    /// replaces the query it adds.
    fn add_found(self: &Rc<Self>) {
        let open = self.details_item.borrow().clone();
        let kept = open.is_some_and(|item| {
            self.entries
                .borrow()
                .iter()
                .any(|entry| entry.added && entry.row.id == item)
        });
        self.close_details();
        self.search.grab_focus_without_selecting();
        if kept {
            return;
        }
        self.select_search();
        self.enqueue(Input::Edit(PickerIntent::Add));
    }

    /// Takes the last reference out of the citation, as Backspace does in an empty search.
    fn remove_last(self: &Rc<Self>) -> bool {
        let last = self
            .entries
            .borrow()
            .iter()
            .rfind(|entry| entry.added)
            .map(|entry| PickerIntent::Remove {
                item: entry.row.id.clone(),
                occurrence: entry.edit_target.occurrence,
            });
        let Some(remove) = last else { return false };
        self.enqueue(Input::Edit(remove));
        true
    }

    /// Selects the search so that typing replaces it. Copy does not take it for the person's own.
    fn select_search(&self) {
        self.search.select_region(0, -1);
        self.seeded.set(true);
    }

    /// The key for copying, with nothing of the person's selected where they type: text they
    /// marked elsewhere in the picker, else the citation.
    fn copy_shown(self: &Rc<Self>) {
        fn selected(widget: &gtk::Widget) -> Option<String> {
            if let Some(label) = widget.downcast_ref::<gtk::Label>()
                && let Some((start, end)) = label.selection_bounds()
            {
                let (start, end) = (start.min(end) as usize, start.max(end) as usize);
                return Some(label.text().chars().skip(start).take(end - start).collect());
            }
            std::iter::successors(widget.first_child(), gtk::Widget::next_sibling)
                .filter(gtk::Widget::is_mapped)
                .find_map(|child| selected(&child))
        }
        match self.search.root().and_then(|root| selected(root.upcast_ref())) {
            Some(text) => self.search.clipboard().set_text(&text),
            None => self.submit(None, DeliveryVariant::Copy),
        }
    }

    /// The Enter keys inside the citation's details: Enter cites, Shift+Enter keeps the change and
    /// goes on searching, Ctrl+Enter opens the paper, and Alt+Enter goes back.
    fn details_keys(self: &Rc<Self>) {
        let first = gtk::EventControllerKey::new();
        first.set_propagation_phase(gtk::PropagationPhase::Capture);
        first.connect_key_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, code, modifiers| {
                let key = keys::latin(key, code, modifiers);
                let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
                if picker.held_key.get() == Some(code) {
                    return glib::Propagation::Stop;
                }
                // The key that adds reaches `window_keys`, which marks it held itself.
                if matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) && !picker.adds(key, modifiers) {
                    picker.held_key.set(Some(code));
                } else if keys::matches(&picker.copy_keys.borrow(), key, modifiers)
                    && !picker.field().is_some_and(|field| field.selection_bounds().is_some())
                {
                    picker.held_key.set(Some(code));
                    picker.copy_shown();
                    return glib::Propagation::Stop;
                } else if picker.undoes(key, modifiers) && picker.field().is_some_and(|text| text.text().is_empty()) {
                    // An empty field has no typing to undo, but would still keep the key.
                    picker.held_key.set(Some(code));
                    picker.run_command(PickerActionId::Undo);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        self.details_page.add_controller(first);
    }

    /// The text field the person types in.
    fn field(&self) -> Option<gtk::Text> {
        self.search.root()?.focus().and_downcast()
    }

    fn undoes(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
        let commands = self.action_keys.borrow();
        let undo = commands.iter().find(|(id, _)| *id == PickerActionId::Undo);
        undo.is_some_and(|(id, keys)| keys::matches_command(*id, keys, key, modifiers))
    }

    /// The picker's keys on every other control, once an input method and that control pass them on.
    fn window_keys(self: &Rc<Self>, window: &impl IsA<gtk::Widget>) {
        let released = gtk::EventControllerKey::new();
        released.set_propagation_phase(gtk::PropagationPhase::Capture);
        released.connect_key_released(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, _, code, _| {
                if picker.held_key.get() == Some(code) {
                    picker.held_key.set(None);
                }
            }
        ));
        window.add_controller(released);
        let commands = gtk::EventControllerKey::new();
        commands.connect_key_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, code, modifiers| {
                let key = keys::latin(key, code, modifiers);
                let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
                if picker.composing.get() || picker.format.is_open() || picker.row_menu_open.get() {
                    return glib::Propagation::Proceed;
                }
                let copies = keys::matches(&picker.copy_keys.borrow(), key, modifiers);
                if copies || picker.adds(key, modifiers) {
                    if picker.held_key.replace(Some(code)) != Some(code) {
                        if copies {
                            picker.copy_shown();
                        } else {
                            picker.add_found();
                        }
                    }
                    return glib::Propagation::Stop;
                }
                let command = picker
                    .action_keys
                    .borrow()
                    .iter()
                    .find(|(id, keys)| {
                        matches!(id, PickerActionId::Page | PickerActionId::OpenReference)
                            && keys::matches(keys, key, modifiers)
                    })
                    .map(|(id, _)| *id);
                if command.is_some() {
                    picker.held_key.set(Some(code));
                }
                match command {
                    Some(PickerActionId::OpenReference) => {
                        let item = picker.details_item.borrow().clone();
                        let item = picker.focused_citation().map(|target| target.item).or(item);
                        picker.enqueue(Input::Edit(PickerIntent::OpenReference { item }));
                    }
                    Some(command) => picker.run_command(command),
                    None => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        window.add_controller(commands);
    }

    fn show_settings(self: &Rc<Self>, window: &adw::ApplicationWindow, shortcut: Option<&str>) {
        self.hide();
        let shortcut_registered = shortcut.is_some();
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
                        settings::SettingsAct::ChooseLibrary => return picker.open_chooser(false),
                        settings::SettingsAct::OpenFile => Input::OpenSettingsFile,
                        settings::SettingsAct::Reset => Input::ResetSettings,
                        settings::SettingsAct::ClearHistory => Input::ClearHistory,
                        settings::SettingsAct::SetEditorEndpoint(on) => Input::SetEditorEndpoint(on),
                        settings::SettingsAct::SetUnpaywallEmail(email) => Input::SetUnpaywallEmail(email),
                        settings::SettingsAct::Read => Input::ReadSettings,
                        settings::SettingsAct::ReloadLibrary => Input::Reload,
                        settings::SettingsAct::Diagnostics => Input::Diagnostics(shortcut_registered),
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
        self.step_aside(window);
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
                    move |action| {
                        use settings::WelcomeAction::*;
                        if matches!(action, Practice) {
                            window.present();
                            picker.enqueue(Input::WelcomePractice);
                            return;
                        }
                        if let Some(view) = picker.welcome.get() {
                            view.window().close();
                        }
                        picker.leave_practice();
                    }
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |places| picker.enqueue(Input::ChooseWritingPlaces(places))
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |key, value| picker.set_preference(key, value)
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |on, login| picker.enqueue(Input::UseRecommended(on, login))
                ),
            )
        });
        view.present(shortcut, status);
        self.leave_practice();
        // Discovery also finds the libraries already on this computer.
        self.enqueue(Input::Discover);
        if self.process.borrow().is_none() {
            self.start(false);
        }
        view
    }

    /// Another computer's settings wait in the backup folder: say so once, from the desktop, and let
    /// the notification open Settings, where they wait for review. Nothing changes until the person chooses.
    fn tell_newer_settings(&self, state: &SettingsResult) {
        let Some(offer) = state.backup_folder.as_ref().and_then(|folder| folder.offer.as_ref()) else {
            return;
        };
        if self
            .told_newer_settings
            .replace(Some(offer.copy_fingerprint.clone()))
            .as_ref()
            == Some(&offer.copy_fingerprint)
        {
            return;
        }
        if let Some(app) = gio::Application::default() {
            let notification = gio::Notification::new(&offer.text);
            notification.set_body(Some(&word("settings-backup-review-body")));
            notification.set_default_action("app.settings");
            app.send_notification(Some("ibis-newer-settings"), &notification);
        }
    }

    /// Offers Undo once in Settings. The picker has the engine's own notice for its library.
    fn offer_undo(self: &Rc<Self>, undo: Option<&ibis_core::contract::settings::SettingsUndo>) {
        let Some(settings) = self.settings.get().filter(|view| view.is_visible()) else {
            return;
        };
        let Some(undo) = undo.filter(|undo| self.undo_offered.replace(undo.token) != undo.token) else {
            return;
        };
        let toast = adw::Toast::builder()
            .title(undo.text.as_str())
            .button_label(undo.label.as_str())
            .timeout(undo.seconds)
            .build();
        let token = undo.token;
        toast.connect_button_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.enqueue(Input::UndoReset(token))
        ));
        let toasts = settings.toasts();
        toasts.dismiss_all();
        toasts.add_toast(toast);
    }

    fn settings_saved(self: &Rc<Self>, state: &SettingsResult) {
        self.delivery.configured(state);
        self.copy_confirmation.replace(state.copy_confirmation.clone());
        tray::settings(state);
        let saved = &state.preferences;
        let resize = self.picker_size.get() != saved.picker_size && self.screen_size.get().is_some();
        self.apply_picker_preferences(saved.picker_size, saved.search_icon, saved.double_click_sends);
        self.apply_look(saved.appearance, saved.accent, saved.density, saved.text_size);
        self.show_item_type.set(saved.show_item_type);
        if let Some(view) = self.settings.get() {
            view.saved(state);
        }
        if let Some(view) = self.welcome.get() {
            view.saved(state);
        }
        self.offer_undo(state.reset_undo.as_ref());
        self.tell_newer_settings(state);
        if let Some(sheet) = &state.library_sources
            && self.offering_sources.replace(false)
        {
            self.offer_sources(sheet);
        }
        self.update_paste_access();
        if state.preferences.paste && self.delivery.wanted.replace(false) {
            let window = gio::Application::default()
                .and_downcast::<gtk::Application>()
                .and_then(|app| app.active_window());
            self.request_paste(window.as_ref().filter(|window| window.is_mapped()));
        } else if state.preferences.paste && self.delivery.saved_grant() {
            // After a restart or a login, a grant saved earlier comes back
            // without a dialog, so the first summon pastes.
            self.request_paste(None);
        }
        if resize {
            self.enqueue(Input::Edit(PickerIntent::RefreshNotice {}));
        }
    }

    fn set_preference(self: &Rc<Self>, key: Preference, value: PreferenceValue) {
        if key == Preference::Paste {
            self.delivery.wanted.set(value == PreferenceValue::Switch(true));
            if value == PreferenceValue::Switch(false) {
                self.delivery.stop_paste();
            }
        }
        self.enqueue(Input::SetPreference(key, value));
    }

    fn allow_paste(self: &Rc<Self>, window: &gtk::Window) {
        self.request_paste(Some(window));
    }

    fn request_paste(self: &Rc<Self>, window: Option<&gtk::Window>) {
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
        let ready = self.delivery.ready();
        tray::set_granted(self.delivery.available());
        if let Some(settings) = self.settings.get() {
            settings.paste_access(enabled, ready);
        }
    }

    fn paste_ready(&self) -> bool {
        self.delivery.available() && self.delivery.focus.captured()
    }

    fn leave_practice(self: &Rc<Self>) {
        if self.practice.replace(false) {
            self.practice_status.set_visible(false);
            self.practice_button.set_visible(false);
            self.sample_button.set_visible(false);
            self.search.set_text("");
            self.pending
                .borrow_mut()
                .push_front(Input::Open(self.editor.borrow().clone()));
        }
    }

    /// The library open now, chosen in Settings or Welcome; else the file Ibis was opened with.
    fn open_library(&self) -> Option<String> {
        (self.library_file.borrow().clone()).or_else(|| self.file.borrow().clone())
    }

    fn choose_source(self: &Rc<Self>, path: String) {
        self.choose_library_source(settings::LibraryChoice::File(path));
    }

    fn choose_library_source(self: &Rc<Self>, choice: settings::LibraryChoice) {
        if let settings::LibraryChoice::ZoteroWeb = choice {
            // Settings holds the key and the libraries; nothing changes until the person turns one on.
            if let Some(app) = gio::Application::default() {
                app.activate_action("settings", None);
            }
            if let Some(view) = self.settings.get() {
                view.open_detail(
                    ibis_engine::settings::declaration::PageId::Libraries,
                    ibis_core::contract::settings::SettingsDetailTarget::ZoteroWeb {},
                );
            }
            return;
        }
        if !self.closed.get() {
            self.leave_practice();
            self.choose_library.set_sensitive(false);
            self.enqueue(match choice {
                settings::LibraryChoice::File(path) => Input::ChooseLibrary(path),
                settings::LibraryChoice::New(path) => Input::StartLibrary(path),
                settings::LibraryChoice::Zotero => Input::ChooseZotero,
                settings::LibraryChoice::PreviousZotero => Input::RestoreNightly,
                settings::LibraryChoice::ZoteroWeb => return,
            });
        }
    }

    /// Where a library is being chosen: the Ibis window or Settings in front, otherwise the picker.
    fn chooser_window(&self) -> Option<gtk::Window> {
        let front = gio::Application::default()
            .and_downcast::<gtk::Application>()
            .and_then(|app| app.active_window())
            .filter(|window| window.is_active());
        if front.is_some() {
            return front;
        }
        match self
            .settings
            .get()
            .filter(|view| view.is_visible() && !self.search.is_mapped())
        {
            Some(view) => Some(view.window().clone().upcast()),
            None => self.search.root().and_downcast(),
        }
    }

    fn show_library_problem(&self, text: &str) {
        if let Some(view) = self.welcome.get().filter(|view| view.is_visible()) {
            return view.reject_library(text);
        }
        if let Some(view) = self.settings.get().filter(|view| view.is_visible()) {
            return view.library.reject(text);
        }
        let picker = self.search.root().and_downcast::<gtk::Window>();
        if let Some(window) = self.chooser_window().filter(|window| Some(window) != picker.as_ref()) {
            let dialog = adw::AlertDialog::new(Some(text), None);
            dialog.add_response("close", &word("onboarding-card-close"));
            dialog.present(Some(&window));
            return;
        }
        self.choose_library.set_sensitive(true);
        self.choose_library.grab_focus();
        self.set_status(text);
    }

    fn close(&self) {
        self.closed.set(true);
        self.cancel_notice_timer();
        self.cancel_speech();
        self.close_details();
        self.delivery.stop();
        self.first_open.take();
        drop(self.stream.take());
        if let Some(process) = self.process.take() {
            process.close();
        }
    }

    /// Hides the picker without closing it: the draft waits to resume, as after a copy.
    fn step_aside(self: &Rc<Self>, window: &impl IsA<gtk::Widget>) {
        self.editor.replace(None);
        self.hide();
        window.set_visible(false);
        if !self.practice.get() {
            self.enqueue(Input::Edit(PickerIntent::Dismiss));
        }
    }

    fn hide(&self) {
        self.offering_sources.set(false);
        self.cancel_notice_timer();
        self.cancel_speech();
        self.notice_hovered.set(false);
        self.notice_focused.set(false);
        if let Some(id) = self.notice_paused.take() {
            self.pending
                .borrow_mut()
                .push_back(Input::Edit(PickerIntent::NoticeInteraction { id, paused: false }));
        }
        self.format.dismiss();
        self.close_details();
        self.close_peek();
        self.receipt.line.set_reveal_child(false);
        self.numbering.set(false);
        if let Some(timer) = self.numbers.take() {
            timer.remove();
        }
        show_row_numbers(&self.results, &[]);
        self.presentation.set(self.presentation.get().wrapping_add(1));
        self.cancel_return();
    }

    fn escape(self: &Rc<Self>, window: &adw::ApplicationWindow) {
        if let Some(dialog) = window.visible_dialog() {
            dialog.close();
            return;
        }
        if self.composing.get() || self.row_menu_open.get() {
            return;
        }
        let steps = self.escape_steps.borrow().clone();
        if steps.is_empty() {
            window.close();
            return;
        }
        for step in steps {
            let handled = match step {
                PickerEscapeStep::Popover => self.format.dismiss(),
                PickerEscapeStep::Details => self.close_details(),
                PickerEscapeStep::Peek => self.close_peek(),
                PickerEscapeStep::Palette if self.palette.borrow().is_some() => {
                    self.enqueue(Input::Edit(PickerIntent::ClosePalette));
                    self.search.grab_focus_without_selecting();
                    true
                }
                PickerEscapeStep::Search => self.restore_search_focus(),
                PickerEscapeStep::Query if !self.practice.get() && !self.search.text().is_empty() => {
                    self.clear_search();
                    true
                }
                PickerEscapeStep::Dismiss => {
                    self.step_aside(window);
                    true
                }
                PickerEscapeStep::Palette | PickerEscapeStep::Query => false,
            };
            if handled {
                return;
            }
        }
    }

    fn restore_search_focus(&self) -> bool {
        if self.search.is_mapped()
            && !self.search.has_focus()
            && self.search.is_sensitive()
            && self
                .search
                .root()
                .and_downcast::<gtk::Window>()
                .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window))
                .is_some_and(|focus| focus != self.search && !focus.is_ancestor(&self.search))
        {
            return self.search.grab_focus_without_selecting();
        }
        false
    }

    /// Text selected in the writing app becomes the query, as on the Mac and Windows: the desktop's
    /// primary selection, when it is short, new since the last open, and nothing was typed first.
    /// It stays selected, so typing replaces it.
    fn seed_from_selection(self: &Rc<Self>) {
        let selection = self.search.display().primary_clipboard();
        if selection.is_local() {
            return;
        }
        let typed = self.search.text();
        let opening = self.presentation.get();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            async move {
                let Ok(Some(text)) = selection.read_text_future().await else {
                    return;
                };
                // The system keeps an old selection long after it was made.
                if opening != picker.presentation.get()
                    || picker.search.text() != typed
                    || picker.used_selection.borrow().as_deref() == Some(text.as_str())
                {
                    return;
                }
                picker.used_selection.replace(Some(text.to_string()));
                picker.enqueue(Input::Edit(PickerIntent::Selected { text: text.into() }));
            }
        ));
    }

    /// The reference at that place among the rows fully in view, counted from the top of the
    /// list as scrolled, highlighted and delivered.
    fn quick_pick(self: &Rc<Self>, number: usize) -> bool {
        if self.practice.get() || self.palette.borrow().is_some() || !self.search.is_sensitive() {
            return false;
        }
        let Some(item) = self
            .visible_rows()
            .into_iter()
            .nth(number - 1)
            .and_then(|row| self.row_id(&row))
        else {
            return false;
        };
        self.enqueue(Input::Edit(PickerIntent::Highlight { item: item.clone() }));
        self.submit(Some(item), DeliveryVariant::Primary);
        true
    }

    /// The result rows wholly in view, top to bottom: the rows Alt+1 to 9 reach.
    fn visible_rows(&self) -> Vec<gtk::ListBoxRow> {
        let Some(view) = self.results.ancestor(gtk::ScrolledWindow::static_type()) else {
            return Vec::new();
        };
        let height = view.height() as f32;
        std::iter::successors(self.results.first_child(), |row| row.next_sibling())
            .filter_map(|row| row.downcast::<gtk::ListBoxRow>().ok())
            .filter(|row| row.is_visible() && self.row_id(row).is_some())
            .filter(|row| {
                row.compute_bounds(&view)
                    .is_some_and(|bounds| bounds.y() >= -1.0 && bounds.y() + bounds.height() <= height + 1.0)
            })
            .collect()
    }

    /// Alt held alone for half a second shows each visible row's Alt+number over its year;
    /// letting go hides them. A quick Alt+number never flashes them.
    fn hold_numbers(self: &Rc<Self>, held: bool) {
        if let Some(timer) = self.numbers.take() {
            timer.remove();
        }
        if !held {
            self.numbering.set(false);
            show_row_numbers(&self.results, &[]);
            return;
        }
        let picker = Rc::downgrade(self);
        self.numbers.replace(Some(glib::timeout_add_local_once(
            Duration::from_millis(500),
            move || {
                let Some(picker) = picker.upgrade() else { return };
                picker.numbers.take();
                if picker.practice.get() || picker.palette.borrow().is_some() {
                    return;
                }
                picker.numbering.set(true);
                picker.refresh_numbers();
            },
        )));
    }

    fn refresh_numbers(&self) {
        if self.numbering.get() {
            let rows = self.visible_rows();
            show_row_numbers(&self.results, &rows[..rows.len().min(9)]);
        }
    }

    fn row_id(&self, row: &gtk::ListBoxRow) -> Option<ItemRef> {
        if !self.accept_row_input.get() {
            return None;
        }
        self.rows.borrow().get(row.index() as usize).map(|row| row.id.clone())
    }

    fn search_changed(self: &Rc<Self>) {
        if self.format.is_open() {
            self.format.search_changed();
            return;
        }
        self.search_for(PickerIntent::Type {
            query: self.search.text().to_string(),
        });
    }

    /// The engine clears the search, or only the words typed after `>` in Commands.
    fn clear_search(self: &Rc<Self>) {
        if self.format.is_open() || self.practice.get() {
            self.search.set_text("");
        } else {
            self.applying_query.set(true);
            self.search.set_text("");
            self.applying_query.set(false);
            self.search_for(PickerIntent::ClearSearch);
        }
        self.search.grab_focus_without_selecting();
    }

    fn search_for(self: &Rc<Self>, intent: PickerIntent) {
        self.cancel_speech();
        self.search_revision.set(self.search_revision.get().wrapping_add(1));
        self.search_started.set(timing_start());
        self.accept_row_input.set(false);
        self.hide_peek();
        self.peek_target.take();
        self.ticket.take();
        self.palette.take();
        self.online_result.take();
        self.preview.set_text("");
        self.details_button.set_visible(false);
        self.copy.set_sensitive(false);
        self.enqueue(Input::Edit(intent));
    }

    fn toggle_commands(self: &Rc<Self>, mouse: bool) {
        if self.practice.get() {
            return;
        }
        let target = self.focused_citation();
        self.format.dismiss();
        self.close_details();
        self.search.grab_focus_without_selecting();
        self.enqueue(Input::RecordUse(Some(PickerActionId::Actions), mouse));
        if self.palette.borrow().is_some() {
            self.enqueue(Input::Edit(PickerIntent::ClosePalette));
        } else {
            // Commands start with an empty Search. What is typed from here on looks for a command.
            self.applying_query.set(true);
            self.search.set_text("");
            self.applying_query.set(false);
            self.search_for(PickerIntent::OpenPalette { target });
        }
    }

    fn focused_citation(&self) -> Option<PickerEditTarget> {
        if !self.references_shown.get() {
            return None;
        }
        self.entries
            .borrow()
            .get(self.details_selection.get())
            .map(|entry| entry.edit_target.clone())
    }

    fn cancel_return(&self) {
        self.input_revision.set(self.input_revision.get().wrapping_add(1));
    }

    fn enqueue(self: &Rc<Self>, input: Input) {
        // Another library starts with an empty Search. What is typed from here on is a search in it.
        if matches!(
            input,
            Input::ChooseLibrary(_) | Input::ChooseZotero | Input::RestoreNightly | Input::UndoReset(_)
        ) {
            self.search.set_text("");
        }
        match &input {
            Input::Edit(intent) if !intent.is_passive() => self.cancel_return(),
            Input::Command(_)
            | Input::UseFormat(_)
            | Input::ChangeFormat(_)
            | Input::CopyOnlineResult
            | Input::Reload
            | Input::StartPractice
            | Input::WelcomePractice => self.cancel_return(),
            _ => {}
        }
        let mut pending = self.pending.borrow_mut();
        if matches!(input, Input::ReadSettings) && pending.iter().any(|input| matches!(input, Input::ReadSettings)) {
            return;
        }
        if matches!(input, Input::LibraryChanged(_)) {
            pending.retain(|input| !matches!(input, Input::LibraryChanged(_)));
        }
        if let (Input::Edit(next), Some(Input::Edit(prior))) = (&input, pending.back_mut())
            && next.replaces_adjacent(prior)
        {
            pending.pop_back();
        }
        pending.push_back(input);
        drop(pending);
        self.next();
    }

    fn drag_content(self: &Rc<Self>, item: Option<ItemRef>) -> Option<gdk::ContentProvider> {
        if self.practice.get()
            || self.palette.borrow().is_some()
            || self.editor.borrow().is_some()
            || !self.pending.borrow().is_empty()
            || (item.is_none() && self.ticket.borrow().is_none())
        {
            return None;
        }
        // DragSource needs the available types during prepare. Use the current
        // connection only when it is between turns.
        let mut stream = self.stream.take()?;
        let result = stream.request_picker_drag(&PickerDragRequest {
            revision: self.revision.get(),
            item,
        });
        match result {
            Ok(payload) => {
                self.stream.set(Some(stream));
                Some(citation_content(
                    &payload.text,
                    payload.html.as_deref(),
                    payload.rtf.as_deref(),
                ))
            }
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                self.stream.set(Some(stream));
                None
            }
            Err(_) => {
                self.connection_lost(false);
                None
            }
        }
    }

    fn queue_format_read(self: &Rc<Self>, input: Input) {
        let mut pending = self.pending.borrow_mut();
        if !pending
            .iter()
            .any(|queued| std::mem::discriminant(queued) == std::mem::discriminant(&input))
        {
            pending.push_back(input);
        }
        drop(pending);
        self.next();
    }

    /// The engine knows what each screen showed. It decides whether this
    /// delivers, now or once the library is read.
    fn submit(self: &Rc<Self>, clicked: Option<ItemRef>, variant: DeliveryVariant) {
        self.press(clicked, variant, variant == DeliveryVariant::Primary);
    }

    fn press(self: &Rc<Self>, clicked: Option<ItemRef>, variant: DeliveryVariant, run_action: bool) {
        if self.composing.get() {
            return;
        }
        let press = self.input_revision.get();
        self.pressed.set(timing_start());
        self.clipboard_at_press.set(self.clipboard_changes.get());
        self.enqueue(Input::Press(
            press,
            PickerIntent::Enter {
                press: Some(press),
                shown: Some(self.revision.get()),
                variant,
                copy: false,
                seen: None,
                clicked,
                page: None,
                run_action,
            },
        ));
    }

    /// The one rule for a reply that answers a press: whatever the person did since then retires it.
    fn take_delivery(&self, state: &mut PickerState) {
        if let Some(press) = state.deliver.take()
            && press.press == self.input_revision.get()
            && !self.composing.get()
        {
            self.pending.borrow_mut().push_front(Input::Deliver(Box::new(press)));
        }
    }

    fn next(self: &Rc<Self>) {
        let Some(stream) = self.stream.take() else {
            return;
        };
        loop {
            let input = self.pending.borrow_mut().pop_front();
            let Some(input) = input else {
                self.stream.set(Some(stream));
                return;
            };
            let mut return_started = None;
            let turn = match input {
                Input::Open(_) | Input::Reload | Input::ReopenLibrary => Turn::Open {
                    editor: match input {
                        Input::Open(ref editor) => editor.clone(),
                        _ => self.editor.borrow().clone(),
                    },
                    file: self.file.borrow().clone(),
                    reload: matches!(input, Input::Reload),
                    summoned: matches!(input, Input::Open(_)),
                    paste_ready: self.paste_ready(),
                    app: self.delivery.focus.app(),
                },
                Input::Worker(change) => {
                    use ibis_core::contract::events::Event;
                    if let Event::Picker { state } = change.event {
                        if change.revision > self.revision.get()
                            && !self.practice.get()
                            && let Some(state) = std::sync::Arc::into_inner(state)
                        {
                            self.present_reply(state, stream, None);
                            return;
                        }
                        continue;
                    }
                    if change.revision == self.revision.get() && !self.practice.get() && self.search.is_mapped() {
                        match change.event {
                            Event::Peek { item, peek, .. } if self.peek.borrow().as_ref() == Some(&item) => {
                                self.show_peek_text(&peek)
                            }
                            Event::Suggestion { suggestion } if self.search.text().is_empty() => {
                                self.suggestion.update(suggestion.as_ref());
                                self.fit_frame();
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
                Input::LibraryChanged(opened) => {
                    if self.loading.get() != Some(opened.revision) || self.practice.get() {
                        continue;
                    }
                    self.opened(opened, None, false, false, true, stream);
                    return;
                }
                Input::PreviewTurn(id, method, params, answer) => {
                    if self.process.borrow().as_ref().map(Process::id) != Some(id) {
                        continue;
                    }
                    let picker = Rc::downgrade(self);
                    glib::spawn_future_local(async move {
                        let exchange = gio::spawn_blocking(move || {
                            let mut stream = stream;
                            let reply = stream.preview_turn(method, params);
                            (stream, reply)
                        })
                        .await;
                        if let Ok((stream, reply)) = exchange {
                            let _ = answer.send(reply);
                            if let Some(picker) = picker.upgrade() {
                                picker.stream.set(Some(stream));
                                picker.next();
                            }
                        }
                    });
                    return;
                }
                Input::ReadSettings => Turn::ReadSettings,
                Input::ResyncChanges => Turn::ResyncChanges,
                Input::CopyRecent(copy) => Turn::CopyRecent(copy, self.file.borrow().clone()),
                Input::SetPreference(key, value) => Turn::SetPreference(key, value),
                Input::SetEditorEndpoint(on) => Turn::SetEditorEndpoint(on),
                Input::ChooseWritingPlaces(places) => Turn::ChooseWritingPlaces(places),
                Input::UseRecommended(on, login) => Turn::UseRecommended(on, login),
                Input::SetUnpaywallEmail(email) => Turn::SetUnpaywallEmail(email),
                Input::SetKey(command, binding) => Turn::SetKey(command, binding),
                Input::OpenSettingsFile => Turn::OpenSettingsFile,
                Input::ResetSettings => Turn::ResetSettings,
                Input::ClearHistory => Turn::ClearHistory,
                Input::UndoReset(token) => Turn::UndoReset(token),
                Input::PauseAi(paused) => Turn::PauseAi(paused),
                Input::RecordUse(_, _) if self.practice.get() => continue,
                Input::RecordUse(action, mouse) => Turn::InputUsed(action, mouse),
                Input::NoticeShown(opening, prompt) => Turn::NoticeShown(opening, prompt),
                Input::ChooseLibrary(path) => Turn::ChooseLibrary(path),
                Input::ChooseZotero => Turn::ChooseZotero,
                Input::StartLibrary(path) => Turn::StartLibrary(path),
                Input::RestoreNightly => Turn::RestoreNightly,
                Input::Discover => Turn::Discover,
                Input::StartPractice | Input::WelcomePractice => {
                    let welcome = matches!(input, Input::WelcomePractice);
                    if self.practice.get() || (!welcome && !self.sample_button.is_visible()) {
                        continue;
                    }
                    self.close_peek();
                    self.cancel_speech();
                    self.practice.set(true);
                    if welcome && let Some(view) = self.welcome.get() {
                        view.practice_opened();
                    }
                    self.sample_button.set_visible(false);
                    self.applying_query.set(true);
                    self.search.set_text("");
                    self.applying_query.set(false);
                    Turn::PracticeOpen
                }
                Input::EditReference(target) => {
                    let index = target.index;
                    if !self
                        .entries
                        .borrow()
                        .get(index)
                        .is_some_and(|entry| entry.edit_target == target)
                    {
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
                        let focused = self.focused_citation();
                        if focused.is_none() && self.close_details() {
                            continue;
                        }
                        if let Some(target) = focused.or_else(|| {
                            self.row_actions
                                .borrow()
                                .iter()
                                .find(|action| action.id == command)
                                .and_then(|action| action.edit_target.clone())
                        }) {
                            self.pending.borrow_mut().push_front(Input::EditReference(target));
                        }
                        continue;
                    }
                    _ => {
                        let actions = self.row_actions.borrow();
                        let Some(intent) = actions
                            .iter()
                            .find(|action| action.id == command && action.enabled)
                            .and_then(|action| action.intent.as_deref())
                        else {
                            continue;
                        };
                        Turn::Edit(intent.clone())
                    }
                },
                Input::ShowRowMenu(expected) => {
                    if self.accept_row_input.get()
                        && self.palette.borrow().is_none()
                        && !self.practice.get()
                        && let Some(item) = self.row_menu_target.borrow().as_ref()
                        && expected.as_ref().is_none_or(|id| id == item)
                    {
                        self.show_row_menu(item);
                    }
                    continue;
                }
                Input::Edit(PickerIntent::Add) if self.practice.get() => Turn::Practice(PickerPracticeRequest::Add),
                Input::Edit(PickerIntent::Type { query }) if self.practice.get() => {
                    Turn::Practice(PickerPracticeRequest::Type { query })
                }
                Input::Edit(PickerIntent::Move { step }) if self.practice.get() => {
                    Turn::Practice(PickerPracticeRequest::Move { step })
                }
                Input::Edit(PickerIntent::Highlight { item }) if self.practice.get() => {
                    Turn::Practice(PickerPracticeRequest::Highlight { item })
                }
                Input::Edit(PickerIntent::Type { query }) => Turn::Search(query),
                Input::Edit(PickerIntent::Move { step }) => Turn::Move(step),
                Input::Edit(PickerIntent::Highlight { item }) => Turn::Highlight(item),
                Input::Edit(intent) => Turn::Edit(intent),
                Input::UseFormat(id) => Turn::UseFormat(id),
                Input::FormatMenu => {
                    let Some((generation, request)) = self.format.menu_request() else {
                        continue;
                    };
                    Turn::FormatMenu(generation, request)
                }
                Input::FormatPreview => {
                    let Some((generation, request)) = self.format.preview_request() else {
                        continue;
                    };
                    Turn::FormatPreview(generation, request)
                }
                Input::WhyFormat => {
                    let Some(request) = self.format.why_request() else {
                        continue;
                    };
                    Turn::WhyFormat(request)
                }
                Input::Peek(item, revision) => {
                    if self.peek.borrow().as_ref() != Some(&item) || self.revision.get() != revision {
                        continue;
                    }
                    Turn::Peek(PickerPeekRequest {
                        revision,
                        item,
                        include_pdf: None,
                    })
                }
                Input::Diagnostics(shortcut) => Turn::Diagnostics(shell_facts(shortcut)),
                Input::ChangeFormat(request) => Turn::ChangeFormat(request),
                Input::CopyOnlineResult => {
                    self.copy_online_result();
                    continue;
                }
                Input::Press(press, _) if press != self.input_revision.get() || self.composing.get() => continue,
                Input::Press(..) if self.practice.get() => {
                    if !self.practice_can_complete.get() {
                        continue;
                    }
                    Turn::Practice(PickerPracticeRequest::Complete)
                }
                Input::Press(_, intent) => Turn::Edit(intent),
                Input::Recover(words) => Turn::Recover(words),
                Input::Deliver(press) => {
                    if press.press != self.input_revision.get() || self.composing.get() {
                        continue;
                    }
                    // A second Return waiting behind this one was meant for the same screen.
                    self.cancel_return();
                    return_started = self.pressed.take();
                    let refusal = (!self.paste_ready()).then_some(CopyReason::PasteUnavailable);
                    if let Some(words) = press.waiting.clone() {
                        self.say_waiting(words);
                    }
                    Turn::Deliver(press, glib::uuid_string_random().replace('-', ""), refusal)
                }
            };
            self.request_timed(turn, stream, return_started);
            return;
        }
    }

    fn opened(
        self: &Rc<Self>,
        mut opened: Box<PickerOpenResult>,
        saved: Option<Box<SettingsResult>>,
        summoning: bool,
        choosing_library: bool,
        completing: bool,
        stream: Stream,
    ) {
        let picker = self;
        if !completing {
            picker.cancel_speech();
        }
        picker.practice.set(false);
        picker.practice_status.set_visible(false);
        picker
            .delivery
            .enabled
            .set(opened.tray_paste.as_ref().is_some_and(|paste| paste.enabled));
        picker.apply_picker_preferences(opened.picker_size, opened.search_icon, opened.double_click_sends);
        picker.apply_look(opened.appearance, opened.accent, opened.density, opened.text_size);
        picker.show_item_type.set(opened.show_item_type);
        let loading = opened
            .libraries
            .first()
            .is_some_and(|library| library.condition == PickerLibraryCondition::Loading);
        picker.loading.set(loading.then_some(opened.revision));
        // The tray keeps what it showed until the library is read.
        if !loading {
            tray::opened(opened.tray_library, opened.tray_paste);
            picker.update_paste_access();
        }
        picker
            .library_file
            .replace(opened.libraries.first().and_then(|library| library.file.clone()));
        picker.restarted.set(false);
        let new_connection = picker.new_connection.replace(false);
        let needs_library = !loading
            && opened
                .libraries
                .first()
                .is_none_or(|library| library.condition != PickerLibraryCondition::Ready);
        let chosen = saved.is_some();
        if let Some(saved) = saved {
            picker.file.take();
            picker.pending.borrow_mut().retain(|input| {
                matches!(
                    input,
                    Input::ReadSettings
                        | Input::LibraryChanged(_)
                        | Input::ResyncChanges
                        | Input::SetPreference(..)
                        | Input::SetEditorEndpoint(_)
                        | Input::ChooseWritingPlaces(_)
                        | Input::UseRecommended(..)
                        | Input::SetUnpaywallEmail(_)
                        | Input::SetKey(..)
                        | Input::OpenSettingsFile
                        | Input::ResetSettings
                        | Input::ClearHistory
                        | Input::UndoReset(_)
                        | Input::PauseAi(_)
                        | Input::Edit(PickerIntent::Type { .. })
                )
            });
            picker.settings_saved(&saved);
            // Welcome's choices follow the library in use.
            if picker.welcome.get().is_some_and(|view| view.is_visible()) {
                picker.enqueue(Input::Discover);
            }
        }
        let _ = picker
            .search
            .activate_action("app.library-changed", Some(&(completing || chosen).to_variant()));
        picker.search.set_sensitive(true);
        picker.library_extensions.replace(opened.library_extensions);
        picker.locators.replace(opened.locators);
        picker.forms.replace(opened.forms);
        picker.format.dismiss();
        picker.choose_library.set_visible(needs_library);
        picker.choose_library.set_sensitive(true);
        let focus_picker = picker.settings.get().is_none_or(|view| !view.is_visible())
            && picker.welcome.get().is_none_or(|view| !view.is_visible())
            && (needs_library || choosing_library || summoning);
        // A warm engine decides what an opening resumes, an old search or none.
        // A new connection lost the search, so it is sent again. Text typed
        // while it opened is the person's and is sent after.
        if summoning && !picker.search_queued() && picker.search.text() != opened.state.query {
            if new_connection {
                picker.search_changed();
            } else {
                picker.apply_reply_query(&opened.state.query, opened.state.query_selected);
            }
        }
        if let Some(first_open) = picker.first_open.take() {
            first_open(opened.first_run);
        }
        picker.take_delivery(&mut opened.state);
        if completing && picker.revision.get() > opened.state.revision {
            picker.stream.set(Some(stream));
            picker.next();
        } else {
            picker.present_reply(opened.state, stream, None);
        }
        if focus_picker {
            if picker.search.is_mapped() {
                picker.search.grab_focus_without_selecting();
            } else if picker.choose_library.is_mapped() {
                picker.choose_library.grab_focus();
            }
        }
    }

    fn search_queued(&self) -> bool {
        self.pending
            .borrow()
            .iter()
            .any(|input| matches!(input, Input::Edit(PickerIntent::Type { .. })))
    }

    fn request(self: &Rc<Self>, turn: Turn, stream: Stream) {
        self.request_timed(turn, stream, None);
    }

    fn request_timed(self: &Rc<Self>, turn: Turn, mut stream: Stream, return_started: Option<Instant>) {
        let submitted_query = self.format.reference_query();
        let submitted_revision = self.search_revision.get();
        let input_revision = self.input_revision.get();
        let rows_started = if matches!(turn, Turn::Search(_)) && !self.search_queued() {
            self.search_started.get()
        } else {
            None
        };
        let summoning = matches!(turn, Turn::Open { summoned: true, .. });
        let opening_editor = match &turn {
            Turn::Open { editor, .. } => editor.clone(),
            _ => None,
        };
        let choosing_library = matches!(
            turn,
            Turn::ChooseLibrary(_) | Turn::ChooseZotero | Turn::StartLibrary(_) | Turn::RestoreNightly
        );
        let opening_practice = matches!(turn, Turn::PracticeOpen);
        let resolving_enter = matches!(turn, Turn::Edit(PickerIntent::Enter { .. }));
        let picking = matches!(&turn, Turn::Search(_) | Turn::Move(_) | Turn::Highlight(_))
            || matches!(&turn, Turn::Edit(intent) if !intent.is_passive());
        let sets_query = matches!(turn, Turn::Edit(_))
            && !matches!(
                turn,
                Turn::Edit(
                    PickerIntent::RefreshNotice {}
                        | PickerIntent::NoticeInteraction { .. }
                        | PickerIntent::SetKeepOpen { .. }
                        | PickerIntent::ToggleKeepOpen {}
                        | PickerIntent::ToggleLargerPicker {}
                )
            );
        let discovering = matches!(turn, Turn::Discover);
        let reading_settings = discovering || matches!(turn, Turn::ReadSettings | Turn::ResyncChanges);
        let copying_recent = matches!(turn, Turn::CopyRecent(..));
        let updating_unpaywall_email = matches!(turn, Turn::SetUnpaywallEmail(_));
        let clearing_history = matches!(turn, Turn::ClearHistory);
        let reading_format = matches!(
            turn,
            Turn::FormatMenu(..) | Turn::FormatPreview(..) | Turn::WhyFormat(_)
        );
        let editing = match &turn {
            Turn::Forms(request) => Some(request.item),
            _ => None,
        };
        let writing = match &turn {
            Turn::ChooseWritingPlaces(places) => Some(places.clone()),
            _ => None,
        };
        let delivering = match &turn {
            Turn::Deliver(_, id, _) => Some((id.clone(), stream.session.clone())),
            _ => None,
        };
        let adding_practice = matches!(turn, Turn::Practice(PickerPracticeRequest::Add));
        let changing_preference = matches!(
            turn,
            Turn::SetPreference(..)
                | Turn::SetEditorEndpoint(_)
                | Turn::ChooseWritingPlaces(_)
                | Turn::UseRecommended(..)
                | Turn::SetUnpaywallEmail(_)
                | Turn::SetKey(..)
                | Turn::OpenSettingsFile
                | Turn::ResetSettings
                | Turn::ClearHistory
                | Turn::UndoReset(_)
        );
        let presentation = self.presentation.get();
        if !choosing_library
            && !reading_settings
            && !changing_preference
            && !reading_format
            && !matches!(turn, Turn::Peek(_))
            && editing.is_none()
        {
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
            // No grant came, but the engine may already have sent the citation into an app.
            if let Some((id, session)) = delivering
                && let Err(error) = &reply
                && error.kind() != io::ErrorKind::InvalidInput
                && let Ok(id) = DeliveryId::try_from(id)
                && let Ok(Some(receipt)) = engine::system_call(move |stream| stream.lookup(id, session)).await
            {
                if picker.closed.get() {
                    return;
                }
                // The person looks in the document, and Return can't send it again.
                if picker.presentation.get() == presentation
                    && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                {
                    picker.search.set_text("");
                    picker.hide();
                    window.set_visible(false);
                    if receipt.say_outside {
                        notify("delivery", &receipt.text);
                    }
                }
                picker.connection_lost(false);
                return;
            }
            if let Some(places) = writing
                && let Some(view) = picker.welcome.get()
            {
                view.writing_finished(matches!(reply, Ok(Reply::Settings(_))).then_some(places));
            }
            match reply {
                Ok(Reply::Copy(grant, delivery)) => {
                    timing_end("return-to-grant", return_started);
                    let to_editor = grant.editor.is_some();
                    let reopen = grant.reopen;
                    picker.editor_delivering.set(to_editor);
                    let pasting = grant.plan.action == DeliveryAction::Paste;
                    let text = grant.text;
                    // The engine decided whether this is still a paste. What the person copied since
                    // Return is never replaced.
                    let current = picker.presentation.get() == presentation
                        && picker.search_revision.get() == submitted_revision
                        && picker.input_revision.get() == input_revision
                        && !picker.composing.get();
                    let untouched = untouched_since_press(
                        Some(picker.clipboard_at_press.get()),
                        Some(picker.clipboard_changes.get()),
                    );
                    let written = (current
                        && untouched
                        && grant.editor.as_ref().is_none_or(|editor| editor.copy)
                        && !text.contains('\0'))
                    .then(|| citation_content(&text, grant.html.as_deref(), grant.rtf.as_deref()))
                    .filter(|content| picker.search.clipboard().set_content(Some(content)).is_ok());
                    let copied = written.is_some();
                    let sent = grant.destination_send.is_some();
                    let accepted = copied || current && grant.plan.action == DeliveryAction::SendToEditor;
                    if accepted || sent {
                        // The tray's recent citations and the Library's lists follow the delivery.
                        picker.enqueue(Input::ReadSettings);
                        let _ = picker.search.activate_action("app.cited-changed", None);
                    }
                    let mut receipt_presentation = presentation;
                    let mut hid = false;
                    let mut effect = if let Some(send) = grant.destination_send {
                        DeliveryEffect::DestinationSent { send, copied }
                    } else if copied {
                        DeliveryEffect::Copied {
                            reason: if pasting {
                                Some(CopyReason::PasteUnavailable)
                            } else {
                                None
                            },
                        }
                    } else {
                        DeliveryEffect::WriteFailed {}
                    };
                    // Give the editor its keyboard back. Keep the receipt inside Ibis.
                    if current
                        && (copied || sent)
                        && !to_editor
                        && !pasting
                        && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                    {
                        picker.hide();
                        window.set_visible(false);
                        hid = true;
                        receipt_presentation = picker.presentation.get();
                    }
                    if let Some(content) = written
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
                                &content,
                                keyboard.as_deref(),
                                started + Duration::from_millis(PASTE_DEADLINE_MS),
                                picker.keep_open.get(),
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
                    let effect_finished = timing_start();
                    let operation = delivery.clone();
                    let session = stream.session.clone();
                    let ack = gio::spawn_blocking(move || {
                        let request = (!to_editor).then_some(PickerDeliveryReceiptRequest {
                            delivery,
                            effect,
                            word: None,
                        });
                        let receipt = stream.acknowledge(accepted, request);
                        (stream, receipt)
                    })
                    .await;
                    if ack.as_ref().is_ok_and(|(_, receipt)| receipt.is_ok()) {
                        timing_end("effect-to-receipt", effect_finished);
                    }
                    if picker.closed.get() {
                        return;
                    }
                    let same_presentation = picker.presentation.get() == receipt_presentation;
                    if to_editor {
                        picker.editor_delivering.set(false);
                        if same_presentation {
                            picker.editor.take();
                        }
                        match ack {
                            Ok((stream, Ok(_))) if accepted => {
                                if same_presentation && picker.search_revision.get() == submitted_revision {
                                    picker.search.set_text("");
                                }
                                if same_presentation
                                    && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                                {
                                    picker.hide();
                                    window.set_visible(false);
                                }
                                picker.stream.set(Some(stream));
                                picker.next();
                            }
                            Ok((stream, Err(error))) if error.kind() == io::ErrorKind::InvalidInput => {
                                if same_presentation {
                                    picker.receipt.show(&error.to_string(), false);
                                    picker.search_changed();
                                }
                                picker.stream.set(Some(stream));
                                picker.next();
                            }
                            _ => picker.connection_lost(false),
                        }
                        return;
                    }
                    if same_presentation && picker.search_revision.get() == submitted_revision {
                        if (copied || sent) && !submitted_query.is_empty() {
                            picker.search.set_text("");
                        } else {
                            picker.search_changed();
                        }
                        if copied && !hid {
                            picker.search.grab_focus_without_selecting();
                        }
                    }
                    let (stream, receipt) = match ack {
                        Ok((stream, Ok(receipt))) => (Some(stream), Ok(receipt)),
                        _ => (
                            None,
                            engine::system_call(move |stream| stream.lookup(operation, session)).await,
                        ),
                    };
                    if picker.closed.get() {
                        return;
                    }
                    let same_presentation = same_presentation && picker.presentation.get() == receipt_presentation;
                    if let Ok(Some(receipt)) = receipt {
                        if same_presentation && hid && reopen {
                            picker.reopen_pinned();
                        }
                        if hid && receipt.say_outside && !picker.search.is_mapped() {
                            notify("delivery", &receipt.text);
                        } else if same_presentation && receipt.show {
                            if receipt.needs_attention {
                                picker.receipt.show(&receipt.text, false);
                            } else if hid && !picker.keep_open.get() {
                                picker
                                    .search
                                    .announce(&receipt.text, gtk::AccessibleAnnouncementPriority::Medium);
                            }
                        }
                        if let Some(stream) = stream {
                            picker.stream.set(Some(stream));
                            picker.next();
                        } else {
                            picker.connection_lost(false);
                        }
                    } else {
                        let receipt = ibis_engine::picker::disconnected_receipt(effect);
                        if hid && receipt.say_outside && !picker.search.is_mapped() {
                            notify("delivery", &receipt.text);
                        } else if same_presentation {
                            picker.receipt.show(&receipt.text, true);
                        }
                        picker.connection_lost(false);
                    }
                }
                Ok(Reply::ChangesResynced) => {
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::Settings(saved)) => {
                    if updating_unpaywall_email && let Some(view) = picker.settings.get() {
                        view.unpaywall_email_finished(true);
                    }
                    picker.settings_saved(&saved);
                    if clearing_history {
                        let _ = picker.search.activate_action("app.cited-changed", None);
                    }
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::Recent(citation)) => {
                    let content = citation_content(&citation.text, citation.html.as_deref(), citation.rtf.as_deref());
                    if picker.search.clipboard().set_content(Some(&content)).is_err() {
                        picker.receipt.show(&word("picker-native-request-failed"), false);
                    }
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
                    picker.opened(opened, saved, summoning, choosing_library, false, stream);
                }
                Ok(Reply::State(mut state)) => {
                    let current =
                        picker.search_revision.get() == submitted_revision && picker.presentation.get() == presentation;
                    // A command waits for the search it ran in; a chosen link or copy still happens.
                    let current_press = !resolving_enter || picker.input_revision.get() == input_revision;
                    // An undone library switch is reopened whatever was typed since.
                    if !matches!(state.effect, Some(PickerEffect::ReopenLibrary {}))
                        && (!current_press || !current && matches!(state.effect, Some(PickerEffect::Run { .. })))
                    {
                        state.effect = None;
                    }
                    picker.take_delivery(&mut state);
                    if sets_query && current {
                        picker.apply_reply_query(&state.query, state.query_selected);
                    }
                    picker.present_reply(*state, stream, rows_started.filter(|_| current));
                }
                Ok(Reply::Recovered(state, words)) => {
                    let current =
                        picker.input_revision.get() == input_revision && picker.presentation.get() == presentation;
                    if current {
                        picker.apply_reply_query(&state.query, state.query_selected);
                    }
                    picker.present_reply(*state, stream, None);
                    if current && !words.is_empty() {
                        picker.set_status(&words);
                    }
                }
                Ok(Reply::Practice(result)) => {
                    if !picker.practice.get() {
                        picker.stream.set(Some(stream));
                        picker.next();
                        return;
                    }
                    if adding_practice && picker.search_revision.get() == submitted_revision {
                        picker.apply_reply_query(&result.state.query, false);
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
                        let deliver = matches!(result.state.screen.enter_action, Some(PickerEnterAction::Deliver));
                        picker.practice_button.set_visible(deliver && (can_complete || done));
                        picker.choose_library.set_label(&word("setup-own-library"));
                        picker.choose_library.set_visible(true);
                    }
                    // On Welcome's Try it page the citation lands in the page; the picker steps back once it shows there.
                    if let Some(citation) = result.completed.as_deref()
                        && picker.welcome.get().is_some_and(|view| view.practice_landed(citation))
                    {
                        let landed = Rc::clone(&picker);
                        glib::timeout_add_local_once(Duration::from_millis(450), move || {
                            if !landed.practice.get() {
                                return;
                            }
                            landed.hide();
                            if let Some(window) = landed.search.root().and_downcast::<gtk::Window>() {
                                window.set_visible(false);
                            }
                            landed.leave_practice();
                        });
                    }
                    picker.present_reply(result.state, stream, None);
                    if opening_practice && picker.search.is_mapped() {
                        picker.search.grab_focus_without_selecting();
                    }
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
                Ok(Reply::FormatMenu(generation, request, result)) => {
                    if picker.presentation.get() == presentation && picker.search_revision.get() == submitted_revision {
                        picker.format.show_menu(
                            generation,
                            &request,
                            result,
                            glib::clone!(
                                #[weak]
                                picker,
                                move || picker.queue_format_read(Input::FormatPreview)
                            ),
                        );
                    }
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::FormatPreview(generation, request, result)) => {
                    if picker.presentation.get() == presentation && picker.search_revision.get() == submitted_revision {
                        picker
                            .format
                            .show_preview(generation, &request, format::Sample::from_result(result));
                    }
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::Diagnostics(text)) => {
                    if let Some(settings) = picker.settings.get().filter(|settings| settings.is_visible()) {
                        settings.copy_diagnostics(&text);
                    }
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
                    picker.receipt.show(
                        &word(if copied {
                            "picker-native-diagnostics-copied"
                        } else {
                            "picker-native-request-failed"
                        }),
                        copied,
                    );
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::Peek(request, result)) => {
                    let current = picker.presentation.get() == presentation
                        && picker.search_revision.get() == submitted_revision
                        && picker.revision.get() == request.revision
                        && picker.peek.borrow().as_ref() == Some(&request.item)
                        && picker
                            .peek_target
                            .borrow()
                            .as_ref()
                            .is_some_and(|row| row.id == request.item);
                    if current && !result.pending {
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
                    if opening_editor.is_some()
                        && opening_editor.as_ref() == picker.editor.borrow().as_ref()
                        && picker.presentation.get() == presentation
                    {
                        if let Some(window) = picker.search.root().and_downcast::<gtk::Window>() {
                            picker.step_aside(&window);
                        }
                        return;
                    }
                    // The engine's own notice says so and offers to try again.
                    if engine::reason(&error) == Some(ErrorReason::NotTaken) {
                        if picker.presentation.get() == presentation {
                            picker.pending.borrow_mut().push_front(Input::Recover(String::new()));
                        }
                        picker.next();
                        return;
                    }
                    // What was typed ahead waits on the refusal too, until nothing newer is on its way.
                    if picking
                        && picker.input_revision.get() == input_revision
                        && picker.presentation.get() == presentation
                    {
                        picker.cancel_return();
                        picker
                            .pending
                            .borrow_mut()
                            .push_front(Input::Recover(error.to_string()));
                        picker.next();
                        return;
                    }
                    if let Some(index) = editing {
                        if picker.search_revision.get() == submitted_revision
                            && picker.presentation.get() == presentation
                        {
                            picker.open_editor(index, None);
                        }
                    } else if copying_recent {
                        notify("copy-recent", &error.to_string());
                        picker.enqueue(Input::ReadSettings);
                    } else if reading_settings {
                        if discovering && picker.offering_sources.replace(false) {
                            picker.show_library_problem(&error.to_string());
                        }
                        if let Some(view) = picker.settings.get() {
                            view.unavailable();
                        }
                        if let Some(view) = picker.welcome.get() {
                            view.unavailable();
                        }
                    } else if updating_unpaywall_email {
                        if let Some(view) = picker.settings.get() {
                            view.unpaywall_email_finished(false);
                        }
                    } else if changing_preference {
                        if let Some(view) = picker.settings.get() {
                            view.rejected_preference();
                        }
                        if let Some(view) = picker.welcome.get() {
                            view.rejected_preference();
                        }
                    } else if choosing_library {
                        picker.choose_library.set_sensitive(true);
                        picker.show_library_problem(&error.to_string());
                    } else if !reading_format && picker.format.reference_query() == submitted_query {
                        // The engine's own words for what it refused.
                        picker.set_status(&error.to_string());
                    }
                    picker.next();
                }
                Err(_) => picker.connection_lost(summoning),
            }
        });
    }

    /// `selected`: the next key replaces it.
    fn apply_reply_query(&self, query: &str, selected: bool) {
        if !self.composing.get() && !self.search_queued() && self.format.reference_query() != query {
            self.format.dismiss();
            self.applying_query.set(true);
            self.search.set_text(query);
            if selected {
                self.select_search();
            } else {
                self.search.set_position(-1);
            }
            self.applying_query.set(false);
        }
    }

    fn present_reply(self: &Rc<Self>, mut state: PickerState, stream: Stream, rows_started: Option<Instant>) {
        self.escape_steps
            .replace(std::mem::take(&mut state.screen.escape_steps));
        self.stay_rules.replace(std::mem::take(&mut state.screen.stay_rules));
        self.keep_open.set(state.screen.keep_open);
        self.pin.set_active(state.screen.keep_open);
        self.pin.set_visible(state.screen.keep_open);
        self.screen_size.set(Some(state.screen.size));
        if let Some(change) = state.announcement.take() {
            self.announce_change(&state.query, change);
        }
        if self.format.reference_query() != state.query {
            self.fit_frame();
            self.stream.set(Some(stream));
            self.next();
            return;
        }

        if self.format.confirm(&state) {
            self.queue_format_read(Input::FormatMenu);
        }
        self.search_prompt.replace(state.screen.search_prompt.clone());
        self.revision.set(state.revision);
        self.show_citation_menu(&state.screen.actions);
        self.row_actions.replace(state.screen.actions.clone());
        self.row_menu_target.replace(state.screen.row_menu_target.take());
        self.row_menus.replace(std::mem::take(&mut state.screen.row_menus));
        self.pastes
            .set(state.screen.delivery_plan.action == DeliveryAction::Paste);
        let empty = state.screen.empty.as_ref();
        let pressed: Option<gtk::Widget> = (self.search.root())
            .and_then(|root| root.focus())
            .filter(|focus| focus.is_ancestor(&self.empty_card));
        let primary = empty.and_then(|empty| empty.primary.as_ref()).map(|action| action.id);
        let recovery = primary.filter(|_| matches!(state.screen.enter_action, Some(PickerEnterAction::Recovery)));
        if !self.practice.get() {
            // Keep the card's primary first, even when Return belongs to the footer.
            let style = |button: &gtk::Button, action: Option<PickerActionId>| {
                if action.is_some() && action == primary {
                    self.empty_actions.reorder_child_after(button, None::<&gtk::Widget>);
                }
                if action.is_some() && action == recovery {
                    button.add_css_class("suggested-action");
                } else {
                    button.remove_css_class("suggested-action");
                }
            };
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
                self.choose_library.set_sensitive(action.enabled);
            }
            style(&self.choose_library, choose.map(|action| action.id));
            style(&self.sample_button, sample.map(|action| action.id));
            // The engine's other choices, such as Open Library and Clear Search.
            let mut others = offered
                .iter()
                .copied()
                .filter(|action| choose.is_none_or(|choose| choose.id != action.id));
            for (button, slot) in self.empty_others.iter().zip(&self.empty_other_actions) {
                let other = others.next();
                button.set_visible(other.is_some());
                slot.set(other.map(|action| action.id));
                if let Some(action) = other {
                    button.set_label(&action.label);
                    button.set_sensitive(action.enabled);
                }
                style(button, slot.get());
            }
        } else {
            self.choose_library.remove_css_class("suggested-action");
        }
        self.copy_keys.replace(
            action(&state.screen, PickerActionId::Copy)
                .into_iter()
                .flat_map(|copy| &copy.keys)
                .map(Binding::from)
                .collect(),
        );
        self.add_key.replace(state.screen.add_key.as_ref().map(Binding::from));
        // Escape's steps stay with Escape, and the keys in `keys::ACTIONS` are the app's.
        // Every other command a person may give a key runs from that key here.
        let escape = Binding::parse("Escape");
        self.action_keys.replace(
            state
                .screen
                .actions
                .iter()
                .filter(|action| action.enabled)
                .filter(|action| {
                    matches!(
                        action.id,
                        PickerActionId::OpenReference | PickerActionId::FocusFooter | PickerActionId::RowMenu
                    ) || (ibis_engine::keys::rebindable(action.id, ibis_core::destination::System::Linux)
                        && action.id != PickerActionId::Copy
                        && !keys::ACTIONS.iter().any(|(id, _)| *id == action.id))
                })
                .map(|action| {
                    let keys = action
                        .keys
                        .iter()
                        .map(Binding::from)
                        .filter(|key| Some(key) != escape.as_ref())
                        .collect();
                    (action.id, keys)
                })
                .collect(),
        );
        self.submit_keys.replace(
            action(&state.screen, PickerActionId::Deliver)
                .into_iter()
                .flat_map(|deliver| &deliver.keys)
                .map(Binding::from)
                .collect(),
        );
        self.online_result.replace(
            state
                .screen
                .notice
                .as_ref()
                .filter(|notice| matches!(notice.kind, PickerNoticeKind::OnlineResult))
                .filter(|_| action(&state.screen, PickerActionId::CopyOnlineResult).is_some_and(|copy| copy.enabled))
                .map(|notice| notice.text.clone()),
        );
        if let Some(review) = state
            .screen
            .addition
            .as_ref()
            .and_then(|addition| addition.review.as_ref())
        {
            let save_on_return = matches!(state.screen.enter_action, Some(PickerEnterAction::ConfirmAddition));
            self.review_addition(review, save_on_return);
        }
        // The palette takes the frame: no preview strip or action row beside it.
        self.details_button.set_visible(
            !self.practice.get() && !state.citation.is_empty() && state.palette.is_none() && !self.format.is_open(),
        );
        let added = state.citation.iter().filter(|entry| entry.added).count();
        self.reference_count.set_visible(added > 1);
        if added > 1 {
            self.reference_count.set_text(&added.to_string());
            self.reference_count.set_tooltip_text(
                catalogue::text("picker-native-reference-count", None, &[("count", &added.to_string())]).as_deref(),
            );
        }
        self.repeat_reference.replace(state.screen.repeat_reference.take());
        self.shelf.replace(state.screen.shelf.take());
        self.peek_target.replace(state.screen.peek_target.take());
        let previous = self.entries.replace(state.citation);
        if self.references_shown.get() && previous != *self.entries.borrow() {
            let index = restored_selection(&previous, &self.entries.borrow(), self.details_selection.get());
            self.show_references(index);
        }
        self.offered_forms.replace(state.forms);
        let palette = state.palette.is_some();
        self.palette.replace(state.palette);
        self.update_search_header();
        let notice = state
            .screen
            .notice
            .take()
            .filter(|notice| empty.is_none_or(|empty| empty.title != notice.text));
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
                .push_back(Input::NoticeShown(notice.opening, prompt));
        }
        self.show_notice_controls(notice.as_ref());
        self.schedule_notice_refresh(notice.as_ref());
        let notice = notice.map(|notice| notice.text);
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
        let show_type = self.show_item_type.get();
        let results_changed = *self.rows.borrow() != rows
            || *self.section_heads.borrow() != heads
            || *self.marked.borrow() != marked
            || self.shown_item_type.get() != show_type
            || self.shown_practice.get() != self.practice.get();
        if results_changed {
            self.shown_item_type.set(show_type);
            self.shown_practice.set(self.practice.get());
            if palette {
                self.results.add_css_class("ibis-commands");
            } else {
                self.results.remove_css_class("ibis-commands");
            }
            while let Some(row) = self.results.row_at_index(0) {
                self.results.remove(&row);
            }
            self.section_heads.replace(heads);
            for row in &rows {
                if palette {
                    self.results.append(&command_row(row, &self.row_actions.borrow()));
                } else {
                    let mark = marked.iter().find(|(id, _)| *id == row.id);
                    self.results.append(&self.result_row(row, mark, show_type));
                }
            }
            self.rows.replace(rows);
            self.marked.replace(marked);
        }
        let row = highlight.and_then(|index| self.results.row_at_index(index as i32));
        self.results.select_row(row.as_ref());
        if self.peek_enabled.get() {
            self.show_peek();
        }
        self.accept_row_input.set(true);
        if !self.format.is_open() {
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

        // The highlighted command’s refusal belongs to this band alone.
        let hint = state
            .reads_as
            .as_deref()
            .filter(|text| Some(*text) != notice.as_deref());
        if self.hint.text() != hint.unwrap_or_default() {
            self.hint.set_text(hint.unwrap_or_default());
            self.hint.set_visible(hint.is_some());
        }
        self.set_status(notice.as_deref().unwrap_or_default());
        let empty_title = empty.map(|empty| empty.title.as_str());
        let icon = empty.map(|empty| match empty.kind {
            PickerEmptyKind::Loading => "content-loading-symbolic",
            PickerEmptyKind::PracticeOffer | PickerEmptyKind::PracticeSearch => "ibis-quote-symbolic",
            PickerEmptyKind::Missing => "folder-open-symbolic",
            PickerEmptyKind::Unreadable => "dialog-warning-symbolic",
            PickerEmptyKind::NoMatches => "system-search-symbolic",
            PickerEmptyKind::NewLibrary => "folder-open-symbolic",
        });
        self.empty_icon.set_icon_name(icon);
        self.empty_card
            .set_visible(empty_title.is_some_and(|title| !title.is_empty()));
        // A pressed button that goes away, such as Look Up Online, leaves the keys to the search.
        if pressed.is_some_and(|button| !button.is_visible()) {
            self.search.grab_focus_without_selecting();
        }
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
        self.empty_detail.set_tooltip_text(detail);
        let pending = !self.practice.get() && state.screen.preview_pending;
        // While the engine formats the highlighted row's citation, the last one stays in place.
        let shown = match (&state.screen.preview, &state.screen.shown_preview) {
            (Some(preview), _) => Some((&preview.display, preview.text.as_str())),
            (None, Some(shown)) if pending => Some((&shown.display, shown.text.as_str())),
            _ => None,
        };
        let preview_text = shown.map_or("", |(_, text)| text);
        // Italic titles and other styling show as they will paste, as on the Mac.
        match shown.and_then(|(display, text)| display_markup(display, text)) {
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
                    .map(|action| action.keys.iter().filter_map(keys::accelerator).collect())
                    .unwrap_or_default();
                let accels: Vec<&str> = accels.iter().map(String::as_str).collect();
                app.set_accels_for_action(name, &accels);
            }
        }
        let copy = action(&state.screen, PickerActionId::Copy);
        if let Some(deliver) = action(&state.screen, PickerActionId::Deliver) {
            self.copy.set_label(&deliver.label);
        }
        let ticket = state
            .screen
            .preview
            .clone()
            .filter(|_| copy.is_some_and(|copy| copy.enabled));
        // Return waits for a citation still being formatted, so its button stays.
        let deliverable = ticket.is_some() || pending;
        self.copy.set_sensitive(deliverable);
        let bar = !self.practice.get() && state.screen.show_action_row;
        self.copy
            .set_visible(bar && deliverable && matches!(state.screen.enter_action, Some(PickerEnterAction::Deliver)));
        self.details_copy.set_sensitive(copy.is_some_and(|copy| copy.enabled));
        self.footer_shown.set(bar || self.practice.get() && !palette);
        self.update_footer();
        let offered = state.suggestion.as_ref().filter(|_| !self.practice.get());
        self.suggestion.update(offered);
        self.fit_frame();
        self.ticket.replace(ticket);
        self.stream.set(Some(stream));
        if let Some(effect) = state.effect {
            self.perform_effect(effect);
        }
        timing_end("input-to-rows", rows_started);
        self.next();
    }

    fn update_footer(&self) {
        let in_format = self.format.is_open();
        let in_details = self.details_open.borrow().is_some();
        let practice = self.practice.get();
        self.footer.set_visible(!in_format && self.footer_shown.get());
        self.format.footer.set_visible(in_format);
        self.format.button.set_visible(!in_details && !practice);
        self.commands.set_visible(!in_details && !practice);
        self.add_reference.set_visible(in_details);
        self.details_copy.set_visible(in_details && self.pastes.get());
    }

    fn update_search_header(&self) {
        let in_format = self.format.is_open();
        let label = self.search_prompt.borrow();
        let format_label = word("palette-search-formats");
        let prompt = if in_format {
            Some(format_label.as_str())
        } else {
            label.as_deref()
        };
        self.search.set_visible(prompt.is_some());
        self.format_mark.set_visible(in_format);
        self.search.set_placeholder_text(prompt);
        if let Some(prompt) = prompt {
            self.search.update_property(&[gtk::accessible::Property::Label(prompt)]);
        }
        self.update_search_icon();
        self.update_search_tools();
    }

    fn update_search_icon(&self) {
        let icon = match self.search_icon.get() {
            SearchIcon::Bird => Some(icons::SYMBOLIC_NAME),
            SearchIcon::Magnifier => Some("system-search-symbolic"),
            SearchIcon::None => None,
        };
        self.search
            .set_icon_from_icon_name(gtk::EntryIconPosition::Primary, icon.filter(|_| !self.format.is_open()));
    }

    fn result_row(
        self: &Rc<Self>,
        row: &Row,
        mark: Option<&(ItemRef, Option<String>)>,
        show_type: bool,
    ) -> gtk::ListBoxRow {
        let icon = show_type.then(|| icons::type_icon(row.kind, row.item_type.as_deref()));
        let (view, trailing) = reference_row(row, mark.and_then(|(_, note)| note.as_deref()), icon, mark.is_some());
        view.set_focusable(false);
        if self.practice.get() {
            return view;
        }
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        check.add_css_class("accent");
        if mark.is_some() {
            let cited = word("picker-native-cited");
            check.set_tooltip_text(Some(&cited));
            check.update_property(&[gtk::accessible::Property::Label(&cited)]);
        } else {
            check.set_opacity(0.0);
            check.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
        trailing.append(&check);
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_TIGHT);
        let named = |key| word_with(key, &[("name", &row.title)]);
        let toggle = if mark.is_some() {
            row_action("list-remove-symbolic", &named("picker-remove-named"))
        } else {
            row_action("list-add-symbolic", &named("picker-add-named"))
        };
        toggle.set_focusable(false);
        let item = row.id.clone();
        toggle.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.enqueue(Input::Edit(PickerIntent::Toggle {
                item: item.clone(),
                target: None
            }))
        ));
        let peek = row_action("view-reveal-symbolic", &named("picker-peek-named"));
        peek.set_focusable(false);
        peek.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[weak]
            view,
            move |_| {
                if picker.results.selected_row().as_ref() == Some(&view) {
                    picker.toggle_peek();
                } else {
                    picker.peek_enabled.set(true);
                    picker.results.select_row(Some(&view));
                }
            }
        ));
        actions.append(&toggle);
        actions.append(&peek);
        trailing.append(&actions);
        view
    }

    /// The keys dialog: the Shortcuts page's groups, each command with its live keys.
    fn show_key_help(self: &Rc<Self>, window: &gtk::Window) {
        use ibis_core::contract::settings::SettingsPageId;
        use ibis_engine::settings::declaration::{Binding, Control};
        let declaration = Rc::clone(self.settings_declaration());
        let Some(page) = declaration
            .pages
            .iter()
            .find(|page| page.id == SettingsPageId::Shortcuts)
        else {
            return;
        };
        let text = |id: &str| declaration.words.get(id).cloned().unwrap_or_default();
        let actions = self.row_actions.borrow();
        // GNOME's own shortcuts dialog, with its search, in the Shortcuts page's groups.
        let dialog = adw::ShortcutsDialog::new();
        for group in &page.groups {
            let section = adw::ShortcutsSection::new(group.title.map(text).as_deref());
            let mut any = false;
            for row in &group.rows {
                let (Control::Shortcut { .. }, Binding::PickerKey { command }) = (&row.control, &row.binding) else {
                    continue;
                };
                // Before the picker's first answer, its keys are the usual ones.
                let chords = match actions.iter().find(|action| action.id == *command) {
                    Some(action) => action.keys.clone(),
                    None if actions.is_empty() => {
                        ibis_engine::keys::default_chords(*command, ibis_core::destination::System::Linux)
                    }
                    None => Vec::new(),
                };
                let accelerators: Vec<String> = chords.iter().filter_map(keys::accelerator).collect();
                if accelerators.is_empty() {
                    continue;
                }
                section.add(adw::ShortcutsItem::new(&text(row.label), &accelerators.join(" ")));
                any = true;
            }
            if any {
                dialog.add(section);
            }
        }
        preview_window::append_shortcuts(&dialog);
        dialog.present(Some(window));
    }

    /// Right-click, Shift+F10 or the Menu key: highlight the row, then its menu opens on the reply.
    fn open_row_menu(self: &Rc<Self>, row: &gtk::ListBoxRow) {
        if self.practice.get() || self.palette.borrow().is_some() {
            return;
        }
        let Some(item) = self.row_id(row) else {
            return;
        };
        if self.row_menu_target.borrow().as_ref() != Some(&item) {
            self.enqueue(Input::Edit(PickerIntent::Highlight { item: item.clone() }));
        }
        self.enqueue(Input::ShowRowMenu(Some(item)));
    }

    fn current_menu_target(&self, item: &ItemRef, revision: u64) -> bool {
        self.accept_row_input.get()
            && self.revision.get() == revision
            && self.row_menu_target.borrow().as_ref() == Some(item)
    }

    fn show_row_menu(self: &Rc<Self>, item: &ItemRef) {
        let anchor = self
            .rows
            .borrow()
            .iter()
            .position(|row| &row.id == item)
            .and_then(|index| self.results.row_at_index(index as i32))
            .map(|row| row.upcast::<gtk::Widget>())
            .unwrap_or_else(|| self.details_button.clone().upcast());
        let menus = self.row_menus.borrow();
        let Some(model) = menus.iter().find(|menu| menu.items.contains(item)) else {
            return;
        };
        let revision = self.revision.get();
        let group = gio::SimpleActionGroup::new();
        let menu = gio::Menu::new();
        let section = gio::Menu::new();
        let actions = self.row_actions.borrow();
        for item_action in &model.actions {
            let id = item_action.id;
            let Some(action) = actions.iter().find(|action| action.id == id) else {
                continue;
            };
            let name = format!("{id:?}").to_lowercase();
            let run = gio::SimpleAction::new(&name, None);
            let target = item.clone();
            let intent = action.intent.clone();
            run.connect_activate(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_, _| {
                    if picker.current_menu_target(&target, revision) {
                        if let Some(intent) = intent.as_deref() {
                            picker.enqueue(Input::Edit(intent.clone()));
                        } else {
                            picker.run_command(id);
                        }
                    }
                }
            ));
            group.add_action(&run);
            let entry = gio::MenuItem::new(Some(&item_action.label), Some(&format!("row.{name}")));
            if let Some(accel) = action.keys.first().and_then(keys::accelerator) {
                entry.set_attribute_value("accel", Some(&accel.to_variant()));
            }
            section.append_item(&entry);
        }
        menu.append_section(None, &section);
        for (index, commands) in model.groups.iter().enumerate() {
            let entries = gio::Menu::new();
            for (position, command) in commands.commands.iter().enumerate() {
                let name = format!("command-{index}-{position}");
                let run = gio::SimpleAction::new(&name, None);
                let (item, action) = (item.clone(), command.id);
                run.connect_activate(glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |_, _| {
                        if picker.current_menu_target(&item, revision) {
                            picker.enqueue(Input::Edit(PickerIntent::RowAction {
                                item: item.clone(),
                                action,
                            }));
                        }
                    }
                ));
                group.add_action(&run);
                entries.append(Some(&command.label), Some(&format!("row.{name}")));
            }
            if let Some(label) = &commands.label {
                menu.append_submenu(Some(label), &entries);
            } else {
                menu.append_section(None, &entries);
            }
        }
        drop(actions);
        drop(menus);
        // Search holds the menu, pointing at the row: the results sit in a subtree that never takes
        // focus (search drives them), and a menu there could not take the keyboard either.
        self.search.insert_action_group("row", Some(&group));
        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        popover.set_parent(&self.search);
        if let Some(bounds) = anchor.compute_bounds(&self.search) {
            popover.set_pointing_to(Some(&gdk::Rectangle::new(
                bounds.x() as i32,
                bounds.y() as i32,
                bounds.width() as i32,
                bounds.height() as i32,
            )));
        }
        popover.set_has_arrow(false);
        popover.set_position(gtk::PositionType::Top);
        popover.set_halign(gtk::Align::Start);
        popover.connect_closed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |popover| {
                // A menu item closes the menu before it runs its action, and the
                // actions live on its parent: unparent once the action has run.
                picker.row_menu_open.set(false);
                let popover = popover.clone();
                glib::idle_add_local_once(move || popover.unparent());
                picker.search.grab_focus_without_selecting();
            }
        ));
        self.cancel_speech();
        popover.popup();
        // Mutter can decline the grab when the opening key is already up.
        // An unmapped popover never gets a close event to release Search.
        if !popover.is_mapped() {
            popover.popdown();
            return;
        }
        self.row_menu_open.set(true);
        name_menu_items(popover.upcast_ref());
    }

    /// The one executor for what a reply asks: run a command, copy what a row command
    /// made, or open its PDF or Zotero item.
    fn perform_effect(self: &Rc<Self>, effect: PickerEffect) {
        let copying = matches!(effect, PickerEffect::CopyCitation { .. } | PickerEffect::Copy { .. });
        let done = match effect {
            PickerEffect::Run { action } => {
                self.run_effect_command(action);
                true
            }
            PickerEffect::ReopenLibrary {} => {
                // What was typed since Undo is a search in the library that comes back.
                if !self.search_queued() {
                    self.search.set_text("");
                }
                self.pending.borrow_mut().push_front(Input::ReopenLibrary);
                true
            }
            PickerEffect::CopyCitation { content } => {
                let data = citation_content(&content.text, content.html.as_deref(), content.rtf.as_deref());
                self.search.clipboard().set_content(Some(&data)).is_ok()
            }
            PickerEffect::Copy { text } => {
                self.search.clipboard().set_text(&text);
                true
            }
            PickerEffect::Open { uri, page } => open_link(&uri, page),
            // The file manager selects the file, through the portal when sandboxed.
            PickerEffect::Reveal { uri } => {
                let status = self.status.clone();
                let window = self.search.root().and_downcast::<gtk::Window>();
                gtk::FileLauncher::new(Some(&gio::File::for_uri(&uri))).open_containing_folder(
                    window.as_ref(),
                    gio::Cancellable::NONE,
                    move |result| {
                        if result.is_err() {
                            status.set_text(&word("picker-native-request-failed"));
                            status.set_visible(true);
                        }
                    },
                );
                true
            }
            // The save dialog asks before replacing a file; the engine then copies.
            PickerEffect::SaveCopy { item, name } => {
                let dialog = gtk::FileDialog::builder().initial_name(name).build();
                let window = self.search.root().and_downcast::<gtk::Window>();
                let picker = Rc::downgrade(self);
                let outside = Outside::new(self);
                dialog.save(window.as_ref(), gio::Cancellable::NONE, move |chosen| {
                    drop(outside);
                    let destination = chosen
                        .ok()
                        .and_then(|file| file.path())
                        .and_then(|path| path.into_os_string().into_string().ok());
                    if let (Some(picker), Some(destination)) = (picker.upgrade(), destination) {
                        picker.enqueue(Input::Edit(PickerIntent::SavePdfCopy { item, destination }));
                    }
                });
                true
            }
            PickerEffect::QuickLook { uris } => quick_look::show(self.search.upcast_ref(), uris),
            PickerEffect::Preview { item, printed, words } => {
                self.open_preview(
                    &item,
                    preview_window::Location {
                        printed,
                        words,
                        ..Default::default()
                    },
                );
                true
            }
        };
        if done
            && copying
            && let Some(message) = self.copy_confirmation.borrow().as_ref()
        {
            self.set_status(message);
            self.search
                .announce(message, gtk::AccessibleAnnouncementPriority::Medium);
        }
        if !done {
            self.set_status(&word("picker-native-request-failed"));
        }
    }

    /// A command the palette or Return asked for, run as its key would.
    fn run_effect_command(self: &Rc<Self>, action: PickerActionId) {
        use PickerActionId::*;
        match action {
            CopyOnlineResult => self.copy_online_result(),
            Settings => {
                if let Some(app) = gio::Application::default() {
                    app.activate_action("settings", None);
                }
            }
            Page => self.pending.borrow_mut().push_front(Input::Command(Page)),
            Format | WhyFormat => {
                if self.format.button.is_sensitive() {
                    self.format.popup();
                    if action == WhyFormat {
                        self.pending.borrow_mut().push_front(Input::WhyFormat);
                    }
                }
            }
            Reload => self.pending.borrow_mut().push_front(Input::Reload),
            _ => self.run_command(action),
        }
    }

    fn review_addition(self: &Rc<Self>, review: &PickerAdditionReview, save_on_return: bool) {
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        if self.reviewing_addition.replace(true) {
            return;
        }
        let attachment = review
            .attachment
            .as_ref()
            .map(|name| format!("{} · {name}", review.attachment_label));
        // A path is too long for a heading, so the file's name stands there.
        let path = std::path::Path::new(&review.target);
        let name = path.file_name().map(|name| name.to_string_lossy());
        let body: Vec<_> = [Some(review.target.clone()), attachment]
            .into_iter()
            .flatten()
            .collect();
        let dialog = adw::AlertDialog::new(Some(name.as_deref().unwrap_or(&review.target)), Some(&body.join("\n")));
        let text = gtk::Label::builder()
            .label(review.contents.trim())
            .selectable(true)
            .wrap(true)
            .xalign(0.0)
            .css_classes(["monospace"])
            .build();
        let contents = gtk::ScrolledWindow::builder()
            .min_content_height(96)
            .max_content_height(240)
            .propagate_natural_height(true)
            .child(&text)
            .build();
        dialog.set_extra_child(Some(&contents));
        dialog.add_responses(&[("cancel", &review.cancel_label), ("save", &review.save_label)]);
        dialog.set_close_response("cancel");
        if save_on_return {
            dialog.set_default_response(Some("save"));
            dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        }
        let confirm = review.confirm.clone();
        let picker = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            if let Some(picker) = picker.upgrade() {
                picker.reviewing_addition.set(false);
                let intent = if response == "save" {
                    PickerIntent::ConfirmLookup {
                        confirm: confirm.clone(),
                    }
                } else {
                    PickerIntent::CancelLookupPreview
                };
                picker.enqueue(Input::Edit(intent));
            }
        });
        dialog.present(Some(&window));
    }

    /// A notice's fix, when it names a command this picker runs, and Dismiss when the engine allows it.
    fn show_notice_controls(&self, notice: Option<&PickerNotice>) {
        let fix = notice
            .filter(|notice| notice.assistant_output.is_some() || notice.command.is_some())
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
            notice.dismissible
                && (notice.prompt.is_some()
                    || notice.assistant_output.is_some()
                    || matches!(notice.kind, PickerNoticeKind::OnlineResult))
        });
        self.notice_dismiss.set_visible(dismissible);
        self.notice.replace(notice.cloned());
    }

    fn cancel_notice_timer(&self) {
        if let Some(timer) = self.notice_timer.take() {
            timer.remove();
        }
    }

    fn schedule_notice_refresh(self: &Rc<Self>, notice: Option<&PickerNotice>) {
        self.cancel_notice_timer();
        if let Some(ms) = notice.and_then(|notice| notice.remaining_ms)
            && self
                .status
                .root()
                .and_downcast::<gtk::Window>()
                .is_some_and(|window| window.is_visible())
        {
            let picker = Rc::downgrade(self);
            let timer = glib::timeout_add_local_once(Duration::from_millis(u64::from(ms).max(1)), move || {
                if let Some(picker) = picker.upgrade() {
                    picker.notice_timer.take();
                    picker.enqueue(Input::Edit(PickerIntent::RefreshNotice {}));
                }
            });
            self.notice_timer.replace(Some(timer));
        }
        self.notice_interaction();
    }

    fn notice_interaction(self: &Rc<Self>) {
        let previous = self.notice_paused.get();
        let hovered = self.notice_hovered.get() || self.notice_focused.get();
        let paused = self
            .notice
            .borrow()
            .as_ref()
            .filter(|_| hovered)
            .filter(|notice| notice.remaining_ms.is_some() || previous == Some(notice.id))
            .map(|notice| notice.id);
        if self.notice_paused.replace(paused) != paused {
            let mut pending = self.pending.borrow_mut();
            for (id, paused) in previous
                .map(|id| (id, false))
                .into_iter()
                .chain(paused.map(|id| (id, true)))
            {
                pending.push_back(Input::Edit(PickerIntent::NoticeInteraction { id, paused }));
            }
            drop(pending);
            self.next();
        }
    }

    fn answer_notice(self: &Rc<Self>) {
        let Some(notice) = self.notice.borrow().clone() else {
            return;
        };
        if let Some(output) = notice.assistant_output {
            self.review_assistant_output(output, notice.action_label);
            return;
        }
        if let Some(prompt) = notice.prompt {
            self.enqueue(Input::Edit(PickerIntent::NoticeFeedback {
                opening: notice.opening,
                prompt,
                feedback: NoticeFeedback::Answered,
            }));
        }
        match notice.command {
            // Answered above; running it again would answer twice.
            Some(PickerActionId::RespondToNotice) | None => {}
            // Settings is the app's, not the picker's.
            Some(PickerActionId::Settings) => self.run_effect_command(PickerActionId::Settings),
            Some(command) => self.run_command(command),
        }
        self.search.grab_focus_without_selecting();
    }

    fn stays_on_click_away(&self, picker: &adw::ApplicationWindow) -> bool {
        self.stay_rules.borrow().iter().any(|rule| match rule {
            PickerStayRule::KeepOpen => self.keep_open.get(),
            PickerStayRule::ReviewingAddition => self.reviewing_addition.get(),
            PickerStayRule::ReadingScreen => self.reading_screen.get(),
            PickerStayRule::ChooserOpen => self.outside.get() > 0,
            // Adwaita can present a dialog in its own transient window.
            // Wayland deactivates the picker before the modal gets focus.
            PickerStayRule::OwnWindowActive => gtk::Window::list_toplevels()
                .iter()
                .filter_map(|widget| widget.downcast_ref::<gtk::Window>())
                .any(|window| {
                    window.is_visible()
                        && (window.is_active()
                            || (window.is_modal() && window.transient_for().as_ref() == Some(picker.upcast_ref())))
                }),
        })
    }

    fn reopen_pinned(self: &Rc<Self>) {
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        // Map without requesting activation or recapturing the writing app.
        if let Some(surface) = window.surface().and_downcast::<gdk4_x11::X11Surface>() {
            surface.set_user_time(0);
        }
        window.set_visible(true);
        self.enqueue(Input::Edit(PickerIntent::RefreshNotice {}));
    }

    fn dismiss_notice(self: &Rc<Self>) {
        let Some(notice) = self.notice.borrow().clone() else {
            return;
        };
        if let Some(output) = notice.assistant_output {
            self.enqueue(Input::Edit(PickerIntent::AssistantOutput {
                id: output.id,
                decision: ibis_core::contract::picker::PickerOutputDecision::Reject,
                file: None,
            }));
        } else if matches!(notice.kind, PickerNoticeKind::OnlineResult) {
            self.enqueue(Input::Edit(PickerIntent::DismissOnlineResult));
        } else if let Some(prompt) = notice.prompt {
            self.enqueue(Input::Edit(PickerIntent::NoticeFeedback {
                opening: notice.opening,
                prompt,
                feedback: NoticeFeedback::Dismissed,
            }));
        }
        self.search.grab_focus_without_selecting();
    }

    fn review_assistant_output(
        self: &Rc<Self>,
        output: ibis_core::contract::picker::PickerAssistantOutput,
        label: Option<String>,
    ) {
        use ibis_core::contract::picker::{PickerOutputDecision, PickerOutputKind};
        if output.kind == PickerOutputKind::Insert {
            self.enqueue(Input::Edit(PickerIntent::AssistantOutput {
                id: output.id,
                decision: PickerOutputDecision::Review,
                file: None,
            }));
            return;
        }
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let save = gtk::FileDialog::builder()
            .modal(true)
            .title(label.unwrap_or_default())
            .initial_name("references.zip")
            .build();
        let picker = Rc::downgrade(self);
        let outside = Outside::new(self);
        save.save(Some(&window), gio::Cancellable::NONE, move |response| {
            drop(outside);
            if let Some(picker) = picker.upgrade()
                && let Some(file) = response
                    .ok()
                    .and_then(|file| file.path())
                    .and_then(|path| path.into_os_string().into_string().ok())
            {
                picker.enqueue(Input::Edit(PickerIntent::AssistantOutput {
                    id: output.id,
                    decision: PickerOutputDecision::Review,
                    file: Some(file),
                }));
            }
        });
    }

    /// Run one engine command chosen from Actions, as its key would.
    /// A menu that is open stays as it is until one of its commands changes.
    fn show_citation_menu(self: &Rc<Self>, actions: &[PickerAction]) {
        let offered: Vec<_> = actions
            .iter()
            .filter(|action| action.citation_menu && action.enabled)
            .collect();
        let commands: Vec<_> = offered
            .iter()
            .map(|action| (action.id, action.label.clone(), action.checked))
            .collect();
        if *self.citation_commands.borrow() == commands {
            return;
        }
        self.citation_commands.replace(commands);
        self.citation_menu.remove_all();
        let group = gio::SimpleActionGroup::new();
        for action in &offered {
            let name = format!("{:?}", action.id).to_lowercase();
            let run = match action.checked {
                Some(on) => gio::SimpleAction::new_stateful(&name, None, &on.to_variant()),
                None => gio::SimpleAction::new(&name, None),
            };
            let id = action.id;
            run.connect_activate(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_, _| picker.run_command(id)
            ));
            group.add_action(&run);
            let entry = gio::MenuItem::new(Some(&action.label), Some(&format!("citation.{name}")));
            if let Some(accel) = action.keys.first().and_then(keys::accelerator) {
                entry.set_attribute_value("accel", Some(&accel.to_variant()));
            }
            self.citation_menu.append_item(&entry);
        }
        self.citation_options.insert_action_group("citation", Some(&group));
        self.citation_options.set_visible(!offered.is_empty());
    }

    fn run_command(self: &Rc<Self>, command: PickerActionId) {
        use PickerActionId::*;
        match command {
            CopyOnlineResult => self.enqueue(Input::CopyOnlineResult),
            Peek => self.toggle_peek(),
            // Opens or folds the citation, as clicking its shelf does.
            CitationDetails => {
                if self.details_button.is_visible() {
                    self.citation_clicked();
                }
            }
            // The same key folds the chooser away again, as its button does.
            Format => {
                if !self.format.dismiss() {
                    self.format.popup();
                }
            }
            WhyFormat | Settings => self.run_effect_command(command),
            Practice => self.enqueue(Input::StartPractice),
            ClearSearch => self.clear_search(),
            Library | ChooseLibrary => self.open_chooser(false),
            // Choosing the file again grants access through the document portal.
            AllowFileAccess => self.open_file_chooser(self.library_file.borrow().as_deref()),
            LocateLibrary => self.open_chooser(true),
            SearchFromScreen => self.search_from_screen(),
            OpenSource => self.open_source(self.library_file.borrow().as_deref()),
            Reload => self.enqueue(Input::Reload),
            LargerText => self.step_text_size(1),
            SmallerText => self.step_text_size(-1),
            ResetTextSize => self.save_text_size(TextSize::Default),
            RowMenu => {
                // A keyboard request follows any queued navigation. Commands
                // must restore the same underlying reference before opening.
                let target = if self.palette.borrow().is_some() {
                    let target = self.row_menu_target.borrow().clone();
                    self.enqueue(Input::Edit(PickerIntent::ClosePalette));
                    target
                } else {
                    None
                };
                self.enqueue(Input::ShowRowMenu(target));
            }
            OpenIbisWindow => {
                let _ = self.search.activate_action("app.ibis-window", None);
            }
            KeyboardHelp => {
                let _ = self.search.activate_action("app.shortcuts", None);
            }
            AllowPaste => {
                if let Some(window) = self.search.root().and_downcast::<gtk::Window>() {
                    self.allow_paste(&window);
                }
            }
            ShareReferences => {
                self.share
                    .replace(self.entries.borrow().iter().map(|entry| entry.row.id.clone()).collect());
                let _ = self.search.activate_action("app.ibis-window", None);
            }
            DismissNotice => self.dismiss_notice(),
            // The notice's own answer, such as Restart to Update, only while that notice shows.
            RespondToNotice => {
                if self
                    .notice
                    .borrow()
                    .as_ref()
                    .is_some_and(|notice| notice.command == Some(RespondToNotice))
                {
                    self.answer_notice();
                }
            }
            CitedSinceOpening => {
                let _ = self.search.activate_action("app.cited-since-opening", None);
            }
            // With nothing typed, the Ibis window's Paste to Add; otherwise the typed text is looked up.
            AddReference => {
                let text = self.search.text().trim().to_owned();
                if text.is_empty() {
                    let _ = self.search.activate_action("app.add-reference", None);
                } else {
                    self.enqueue(Input::Edit(PickerIntent::LookupText { text }));
                }
            }
            Actions => self.toggle_commands(false),
            FocusFooter => {
                if !self.copy.is_mapped() || !self.copy.grab_focus() {
                    self.commands.grab_focus();
                }
            }
            ResetPosition => {
                // A fresh native surface asks the compositor to apply its initial
                // placement again. Keep the GTK tree, draft and delivery target.
                if let Some(window) = self.search.root().and_downcast::<gtk::Window>() {
                    window.set_visible(false);
                    gtk::prelude::WidgetExt::unrealize(&window);
                    window.present();
                    self.search.grab_focus_without_selecting();
                }
            }
            // The engine never offers desktop Word automation on Linux.
            WordBibliography | WordRefresh | WordRestyle => self.set_status(&word("settings-word-missing")),
            VerifyCitations => {
                self.cancel_speech();
                verification::show(&self.search, self.file.borrow().clone());
            }
            _ => {
                let variant = self
                    .row_actions
                    .borrow()
                    .iter()
                    .find(|action| action.id == command)
                    .and_then(|action| action.deliver);
                match variant {
                    Some(variant) => self.submit(None, variant),
                    None => self.enqueue(Input::Command(command)),
                }
            }
        }
    }

    fn update_search_tools(&self) {
        let typed = !self.search.text().is_empty();
        let clear = word("picker-clear-search");
        self.search.set_icon_from_icon_name(
            gtk::EntryIconPosition::Secondary,
            typed.then_some("edit-clear-symbolic"),
        );
        self.search
            .set_icon_tooltip_text(gtk::EntryIconPosition::Secondary, typed.then_some(&clear));
        let empty = !typed
            && self.search.get_visible()
            && !self.format.is_open()
            && !self.practice.get()
            && self.palette.borrow().is_none();
        let actions = self.row_actions.borrow();
        self.clipboard_tool
            .set_visible(empty && self.editor.borrow().is_none() && self.search.is_sensitive());
        for (id, tool) in &self.search_tools {
            let action = actions.iter().find(|action| action.id == *id && action.enabled);
            tool.set_visible(empty && action.is_some());
            if let Some(action) = action {
                tool.set_tooltip_text(Some(&action.description));
                tool.update_property(&[gtk::accessible::Property::Label(&action.accessible_name)]);
            }
        }
    }

    /// Search for the lines Tesseract reads from the selected screen area.
    fn search_from_screen(self: &Rc<Self>) {
        if self.reading_screen.replace(true) {
            return;
        }
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            self.reading_screen.set(false);
            return;
        };
        let Some(app) = window.application() else {
            self.reading_screen.set(false);
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            async move {
                let read = screen_text::read(&window, &app, catalogue::language().tag()).await;
                picker.reading_screen.set(false);
                window.present();
                picker.search.grab_focus_without_selecting();
                let problem = match read {
                    Ok(lines) => {
                        picker.enqueue(Input::Edit(PickerIntent::ScreenText { lines }));
                        return;
                    }
                    Err(screen_text::Failure::Cancelled) => return,
                    Err(screen_text::Failure::NoCapture) => "picker-native-screen-capture-unavailable",
                    Err(screen_text::Failure::NoReader) => "picker-native-screen-reader-missing",
                };
                picker.set_status(&word(problem));
            }
        ));
    }

    /// Choose a library file. Locating a missing one starts in its old folder.
    fn open_chooser(self: &Rc<Self>, locate: bool) {
        if !locate {
            // Ask what is here now, then offer the engine's choices; the reply opens the sheet.
            self.offering_sources.set(true);
            self.enqueue(Input::Discover);
            return;
        }
        self.open_file_chooser(self.library_file.borrow().as_deref());
    }

    /// The engine's Choose Library sheet, over the picker or Settings.
    fn offer_sources(self: &Rc<Self>, sheet: &ibis_core::contract::settings::SettingsLibrarySources) {
        use ibis_core::contract::settings::SettingsLibrarySourceId as Id;
        use settings::{LibraryChoice, LibraryWay};
        let Some(window) = self.chooser_window() else {
            return;
        };
        let new_file = sheet.new_file.clone();
        settings::offer_sources(
            &window,
            sheet,
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |way| match way {
                    LibraryWay::Folder => picker.ask_for_library(LibraryChoice::File, |window, answer| {
                        settings::choose_folder(window, answer)
                    }),
                    LibraryWay::Source(Id::File) => picker.open_file_chooser(None),
                    LibraryWay::Source(Id::NewFile) => picker.start_library(&new_file),
                    LibraryWay::Source(Id::Zotero) => picker.choose_library_source(LibraryChoice::Zotero),
                    LibraryWay::Source(Id::PreviousZotero) => {
                        picker.choose_library_source(LibraryChoice::PreviousZotero)
                    }
                    LibraryWay::Source(Id::ZoteroWeb) => picker.choose_library_source(LibraryChoice::ZoteroWeb),
                }
            ),
        );
    }

    fn accept_files(self: &Rc<Self>, window: &adw::ApplicationWindow) {
        use ibis_core::contract::system_actions::{DropPlace, DroppedFiles};
        let (place, used) = (Rc::downgrade(self), Rc::downgrade(self));
        drops::accept(
            window,
            move || {
                let picker = place.upgrade()?;
                (!picker.practice.get() && !picker.editor_delivering.get())
                    .then(|| (DropPlace::Picker, picker.presentation.get()))
            },
            move |opening, answer| {
                // Escape while the engine reads the files leaves them alone, also
                // once the picker is open again.
                let Some(picker) =
                    (used.upgrade()).filter(|picker| picker.search.is_mapped() && picker.presentation.get() == opening)
                else {
                    return;
                };
                match answer {
                    Ok(DroppedFiles::OpenLibrary { path }) => picker.choose_source(path),
                    Ok(DroppedFiles::LookUpPdf { path }) => {
                        picker.enqueue(Input::Edit(PickerIntent::LookupPdf { path }));
                    }
                    Ok(DroppedFiles::OpenDocument { path }) => {
                        let _ = picker
                            .search
                            .activate_action("app.open-document", Some(&path.to_variant()));
                    }
                    Ok(DroppedFiles::Refused { text }) => picker.set_status(&text),
                    Ok(DroppedFiles::Import { .. }) | Err(_) => {
                        picker.set_status(&word("picker-native-request-failed"));
                    }
                }
            },
        );
    }

    fn open_file_chooser(self: &Rc<Self>, file: Option<&str>) {
        let folder = file
            .and_then(|file| std::path::Path::new(file).parent().map(gio::File::for_path))
            .filter(|folder| folder.query_exists(gio::Cancellable::NONE));
        self.ask_for_library(settings::LibraryChoice::File, |window, answer| {
            settings::choose_file(window, &self.library_extensions.borrow(), folder.as_ref(), answer)
        });
    }

    /// A new, empty `.bib` where the person says. The engine writes it and chooses it.
    fn start_library(self: &Rc<Self>, name: &str) {
        self.ask_for_library(settings::LibraryChoice::New, |window, answer| {
            settings::start_file(window, name, answer)
        });
    }

    /// Opens a file dialog where a library is being chosen, and uses what was chosen in it.
    fn ask_for_library(
        self: &Rc<Self>,
        library: fn(String) -> settings::LibraryChoice,
        ask: impl FnOnce(&gtk::Window, Box<dyn FnOnce(settings::FileChoice)>),
    ) {
        let Some(window) = self.chooser_window() else {
            return;
        };
        let outside = Outside::new(self);
        let answer = glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |choice| {
                drop(outside);
                match choice {
                    settings::FileChoice::Selected(path) => picker.choose_library_source(library(path)),
                    settings::FileChoice::Unavailable => {
                        picker.show_library_problem(&word("picker-native-request-failed"))
                    }
                    settings::FileChoice::Dismissed => {
                        picker.choose_library.grab_focus();
                    }
                }
            }
        );
        ask(&window, Box::new(answer));
    }

    /// Open the library file in its own app, or Zotero when the library is Zotero's.
    fn open_source(&self, file: Option<&str>) {
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        if let Some(file) = file {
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

    /// Only a change of preset should reset a manual resize.
    fn fit_frame(&self) {
        let Some(window) = self.search.root().and_downcast::<adw::ApplicationWindow>() else {
            return;
        };
        let preset = self.screen_size.get().unwrap_or_else(|| self.picker_size.get());
        let frame =
            ibis_engine::picker::layout::picker_frame(ibis_engine::settings::declaration::Platform::Linux, preset);
        // A preference is an opening size. Let the compositor constrain it
        // and preserve a manual resize while the results change.
        let size = (frame.width as i32, frame.height as i32);
        if self.frame.replace(Some(size)) != Some(size) {
            window.set_default_size(size.0, size.1);
        }
    }

    fn apply_picker_preferences(&self, size: PickerSize, icon: SearchIcon, double_click_sends: bool) {
        self.picker_size.set(size);
        self.double_click_sends.set(double_click_sends);
        self.search_icon.set(icon);
        self.update_search_icon();
    }

    /// Appearance, accent, row density and text size, as Settings saves them.
    fn apply_look(self: &Rc<Self>, appearance: Appearance, accent: Accent, density: Density, size: TextSize) {
        adw::StyleManager::default().set_color_scheme(match appearance {
            Appearance::System => adw::ColorScheme::Default,
            Appearance::Light => adw::ColorScheme::ForceLight,
            Appearance::Dark => adw::ColorScheme::ForceDark,
        });
        icons::use_accent(accent == Accent::Ibis);
        self.text_size.set(size);
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        apply_result_style(&self.results, &window, density, size);
        self.fit_frame();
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

    fn preview_client(self: &Rc<Self>) -> preview_client::Client {
        let id = self.process.borrow().as_ref().map(Process::id);
        let picker = Rc::downgrade(self);
        preview_client::Client::new(id, move |method, params| {
            let picker = picker.clone();
            Box::pin(async move {
                let picker = picker
                    .upgrade()
                    .filter(|picker| !picker.closed.get())
                    .ok_or(io::ErrorKind::BrokenPipe)?;
                let (answer, reply) = tokio::sync::oneshot::channel();
                picker.enqueue(Input::PreviewTurn(
                    id.ok_or(io::ErrorKind::BrokenPipe)?,
                    method,
                    params,
                    answer,
                ));
                drop(picker);
                reply.await.map_err(|_| io::ErrorKind::BrokenPipe)?
            })
        })
    }

    fn open_preview(self: &Rc<Self>, item: &ItemRef, location: preview_window::Location) {
        let Some(app) = self
            .search
            .root()
            .and_downcast::<gtk::Window>()
            .and_then(|window| window.application())
            .and_downcast::<adw::Application>()
        else {
            return;
        };
        let picker = Rc::downgrade(self);
        preview_window::open(
            &app,
            self.preview_client(),
            preview_client::item_target(item),
            self.library_file.borrow().clone(),
            location,
            move || {
                if let Some(picker) = picker.upgrade() {
                    picker.enqueue(Input::Edit(PickerIntent::Preview));
                }
            },
        );
    }

    fn toggle_peek(self: &Rc<Self>) {
        if !self.close_peek() && self.peek_target.borrow().is_some() {
            self.peek_enabled.set(true);
            self.show_peek();
        }
    }

    fn close_peek(&self) -> bool {
        self.peek_enabled.set(false);
        self.hide_peek()
    }

    fn hide_peek(&self) -> bool {
        if self.peek.take().is_none() {
            return false;
        }
        self.peek_section.take();
        self.peek_revision.set(None);
        self.peek_pane.set_visible(false);
        self.peek_pane.set_child(gtk::Widget::NONE);
        self.fit_frame();
        true
    }

    fn show_peek(self: &Rc<Self>) {
        if self.format.is_open() || self.details_open.borrow().is_some() {
            self.hide_peek();
            return;
        }
        let Some(row) = self.peek_target.borrow().clone() else {
            self.hide_peek();
            return;
        };
        let revision = self.revision.get();
        if self.peek.borrow().as_ref() == Some(&row.id) && self.peek_revision.get() == Some(revision) {
            return;
        }
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_RELATED)
            .margin_top(design::GAP_GROUP)
            .margin_bottom(design::GAP_GROUP)
            .margin_start(design::GAP_GROUP)
            .margin_end(design::GAP_GROUP)
            .build();
        let line = |text: &str, classes: &[&str]| {
            gtk::Label::builder()
                .label(text)
                .wrap(true)
                .wrap_mode(pango::WrapMode::WordChar)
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
        let preview = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
        card.append(&preview);
        let section = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
        card.append(&section);
        card.update_property(&[gtk::accessible::Property::Label(&row.title)]);
        let id = row.id.clone();
        self.peek_section.replace(Some(section));
        self.peek_revision.set(Some(self.revision.get()));
        self.peek.replace(Some(id.clone()));
        self.peek_pane.set_child(Some(&card));
        self.peek_pane.vadjustment().set_value(0.0);
        self.peek_pane.set_visible(true);
        self.fit_frame();
        self.enqueue(Input::Peek(id.clone(), self.revision.get()));
        let expand = Rc::downgrade(self);
        let update = expand.clone();
        preview_window::peek(
            &preview,
            self.preview_client(),
            preview_client::item_target(&id),
            self.library_file.borrow().clone(),
            revision,
            Rc::new(move |location| {
                if let Some(picker) = expand.upgrade().filter(|picker| picker.revision.get() == revision) {
                    picker.open_preview(&id, location);
                }
            }),
            Rc::new(move || {
                if let Some(picker) = update.upgrade() {
                    picker.enqueue(Input::Edit(PickerIntent::Preview));
                }
            }),
        );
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
                .wrap_mode(pango::WrapMode::WordChar)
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
                    .wrap_mode(pango::WrapMode::WordChar)
                    .xalign(0.0)
                    .max_width_chars(36)
                    .css_classes(["caption", "dim-label"])
                    .build(),
            );
        }
    }

    fn citation_clicked(self: &Rc<Self>) {
        // The shelf is a disclosure: a second click folds the references away again.
        if self.close_details() {
            return;
        }
        let shelf = self.shelf.borrow().clone();
        match shelf {
            Some(PickerShelf::Edit { target }) => self.enqueue(Input::EditReference(target)),
            Some(PickerShelf::References {}) => self.show_references(0),
            None => {}
        }
    }

    /// The citation's references under the raised shelf. Already open, the list is rebuilt in place, so a
    /// move or removal shows at once and the shelf stays where it is.
    fn show_references(self: &Rc<Self>, selection: usize) {
        let entries = self.entries.borrow();
        if entries.is_empty() {
            drop(entries);
            self.close_details();
            return;
        }
        let list = details::references(
            &entries,
            self.repeat_reference.borrow().as_deref(),
            self.show_item_type.get(),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |target| picker.enqueue(Input::EditReference(target))
            ),
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |intent| picker.enqueue(Input::Edit(intent))
            ),
        );
        self.details_selection.set(selection);
        drop(entries);
        let open = self.details_open.borrow().clone().and_downcast::<gtk::ScrolledWindow>();
        match open {
            Some(scroller) if self.references_shown.get() => scroller.set_child(Some(&list)),
            _ => self.open_details(&list),
        }
        self.references_shown.set(true);
        list.connect_row_selected(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, row| {
                if let Some(row) = row {
                    picker.details_selection.set(row.index() as usize);
                }
            }
        ));
        if let Some(row) = list.row_at_index(selection as i32) {
            list.select_row(Some(&row));
            row.grab_focus();
        }
    }

    fn close_details(&self) -> bool {
        let Some(child) = self.details_open.take() else {
            return false;
        };
        self.references_shown.set(false);
        self.details_item.take();
        self.update_footer();
        self.details_page.remove(&child);
        self.details_header.remove(&self.details_button);
        self.shelf_home.append(&self.details_button);
        self.result_stack.set_visible_child_name("results");
        self.shelf_chevron.set_icon_name(Some("pan-down-symbolic"));
        self.details_button
            .update_state(&[gtk::accessible::State::Expanded(Some(false))]);
        if !self.closed.get() && self.search.is_mapped() {
            self.search.grab_focus_without_selecting();
        }
        true
    }

    fn open_details(self: &Rc<Self>, child: &impl IsA<gtk::Widget>) {
        self.close_peek();
        self.close_details();
        self.references_shown.set(false);
        if !self.details_button.is_mapped() {
            return;
        }
        let scroller = gtk::ScrolledWindow::builder()
            .child(child)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .vexpand(true)
            .margin_start(crate::layout_tokens::PICKER_INSET as i32)
            .margin_end(crate::layout_tokens::PICKER_INSET as i32)
            .build();
        self.shelf_home.remove(&self.details_button);
        self.details_header.prepend(&self.details_button);
        self.details_page.append(&scroller);
        self.result_stack.set_visible_child_name("details");
        self.shelf_chevron.set_icon_name(Some("pan-up-symbolic"));
        // Screen readers hear the shelf as a disclosure, open or closed.
        self.details_button
            .update_state(&[gtk::accessible::State::Expanded(Some(true))]);
        self.details_open.replace(Some(scroller.upcast()));
        self.update_footer();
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
                move || picker.submit(None, DeliveryVariant::Primary)
            ),
        );
        if let Some(occurrence) = entry.edit_target.occurrence.filter(|_| entries.len() == 1) {
            let actions = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
            if let Some(label) = self.repeat_reference.borrow().as_deref() {
                let repeat = gtk::Button::with_label(label);
                repeat.connect_clicked(glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |_| {
                        picker.close_details();
                        picker.enqueue(Input::Edit(PickerIntent::Repeat { occurrence }));
                    }
                ));
                actions.append(&repeat);
            }
            let item = entry.row.id.clone();
            let remove = gtk::Button::with_label(&word("key-remove-from-citation"));
            remove.connect_clicked(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| {
                    picker.close_details();
                    picker.enqueue(Input::Edit(PickerIntent::Remove {
                        item: item.clone(),
                        occurrence: Some(occurrence),
                    }));
                }
            ));
            actions.append(&remove);
            editor.append(&actions);
        }
        self.open_details(&editor);
        self.details_item.replace(Some(entry.row.id.clone()));
        locator.grab_focus();
        locator.set_position(-1);
    }

    fn copy_online_result(&self) {
        if let Some(text) = self.online_result.borrow().as_deref() {
            self.search.clipboard().set_text(text);
        }
    }

    fn cancel_speech(&self) -> Option<(String, PickerResultAnnouncement)> {
        let pending = self.pending_speech.take()?;
        pending.timer.remove();
        Some((pending.query, pending.results))
    }

    fn announce_change(self: &Rc<Self>, query: &str, change: PickerAnnouncement) {
        let pending = self
            .cancel_speech()
            .filter(|(old, _)| old == query)
            .map(|(_, results)| results);
        let results = match (change.results, pending) {
            (Some(mut next), Some(old)) if next.keep_count && old.count.is_some() => {
                next.count = old.count;
                next.delay_ms = old.delay_ms;
                Some(next)
            }
            (next, old) => next.or(old),
        };
        let mut parts = change.citation;
        parts.extend(change.notice);
        parts.extend(change.hint);
        let results =
            results.filter(|r| (r.count.is_some() || r.selection.is_some()) && self.format.reference_query() == query);
        if !parts.is_empty() {
            self.speak(parts, results);
        } else if let Some(results) = results {
            let picker = Rc::downgrade(self);
            let timer = glib::timeout_add_local_once(Duration::from_millis(results.delay_ms.into()), move || {
                if let Some(picker) = picker.upgrade()
                    && let Some(pending) = picker.pending_speech.take()
                    && pending.query == picker.format.reference_query()
                {
                    picker.speak(Vec::new(), Some(pending.results));
                }
            });
            self.pending_speech.replace(Some(PendingSpeech {
                query: query.to_owned(),
                results,
                timer,
            }));
        }
    }

    fn speak(&self, mut parts: Vec<String>, results: Option<PickerResultAnnouncement>) {
        if let Some(results) = results {
            parts.extend(results.count);
            parts.extend(results.selection);
        }
        if self.search.is_mapped()
            && !self.row_menu_open.get()
            && self
                .search
                .root()
                .and_downcast::<adw::ApplicationWindow>()
                .is_some_and(|window| window.is_active() && window.visible_dialog().is_none())
        {
            self.search
                .announce(&parts.join("\n"), gtk::AccessibleAnnouncementPriority::Medium);
        }
    }

    /// The app takes the citation itself and is slow to: say what the picker waits for.
    fn say_waiting(self: &Rc<Self>, words: String) {
        let picker = Rc::downgrade(self);
        let (presentation, input) = (self.presentation.get(), self.input_revision.get());
        glib::timeout_add_local_once(Duration::from_millis(500), move || {
            if let Some(picker) = picker.upgrade()
                && picker
                    .stream
                    .take()
                    .map(|stream| picker.stream.set(Some(stream)))
                    .is_none()
                && picker.presentation.get() == presentation
                && picker.input_revision.get() == input
            {
                picker.set_status(&words);
                picker
                    .search
                    .announce(&words, gtk::AccessibleAnnouncementPriority::Medium);
            }
        });
    }

    fn set_status(&self, text: &str) {
        if self.status.text() != text {
            self.status.set_text(text);
        }
        self.status.set_visible(!text.is_empty());
    }

    fn disconnected(self: &Rc<Self>) {
        self.offering_sources.set(false);
        self.cancel_return();
        self.cancel_notice_timer();
        self.cancel_speech();
        self.notice_paused.take();
        self.show_notice_controls(None);
        if let Some(first_open) = self.first_open.take() {
            first_open(false);
        }
        drop(self.stream.take());
        if let Some(process) = self.process.take() {
            process.close();
        }
        self.pending.borrow_mut().clear();
        self.close_peek();
        self.peek_target.take();
        self.row_menu_target.take();
        self.shelf.take();
        self.ticket.take();
        self.palette.take();
        self.online_result.take();
        self.preview.set_text("");
        self.empty_card.set_visible(false);
        self.empty_title.set_visible(false);
        self.empty_detail.set_visible(false);
        for button in &self.empty_others {
            button.set_visible(false);
        }
        self.hint.set_text("");
        self.hint.set_visible(false);
        self.submit_keys.borrow_mut().clear();
        self.action_keys.borrow_mut().clear();
        self.show_citation_menu(&[]);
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

/// On popup GTK relates each item to a presentation-only label. AT-SPI
/// cannot read that target, and the relation takes precedence over Label.
fn name_menu_items(widget: &gtk::Widget) {
    let mut children = std::iter::successors(widget.first_child(), |child| child.next_sibling());
    if widget.accessible_role() == gtk::AccessibleRole::MenuItem {
        if let Some(label) = children.find_map(|child| child.downcast::<gtk::Label>().ok()) {
            widget.reset_relation(gtk::AccessibleRelation::LabelledBy);
            widget.update_property(&[gtk::accessible::Property::Label(&label.text())]);
        }
    } else {
        for child in children {
            name_menu_items(&child);
        }
    }
}

type SectionHead = (usize, PickerSectionKind, Option<String>);

fn section_rows(sections: Vec<PickerSection>) -> (Vec<Row>, Vec<SectionHead>) {
    let mut rows = Vec::new();
    let mut heads = Vec::new();
    for section in sections.into_iter().filter(|section| !section.rows.is_empty()) {
        // The engine says which sections stand under a heading.
        if section.heading {
            heads.push((rows.len(), section.kind, section.title));
        }
        rows.extend(section.rows);
    }
    (rows, heads)
}

fn section_header(kind: PickerSectionKind, title: Option<&str>, palette: bool) -> gtk::Label {
    // The engine names a command group; otherwise the palette lists actions, not matches.
    let label = match kind {
        _ if title.is_some() => title.unwrap_or_default().to_owned(),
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

fn command_row(row: &Row, actions: &[PickerAction]) -> gtk::ListBoxRow {
    let line = gtk::Box::builder()
        .spacing(design::GAP_GROUP)
        .margin_start(design::GAP_GROUP)
        .margin_end(design::GAP_GROUP)
        .build();
    if let Some(action) = actions.iter().find(|a| Some(a.id) == row.command) {
        let icon = gtk::Image::from_icon_name(if action.checked == Some(true) {
            "object-select-symbolic"
        } else {
            &action.symbol
        });
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        line.append(&icon);
    }
    line.append(
        &gtk::Label::builder()
            .label(&row.title)
            .xalign(0.0)
            .hexpand(true)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .build(),
    );
    // Refusals come back as both row metadata and the palette's reads_as.
    // Only a shortcut belongs beside the title or in the accessible row name.
    let shortcut = row.bylines.first().and_then(|text| Binding::parse(text));
    let detail = if let Some(key) = &shortcut {
        let key = keys::shown(&key.chord());
        line.append(
            &gtk::Label::builder()
                .label(&key)
                .css_classes(["dim-label", "caption"])
                .build(),
        );
        key
    } else {
        String::new()
    };
    let view = gtk::ListBoxRow::builder().focusable(false).child(&line).build();
    let label = joined([row.title.as_str(), detail.as_str()], " ");
    view.update_property(&[gtk::accessible::Property::Label(&label)]);
    view
}

fn joined<const N: usize>(parts: [&str; N], separator: &str) -> String {
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

fn apply_result_style(results: &gtk::ListBox, window: &impl IsA<gtk::Widget>, density: Density, size: TextSize) {
    if density == Density::Comfortable {
        results.add_css_class("ibis-comfortable");
    } else {
        results.remove_css_class("ibis-comfortable");
    }
    let class = match size {
        TextSize::Smaller => Some("ibis-text-smaller"),
        TextSize::Default => None,
        TextSize::Larger => Some("ibis-text-larger"),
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
}

fn reference_row(row: &Row, note: Option<&str>, icon: Option<&str>, added: bool) -> (gtk::ListBoxRow, gtk::Box) {
    let date = row_date(row).unwrap_or_default();
    let note = note.unwrap_or_default();
    let spoken = joined([row.bylines.first().map_or("", String::as_str), date, note], " · ");
    let reasons = row.match_reasons.join(" · ");
    let label = |value: &str, classes: &[&str]| {
        gtk::Label::builder()
            .label(value)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .visible(!value.is_empty())
            .xalign(0.0)
            .css_classes(classes.to_vec())
            .build()
    };
    let text = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .valign(gtk::Align::Center)
        .hexpand(true)
        .build();
    text.append(&label(&row.title, &["ibis-row-title"]));
    text.append(&label(&spoken, &["dim-label", "ibis-row-byline"]));
    text.append(&label(&reasons, &["dim-label", "ibis-row-byline", "ibis-match-reason"]));
    text.set_accessible_role(gtk::AccessibleRole::Presentation);
    let trailing = gtk::Box::builder()
        .spacing(design::GAP_RELATED)
        .valign(gtk::Align::Center)
        .build();
    let content = gtk::Box::builder()
        .spacing(design::GAP_GROUP)
        .margin_start(design::GAP_GROUP)
        .margin_end(design::GAP_GROUP)
        .build();
    if let Some(icon) = icon {
        let icon = gtk::Image::from_icon_name(icon);
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        icon.add_css_class("dim-label");
        content.append(&icon);
    }
    content.append(&text);
    content.append(&trailing);
    let number = gtk::Label::builder()
        .halign(gtk::Align::End)
        .valign(gtk::Align::Center)
        .margin_end(design::GAP_GROUP)
        .visible(false)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .css_classes(["ibis-keycap", "numeric"])
        .build();
    let overlay = gtk::Overlay::builder().child(&content).build();
    overlay.add_overlay(&number);
    let view = gtk::ListBoxRow::builder().child(&overlay).build();
    let cited = word("picker-native-cited");
    let name = joined(
        [row.title.as_str(), &spoken, &reasons, if added { &cited } else { "" }],
        " ",
    );
    view.update_property(&[gtk::accessible::Property::Label(&name)]);
    let tooltip = joined(
        [
            row.title.as_str(),
            &row.full_byline,
            &reasons,
            row.citation_key.as_deref().unwrap_or_default(),
        ],
        "
",
    );
    view.set_tooltip_text(Some(&tooltip));
    (view, trailing)
}

fn row_action(icon: &str, label: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(label)
        .focus_on_click(false)
        .css_classes(["flat"])
        .build();
    button.update_property(&[gtk::accessible::Property::Label(label)]);
    button
}

/// Shows Alt+1 to 9 on `numbered`, in order, and hides every other row's keycap.
fn show_row_numbers(results: &gtk::ListBox, numbered: &[gtk::ListBoxRow]) {
    let keycap = |row: &gtk::ListBoxRow| {
        row.child()
            .and_downcast::<gtk::Overlay>()
            .and_then(|overlay| overlay.last_child())
            .and_downcast::<gtk::Label>()
    };
    for row in std::iter::successors(results.first_child(), |row| row.next_sibling())
        .filter_map(|row| row.downcast::<gtk::ListBoxRow>().ok())
    {
        let Some(label) = keycap(&row) else { continue };
        match numbered.iter().position(|shown| *shown == row) {
            Some(index) => {
                let digit = gdk::Key::from_name((index + 1).to_string()).unwrap_or(gdk::Key::_1);
                label.set_text(&gtk::accelerator_get_label(digit, gdk::ModifierType::ALT_MASK));
                label.set_visible(true);
            }
            None => label.set_visible(false),
        }
    }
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

/// Repeated works have distinct occurrences. If the selection was removed, focus
/// the row that took its place or the preceding row at the end of the list.
/// The desktop's title bar buttons without Minimize and Maximize.
fn only_close(layout: &str) -> &'static str {
    let left = layout.split(':').next().unwrap_or_default();
    if left.split(',').any(|button| button == "close") {
        "close:"
    } else {
        ":close"
    }
}

fn restored_selection(previous: &[PickerEntry], entries: &[PickerEntry], index: usize) -> usize {
    previous
        .get(index)
        .and_then(|entry| entry.edit_target.occurrence)
        .and_then(|id| {
            entries
                .iter()
                .position(|entry| entry.edit_target.occurrence == Some(id))
        })
        .unwrap_or_else(|| index.min(entries.len().saturating_sub(1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::citation::{DisplayNode, DisplayRun};

    #[test]
    fn the_launcher_keeps_close_on_the_side_the_desktop_chose() {
        assert_eq!(only_close("close,minimize,maximize:appmenu"), "close:");
        assert_eq!(only_close("appmenu:minimize,maximize,close"), ":close");
        assert_eq!(only_close(""), ":close");
    }

    #[test]
    fn preview_keeps_the_explicit_library_with_the_page() {
        let args = ["--file", "/tmp/invented.bib", "--page", "xiv"].map(std::ffi::OsString::from);
        let options = preview_options(&args).unwrap();
        assert_eq!(options.library.as_deref(), Some("/tmp/invented.bib"));
        assert_eq!(options.page.as_deref(), Some("xiv"));
        assert!(preview_options(&args[..3]).is_none());
    }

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
            "full_byline": format!("Imani Vale · {date}"),
            "bylines": ["Imani Vale"],
            "match_reasons": [],
        }))
        .unwrap()
    }

    #[test]
    fn details_follow_a_repeated_occurrence_through_reorder_and_removal() {
        let entry = |id| PickerEntry {
            row: invented_row("2024"),
            details: Default::default(),
            added: true,
            edit_target: PickerEditTarget {
                item: invented_row("2024").id,
                index: 0,
                revision: 1,
                occurrence: Some(id),
            },
            note: None,
            locator_kind: ibis_core::contract::LocatorTerm::Page,
        };
        let before = [entry(7), entry(9), entry(12)];
        let after = [entry(9), entry(7), entry(12)];
        assert_eq!(restored_selection(&before, &after, 1), 0);
        assert_eq!(restored_selection(&before, &after, 0), 1);
        assert_eq!(restored_selection(&after, &after[1..], 0), 0);
        assert_eq!(restored_selection(&after, &after[..2], 2), 1);
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn a_message_comes_and_goes_without_moving_the_search_or_the_citation() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.PickerFrame")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let PickerWindow { window, picker } = Picker::new_window(&app, None);
        picker.preview.set_text("(Vale 2025)");
        picker.details_button.set_visible(true);
        window.present();
        let places = || {
            let until = Instant::now() + Duration::from_millis(500);
            while Instant::now() < until {
                glib::MainContext::default().iteration(false);
            }
            [
                picker.search.upcast_ref::<gtk::Widget>(),
                picker.shelf_home.upcast_ref(),
            ]
            .map(|part| {
                let bounds = part.compute_bounds(&window).expect("a part of the window");
                (bounds.y(), bounds.height())
            })
        };
        let quiet = places();
        assert!(quiet[1].0 > quiet[0].0, "the citation is under the search");
        picker.set_status("One invented message");
        assert_eq!(places(), quiet);
        picker.set_status("");
        assert_eq!(places(), quiet);
        window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn picker_routes_commands_and_resets_its_surface_without_losing_search() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.PickerCommands")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let PickerWindow { window, picker } = Picker::new_window(&app, None);
        picker.search.set_text("lantern gardens");
        assert!(!picker.search.text().is_empty());

        picker.run_command(PickerActionId::ClearSearch);
        assert!(picker.search.text().is_empty());
        assert!(matches!(
            picker.pending.borrow().back(),
            Some(Input::Edit(PickerIntent::ClearSearch))
        ));

        // No stream is attached here. The engine owns Keep Open and the pin
        // follows its reply, so test the requests that actually leave GTK.
        picker.run_command(PickerActionId::KeepOpen);
        assert!(matches!(
            picker.pending.borrow().back(),
            Some(Input::Command(PickerActionId::KeepOpen))
        ));
        picker.run_command(PickerActionId::Actions);
        assert!(matches!(
            picker.pending.borrow().back(),
            Some(Input::Edit(PickerIntent::OpenPalette { target: None }))
        ));
        picker.run_command(PickerActionId::Library);
        assert!(matches!(picker.pending.borrow().back(), Some(Input::Discover)));
        picker.run_command(PickerActionId::QuickLookPdf);
        assert!(matches!(
            picker.pending.borrow().back(),
            Some(Input::Command(PickerActionId::QuickLookPdf))
        ));
        picker.search.set_text("lantern gardens");
        window.present();
        let surface = window.surface().unwrap();
        picker.run_command(PickerActionId::ResetPosition);
        assert_ne!(window.surface().unwrap(), surface);
        assert_eq!(picker.search.text(), "lantern gardens");
        window.close();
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
            edit_target: PickerEditTarget {
                item: invented_row("2024").id,
                index: 0,
                revision: 1,
                occurrence: Some(42),
            },
            note: None,
            locator_kind: ibis_core::contract::LocatorTerm::Page,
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
            let PickerIntent::Details { target, details, .. } = intent else {
                panic!("expected citation details")
            };
            assert_eq!(target, entry.edit_target);
            assert_eq!(target.item, item);
            assert_eq!(details.form, Some(expected));
        }
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn row_keeps_the_literal_date_in_its_byline_and_tooltip() {
        let date = "The first week of spring in the year the imaginary city opened its lantern gardens";
        let reference = invented_row(date);
        let (row, trailing) = reference_row(&reference, None, None, false);
        assert!(trailing.first_child().is_none());
        let content = row.child().unwrap().first_child().unwrap();
        let byline = content
            .first_child()
            .unwrap()
            .first_child()
            .unwrap()
            .next_sibling()
            .and_downcast::<gtk::Label>()
            .unwrap();
        let height = |width| byline.measure(gtk::Orientation::Vertical, width).1;
        assert!(height(160) > height(680));
        assert_eq!(byline.text(), format!("Imani Vale · {date}"));
        assert!(row.tooltip_text().is_some_and(|text| text.contains(date)));
        assert!(gtk::test_accessible_has_property(&row, gtk::AccessibleProperty::Label));

        let mut command = reference;
        command.full_byline = word("picker-native-select-reference");
        command.bylines = vec![command.full_byline.clone()];
        let disabled = command_row(&command, &[]);
        assert!(disabled.tooltip_text().is_none());
        command.title = "Reload Library".into();
        for (binding, label) in [
            ("Escape", "Escape"),
            ("Control+Shift+f", "Shift+Ctrl+F"),
            ("Control+Shift+o", "Shift+Ctrl+O"),
            ("Control+r", "Ctrl+R"),
            ("Control+,", "Ctrl+,"),
            ("Control++", "Ctrl++"),
        ] {
            command.bylines = vec![binding.into()];
            command.full_byline = binding.into();
            let row = command_row(&command, &[]);
            let shortcut = row.child().unwrap().last_child().and_downcast::<gtk::Label>().unwrap();
            assert_eq!(shortcut.text(), label);
            assert!(gtk::test_accessible_has_property(&row, gtk::AccessibleProperty::Label));
        }
    }
}

#[cfg(test)]
mod language_tests {
    use super::preferred_languages;
    use ibis_core::contract::Language;

    fn pick(pairs: &[(&str, &str)]) -> Language {
        let preferred = preferred_languages(|name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        });
        Language::negotiate(preferred.iter().map(String::as_str))
    }

    #[test]
    fn only_reviewed_languages_are_picked() {
        for pairs in [
            [("LANG", "zh_TW.UTF-8"), ("LANGUAGE", "")],
            [("LANG", "zh_CN.UTF-8"), ("LANGUAGE", "")],
            [("LANG", "fr_FR.UTF-8"), ("LANGUAGE", "fr:ar")],
        ] {
            assert_eq!(pick(&pairs), Language::English, "{pairs:?}");
        }
    }

    #[test]
    fn languages_are_read_as_gettext_reads_them() {
        let listed = |pairs: &[(&str, &str)]| {
            preferred_languages(|name| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            })
        };
        assert_eq!(listed(&[("LANG", "zh_CN.UTF-8")]), ["zh_CN.UTF-8"]);
        assert_eq!(listed(&[("LANGUAGE", "fr:ar"), ("LANG", "fr_FR.UTF-8")]), ["fr", "ar"]);
        assert_ne!(listed(&[("LANGUAGE", "ar"), ("LANG", "C.UTF-8")]), ["ar"]);
        assert_eq!(listed(&[("LANGUAGE", ":"), ("LANG", "zh_CN.UTF-8")]), ["zh_CN.UTF-8"]);
        assert_eq!(
            listed(&[("LC_ALL", "zh_CN.UTF-8"), ("LANG", "en_US.UTF-8")]),
            ["zh_CN.UTF-8"]
        );
    }
}

/// Opens a link, or a local PDF at `page` when the desktop's PDF app takes a
/// page on its command line (Papers, Evince and their forks, Okular); any
/// other app opens the file at its start.
fn open_link(uri: &str, page: Option<std::num::NonZeroU32>) -> bool {
    use gio::prelude::*;
    let launch = || gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>).is_ok();
    let Some(page) = page.filter(|_| uri.starts_with("file:")) else {
        return launch();
    };
    let Some(app) = gio::AppInfo::default_for_type("application/pdf", false) else {
        return launch();
    };
    let Some(program) = app.executable() else {
        return launch();
    };
    let flag = match program.file_name().and_then(|name| name.to_str()) {
        Some("papers" | "evince" | "atril" | "xreader") => format!("--page-index={page}"),
        Some("okular") => format!("--page={page}"),
        _ => return launch(),
    };
    let command = format!("{} {flag}", glib::shell_quote(&program).to_string_lossy());
    gio::AppInfo::create_from_commandline(command, None, gio::AppInfoCreateFlags::NONE)
        .and_then(|opener| opener.launch_uris(&[uri], None::<&gio::AppLaunchContext>))
        .map_or_else(|_| launch(), |()| true)
}

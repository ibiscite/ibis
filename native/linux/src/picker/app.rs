//! The running app: opens the picker and the other windows, and holds the shortcut and the tray.

use super::*;

#[derive(Default)]
pub(crate) struct PickerApplication {
    kwin: tokio::sync::OnceCell<Option<Rc<kwin::Windows>>>,
    window: RefCell<Option<Rc<PickerWindow>>>,
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
    shortcut_started: Cell<bool>,
    shortcut_status: RefCell<Option<String>>,
    live_shortcut: RefCell<Option<String>>,
    additions_label: RefCell<Option<String>>,
    tray_available: Cell<bool>,
    can_suggest_manuscript: Cell<bool>,
    tray_session: RefCell<Option<Process>>,
    ibis_window: RefCell<Option<ibis_window::IbisWindow>>,
    quote: OnceCell<ibis_window::QuoteBar>,
    demo: Rc<crate::demo::Demo>,
}

pub(crate) fn is_picker_scheme(value: &str) -> bool {
    value.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("ibis:"))
}

enum Source {
    Desktop,
    Editor(String),
    Search(String),
    Writer(String),
}

impl PickerApplication {
    pub(crate) fn open_writer(self: &Rc<Self>, app: &adw::Application, token: String) {
        self.show_for(app, None, None, false, Source::Writer(token));
    }

    pub(crate) fn open_query(self: &Rc<Self>, app: &adw::Application, query: &str) {
        self.show(app, None, None, false);
        if let Some(window) = self.window.borrow().as_ref() {
            window.picker.search.set_text(query);
            window.picker.search.set_position(-1);
        }
    }

    pub(crate) fn start(self: &Rc<Self>, app: &adw::Application) {
        Compositor::current();
        icons::register();
        // The Demo is another Ibis beside the person's own: it takes no part
        // in the tray, the browser, search or updates.
        let demo = crate::demo_window::is_demo();
        if !demo {
            google_docs::start();
            self.desktop_changes(app);
        }
        // Leaving from a PDF window counts too. GTK settles focus after the notification.
        let state = Rc::downgrade(self);
        app.connect_window_added(move |_, window| {
            let state = state.clone();
            window.connect_is_active_notify(move |changed| {
                let Some(state) = state.upgrade() else { return };
                let Some(window) = state.window.borrow().clone() else {
                    return;
                };
                let picker = &window.picker;
                if changed.is_active() {
                    picker.escape_held.set(false);
                    return;
                }
                if !window.window.is_visible() {
                    return;
                }
                // Only a move to another visible Ibis window needs focus to settle.
                let settling = gtk::Window::list_toplevels()
                    .iter()
                    .filter_map(|widget| widget.downcast_ref::<gtk::Window>())
                    .any(|other| other != changed && other.is_visible());
                if !settling {
                    picker.presses.cancel();
                }
                picker.cancel_speech();
                glib::idle_add_local_once(move || {
                    let picker = &window.picker;
                    let own = picker.owns_focus();
                    if settling {
                        picker.presses.deactivated(own, window.window.is_visible());
                    }
                    if own || !window.window.is_visible() {
                        return;
                    }
                    picker.advance_input();
                    if picker.keep_open.get() && picker.suggestion.row.is_visible() {
                        picker.enqueue(Input::Edit(PickerIntent::DismissSuggestion));
                    }
                    if !picker.stays_on_click_away() {
                        picker.step_aside(&window.window);
                    }
                });
            });
        });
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
            if demo {
                return;
            }
            let Ok(Some((_connection, mut actions, panel))) = tray::start().await else {
                return;
            };
            if let (Some(owner), Some(app)) = (state.upgrade(), application.upgrade()) {
                let panel = Cell::new(panel);
                app.connect_shutdown(move |_| drop(panel.take()));
                owner.tray_available.set(true);
                tray::set_ai_additions(owner.additions_label.borrow().as_deref());
                if let Some(window) = owner.window.borrow().as_ref() {
                    window.picker.enqueue(Input::Ask(Turn::ReadSettings));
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
                            let message = match engine::system_call(move |stream| stream.undo_project(append.change)).await {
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
                            window.picker.enqueue(Input::Ask(Turn::PauseAi(paused)));
                        }
                    }
                    tray::Action::CopyRecent(copy) => {
                        // Wayland only grants clipboard ownership to a focused client.
                        if let Some(window) = state.window.borrow().as_ref() {
                            if Compositor::current() != Compositor::X11 {
                                window.present(None);
                            }
                            window
                                .picker
                                .enqueue(Input::CopyRecent(window.picker.begin_press(), copy));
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
            state.show_for(&app, None, token.as_deref(), false, Source::Search(query));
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
                        settings.set_ai_additions(state.additions_label.borrow().as_deref());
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
        let demo = gio::SimpleAction::new("demo", None);
        demo.connect_activate(glib::clone!(
            #[weak]
            app,
            #[weak(rename_to = state)]
            self,
            move |_, _| state.demo.open(&app, state.live_shortcut.borrow().clone())
        ));
        app.add_action(&demo);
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
        let check = gio::SimpleAction::new("check-library", None);
        check.connect_activate(glib::clone!(
            #[weak]
            app,
            #[weak(rename_to = state)]
            self,
            move |_, _| {
                let Some(shown) = state.window.borrow().clone() else {
                    return;
                };
                if !shown.window.is_visible()
                    || shown.picker.notice.borrow().as_ref().and_then(|notice| notice.command)
                        != Some(PickerActionId::CheckLibrary)
                {
                    return;
                }
                // Keep the picker connection, its editor and the captured destination alive.
                shown.window.set_visible(false);
                state.show_ibis_window(&app, Vec::new(), Some(HomeSection::Library));
                if let Some(home) = state.ibis_window.borrow().as_ref() {
                    home.check_library_from_picker(&shown.window);
                }
            }
        ));
        app.add_action(&check);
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
        // The picker steps aside for the Ibis window, as on the Mac and Windows.
        for (name, list) in [
            ("cited-since-opening", Some(HomeLibraryListId::CitedSinceOpening {})),
            ("review-ai-additions", Some(HomeLibraryListId::AddedByAi {})),
            ("add-reference", None),
        ] {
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
                    if let Some(list) = &list {
                        return state.show_library_list(&app, list.clone());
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
        app.set_accels_for_action("window.close", &["<Control>w"]);
    }

    pub(crate) fn configure_shortcut(self: &Rc<Self>, app: &adw::Application, window: &impl IsA<gtk::Window>) {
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
        if self.shortcut_started.replace(true) || crate::demo_window::is_demo() {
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
                    Ok(Event::Activated(token)) if state.demo.summon(token.as_deref()) => {}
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
                    state.can_suggest_manuscript.set(saved.can_suggest_manuscript);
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

    // The desktop subscription can start before either Settings or the tray exists.
    fn set_ai_additions(&self, label: Option<&str>) {
        self.additions_label.replace(label.map(str::to_owned));
        tray::set_ai_additions(label);
        if let Some(window) = self.window.borrow().as_ref()
            && let Some(settings) = window.picker.settings.get()
        {
            settings.set_ai_additions(label);
        }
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
                    let stream = std::sync::Arc::new(tokio::sync::Mutex::new(stream));
                    let reader = preview_client::Client::desktop(&stream);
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
                                Event::QuoteOffer { offer, label } => owner.quote_changed(&app, &reader, offer, &label),
                                Event::Editor { request } => owner.editor_changed(&app, request, &mut shown),
                                Event::AiAdditions { state } => {
                                    owner.set_ai_additions(tray::ai_additions_label(&state));
                                    tray::refresh_ai();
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
                    if let Some(bar) = owner.quote.get() {
                        bar.clear();
                    }
                    owner.set_ai_additions(None);
                    owner.editor_changed(&app, None, &mut shown);
                }
                glib::timeout_future(Duration::from_secs(2)).await;
            }
        });
    }

    fn quote_changed(
        &self,
        app: &adw::Application,
        reader: &preview_client::Client,
        offer: Option<String>,
        label: &str,
    ) {
        let bar = self.quote.get_or_init(Default::default);
        let Some(offer) = offer else {
            bar.clear();
            return;
        };
        let app = app.downgrade();
        let client = reader.clone();
        bar.show(offer, label, move |offer| {
            if let Some(app) = app.upgrade().filter(|_| client.current()) {
                preview_window::open(
                    &app,
                    client.clone(),
                    ibis_engine::preview::contract::PreviewTargetRequest::Quote { offer },
                    None,
                    preview_window::Location::default(),
                    |_| {},
                );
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
            window.picker.cancel_delivery();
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
                owner.show_for(app, None, None, false, Source::Editor(request.clone()));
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
            Demo => app.activate_action("demo", None),
        }
    }

    fn current_document(&self, app: &adw::Application) -> Option<String> {
        self.ibis_window
            .try_borrow()
            .ok()?
            .as_ref()
            .and_then(|home| home.current_document(app.active_window().as_ref()))
    }

    fn check_document(self: &Rc<Self>, app: &adw::Application, window: &PickerWindow, path: String) {
        window.picker.step_aside(&window.window);
        self.show_ibis_window(app, Vec::new(), Some(HomeSection::ThisDocument));
        if let Some(home) = self.ibis_window.borrow().as_ref() {
            home.check_document(path);
        }
    }

    fn check_from_picker(self: &Rc<Self>, app: &adw::Application, window: &Rc<PickerWindow>) {
        let picker = &window.picker;
        if !picker.check_document.is_mapped() || picker.practice.get() || picker.editor.borrow().is_some() {
            return;
        }
        // A pinned picker may outlive its document. Never silently substitute a new one.
        let shown = picker.document_path.borrow().clone();
        if let Some(path) = shown.filter(|path| {
            self.ibis_window
                .try_borrow()
                .is_ok_and(|home| home.as_ref().is_some_and(|home| home.still_shows_document(path)))
        }) {
            return self.check_document(app, window, path);
        }
        let opening = picker.presentation.get();
        let outside = Outside::new(picker);
        settings::choose_named_file(
            &window.window,
            "home-check-document",
            &picker.document_extensions.borrow(),
            None,
            glib::clone!(
                #[weak(rename_to = state)]
                self,
                #[weak]
                app,
                #[weak]
                window,
                move |choice| {
                    drop(outside);
                    let picker = &window.picker;
                    if picker.presentation.get() != opening || !picker.check_document.is_mapped() || picker.closed.get()
                    {
                        return;
                    }
                    match choice {
                        settings::FileChoice::Selected(path) => state.check_document(&app, &window, path),
                        settings::FileChoice::Unavailable => picker.set_status(&word("picker-native-request-failed")),
                        settings::FileChoice::Dismissed => {
                            picker.check_document.grab_focus();
                        }
                    }
                }
            ),
        );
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
        let window = shown.get_or_insert_with(|| {
            ibis_window::IbisWindow::new(app, self.home_hooks(app), self.quote.get_or_init(Default::default))
        });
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

    pub(crate) fn open_preview_target(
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
        preview_window::open(app, client, target, library, location, move |next| {
            if let Some(picker) = picker.as_ref().and_then(std::rc::Weak::upgrade) {
                picker.preview_added(next);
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

    pub(crate) fn launch(self: &Rc<Self>, app: &adw::Application, file: Option<String>) {
        if Compositor::current() == Compositor::Kwin && !self.kwin.initialized() {
            if let Some(window) = self.window.borrow().as_ref() {
                window.picker.cancel_delivery();
            }
            let (state, app, hold) = (Rc::clone(self), app.clone(), app.hold());
            glib::spawn_future_local(async move {
                let _hold = hold;
                state.kwin.get_or_init(|| kwin::watch(&app)).await;
                state.show(&app, file, None, false);
            });
        } else {
            // Hyprland's binding activates the launcher, including during practice.
            let from_binding = file.is_none() && Compositor::current() == Compositor::Hyprland;
            if from_binding && self.demo.summon(None) {
                return;
            }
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

    pub(crate) fn show(
        self: &Rc<Self>,
        app: &adw::Application,
        file: Option<String>,
        token: Option<&str>,
        from_shortcut: bool,
    ) {
        self.show_for(app, file, token, from_shortcut, Source::Desktop);
    }

    fn show_for(
        self: &Rc<Self>,
        app: &adw::Application,
        file: Option<String>,
        token: Option<&str>,
        from_shortcut: bool,
        source: Source,
    ) {
        let (editor, desktop_query, writer_token) = match source {
            Source::Desktop => (None, None, None),
            Source::Editor(id) => (Some(id), None, None),
            Source::Search(query) => (None, Some(query), None),
            Source::Writer(token) => (None, None, Some(token)),
        };
        if file.is_none()
            && editor.is_none()
            && desktop_query.is_none()
            && self
                .ibis_window
                .borrow()
                .as_ref()
                .is_some_and(|home| home.return_from_library_check(token))
        {
            return;
        }
        let document = if editor.is_none() && desktop_query.is_none() {
            self.current_document(app)
        } else {
            None
        };
        let current = self.window.borrow().clone();
        if let Some(window) = &current {
            window.picker.cancel_delivery();
        }
        let pdf = preview_window::active_page();
        match current {
            Some(window)
                if file
                    .as_ref()
                    .is_none_or(|file| window.picker.file.borrow().as_ref() == Some(file)) =>
            {
                if let Some(welcome) = window.picker.welcome.get().filter(|welcome| welcome.is_visible()) {
                    if from_shortcut && welcome.waiting_for_shortcut() {
                        // Welcome's practice pages: the real shortcut opens the practice picker over sample papers.
                        if let Some(token) = token {
                            window.window.set_startup_id(token);
                        }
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
                window.picker.set_document(document);
                window.picker.writer_token.replace(writer_token);
                if editor.is_none() {
                    let focus = &window.picker.delivery.focus;
                    focus.watch(self.kwin.get().and_then(Option::as_ref));
                    focus.capture(
                        &window.window,
                        from_shortcut && window.picker.can_suggest_manuscript.get(),
                    );
                } else {
                    window.picker.applying_query.set(true);
                    window.picker.search.set_text("");
                    window.picker.applying_query.set(false);
                }
                window.present(token);
                window.picker.summoned();
                if editor.is_none() && desktop_query.is_none() {
                    if let Some(page) = pdf {
                        window.picker.enqueue(Input::Edit(page));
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
                window.picker.check_document.connect_clicked(glib::clone!(
                    #[weak(rename_to = state)]
                    self,
                    #[weak]
                    app,
                    #[weak]
                    window,
                    move |_| state.check_from_picker(&app, &window)
                ));
                let picker = Rc::clone(&window.picker);
                let state = Rc::downgrade(self);
                window.window.connect_close_request(move |window| {
                    if picker.welcome_practice.get() {
                        picker.end_welcome_practice();
                        return glib::Propagation::Stop;
                    }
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
                        if key == gdk::Key::Escape && (modifiers & gtk::accelerator_get_default_mod_mask()).is_empty() {
                            picker.presses.cancel();
                            if picker.escape_held.replace(true) && !picker.composing.get() {
                                return glib::Propagation::Stop;
                            }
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
                self.window.replace(Some(window.clone()));
                window.picker.editor.replace(editor.clone());
                window.picker.set_document(document);
                window.picker.writer_token.replace(writer_token);
                if editor.is_none() {
                    window
                        .picker
                        .can_suggest_manuscript
                        .set(self.can_suggest_manuscript.get());
                    window
                        .picker
                        .delivery
                        .focus
                        .capture(&window.window, from_shortcut && self.can_suggest_manuscript.get());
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
                // A library named at launch skips Welcome. On X11 wait for
                // its opening preference too, before taking the writer's focus.
                let place = Compositor::current() == Compositor::X11
                    && editor.is_none()
                    && window.picker.delivery.focus.captured();
                if may_show_welcome || place {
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
                            if may_show_welcome && first_run {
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
                    && let Some(page) = pdf
                {
                    window.picker.enqueue(Input::Edit(page));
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

    pub(crate) fn close(&self) {
        if let Some(window) = self.window.take() {
            window.picker.close();
            window.window.destroy();
        }
    }
}

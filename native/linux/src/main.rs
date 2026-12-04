mod engine;
mod format;
mod settings;
mod shortcut;
mod source;

use adw::prelude::*;
use engine::{Preview, Process, Reply, Row, State, Stream, Turn};
use gtk::{gdk, gio, glib, pango};
use ibis_core::contract::settings::SearchGlyph;
use ibis_core::contract::{ItemRef, RowSelection};
use ibis_core::destination::PASTE_DEADLINE_MS;
use ibis_engine::catalogue;
use ibis_native::shortcut_portal::Event;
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
    if cfg!(feature = "nightly") {
        include_str!("../deb/nightly-id").trim_end()
    } else {
        "org.ibiscite.Ibis.Development"
    }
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
        move |app| picker.show(app, None, None)
    ));
    app.connect_open(move |app, files, _| {
        if let [file] = files
            && let Some(path) = file.path()
            && let Ok(file) = engine::absolute_filename(path.as_os_str())
        {
            picker.show(app, Some(file), None);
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
    shortcut_status: RefCell<Option<String>>,
}

impl PickerApplication {
    fn start(self: &Rc<Self>, app: &adw::Application) {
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
                if state.window.borrow().as_ref().is_some_and(|window| {
                    let picker = &window.picker;
                    picker.format.dismiss() || picker.cancel_sources()
                }) {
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
        app.set_accels_for_action("app.settings", &["<Primary>comma"]);

        if !shortcut::is_wayland() {
            return;
        }
        let Ok(mut updates) = shortcut::start(app.application_id().map(String::from)) else {
            self.update_shortcut(app, false, word("shortcuts-refusal-unavailable"));
            return;
        };
        let state = Rc::downgrade(self);
        let app = app.downgrade();
        glib::spawn_future_local(async move {
            while let Some(update) = updates.recv().await {
                let (Some(state), Some(app)) = (state.upgrade(), app.upgrade()) else {
                    break;
                };
                match update {
                    Ok(Event::Trigger(Some(trigger))) => {
                        let status = catalogue::text("app-tray-open-shortcut", None, &[("shortcut", &trigger)])
                            .unwrap_or(trigger);
                        state.update_shortcut(&app, true, status);
                    }
                    Ok(Event::Trigger(None)) => state.update_shortcut(&app, false, word("shortcuts-not-assigned")),
                    Ok(Event::Activated(token)) if state.hold.borrow().is_some() => {
                        state.show(&app, None, token.as_deref());
                    }
                    Ok(Event::Activated(_)) => {}
                    Err(_) => state.update_shortcut(&app, false, word("shortcuts-refusal-unavailable")),
                }
            }
        });
    }

    fn show(self: &Rc<Self>, app: &adw::Application, file: Option<String>, token: Option<&str>) {
        let current = self.window.borrow().clone();
        match current {
            Some(window)
                if file
                    .as_ref()
                    .is_none_or(|file| window.picker.file.borrow().as_ref() == Some(file)) =>
            {
                window.present(token);
            }
            _ => {
                self.close();
                let window = Rc::new(Picker::new_window(app, file));
                window.set_shortcut_status(self.shortcut_status.borrow().as_deref());
                let picker = Rc::clone(&window.picker);
                let state = Rc::downgrade(self);
                window.window.connect_close_request(move |window| {
                    if let Some(state) = state.upgrade() {
                        if state.hold.borrow().is_some() {
                            picker.hide();
                            window.set_visible(false);
                            return glib::Propagation::Stop;
                        }
                        state.window.take();
                    }
                    picker.close();
                    glib::Propagation::Proceed
                });
                self.window.replace(Some(window.clone()));
                window.present(token);
                window.picker.start();
            }
        }
    }

    fn update_shortcut(&self, app: &adw::Application, assigned: bool, status: String) {
        if assigned {
            if self.hold.borrow().is_none() {
                self.hold.replace(Some(app.hold()));
            }
        } else {
            self.hold.take();
            let hidden = self
                .window
                .borrow()
                .as_ref()
                .is_some_and(|window| !window.window.is_visible());
            if hidden {
                self.close();
            }
        }
        if let Some(window) = self.window.borrow().as_ref() {
            window.set_shortcut_status(Some(&status));
        }
        self.shortcut_status.replace(Some(status));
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
    shortcut_status: gtk::Label,
}

impl PickerWindow {
    fn present(&self, token: Option<&str>) {
        if let Some(token) = token {
            self.window.set_startup_id(token);
        }
        gtk::prelude::GtkWindowExt::set_focus(&self.window, Some(&self.picker.search));
        self.window.present();
        self.picker.search.grab_focus();
    }

    fn set_shortcut_status(&self, status: Option<&str>) {
        self.shortcut_status.set_text(status.unwrap_or_default());
        self.shortcut_status.set_visible(status.is_some());
        if let Some(settings) = self.picker.settings.get() {
            settings.set_shortcut(status);
        }
    }
}

enum Input {
    ReadSettings,
    SetSearchGlyph(SearchGlyph),
    ChooseLibrary(String),
    Search(String),
    Move(i32),
    Highlight(ItemRef),
    UseFormat(String),
    ChooseSource(ItemRef),
    SelectSource(usize, RowSelection),
    CancelSource,
    Copy,
}

enum SourceReply {
    None,
    Open(usize),
    Selected(usize),
    Redraw,
}

struct Picker {
    search: gtk::Entry,
    search_glyph: Cell<SearchGlyph>,
    results: gtk::ListBox,
    chooser: source::Chooser,
    preview: gtk::Label,
    status: gtk::Label,
    copy: gtk::Button,
    cancel_source: gtk::Button,
    format: format::Selector,
    choose_library: gtk::Button,
    toast: adw::ToastOverlay,
    settings: OnceCell<settings::Settings>,
    file: RefCell<Option<String>>,
    active_library: RefCell<Option<engine::OpenedLibrary>>,
    library_extensions: RefCell<Vec<String>>,
    process: RefCell<Option<Process>>,
    stream: Cell<Option<Stream>>,
    rows: RefCell<Vec<Row>>,
    citation: RefCell<Vec<ItemRef>>,
    pending: RefCell<VecDeque<Input>>,
    search_revision: Cell<u64>,
    ticket: RefCell<Option<Preview>>,
    accept_row_input: Cell<bool>,
    closed: Cell<bool>,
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
        let style = adw::StyleManager::default();
        set_search_mark(&search, style.is_dark(), SearchGlyph::default());
        let results = gtk::ListBox::builder()
            .activate_on_single_click(false)
            .focusable(false)
            .selection_mode(gtk::SelectionMode::Browse)
            .build();
        search.update_relation(&[gtk::accessible::Relation::Controls(&[results.upcast_ref()])]);
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&results)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(280)
            .vexpand(true)
            .build();

        results.set_adjustment(Some(&scrolled.vadjustment()));
        let chooser = source::Chooser::new(&scrolled);

        let preview = gtk::Label::builder().wrap(true).xalign(0.0).hexpand(true).build();
        let status = gtk::Label::builder().wrap(true).xalign(0.0).build();
        let copy = gtk::Button::builder()
            .label(word("picker-native-copy-citation"))
            .sensitive(false)
            .css_classes(["suggested-action"])
            .build();
        let cancel_source = gtk::Button::builder()
            .label(word("writing-cancel"))
            .visible(false)
            .build();
        let format = format::Selector::new();
        let choose_library = gtk::Button::builder()
            .label(word("picker-choose-library-menu"))
            .halign(gtk::Align::Start)
            .visible(false)
            .build();
        let delivery = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        delivery.append(&preview);
        delivery.append(&format.button);
        delivery.append(&cancel_source);
        delivery.append(&copy);

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        content.append(&chooser.stack);
        content.append(&status);
        content.append(&choose_library);
        content.append(&delivery);
        let shortcut_status = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .visible(false)
            .css_classes(["dim-label"])
            .build();
        content.append(&shortcut_status);

        let menu = gio::Menu::new();
        menu.append(Some(&word("picker-settings")), Some("app.settings"));
        menu.append(Some(&word("shortcuts-command-quit")), Some("app.quit"));
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text(word("shortcuts-command-more"))
            .menu_model(&menu)
            .build();
        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&search));
        header.set_decoration_layout(Some(":close"));
        header.pack_end(&menu_button);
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
            .default_width(560)
            .content(&toast)
            .build();
        let picker = Rc::new(Self {
            search,
            search_glyph: Cell::default(),
            results,
            chooser,
            preview,
            status,
            copy,
            cancel_source,
            format,
            choose_library,
            toast,
            settings: OnceCell::new(),
            file: RefCell::new(file),
            active_library: RefCell::new(None),
            library_extensions: RefCell::new(Vec::new()),
            process: RefCell::new(None),
            stream: Cell::new(None),
            rows: RefCell::new(Vec::new()),
            citation: RefCell::new(Vec::new()),
            pending: RefCell::new(VecDeque::new()),
            search_revision: Cell::new(0),
            ticket: RefCell::new(None),
            accept_row_input: Cell::new(false),
            closed: Cell::new(false),
            presentation: Cell::new(0),
        });
        style.connect_dark_notify(glib::clone!(
            #[weak]
            picker,
            move |style| set_search_mark(&picker.search, style.is_dark(), picker.search_glyph.get())
        ));
        picker.bind(&window);
        PickerWindow {
            window,
            picker,
            shortcut_status,
        }
    }

    fn start(self: &Rc<Self>) {
        match Process::start() {
            Ok((process, stream)) => {
                self.process.replace(Some(process));
                self.request(Turn::Open(self.file.borrow().clone()), stream);
            }
            Err(_) => self.disconnected(),
        }
    }

    fn bind(self: &Rc<Self>, window: &adw::ApplicationWindow) {
        let picker = Rc::downgrade(self);
        self.format.connect_select(move |id| {
            if let Some(picker) = picker.upgrade() {
                picker.enqueue(Input::UseFormat(id));
            }
        });
        self.choose_library.connect_clicked(glib::clone!(
            #[weak]
            window,
            #[weak(rename_to = picker)]
            self,
            move |_| {
                settings::choose_file(
                    &window,
                    &picker.library_extensions.borrow(),
                    None,
                    glib::clone!(
                        #[weak]
                        picker,
                        move |choice| match choice {
                            settings::FileChoice::Selected(path) => picker.choose_source(path),
                            settings::FileChoice::Unavailable => picker.show_library_problem(),
                            settings::FileChoice::Dismissed => {
                                picker.choose_library.grab_focus();
                            }
                        }
                    ),
                );
            }
        ));
        self.search.connect_changed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |search| {
                let clear = (!search.text().is_empty()).then_some("edit-clear-symbolic");
                search.set_icon_from_icon_name(gtk::EntryIconPosition::Secondary, clear);
                picker.search_changed();
            }
        ));
        self.search.connect_activate(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.primary_action()
        ));
        self.copy.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.primary_action()
        ));
        self.cancel_source.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                picker.cancel_sources();
            }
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
                    picker.enqueue(Input::Highlight(item));
                    picker.enqueue(Input::Copy);
                }
            }
        ));
        self.chooser.list.connect_row_activated(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, row| picker.select_source(row)
        ));
        self.chooser.list.connect_row_selected(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |list, row| {
                if picker.chooser.purpose().is_some() {
                    picker.copy.set_sensitive(row.is_some() && list.is_sensitive());
                }
            }
        ));

        let arrows = gtk::EventControllerKey::new();
        arrows.set_propagation_phase(gtk::PropagationPhase::Capture);
        arrows.connect_key_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| {
                if modifiers.intersects(
                    gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK | gdk::ModifierType::ALT_MASK,
                ) {
                    return glib::Propagation::Proceed;
                }
                let step = match key {
                    gdk::Key::Up => -1,
                    gdk::Key::Down => 1,
                    _ => return glib::Propagation::Proceed,
                };
                if picker.chooser.purpose().is_some() {
                    if let Some(row) = picker.chooser.step(step) {
                        picker
                            .search
                            .update_relation(&[gtk::accessible::Relation::ActiveDescendant(row.upcast_ref())]);
                    }
                } else {
                    picker.enqueue(Input::Move(step));
                }
                glib::Propagation::Stop
            }
        ));
        self.search.add_controller(arrows);
    }

    fn show_settings(self: &Rc<Self>, window: &adw::ApplicationWindow, shortcut: Option<&str>) {
        self.hide();
        let view = self.settings.get_or_init(|| {
            let view = settings::Settings::new(
                window,
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |path| picker.choose_source(path)
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |glyph| picker.enqueue(Input::SetSearchGlyph(glyph))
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
        self.enqueue(Input::ReadSettings);
        if self.process.borrow().is_none() {
            self.search.set_text("");
            self.start();
        }
    }

    fn choose_source(self: &Rc<Self>, path: String) {
        if !self.closed.get() {
            self.choose_library.set_sensitive(false);
            self.enqueue(Input::ChooseLibrary(path));
        }
    }

    fn show_library_problem(&self) {
        self.choose_library.set_sensitive(true);
        self.choose_library.grab_focus();
        self.set_status(&word("picker-native-request-failed"));
    }

    fn close(&self) {
        self.closed.set(true);
        drop(self.stream.take());
        if let Some(process) = self.process.take() {
            process.close();
        }
    }

    fn hide(self: &Rc<Self>) {
        self.format.dismiss();
        self.presentation.set(self.presentation.get().wrapping_add(1));
        self.pending
            .borrow_mut()
            .retain(|input| !matches!(input, Input::Copy | Input::ChooseSource(_) | Input::SelectSource(..)));
        self.cancel_sources();
    }

    fn row_id(&self, row: &gtk::ListBoxRow) -> Option<ItemRef> {
        if !self.accept_row_input.get() {
            return None;
        }
        self.rows.borrow().get(row.index() as usize).map(|row| row.id.clone())
    }

    fn search_changed(self: &Rc<Self>) {
        self.search_revision.set(self.search_revision.get().wrapping_add(1));
        self.accept_row_input.set(false);
        let cancel = self.dismiss_sources();
        self.chooser.update(None);
        self.ticket.take();
        self.preview.set_text("");
        self.copy.set_sensitive(false);
        self.pending.borrow_mut().retain(|input| {
            matches!(
                input,
                Input::ReadSettings
                    | Input::UseFormat(_)
                    | Input::ChooseLibrary(_)
                    | Input::SetSearchGlyph(_)
                    | Input::CancelSource
            )
        });
        if cancel {
            self.enqueue(Input::CancelSource);
        }
        self.enqueue(Input::Search(self.search.text().to_string()));
    }

    fn primary_action(self: &Rc<Self>) {
        if self.chooser.purpose().is_some() {
            if let Some(row) = self.chooser.list.selected_row() {
                self.select_source(&row);
            }
        } else {
            self.enqueue(Input::Copy);
        }
    }

    fn show_sources(&self, item: Option<usize>, purpose: source::Purpose) -> bool {
        if !self.chooser.show(item, purpose, &word("picker-native-choose-library")) {
            return false;
        }
        let label = match purpose {
            source::Purpose::Preview => "picker-native-use-library",
            source::Purpose::Deliver => "picker-native-copy-citation",
        };
        self.copy.set_label(&word(label));
        self.copy.set_sensitive(false);
        self.format.button.set_visible(false);
        self.cancel_source.set_visible(true);
        self.search.reset_relation(gtk::AccessibleRelation::ActiveDescendant);
        self.search
            .update_relation(&[gtk::accessible::Relation::Controls(&[self.chooser.list.upcast_ref()])]);
        self.search.grab_focus();
        true
    }

    fn dismiss_sources(&self) -> bool {
        if !self.chooser.dismiss() {
            return false;
        }
        self.cancel_source.set_visible(false);
        self.format.button.set_visible(true);
        self.search
            .update_relation(&[gtk::accessible::Relation::Controls(&[self.results.upcast_ref()])]);
        self.describe_result(self.results.selected_row().as_ref());
        self.search.grab_focus();
        true
    }

    fn cancel_sources(self: &Rc<Self>) -> bool {
        if !self.dismiss_sources() {
            return false;
        }
        self.enqueue(Input::CancelSource);
        true
    }

    fn select_source(self: &Rc<Self>, row: &gtk::ListBoxRow) {
        if let Some((item, selection)) = self.chooser.select(row) {
            self.enqueue(Input::SelectSource(item, selection));
        }
    }

    fn enqueue(self: &Rc<Self>, input: Input) {
        self.pending.borrow_mut().push_back(input);
        self.next();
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
                Input::ReadSettings => Turn::ReadSettings,
                Input::SetSearchGlyph(glyph) => Turn::SetSearchGlyph(glyph),
                Input::ChooseLibrary(path) => Turn::ChooseLibrary(path),
                Input::Search(query) => Turn::Search(query),
                Input::Move(step) => Turn::Move(step),
                Input::Highlight(item) => Turn::Highlight(item),
                Input::UseFormat(id) => Turn::UseFormat(id),
                Input::ChooseSource(id) => {
                    let Some(item) = self.citation.borrow().iter().position(|item| *item == id) else {
                        continue;
                    };
                    Turn::ChooseSource(item)
                }
                Input::SelectSource(item, selection) => Turn::SelectSource(item, selection),
                Input::CancelSource => Turn::CancelSource,
                Input::Copy => {
                    if self.chooser.purpose().is_some() || self.show_sources(None, source::Purpose::Deliver) {
                        continue;
                    }
                    let Some(ticket) = self.ticket.take() else {
                        self.announce_status();
                        continue;
                    };
                    Turn::Copy {
                        preview: ticket,
                        delivery: glib::uuid_string_random().replace('-', ""),
                        query: self.search.text().to_string(),
                    }
                }
            };
            self.request(turn, stream);
            return;
        }
    }

    fn request(self: &Rc<Self>, turn: Turn, mut stream: Stream) {
        let submitted_query = self.search.text();
        let submitted_revision = self.search_revision.get();
        let copying = matches!(turn, Turn::Copy { .. });
        let choosing_library = matches!(turn, Turn::ChooseLibrary(_));
        let reading_settings = matches!(turn, Turn::ReadSettings);
        let changing_symbol = matches!(turn, Turn::SetSearchGlyph(_));
        let source_reply = match &turn {
            Turn::ChooseSource(item) => SourceReply::Open(*item),
            Turn::SelectSource(item, _) => SourceReply::Selected(*item),
            Turn::Copy { .. } => SourceReply::Redraw,
            _ => SourceReply::None,
        };
        let presentation = self.presentation.get();
        if !choosing_library && !reading_settings && !changing_symbol {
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
                picker.disconnected();
                return;
            };
            match reply {
                Ok(Reply::Copy(text)) => {
                    // The engine holds its checked delivery only through the ack deadline.
                    let copied = picker.presentation.get() == presentation
                        && picker.search_revision.get() == submitted_revision
                        && started.elapsed() < Duration::from_millis(PASTE_DEADLINE_MS)
                        && !text.contains('\0')
                        && picker
                            .search
                            .clipboard()
                            .set_content(Some(&gdk::ContentProvider::for_value(&text.to_value())))
                            .is_ok();
                    let ack = gio::spawn_blocking(move || stream.acknowledge(copied).map(|()| stream)).await;
                    if picker.closed.get() {
                        return;
                    }
                    let same_presentation = picker.presentation.get() == presentation;
                    if same_presentation {
                        let message = if copied {
                            "picker-copied"
                        } else {
                            "picker-native-request-failed"
                        };
                        picker.toast.add_toast(adw::Toast::new(&word(message)));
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
                    if let Ok(Ok(stream)) = ack {
                        picker.stream.set(Some(stream));
                        picker.next();
                    } else {
                        picker.disconnected();
                    }
                }
                Ok(Reply::Settings(saved)) => {
                    picker.apply_search_glyph(saved.preferences.search_glyph);
                    if let Some(view) = picker.settings.get() {
                        view.saved(&saved, picker.active_library.borrow().as_ref());
                    }
                    picker.stream.set(Some(stream));
                    picker.next();
                }
                Ok(Reply::Opened(opened, saved)) => {
                    picker.apply_search_glyph(opened.search_glyph);
                    let needs_library = opened
                        .libraries
                        .first()
                        .is_none_or(|library| library.condition != "ready");
                    picker.active_library.replace(opened.libraries.into_iter().next());
                    if let Some(saved) = saved {
                        picker.file.take();
                        picker
                            .pending
                            .borrow_mut()
                            .retain(|input| matches!(input, Input::ReadSettings | Input::SetSearchGlyph(_)));
                        picker.search.set_text("");
                        if let Some(view) = picker.settings.get() {
                            view.saved(&saved, picker.active_library.borrow().as_ref());
                        }
                    }
                    picker.search.set_sensitive(true);
                    picker.library_extensions.replace(opened.library_extensions);
                    picker.format.load(&opened.formats, &picker.search);
                    picker.choose_library.set_visible(needs_library);
                    picker.choose_library.set_sensitive(true);
                    if picker.settings.get().is_none_or(|view| !view.is_visible()) {
                        if needs_library {
                            picker.choose_library.grab_focus();
                        } else if choosing_library {
                            picker.search.grab_focus();
                        }
                    }
                    picker.present_reply(opened.state, stream, SourceReply::None);
                }
                Ok(Reply::State(state)) => {
                    let action = if picker.presentation.get() != presentation
                        || picker.search_revision.get() != submitted_revision
                    {
                        if matches!(source_reply, SourceReply::Open(_)) {
                            picker.pending.borrow_mut().push_front(Input::CancelSource);
                        }
                        SourceReply::None
                    } else {
                        source_reply
                    };
                    picker.present_reply(state, stream, action);
                }
                Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                    picker.stream.set(Some(stream));
                    if reading_settings {
                        if let Some(view) = picker.settings.get() {
                            view.unavailable();
                        }
                    } else if changing_symbol {
                        if let Some(view) = picker.settings.get() {
                            view.rejected_symbol();
                        }
                    } else if choosing_library {
                        picker.choose_library.set_sensitive(true);
                        if let Some(view) = picker.settings.get().filter(|view| view.is_visible()) {
                            view.reject();
                        } else {
                            picker.show_library_problem();
                        }
                    } else if picker.search.text() == submitted_query {
                        picker.dismiss_sources();
                        let id = if copying {
                            "picker-copy-error"
                        } else {
                            "picker-native-request-failed"
                        };
                        picker.set_status(&word(id));
                    }
                    picker.next();
                }
                Err(_) => picker.disconnected(),
            }
        });
    }

    fn apply_search_glyph(&self, glyph: SearchGlyph) {
        self.search_glyph.set(glyph);
        set_search_mark(&self.search, adw::StyleManager::default().is_dark(), glyph);
    }

    fn present_reply(self: &Rc<Self>, state: State, stream: Stream, action: SourceReply) {
        if self.search.text() != state.query {
            self.stream.set(Some(stream));
            self.next();
            return;
        }

        self.format.confirm(state.format.as_deref(), &state.screen);
        self.citation
            .replace(state.citation.into_iter().map(|entry| entry.row.id).collect());
        let notice = state.notice.map(|notice| notice.text);
        let rows: Vec<_> = state.sections.into_iter().flat_map(|section| section.rows).collect();
        let highlight = state.highlight.and_then(|id| rows.iter().position(|row| row.id == id));
        self.accept_row_input.set(false);
        let results_changed = *self.rows.borrow() != rows;
        if results_changed {
            while let Some(child) = self.results.first_child() {
                self.results.remove(&child);
            }
            for row in &rows {
                let mark = row.search_row.as_ref().map(source::mark);
                if let Some(button) = &mark {
                    let id = row.id.clone();
                    button.connect_clicked(glib::clone!(
                        #[weak(rename_to = picker)]
                        self,
                        move |_| {
                            if picker.accept_row_input.get() {
                                picker.enqueue(Input::Highlight(id.clone()));
                                picker.enqueue(Input::ChooseSource(id.clone()));
                            }
                        }
                    ));
                }
                self.results.append(&make_row(row, mark.as_ref()));
            }
            self.rows.replace(rows);
        }
        let row = highlight.and_then(|index| self.results.row_at_index(index as i32));
        self.results.select_row(row.as_ref());
        self.accept_row_input.set(true);
        if self.chooser.purpose().is_none() {
            self.describe_result(row.as_ref());
        }
        if let Some((bounds, adjustment)) = row
            .and_then(|row| row.compute_bounds(&self.results))
            .zip(self.results.adjustment())
        {
            adjustment.clamp_page(f64::from(bounds.y()), f64::from(bounds.y() + bounds.height()));
        }

        let announce = notice.as_deref().is_some_and(|text| self.status.text() != text);
        let status = notice
            .as_deref()
            .or_else(|| state.screen.empty_text())
            .unwrap_or_default();
        self.set_status(status);
        if announce {
            self.announce_status();
        }
        let mut preview = state.preview;
        self.preview
            .set_text(preview.as_ref().map_or("", |preview| preview.text.as_str()));
        let needs_choice = self
            .chooser
            .update(preview.as_mut().and_then(|preview| preview.alternative.take()));
        let copy = state.screen.action("copy");
        if let Some(copy) = copy {
            self.copy.set_label(&copy.label);
        }
        let ticket = preview.filter(|_| !needs_choice && copy.is_some_and(|copy| copy.enabled));
        self.copy.set_sensitive(needs_choice || ticket.is_some());
        if results_changed && let Some(window) = self.search.root().and_downcast::<adw::ApplicationWindow>() {
            // GTK retains the last window height. Fit the new list without
            // resizing the window when only the selected row changes.
            window.set_default_size(window.default_width(), -1);
        }
        self.ticket.replace(ticket);
        match action {
            SourceReply::Open(item) => {
                self.show_sources(Some(item), source::Purpose::Preview);
            }
            SourceReply::Selected(item) => {
                if let Some(purpose) = self.chooser.purpose()
                    && !self.show_sources(Some(item), purpose)
                {
                    self.dismiss_sources();
                    if purpose == source::Purpose::Deliver && self.ticket.borrow().is_some() {
                        self.pending.borrow_mut().push_front(Input::Copy);
                    }
                }
            }
            SourceReply::Redraw => {
                self.pending.borrow_mut().retain(|input| !matches!(input, Input::Copy));
                self.show_sources(None, source::Purpose::Deliver);
            }
            SourceReply::None => {}
        }
        self.stream.set(Some(stream));
        self.next();
    }

    fn describe_result(&self, row: Option<&gtk::ListBoxRow>) {
        if let Some(row) = row {
            self.search
                .update_relation(&[gtk::accessible::Relation::ActiveDescendant(row.upcast_ref())]);
        } else {
            self.search.reset_relation(gtk::AccessibleRelation::ActiveDescendant);
        }
    }

    fn announce_status(&self) {
        let text = self.status.text();
        if !text.is_empty() {
            self.search.announce(&text, gtk::AccessibleAnnouncementPriority::Medium);
        }
    }

    fn set_status(&self, text: &str) {
        self.status.set_text(text);
        self.status.set_visible(!text.is_empty());
    }

    fn disconnected(&self) {
        drop(self.stream.take());
        if let Some(process) = self.process.take() {
            process.close();
        }
        self.pending.borrow_mut().clear();
        self.active_library.take();
        self.dismiss_sources();
        self.chooser.update(None);
        self.ticket.take();
        self.preview.set_text("");
        self.copy.set_sensitive(false);
        if let Some(view) = self.settings.get() {
            view.unavailable();
        }
        self.choose_library.set_sensitive(false);
        self.search.set_sensitive(false);
        self.format.button.set_sensitive(false);
        self.set_status(&word("picker-native-engine-disconnected"));
    }
}

fn make_row(row: &Row, mark: Option<&gtk::Button>) -> gtk::ListBoxRow {
    let byline = row.bylines.first().map_or("", String::as_str);
    let date = row.date();
    let title = row.title.as_deref().unwrap_or_default();
    let title = if title.is_empty() && byline.is_empty() && date.is_none() {
        word("picker-native-untitled")
    } else {
        title.to_owned()
    };
    let title = gtk::Label::builder()
        .label(&title)
        .wrap(true)
        .xalign(0.0)
        .visible(!title.is_empty())
        .build();
    let byline_label = gtk::Label::builder()
        .label(byline)
        .ellipsize(pango::EllipsizeMode::End)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["dim-label"])
        .build();
    let date_label = gtk::Label::builder()
        .label(date.unwrap_or_default())
        .ellipsize(pango::EllipsizeMode::End)
        .max_width_chars(20)
        .visible(date.is_some())
        .css_classes(["dim-label", "numeric"])
        .build();
    if let Some(date) = date {
        date_label.set_tooltip_text(Some(date));
        date_label.update_property(&[gtk::accessible::Property::Label(date)]);
    }
    let metadata = gtk::Box::builder()
        .spacing(12)
        .visible(!byline.is_empty() || date.is_some() || mark.is_some())
        .build();
    metadata.append(&byline_label);
    if let Some(mark) = mark {
        metadata.append(mark);
    }
    metadata.append(&date_label);
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(12)
        .margin_end(12)
        .build();
    content.append(&title);
    content.append(&metadata);
    let row = gtk::ListBoxRow::builder().focusable(false).child(&content).build();
    row.update_relation(&[gtk::accessible::Relation::LabelledBy(&[
        title.upcast_ref(),
        byline_label.upcast_ref(),
        date_label.upcast_ref(),
    ])]);
    row
}

fn set_search_mark(search: &gtk::Entry, dark: bool, glyph: SearchGlyph) {
    let position = gtk::EntryIconPosition::Primary;
    match glyph {
        SearchGlyph::Magnifier => {
            search.set_icon_from_icon_name(position, Some("system-search-symbolic"));
            return;
        }
        SearchGlyph::None => {
            search.set_icon_from_icon_name(position, None);
            return;
        }
        SearchGlyph::Bird => (),
    }
    let artwork: &[u8] = if dark {
        include_bytes!("../../../brand/exports/png/ibis-mark-on-dark-512.png")
    } else {
        include_bytes!("../../../brand/exports/png/ibis-mark-512.png")
    };
    let bytes = glib::Bytes::from_static(artwork);
    let stream = gio::MemoryInputStream::from_bytes(&bytes);
    if let Ok(mark) = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(&stream, 32, 32, true, gio::Cancellable::NONE) {
        let texture = gdk::Texture::for_pixbuf(&mark);
        search.set_icon_from_paintable(position, Some(&texture));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn row_ellipsizes_a_long_literal_date_but_keeps_the_full_label_and_tooltip() {
        let literal_date = "The first week of spring in the year the imaginary city opened its lantern gardens";
        let reference = Row {
            id: ItemRef {
                library: ibis_core::contract::LibraryId::new("invented").unwrap(),
                key: "lanterns".into(),
            },
            title: Some("Lantern gardens".into()),
            bylines: vec!["Imani Vale".into()],
            year: None,
            date_text: Some(literal_date.into()),
            search_row: None,
        };
        let row = make_row(&reference, None);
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
        assert!(gtk::test_accessible_has_property(&date, gtk::AccessibleProperty::Label));
        assert!(gtk::test_accessible_has_relation(
            &row,
            gtk::AccessibleRelation::LabelledBy
        ));
    }
}

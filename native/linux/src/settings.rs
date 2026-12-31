mod app_row;
pub(crate) mod login;
mod obsidian;
mod search;
pub mod updates;
mod welcome;

pub use welcome::Welcome;

use crate::Compositor;
use crate::engine::{Process, Stream, absolute_filename};
use crate::layout_tokens::{SETTINGS_SIDEBAR, SETTINGS_WIDTH, design};
use crate::word;
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use ibis_core::contract::diagnostics::{DiagnosticsRequest, ShellFacts};
use ibis_core::contract::settings::{
    PickerSize, Preference, PreferenceValue, SettingsAct as Act, SettingsChangeRequest as Change,
    SettingsDetailAction as Effect, SettingsDetailTarget, SettingsFileKind, SettingsFilePicker, SettingsFileRequest,
    SettingsLibrarySourceId, SettingsLibrarySources, SettingsLine, SettingsManagerLine, SettingsPart as Part,
    SettingsReadRequest, SettingsResult, SettingsScreen, SettingsSlot, SettingsTab, SettingsTextKind, TextSize,
};
use ibis_core::contract::system_actions::{
    IntegrationAction, IntegrationButton, IntegrationResult, MaintenanceAction, MaintenanceOutcome, MaintenanceRequest,
    MaintenanceResult,
};
use ibis_engine::catalogue;
use ibis_engine::picker::layout::picker_frame;
use ibis_engine::settings::declaration::{
    Action, Binding, Capability, Condition, Control, Declaration, Native, PageId, Platform, Row, RowId, WritingApp,
};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::Path;
use std::rc::Rc;

// Rows may move or disappear between replies. Match the row and its control, not its position.
type FocusTarget = (String, usize, glib::WeakRef<gtk::Widget>);

#[derive(Default)]
struct Focus {
    controls: RefCell<Vec<FocusTarget>>,
}

impl Focus {
    fn track(&self, id: &str, index: usize, widget: &impl IsA<gtk::Widget>) {
        self.controls
            .borrow_mut()
            .push((id.into(), index, widget.as_ref().downgrade()));
    }

    fn current(&self, rows: &impl IsA<gtk::Widget>) -> Option<(String, usize)> {
        let focus = rows.root()?.focus()?;
        let controls = self.controls.borrow();
        std::iter::successors(Some(focus), gtk::Widget::parent).find_map(|widget| {
            controls.iter().find_map(|(id, index, weak)| {
                (weak.upgrade().as_ref() == Some(&widget)).then(|| (id.clone(), *index))
            })
        })
    }

    fn widget(&self, id: &str, index: usize) -> Option<gtk::Widget> {
        self.controls
            .borrow()
            .iter()
            .find(|(row, i, _)| row == id && *i == index)?
            .2
            .upgrade()
    }

    fn restore(&self, key: Option<(String, usize)>) {
        if let Some((id, index)) = key
            && let Some(widget) = self.widget(&id, index).filter(|w| w.is_mapped())
        {
            widget.grab_focus();
        }
    }
}

fn clicked<T: 'static>(button: &gtk::Button, owner: &Rc<T>, action: impl Fn(&Rc<T>) + 'static) {
    let weak = Rc::downgrade(owner);
    button.connect_clicked(move |_| {
        if let Some(view) = weak.upgrade() {
            action(&view);
        }
    });
}

type Reveal = (RowId, Option<adw::SwitchRow>);
pub enum Desktop<'a> {
    ChooseLibrary,
    ReloadLibrary,
    Paste(bool),
    Saved(&'a SettingsResult),
    Diagnostics(&'a str),
}

#[derive(Default)]
struct After {
    chosen: Option<String>,
    quit: Option<Box<dyn FnOnce()>>,
}

type Location = (PageId, Option<SettingsDetailTarget>);
type Connection = (Process, Stream);

pub struct Settings {
    window: adw::Window,
    toast: adw::ToastOverlay,
    sidebar: search::Sidebar,
    body: gtk::Box,
    scroll: gtk::ScrolledWindow,
    title: adw::WindowTitle,
    back: gtk::Button,
    filter: gtk::SearchEntry,
    number: Cell<u64>,
    session: Cell<u64>,
    location: RefCell<Option<Location>>,
    positions: RefCell<HashMap<Location, Position>>,
    /// Where the page belongs until its new list is laid out.
    placing: Cell<Option<f64>>,
    drawing: Cell<bool>,
    turns: tokio::sync::Mutex<()>,
    connection: RefCell<Option<Connection>>,
    declaration: Rc<Declaration>,
    desktop: Rc<dyn Fn(Desktop) -> bool>,
    shell: ShellFacts,
    focus: Focus,
    fields: RefCell<HashMap<String, Rc<Field>>>,
    folds: RefCell<Vec<adw::ExpanderRow>>,
    detach: RefCell<Vec<Box<dyn FnOnce()>>>,
    editors: RefCell<Vec<Editor>>,
    native: HashMap<RowId, adw::ActionRow>,
    additions: adw::ActionRow,
    pub library: LibraryRow,
    search_grants: Rc<crate::system_search::Grants>,
    sample: gtk::ListBox,
    sample_frame: adw::Clamp,
    paste_access: Option<PasteAccess>,
    recording: Cell<Option<RowId>>,
    pressed: gtk::EventControllerKey,
    update_status: glib::WeakRef<adw::ActionRow>,
    portal: Option<gtk::Label>,
    asked: Cell<bool>,
}

// Retain the active control and its entire path to the window. All
// other actions on the same row are rebuilt with the new screen number.
struct Editor {
    id: String,
    kind: Option<SettingsTextKind>,
    group: adw::PreferencesGroup,
    fold: Option<adw::ExpanderRow>,
    list: gtk::ListBox,
    row: adw::ActionRow,
    actions: gtk::Box,
}

impl Editor {
    fn belongs_to(&self, section: &ibis_core::contract::settings::SettingsSection) -> bool {
        section.collapsed == self.fold.is_some()
            && section
                .rows
                .iter()
                .any(|line| editor(line) == Some((&self.id, self.kind)))
    }
}

fn editor(line: &SettingsLine) -> Option<(&str, Option<SettingsTextKind>)> {
    line.parts.iter().find_map(|part| match part {
        Part::Field { id, typed, .. } => Some((id.as_str(), Some(*typed))),
        Part::Choice {
            id, segmented: false, ..
        } => Some((id.as_str(), None)),
        _ => None,
    })
}

struct Field {
    entry: gtk::Entry,
    original: RefCell<String>,
    sending: Cell<bool>,
    composing: Cell<bool>,
    secret: bool,
}

pub enum LibraryChoice {
    /// A library file, or a folder of PDFs.
    File(String),
    /// A new, empty `.bib` at this path.
    New(String),
    Zotero,
    /// The previous Nightly's Zotero choice, offered once.
    PreviousZotero,
    /// zotero.org without the Zotero app: its Settings page holds the key and libraries.
    ZoteroWeb,
}

async fn confirm_reset(window: &adw::Window) -> bool {
    let dialog = adw::AlertDialog::new(
        Some(&word("settings-reset-all-confirm")),
        Some(&word("settings-reset-all-confirm-line")),
    );
    dialog.add_responses(&[
        ("cancel", &word("writing-cancel")),
        ("reset", &word("settings-reset-all-confirm-button")),
    ]);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.set_response_appearance("reset", adw::ResponseAppearance::Destructive);
    dialog.choose_future(Some(window)).await == "reset"
}
async fn integration(action: IntegrationAction) -> IntegrationResult {
    crate::engine::system_call(move |stream| stream.integration(action))
        .await
        .unwrap_or_else(|status| IntegrationResult {
            status,
            ..Default::default()
        })
}

fn integration_row(
    app: WritingApp,
    row: &Row,
    words: &BTreeMap<&'static str, String>,
    window: &adw::Window,
) -> adw::ActionRow {
    match app {
        WritingApp::Obsidian => obsidian::row(row, words, window),
        WritingApp::LibreOffice => app_row::row(row, words, window, IntegrationAction::LibreOfficeStatus {}),
        WritingApp::GoogleDocs => app_row::row(row, words, window, IntegrationAction::GoogleDocsStatus {}),
        WritingApp::Word => unreachable!("desktop Word is only declared on Mac and Windows"),
    }
}

fn integration_dialog(title: &str, group: &adw::PreferencesGroup) -> adw::Dialog {
    let page = adw::PreferencesPage::new();
    page.add(group);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&page));
    adw::Dialog::builder()
        .title(title)
        .content_width(560)
        .content_height(480)
        .child(&toolbar)
        .build()
}

/// The engine's dialog; true when its confirm button was chosen.
async fn show_maintenance(window: &adw::Window, result: &MaintenanceResult) -> bool {
    let dialog = adw::AlertDialog::new(Some(&result.title), Some(&result.message));
    dialog.add_response("dismiss", &result.dismiss);
    dialog.set_close_response("dismiss");
    dialog.set_default_response(Some("dismiss"));
    if let Some(confirm) = &result.confirm {
        dialog.add_response("confirm", confirm);
        if result.action == MaintenanceAction::Uninstall {
            dialog.set_response_appearance("confirm", adw::ResponseAppearance::Destructive);
        }
    }
    let chosen = dialog.choose_future(Some(window)).await;
    result.confirm.is_some() && chosen == "confirm"
}

impl Settings {
    pub fn new(
        parent: &adw::ApplicationWindow,
        declaration: Rc<Declaration>,
        select: impl Fn(LibraryChoice) + 'static,
        shell: ShellFacts,
        desktop: impl Fn(Desktop) -> bool + 'static,
        allow_paste: impl Fn(&gtk::Window) + 'static,
    ) -> Rc<Self> {
        let window = adw::Window::builder()
            .title(word("shortcuts-command-settings"))
            .transient_for(parent)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .default_width(crate::layout_tokens::SETTINGS_WIDTH as i32)
            .default_height(crate::layout_tokens::SETTINGS_HEIGHT as i32)
            .width_request(crate::layout_tokens::SETTINGS_MIN_WIDTH as i32)
            .height_request(crate::layout_tokens::SETTINGS_MIN_HEIGHT as i32)
            .build();
        window.set_application(parent.application().as_ref());
        crate::keys::close_on_escape(&window);

        let select: Rc<dyn Fn(LibraryChoice)> = Rc::new(select);
        let additions = adw::ActionRow::builder().visible(false).use_markup(false).build();
        let review = gtk::Button::builder()
            .label(word("picker-native-review-additions"))
            .action_name("app.review-ai-additions")
            .valign(gtk::Align::Center)
            .build();
        additions.add_suffix(&review);
        additions.set_activatable_widget(Some(&review));
        let mut library = None;
        let search_grants = crate::system_search::Grants::new();
        let sample = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["ibis-results"])
            .build();
        let sample_frame = adw::Clamp::builder().child(&sample).build();
        let mut paste_access = None;
        let allow_paste = Rc::new(allow_paste);
        let mut portal = None;

        let desktop: Rc<dyn Fn(Desktop) -> bool> = Rc::new(desktop);
        let mut native = HashMap::new();
        // Keep desktop integrations alive across redraws during permission requests.
        for row in declaration.pages.iter().flat_map(|p| &p.groups).flat_map(|g| &g.rows) {
            let rendered = match row.control {
                Control::Shortcut { .. } if matches!(row.binding, Binding::Command) => continue,
                Control::Shortcut { .. } => opening_shortcut(row, &declaration.words),
                Control::Library { choose } => {
                    let act = desktop.clone();
                    let view = LibraryRow::new(row, &declaration.words, Rc::clone(&select));
                    let button = action_button(&declaration.words[choose]);
                    button.connect_clicked(move |_| {
                        act(Desktop::ChooseLibrary);
                    });
                    view.row.add_suffix(&button);
                    activate_button(&view.row, &button);
                    let rendered = view.row.clone();

                    library = Some(view);
                    rendered
                }

                Control::Integration { app } => integration_row(app, row, &declaration.words, &window),
                _ => match row.binding {
                    Binding::Native { ref key } => match key {
                        Native::LoginItem => login::row(row, &declaration.words, &window),
                        Native::PasteAccess => {
                            let access = PasteAccess::new(row, &declaration.words, &window, allow_paste.clone());
                            let shown = access.row.clone();
                            paste_access = Some(access);
                            shown
                        }
                        Native::ShortcutPortal => {
                            let shown = action_row(row, &declaration.words);
                            portal = Some(link_suffix(&shown));
                            shown
                        }
                        _ => continue,
                    },
                    _ => continue,
                },
            };
            if let Some(key) = &row.settings_key {
                key_menu(rendered.upcast_ref(), key.to_string());
            }
            native.insert(row.id, rendered);
        }
        let body = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_SECTION);
        body.add_css_class("ibis-page");
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&adw::Clamp::builder().child(&body).build())
            .vexpand(true)
            .build();
        let title = adw::WindowTitle::new("", "");
        let header = adw::HeaderBar::builder().title_widget(&title).build();
        let back = gtk::Button::builder()
            .icon_name("go-previous-symbolic")
            .tooltip_text(word("onboarding-back"))
            .visible(false)
            .build();
        header.pack_start(&back);
        let filter = gtk::SearchEntry::builder()
            .visible(false)
            .margin_start(design::GAP_GROUP)
            .margin_end(design::GAP_GROUP)
            .build();
        let content = adw::ToolbarView::new();
        content.add_top_bar(&header);
        content.add_top_bar(&filter);
        content.set_content(Some(&scroll));
        let sidebar = search::Sidebar::new(&window, &content);
        let toast = adw::ToastOverlay::new();
        toast.set_child(Some(&sidebar.split));
        window.set_content(Some(&toast));
        let view = Rc::new(Self {
            window,
            toast,
            sidebar,
            body,
            scroll,
            title,
            back,
            filter,
            desktop,
            shell,
            native,
            recording: Cell::new(None),
            pressed: gtk::EventControllerKey::new(),
            update_status: Default::default(),
            portal,
            additions,
            declaration,
            search_grants,
            sample,
            sample_frame,
            paste_access,
            library: library.expect("Linux declares a library"),
            location: Default::default(),
            positions: Default::default(),
            placing: Default::default(),
            number: Cell::new(0),
            session: Cell::new(0),
            drawing: Cell::new(false),
            asked: Cell::new(false),
            turns: Default::default(),
            connection: Default::default(),
            fields: Default::default(),
            focus: Default::default(),
            detach: Default::default(),
            editors: Default::default(),
            folds: Default::default(),
        });
        view.connect_search();
        view.connect_recorder();
        clicked(&view.back, &view, |view| {
            view.act(Act::Back {
                screen: view.number.get(),
            })
        });
        view.filter.connect_search_changed(glib::clone!(
            #[weak]
            view,
            move |field| {
                if field.is_mapped() && !view.drawing.get() {
                    view.act(Act::Filter {
                        query: field.text().into(),
                    });
                }
            }
        ));
        for (id, shown) in &view.native {
            if let Some(target) = view.row(*id).and_then(|r| r.target) {
                shown.connect_activated(glib::clone!(
                    #[weak]
                    view,
                    move |_| view.open_page(target)
                ));
            }
        }
        view.window.connect_is_active_notify(glib::clone!(
            #[weak]
            view,
            move |window| {
                if window.is_active() && view.asked.take() {
                    glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || view.act(Act::Refresh {}));
                }
            }
        ));
        view.connect_hidden(glib::clone!(
            #[weak]
            view,
            move || {
                view.record(None);
                for field in view.fields.borrow().values().filter(|f| f.secret) {
                    field.entry.set_text("");
                }
            }
        ));
        view
    }

    fn row(&self, id: RowId) -> Option<&Row> {
        self.declaration
            .pages
            .iter()
            .flat_map(|p| &p.groups)
            .flat_map(|g| &g.rows)
            .find(|row| row.id == id)
    }
    fn supports(&self, row: &Row) -> bool {
        match row.binding {
            // Only a desktop that asks before one app types in another has this row.
            Binding::Native {
                key: Native::PasteAccess,
            } => Compositor::current().uses_keyboard_portal(),
            _ => {
                row.capability != Capability::ClipboardRestore
                    || crate::give_back::supported(&gtk::prelude::WidgetExt::display(&self.window))
            }
        }
    }
    pub fn set_ai_additions(&self, label: Option<&str>) {
        self.additions.set_title(label.unwrap_or_default());
        if let Some(button) = self.additions.activatable_widget() {
            button.update_property(&[gtk::accessible::Property::Description(label.unwrap_or_default())]);
        }
        self.additions.set_visible(label.is_some());
    }

    pub fn open_page(self: &Rc<Self>, page: PageId) {
        self.act(Act::Show { page, detail: None });
    }
    pub fn open_detail(self: &Rc<Self>, page: PageId, target: SettingsDetailTarget) {
        self.act(Act::Show {
            page,
            detail: Some(target),
        });
    }
    pub fn present(self: &Rc<Self>, shortcut: Option<&str>) {
        if !self.window.is_visible() {
            self.open_page(PageId::General);
        }
        self.set_shortcut(shortcut);
        self.library.loading();
        self.window.present();
    }

    pub fn connect_hidden(&self, hidden: impl Fn() + 'static) {
        self.window.connect_hide(move |_| hidden());
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    pub fn window(&self) -> &adw::Window {
        &self.window
    }

    pub fn toasts(&self) -> &adw::ToastOverlay {
        &self.toast
    }

    pub fn copy_diagnostics(&self, text: &str) {
        self.window.clipboard().set_text(text);
        self.toast
            .add_toast(adw::Toast::new(&word("picker-native-diagnostics-copied")));
    }

    pub fn set_shortcut(&self, status: Option<&str>) {
        for id in [RowId::GeneralShortcut, RowId::Shortcut] {
            if let Some(row) = self.native.get(&id) {
                show_shortcut(row, status);
            }
        }
    }

    /// The shortcut the desktop approved, beside the approval row.
    pub fn set_live_shortcut(&self, shortcut: Option<&str>) {
        if let Some(portal) = &self.portal {
            let label = if Compositor::current() == Compositor::Hyprland {
                word("shortcuts-hyprland-manual")
            } else {
                shortcut.map_or_else(|| word("shortcuts-not-assigned"), str::to_owned)
            };
            portal.set_label(&label);
        }
    }

    pub fn saved(self: &Rc<Self>, state: &SettingsResult) {
        let row = &state.appearance_sample;
        let icon = state
            .preferences
            .show_item_type
            .then(|| crate::icons::type_icon(row.kind, row.item_type.as_deref()));
        let (view, _) = crate::picker::rows::reference_row(row, None, icon, false, state.preferences.density);
        view.set_activatable(false);
        view.set_focusable(false);
        self.sample.remove_all();
        self.sample.append(&view);
        // Preview the relative frame width within the Settings page at reading size.
        let frame = picker_frame(Platform::Linux, state.preferences.picker_size);
        let largest = picker_frame(Platform::Linux, PickerSize::Large);
        let page_width = SETTINGS_WIDTH - SETTINGS_SIDEBAR - 2 * design::GAP_SECTION as u32;
        let width = (page_width * frame.width / largest.width) as i32;
        self.sample_frame.set_maximum_size(width);
        self.sample_frame.set_tightening_threshold(width);
        let sample_size = if state.preferences.text_size == TextSize::Default {
            state.preferences.picker_size
        } else {
            PickerSize::Standard
        };
        crate::icons::apply_picker_type(&self.sample, sample_size);
        crate::picker::rows::apply_result_style(
            &self.sample,
            &self.window,
            state.preferences.density,
            state.preferences.text_size,
        );
        self.library.saved(state);
        self.search_grants.refresh();

        if self.is_visible() {
            self.act(Act::Refresh {});
        }
    }
    pub fn unavailable(&self) {
        self.library.unavailable();
    }
    pub fn paste_access(&self, enabled: bool, ready: bool) {
        if let Some(access) = &self.paste_access {
            access.update(enabled, ready);
        }
    }

    fn act(self: &Rc<Self>, input: Act) {
        self.submit(input, None);
    }

    fn submit(self: &Rc<Self>, input: Act, reveal: Option<Reveal>) {
        if self.drawing.get() {
            return;
        }
        let field = match &input {
            Act::Enter { id, .. } => self.fields.borrow().get(id).cloned(),
            _ => None,
        };
        let view = self.clone();
        let session = self.session.get();
        glib::spawn_future_local(async move {
            // Include the chooser and Finished in the turn. Another request on this
            // connection must never consume a pending effect.
            let _guard = view.turns.lock().await;
            // Never submit a replacement entry under an old field's ID.
            if let Act::Enter { id, .. } = &input
                && !view
                    .fields
                    .borrow()
                    .get(id)
                    .zip(field.as_ref())
                    .is_some_and(|(live, asked)| Rc::ptr_eq(live, asked))
            {
                return;
            }
            let result = if session != view.session.get() && !matches!(input, Act::Show { .. } | Act::Refresh {}) {
                Err(failure())
            } else {
                view.turn(input, reveal, field.as_deref()).await
            };
            if let Some(field) = field {
                field.sending.set(false);
                field.entry.set_editable(true);
            }
            if let Err(error) = result {
                view.toast.add_toast(adw::Toast::new(&error));
            }
        });
    }

    async fn call<T: Send + 'static>(
        &self,
        call: impl FnOnce(&mut Stream) -> io::Result<T> + Send + 'static,
    ) -> Result<T, String> {
        let Some((process, mut stream)) = self.connection.take() else {
            return Err(failure());
        };
        let (stream, result) = gio::spawn_blocking(move || {
            let result = call(&mut stream);
            (stream, result)
        })
        .await
        .map_err(|_| failure())?;
        if !process.lost() {
            self.connection.replace(Some((process, stream)));
        }
        result.map_err(|e| {
            if e.get_ref().is_some_and(|cause| cause.is::<crate::engine::Refusal>()) {
                e.to_string()
            } else {
                failure()
            }
        })
    }

    async fn ask(&self, input: Act) -> Result<SettingsScreen, String> {
        self.call(move |stream| stream.request_settings_read(&SettingsReadRequest::Act { input }))
            .await?
            .screen
            .ok_or_else(failure)
    }

    async fn turn(
        self: &Rc<Self>,
        mut input: Act,
        reveal: Option<Reveal>,
        field: Option<&Field>,
    ) -> Result<(), String> {
        let reconnect = self.connection.borrow().as_ref().is_none_or(|(p, _)| p.lost());
        let resume = reconnect && matches!(input, Act::Refresh {});
        if reconnect {
            // A new engine can reuse screen numbers. Only open a page on it.
            if !matches!(input, Act::Show { .. } | Act::Refresh {}) {
                return Err(failure());
            }
            if resume {
                let (page, detail) = self.location.borrow().clone().unwrap_or((PageId::General, None));
                input = Act::Show { page, detail };
            }
            let connection = Process::start().map_err(|_| failure())?;
            self.session.set(connection.0.id());
            self.number.set(0);
            self.connection.replace(Some(connection));
        }
        match &input {
            Act::Press { screen, .. } | Act::Back { screen } | Act::Record { screen, .. }
                if *screen != self.number.get() =>
            {
                return Ok(());
            }
            Act::Filter { query } if !self.filter.is_visible() || self.filter.text().as_str() != query => return Ok(()),
            _ => (),
        }
        let navigating = !resume && matches!(input, Act::Show { .. } | Act::Back { .. });
        let mut next = self.ask(input.clone()).await?;
        if reconnect && let Some((process, _)) = self.connection.borrow().as_ref() {
            let (lost, id, weak) = (process.when_lost(), process.id(), Rc::downgrade(self));
            glib::spawn_future_local(async move {
                if lost.await.is_ok()
                    && let Some(view) = weak.upgrade()
                    && view.is_visible()
                    && view.session.get() == id
                {
                    view.act(Act::Refresh {});
                }
            });
        }
        if resume && next.search.is_some() && !self.filter.text().is_empty() {
            next = self
                .ask(Act::Filter {
                    query: self.filter.text().into(),
                })
                .await?;
        }
        if let Some(effect) = next.effect.take() {
            let mut after = After::default();
            let result = self.perform(effect, field, &mut after).await;
            let success = matches!(result, Ok(true));
            if success
                && let Some(field) = field
                && let Act::Enter { text, .. } = &input
                && !field.secret
                && field.entry.text().trim() == text
            {
                field.original.replace(field.entry.text().to_string());
            }
            let finished = self
                .ask(Act::Finished {
                    screen: next.number,
                    success,
                    chosen: after.chosen,
                })
                .await;
            if let Some(quit) = after.quit {
                quit();
            }
            if let Err(error) = result {
                self.toast.add_toast(adw::Toast::new(&error));
            }
            next = match finished {
                Ok(screen) => screen,
                Err(error) if self.connection.borrow().is_some() => {
                    // A refused report leaves the previous detail live. Refresh only the drawing.
                    self.toast.add_toast(adw::Toast::new(&error));
                    self.ask(Act::Refresh {}).await?
                }
                Err(error) => return Err(error),
            };
        }
        if !next.working {
            self.draw(next, navigating, reveal);
        }
        Ok(())
    }

    async fn change(&self, request: Change) -> Result<bool, String> {
        let history = matches!(request, Change::ClearHistory {});
        if let Change::Set {
            key: Preference::Paste,
            value: PreferenceValue::Switch(on),
        } = &request
        {
            (self.desktop)(Desktop::Paste(*on));
        }
        self.asked.set(matches!(request, Change::AskZotero {}));
        let state = self
            .call(move |stream| stream.request_settings_change(&request))
            .await?;
        // Finished already redraws this window. Let the picker apply the saved
        // appearance, permissions and Undo without asking for a second screen.
        self.drawing.set(true);
        (self.desktop)(Desktop::Saved(&state));
        self.drawing.set(false);
        if history {
            let _ = self.window.activate_action("app.cited-changed", None);
        }
        if let Some(notice) = state.notice.filter(|_| state.reset_undo.is_none()) {
            self.toast.add_toast(adw::Toast::new(&notice));
        }
        Ok(true)
    }

    async fn perform(&self, effect: Effect, field: Option<&Field>, after: &mut After) -> Result<bool, String> {
        match effect {
            Effect::Command {
                update: Some(update), ..
            } => {
                if let Some(status) = self.update_status.upgrade() {
                    if let Some(group) = status.ancestor(adw::PreferencesGroup::static_type()) {
                        group.set_sensitive(false);
                    }
                    if let Some(waiting) = update.waiting {
                        status.set_subtitle(&waiting);
                    }
                }
                let restart = match update.request {
                    Some(request) => self.call(move |s| s.request_app_updates(&request)).await?.restart,
                    None => true,
                };
                if restart {
                    let app = self.window.application().ok_or_else(failure)?;
                    after.quit = Some(Box::new(move || updates::relaunch(&app)));
                }
            }
            Effect::Command { row, update: None } => {
                let Some(Binding::Action { key }) = self.row(row).map(|r| &r.binding) else {
                    return Err(failure());
                };
                match key {
                    Action::ReloadLibrary => return Ok((self.desktop)(Desktop::ReloadLibrary)),
                    Action::ResetSettings => {
                        if !confirm_reset(&self.window).await {
                            return Ok(false);
                        }
                        return self.change(Change::ResetAll {}).await;
                    }
                    Action::OpenSettingsFile => {
                        let file = self.call(|s| s.request_settings_file(&SettingsFileRequest {})).await?;
                        return Ok(gtk::FileLauncher::new(Some(&gio::File::for_path(&file.path)))
                            .launch_future(Some(&self.window))
                            .await
                            .is_ok());
                    }
                    Action::RepairIbis => return self.maintain(MaintenanceAction::Repair, after).await,
                    Action::RemoveIbis => return self.maintain(MaintenanceAction::Uninstall, after).await,
                    Action::CopyDiagnostics | Action::OpenLanguageSettings => return Err(failure()),
                }
            }
            Effect::Change { mut request, .. } => {
                if let Some(field) = field.filter(|f| f.secret) {
                    let Change::Enter { entry, text } = &mut request else {
                        return Err(failure());
                    };
                    if entry.typed() != SettingsTextKind::Secret || field.entry.text().trim().is_empty() {
                        return Ok(false);
                    }
                    *text = Some(field.entry.text().trim().to_owned());
                    field.entry.set_text("");
                }
                return self.change(request).await;
            }
            Effect::Agent { request } => {
                let reply = self.call(move |s| s.request_settings_ai_change(&request)).await?;
                if let Some(note) = reply.outcome {
                    self.toast.add_toast(adw::Toast::new(&note));
                }
            }
            Effect::Copy { text } => self.window.clipboard().set_text(&text),
            Effect::CopyDiagnostics {} => {
                let shell = Some(self.shell.clone());
                let report = self
                    .call(move |s| s.request_diagnostics_report(&DiagnosticsRequest { shell }))
                    .await?;
                if !(self.desktop)(Desktop::Diagnostics(&report.text)) {
                    return Err(failure());
                }
            }
            Effect::OpenLink { url } => gtk::UriLauncher::new(&url)
                .launch_future(Some(&self.window))
                .await
                .map_err(|_| failure())?,
            Effect::Reveal { path } => {
                let path = Path::new(&path);
                let folder = if path.is_dir() {
                    path
                } else {
                    path.parent().ok_or_else(failure)?
                };
                gtk::FileLauncher::new(Some(&gio::File::for_path(folder)))
                    .launch_future(Some(&self.window))
                    .await
                    .map_err(|_| failure())?;
            }
            Effect::PickFile { picker } => {
                let Some(file) = self.pick(&picker).await? else {
                    return Ok(false);
                };
                if let Some(entry) = picker.entry {
                    return self
                        .change(Change::Enter {
                            entry,
                            text: Some(file),
                        })
                        .await;
                }
                after.chosen = Some(file);
            }
            // Windows alone installs a user path. The engine consumes navigation.
            Effect::InstallUserPath { .. } | Effect::Page { .. } | Effect::Refresh {} | Effect::Navigate { .. } => {
                return Err(failure());
            }
        }
        Ok(true)
    }

    async fn pick(&self, picker: &SettingsFilePicker) -> Result<Option<String>, String> {
        let dialog = gtk::FileDialog::builder()
            .modal(true)
            .title(&picker.title)
            .accept_label(&picker.button)
            .build();
        dialog.set_initial_name(picker.name.as_deref());
        if !picker.extensions.is_empty() {
            dialog.set_default_filter(Some(&files_named(&picker.extensions)));
        }
        let window = Some(&self.window);
        let chosen = match picker.kind {
            SettingsFileKind::Open => dialog.open_future(window).await,
            SettingsFileKind::Save => dialog.save_future(window).await,
            SettingsFileKind::Folder => dialog.select_folder_future(window).await,
        };
        match file_choice(chosen) {
            FileChoice::Selected(path) => Ok(Some(path)),
            FileChoice::Dismissed => Ok(None),
            FileChoice::Unavailable => Err(failure()),
        }
    }

    async fn maintain(&self, action: MaintenanceAction, after: &mut After) -> Result<bool, String> {
        let call =
            move |apply| move |s: &mut Stream| s.request_system_maintenance(&MaintenanceRequest { action, apply });
        let plan = self.call(call(None)).await?;
        if !show_maintenance(&self.window, &plan).await {
            return Ok(false);
        }
        let done = self.call(call(Some(plan.plan))).await?;
        show_maintenance(&self.window, &done).await;
        let success = done.applied && !done.steps.iter().any(|step| step.outcome == MaintenanceOutcome::Failed);
        if success && done.action == MaintenanceAction::Uninstall {
            let _ = login::request(self.window.surface(), false, &done.title).await;
            if let Some(app) = self.window.application() {
                after.quit = Some(Box::new(move || app.activate_action("quit", None)));
            }
        }
        Ok(success)
    }

    // A working screen has no body. Only completed screens reach this function.
    fn draw(self: &Rc<Self>, screen: SettingsScreen, navigating: bool, reveal: Option<Reveal>) {
        self.drawing.set(true);
        let current = (screen.open, screen.detail);
        let previous = self.location.replace(Some(current.clone()));
        let same = previous.as_ref() == Some(&current) && !navigating;
        let focused = self.focus.current(&self.body);
        let adjustment = self.scroll.vadjustment();
        if let Some(previous) = previous {
            let expanded = self
                .folds
                .borrow()
                .iter()
                .filter(|fold| fold.is_expanded())
                .map(|f| f.title().to_string())
                .collect();
            self.positions.borrow_mut().insert(
                previous,
                Position {
                    focused,
                    // Emptying the list for a drawing that is not placed yet
                    // can leave the adjustment at the top.
                    offset: self.placing.get().unwrap_or_else(|| adjustment.value()),
                    expanded,
                },
            );
        }
        let position = self.positions.borrow_mut().remove(&current).unwrap_or_default();
        self.placing.set(Some(position.offset));
        let native_focus = self
            .window
            .root()
            .and_then(|root| root.focus())
            .filter(|w| w.is_ancestor(&self.body));
        self.number.set(screen.number);
        self.sidebar.select(screen.pages, screen.open);
        self.title.set_title(&screen.title);
        self.back.set_visible(screen.back);
        if !same {
            self.filter.set_text("");
            self.asked.set(false);
            self.record(None);
            self.sidebar.split.set_show_content(true);
        }
        self.filter.set_visible(screen.search.is_some());
        if let Some(prompt) = screen.search {
            self.filter.set_placeholder_text(Some(&prompt));
            self.filter
                .update_property(&[gtk::accessible::Property::Label(&prompt)]);
        }
        let mut retained = self.editors.take().into_iter().find(|old| {
            same && crate::redraw::active(&old.row) && screen.body.iter().any(|section| old.belongs_to(section))
        });
        for detach in self.detach.take() {
            detach();
        }
        for field in self.fields.borrow().values() {
            if let Some(parent) = field.entry.parent().and_downcast::<gtk::Box>()
                && !retained.as_ref().is_some_and(|old| old.actions == parent)
            {
                parent.remove(&field.entry);
            }
        }
        self.folds.borrow_mut().clear();
        self.focus.controls.borrow_mut().clear();
        let mut child = self.body.first_child();
        while let Some(widget) = child {
            child = widget.next_sibling();
            if !retained.as_ref().is_some_and(|old| old.group == widget) {
                self.body.remove(&widget);
            }
        }
        let mut target = None;
        let searched = reveal.is_some();
        let waits_for = reveal.as_ref().and_then(|(id, _)| {
            let Some(Condition::On { key }) = self.row(*id)?.enabled_when else { return None };
            let rows = self.declaration.pages.iter().flat_map(|page| &page.groups).flat_map(|group| &group.rows);
            let first = rows.into_iter().find(|row| matches!(row.binding, Binding::Preference { key: k } if k == key))?;
            Some((format!("{:?}", first.id), 1))
        });
        for section in screen.body {
            let mut kept = retained.take_if(|old| old.belongs_to(&section));
            let group = kept.as_ref().map(|old| old.group.clone()).unwrap_or_default();
            let fold = if section.collapsed {
                let title = section.title.unwrap_or_default();
                let fold = kept.as_ref().and_then(|old| old.fold.clone()).unwrap_or_default();
                fold.set_use_markup(false);
                fold.set_title(&title);
                fold.set_subtitle(section.footer.as_deref().unwrap_or_default());
                if kept.is_none() {
                    fold.set_expanded(position.expanded.contains(&title));
                    group.add(&fold);
                }
                self.focus.track(&title, 0, &fold);
                self.folds.borrow_mut().push(fold.clone());
                Some(fold)
            } else {
                group.set_title(section.title.as_deref().unwrap_or_default());
                group.set_description(section.footer.as_deref());
                None
            };
            if kept.is_none() {
                self.body.append(&group);
            } else if let Some(last) = self.body.last_child().filter(|w| *w != group) {
                self.body.reorder_child_after(&group, Some(&last));
            }
            // Own the list so rows can be inserted before a live editor
            // without removing it from an append-only PreferencesGroup.
            let list = if let Some(old) = &kept {
                let mut child = old.list.first_child();
                while let Some(widget) = child {
                    child = widget.next_sibling();
                    if widget != old.row {
                        old.list.remove(&widget);
                    }
                }
                Some(old.list.clone())
            } else if section.rows.iter().any(|line| editor(line).is_some()) {
                let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
                if let Some(fold) = &fold {
                    fold.add_row(&list);
                } else {
                    list.add_css_class("boxed-list");
                    group.add(&list);
                }
                Some(list)
            } else {
                None
            };
            let mut index = 0;
            let mut library = false;
            for line in section.rows {
                let origin = line.origin;
                if let Some(row) = origin.and_then(|id| self.row(id))
                    && !self.supports(row)
                {
                    continue;
                }
                let mut place = |widget: &gtk::Widget, keep: bool| {
                    if let Some(list) = &list
                        && widget.is::<gtk::ListBoxRow>()
                    {
                        if widget.parent().is_none() {
                            list.insert(widget, index);
                        }
                        index += 1;
                        if keep {
                            let (list, widget) = (list.clone(), widget.clone());
                            self.detach.borrow_mut().push(Box::new(move || list.remove(&widget)));
                        }
                        return;
                    }
                    if let Some(fold) = &fold {
                        fold.add_row(widget);
                    } else {
                        group.add(widget);
                    }
                    if keep {
                        let (group, fold, widget) = (group.clone(), fold.clone(), widget.clone());
                        self.detach.borrow_mut().push(Box::new(move || {
                            if let Some(fold) = fold {
                                fold.remove(&widget);
                            } else {
                                group.remove(&widget);
                            }
                        }));
                    }
                };
                let slot = match line.parts.as_slice() {
                    [Part::Native { slot }] => Some(slot),
                    _ => None,
                };
                let build = |line: SettingsLine, kept: &mut Option<Editor>| {
                    let key = editor(&line).map(|(id, kind)| (id.to_owned(), kind));
                    let old = kept.take_if(|old| editor(&line) == Some((&old.id, old.kind)));
                    let (row, actions) = self.line(line, old);
                    if let Some((id, kind)) = key {
                        self.editors.borrow_mut().push(Editor {
                            id,
                            kind,
                            group: group.clone(),
                            fold: fold.clone(),
                            list: list.clone().expect("editable group"),
                            row: row.clone(),
                            actions,
                        });
                    }
                    row.upcast()
                };
                let desktop = origin.and_then(|id| self.native.get(&id));
                let (widget, keep): (gtk::Widget, bool) = match slot {
                    Some(SettingsSlot::Brand) => {
                        let image = gtk::Image::builder()
                            .icon_name(crate::application_id())
                            .pixel_size(64)
                            .accessible_role(gtk::AccessibleRole::Presentation)
                            .build();
                        (image.upcast(), false)
                    }
                    Some(SettingsSlot::Sample) => (self.sample_frame.clone().upcast(), true),
                    Some(SettingsSlot::Additions) => (self.additions.clone().upcast(), true),
                    Some(SettingsSlot::Shortcut) if desktop.is_none() => (build(line, &mut kept), false),
                    Some(_) => {
                        let Some(row) = desktop else { continue };
                        row.set_sensitive(!line.disabled);
                        (row.clone().upcast(), true)
                    }
                    None => (build(line, &mut kept), false),
                };
                place(&widget, keep);
                if origin == Some(RowId::Library) {
                    place(self.library.problem.upcast_ref(), true);
                    library = true;
                }
                if origin == Some(RowId::SearchLibrary) {
                    place(self.search_grants.group.upcast_ref(), true);
                }
                if let Some(id) = origin {
                    self.focus.track(&format!("{id:?}"), 1, &widget);
                    if let Some((_, grant)) = reveal.as_ref().filter(|(wanted, _)| *wanted == id) {
                        if let Some(fold) = &fold {
                            fold.set_expanded(true);
                        }
                        let switch = widget
                            .downcast_ref::<adw::ActionRow>()
                            .and_then(|row| row.activatable_widget())
                            .filter(|control| control.is::<gtk::Switch>() && control.is_sensitive());
                        target = Some(grant.clone().map(|row| row.upcast()).or(switch).unwrap_or(widget));
                    }
                }
            }
            if library {
                self.body.append(&self.library.found);
                self.body.append(&self.library.manager);
            }
        }
        self.fields.borrow_mut().retain(|_, f| {
            f.entry.parent().is_some() || (!f.secret && f.entry.text().as_str() != *f.original.borrow())
        });
        self.drawing.set(false);
        // Wait until the new list has its height. A later turn or Tab wins.
        let number = screen.number;
        let session = self.session.get();
        // GTK gives the focus of a removed control to some other row before the idle
        // turn, and that would pass for a choice of the person. Give it back now.
        if native_focus.as_ref().is_some_and(|w| !w.is_mapped()) {
            self.focus.restore(position.focused.clone());
        }
        let fallback = self.window.root().and_then(|root| root.focus());
        glib::idle_add_local_once(glib::clone!(
            #[weak(rename_to = s)]
            self,
            move || {
                if s.number.get() != number {
                    return;
                }
                s.placing.set(None);
                if s.session.get() != session || !s.window.is_visible() {
                    return;
                }
                // A closing dialog, such as the one that records a key, also moves
                // the focus. Only a control chosen in this list keeps its own place.
                let focus = s.window.root().and_then(|root| root.focus());
                let moved = focus != fallback;
                if !moved || !focus.is_some_and(|w| w.is_ancestor(&s.body)) {
                    adjustment.set_value(position.offset);
                }
                // What the search asked for wins: the list of hits closes in this
                // turn, and GTK gives its focus to the first row of the page.
                if moved && !searched {
                    return;
                }
                if let Some(target) = target {
                    target.set_focusable(true);
                    // A row that waits for another one can't take the keyboard. That other one gets it.
                    if !target.grab_focus() && !target.child_focus(gtk::DirectionType::TabForward) {
                        s.focus.restore(waits_for);
                    }
                    if let Some(viewport) = s.scroll.child().and_downcast::<gtk::Viewport>()
                        && target.is_ancestor(&viewport)
                    {
                        viewport.scroll_to(&target, None);
                    }
                } else if let Some(widget) = native_focus.filter(|w| w.is_mapped()) {
                    // Even another grab on the same editor can reselect its text.
                    if fallback.as_ref() != Some(&widget) {
                        widget.grab_focus();
                    }
                } else if position.focused.is_some() {
                    s.focus.restore(position.focused);
                } else if !same && (screen.back || s.sidebar.split.is_collapsed()) {
                    if s.filter.is_visible() {
                        s.filter.grab_focus();
                    } else {
                        s.body.child_focus(gtk::DirectionType::TabForward);
                    }
                }
            }
        ));
    }

    fn line(self: &Rc<Self>, line: SettingsLine, old: Option<Editor>) -> (adw::ActionRow, gtk::Box) {
        let combo = line
            .parts
            .iter()
            .any(|part| matches!(part, Part::Choice { segmented: false, .. }));
        let row = if let Some(old) = &old {
            old.row.clone()
        } else if combo {
            adw::ComboRow::new().upcast::<adw::ActionRow>()
        } else {
            adw::ActionRow::new()
        };
        row.set_use_markup(false);
        row.set_title(&line.label);
        row.upcast_ref::<gtk::Widget>()
            .update_property(&[gtk::accessible::Property::Label(&line.label)]);
        row.set_sensitive(!line.disabled);
        let mut description = line.description;
        let date = line
            .timestamp
            .and_then(|t| glib::DateTime::from_unix_local(t as i64).ok());
        if line.origin == Some(RowId::Updates) {
            self.update_status.set(Some(&row));
            let time = date.as_ref().map(updates::when).unwrap_or_default();
            description = description.replace(ibis_engine::updates::TIME, &time);
        } else if let Some(date) = date.and_then(|t| t.format("%c").ok()) {
            if !description.is_empty() {
                description.push('\n');
            }
            description.push_str(&date);
        }
        row.set_subtitle_selectable(line.origin == Some(RowId::SettingsFile));
        row.set_subtitle(&description);
        if let Some(help) = line.help {
            row.set_tooltip_text(Some(&help));
            row.upcast_ref::<gtk::Widget>()
                .update_property(&[gtk::accessible::Property::Description(&help)]);
        }
        let number = self.number.get();
        let single = line.parts.len() == 1;
        // An account can have a key field, Save, Manage and Forget. Keep
        // their wire order without forcing them onto a single narrow line.
        let actions = old
            .as_ref()
            .map(|old| old.actions.clone())
            .unwrap_or_else(|| gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED));
        let mut child = actions.first_child();
        while let Some(widget) = child {
            child = widget.next_sibling();
            if !widget.is::<gtk::Entry>() {
                actions.remove(&widget);
            }
        }
        actions.set_margin_top(design::GAP_RELATED);
        actions.set_margin_bottom(design::GAP_RELATED);
        actions.set_valign(gtk::Align::Center);
        if actions.parent().is_none() && (!combo || !single) && !line.link && !line.parts.is_empty() {
            row.add_suffix(&actions);
        }
        let mut menu_id = line.label.clone();
        for part in line.parts {
            match part {
                Part::Button { id, label, main } => {
                    menu_id.clone_from(&id);
                    let activate = glib::clone!(
                        #[weak(rename_to = s)]
                        self,
                        move || s.act(Act::Press {
                            screen: number,
                            id: id.clone()
                        })
                    );
                    if line.link {
                        let state = link_suffix(&row);
                        state.set_label(&line.trailing);
                        state.set_tooltip_text(Some(&line.trailing));
                        self.focus.track(&menu_id, 0, &row);
                        row.connect_activated(move |_| activate());
                    } else {
                        let button = action_button(&label);
                        if main {
                            button.add_css_class("suggested-action");
                        }
                        button.connect_clicked(move |_| activate());
                        actions.append(&button);
                        if single {
                            activate_button(&row, &button);
                        }
                        self.focus.track(&menu_id, 0, &button);
                    }
                }
                Part::Switch { id, on, enabled } => {
                    menu_id.clone_from(&id);
                    let toggle = gtk::Switch::builder()
                        .active(on)
                        .sensitive(enabled)
                        .valign(gtk::Align::Center)
                        .build();
                    actions.append(&toggle);
                    row.set_activatable_widget(Some(&toggle));
                    toggle.update_property(&[gtk::accessible::Property::Label(&line.label)]);
                    self.focus.track(&id, 0, &toggle);
                    toggle.connect_active_notify(glib::clone!(
                        #[weak(rename_to = s)]
                        self,
                        move |toggle| {
                            s.act(Act::Set {
                                id: id.clone(),
                                on: toggle.is_active(),
                            });
                        }
                    ));
                }
                Part::Choice {
                    id,
                    selected,
                    options,
                    segmented,
                } => {
                    menu_id.clone_from(&id);
                    let choose = glib::clone!(
                        #[weak(rename_to = s)]
                        self,
                        move |option: &str| s.act(Act::Choose {
                            id: id.clone(),
                            option: option.into()
                        })
                    );
                    let label = gtk::accessible::Property::Label(&line.label);
                    if segmented {
                        // The words beside it wrap. A cut "S…" says nothing.
                        let buttons = adw::ToggleGroup::builder()
                            .can_shrink(false)
                            .valign(gtk::Align::Center)
                            .build();
                        for option in options {
                            buttons.add(adw::Toggle::builder().name(&option.id).label(&option.label).build());
                        }
                        buttons.set_active_name(Some(&selected));
                        buttons.upcast_ref::<gtk::Widget>().update_property(&[label]);
                        self.focus.track(&menu_id, 0, &buttons);
                        buttons.connect_active_name_notify(move |group| {
                            if let Some(name) = group.active_name() {
                                choose(&name);
                            }
                        });
                        actions.append(&buttons);
                    } else {
                        let labels = options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>();
                        let index = options
                            .iter()
                            .position(|o| o.id == selected)
                            .map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
                        let combo = row.downcast_ref::<adw::ComboRow>().expect("choice row");
                        crate::redraw::choices(combo, &labels, index);
                        let handler = combo.connect_selected_notify(move |combo| {
                            if let Some(option) = options.get(combo.selected() as usize) {
                                choose(&option.id);
                            }
                        });
                        self.focus.track(&menu_id, 0, combo);
                        let combo = combo.clone();
                        self.detach
                            .borrow_mut()
                            .push(Box::new(move || combo.disconnect(handler)));
                    }
                }
                Part::Field {
                    id,
                    value,
                    placeholder,
                    typed,
                    submit,
                } => {
                    menu_id.clone_from(&id);
                    let field = self.field(&id, &value, typed, submit.is_none());
                    let entry = &field.entry;
                    entry.set_placeholder_text(Some(&placeholder));
                    entry.update_property(&[gtk::accessible::Property::Label(&line.label)]);
                    self.focus.track(&id, 0, entry);
                    if entry.parent().is_none() {
                        actions.append(entry);
                    } else if let Some(last) = actions.last_child().filter(|w| *w != *entry) {
                        actions.reorder_child_after(entry, Some(&last));
                    }
                    row.set_activatable_widget(Some(entry));
                    if let Some(label) = submit {
                        let button = action_button(&label);
                        self.focus.track(&id, 1, &button);
                        button.connect_clicked(glib::clone!(
                            #[weak]
                            entry,
                            move |_| entry.emit_activate()
                        ));
                        actions.append(&button);
                    }
                }
                Part::Native {
                    slot: SettingsSlot::Shortcut,
                } => {
                    let id = line.origin.expect("recordable shortcut");
                    let shown = line
                        .shortcut
                        .as_ref()
                        .map_or_else(|| word("shortcuts-not-assigned"), crate::keys::shown);
                    let button = gtk::Button::builder().valign(gtk::Align::Center).build();
                    let labels = gtk::Stack::builder().hhomogeneous(false).vhomogeneous(false).build();
                    for (name, text) in [("binding", shown), ("record", word("shortcuts-record"))] {
                        let label = gtk::Label::new(Some(&text));
                        wrap_action(&label);
                        labels.add_named(&label, Some(name));
                    }
                    button.set_child(Some(&labels));
                    actions.append(&button);
                    row.set_activatable_widget(Some(&button));
                    button.update_property(&[gtk::accessible::Property::Label(&line.label)]);
                    self.focus.track(&format!("{id:?}"), 0, &button);
                    if self.recording.get() == Some(id) {
                        labels.set_visible_child_name("record");
                    }
                    clicked(&button, self, move |view| {
                        view.record((view.recording.get() != Some(id)).then_some(id))
                    });
                }
                Part::Native { .. } => unreachable!("standalone desktop slot"),
            }
        }
        if let Some(key) = line.key {
            let hint = row
                .tooltip_text()
                .map_or_else(|| key.clone(), |help| format!("{help}\n{key}"));
            row.set_tooltip_text(Some(&hint));
            let controls = key_menu(row.upcast_ref(), key);
            let row = row.clone();
            self.detach.borrow_mut().push(Box::new(move || {
                for control in &controls {
                    row.remove_controller(control);
                }
            }));
        }
        (row, actions)
    }

    fn field(self: &Rc<Self>, id: &str, value: &str, typed: SettingsTextKind, auto: bool) -> Rc<Field> {
        // Keep the GTK entry itself. A redraw cannot copy a password into a draft
        // or replace newer typing with the reply to an earlier submit.
        let mut fields = self.fields.borrow_mut();
        let secret = typed == SettingsTextKind::Secret;
        if let Some(field) = fields.get(id).filter(|f| f.secret == secret) {
            if !secret {
                if !field.composing.get()
                    && field.entry.text().as_str() == *field.original.borrow()
                    && *field.original.borrow() != value
                {
                    field.entry.set_text(value);
                }
                field.original.replace(value.into());
            }
            return field.clone();
        }
        let entry = gtk::Entry::builder()
            .valign(gtk::Align::Center)
            .width_chars(16)
            .input_purpose(input_purpose(typed))
            .build();
        if secret {
            entry.set_visibility(false);
            entry.set_buffer(&gtk::PasswordEntryBuffer::new());
            entry.set_enable_undo(false);
            entry.set_input_hints(gtk::InputHints::PRIVATE | gtk::InputHints::NO_SPELLCHECK);
        } else {
            entry.set_text(value);
        }
        let field = Rc::new(Field {
            entry: entry.clone(),
            secret,
            sending: Cell::new(false),
            composing: Cell::new(false),
            original: RefCell::new(if secret { String::new() } else { value.into() }),
        });
        if let Some(text) = entry.delegate().and_downcast::<gtk::Text>() {
            let weak = Rc::downgrade(&field);
            text.connect_preedit_changed(move |_, preedit| {
                if let Some(field) = weak.upgrade() {
                    field.composing.set(!preedit.is_empty());
                }
            });
        }
        fields.insert(id.into(), field.clone());
        let id = id.to_owned();
        entry.connect_activate(glib::clone!(
            #[weak(rename_to = s)]
            self,
            #[weak]
            field,
            move |entry| {
                if s.drawing.get() || field.sending.get() || !entry.is_sensitive() {
                    return;
                }
                let text = if secret {
                    if entry.text_length() == 0 {
                        return;
                    }
                    entry.set_editable(false);
                    String::new()
                } else {
                    let text = entry.text().trim().to_owned();
                    if (auto && text == *field.original.borrow())
                        || (!auto && text.is_empty() && field.original.borrow().is_empty())
                    {
                        return;
                    }
                    text
                };
                field.sending.set(true);
                s.act(Act::Enter { id: id.clone(), text });
            }
        ));
        if auto {
            let focus = gtk::EventControllerFocus::new();
            focus.connect_leave(glib::clone!(
                #[weak]
                entry,
                move |_| entry.emit_activate()
            ));
            entry.add_controller(focus);
        }
        field
    }
}

// Let Orca read the action instead of repeating the row title.
fn activate_button(row: &adw::ActionRow, button: &gtk::Button) {
    row.set_activatable_widget(Some(button));
    button.reset_relation(gtk::AccessibleRelation::LabelledBy);
    if let Some(label) = button.label() {
        button.update_property(&[gtk::accessible::Property::Label(&label)]);
    }
}

fn action_button(label: &str) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    button.set_valign(gtk::Align::Center);
    button
}

fn wrap_action(text: &gtk::Label) {
    text.set_wrap(true);
    text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    text.set_max_width_chars(26);
}

/// Copies the row's settings key from a right click, a long press or the menu key.
fn key_menu(row: &gtk::Widget, key: String) -> Vec<gtk::EventController> {
    let open = Rc::new(glib::clone!(
        #[weak]
        row,
        move |at: Option<(f64, f64)>| {
            let copy = gtk::Button::builder()
                .label(word("settings-copy-key"))
                .css_classes(["flat"])
                .build();
            let popover = gtk::Popover::builder().child(&copy).has_arrow(false).build();
            let key = key.clone();
            copy.connect_clicked(glib::clone!(
                #[weak]
                popover,
                move |button| {
                    button.clipboard().set_text(&key);
                    popover.popdown();
                }
            ));
            popover.connect_closed(|popover| {
                let popover = popover.clone();
                glib::idle_add_local_once(move || popover.unparent());
            });
            popover.set_parent(&row);
            if let Some((x, y)) = at {
                popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            }
            popover.popup();
        }
    ));
    let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
    click.connect_pressed(glib::clone!(
        #[strong]
        open,
        move |click, _, x, y| {
            click.set_state(gtk::EventSequenceState::Claimed);
            open(Some((x, y)));
        }
    ));
    let press = gtk::GestureLongPress::builder().touch_only(true).build();
    press.connect_pressed(glib::clone!(
        #[strong]
        open,
        move |press, x, y| {
            press.set_state(gtk::EventSequenceState::Claimed);
            open(Some((x, y)));
        }
    ));
    let keys = gtk::ShortcutController::new();
    keys.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("Menu|<Shift>F10"),
        Some(gtk::CallbackAction::new(move |_, _| {
            open(None);
            glib::Propagation::Stop
        })),
    ));
    let controls: Vec<gtk::EventController> = vec![click.upcast(), press.upcast(), keys.upcast()];
    for control in &controls {
        row.add_controller(control.clone());
    }
    controls
}

fn failure() -> String {
    word("picker-native-request-failed")
}

#[derive(Default)]
struct Position {
    focused: Option<(String, usize)>,
    offset: f64,
    expanded: Vec<String>,
}
/// The keys an on-screen keyboard offers.
fn input_purpose(typed: SettingsTextKind) -> gtk::InputPurpose {
    match typed {
        SettingsTextKind::Plain => gtk::InputPurpose::FreeForm,
        SettingsTextKind::Email => gtk::InputPurpose::Email,
        SettingsTextKind::Address => gtk::InputPurpose::Url,
        SettingsTextKind::Secret => gtk::InputPurpose::Password,
    }
}

struct PasteAccess {
    row: adw::ActionRow,
    button: gtk::Button,
}

type AllowPaste = Rc<dyn Fn(&gtk::Window)>;

impl PasteAccess {
    fn new(row: &Row, words: &BTreeMap<&'static str, String>, window: &adw::Window, allow: AllowPaste) -> Self {
        let row = action_row(row, words);
        let button = gtk::Button::builder()
            .label(word("picker-allow-paste"))
            .valign(gtk::Align::Center)
            .build();
        row.add_suffix(&button);
        button.connect_clicked(glib::clone!(
            #[weak]
            window,
            move |_| allow(window.upcast_ref())
        ));
        let access = Self { row, button };
        access.update(false, false);
        access
    }

    fn update(&self, enabled: bool, ready: bool) {
        self.row
            .set_visible(Compositor::current().uses_keyboard_portal() && enabled);
        self.row.set_subtitle(&word(if ready {
            "picker-native-settings-paste-ready"
        } else {
            "picker-native-settings-paste-access-needed"
        }));
        self.button.set_visible(!ready);
    }
}

pub struct LibraryRow {
    row: adw::ActionRow,
    problem: adw::ActionRow,
    /// Libraries other reference managers have open, each one click away.
    found: adw::PreferencesGroup,
    found_rows: RefCell<Vec<(String, adw::ActionRow)>>,
    /// Where to collect and organize papers, which Ibis leaves to a reference manager.
    manager: gtk::Box,
    select: Rc<dyn Fn(LibraryChoice)>,
}

impl LibraryRow {
    fn new(row: &Row, words: &BTreeMap<&'static str, String>, select: Rc<dyn Fn(LibraryChoice)>) -> Self {
        let row = action_row(row, words);
        row.set_subtitle(&word("library-checking"));
        Self {
            row,
            problem: adw::ActionRow::builder().use_markup(false).visible(false).build(),
            found: adw::PreferencesGroup::builder()
                .title(word("settings-found-title"))
                .visible(false)
                .build(),
            found_rows: RefCell::default(),
            manager: gtk::Box::new(gtk::Orientation::Vertical, 0),
            select,
        }
    }

    /// One row per found library with a Use button; the chosen one goes.
    fn show_found(&self, state: &SettingsResult) {
        let chosen = state.libraries.first().and_then(|library| library.file.clone());
        if let Some(found) = &state.found_libraries {
            for (_, row) in self.found_rows.take() {
                self.found.remove(&row);
            }
            for library in found {
                let row = adw::ActionRow::builder()
                    .title(&library.name)
                    .subtitle(&library.found_in)
                    .tooltip_text(&library.file)
                    .use_markup(false)
                    .build();
                let label = word("settings-use-found");
                let using = action_button(&label);
                using.update_property(&[gtk::accessible::Property::Label(&format!("{label} {}", library.name))]);
                row.add_suffix(&using);
                row.set_activatable_widget(Some(&using));
                let select = Rc::clone(&self.select);
                let file = library.file.clone();
                using.connect_clicked(move |_| select(LibraryChoice::File(file.clone())));
                self.found.add(&row);
                self.found_rows.borrow_mut().push((library.file.clone(), row));
            }
        }
        let mut shown = false;
        for (file, row) in self.found_rows.borrow().iter() {
            let visible = chosen.as_deref() != Some(file.as_str());
            row.set_visible(visible);
            shown |= visible;
        }
        self.found.set_visible(shown);
    }

    fn loading(&self) {
        self.row.set_subtitle(&word("library-checking"));
        self.problem.set_visible(false);
    }

    fn saved(&self, state: &SettingsResult) {
        let saved = state.libraries.first();
        let name = saved.map_or_else(
            || word("library-none-chosen"),
            |library| format!("{} · {}", library.name, library.status),
        );
        let file = saved.and_then(|library| library.file.as_deref());
        self.row.set_subtitle(&name);
        self.row.set_tooltip_text(file);
        self.problem.set_visible(false);
        self.show_found(state);
        if let Some(sheet) = &state.library_sources
            && self.manager.first_child().is_none()
        {
            self.manager.append(&manager_line(&sheet.manager));
        }
    }

    /// The engine refused the chosen library, in its own words.
    pub fn reject(&self, text: &str) {
        self.problem.set_title(text);
        self.problem.set_visible(true);
    }

    fn unavailable(&self) {
        show_problem(&self.problem, "settings-read-failed");
    }
}

/// What a person chose in the Choose Library sheet.
#[derive(Clone, Copy)]
pub enum LibraryWay {
    Source(SettingsLibrarySourceId),
    /// A folder of PDFs, beside the way for a file: one GTK dialog cannot offer both.
    Folder,
}

/// The engine's Choose Library sheet, with the same rows as Welcome.
pub fn offer_sources(
    parent: &impl IsA<gtk::Widget>,
    sheet: &SettingsLibrarySources,
    chosen: impl Fn(LibraryWay) + 'static,
) {
    let dialog = adw::Dialog::builder().title(&sheet.title).content_width(560).build();
    let picked = Rc::new(Cell::new(None));
    let rows = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    let choose = Rc::new(glib::clone!(
        #[weak]
        dialog,
        #[strong]
        picked,
        move |way: LibraryWay| {
            picked.set(Some(way));
            dialog.close();
        }
    ));
    for source in &sheet.sources {
        let row = way_row(source_icon(source.id), &source.label, &source.line);
        let (id, pick) = (source.id, Rc::clone(&choose));
        row.connect_activated(move |_| pick(LibraryWay::Source(id)));
        if id == SettingsLibrarySourceId::File {
            let pick = Rc::clone(&choose);
            folder_button(&row).connect_clicked(move |_| pick(LibraryWay::Folder));
        }
        rows.append(&row);
    }
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(design::GAP_GROUP)
        .margin_top(design::GAP_RELATED)
        .margin_bottom(design::GAP_GROUP)
        .margin_start(design::GAP_GROUP)
        .margin_end(design::GAP_GROUP)
        .build();
    if !sheet.hint.is_empty() {
        let hint = gtk::Label::builder()
            .label(&sheet.hint)
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label"])
            .build();
        content.append(&hint);
    }
    content.append(&rows);
    content.append(&manager_line(&sheet.manager));
    let cancel = gtk::Button::with_label(&sheet.cancel);
    cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            dialog.close();
        }
    ));
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    header.pack_start(&cancel);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .child(&content)
        .build();
    view.set_content(Some(&scroller));
    dialog.set_child(Some(&view));
    AdwDialogExt::set_focus(&dialog, rows.first_child().as_ref());
    dialog.connect_closed(move |_| {
        if let Some(way) = picked.take() {
            chosen(way);
        }
    });
    dialog.present(Some(parent));
}

/// One way to a library: what it is, and what happens to the references in it.
fn way_row(icon: &str, title: &str, line: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(line)
        .use_markup(false)
        .activatable(true)
        // Return takes the way in focus, not the window's main button.
        .receives_default(true)
        .build();
    row.add_prefix(&welcome::symbol_small(icon));
    row.add_suffix(&welcome::symbol_small("go-next-symbolic"));
    row
}

fn source_icon(id: SettingsLibrarySourceId) -> &'static str {
    use SettingsLibrarySourceId::*;
    match id {
        Zotero | PreviousZotero => "accessories-dictionary-symbolic",
        ZoteroWeb => "network-server-symbolic",
        File => "text-x-generic-symbolic",
        NewFile => "document-new-symbolic",
    }
}

/// Before the row's chevron: the same way, for a folder.
fn folder_button(row: &adw::ActionRow) -> gtk::Button {
    let name = word("intake-folder");
    let button = gtk::Button::builder()
        .icon_name("folder-symbolic")
        .tooltip_text(&name)
        .css_classes(["flat"])
        .valign(gtk::Align::Center)
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&name)]);
    row.add_suffix(&button);
    if let Some(suffixes) = button.parent().and_downcast::<gtk::Box>() {
        suffixes.reorder_child_after(&button, None::<&gtk::Widget>);
    }
    button
}

/// The quiet line for someone who wants to collect and organize papers.
fn manager_line(manager: &SettingsManagerLine) -> gtk::Box {
    // GTK 4.22 can leave a label's inline link in the AT-SPI cache after its dialog closes.
    let line = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let label = gtk::Label::builder()
        .label(&manager.line)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label", "caption"])
        .build();
    let link = gtk::LinkButton::with_label(&manager.url, &manager.link);
    link.set_halign(gtk::Align::Start);
    link.add_css_class("caption");
    line.append(&label);
    line.append(&link);
    line
}

fn action_row(row: &Row, words: &BTreeMap<&'static str, String>) -> adw::ActionRow {
    let help = match &row.settings_key {
        Some(key) => format!("{}\n{key}", words[row.help]),
        None => words[row.help].clone(),
    };
    adw::ActionRow::builder()
        .title(&words[row.label])
        .subtitle(&words[row.help_line])
        .tooltip_text(&help)
        .use_markup(false)
        .build()
}

/// A dim state word and a chevron at the end of a row that opens a page; the row activates as a whole.
fn link_suffix(row: &adw::ActionRow) -> gtk::Label {
    let state = gtk::Label::builder()
        .css_classes(["dim-label"])
        .valign(gtk::Align::Center)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(20)
        .build();
    // A long help line would otherwise squeeze the value to a letter or two.
    state.connect_label_notify(|state| {
        let length = i32::try_from(state.text().chars().count()).unwrap_or(i32::MAX);
        state.set_width_chars(length.min(state.max_width_chars()));
    });
    row.add_suffix(&state);
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row.set_activatable(true);
    state
}

fn opening_shortcut(row: &Row, words: &BTreeMap<&'static str, String>) -> adw::ActionRow {
    let row = action_row(row, words);
    let button = gtk::Button::builder().valign(gtk::Align::Center).build();
    match Compositor::current() {
        Compositor::Hyprland => {
            button.set_label(&word("picker-native-copy"));
            button.set_tooltip_text(Some(&word("shortcuts-hyprland-copy")));
            button.connect_clicked(|button| button.clipboard().set_text(crate::hyprland::binding()));
        }
        Compositor::Kwin => {
            button.set_label(&word("onboarding-card-change"));
            button.connect_clicked(glib::clone!(
                #[weak]
                row,
                move |button| {
                    button.set_sensitive(false);
                    let surface = button.native().and_then(|native| native.surface());
                    let (button, row) = (button.clone(), row.clone());
                    glib::spawn_future_local(async move {
                        if !crate::shortcut::change(surface).await {
                            row.set_subtitle(&word("shortcuts-configure-failed"));
                        }
                        button.set_sensitive(true);
                    });
                }
            ));
        }
        Compositor::X11 | Compositor::Gnome | Compositor::OtherWayland => return row,
    }
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));
    row
}

fn show_shortcut(row: &adw::ActionRow, status: Option<&str>) {
    let value = status.map_or_else(|| word("shortcuts-not-assigned"), str::to_owned);
    row.set_subtitle(&value);
}

impl Settings {
    // Attach last so Escape cancels a recording before the window can close.
    fn connect_recorder(self: &Rc<Self>) {
        self.pressed.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        self.pressed.connect_key_pressed(move |_, key, code, state| {
            let Some(view) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let Some(row) = view.recording.get() else {
                return glib::Propagation::Proceed;
            };
            if !crate::keys::is_modifier(key) {
                view.record(None);
                let modifiers = state & gtk::accelerator_get_default_mod_mask();
                if key != gdk::Key::Escape || !modifiers.is_empty() {
                    let key = crate::keys::latin(key, code, modifiers);
                    view.act(Act::Record {
                        screen: view.number.get(),
                        row,
                        binding: crate::keys::binding(key, modifiers),
                    });
                }
            }
            glib::Propagation::Stop
        });
    }

    fn record(&self, next: Option<RowId>) {
        let previous = self.recording.replace(next);
        for (id, name) in [(previous, "binding"), (next, "record")] {
            if let Some(id) = id
                && let Some(button) = self.focus.widget(&format!("{id:?}"), 0)
                && let Some(labels) = button.first_child().and_downcast::<gtk::Stack>()
            {
                labels.set_visible_child_name(name);
            }
        }
        match (next, self.pressed.widget()) {
            (Some(_), None) => self.window.add_controller(self.pressed.clone()),
            (None, Some(_)) => self.window.remove_controller(&self.pressed),
            _ => {}
        }
    }
}

fn show_problem(row: &adw::ActionRow, message: &str) {
    row.set_title(&word(message));
    row.set_visible(true);
}

pub enum FileChoice {
    Selected(String),
    Dismissed,
    Unavailable,
}

/// The files a dialog offers. GNOME shows the filter's name.
pub fn files_named(extensions: &[impl AsRef<str>]) -> gtk::FileFilter {
    let filter = gtk::FileFilter::new();
    for extension in extensions {
        filter.add_suffix(extension.as_ref());
    }
    let names: Vec<_> = extensions
        .iter()
        .map(|extension| format!("*.{}", extension.as_ref()))
        .collect();
    let library = extensions.len() > 1 && extensions.iter().any(|extension| extension.as_ref() == "bib");
    let name = if library { word("library-files") } else { names.join(", ") };
    filter.set_name(Some(&name));
    filter
}

pub fn choose_file(
    parent: &impl IsA<gtk::Window>,
    extensions: &[String],
    folder: Option<&gio::File>,
    selected: impl FnOnce(FileChoice) + 'static,
) {
    choose_named_file(parent, "picker-open-library", extensions, folder, selected);
}

pub fn choose_named_file(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    extensions: &[String],
    folder: Option<&gio::File>,
    selected: impl FnOnce(FileChoice) + 'static,
) {
    let dialog = gtk::FileDialog::builder().title(word(title)).modal(true).build();
    dialog.set_initial_folder(folder);
    if !extensions.is_empty() {
        let filter = files_named(extensions);
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
    }
    dialog.open(Some(parent), gio::Cancellable::NONE, move |file| {
        selected(file_choice(file))
    });
}

/// A folder of PDFs, in which Ibis writes the `.bib` that lists them.
pub fn choose_folder(parent: &impl IsA<gtk::Window>, selected: impl FnOnce(FileChoice) + 'static) {
    let dialog = gtk::FileDialog::builder()
        .title(word("intake-folder"))
        .modal(true)
        .build();
    dialog.select_folder(Some(parent), gio::Cancellable::NONE, move |folder| {
        selected(file_choice(folder))
    });
}

/// Where a new, empty `.bib` goes. The engine writes it.
pub fn start_file(parent: &impl IsA<gtk::Window>, name: &str, selected: impl FnOnce(FileChoice) + 'static) {
    let dialog = gtk::FileDialog::builder().initial_name(name).modal(true).build();
    dialog.save(Some(parent), gio::Cancellable::NONE, move |file| {
        selected(file_choice(file))
    });
}

fn file_choice(file: Result<gio::File, glib::Error>) -> FileChoice {
    match file {
        Ok(file) => file
            .path()
            .and_then(|path| absolute_filename(path.as_os_str()).ok())
            .map_or(FileChoice::Unavailable, FileChoice::Selected),
        Err(error) if error.matches(gtk::DialogError::Dismissed) || error.matches(gio::IOErrorEnum::Cancelled) => {
            FileChoice::Dismissed
        }
        Err(_) => FileChoice::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::diagnostics::{ShellSystem, Token};
    use ibis_core::contract::settings::SettingsSection;
    use ibis_engine::settings::declaration::{self, Platform};

    fn window(id: &str) -> (adw::ApplicationWindow, Rc<Settings>) {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id(id)
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let parent = adw::ApplicationWindow::new(&app);
        let settings = Settings::new(
            &parent,
            Rc::new(declaration::compile(Platform::Linux, catalogue::language()).unwrap_or_else(|e| panic!("{e}"))),
            |_| {},
            ShellFacts {
                system: ShellSystem::Linux,
                app_version: Token::new("1"),
                app_build: Token::new("1"),
                os_version: Token::new("1"),
                last_connection_error: None,
                paste_permission: None,
                secure_input: None,
                shortcut_registered: None,
                updates: None,
                deliveries: vec![],
            },
            |_| false,
            |_| {},
        );
        (parent, settings)
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn a_list_drawn_twice_while_a_dialog_closes_keeps_its_place() {
        let (parent, settings) = window("org.ibiscite.Test.SettingsPlace");
        let screen = |number| SettingsScreen {
            number,
            title: "Shortcuts".into(),
            pages: vec![],
            open: PageId::Citing,
            detail: None,
            back: false,
            search: None,
            effect: None,
            working: false,
            reset: None,
            body: vec![SettingsSection {
                symbol: None,
                caption: None,
                title: None,
                footer: None,
                collapsed: false,
                rows: (0..60)
                    .map(|n| SettingsLine {
                        label: format!("Invented key {n}"),
                        ..Default::default()
                    })
                    .collect(),
            }],
        };
        settings.draw(screen(1), true, None);
        settings.window.present();
        let context = glib::MainContext::default();
        let place = settings.scroll.vadjustment();
        let settle = |done: &dyn Fn() -> bool| {
            let late = Rc::new(Cell::new(false));
            let flag = late.clone();
            let timer = glib::timeout_add_local_once(std::time::Duration::from_secs(5), move || flag.set(true));
            while !done() && !late.get() {
                context.iteration(true);
            }
            assert!(!late.get());
            timer.remove();
        };
        settle(&|| place.upper() > place.page_size() + 400.0 && settings.placing.get().is_none());
        place.set_value(300.0);
        // The refused key and the refresh after it, before either is laid out.
        settings.draw(screen(2), false, None);
        place.set_value(0.0);
        settings.draw(screen(3), false, None);
        // The recording dialog gives the focus back meanwhile.
        settings.sidebar.focus_search();
        settle(&|| settings.placing.get().is_none());
        assert_eq!(place.value(), 300.0);
        parent.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn refreshing_expanded_settings_keeps_focus_on_the_switch() {
        let (parent, settings) = window("org.ibiscite.Test.SettingsSwitch");
        let screen = |number, on| SettingsScreen {
            number,
            title: "Ibis Picker".into(),
            pages: vec![],
            open: PageId::Picker,
            detail: None,
            back: false,
            search: None,
            effect: None,
            working: false,
            reset: None,
            body: vec![SettingsSection {
                symbol: None,
                caption: None,
                title: Some("Result details".into()),
                footer: None,
                collapsed: true,
                rows: vec![SettingsLine {
                    origin: Some(RowId::RowAuthors),
                    label: "Show authors".into(),
                    parts: vec![Part::Switch {
                        id: "row_authors".into(),
                        on,
                        enabled: true,
                    }],
                    ..Default::default()
                }],
            }],
        };
        settings.draw(screen(1, true), true, Some((RowId::RowAuthors, None)));
        settings.window.present();
        let switch = settings.focus.widget("row_authors", 0).unwrap();
        assert!(switch.grab_focus());
        settings.draw(screen(2, false), false, None);
        let next = settings.focus.widget("row_authors", 0).unwrap();
        assert_ne!(switch, next);
        assert_eq!(settings.window.root().unwrap().focus(), Some(next));
        parent.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn refresh_keeps_the_live_text_session_and_rebuilds_its_submit_button() {
        let (parent, settings) = window("org.ibiscite.Test.SettingsEdit");
        let screen = |number| SettingsScreen {
            number,
            title: "Projects".into(),
            pages: vec![],
            open: PageId::Citing,
            detail: None,
            back: false,
            search: None,
            effect: None,
            working: false,
            reset: None,
            body: vec![SettingsSection {
                symbol: None,
                caption: None,
                title: None,
                footer: None,
                collapsed: false,
                rows: vec![SettingsLine {
                    label: "Name".into(),
                    parts: vec![Part::Field {
                        id: "project".into(),
                        value: String::new(),
                        placeholder: String::new(),
                        typed: SettingsTextKind::Plain,
                        submit: Some("Create".into()),
                    }],
                    ..Default::default()
                }],
            }],
        };
        settings.draw(screen(1), true, None);
        settings.window.present();
        let entry = settings.fields.borrow()["project"].entry.clone();
        assert!(entry.grab_focus());
        entry.set_text("Invented tern");
        entry.select_region(3, 8);
        let focus = settings.window.root().unwrap().focus().unwrap();
        let before = (entry.position(), entry.selection_bounds());
        let button = settings.focus.widget("project", 1).unwrap();
        // A temporary detach or focus-out also discards unfinished IM input,
        // even if the exact same GtkText is later focused again.
        let interrupted = Rc::new(Cell::new(false));
        let flag = interrupted.clone();
        focus.connect_unmap(move |_| flag.set(true));
        let flag = interrupted.clone();
        let controller = gtk::EventControllerFocus::new();
        controller.connect_leave(move |_| flag.set(true));
        focus.add_controller(controller);
        settings.draw(screen(2), false, None);
        assert!(!interrupted.get());
        assert_eq!(settings.window.root().unwrap().focus(), Some(focus));
        assert_eq!((entry.position(), entry.selection_bounds()), before);
        assert_eq!(entry.text(), "Invented tern");
        assert_ne!(button, settings.focus.widget("project", 1).unwrap());
        parent.destroy();
    }
}

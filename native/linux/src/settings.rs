mod app_row;
mod login;
mod obsidian;
mod search;
pub mod updates;
mod welcome;

pub use welcome::Welcome;

use crate::Compositor;
use crate::engine::{Process, Stream, absolute_filename};
use crate::layout_tokens::design;
use crate::word;
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use ibis_core::contract::diagnostics::{DiagnosticsRequest, ShellFacts};
use ibis_core::contract::settings::{
    Preference, PreferenceValue, SettingsAct as Act, SettingsChangeRequest as Change, SettingsDetailAction as Effect,
    SettingsDetailTarget, SettingsFile, SettingsFileKind, SettingsFilePicker, SettingsFileRequest,
    SettingsLibrarySourceId, SettingsLibrarySources, SettingsLine, SettingsManagerLine, SettingsPart as Part,
    SettingsReadRequest, SettingsResult, SettingsScreen, SettingsSlot, SettingsTab, SettingsTextKind,
};
use ibis_core::contract::system_actions::{
    IntegrationAction, IntegrationButton, IntegrationResult, MaintenanceAction, MaintenanceOutcome, MaintenanceRequest,
    MaintenanceResult,
};
use ibis_engine::catalogue;
use ibis_engine::settings::declaration::{
    Action, Binding, Capability, Control, Declaration, Native, PageId, Row, RowId, WritingApp,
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
        self.controls.borrow().iter().find_map(|(id, index, weak)| {
            let widget = weak.upgrade()?;
            (focus == widget || focus.is_ancestor(&widget)).then(|| (id.clone(), *index))
        })
    }

    fn restore(&self, key: Option<(String, usize)>) {
        if let Some((id, index)) = key
            && let Some((_, _, weak)) = self
                .controls
                .borrow()
                .iter()
                .find(|(row, i, _)| *row == id && *i == index)
            && let Some(widget) = weak.upgrade()
            && widget.is_mapped()
        {
            widget.grab_focus();
        }
    }
}

type Reveal = (RowId, Option<adw::SwitchRow>);
pub enum Desktop<'a> {
    ChooseLibrary,
    ReloadLibrary,
    Paste(bool),
    Saved(&'a SettingsResult),
    Diagnostics(&'a str),
}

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
    location: RefCell<Option<(PageId, String)>>,
    positions: RefCell<HashMap<(PageId, String), Position>>,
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
    native: HashMap<RowId, adw::ActionRow>,
    additions: adw::ActionRow,
    pub library: LibraryRow,
    search_grants: Rc<crate::system_search::Grants>,
    sample: gtk::ListBox,
    paste_access: Option<PasteAccess>,
    keys: Rc<KeyRows>,
    updates: Rc<updates::Updates>,
    portal: Option<gtk::Label>,
    asked: Cell<bool>,
    file: RefCell<Option<(SettingsFile, bool)>>,
}

struct Field {
    entry: gtk::Entry,
    original: RefCell<String>,
    sending: Cell<bool>,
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
        set_key: impl Fn(RowId, Option<String>) + 'static,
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
        let mut paste_access = None;
        let allow_paste = Rc::new(allow_paste);
        let mut keys = Vec::new();
        let mut portal = None;
        let updates = updates::Updates::new();

        let desktop: Rc<dyn Fn(Desktop) -> bool> = Rc::new(desktop);
        let mut native = HashMap::new();
        // Only desktop integrations outlive their page, including active key recording and permission requests.
        for row in declaration.pages.iter().flat_map(|p| &p.groups).flat_map(|g| &g.rows) {
            let rendered = match row.control {
                Control::Shortcut { .. } if matches!(row.binding, Binding::Command) => {
                    let key = KeyRow::new(row, &declaration.words);
                    let rendered = key.row.clone();
                    keys.push(key);
                    rendered
                }
                Control::Shortcut { .. } => opening_shortcut(row, &declaration.words),
                Control::Library { choose } => {
                    let act = desktop.clone();
                    let view = LibraryRow::new(row, &declaration.words, Rc::clone(&select));
                    let button = gtk::Button::builder()
                        .label(&declaration.words[choose])
                        .valign(gtk::Align::Center)
                        .build();
                    button.connect_clicked(move |_| {
                        act(Desktop::ChooseLibrary);
                    });
                    view.row.add_suffix(&button);
                    view.row.set_activatable_widget(Some(&button));
                    // A screen reader hears what it does, not the row's title again.
                    button.reset_relation(gtk::AccessibleRelation::LabelledBy);
                    button.update_property(&[gtk::accessible::Property::Label(&declaration.words[choose])]);
                    let rendered = view.row.clone();

                    library = Some(view);
                    rendered
                }

                Control::Integration { app } => integration_row(app, row, &declaration.words, &window),
                _ => match row.binding {
                    Binding::Native { ref key } => match key {
                        Native::LoginItem => login::row(row, &declaration.words, &window, Rc::new(|_, _| {})),
                        Native::Updates => updates.status_row(row, &declaration.words),
                        Native::AutomaticUpdates => updates.checks_row(row, &declaration.words),
                        Native::UpdateChannel => updates.channel_row(row, &declaration.words),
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
                rendered.add_suffix(&key_menu(&declaration.words[row.label], key.to_string()));
            }
            native.insert(row.id, rendered);
        }
        let body = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_SECTION);
        body.set_margin_top(design::GAP_GROUP);
        body.set_margin_bottom(design::GAP_GROUP);
        body.set_margin_start(design::GAP_GROUP);
        body.set_margin_end(design::GAP_GROUP);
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
        let keys = KeyRows::new(keys, &window, set_key);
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
            keys,
            updates,
            portal,
            additions,
            declaration,
            search_grants,
            sample,
            paste_access,
            library: library.expect("Linux declares a library"),
            location: Default::default(),
            positions: Default::default(),
            number: Cell::new(0),
            session: Cell::new(0),
            drawing: Cell::new(false),
            asked: Cell::new(false),
            turns: Default::default(),
            connection: Default::default(),
            fields: Default::default(),
            focus: Default::default(),
            detach: Default::default(),
            folds: Default::default(),
            file: Default::default(),
        });
        view.connect_search();
        view.back.connect_clicked(glib::clone!(
            #[weak]
            view,
            move |_| view.act(Act::Back {
                screen: view.number.get()
            })
        ));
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
                view.keys.record(None);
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
        row.capability != Capability::ClipboardRestore
            || crate::give_back::supported(&gtk::prelude::WidgetExt::display(&self.window))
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
        self.updates.read();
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
        let (view, _) = crate::picker::rows::reference_row(row, None, icon, false);
        view.set_activatable(false);
        view.set_focusable(false);
        self.sample.remove_all();
        self.sample.append(&view);
        crate::picker::rows::apply_result_style(
            &self.sample,
            &self.window,
            state.preferences.density,
            state.preferences.text_size,
        );
        self.keys.saved(state);
        self.library.saved(state);
        self.search_grants.refresh();

        if self.is_visible() {
            self.act(Act::Refresh {});
        }
    }
    pub fn rejected_preference(&self) {
        self.keys.rejected();
    }
    pub fn unavailable(&self) {
        self.keys.set_enabled(false);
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
        if self.connection.borrow().as_ref().is_none_or(|(p, _)| p.lost()) {
            // A new engine can reuse screen numbers. Only open a page on it.
            if !matches!(input, Act::Show { .. } | Act::Refresh {}) {
                return Err(failure());
            }
            if matches!(input, Act::Refresh {}) {
                input = Act::Show {
                    page: self.sidebar.selected().unwrap_or(PageId::General),
                    detail: None,
                };
            }
            let connection = Process::start().map_err(|_| failure())?;
            self.session.set(connection.0.id());
            self.number.set(0);
            self.connection.replace(Some(connection));
        }
        match &input {
            Act::Press { screen, .. } | Act::Back { screen } if *screen != self.number.get() => return Ok(()),
            Act::Filter { query } if !self.filter.is_visible() || self.filter.text().as_str() != query => return Ok(()),
            _ => (),
        }
        let navigating = matches!(input, Act::Show { .. } | Act::Back { .. });
        let mut next = self.ask(input.clone()).await?;
        if let Some(effect) = next.effect.take() {
            let mut preflight = None;
            let result = self.perform(effect, field, &mut preflight).await;
            let success = matches!(result, Ok(true));
            if success
                && let Some(field) = field
                && let Act::Enter { text, .. } = &input
                && !field.secret
                && field.entry.text().trim() == text
            {
                field.original.replace(field.entry.text().to_string());
            }
            next = self
                .ask(Act::Finished {
                    screen: next.number,
                    success,
                })
                .await?;
            if let Err(error) = result {
                self.toast.add_toast(adw::Toast::new(&error));
            }
            if let Some(file) = preflight {
                // A refused preflight leaves the chooser's page live at the
                // revision just returned by Finished.
                match self
                    .ask(Act::Show {
                        page: next.open,
                        detail: Some(SettingsDetailTarget::ImportPreflight { file: Some(file) }),
                    })
                    .await
                {
                    Ok(report) => next = report,
                    Err(error) => self.toast.add_toast(adw::Toast::new(&error)),
                }
            }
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

    async fn perform(
        &self,
        effect: Effect,
        field: Option<&Field>,
        preflight: &mut Option<String>,
    ) -> Result<bool, String> {
        match effect {
            Effect::Command { row } => {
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
                        let launched = gtk::FileLauncher::new(Some(&gio::File::for_path(&file.path)))
                            .launch_future(Some(&self.window))
                            .await
                            .is_ok();
                        self.file.replace(Some((file, !launched)));
                        return Ok(launched);
                    }
                    Action::RepairIbis => return self.maintain(MaintenanceAction::Repair).await,
                    Action::RemoveIbis => return self.maintain(MaintenanceAction::Uninstall).await,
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
                *preflight = Some(file);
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

    async fn maintain(&self, action: MaintenanceAction) -> Result<bool, String> {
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
                app.activate_action("quit", None);
            }
        }
        Ok(success)
    }

    // A working screen has no body. Only completed screens reach this function.
    fn draw(self: &Rc<Self>, screen: SettingsScreen, navigating: bool, reveal: Option<Reveal>) {
        self.drawing.set(true);
        let current = (screen.open, screen.title.clone());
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
                    offset: adjustment.value(),
                    expanded,
                },
            );
        }
        let position = self.positions.borrow_mut().remove(&current).unwrap_or_default();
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
            self.keys.record(None);
            self.sidebar.split.set_show_content(true);
        }
        self.filter.set_visible(screen.search.is_some());
        if let Some(prompt) = screen.search {
            self.filter.set_placeholder_text(Some(&prompt));
            self.filter
                .update_property(&[gtk::accessible::Property::Label(&prompt)]);
        }
        for detach in self.detach.take() {
            detach();
        }
        self.folds.borrow_mut().clear();
        self.focus.controls.borrow_mut().clear();
        while let Some(child) = self.body.first_child() {
            self.body.remove(&child);
        }
        let mut target = None;
        for section in screen.body {
            let group = adw::PreferencesGroup::new();
            let fold = if section.collapsed {
                let title = section.title.unwrap_or_default();
                let fold = adw::ExpanderRow::builder()
                    .title(&title)
                    .use_markup(false)
                    .expanded(position.expanded.contains(&title))
                    .build();
                if let Some(line) = section.footer {
                    fold.set_subtitle(&line);
                }
                group.add(&fold);
                self.focus.track(&title, 0, &fold);
                self.folds.borrow_mut().push(fold.clone());
                Some(fold)
            } else {
                if let Some(title) = section.title {
                    group.set_title(&title);
                }
                group.set_description(section.footer.as_deref());
                None
            };
            self.body.append(&group);
            let mut library = false;
            for line in section.rows {
                let origin = line.origin;
                if let Some(row) = origin.and_then(|id| self.row(id))
                    && !self.supports(row)
                {
                    continue;
                }
                let place = |widget: &gtk::Widget, keep: bool| {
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
                let widget = match line.parts.as_slice() {
                    [Part::Native { slot }] => {
                        let w = match slot {
                            SettingsSlot::Brand => gtk::Image::builder()
                                .icon_name(crate::application_id())
                                .pixel_size(64)
                                .accessible_role(gtk::AccessibleRole::Presentation)
                                .build()
                                .upcast(),
                            SettingsSlot::Sample => self.sample.clone().upcast(),
                            SettingsSlot::Additions => self.additions.clone().upcast(),
                            SettingsSlot::Palette => continue,
                            SettingsSlot::Shortcut
                            | SettingsSlot::Library
                            | SettingsSlot::Login
                            | SettingsSlot::Integration
                            | SettingsSlot::System => {
                                let Some(row) = origin.and_then(|id| self.native.get(&id)) else {
                                    continue;
                                };
                                if line.disabled {
                                    row.set_sensitive(false);
                                }
                                row.clone().upcast()
                            }
                        };
                        place(&w, true);
                        if matches!(slot, SettingsSlot::Library) {
                            place(self.library.problem.upcast_ref(), true);
                            library = true;
                        }
                        w
                    }
                    _ => {
                        let row = self.line(line);
                        place(row.upcast_ref(), false);
                        if origin == Some(RowId::SearchLibrary) {
                            place(self.search_grants.group.upcast_ref(), true);
                        }
                        row.upcast()
                    }
                };
                if let Some(id) = origin {
                    self.focus.track(&format!("{id:?}"), 1, &widget);
                    if let Some((_, grant)) = reveal.as_ref().filter(|(wanted, _)| *wanted == id) {
                        if let Some(fold) = &fold {
                            fold.set_expanded(true);
                        }
                        target = Some(grant.clone().map_or(widget, |row| row.upcast()));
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
        let fallback = self.window.root().and_then(|root| root.focus());
        glib::idle_add_local_once(glib::clone!(
            #[weak(rename_to = s)]
            self,
            move || {
                if s.number.get() != number
                    || !s.window.is_visible()
                    || s.window.root().and_then(|root| root.focus()) != fallback
                {
                    return;
                }
                adjustment.set_value(position.offset);
                if let Some(target) = target {
                    target.set_focusable(true);
                    if !target.grab_focus() {
                        target.child_focus(gtk::DirectionType::TabForward);
                    }
                    if let Some(viewport) = s.scroll.child().and_downcast::<gtk::Viewport>()
                        && target.is_ancestor(&viewport)
                    {
                        viewport.scroll_to(&target, None);
                    }
                } else if let Some(widget) = native_focus.filter(|w| w.is_mapped()) {
                    widget.grab_focus();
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

    fn line(self: &Rc<Self>, line: SettingsLine) -> adw::ActionRow {
        let combo = matches!(&line.parts[..], [Part::Choice { segmented: false, .. }]);
        let row = if combo {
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
        if let Some(date) = line
            .timestamp
            .and_then(|t| glib::DateTime::from_unix_local(t as i64).ok())
            .and_then(|t| t.format("%c").ok())
        {
            if !description.is_empty() {
                description.push('\n');
            }
            description.push_str(&date);
        }
        if line.origin == Some(RowId::SettingsFile) {
            if let Some((file, failed)) = &*self.file.borrow() {
                description = file_location(file, &description, *failed);
            }
            row.set_subtitle_selectable(true);
        }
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
        let actions = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        actions.set_valign(gtk::Align::Center);
        if !combo && !line.link && !line.parts.is_empty() {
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
                            row.set_activatable_widget(Some(&button));
                        }
                        button.reset_relation(gtk::AccessibleRelation::LabelledBy);
                        button.update_property(&[gtk::accessible::Property::Label(&label)]);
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
                        let buttons = adw::ToggleGroup::builder()
                            .can_shrink(true)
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
                        let model = gtk::StringList::new(&labels);
                        let index = options
                            .iter()
                            .position(|o| o.id == selected)
                            .map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
                        let expression = gtk::PropertyExpression::new(
                            gtk::StringObject::static_type(),
                            None::<&gtk::Expression>,
                            "string",
                        );
                        let search = options.len() > 8;
                        let select = move |i: u32| {
                            if let Some(option) = options.get(i as usize) {
                                choose(&option.id);
                            }
                        };
                        if let Some(combo) = row.downcast_ref::<adw::ComboRow>() {
                            combo.set_expression(Some(&expression));
                            combo.set_model(Some(&model));
                            combo.set_selected(index);
                            combo.set_enable_search(search);
                            combo.connect_selected_notify(move |combo| select(combo.selected()));
                            self.focus.track(&menu_id, 0, combo);
                        } else {
                            let menu = gtk::DropDown::builder()
                                .expression(&expression)
                                .model(&model)
                                .selected(index)
                                .enable_search(search)
                                .valign(gtk::Align::Center)
                                .build();
                            menu.update_property(&[label]);
                            menu.connect_selected_notify(move |menu| select(menu.selected()));
                            self.focus.track(&menu_id, 0, &menu);
                            actions.append(&menu);
                        }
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
                    actions.append(entry);
                    row.set_activatable_widget(Some(entry));
                    let (card, child) = (actions.clone(), entry.clone());
                    self.detach.borrow_mut().push(Box::new(move || card.remove(&child)));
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
                Part::Native { .. } => {}
            }
        }
        if let Some(key) = line.key {
            let hint = row
                .tooltip_text()
                .map_or_else(|| key.clone(), |help| format!("{help}\n{key}"));
            row.set_tooltip_text(Some(&hint));
            let menu = key_menu(&line.label, key);
            self.focus.track(&menu_id, 2, &menu);
            row.add_suffix(&menu);
        }
        row
    }

    fn field(self: &Rc<Self>, id: &str, value: &str, typed: SettingsTextKind, auto: bool) -> Rc<Field> {
        // Keep the GTK entry itself. A redraw cannot copy a password into a draft
        // or replace newer typing with the reply to an earlier submit.
        let mut fields = self.fields.borrow_mut();
        let secret = typed == SettingsTextKind::Secret;
        if let Some(field) = fields.get(id) {
            if !secret {
                if field.entry.text().as_str() == *field.original.borrow() && *field.original.borrow() != value {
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
            original: RefCell::new(if secret { String::new() } else { value.into() }),
        });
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

fn action_button(label: &str) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    if let Some(text) = button.child().and_downcast::<gtk::Label>() {
        text.set_wrap(true);
        text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        text.set_max_width_chars(26);
    }
    button
}

fn key_menu(label: &str, key: String) -> gtk::MenuButton {
    let copy = gtk::Button::with_label(&word("settings-copy-key"));
    let popover = gtk::Popover::builder().child(&copy).build();
    copy.connect_clicked(glib::clone!(
        #[weak]
        popover,
        move |button| {
            button.clipboard().set_text(&key);
            popover.popdown();
        }
    ));
    let name = format!("{} · {}", word("settings-copy-key"), label);
    let menu = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .tooltip_text(&name)
        .valign(gtk::Align::Center)
        .popover(&popover)
        .build();
    menu.update_property(&[gtk::accessible::Property::Label(&name)]);
    menu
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
    manager: adw::PreferencesGroup,
    manager_line: std::cell::OnceCell<gtk::Box>,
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
            manager: adw::PreferencesGroup::new(),
            manager_line: Default::default(),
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
                let using = gtk::Button::builder().label(&label).valign(gtk::Align::Center).build();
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
            && self.manager_line.get().is_none()
        {
            let line = manager_line(&sheet.manager);
            self.manager.add(&line);
            let _ = self.manager_line.set(line);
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

fn file_location(file: &SettingsFile, line: &str, failed: bool) -> String {
    let mut lines = Vec::new();
    if failed {
        lines.push(word("settings-file-launch-failed"));
    }
    lines.push(file.note.as_deref().unwrap_or(line).to_owned());
    lines.push(file.path.clone());
    lines.join("\n")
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

/// The picker's keys: each row's button records a new key, and Reset returns to the default.
struct KeyRows {
    rows: Vec<KeyRow>,
    /// The command whose button waits for a key.
    recording: Cell<Option<RowId>>,
    /// Takes the keys of `window` while a button waits. Put there anew each time, so that it comes
    /// before every other shortcut of Settings.
    pressed: gtk::EventControllerKey,
    window: glib::WeakRef<adw::Window>,
    /// The row last changed, which shows the engine's refusal.
    asked: Cell<Option<RowId>>,
    set_key: Box<dyn Fn(RowId, Option<String>)>,
}

struct KeyRow {
    id: RowId,
    row: adw::ActionRow,
    record: gtk::Button,
    reset: gtk::Button,
    help_line: String,
    /// The saved primary key, as the button shows it.
    shown: RefCell<String>,
}

impl KeyRow {
    fn new(row: &Row, words: &BTreeMap<&'static str, String>) -> Self {
        let help_line = words[row.help_line].clone();
        let shown = word("shortcuts-not-assigned");
        let record = gtk::Button::builder()
            .label(&shown)
            .valign(gtk::Align::Center)
            .sensitive(false)
            .build();
        record.update_property(&[gtk::accessible::Property::Label(&words[row.label])]);
        let reset = gtk::Button::builder()
            .label(word("shortcuts-use-default"))
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        let shown_row = adw::ActionRow::builder()
            .title(&words[row.label])
            .subtitle(&help_line)
            .tooltip_text(&words[row.help])
            .use_markup(false)
            .build();
        shown_row.add_suffix(&reset);
        shown_row.add_suffix(&record);
        shown_row.set_activatable_widget(Some(&record));
        Self {
            id: row.id,
            row: shown_row,
            record,
            reset,
            help_line,
            shown: RefCell::new(shown),
        }
    }
}

impl KeyRows {
    fn new(rows: Vec<KeyRow>, window: &adw::Window, set_key: impl Fn(RowId, Option<String>) + 'static) -> Rc<Self> {
        let keys = Rc::new(Self {
            rows,
            recording: Cell::new(None),
            pressed: gtk::EventControllerKey::new(),
            window: window.downgrade(),
            asked: Cell::new(None),
            set_key: Box::new(set_key),
        });
        for row in &keys.rows {
            let id = row.id;
            let weak = Rc::downgrade(&keys);
            row.record.connect_clicked(move |_| {
                if let Some(keys) = weak.upgrade() {
                    let next = (keys.recording.get() != Some(id)).then_some(id);
                    keys.record(next);
                }
            });
            let weak = Rc::downgrade(&keys);
            row.reset.connect_clicked(move |_| {
                if let Some(keys) = weak.upgrade() {
                    keys.change(id, None);
                }
            });
        }
        // The next key pressed while a button waits becomes that row's key.
        keys.pressed.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&keys);
        keys.pressed.connect_key_pressed(move |_, key, code, state| {
            let Some(keys) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let Some(id) = keys.recording.get() else {
                return glib::Propagation::Proceed;
            };
            if crate::keys::is_modifier(key) {
                return glib::Propagation::Stop;
            }
            let modifiers = state & gtk::accelerator_get_default_mod_mask();
            if key == gdk::Key::Escape && modifiers.is_empty() {
                keys.record(None);
            } else {
                let key = crate::keys::latin(key, code, modifiers);
                keys.change(id, Some(crate::keys::binding(key, modifiers)));
            }
            glib::Propagation::Stop
        });
        let weak = Rc::downgrade(&keys);
        window.connect_hide(move |_| {
            if let Some(keys) = weak.upgrade() {
                keys.record(None);
            }
        });
        keys
    }

    fn record(&self, id: Option<RowId>) {
        self.recording.set(id);
        if let Some(window) = self.window.upgrade() {
            match (id, self.pressed.widget()) {
                (Some(_), None) => window.add_controller(self.pressed.clone()),
                (None, Some(_)) => window.remove_controller(&self.pressed),
                _ => {}
            }
        }
        for row in &self.rows {
            let label = if id == Some(row.id) {
                word("shortcuts-record")
            } else {
                row.shown.borrow().clone()
            };
            row.record.set_label(&label);
        }
    }

    fn change(&self, id: RowId, binding: Option<String>) {
        self.record(None);
        self.asked.set(Some(id));
        self.set_enabled(false);
        (self.set_key)(id, binding);
    }

    fn set_enabled(&self, enabled: bool) {
        for row in &self.rows {
            row.record.set_sensitive(enabled);
            row.reset.set_sensitive(enabled);
        }
    }

    fn saved(&self, state: &SettingsResult) {
        let asked = self.asked.take();
        for row in &self.rows {
            let saved = state.keys.iter().find(|key| key.row == Some(row.id));
            row.shown.replace(
                saved
                    .and_then(|key| key.keys.first())
                    .map_or_else(|| word("shortcuts-not-assigned"), crate::keys::shown),
            );
            row.reset.set_visible(saved.is_some_and(|key| key.custom));
            let refusal = state.key_refusal.as_deref().filter(|_| asked == Some(row.id));
            row.row.set_subtitle(refusal.unwrap_or(&row.help_line));
        }
        self.record(self.recording.get());
        self.set_enabled(true);
    }

    fn rejected(&self) {
        let asked = self.asked.take();
        if let Some(row) = self.rows.iter().find(|row| Some(row.id) == asked) {
            row.row.set_subtitle(&word("settings-choice-failed"));
        }
        self.set_enabled(true);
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
    filter.set_name(Some(&names.join(", ")));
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

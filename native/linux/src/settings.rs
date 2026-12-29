mod app_row;
mod detail;
mod login;
mod obsidian;
mod search;
pub mod updates;
mod welcome;

pub use welcome::Welcome;

use crate::Compositor;
use crate::engine::absolute_filename;
use crate::layout_tokens::design;
use crate::word;
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use ibis_core::contract::settings::{
    Preference, PreferenceValue, SettingsDetailTarget, SettingsEditorEndpoint, SettingsEntry, SettingsFile,
    SettingsLibrarySourceId, SettingsLibrarySources, SettingsManagerLine, SettingsResult, SettingsTextKind,
};
use ibis_core::contract::system_actions::{
    IntegrationAction, IntegrationButton, IntegrationResult, MaintenanceAction, MaintenanceOutcome, MaintenanceRequest,
    MaintenanceResult,
};
use ibis_engine::catalogue;
use ibis_engine::settings::declaration::{
    Action, Binding, Capability, ChoiceStyle, Condition, Control, Declaration, Hit, Native, PageId, Row, RowId,
    WritingApp,
};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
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

pub struct Settings {
    window: adw::Window,
    split: adw::NavigationSplitView,
    shortcut: adw::ActionRow,
    additions: adw::PreferencesGroup,
    additions_row: adw::ActionRow,
    pub library: LibraryRow,
    search_grants: Rc<crate::system_search::Grants>,
    preferences: Vec<Rc<PreferenceRow>>,
    sample: gtk::ListBox,
    paste_access: Option<PasteAccess>,
    keys: Rc<KeyRows>,
    toast: adw::ToastOverlay,
    /// The settings file row, whose line names settings Ibis leaves alone.
    file: Option<(adw::ActionRow, String)>,
    editor: Option<Rc<EditorRow>>,
    texts: Vec<Rc<TextRow>>,
    updates: Rc<updates::Updates>,
    /// The dim state words beside rows that open a page of their own.
    states: Vec<(RowId, gtk::Label)>,
    /// The opening shortcut beside the desktop approval row.
    portal: Option<gtk::Label>,
    /// Opens a page's detail from outside Settings.
    detail: detail::Host,
}

/// Settings actions whose controls do not bind a portable preference.
#[derive(Clone)]
pub enum SettingsAct {
    OpenFile,
    Reset,
    ClearHistory,
    SetEditorEndpoint(bool),
    Enter(SettingsEntry, Option<String>),
    Read,
    ChooseLibrary,
    ReloadLibrary,
    Diagnostics,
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

fn confirm_reset(window: &adw::Window, settings_act: Rc<dyn Fn(SettingsAct)>) {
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
    dialog.connect_response(Some("reset"), move |_, _| settings_act(SettingsAct::Reset));
    dialog.present(Some(window));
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

/// Repair or Remove Ibis: the engine's plan, confirmed, then what happened.
/// Remove ends as GNOME apps do: Ibis stops starting at login and quits, and
/// the last dialog says to remove the app in the software app.
fn maintain(window: &adw::Window, action: MaintenanceAction) {
    let window = window.downgrade();
    glib::spawn_future_local(async move {
        let call = move |apply| {
            gio::spawn_blocking(move || {
                let (_session, mut stream) = crate::engine::Process::start()?;
                stream.request_system_maintenance(&MaintenanceRequest { action, apply })
            })
        };
        let Ok(Ok(plan)) = call(None).await else {
            return failed(window.upgrade().as_ref());
        };
        let Some(shown) = window.upgrade() else { return };
        if !show_maintenance(&shown, &plan).await {
            return;
        }
        let Ok(Ok(done)) = call(Some(plan.plan)).await else {
            return failed(window.upgrade().as_ref());
        };
        let Some(shown) = window.upgrade() else { return };
        show_maintenance(&shown, &done).await;
        let removed = done.action == MaintenanceAction::Uninstall
            && done.applied
            && !done.steps.iter().any(|step| step.outcome == MaintenanceOutcome::Failed);
        if removed {
            let _ = login::request(shown.surface(), false, &done.title).await;
            if let Some(app) = shown.application() {
                app.activate_action("quit", None);
            }
        }
    });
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

fn failed(window: Option<&adw::Window>) {
    let Some(window) = window else { return };
    let dialog = adw::AlertDialog::new(Some(&word("picker-native-request-failed")), None);
    dialog.add_response("dismiss", &word("maintenance-ok"));
    dialog.present(Some(window));
}

impl Settings {
    pub fn new(
        parent: &adw::ApplicationWindow,
        declaration: Rc<Declaration>,
        select: impl Fn(LibraryChoice) + 'static,
        select_preference: impl Fn(Preference, PreferenceValue) + 'static,
        set_key: impl Fn(RowId, Option<String>) + 'static,
        settings_act: impl Fn(SettingsAct) + 'static,
        allow_paste: impl Fn(&gtk::Window) + 'static,
    ) -> Self {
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

        let select_preference: Rc<dyn Fn(Preference, PreferenceValue)> = Rc::new(select_preference);
        let select: Rc<dyn Fn(LibraryChoice)> = Rc::new(select);
        let mut shortcut = None;
        let additions = adw::PreferencesGroup::builder().visible(false).build();
        let additions_row = adw::ActionRow::builder().use_markup(false).build();
        let review = gtk::Button::builder()
            .label(word("picker-native-review-additions"))
            .action_name("app.review-ai-additions")
            .valign(gtk::Align::Center)
            .build();
        additions_row.add_suffix(&review);
        additions_row.set_activatable_widget(Some(&review));
        additions.add(&additions_row);
        let mut library = None;
        let search_grants = crate::system_search::Grants::new();
        let mut preferences = Vec::new();
        let sample = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["ibis-results"])
            .build();
        let mut paste_access = None;
        let allow_paste = Rc::new(allow_paste);
        let mut keys = Vec::new();
        let mut file = None;
        let mut editor = None;
        let mut texts = Vec::new();
        let mut states = Vec::new();
        let mut portal = None;
        let updates = updates::Updates::new();
        let settings_act: Rc<dyn Fn(SettingsAct)> = Rc::new(settings_act);
        let text = |id| declaration.words[id].as_str();
        let pages = adw::ViewStack::new();
        let navigation = adw::NavigationView::new();
        let detail = detail::Host {
            window: window.downgrade(),
            navigation: navigation.downgrade(),
            pages: pages.downgrade(),
            declaration: declaration.clone(),
            settings_act: settings_act.clone(),
        };
        let mut targets = Vec::new();

        for page in &declaration.pages {
            let shown = adw::PreferencesPage::builder()
                .title(text(page.title))
                .icon_name(page.symbol)
                .build();
            if page.id == PageId::Ai {
                shown.add(&additions);
            }
            for group in &page.groups {
                let section = adw::PreferencesGroup::new();
                let mut drawn = false;
                let mut inline_pages = Vec::new();
                // The rarer settings fold into one expander row under the page's everyday ones.
                let folded = group.collapsed.then(|| {
                    let fold = adw::ExpanderRow::builder()
                        .title(group.title.map(text).unwrap_or_default())
                        .expanded(false)
                        .build();
                    section.add(&fold);
                    fold
                });
                let place = |widget: &gtk::Widget| match &folded {
                    Some(fold) => fold.add_row(widget),
                    None => section.add(widget),
                };
                if let Some(title) = group.title.filter(|_| folded.is_none()) {
                    section.set_title(text(title));
                }
                if let Some(footer) = group.footer {
                    match &folded {
                        // A closed group's line says what it holds, under its title.
                        Some(fold) => fold.set_subtitle(text(footer)),
                        None => section.set_description(Some(text(footer))),
                    }
                }
                // One renderer per kind; the engine declares here only the kinds this window draws.
                let mut previous = None;
                for row in &group.rows {
                    if row.capability == Capability::ClipboardRestore
                        && !crate::give_back::supported(&gtk::prelude::WidgetExt::display(&window))
                    {
                        continue;
                    }
                    // A row that only works while the switch above it is on sits indented under it.
                    let follows = matches!(row.enabled_when, Some(Condition::On { key }) if previous == Some(key));
                    previous = match row.binding {
                        Binding::Preference { key } => Some(key),
                        _ => None,
                    };
                    let rendered = match row.control {
                        Control::Shortcut { .. } if matches!(row.binding, Binding::Command) => {
                            let key = KeyRow::new(row, &declaration.words);
                            let rendered = key.row.clone();
                            keys.push(key);
                            rendered
                        }
                        Control::Shortcut { .. } => {
                            let rendered = opening_shortcut(row, &declaration.words);
                            shortcut = Some(rendered.clone());
                            rendered
                        }
                        Control::Library { choose } => {
                            let act = settings_act.clone();
                            let view = LibraryRow::new(row, &declaration.words, Rc::clone(&select));
                            let button = gtk::Button::builder()
                                .label(&declaration.words[choose])
                                .valign(gtk::Align::Center)
                                .build();
                            button.connect_clicked(move |_| act(SettingsAct::ChooseLibrary));
                            view.row.add_suffix(&button);
                            view.row.set_activatable_widget(Some(&button));
                            // A screen reader hears what it does, not the row's title again.
                            button.reset_relation(gtk::AccessibleRelation::LabelledBy);
                            button.update_property(&[gtk::accessible::Property::Label(&declaration.words[choose])]);
                            let rendered = view.row.clone();
                            inline_pages.extend([view.found.clone(), view.manager.clone()]);
                            library = Some(view);
                            rendered
                        }
                        // A row that sums up a page of its own: its state, dimmed, and a chevron, as GNOME Settings does.
                        Control::Detail {
                            button: None,
                            ref target,
                            ..
                        } if matches!(row.binding, Binding::DetailLink) => {
                            let shown = action_row(row, &declaration.words);
                            let state = link_suffix(&shown);
                            states.push((row.id, state));
                            let page = row
                                .target
                                .and_then(|target| declaration.pages.iter().find(|page| page.id == target))
                                .map(|page| page.title);
                            let (detail, target) = (detail.clone(), target.clone());
                            shown.connect_activated(glib::clone!(
                                #[weak]
                                pages,
                                move |_| match page {
                                    Some(page) => pages.set_visible_child_name(page),
                                    None => detail.open(target.clone()),
                                }
                            ));
                            shown
                        }
                        Control::Detail { button, ref target, .. } => {
                            let header = action_row(row, &declaration.words);
                            if let Some(button) = button {
                                let press = gtk::Button::with_label(text(button));
                                press.set_valign(gtk::Align::Center);
                                let (detail, target) = (detail.clone(), target.clone());
                                press.connect_clicked(move |_| detail.open(target.clone()));
                                header.add_suffix(&press);
                                header.set_activatable_widget(Some(&press));
                            } else {
                                // A page drawn in place is a group of its own, headed by its row's words.
                                let inline = adw::PreferencesGroup::new();
                                // These pages already open with their name and explanation.
                                if !matches!(
                                    target,
                                    SettingsDetailTarget::PauseAi {} | SettingsDetailTarget::AboutVersion {}
                                ) {
                                    inline.set_title(&header.title());
                                    inline.set_description(header.subtitle().as_deref());
                                }
                                inline.add(&detail.inline(target.clone()));
                                let anchor = inline.clone().upcast();
                                inline_pages.push(inline);
                                targets.push((
                                    Hit {
                                        page: page.id,
                                        row: row.id,
                                    },
                                    shown.clone(),
                                    text(row.label).to_owned(),
                                    anchor,
                                ));
                                continue;
                            }
                            header
                        }
                        Control::Toggle { .. }
                            if matches!(
                                row.binding,
                                Binding::Native {
                                    key: ibis_engine::settings::declaration::Native::LoginItem
                                }
                            ) =>
                        {
                            login::row(row, &declaration.words, &window, Rc::new(|_, _| {}))
                        }
                        Control::Integration { app } => integration_row(app, row, &declaration.words, &window),
                        _ if let Binding::Native { key } = &row.binding
                            && let Some(shown) = match key {
                                Native::Updates => Some(updates.status_row(row, &declaration.words)),
                                Native::AutomaticUpdates => Some(updates.checks_row(row, &declaration.words)),
                                Native::UpdateChannel => Some(updates.channel_row(row, &declaration.words)),
                                _ => None,
                            } =>
                        {
                            shown
                        }
                        Control::Toggle { .. } | Control::Choice { .. } => {
                            let Some(preference) =
                                PreferenceRow::new(row, &declaration.words, Rc::clone(&select_preference))
                            else {
                                continue;
                            };
                            let rendered = preference.row.clone();
                            if follows {
                                rendered.add_prefix(&gtk::Box::builder().width_request(design::GAP_GROUP).build());
                            }
                            preferences.push(preference);
                            rendered
                        }
                        Control::Action { button } => {
                            let Binding::Action { key } = row.binding else {
                                unreachable!("a button needs a command")
                            };
                            let shown = action_row(row, &declaration.words);
                            let button = gtk::Button::builder()
                                .label(text(button))
                                .valign(gtk::Align::Center)
                                .build();
                            shown.add_suffix(&button);
                            shown.set_activatable_widget(Some(&button));
                            if matches!(key, Action::OpenSettingsFile) {
                                file = Some((shown.clone(), text(row.help_line).to_owned()));
                            }
                            let settings_act = Rc::clone(&settings_act);
                            button.connect_clicked(glib::clone!(
                                #[weak]
                                window,
                                move |_| match key {
                                    Action::OpenSettingsFile => settings_act(SettingsAct::OpenFile),
                                    Action::ResetSettings => confirm_reset(&window, Rc::clone(&settings_act)),
                                    Action::ReloadLibrary => settings_act(SettingsAct::ReloadLibrary),
                                    Action::RepairIbis => maintain(&window, MaintenanceAction::Repair),
                                    Action::RemoveIbis => maintain(&window, MaintenanceAction::Uninstall),
                                    Action::CopyDiagnostics => settings_act(SettingsAct::Diagnostics),
                                    Action::OpenLanguageSettings => unreachable!("macOS only"),
                                }
                            ));
                            shown
                        }
                        Control::EditorEndpoint => {
                            let endpoint = EditorRow::new(row, &declaration.words, settings_act.clone());
                            let shown = endpoint.row.clone();
                            editor = Some(endpoint);
                            shown
                        }
                        Control::Status { .. }
                            if matches!(
                                row.binding,
                                Binding::Native {
                                    key: Native::PasteAccess
                                }
                            ) && row.target.is_none() =>
                        {
                            let access = PasteAccess::new(row, &declaration.words, &window, allow_paste.clone());
                            let shown = access.row.clone();
                            paste_access = Some(access);
                            shown
                        }
                        // A system fact GTK has no live check for shows its line, and opens the page that owns it.
                        Control::Status { .. } => {
                            let shown = action_row(row, &declaration.words);
                            if let Some(target) = row.target
                                && let Some(target) = declaration
                                    .pages
                                    .iter()
                                    .find(|page| page.id == target)
                                    .map(|page| page.title)
                            {
                                let state = link_suffix(&shown);
                                // The desktop's approval is the opening shortcut; the row shows it.
                                if matches!(
                                    row.binding,
                                    Binding::Native {
                                        key: Native::ShortcutPortal
                                    }
                                ) {
                                    portal = Some(state);
                                }
                                shown.connect_activated(glib::clone!(
                                    #[weak]
                                    pages,
                                    move |_| pages.set_visible_child_name(target)
                                ));
                            }
                            shown
                        }
                        Control::Text {
                            placeholder,
                            typed,
                            ref entry,
                        } => {
                            let field = TextRow::new(
                                row,
                                &declaration.words,
                                placeholder,
                                entry.clone(),
                                settings_act.clone(),
                            );
                            let shown = field.row.clone();
                            field.entry.set_input_purpose(input_purpose(typed));
                            texts.push(field);
                            shown
                        }
                    };
                    place(rendered.upcast_ref());
                    drawn = true;
                    if row.id == RowId::SearchLibrary {
                        place(search_grants.group.upcast_ref());
                    }
                    if matches!(row.control, Control::Library { .. })
                        && let Some(library) = &library
                    {
                        place(library.problem.upcast_ref());
                    }
                    targets.push((
                        Hit {
                            page: page.id,
                            row: row.id,
                        },
                        shown.clone(),
                        rendered.title().to_string(),
                        rendered.upcast(),
                    ));
                }
                if group.id == "appearance" {
                    section.add(&sample);
                }
                // A heading over rows this window does not draw would stand alone.
                if drawn {
                    shown.add(&section);
                }
                for inline in &inline_pages {
                    shown.add(inline);
                }
            }
            pages.add_titled_with_icon(&shown, Some(page.title), text(page.title), page.symbol);
        }

        let keys = KeyRows::new(keys, &window, set_key);
        let toast = adw::ToastOverlay::new();
        let split = search::layout(&window, pages, targets, declaration, &search_grants.group);
        navigation.add(&adw::NavigationPage::new(&split, &word("shortcuts-command-settings")));
        toast.set_child(Some(&navigation));
        window.set_content(Some(&toast));
        // On a page inside another, Escape goes back; on the first it closes Settings.
        let back = gtk::ShortcutController::new();
        back.set_propagation_phase(gtk::PropagationPhase::Capture);
        back.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("Escape"),
            Some(gtk::CallbackAction::new(glib::clone!(
                #[weak]
                window,
                #[weak]
                navigation,
                #[upgrade_or]
                glib::Propagation::Proceed,
                move |_, _| {
                    if window.visible_dialog().is_none() && navigation.pop() {
                        glib::Propagation::Stop
                    } else {
                        glib::Propagation::Proceed
                    }
                }
            ))),
        ));
        window.add_controller(back);

        Self {
            window,
            split,
            shortcut: shortcut.expect("the Linux Settings declaration has an opening shortcut"),
            additions,
            additions_row,
            search_grants,
            library: library.expect("the Linux Settings declaration has a library"),
            preferences,
            sample,
            paste_access,
            keys,
            toast,
            file,
            editor,
            texts,
            updates,
            states,
            portal,
            detail,
        }
    }

    pub fn set_ai_additions(&self, label: Option<&str>) {
        self.additions_row.set_title(label.unwrap_or_default());
        if let Some(button) = self.additions_row.activatable_widget() {
            button.update_property(&[gtk::accessible::Property::Description(label.unwrap_or_default())]);
        }
        self.additions.set_visible(label.is_some());
    }

    pub fn open_page(&self, page: PageId) {
        if let Some(navigation) = self.detail.navigation.upgrade() {
            while navigation.pop() {}
        }
        if let Some(pages) = self.detail.pages.upgrade()
            && let Some(shown) = self.detail.declaration.pages.iter().find(|shown| shown.id == page)
        {
            pages.set_visible_child_name(shown.title);
            self.split.set_show_content(true);
        }
    }

    pub fn open_detail(&self, page: PageId, target: SettingsDetailTarget) {
        self.open_page(page);
        self.detail.open(target);
    }

    /// Opens the settings file in the app this desktop edits it with; its note says why it does not read.
    pub fn open_file(&self, file: &SettingsFile) {
        // A handler can accept the launch and then fail to start. Leave the path visible either way.
        let Some((row, line)) = &self.file else { return };
        row.set_subtitle(&file_location(file, line, false));
        let failure = file_location(file, line, true);
        row.set_subtitle_selectable(true);
        let row = row.downgrade();
        gtk::FileLauncher::new(Some(&gio::File::for_path(&file.path))).launch(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| {
                if result.is_err()
                    && let Some(row) = row.upgrade()
                {
                    row.set_subtitle(&failure);
                }
            },
        );
    }

    pub fn present(&self, shortcut: Option<&str>) {
        if !self.window.is_visible() {
            self.open_page(PageId::General);
        }
        self.set_shortcut(shortcut);
        self.library.loading();
        for preference in &self.preferences {
            preference.set_enabled(false);
        }
        self.keys.set_enabled(false);
        for text in &self.texts {
            text.row.set_sensitive(false);
        }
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
        show_shortcut(&self.shortcut, status);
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

    pub fn saved(&self, state: &SettingsResult) {
        for preference in &self.preferences {
            preference.confirm(&state.preferences.value(preference.key));
            if let Some(key) = preference.depends_on
                && state.preferences.value(key) == PreferenceValue::Switch(false)
            {
                preference.set_enabled(false);
            }
        }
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
        for (row, label) in &self.states {
            let value = state.row_state(*row);
            label.set_label(value.unwrap_or_default());
            label.set_tooltip_text(value);
        }
        if let Some(editor) = &self.editor {
            editor.saved(&state.editor_endpoint);
        }
        for text in &self.texts {
            text.saved(state);
        }
        if let Some((row, line)) = &self.file {
            row.set_subtitle(state.file.note.as_deref().unwrap_or(line));
        }
        self.library.saved(state);
        self.search_grants.refresh();
    }

    /// The engine refused a change: the rows waiting for it say so and can be changed again.
    pub fn rejected_preference(&self) {
        for preference in &self.preferences {
            preference.reject();
        }
        self.keys.rejected();
        if let Some(editor) = &self.editor
            && !editor.toggle.is_sensitive()
        {
            editor.show_switch(editor.confirmed.get());
            editor.row.set_subtitle(&word("settings-choice-failed"));
        }
    }

    pub fn text_finished(&self, saved: bool) {
        for text in &self.texts {
            if text.applying.replace(false) && !saved {
                text.row.set_subtitle(&word("settings-choice-failed"));
                text.row.set_sensitive(true);
            }
        }
    }

    pub fn unavailable(&self) {
        for preference in &self.preferences {
            preference.set_enabled(false);
        }
        self.keys.set_enabled(false);
        if let Some(editor) = &self.editor {
            editor.toggle.set_sensitive(false);
            editor.copy.set_visible(false);
        }
        for text in &self.texts {
            text.row.set_sensitive(false);
            text.applying.set(false);
        }
        self.library.unavailable();
    }

    pub fn paste_access(&self, enabled: bool, ready: bool) {
        if let Some(access) = &self.paste_access {
            access.update(enabled, ready);
        }
    }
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

/// A line of text kept as it is declared, saved with Return or Apply.
struct TextRow {
    id: RowId,
    row: adw::ActionRow,
    entry: gtk::Entry,
    help: String,
    needs: Option<Preference>,
    saved: RefCell<Option<String>>,
    applying: Cell<bool>,
}

impl TextRow {
    fn new(
        row: &Row,
        words: &BTreeMap<&'static str, String>,
        placeholder: Option<&str>,
        of: SettingsEntry,
        act: Rc<dyn Fn(SettingsAct)>,
    ) -> Rc<Self> {
        let shown = action_row(row, words);
        let entry = gtk::Entry::builder().valign(gtk::Align::Center).width_chars(20).build();
        entry.set_placeholder_text(placeholder.map(|id| words[id].as_str()));
        entry.update_property(&[gtk::accessible::Property::Label(&words[row.label])]);
        let apply = gtk::Button::builder()
            .label(word("picker-apply"))
            .valign(gtk::Align::Center)
            .build();
        shown.add_suffix(&entry);
        shown.add_suffix(&apply);
        shown.set_activatable_widget(Some(&entry));
        shown.set_sensitive(false);
        let field = Rc::new(Self {
            id: row.id,
            row: shown,
            entry,
            help: words[row.help_line].clone(),
            needs: row.enabled_when.as_ref().map(|Condition::On { key }| *key),
            saved: RefCell::default(),
            applying: Cell::new(false),
        });
        let submit = Rc::new(glib::clone!(
            #[weak]
            field,
            move || {
                let text = field.entry.text();
                let value = (!text.trim().is_empty()).then(|| text.trim().to_owned());
                if field.row.is_sensitive() && value != *field.saved.borrow() && !field.applying.replace(true) {
                    field.row.set_sensitive(false);
                    act(SettingsAct::Enter(of.clone(), value));
                }
            }
        ));
        field.entry.connect_activate({
            let submit = submit.clone();
            move |_| submit()
        });
        apply.connect_clicked(move |_| submit());
        field
    }

    fn saved(&self, state: &SettingsResult) {
        if self.applying.get() {
            return;
        }
        let saved = state.row_state(self.id);
        if self.saved.borrow().as_deref() != saved {
            // A fresh snapshot can arrive while the person is editing.
            // Only replace the text we last put in the entry ourselves.
            if self.entry.text().as_str() == self.saved.borrow().as_deref().unwrap_or_default() {
                self.entry.set_text(saved.unwrap_or_default());
            }
            self.saved.replace(saved.map(str::to_owned));
            self.row.set_subtitle(&self.help);
        }
        let ready = self
            .needs
            .is_none_or(|key| state.preferences.value(key) == PreferenceValue::Switch(true));
        self.row.set_sensitive(ready);
    }
}

struct EditorRow {
    row: adw::ActionRow,
    toggle: gtk::Switch,
    copy: gtk::Button,
    address: RefCell<Option<String>>,
    help: String,
    applying: Cell<bool>,
    confirmed: Cell<bool>,
}

impl EditorRow {
    fn new(row: &Row, words: &BTreeMap<&'static str, String>, act: Rc<dyn Fn(SettingsAct)>) -> Rc<Self> {
        let shown = action_row(row, words);
        let toggle = gtk::Switch::builder()
            .valign(gtk::Align::Center)
            .sensitive(false)
            .build();
        toggle.update_property(&[gtk::accessible::Property::Label(&words[row.label])]);
        let copy = gtk::Button::with_label(&words["citations-editor-copy"]);
        copy.set_valign(gtk::Align::Center);
        copy.set_tooltip_text(Some(&words["citations-editor-address-description"]));
        copy.set_visible(false);
        shown.add_suffix(&copy);
        shown.add_suffix(&toggle);
        shown.set_activatable_widget(Some(&toggle));
        let editor = Rc::new(Self {
            row: shown,
            toggle,
            copy,
            address: RefCell::default(),
            help: words[row.help_line].clone(),
            applying: Cell::new(false),
            confirmed: Cell::new(false),
        });
        editor.toggle.connect_active_notify(glib::clone!(
            #[weak]
            editor,
            move |switch| {
                if !editor.applying.get() {
                    switch.set_sensitive(false);
                    act(SettingsAct::SetEditorEndpoint(switch.is_active()));
                }
            }
        ));
        editor.copy.connect_clicked(glib::clone!(
            #[weak]
            editor,
            move |button| {
                if let Some(address) = editor.address.borrow().as_deref() {
                    button.clipboard().set_text(address);
                }
            }
        ));
        editor
    }

    fn show_switch(&self, on: bool) {
        self.applying.set(true);
        self.toggle.set_active(on);
        self.toggle.set_sensitive(true);
        self.applying.set(false);
    }

    fn saved(&self, state: &SettingsEditorEndpoint) {
        self.confirmed.set(state.on);
        self.show_switch(state.on);
        let subtitle = match state.address.as_deref().or(state.note.as_deref()) {
            Some(detail) => format!("{}\n{detail}", self.help),
            None => self.help.clone(),
        };
        self.row.set_subtitle(&subtitle);
        self.copy.set_visible(state.address.is_some());
        self.address.replace(state.address.clone());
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

/// A row bound to one saved preference: a switch or a menu of choices.
struct PreferenceRow {
    key: Preference,
    /// The switch this row waits on: dimmed while that switch is off.
    depends_on: Option<Preference>,
    row: adw::ActionRow,
    help_line: String,
    control: PreferenceControl,
    /// Set while the row shows a saved value, so showing it sends nothing.
    applying: Cell<bool>,
    pending: Cell<bool>,
    confirmed: RefCell<Option<PreferenceValue>>,
}

enum PreferenceControl {
    Toggle(adw::SwitchRow),
    Choice {
        button: gtk::MenuButton,
        action: gio::SimpleAction,
        options: Vec<(&'static str, String)>,
    },
    /// Two or three choices side by side.
    Segmented(adw::ToggleGroup),
}

impl PreferenceRow {
    fn new(
        row: &Row,
        words: &BTreeMap<&'static str, String>,
        select: Rc<dyn Fn(Preference, PreferenceValue)>,
    ) -> Option<Rc<Self>> {
        let Binding::Preference { key } = row.binding else {
            return None;
        };
        let label = words[row.label].as_str();
        let help_line = words[row.help_line].clone();
        let switch = matches!(row.control, Control::Toggle { .. }).then(adw::SwitchRow::new);
        let shown: adw::ActionRow = switch.clone().map_or_else(adw::ActionRow::new, |row| row.upcast());
        shown.set_title(label);
        shown.set_subtitle(&help_line);
        shown.set_tooltip_text(Some(&words[row.help]));
        shown.set_use_markup(false);
        let control = match row.control {
            Control::Toggle { .. } => {
                let switch = switch?;
                if let Some(widget) = shown.activatable_widget() {
                    widget.update_property(&[gtk::accessible::Property::Label(label)]);
                }
                PreferenceControl::Toggle(switch)
            }
            Control::Choice {
                options,
                style: ChoiceStyle::Segmented,
                ..
            } => {
                let group = adw::ToggleGroup::builder()
                    .valign(gtk::Align::Center)
                    .can_shrink(false)
                    .build();
                for option in options {
                    group.add(
                        adw::Toggle::builder()
                            .name(option.id)
                            .label(&words[option.label])
                            .build(),
                    );
                }
                group
                    .upcast_ref::<gtk::Widget>()
                    .update_property(&[gtk::accessible::Property::Label(label)]);
                shown.add_suffix(&group);
                PreferenceControl::Segmented(group)
            }
            Control::Choice {
                options,
                style: ChoiceStyle::Menu,
                ..
            } => {
                let options: Vec<_> = options
                    .iter()
                    .map(|option| (option.id, words[option.label].clone()))
                    .collect();
                let menu = gio::Menu::new();
                for (id, label) in &options {
                    let item = gio::MenuItem::new(Some(label), None);
                    item.set_action_and_target_value(Some("preference.choose"), Some(&(*id).to_variant()));
                    menu.append_item(&item);
                }
                let action = gio::SimpleAction::new_stateful("choose", Some(glib::VariantTy::STRING), &"".to_variant());
                let actions = gio::SimpleActionGroup::new();
                actions.add_action(&action);
                let button = gtk::MenuButton::builder()
                    .valign(gtk::Align::Center)
                    .menu_model(&menu)
                    .label("")
                    .build();
                button.insert_action_group("preference", Some(&actions));
                button.update_property(&[gtk::accessible::Property::Label(label)]);
                shown.add_suffix(&button);
                shown.set_activatable_widget(Some(&button));
                PreferenceControl::Choice {
                    button,
                    action,
                    options,
                }
            }
            Control::Shortcut { .. }
            | Control::Library { .. }
            | Control::Detail { .. }
            | Control::Status { .. }
            | Control::Integration { .. }
            | Control::EditorEndpoint
            | Control::Text { .. }
            | Control::Action { .. } => return None,
        };
        let preference = Rc::new(Self {
            key,
            depends_on: row.enabled_when.as_ref().map(|Condition::On { key }| *key),
            row: shown,
            help_line,
            control,
            applying: Cell::new(false),
            pending: Cell::new(false),
            confirmed: RefCell::new(None),
        });
        match &preference.control {
            PreferenceControl::Toggle(switch) => {
                switch.connect_active_notify(glib::clone!(
                    #[weak]
                    preference,
                    move |switch| {
                        if !preference.applying.get() {
                            preference.begin_change();
                            select(preference.key, PreferenceValue::Switch(switch.is_active()));
                        }
                    }
                ));
            }
            PreferenceControl::Choice { action, .. } => {
                action.connect_activate(glib::clone!(
                    #[weak]
                    preference,
                    move |action, target| {
                        if let Some(id) = target.and_then(|value| value.str())
                            && action.state().and_then(|state| state.get::<String>()).as_deref() != Some(id)
                        {
                            preference.begin_change();
                            select(preference.key, PreferenceValue::Choice(id.into()));
                        }
                    }
                ));
            }
            PreferenceControl::Segmented(group) => {
                group.connect_active_name_notify(glib::clone!(
                    #[weak]
                    preference,
                    move |group| {
                        if !preference.applying.get()
                            && let Some(id) = group.active_name()
                        {
                            preference.begin_change();
                            select(preference.key, PreferenceValue::Choice(id.as_str().into()));
                        }
                    }
                ));
            }
        }
        preference.set_enabled(false);
        Some(preference)
    }

    fn begin_change(&self) {
        self.pending.set(true);
        self.set_enabled(false);
    }

    fn reject(&self) {
        if self.pending.replace(false) {
            if let Some(saved) = self.confirmed.take() {
                self.confirm(&saved);
            }
            self.row.set_subtitle(&word("settings-choice-failed"));
        }
    }

    /// Show the saved value; a choice this Ibis does not offer shows none.
    fn confirm(&self, saved: &PreferenceValue) {
        self.pending.set(false);
        self.confirmed.replace(Some(saved.clone()));
        self.applying.set(true);
        match (&self.control, saved) {
            (PreferenceControl::Toggle(switch), PreferenceValue::Switch(on)) => switch.set_active(*on),
            (
                PreferenceControl::Choice {
                    button,
                    action,
                    options,
                },
                PreferenceValue::Choice(saved),
            ) => {
                let known = options.iter().find(|(id, _)| id == saved);
                action.set_state(&known.map_or("", |(id, _)| *id).to_variant());
                button.set_label(known.map_or("", |(_, label)| label.as_str()));
            }
            (PreferenceControl::Segmented(group), PreferenceValue::Choice(saved)) => {
                group.set_active_name(Some(saved.as_str()));
            }
            (PreferenceControl::Toggle(_), PreferenceValue::Choice(_))
            | (PreferenceControl::Choice { .. } | PreferenceControl::Segmented(_), PreferenceValue::Switch(_)) => (),
        }
        self.applying.set(false);
        self.row.set_subtitle(&self.help_line);
        self.set_enabled(true);
    }

    fn set_enabled(&self, enabled: bool) {
        self.row.set_sensitive(enabled);
        if let PreferenceControl::Choice { action, .. } = &self.control {
            action.set_enabled(enabled);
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

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_engine::settings::declaration::{self, Capability, Platform, RowId};

    #[test]
    fn settings_file_launch_preserves_the_note_and_path_on_failure() {
        let file = SettingsFile {
            path: "/invented/settings.json".into(),
            note: Some("Check line 4".into()),
        };
        let shown = file_location(&file, "", false);
        assert_eq!(shown, "Check line 4\n/invented/settings.json");
        let failed = file_location(&file, "", true);
        assert!(failed.ends_with(&shown) && failed.len() > shown.len() + 1);
    }

    fn descendant<T: IsA<gtk::Widget>>(root: &gtk::Widget) -> Option<T> {
        if let Ok(widget) = root.clone().downcast::<T>() {
            return Some(widget);
        }
        let mut child = root.first_child();
        while let Some(widget) = child {
            if let Some(found) = descendant(&widget) {
                return Some(found);
            }
            child = widget.next_sibling();
        }
        None
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn settings_controls_send_requests_and_reveal_engine_search_results() {
        adw::init().unwrap();
        let manager = SettingsManagerLine {
            line: "Invented library".into(),
            link: "Open example".into(),
            url: "https://example.invalid".into(),
        };
        let line = manager_line(&manager);
        let link = descendant::<gtk::LinkButton>(line.upcast_ref()).unwrap();
        assert_eq!(link.label().as_deref(), Some(manager.link.as_str()));
        assert_eq!(link.uri(), manager.url);
        let parent = adw::ApplicationWindow::builder().build();
        let declaration = Rc::new(declaration::compile(Platform::Linux, catalogue::language()).unwrap());
        let changes = Rc::new(RefCell::new(Vec::new()));
        let recorded = changes.clone();
        let diagnostics = Rc::new(Cell::new(0));
        let copied = diagnostics.clone();
        let settings = Settings::new(
            &parent,
            declaration,
            |_| panic!("opening Settings saved a library"),
            |_, _| panic!("opening Settings saved a preference"),
            |_, _| panic!("opening Settings saved a key"),
            move |action| match action {
                SettingsAct::Diagnostics => copied.set(copied.get() + 1),
                SettingsAct::Enter(_, value) => recorded.borrow_mut().push(value),
                _ => panic!("opening Settings acted on the settings file"),
            },
            |_| panic!("opening Settings asked for paste access"),
        );
        let email = &settings.texts[0];
        email.entry.set_text("reader@example.org");
        email.entry.emit_by_name::<()>("activate", &[]);
        assert!(changes.borrow().is_empty());
        email.row.set_sensitive(true);
        email.entry.set_text(" reader@example.org ");
        assert!(changes.borrow().is_empty());
        email.entry.emit_by_name::<()>("activate", &[]);
        email.entry.emit_by_name::<()>("activate", &[]);
        assert_eq!(changes.borrow().as_slice(), [Some("reader@example.org".to_owned())]);
        settings.text_finished(false);
        assert!(email.entry.is_sensitive());
        assert_eq!(
            email.row.subtitle().as_deref(),
            Some(word("settings-choice-failed").as_str())
        );

        fn labels(widget: &gtk::Widget, found: &mut Vec<gtk::Label>) {
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                found.push(label.clone());
            }
            let mut child = widget.first_child();
            while let Some(widget) = child {
                labels(&widget, found);
                child = widget.next_sibling();
            }
        }
        // The declaration builds the rows. Their bindings arrive with settings/read.
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shell-replies/settings-read.json");
        let capture: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let state = serde_json::from_value(capture["transcript"][1]["engine"]["result"].clone()).unwrap();
        settings.keys.saved(&state);
        let mut found = Vec::new();
        labels(settings.window.upcast_ref(), &mut found);
        let redo = found.iter().find(|label| label.text() == "Shift+Ctrl+Z").unwrap();
        assert_eq!(
            redo.ancestor(adw::ActionRow::static_type())
                .and_downcast::<adw::ActionRow>()
                .unwrap()
                .title(),
            "Redo"
        );
        // Both Settings and About send the same native clipboard effect.
        for label in found
            .iter()
            .filter(|label| label.text() == word("settings-diagnostics"))
        {
            let row = label
                .ancestor(adw::ActionRow::static_type())
                .and_downcast::<adw::ActionRow>()
                .unwrap();
            row.activatable_widget()
                .and_downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked();
        }
        assert_eq!(diagnostics.get(), 2);

        let split = settings
            .toast
            .child()
            .and_downcast::<adw::NavigationView>()
            .and_then(|view| view.visible_page())
            .and_then(|page| page.child())
            .and_downcast::<adw::NavigationSplitView>()
            .unwrap();
        let search = descendant::<gtk::SearchEntry>(split.upcast_ref()).unwrap();
        let toolbar = split
            .content()
            .and_then(|page| page.child())
            .and_downcast::<adw::ToolbarView>()
            .unwrap();
        assert!(gtk::test_accessible_has_property(
            &search,
            gtk::AccessibleProperty::Label
        ));
        assert_eq!(search.key_capture_widget().as_ref(), Some(split.upcast_ref()));
        let content = toolbar.content().and_downcast::<gtk::Stack>().unwrap();
        let library = || ibis_core::contract::system_actions::SpotlightLibrary {
            id: ibis_core::contract::LibraryId::new("shore").unwrap(),
            name: "shore".into(),
            enabled: true,
            shortcuts: false,
        };
        let title = crate::word_with("picker-desktop-search-library", &[("name", "shore")]);
        search.set_text("desktop search");
        settings.search_grants.show(vec![library()]);
        let group = &settings.search_grants.group;
        let switch = descendant::<adw::SwitchRow>(group.upcast_ref()).unwrap();
        settings.search_grants.show(vec![library()]);
        assert_eq!(descendant::<adw::SwitchRow>(group.upcast_ref()), Some(switch));
        let results = descendant::<gtk::ListBox>(&content.visible_child().unwrap()).unwrap();
        assert_eq!(
            results
                .row_at_index(0)
                .and_downcast::<adw::ActionRow>()
                .unwrap()
                .title(),
            title
        );
        let file = settings.file.as_ref().unwrap().0.title();
        search.set_text(&file);
        let results = descendant::<gtk::ListBox>(&content.visible_child().unwrap()).unwrap();
        let result = results.row_at_index(0).and_downcast::<adw::ActionRow>().unwrap();
        assert_eq!(result.title(), file);
        adw::prelude::ActionRowExt::activate(&result);
        assert!(search.text().is_empty());
        let pages = descendant::<adw::ViewStack>(&content.visible_child().unwrap()).unwrap();
        let page = pages.visible_child().and_downcast::<adw::PreferencesPage>().unwrap();
        assert_eq!(page.title(), result.subtitle().unwrap());

        let citing = pages.child_by_name("settings-citing").unwrap();
        let editors = pages.child_by_name("settings-editor-title").unwrap();
        settings.open_page(PageId::Ai);
        let additions = &settings.additions_row;
        assert_eq!(
            additions.ancestor(adw::PreferencesPage::static_type()),
            pages.visible_child()
        );
        assert!(!settings.additions.get_visible());
        let review = additions.activatable_widget().and_downcast::<gtk::Button>().unwrap();
        assert_eq!(review.action_name().as_deref(), Some("app.review-ai-additions"));
        assert_eq!(review.label().unwrap(), word("picker-native-review-additions"));
        let actions = gio::SimpleActionGroup::new();
        let open = gio::SimpleAction::new("review-ai-additions", None);
        let presses = Rc::new(Cell::new(0));
        let count = presses.clone();
        open.connect_activate(move |_, _| count.set(count.get() + 1));
        actions.add_action(&open);
        settings.window.insert_action_group("app", Some(&actions));
        for label in ["Two invented additions", "One invented addition"] {
            settings.set_ai_additions(Some(label));
            assert!(settings.additions.get_visible());
            assert_eq!(additions.title(), label);
            assert!(gtk::test_accessible_has_property(
                &review,
                gtk::AccessibleProperty::Description
            ));
        }
        assert_eq!(presses.get(), 0);
        review.emit_clicked();
        assert_eq!(presses.get(), 1);
        settings.set_ai_additions(None);
        assert!(!settings.additions.get_visible());
        assert!(additions.title().is_empty());

        let access = settings.paste_access.as_ref().unwrap();
        assert_eq!(
            access.row.ancestor(adw::PreferencesPage::static_type()).as_ref(),
            Some(&citing),
            "Citing owns the live paste access row"
        );
        settings.open_page(PageId::Editors);
        assert_eq!(pages.visible_child().as_ref(), Some(&editors));

        settings.window.set_default_size(600, 400);
        settings.window.present();
        let context = glib::MainContext::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !split.is_collapsed() {
            assert!(std::time::Instant::now() < deadline, "Settings did not collapse");
            context.iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(split.shows_content());
        let sidebar = split.sidebar().unwrap();
        assert_eq!(search.key_capture_widget().as_ref(), Some(sidebar.upcast_ref()));
        let ctrl_f = gtk::ShortcutTrigger::parse_string("<Control>f").unwrap().to_str();
        let search_shortcut = settings
            .window
            .observe_controllers()
            .iter::<glib::Object>()
            .filter_map(|controller| controller.ok()?.downcast::<gtk::ShortcutController>().ok())
            .find_map(|controller| {
                controller
                    .iter::<glib::Object>()
                    .filter_map(|shortcut| shortcut.ok()?.downcast::<gtk::Shortcut>().ok())
                    .find(|shortcut| shortcut.trigger().is_some_and(|trigger| trigger.to_str() == ctrl_f))
            })
            .unwrap();
        assert!(search_shortcut.action().unwrap().activate(
            gtk::ShortcutActionFlags::EXCLUSIVE,
            &settings.window,
            search_shortcut.arguments().as_ref(),
        ));
        let focus = || gtk::prelude::GtkWindowExt::focus(&settings.window).unwrap();
        assert!(focus().is_ancestor(&search));
        assert!(!split.shows_content());
        let side_body = descendant::<gtk::Stack>(sidebar.upcast_ref()).unwrap();
        let categories = side_body.visible_child().unwrap();
        settings.keys.set_enabled(true);
        let text_size = &settings
            .keys
            .rows
            .iter()
            .find(|row| row.id == RowId::KeyResetTextSize)
            .unwrap()
            .row;
        search.set_text("text size");
        let results = descendant::<gtk::ListBox>(&side_body.visible_child().unwrap()).unwrap();
        let result = (0..)
            .map_while(|index| results.row_at_index(index))
            .filter_map(|row| row.downcast::<adw::ActionRow>().ok())
            .find(|row| row.title() == text_size.title())
            .unwrap();
        adw::prelude::ActionRowExt::activate(&result);
        assert!(split.shows_content());
        assert_eq!(search.text(), "text size");
        let control = text_size.activatable_widget().unwrap();
        assert_eq!(focus(), control);
        let viewport = text_size
            .ancestor(gtk::Viewport::static_type())
            .and_downcast::<gtk::Viewport>()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !text_size.compute_bounds(&viewport).is_some_and(|bounds| {
            bounds.height() > 0.0 && bounds.y() >= 0.0 && bounds.y() + bounds.height() <= viewport.height() as f32
        }) {
            assert!(
                std::time::Instant::now() < deadline,
                "Default Text Size stayed outside its viewport"
            );
            context.iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(viewport.vadjustment().unwrap().value() > 0.0);
        assert!(control.activate_action("navigation.pop", None).is_ok());
        assert!(!split.shows_content());
        assert_eq!(search.text(), "text size");
        assert_eq!(
            descendant::<gtk::ListBox>(&side_body.visible_child().unwrap()),
            Some(results.clone())
        );
        split.set_collapsed(false);
        assert_eq!(side_body.visible_child(), Some(categories));
        assert_eq!(
            descendant::<gtk::ListBox>(&content.visible_child().unwrap()),
            Some(results.clone())
        );
        split.set_collapsed(true);
        assert_eq!(
            descendant::<gtk::ListBox>(&side_body.visible_child().unwrap()),
            Some(results)
        );
        assert_eq!(
            descendant::<adw::ViewStack>(&content.visible_child().unwrap()),
            Some(pages)
        );

        settings.window.close();
        parent.close();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn a_declared_switch_shows_the_saved_value_and_saves_a_change_once() {
        adw::init().unwrap();
        let row = Row {
            id: RowId::RowAuthors,
            label: "settings-row-authors",
            help_line: "settings-row-authors-line",
            help: "settings-row-authors-line",
            search_words: &[],
            quiet: false,
            control: Control::Toggle { default: true },
            binding: Binding::Preference {
                key: Preference::RowAuthors,
            },
            enabled_when: None,
            capability: Capability::Always,
            settings_key: None,
            target: None,
        };
        let words: BTreeMap<_, _> = [row.label, row.help_line, row.help]
            .into_iter()
            .map(|id| (id, id.to_owned()))
            .collect();
        let requests = Rc::new(RefCell::new(Vec::new()));
        let selected = Rc::clone(&requests);
        let preference = PreferenceRow::new(
            &row,
            &words,
            Rc::new(move |key, value| selected.borrow_mut().push((key, value))),
        )
        .unwrap();
        let PreferenceControl::Toggle(switch) = &preference.control else {
            panic!("a toggle draws a switch");
        };

        preference.confirm(&PreferenceValue::Switch(true));
        assert!(switch.is_active() && requests.borrow().is_empty());
        switch.set_active(false);
        assert_eq!(
            *requests.borrow(),
            [(Preference::RowAuthors, PreferenceValue::Switch(false))]
        );
        assert!(!preference.row.is_sensitive());
        preference.reject();
        assert!(switch.is_active() && preference.row.is_sensitive());
        assert_eq!(requests.borrow().len(), 1);
        // An unrelated failure must leave a row disabled by its parent alone.
        preference.set_enabled(false);
        preference.reject();
        assert!(!preference.row.is_sensitive());
    }
}

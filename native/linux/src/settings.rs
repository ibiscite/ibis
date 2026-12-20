mod detail;
mod login;
mod libreoffice;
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
use ibis_core::contract::picker::{PickerActionId, PickerFix};
use ibis_core::contract::settings::{
    Preference, PreferenceValue, SettingsDetailTarget, SettingsEditorEndpoint, SettingsFile, SettingsLibrarySourceId,
    SettingsLibrarySources, SettingsResult,
};
use ibis_core::contract::system_actions::{
    IntegrationAction, IntegrationResult, MaintenanceAction, MaintenanceOutcome, MaintenanceRequest, MaintenanceResult,
};
use ibis_engine::catalogue;
use ibis_engine::settings::declaration::{
    Action, Binding, ChoiceStyle, Condition, Control, Declaration, Hit, LINK_ROWS, Native, Onboarding, PageId, Row,
    RowId, WritingApp,
};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

pub struct Settings {
    window: adw::Window,
    shortcut: adw::ActionRow,
    pub library: LibraryRow,
    preferences: Vec<Rc<PreferenceRow>>,
    paste_access: Option<PasteAccess>,
    keys: Rc<KeyRows>,
    toast: adw::ToastOverlay,
    /// The settings file row, whose line names settings Ibis leaves alone.
    file: Option<(adw::ActionRow, String)>,
    editor: Option<Rc<EditorRow>>,
    unpaywall_email: Option<Rc<UnpaywallEmailRow>>,
    settings_act: Rc<dyn Fn(SettingsAct)>,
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
    Undo(u64),
    SetEditorEndpoint(bool),
    SetUnpaywallEmail(Option<String>),
    Read,
    ReloadLibrary,
    Diagnostics,
}

pub enum LibraryChoice {
    File(String),
    /// A new, empty library file at this path.
    Create(String),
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

/// What an action row's button does on GNOME.
enum Press {
    Act(SettingsAct),
    Maintain(MaintenanceAction),
    Go(PageId),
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
        WritingApp::LibreOffice => libreoffice::row(row, words, window),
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
                let (_relay, mut stream) = crate::engine::Process::start()?;
                stream.maintain(&MaintenanceRequest { action, apply })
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
            let _ = login::request(None, false, &done.title).await;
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

#[derive(Default)]
struct FileOptions {
    extensions: Vec<String>,
    folder: Option<gio::File>,
}

impl Settings {
    pub fn new(
        parent: &adw::ApplicationWindow,
        declaration: Rc<Declaration>,
        select: impl Fn(LibraryChoice) + 'static,
        select_preference: impl Fn(Preference, PreferenceValue) + 'static,
        set_key: impl Fn(PickerActionId, Option<String>) + 'static,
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

        let select_preference: Rc<dyn Fn(Preference, PreferenceValue)> = Rc::new(select_preference);
        let select = Rc::new(select);
        let mut shortcut = None;
        let mut library = None;
        let mut preferences = Vec::new();
        let mut paste_access = None;
        let allow_paste = Rc::new(allow_paste);
        let mut keys = Vec::new();
        let mut file = None;
        let mut editor = None;
        let mut unpaywall_email = None;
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
            select: select.clone(),
            settings_act: settings_act.clone(),
        };
        let mut targets = Vec::new();

        for page in &declaration.pages {
            let shown = adw::PreferencesPage::builder()
                .title(text(page.title))
                .icon_name(page.symbol)
                .build();
            for group in &page.groups {
                let section = adw::PreferencesGroup::new();
                let mut drawn = false;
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
                    // A row that only works while the switch above it is on sits indented under it.
                    let follows = matches!(row.enabled_when, Some(Condition::On { key }) if previous == Some(key));
                    previous = match row.binding {
                        Binding::Preference { key } => Some(key),
                        _ => None,
                    };
                    let rendered = match row.control {
                        Control::Shortcut { .. } if let Binding::PickerKey { command } = row.binding => {
                            let key = KeyRow::new(row, &declaration.words, command);
                            let rendered = key.row.clone();
                            keys.push(key);
                            rendered
                        }
                        Control::Shortcut { .. } => {
                            let rendered = opening_shortcut(row, &declaration.words);
                            shortcut = Some(rendered.clone());
                            rendered
                        }
                        Control::Library => {
                            let view = LibraryRow::new(row, &declaration.words, &window, {
                                let select = Rc::clone(&select);
                                move |path| select(path)
                            });
                            let rendered = view.row.clone();
                            library = Some(view);
                            rendered
                        }
                        Control::Detail { target: SettingsDetailTarget::ClearHistory {}, .. } => {
                            // Clear history is a single action, so its button belongs on this row.
                            let shown = action_row(row, &declaration.words);
                            let press = gtk::Button::with_label(&word("settings-clear-button"));
                            press.set_valign(gtk::Align::Center);
                            press.update_property(&[gtk::accessible::Property::Label(text(row.label))]);
                            shown.add_suffix(&press);
                            shown.set_activatable_widget(Some(&press));
                            let settings_act = Rc::clone(&settings_act);
                            press.connect_clicked(move |_| settings_act(SettingsAct::ClearHistory));
                            shown
                        }
                        // A row that sums up a page of its own: its state, dimmed, and a chevron, as GNOME Settings does.
                        Control::Detail { button: None, ref target } if LINK_ROWS.contains(&row.id) => {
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
                        Control::Detail { button, ref target } => {
                            let header = action_row(row, &declaration.words);
                            if let Some(button) = button {
                                let press = gtk::Button::with_label(text(button));
                                press.set_valign(gtk::Align::Center);
                                let (detail, target) = (detail.clone(), target.clone());
                                press.connect_clicked(move |_| detail.open(target.clone()));
                                header.add_suffix(&press);
                                header.set_activatable_widget(Some(&press));
                            } else {
                                let inline = detail.inline(target.clone());
                                // The grant switch already carries the title and explanation.
                                let anchor: gtk::Widget = if matches!(target, SettingsDetailTarget::PauseAi {}) {
                                    inline.clone().upcast()
                                } else {
                                    place(header.upcast_ref());
                                    header.upcast()
                                };
                                place(inline.upcast_ref());
                                drawn = true;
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
                            login::row(row, &declaration.words, &window, Rc::new(|_| {}))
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
                        // A page of its own opens from its whole row, with GNOME's chevron.
                        Control::Action { .. } if let Some(target) = row.target => {
                            let shown = action_row(row, &declaration.words);
                            shown.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
                            shown.set_activatable(true);
                            let target = declaration
                                .pages
                                .iter()
                                .find(|page| page.id == target)
                                .map(|page| page.title);
                            shown.connect_activated(glib::clone!(
                                #[weak]
                                pages,
                                move |_| {
                                    if let Some(target) = target {
                                        pages.set_visible_child_name(target);
                                    }
                                }
                            ));
                            shown
                        }
                        Control::Action { button } if let Binding::OpenLink { url } = row.binding => {
                            let shown = action_row(row, &declaration.words);
                            let link = gtk::LinkButton::with_label(url, text(button));
                            link.set_valign(gtk::Align::Center);
                            shown.add_suffix(&link);
                            shown.set_activatable_widget(Some(&link));
                            shown
                        }
                        // About's actions open native GNOME pieces; they need nothing from the engine.
                        Control::Action { button } if let Some(key) = AboutAct::of(&row.binding) =>
                        {
                            let shown = action_row(row, &declaration.words);
                            if matches!(key, AboutAct::CopyVersion) {
                                shown.add_prefix(&crate::icons::welcome_mark());
                                shown.set_subtitle(&format!(
                                    "{}\n{}",
                                    text(row.help_line),
                                    crate::about::version_line()
                                ));
                            }
                            let press = gtk::Button::builder()
                                .label(text(button))
                                .valign(gtk::Align::Center)
                                .build();
                            match key {
                                AboutAct::Links => press.set_action_name(Some("app.about")),
                                AboutAct::Diagnostics => press.set_action_name(Some("app.copy-diagnostics")),
                                _ => {}
                            }
                            press.connect_clicked(glib::clone!(
                                #[weak]
                                window,
                                move |press| match key {
                                    AboutAct::CopyVersion => {
                                        press.clipboard().set_text(&crate::about::version_line());
                                        if let Some(toast) = window.content().and_downcast::<adw::ToastOverlay>() {
                                            toast.add_toast(adw::Toast::new(&word("about-version-copied")));
                                        }
                                    }
                                    AboutAct::Licence => crate::about::licence(&window),
                                    AboutAct::OpenSource => crate::about::open_source(&window),
                                    _ => {}
                                }
                            ));
                            shown.add_suffix(&press);
                            shown.set_activatable_widget(Some(&press));
                            shown
                        }
                        Control::Action { button } => {
                            let Binding::Action { ref key } = row.binding else { continue };
                            // Every action says what GNOME does with it, so a new one fails to build until
                            // it is handled.
                            let press = match *key {
                                Action::OpenSettingsFile => Press::Act(SettingsAct::OpenFile),
                                Action::ResetSettings => Press::Act(SettingsAct::Reset),
                                Action::ReloadLibrary => Press::Act(SettingsAct::ReloadLibrary),
                                Action::RepairIbis => Press::Maintain(MaintenanceAction::Repair),
                                Action::RemoveIbis => Press::Maintain(MaintenanceAction::Uninstall),
                                Action::OpenCiting => Press::Go(PageId::Citing),
                                Action::OpenOnline => Press::Go(PageId::Libraries),
                                Action::OpenShortcuts => Press::Go(PageId::Shortcuts),
                                Action::OpenIntegrations => Press::Go(PageId::Ai),
                                // A page link, About's GNOME pieces and the email field are drawn above.
                                Action::OpenPage
                                | Action::CopyVersion
                                | Action::ViewLicence
                                | Action::OpenSourceLicences
                                | Action::OpenAboutLinks
                                | Action::CopyDiagnostics
                                | Action::SetUnpaywallEmail
                                | Action::SetEditorEndpoint => continue,
                                // The engine declares no such action row for GNOME.
                                Action::ChooseLibrary
                                | Action::ChooseZoteroProfile
                                | Action::ChooseDefaultFormat
                                | Action::ChooseDefaultKeyFormat
                                | Action::EditAppFormats
                                | Action::ChooseCitationLocale
                                | Action::ShowScreenAccess
                                | Action::OpenLanguageSettings
                                | Action::PauseAi
                                | Action::ClearHistory
                                | Action::ClearSearchHistory
                                | Action::InstallCli
                                | Action::ManagePinnedStyles
                                | Action::ManageCustomStyles
                                | Action::ManageProjects
                                | Action::ResetPickerKeys
                                | Action::ImportSettings
                                | Action::ExportSettings
                                | Action::AllowPaste
                                | Action::CheckForUpdates
                                | Action::InstallUpdate
                                | Action::RestartToUpdate
                                | Action::OpenPicker => continue,
                            };
                            let shown = action_row(row, &declaration.words);
                            let button = gtk::Button::builder()
                                .label(text(button))
                                .valign(gtk::Align::Center)
                                .build();
                            shown.add_suffix(&button);
                            shown.set_activatable_widget(Some(&button));
                            let settings_act = Rc::clone(&settings_act);
                            let opens_file = matches!(press, Press::Act(SettingsAct::OpenFile));
                            let page_name = match press {
                                Press::Go(target) => declaration.pages.iter().find(|page| page.id == target).map(|page| page.title),
                                _ => None,
                            };
                            button.connect_clicked(glib::clone!(
                                #[weak]
                                window,
                                #[weak]
                                pages,
                                move |_| match &press {
                                    Press::Maintain(action) => maintain(&window, *action),
                                    Press::Act(SettingsAct::Reset) => confirm_reset(&window, Rc::clone(&settings_act)),
                                    Press::Act(act) => settings_act(act.clone()),
                                    Press::Go(_) => {
                                        if let Some(name) = page_name {
                                            pages.set_visible_child_name(name);
                                        }
                                    }
                                }
                            ));
                            if opens_file {
                                file = Some((shown.clone(), text(row.help_line).to_owned()));
                            }
                            shown
                        }
                        Control::EditorEndpoint => {
                            let endpoint = EditorRow::new(row, &declaration.words, settings_act.clone());
                            let shown = endpoint.row.clone();
                            editor = Some(endpoint);
                            shown
                        }
                        Control::Status { .. }
                            if row.id == ibis_engine::settings::declaration::RowId::PasteAccess
                                && row.target.is_none() =>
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
                                && let Some(target) = declaration.pages.iter().find(|page| page.id == target).map(|page| page.title)
                            {
                                let state = link_suffix(&shown);
                                // The desktop's approval is the opening shortcut; the row shows it.
                                if matches!(row.binding, Binding::Native { key: Native::ShortcutPortal }) {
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
                        Control::Text { placeholder }
                            if matches!(row.binding, Binding::Action { key: Action::SetUnpaywallEmail }) =>
                        {
                            let email = UnpaywallEmailRow::new(row, &declaration.words, placeholder, settings_act.clone());
                            let shown = email.row.clone();
                            unpaywall_email = Some(email);
                            shown
                        }
                        Control::Text { .. } => continue,
                    };
                    place(rendered.upcast_ref());
                    drawn = true;
                    if matches!(row.control, Control::Library)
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
                // A heading over rows this window does not draw would stand alone.
                if drawn {
                    shown.add(&section);
                }
            }
            if page.id == PageId::Shortcuts {
                crate::preview_window::append_preferences(&shown);
            }
            pages.add_titled_with_icon(&shown, Some(page.title), text(page.title), page.symbol);
        }

        let keys = KeyRows::new(keys, &window, set_key);
        let toast = adw::ToastOverlay::new();
        navigation.add(&adw::NavigationPage::new(
            &search::layout(&window, pages, targets, declaration),
            &word("shortcuts-command-settings"),
        ));
        toast.set_child(Some(&navigation));
        window.set_content(Some(&toast));

        Self {
            window,
            shortcut: shortcut.expect("the Linux Settings declaration has an opening shortcut"),
            library: library.expect("the Linux Settings declaration has a library"),
            preferences,
            paste_access,
            keys,
            toast,
            file,
            editor,
            unpaywall_email,
            settings_act,
            updates,
            states,
            portal,
            detail,
        }
    }

    /// Show `target` over `page`, as if opened from that page.
    pub fn open_detail(&self, page: PageId, target: SettingsDetailTarget) {
        if let Some(navigation) = self.detail.navigation.upgrade() {
            while navigation.pop() {}
        }
        if let Some(pages) = self.detail.pages.upgrade()
            && let Some(shown) = self.detail.declaration.pages.iter().find(|shown| shown.id == page)
        {
            pages.set_visible_child_name(shown.title);
        }
        self.detail.open(target);
    }

    /// Opens the settings file in the app this desktop edits it with; its note says why it does not read.
    pub fn open_file(&self, file: &SettingsFile) {
        if let Some((row, line)) = &self.file {
            row.set_subtitle(file.note.as_deref().unwrap_or(line));
        }
        gtk::FileLauncher::new(Some(&gio::File::for_path(&file.path))).launch(
            Some(&self.window),
            None::<&gio::Cancellable>,
            |_| (),
        );
    }

    pub fn present(&self, shortcut: Option<&str>) {
        self.set_shortcut(shortcut);
        self.library.loading();
        for preference in &self.preferences {
            preference.set_enabled(false);
        }
        self.keys.set_enabled(false);
        if let Some(email) = &self.unpaywall_email {
            email.row.set_sensitive(false);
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

    pub fn copy_diagnostics(&self, text: &str) {
        self.window.clipboard().set_text(text);
        self.toast.add_toast(adw::Toast::new(&word("picker-native-diagnostics-copied")));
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
        if let Some(undo) = &state.reset_undo {
            let toast = adw::Toast::builder()
                .title(undo.text.as_str())
                .button_label(undo.label.as_str())
                .timeout(undo.seconds)
                .build();
            let token = undo.token;
            let settings_act = Rc::clone(&self.settings_act);
            toast.connect_button_clicked(move |_| settings_act(SettingsAct::Undo(token)));
            self.toast.add_toast(toast);
        }
        for preference in &self.preferences {
            preference.confirm(&state.preferences.value(preference.key));
            if let Some(key) = preference.depends_on
                && state.preferences.value(key) == PreferenceValue::Switch(false)
            {
                preference.set_enabled(false);
            }
        }
        self.keys.saved(state);
        for (row, label) in &self.states {
            let text = state.row_states.iter().find(|shown| shown.row == *row);
            label.set_label(text.map_or("", |shown| shown.text.as_str()));
        }
        if let Some(editor) = &self.editor {
            editor.saved(&state.editor_endpoint);
        }
        if let Some(email) = &self.unpaywall_email {
            email.saved(state);
        }
        if let Some((row, line)) = &self.file {
            row.set_subtitle(state.file.note.as_deref().unwrap_or(line));
        }
        self.library.saved(state);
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

    pub fn unpaywall_email_finished(&self, saved: bool) {
        if let Some(email) = &self.unpaywall_email {
            email.applying.set(false);
            if !saved {
                email.row.set_subtitle(&word("settings-choice-failed"));
                email.row.set_sensitive(true);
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
        if let Some(email) = &self.unpaywall_email {
            email.row.set_sensitive(false);
            email.applying.set(false);
        }
        self.library.unavailable();
    }

    pub fn paste_access(&self, enabled: bool, ready: bool) {
        if let Some(access) = &self.paste_access {
            access.update(enabled, ready);
        }
    }
}

struct UnpaywallEmailRow {
    row: adw::ActionRow,
    entry: gtk::Entry,
    help: String,
    saved: RefCell<Option<String>>,
    applying: Cell<bool>,
}

impl UnpaywallEmailRow {
    fn new(
        row: &Row,
        words: &BTreeMap<&'static str, String>,
        placeholder: Option<&str>,
        act: Rc<dyn Fn(SettingsAct)>,
    ) -> Rc<Self> {
        let shown = action_row(row, words);
        let entry = gtk::Entry::builder()
            .valign(gtk::Align::Center)
            .input_purpose(gtk::InputPurpose::Email)
            .build();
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
        let email = Rc::new(Self {
            row: shown,
            entry,
            help: words[row.help_line].clone(),
            saved: RefCell::default(),
            applying: Cell::new(false),
        });
        let submit = Rc::new(glib::clone!(
            #[weak]
            email,
            move || {
                let text = email.entry.text();
                let value = (!text.trim().is_empty()).then(|| text.trim().to_owned());
                if email.row.is_sensitive() && value != *email.saved.borrow() && !email.applying.replace(true) {
                    email.row.set_sensitive(false);
                    act(SettingsAct::SetUnpaywallEmail(value));
                }
            }
        ));
        email.entry.connect_activate({
            let submit = submit.clone();
            move |_| submit()
        });
        apply.connect_clicked(move |_| submit());
        email
    }

    fn saved(&self, state: &SettingsResult) {
        if self.applying.get() {
            return;
        }
        if *self.saved.borrow() != state.unpaywall_email {
            self.entry.set_text(state.unpaywall_email.as_deref().unwrap_or(""));
            self.saved.replace(state.unpaywall_email.clone());
            self.row.set_subtitle(&self.help);
        }
        self.row.set_sensitive(state.preferences.online_actions);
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
        self.row.set_visible(Compositor::current().uses_keyboard_portal() && enabled);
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
    choose: gtk::Button,
    problem: adw::ActionRow,
    files: Rc<RefCell<FileOptions>>,
    /// The engine's Choose Library choices, from the last discovery read.
    sources: Rc<RefCell<Option<SettingsLibrarySources>>>,
    /// The button finds a moved library file rather than offering the choices.
    locate: Rc<Cell<bool>>,
    /// Libraries other reference managers have open, each one click away.
    pub found: adw::PreferencesGroup,
    found_rows: RefCell<Vec<(String, adw::ActionRow)>>,
    select: Rc<dyn Fn(LibraryChoice)>,
    /// Welcome's library choices, when Welcome shows them.
    choices: RefCell<Option<Rc<LibraryChoices>>>,
    /// The last saved state, kept for choices built after it arrived.
    shown: RefCell<ChoiceState>,
}

/// Welcome's library choices, as on the Mac: Use Zotero (when found),
/// Open a Library File, Use zotero.org, Start Fresh and Try Sample References.
pub struct LibraryChoices {
    pub group: gtk::Box,
    zotero: (adw::ActionRow, gtk::Image),
    file: (adw::ActionRow, gtk::Image),
    zotero_web: (adw::ActionRow, gtk::Image),
    sample: (adw::ActionRow, gtk::Image),
    sampling: Rc<Cell<bool>>,
    file_line: String,
    /// Use Zotero's found line, its opening line and the spinner shown while it opens.
    zotero_lines: (String, String),
    opening: gtk::Spinner,
    recommended: gtk::Label,
}

/// What the library choices show about the saved library and the Zotero app.
#[derive(Clone, Default)]
struct ChoiceState {
    sample_selected: bool,
    zotero_found: bool,
    zotero_saved: bool,
    zotero_web_saved: bool,
    file: Option<String>,
}

impl LibraryChoices {
    fn show(&self, state: &ChoiceState) {
        let sampling = self.sampling.get() || state.sample_selected;
        self.zotero.0.set_visible(state.zotero_saved || state.zotero_found);
        self.zotero.0.set_subtitle(&self.zotero_lines.0);
        self.opening.set_visible(false);
        self.recommended.set_visible(!state.zotero_saved);
        self.zotero.1.set_visible(state.zotero_saved && !sampling);
        self.file.1.set_visible(state.file.is_some() && !sampling);
        self.zotero_web.1.set_visible(state.zotero_web_saved && !sampling);
        self.file
            .0
            .set_subtitle(state.file.as_deref().filter(|_| !sampling).unwrap_or(&self.file_line));
        self.sample.1.set_visible(sampling);
    }

    /// Opening Zotero can take a few seconds: the row says so until the engine answers.
    fn opening_zotero(&self) {
        self.zotero.0.set_subtitle(&self.zotero_lines.1);
        self.recommended.set_visible(false);
        self.zotero.1.set_visible(false);
        self.opening.set_visible(true);
    }
}

impl LibraryRow {
    fn new(
        row: &Row,
        words: &BTreeMap<&'static str, String>,
        window: &adw::Window,
        select: impl Fn(LibraryChoice) + 'static,
    ) -> Self {
        let row = action_row(row, words);
        row.set_subtitle(&word("library-checking"));
        let label = word("picker-choose-library-menu");
        let choose = gtk::Button::builder()
            .label(&label)
            .valign(gtk::Align::Center)
            .sensitive(false)
            .build();
        row.add_suffix(&choose);
        row.set_activatable_widget(Some(&choose));
        choose.reset_relation(gtk::AccessibleRelation::LabelledBy);
        choose.update_property(&[gtk::accessible::Property::Label(&label)]);
        let problem = adw::ActionRow::builder().use_markup(false).visible(false).build();
        let files = Rc::new(RefCell::new(FileOptions::default()));
        let sources: Rc<RefCell<Option<SettingsLibrarySources>>> = Rc::default();
        let locate = Rc::new(Cell::new(false));
        let select: Rc<dyn Fn(LibraryChoice)> = Rc::new(select);
        let kept = Rc::clone(&select);
        choose.connect_clicked(glib::clone!(
            #[weak]
            window,
            #[weak]
            problem,
            #[strong]
            files,
            #[strong]
            sources,
            #[strong]
            locate,
            move |choose| {
                problem.set_visible(false);
                let open_file = glib::clone!(
                    #[weak]
                    window,
                    #[weak]
                    choose,
                    #[weak]
                    problem,
                    #[strong]
                    files,
                    #[strong]
                    select,
                    move || {
                        let files = files.borrow();
                        choose_file(
                            &window,
                            &files.extensions,
                            files.folder.as_ref(),
                            glib::clone!(
                                #[weak]
                                choose,
                                #[weak]
                                problem,
                                #[strong]
                                select,
                                move |choice| match choice {
                                    FileChoice::Selected(path) => {
                                        choose.set_sensitive(false);
                                        select(LibraryChoice::File(path));
                                    }
                                    FileChoice::Dismissed => {
                                        choose.grab_focus();
                                    }
                                    FileChoice::Unavailable => {
                                        show_problem(&problem, "settings-choice-failed");
                                        choose.grab_focus();
                                    }
                                }
                            ),
                        );
                    }
                );
                let offered = sources.borrow().clone().filter(|_| !locate.get());
                match offered {
                    None => open_file(),
                    Some(sheet) => offer_sources(
                        &window,
                        &sheet,
                        glib::clone!(
                            #[weak]
                            choose,
                            #[strong]
                            select,
                            move |source| match source {
                                SettingsLibrarySourceId::File => open_file(),
                                SettingsLibrarySourceId::ZoteroWeb => select(LibraryChoice::ZoteroWeb),
                                SettingsLibrarySourceId::Zotero => {
                                    choose.set_sensitive(false);
                                    select(LibraryChoice::Zotero);
                                }
                                SettingsLibrarySourceId::PreviousZotero => {
                                    choose.set_sensitive(false);
                                    select(LibraryChoice::PreviousZotero);
                                }
                            }
                        ),
                    ),
                }
            }
        ));
        Self {
            row,
            choose,
            problem,
            files,
            sources,
            locate,
            found: adw::PreferencesGroup::builder()
                .title(word("settings-found-title"))
                .visible(false)
                .build(),
            found_rows: RefCell::default(),
            select: kept,
            choices: RefCell::default(),
            shown: RefCell::default(),
        }
    }

    /// Welcome's library choices in one boxed list, as on the Mac.
    pub fn choices(
        &self,
        window: &adw::Window,
        words: &BTreeMap<&'static str, String>,
        onboarding: &Onboarding,
    ) -> Rc<LibraryChoices> {
        let text = |id: &str| words.get(id).cloned().unwrap_or_else(|| word(id));
        let choice = |title: &str, subtitle: &str, icon: &str, opens: bool| {
            let row = adw::ActionRow::builder()
                .title(text(title))
                .subtitle(text(subtitle))
                .use_markup(false)
                .activatable(true)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name(icon));
            let check = gtk::Image::builder()
                .icon_name("object-select-symbolic")
                .css_classes(["accent"])
                .visible(false)
                .build();
            check.update_property(&[gtk::accessible::Property::Label(&word("picker-native-cited"))]);
            row.add_suffix(&check);
            if opens {
                row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            }
            (row, check)
        };
        let zotero = choice(
            onboarding.zotero,
            onboarding.zotero_found,
            "x-office-address-book-symbolic",
            false,
        );
        let recommended = gtk::Label::builder()
            .label(text("settings-welcome-recommended"))
            .valign(gtk::Align::Center)
            .css_classes(["caption", "ibis-recommended"])
            .build();
        zotero.0.add_suffix(&recommended);
        let opening = gtk::Spinner::builder().spinning(true).visible(false).build();
        zotero.0.add_suffix(&opening);
        let file = choice(
            onboarding.file,
            "settings-welcome-file-line",
            "text-x-generic-symbolic",
            true,
        );
        let zotero_web = choice(
            onboarding.zotero_web,
            onboarding.zotero_web_line,
            "web-browser-symbolic",
            true,
        );
        let create = choice(
            onboarding.create,
            "settings-welcome-create-line",
            "document-new-symbolic",
            true,
        );
        let sample = choice(
            onboarding.sample,
            "settings-welcome-sample-line",
            "starred-symbolic",
            false,
        );
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        for (row, _) in [&zotero, &file, &zotero_web, &create, &sample] {
            list.append(row);
        }
        list.append(&self.problem);
        // The footer says nothing is final, under the list as on the Mac.
        let footer = gtk::Label::builder()
            .label(text("settings-welcome-library-footer"))
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label", "caption"])
            .build();
        let group = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_RELATED)
            .build();
        group.append(&list);
        group.append(&footer);
        let choices = Rc::new(LibraryChoices {
            group,
            zotero,
            file,
            zotero_web,
            sample,
            sampling: Rc::new(Cell::new(false)),
            file_line: text("settings-welcome-file-line"),
            zotero_lines: (text(onboarding.zotero_found), text(onboarding.zotero_opening)),
            opening,
            recommended,
        });
        let select = Rc::clone(&self.select);
        choices.zotero_web.0.connect_activated({
            let select = Rc::clone(&select);
            move |_| select(LibraryChoice::ZoteroWeb)
        });
        let picked = Rc::downgrade(&choices);
        choices.zotero.0.connect_activated(glib::clone!(
            #[strong]
            select,
            #[strong]
            picked,
            move |_| {
                if let Some(choices) = picked.upgrade() {
                    choices.sampling.set(false);
                    choices.opening_zotero();
                }
                select(LibraryChoice::Zotero);
            }
        ));
        let files = Rc::clone(&self.files);
        let problem = self.problem.clone();
        choices.file.0.connect_activated(glib::clone!(
            #[weak]
            window,
            #[strong]
            select,
            #[strong]
            picked,
            #[strong]
            files,
            #[weak]
            problem,
            move |_| {
                problem.set_visible(false);
                let files = files.borrow();
                let select = Rc::clone(&select);
                let picked = picked.clone();
                choose_file(
                    &window,
                    &files.extensions,
                    files.folder.as_ref(),
                    move |choice| match choice {
                        FileChoice::Selected(path) => {
                            if let Some(choices) = picked.upgrade() {
                                choices.sampling.set(false);
                            }
                            select(LibraryChoice::File(path));
                        }
                        FileChoice::Dismissed => {}
                        FileChoice::Unavailable => show_problem(&problem, "settings-choice-failed"),
                    },
                );
            }
        ));
        let problem = self.problem.clone();
        create.0.connect_activated(glib::clone!(
            #[weak]
            window,
            #[strong]
            select,
            #[strong]
            picked,
            #[weak]
            problem,
            move |_| {
                problem.set_visible(false);
                let select = Rc::clone(&select);
                let picked = picked.clone();
                create_file(&window, move |choice| match choice {
                    FileChoice::Selected(path) => {
                        if let Some(choices) = picked.upgrade() {
                            choices.sampling.set(false);
                        }
                        select(LibraryChoice::Create(path));
                    }
                    FileChoice::Dismissed => {}
                    FileChoice::Unavailable => show_problem(&problem, "settings-choice-failed"),
                });
            }
        ));
        choices.sample.0.connect_activated(glib::clone!(
            #[strong]
            picked,
            move |_| {
                if let Some(choices) = picked.upgrade() {
                    choices.sampling.set(true);
                    choices.zotero.1.set_visible(false);
                    choices.file.1.set_visible(false);
                    choices.zotero_web.1.set_visible(false);
                    choices.sample.1.set_visible(true);
                }
            }
        ));
        choices.show(&self.shown.borrow());
        self.choices.replace(Some(Rc::clone(&choices)));
        choices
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
                using.connect_clicked(move |using| {
                    using.set_sensitive(false);
                    select(LibraryChoice::File(file.clone()));
                });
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
        self.problem.set_visible(false);
        self.choose.set_sensitive(false);
    }

    fn saved(&self, state: &SettingsResult) {
        let saved = state.libraries.first();
        let name = saved.map_or_else(
            || word("library-none-chosen"),
            |library| format!("{} · {}", library.name, library.status),
        );
        // A library file to find takes the fix's words; otherwise the button offers the choices.
        let locate = saved
            .and_then(|library| library.fix.as_ref())
            .filter(|fix| fix.id == PickerFix::LocateLibrary);
        self.locate.set(locate.is_some());
        let label = locate.map_or_else(|| word("picker-choose-library-menu"), |fix| fix.label.clone());
        self.choose.set_label(&label);
        let file = saved.and_then(|library| library.file.as_deref());
        self.files.replace(FileOptions {
            extensions: state.library_extensions.clone(),
            folder: file.and_then(|path| Path::new(path).parent()).map(gio::File::for_path),
        });
        if let Some(sheet) = &state.library_sources {
            self.sources.replace(Some(sheet.clone()));
        } else if saved.is_some()
            && let Some(sheet) = self.sources.borrow_mut().as_mut()
        {
            // The previous Nightly's Zotero is offered only until a library is chosen.
            sheet.sources.retain(|source| source.id != SettingsLibrarySourceId::PreviousZotero);
        }
        self.row.set_subtitle(&name);
        self.row.set_tooltip_text(file);
        self.problem.set_visible(false);
        self.choose.set_sensitive(true);
        self.show_found(state);
        let shown = ChoiceState {
            sample_selected: state.sample_selected,
            // A later state that does not know yet keeps what was found before.
            zotero_found: state
                .zotero_presence
                .map_or(self.shown.borrow().zotero_found, |presence| {
                    presence != ibis_core::contract::settings::ZoteroPresence::Absent
                }),
            zotero_saved: state.zotero_selection.is_some(),
            zotero_web_saved: !state.zotero_web.is_empty(),
            file: saved.and_then(|library| library.file.as_ref().map(|_| library.name.clone())),
        };
        if let Some(choices) = self.choices.borrow().as_ref() {
            choices.show(&shown);
        }
        self.shown.replace(shown);
    }

    /// The engine refused the chosen library, in its own words.
    pub fn reject(&self, text: &str) {
        self.problem.set_title(text);
        self.problem.set_visible(true);
        self.choose.set_sensitive(true);
        if let Some(choices) = self.choices.borrow().as_ref() {
            choices.show(&self.shown.borrow());
        } else {
            self.choose.grab_focus();
        }
    }

    fn unavailable(&self) {
        show_problem(&self.problem, "settings-read-failed");
        self.choose.set_sensitive(false);
    }
}

/// The engine's Choose Library sheet as a GNOME dialog: one response per way,
/// in its order and words, then Cancel.
pub fn offer_sources(
    parent: &impl IsA<gtk::Widget>,
    sheet: &SettingsLibrarySources,
    chosen: impl Fn(SettingsLibrarySourceId) + 'static,
) {
    let dialog = adw::AlertDialog::new(Some(&sheet.title), Some(&sheet.hint));
    let ids: Vec<(String, SettingsLibrarySourceId)> = sheet
        .sources
        .iter()
        .enumerate()
        .map(|(index, source)| (format!("source-{index}"), source.id))
        .collect();
    for ((response, _), source) in ids.iter().zip(&sheet.sources) {
        dialog.add_response(response, &source.label);
    }
    dialog.add_response("cancel", &sheet.cancel);
    dialog.set_close_response("cancel");
    if let Some((first, _)) = ids.first() {
        dialog.set_default_response(Some(first));
        dialog.set_response_appearance(first, adw::ResponseAppearance::Suggested);
    }
    dialog.choose(Some(parent), gio::Cancellable::NONE, move |response| {
        if let Some((_, id)) = ids.iter().find(|(name, _)| *name == response) {
            chosen(*id);
        }
    });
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
    recording: Cell<Option<PickerActionId>>,
    /// The command last changed, whose row shows the engine's refusal.
    asked: Cell<Option<PickerActionId>>,
    set_key: Box<dyn Fn(PickerActionId, Option<String>)>,
}

struct KeyRow {
    command: PickerActionId,
    row: adw::ActionRow,
    record: gtk::Button,
    reset: gtk::Button,
    help_line: String,
    /// The saved primary key, as the button shows it.
    shown: RefCell<String>,
}

impl KeyRow {
    fn new(row: &Row, words: &BTreeMap<&'static str, String>, command: PickerActionId) -> Self {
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
            command,
            row: shown_row,
            record,
            reset,
            help_line,
            shown: RefCell::new(shown),
        }
    }
}

impl KeyRows {
    fn new(
        rows: Vec<KeyRow>,
        window: &adw::Window,
        set_key: impl Fn(PickerActionId, Option<String>) + 'static,
    ) -> Rc<Self> {
        let keys = Rc::new(Self {
            rows,
            recording: Cell::new(None),
            asked: Cell::new(None),
            set_key: Box::new(set_key),
        });
        for row in &keys.rows {
            let command = row.command;
            let weak = Rc::downgrade(&keys);
            row.record.connect_clicked(move |_| {
                if let Some(keys) = weak.upgrade() {
                    let next = (keys.recording.get() != Some(command)).then_some(command);
                    keys.record(next);
                }
            });
            let weak = Rc::downgrade(&keys);
            row.reset.connect_clicked(move |_| {
                if let Some(keys) = weak.upgrade() {
                    keys.change(command, None);
                }
            });
        }
        // The next key pressed while a button waits becomes that command's key.
        let pressed = gtk::EventControllerKey::new();
        pressed.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&keys);
        pressed.connect_key_pressed(move |_, key, _, state| {
            let Some(keys) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let Some(command) = keys.recording.get() else {
                return glib::Propagation::Proceed;
            };
            if crate::keys::is_modifier(key) {
                return glib::Propagation::Stop;
            }
            let modifiers = state & gtk::accelerator_get_default_mod_mask();
            if key == gdk::Key::Escape && modifiers.is_empty() {
                keys.record(None);
            } else {
                keys.change(command, Some(crate::keys::binding(key, modifiers)));
            }
            glib::Propagation::Stop
        });
        window.add_controller(pressed);
        let weak = Rc::downgrade(&keys);
        window.connect_hide(move |_| {
            if let Some(keys) = weak.upgrade() {
                keys.record(None);
            }
        });
        keys
    }

    fn record(&self, command: Option<PickerActionId>) {
        self.recording.set(command);
        for row in &self.rows {
            let label = if command == Some(row.command) {
                word("shortcuts-record")
            } else {
                row.shown.borrow().clone()
            };
            row.record.set_label(&label);
        }
    }

    fn change(&self, command: PickerActionId, binding: Option<String>) {
        self.record(None);
        self.asked.set(Some(command));
        self.set_enabled(false);
        (self.set_key)(command, binding);
    }

    fn set_enabled(&self, enabled: bool) {
        for row in &self.rows {
            row.record.set_sensitive(enabled);
            row.reset.set_sensitive(enabled);
        }
    }

    fn saved(&self, state: &SettingsResult) {
        for row in &self.rows {
            let saved = state.keys.iter().find(|key| key.command == row.command);
            row.shown.replace(
                saved
                    .and_then(|key| key.keys.first())
                    .map_or_else(|| word("shortcuts-not-assigned"), crate::keys::shown),
            );
            row.reset.set_visible(saved.is_some_and(|key| key.custom));
            let refusal = state
                .key_refusal
                .as_deref()
                .filter(|_| self.asked.get() == Some(row.command));
            row.row.set_subtitle(refusal.unwrap_or(&row.help_line));
        }
        self.record(self.recording.get());
        self.set_enabled(true);
    }

    fn rejected(&self) {
        if let Some(row) = self.rows.iter().find(|row| Some(row.command) == self.asked.get()) {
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
                style:
                    ref style @ (ChoiceStyle::Segmented
                    | ChoiceStyle::Swatches
                    | ChoiceStyle::Thumbnails
                    | ChoiceStyle::Samples),
                ..
            } => {
                let group = adw::ToggleGroup::builder().valign(gtk::Align::Center).build();
                for option in options {
                    // A label of its own keeps the whole word: the row's title wraps instead.
                    let word = gtk::Label::new(Some(words[option.label].as_str()));
                    let child: gtk::Widget = match style {
                        ChoiceStyle::Swatches => look(gtk::Orientation::Horizontal, swatch(option.id), &word),
                        ChoiceStyle::Thumbnails => look(gtk::Orientation::Vertical, thumbnail(option.id), &word),
                        ChoiceStyle::Samples => look(gtk::Orientation::Vertical, sample(option.id), &word),
                        _ => word.upcast(),
                    };
                    group.add(adw::Toggle::builder().name(option.id).child(&child).build());
                }
                group.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(label)]);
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
            | Control::Library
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

/// A choice shown as what it looks like, with its word beside or under it.
fn look(orientation: gtk::Orientation, picture: impl IsA<gtk::Widget>, word: &gtk::Label) -> gtk::Widget {
    let shown = gtk::Box::builder()
        .orientation(orientation)
        .spacing(design::GAP_RELATED)
        .margin_top(design::GAP_TIGHT)
        .margin_bottom(design::GAP_TIGHT)
        .margin_start(design::GAP_TIGHT)
        .margin_end(design::GAP_TIGHT)
        .build();
    shown.append(&picture);
    shown.append(word);
    shown.upcast()
}

/// The accent a choice gives: the desktop's own, or Ibis's scarlet.
fn swatch(id: &'static str) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(design::ICON_CONTROL)
        .content_height(design::ICON_CONTROL)
        .valign(gtk::Align::Center)
        .build();
    area.set_draw_func(move |_, cairo, width, height| {
        let colour = if id == "ibis" {
            gdk::RGBA::new(194.0 / 255.0, 58.0 / 255.0, 28.0 / 255.0, 1.0)
        } else {
            adw::StyleManager::default().accent_color_rgba()
        };
        let radius = f64::from(width.min(height)) / 2.0;
        cairo.arc(
            f64::from(width) / 2.0,
            f64::from(height) / 2.0,
            radius,
            0.0,
            std::f64::consts::TAU,
        );
        cairo.set_source_rgba(
            f64::from(colour.red()),
            f64::from(colour.green()),
            f64::from(colour.blue()),
            1.0,
        );
        let _ = cairo.fill();
    });
    area
}

/// "Aa" at the size a text-size choice gives.
fn sample(id: &'static str) -> gtk::Label {
    let scale = match id {
        "smaller" => 0.85,
        "larger" => 1.25,
        _ => 1.0,
    };
    let attributes = gtk::pango::AttrList::new();
    attributes.insert(gtk::pango::AttrFloat::new_scale(scale * 1.3));
    // The word under it names the choice; "Aa" itself says nothing.
    gtk::Label::builder()
        .label("Aa")
        .attributes(&attributes)
        .height_request(30)
        .valign(gtk::Align::End)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build()
}

/// A small window in the look a choice gives: light, dark, or light with its right half dark for the system's;
/// for a density, the result rows it gives: two lines each, or one.
fn thumbnail(id: &'static str) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().content_width(56).content_height(36).build();
    area.set_draw_func(move |_, cairo, width, height| {
        let (width, height) = (f64::from(width), f64::from(height));
        let accent = adw::StyleManager::default().accent_color_rgba();
        if matches!(id, "comfortable" | "compact") {
            rows(cairo, width, height, id == "compact", &accent);
            return;
        }
        let window = |cairo: &gtk::cairo::Context, dark: bool| {
            let (paper, ink) = if dark { (0.16, 1.0) } else { (0.97, 0.0) };
            rounded(cairo, 0.0, 0.0, width, height, f64::from(design::RADIUS_SMALL));
            cairo.set_source_rgb(paper, paper, paper);
            let _ = cairo.fill();
            for (line, length, coloured) in [(0.0, 0.62, false), (1.0, 0.74, true), (2.0, 0.5, false)] {
                rounded(
                    cairo,
                    7.0,
                    7.0 + line * 8.0,
                    (width - 14.0) * length,
                    4.0,
                    f64::from(design::RADIUS_SMALL),
                );
                if coloured {
                    cairo.set_source_rgba(
                        f64::from(accent.red()),
                        f64::from(accent.green()),
                        f64::from(accent.blue()),
                        0.85,
                    );
                } else {
                    cairo.set_source_rgba(ink, ink, ink, 0.18);
                }
                let _ = cairo.fill();
            }
        };
        window(cairo, id == "dark");
        if id == "system" {
            cairo.rectangle(width / 2.0, 0.0, width / 2.0, height);
            cairo.clip();
            window(cairo, true);
        }
    });
    area
}

/// Result rows as the picker lists them, the first one chosen: two lines each when comfortable, one when compact.
fn rows(cairo: &gtk::cairo::Context, width: f64, height: f64, compact: bool, accent: &gdk::RGBA) {
    let dark = adw::StyleManager::default().is_dark();
    let (paper, ink) = if dark { (0.16, 1.0) } else { (0.97, 0.0) };
    rounded(cairo, 0.0, 0.0, width, height, f64::from(design::RADIUS_SMALL));
    cairo.set_source_rgb(paper, paper, paper);
    let _ = cairo.fill();
    let (count, step) = if compact { (4, 8.0) } else { (2, 15.0) };
    for row in 0..count {
        let top = 3.0 + f64::from(row) * step;
        if row == 0 {
            rounded(
                cairo,
                3.0,
                top,
                width - 6.0,
                step - 1.0,
                f64::from(design::RADIUS_SMALL),
            );
            cairo.set_source_rgba(
                f64::from(accent.red()),
                f64::from(accent.green()),
                f64::from(accent.blue()),
                0.3,
            );
            let _ = cairo.fill();
        }
        rounded(
            cairo,
            7.0,
            top + 2.0,
            (width - 14.0) * 0.7,
            3.0,
            f64::from(design::RADIUS_SMALL),
        );
        cairo.set_source_rgba(ink, ink, ink, 0.45);
        let _ = cairo.fill();
        if !compact {
            rounded(
                cairo,
                7.0,
                top + 8.0,
                (width - 14.0) * 0.5,
                3.0,
                f64::from(design::RADIUS_SMALL),
            );
            cairo.set_source_rgba(ink, ink, ink, 0.2);
            let _ = cairo.fill();
        }
    }
}

fn rounded(cairo: &gtk::cairo::Context, x: f64, y: f64, width: f64, height: f64, radius: f64) {
    use std::f64::consts::FRAC_PI_2;
    let radius = radius.min(width / 2.0).min(height / 2.0);
    cairo.new_sub_path();
    cairo.arc(x + width - radius, y + radius, radius, -FRAC_PI_2, 0.0);
    cairo.arc(x + width - radius, y + height - radius, radius, 0.0, FRAC_PI_2);
    cairo.arc(x + radius, y + height - radius, radius, FRAC_PI_2, 2.0 * FRAC_PI_2);
    cairo.arc(x + radius, y + radius, radius, 2.0 * FRAC_PI_2, 3.0 * FRAC_PI_2);
    cairo.close_path();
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

pub fn choose_file(
    parent: &impl IsA<gtk::Window>,
    extensions: &[String],
    folder: Option<&gio::File>,
    selected: impl FnOnce(FileChoice) + 'static,
) {
    let dialog = gtk::FileDialog::builder()
        .title(word("picker-open-library"))
        .modal(true)
        .build();
    dialog.set_initial_folder(folder);
    if !extensions.is_empty() {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&word("app-tray-library")));
        for extension in extensions {
            filter.add_suffix(extension);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
    }
    dialog.open(Some(parent), gio::Cancellable::NONE, move |file| {
        selected(match file {
            Ok(file) => file
                .path()
                .and_then(|path| absolute_filename(path.as_os_str()).ok())
                .map_or(FileChoice::Unavailable, FileChoice::Selected),
            Err(error) if error.matches(gtk::DialogError::Dismissed) || error.matches(gio::IOErrorEnum::Cancelled) => {
                FileChoice::Dismissed
            }
            Err(_) => FileChoice::Unavailable,
        });
    });
}

/// A new, empty library file: GTK's save dialog, named as the Mac names it.
pub fn create_file(parent: &impl IsA<gtk::Window>, selected: impl FnOnce(FileChoice) + 'static) {
    let dialog = gtk::FileDialog::builder()
        .title(word("settings-welcome-create"))
        .initial_name(word("settings-welcome-filename"))
        .modal(true)
        .build();
    dialog.save(Some(parent), gio::Cancellable::NONE, move |file| {
        selected(match file {
            Ok(file) => file
                .path()
                .and_then(|path| absolute_filename(path.as_os_str()).ok())
                .map_or(FileChoice::Unavailable, FileChoice::Selected),
            Err(error) if error.matches(gtk::DialogError::Dismissed) || error.matches(gio::IOErrorEnum::Cancelled) => {
                FileChoice::Dismissed
            }
            Err(_) => FileChoice::Unavailable,
        });
    });
}

/// About's actions, which open native GNOME pieces.
#[derive(Clone, Copy)]
enum AboutAct {
    CopyVersion,
    Licence,
    OpenSource,
    Links,
    Diagnostics,
}

impl AboutAct {
    fn of(binding: &Binding) -> Option<Self> {
        let Binding::Action { key } = binding else {
            return None;
        };
        Some(match key {
            Action::CopyVersion => Self::CopyVersion,
            Action::ViewLicence => Self::Licence,
            Action::OpenSourceLicences => Self::OpenSource,
            Action::OpenAboutLinks => Self::Links,
            Action::CopyDiagnostics => Self::Diagnostics,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_engine::settings::declaration::{self, Capability, Platform, RowId};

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
    fn builds_settings_from_the_full_gtk_declaration() {
        adw::init().unwrap();
        let parent = adw::ApplicationWindow::builder().build();
        let declaration = Rc::new(declaration::compile(Platform::Linux, catalogue::language()).unwrap());
        let changes = Rc::new(RefCell::new(Vec::new()));
        let recorded = changes.clone();
        let settings = Settings::new(
            &parent,
            declaration.clone(),
            |_| panic!("opening Settings saved a library"),
            |_, _| panic!("opening Settings saved a preference"),
            |_, _| panic!("opening Settings saved a key"),
            move |action| match action {
                SettingsAct::SetUnpaywallEmail(value) => recorded.borrow_mut().push(value),
                _ => panic!("opening Settings acted on the settings file"),
            },
            |_| panic!("opening Settings asked for paste access"),
        );
        let email = settings.unpaywall_email.as_ref().unwrap();
        email.entry.set_text("reader@example.org");
        email.entry.emit_by_name::<()>("activate", &[]);
        assert!(changes.borrow().is_empty());
        email.row.set_sensitive(true);
        email.entry.set_text(" reader@example.org ");
        assert!(changes.borrow().is_empty());
        email.entry.emit_by_name::<()>("activate", &[]);
        email.entry.emit_by_name::<()>("activate", &[]);
        assert_eq!(changes.borrow().as_slice(), [Some("reader@example.org".to_owned())]);
        settings.unpaywall_email_finished(false);
        assert!(email.entry.is_sensitive());
        assert_eq!(email.row.subtitle().as_deref(), Some(word("settings-choice-failed").as_str()));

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
        for page in &declaration.pages {
            for row in page.groups.iter().flat_map(|group| &group.rows) {
                let title = match row.control {
                    Control::Shortcut { .. } if let Binding::PickerKey { command } = row.binding => {
                        let key = settings.keys.rows.iter().find(|key| key.command == command).unwrap();
                        key.row.title()
                    }
                    Control::Shortcut { .. } => settings.shortcut.title(),
                    Control::Library => settings.library.row.title(),
                    Control::Detail { .. } => continue,
                    Control::Toggle { .. } if row.id == RowId::LoginItem => {
                        assert!(
                            declaration
                                .search("startup")
                                .iter()
                                .any(|hit| hit.row == RowId::LoginItem)
                        );
                        continue;
                    }
                    Control::Status { .. } if row.id == RowId::PasteAccess => {
                        settings.paste_access.as_ref().unwrap().row.title()
                    }
                    Control::EditorEndpoint => settings.editor.as_ref().unwrap().row.title(),
                    Control::Text { .. } if row.id == RowId::UnpaywallEmail => {
                        settings.unpaywall_email.as_ref().unwrap().row.title()
                    }
                    Control::Toggle { .. } | Control::Choice { .. }
                        if matches!(row.id, RowId::AutomaticUpdates | RowId::UpdateChannel) =>
                    {
                        assert!(found.iter().any(|label| label.text() == declaration.words[row.label]));
                        continue;
                    }
                    Control::Toggle { .. } | Control::Choice { .. } => {
                        let Binding::Preference { key } = row.binding else {
                            panic!("{:?} saves no preference", row.id);
                        };
                        let preference = settings.preferences.iter().find(|shown| shown.key == key).unwrap();
                        preference.row.title()
                    }
                    Control::Action { .. }
                        if matches!(
                            row.binding,
                            Binding::Action {
                                key: Action::OpenSettingsFile
                            }
                        ) =>
                    {
                        settings.file.as_ref().unwrap().0.title()
                    }
                    Control::Action { .. } | Control::Status { .. } | Control::Integration { .. } => continue,
                    _ => panic!("Linux draws no {:?}", row.id),
                };
                assert_eq!(title.as_str(), declaration.words[row.label]);
            }
        }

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
        assert_eq!(search.key_capture_widget().as_ref(), Some(settings.window.upcast_ref()));
        assert!(gtk::test_accessible_has_property(
            &settings.library.choose,
            gtk::AccessibleProperty::Label
        ));
        assert!(!gtk::test_accessible_has_relation(
            &settings.library.choose,
            gtk::AccessibleRelation::LabelledBy
        ));
        let content = toolbar.content().and_downcast::<gtk::Stack>().unwrap();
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
        let access = settings.paste_access.as_ref().unwrap();
        assert_eq!(
            access.row.ancestor(adw::PreferencesPage::static_type()).as_ref(),
            Some(&citing),
            "Citing owns the live paste access row"
        );
        let editor_link = found
            .iter()
            .filter(|label| label.text() == word("settings-editor-title"))
            .filter_map(|label| {
                label
                    .ancestor(adw::ActionRow::static_type())
                    .and_downcast::<adw::ActionRow>()
            })
            .find(|row| row.ancestor(adw::PreferencesPage::static_type()).as_ref() == Some(&citing))
            .unwrap();
        pages.set_visible_child(&citing);
        assert!(editor_link.is_activatable());
        adw::prelude::ActionRowExt::activate(&editor_link);
        assert_eq!(pages.visible_child().as_ref(), Some(&editors));

        settings.window.set_default_size(600, 400);
        settings.window.present();
        let context = glib::MainContext::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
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
            .find(|row| row.command == PickerActionId::ResetTextSize)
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
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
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
        assert_eq!(descendant::<gtk::ListBox>(&side_body.visible_child().unwrap()), Some(results.clone()));
        split.set_collapsed(false);
        assert_eq!(side_body.visible_child(), Some(categories));
        assert_eq!(descendant::<gtk::ListBox>(&content.visible_child().unwrap()), Some(results.clone()));
        split.set_collapsed(true);
        assert_eq!(descendant::<gtk::ListBox>(&side_body.visible_child().unwrap()), Some(results));
        assert_eq!(descendant::<adw::ViewStack>(&content.visible_child().unwrap()), Some(pages));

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

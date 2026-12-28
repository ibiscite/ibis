use super::SettingsAct;
use crate::layout_tokens::design;
use crate::{engine::Process, word};
use adw::prelude::*;
use gtk::{gio, glib};
use ibis_core::contract::settings::{
    SettingsChangeRequest as Change, SettingsDetailAction as Effect, SettingsDetailControl as Control,
    SettingsDetailRequest, SettingsDetailTarget as Target, SettingsFilePurpose,
};
use ibis_engine::settings::declaration::Declaration;
use ibis_engine::settings::detail::SettingsDetailRow;
use std::cell::{Cell, RefCell};
use std::io;
use std::path::Path;
use std::rc::Rc;

#[derive(Clone)]
pub(super) struct Host {
    pub window: glib::WeakRef<adw::Window>,
    pub navigation: glib::WeakRef<adw::NavigationView>,
    pub pages: glib::WeakRef<adw::ViewStack>,
    pub declaration: Rc<Declaration>,
    pub settings_act: Rc<dyn Fn(SettingsAct)>,
}

impl Host {
    pub(super) fn inline(&self, target: Target) -> gtk::Box {
        Content::build(self.clone(), target, None)
    }

    pub(super) fn open(&self, target: Target) {
        let Some(navigation) = self.navigation.upgrade() else {
            return;
        };
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        let page = adw::NavigationPage::new(&toolbar, &word("shortcuts-command-settings"));
        toolbar.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .child(&Content::build(self.clone(), target, Some(page.downgrade())))
                .build(),
        ));
        navigation.push(&page);
    }
}

pub(super) struct Content {
    host: Host,
    target: RefCell<Target>,
    page: Option<glib::WeakRef<adw::NavigationPage>>,
    search: glib::WeakRef<gtk::SearchEntry>,
    rows: glib::WeakRef<gtk::Box>,
    status: glib::WeakRef<gtk::Label>,
    revision: Cell<u64>,
    busy: Cell<bool>,
    /// Zotero asks the person in its own window, so its answer is read once they are back here.
    asked: Cell<bool>,
}

impl Content {
    fn build(host: Host, target: Target, page: Option<glib::WeakRef<adw::NavigationPage>>) -> gtk::Box {
        let container = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_RELATED)
            .build();
        if page.is_some() {
            container.set_margin_top(design::GAP_GROUP);
            container.set_margin_bottom(design::GAP_GROUP);
            container.set_margin_start(design::GAP_SECTION);
            container.set_margin_end(design::GAP_SECTION);
        }
        let search = gtk::SearchEntry::builder().visible(false).build();
        let status = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).build();
        let rows = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_GROUP);
        container.append(&search);
        container.append(&status);
        container.append(&rows);
        let content = Rc::new(Self {
            host,
            target: RefCell::new(target),
            page,
            search: search.downgrade(),
            rows: rows.downgrade(),
            status: status.downgrade(),
            revision: Cell::new(0),
            busy: Cell::new(false),
            asked: Cell::new(false),
        });
        if let Some(window) = content.host.window.upgrade() {
            let asking = Rc::downgrade(&content);
            window.connect_is_active_notify(move |window| {
                if window.is_active()
                    && let Some(content) = asking.upgrade()
                    && content.asked.get()
                {
                    // This window comes back as Zotero's closes, a moment before the answer is stored.
                    glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || content.read(None));
                }
            });
        }
        let changed = content.clone();
        search.connect_search_changed(move |_| changed.read(None));
        container.connect_map(move |_| content.read(None));
        container
    }

    pub(super) fn read(self: &Rc<Self>, notice: Option<String>) {
        let Some(search) = self.search.upgrade() else { return };
        let query = search.text();
        let request = SettingsDetailRequest {
            target: self.target.borrow().clone(),
            query: (!query.is_empty()).then(|| query.to_string()),
        };
        let revision = self.revision.get() + 1;
        self.revision.set(revision);
        let content = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let (_relay, mut stream) = Process::start()?;
                stream.request_settings_detail(&request)
            })
            .await;
            let Some(content) = content.upgrade().filter(|content| content.revision.get() == revision) else {
                return;
            };
            let Some(rows) = content.rows.upgrade() else { return };
            match result {
                Ok(Ok(result)) => {
                    content.report(notice.as_deref());
                    if let Some(page) = content.page.as_ref().and_then(glib::WeakRef::upgrade) {
                        page.set_title(&result.title);
                    }
                    search.set_visible(result.search_prompt.is_some());
                    search.set_placeholder_text(result.search_prompt.as_deref());
                    while let Some(child) = rows.first_child() {
                        rows.remove(&child);
                    }
                    let mut logo = result.brand_mark.then(|| {
                        gtk::Image::builder()
                            .icon_name(crate::application_id())
                            .pixel_size(64)
                            .accessible_role(gtk::AccessibleRole::Presentation)
                            .build()
                    });
                    for group in result.groups {
                        let section = adw::PreferencesGroup::new();
                        if let Some(title) = group.title {
                            section.set_title(&title);
                        }
                        for row in group.rows {
                            let row = content.row(row, &section);
                            if let Some(logo) = logo.take() {
                                row.add_prefix(&logo);
                            }
                        }
                        rows.append(&section);
                    }
                }
                _ => content.report(Some(&word("picker-native-request-failed"))),
            }
        });
    }

    fn report(&self, message: Option<&str>) {
        if let Some(status) = self.status.upgrade() {
            status.set_text(message.unwrap_or_default());
            status.set_visible(message.is_some());
        }
    }

    fn row(self: &Rc<Self>, mut row: SettingsDetailRow, section: &adw::PreferencesGroup) -> adw::ActionRow {
        // GNOME puts the main action last, at the end of the row.
        row.controls
            .sort_by_key(|control| matches!(control, Control::Button { main: true, .. }));
        let time = row
            .timestamp
            .and_then(|time| glib::DateTime::from_unix_local(time as i64).ok())
            .and_then(|time| time.format("%c").ok())
            .map(String::from);
        let description = [row.help, row.value, time]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n");
        let card = adw::ActionRow::builder()
            .title(&row.label)
            .subtitle(&description)
            .use_markup(false)
            .build();
        if let Some(key) = row.settings_key {
            card.set_tooltip_text(Some(&key));
            let copy = gtk::Button::with_label(&word("settings-copy-key"));
            copy.connect_clicked(move |button| button.clipboard().set_text(&key));
            let popover = gtk::Popover::new();
            popover.set_child(Some(&copy));
            card.add_suffix(
                &gtk::MenuButton::builder()
                    .icon_name("view-more-symbolic")
                    .valign(gtk::Align::Center)
                    .popover(&popover)
                    .build(),
            );
        }
        let mut entry: Option<gtk::Widget> = None;
        // The field says its own label, so it stands alone.
        let mut named = false;
        for control in row.controls {
            match control {
                Control::Button {
                    label,
                    action: Effect::OpenLink { url },
                    ..
                } => {
                    if label == row.label {
                        card.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
                        card.set_activatable(true);
                        card.connect_activated(move |_| launch(&url));
                    } else {
                        let link = gtk::LinkButton::with_label(&url, &label);
                        link.set_valign(gtk::Align::Center);
                        card.add_suffix(&link);
                        card.set_activatable_widget(Some(&link));
                    }
                }
                Control::Button { label, action, main } => {
                    let button = gtk::Button::with_label(&label);
                    button.update_property(&[
                        gtk::accessible::Property::Label(&format!("{label} · {}", row.label)),
                        gtk::accessible::Property::Description(&description),
                    ]);
                    button.set_valign(gtk::Align::Center);
                    // Only the page's main action takes the accent, as GNOME Settings marks it.
                    if main {
                        button.add_css_class("suggested-action");
                    }
                    let content = Rc::downgrade(self);
                    button.connect_clicked(move |_| {
                        if let Some(content) = content.upgrade() {
                            content.perform(action.clone());
                        }
                    });
                    card.add_suffix(&button);
                }
                Control::Toggle { on, action } => {
                    let switch = gtk::Switch::builder()
                        .active(on)
                        .valign(gtk::Align::Center)
                        .sensitive(action.is_some())
                        .build();
                    switch.update_property(&[gtk::accessible::Property::Label(&row.label)]);
                    if let Some(action) = action {
                        let content = Rc::downgrade(self);
                        switch.connect_active_notify(move |_| {
                            if let Some(content) = content.upgrade() {
                                content.perform(action.clone());
                            }
                        });
                    }
                    card.add_suffix(&switch);
                }
                Control::Choice { selected, options } => {
                    let labels = options.iter().map(|option| option.label.as_str()).collect::<Vec<_>>();
                    let choice = gtk::DropDown::from_strings(&labels);
                    choice.set_valign(gtk::Align::Center);
                    choice.update_property(&[gtk::accessible::Property::Label(&row.label)]);
                    if let Some(index) = options.iter().position(|option| option.id == selected) {
                        choice.set_selected(index as u32);
                    }
                    let content = Rc::downgrade(self);
                    choice.connect_selected_notify(move |choice| {
                        if let Some(content) = content.upgrade()
                            && let Some(option) = options.get(choice.selected() as usize)
                        {
                            content.perform(option.action.clone());
                        }
                    });
                    card.add_suffix(&choice);
                }
                Control::ProjectName { existing, name, label } => {
                    let field = adw::EntryRow::builder()
                        .title(&row.label)
                        .use_markup(false)
                        .text(&name)
                        .show_apply_button(existing.is_some())
                        .build();
                    let content = Rc::downgrade(self);
                    let save = move |field: &adw::EntryRow| {
                        let name = field.text().trim().to_owned();
                        if let Some(content) = content.upgrade().filter(|_| !name.is_empty()) {
                            content.perform(Effect::Change {
                                return_to_parent: existing.is_some(),
                                request: Change::NameProject {
                                    existing: existing.clone(),
                                    name,
                                },
                            });
                        }
                    };
                    if name.is_empty() {
                        let add = gtk::Button::builder()
                            .label(&label)
                            .valign(gtk::Align::Center)
                            .sensitive(false)
                            .build();
                        field.connect_changed(glib::clone!(
                            #[weak]
                            add,
                            move |field| add.set_sensitive(!field.text().trim().is_empty())
                        ));
                        add.connect_clicked(glib::clone!(
                            #[weak]
                            field,
                            #[strong]
                            save,
                            move |_| save(&field)
                        ));
                        field.add_suffix(&add);
                        field.connect_entry_activated(save);
                    } else {
                        field.connect_apply(save);
                    }
                    entry = Some(field.upcast());
                    named = true;
                }
                Control::UniversityDomain { placeholder, label } => {
                    let field = adw::EntryRow::builder()
                        .title(format!("{} · {placeholder}", row.label))
                        .use_markup(false)
                        .show_apply_button(true)
                        .build();
                    field
                        .upcast_ref::<gtk::Widget>()
                        .update_property(&[gtk::accessible::Property::Description(&label)]);
                    let content = Rc::downgrade(self);
                    field.connect_apply(move |field| {
                        let domain = field.text().trim().to_owned();
                        if let Some(content) = content.upgrade().filter(|_| !domain.is_empty()) {
                            content.perform(Effect::Change {
                                request: Change::SetUniversityDomain { domain: Some(domain) },
                                return_to_parent: false,
                            });
                        }
                    });
                    entry = Some(field.upcast());
                    named = true;
                }
                Control::SecretEntry {
                    placeholder, purpose, ..
                } => {
                    let field = adw::PasswordEntryRow::builder()
                        .title(&placeholder)
                        .use_markup(false)
                        .show_apply_button(true)
                        .build();
                    field
                        .upcast_ref::<gtk::Widget>()
                        .update_property(&[gtk::accessible::Property::Description(&row.label)]);
                    field.connect_unmap(|field| field.set_text(""));
                    let content = Rc::downgrade(self);
                    field.connect_apply(move |field| {
                        let text = field.text().trim().to_owned();
                        field.set_text("");
                        if let Some(content) = content.upgrade().filter(|_| !text.is_empty()) {
                            content.perform(Effect::Change {
                                request: Change::Enter { purpose, text },
                                return_to_parent: false,
                            });
                        }
                    });
                    entry = Some(field.upcast());
                }
            }
        }
        if !named {
            section.add(&card);
        }
        if let Some(entry) = entry {
            section.add(&entry);
        }
        card
    }

    fn perform(self: &Rc<Self>, action: Effect) {
        match action {
            Effect::Navigate { target } => self.host.open(target),
            Effect::Page { page } => {
                if let Some(navigation) = self.host.navigation.upgrade() {
                    while navigation.pop() {}
                }
                if let Some(pages) = self.host.pages.upgrade()
                    && let Some(page) = self.host.declaration.pages.iter().find(|item| item.id == page)
                {
                    pages.set_visible_child_name(page.title);
                }
            }
            Effect::Refresh {} => self.read(None),
            Effect::Copy { text } => {
                if let Some(window) = self.host.window.upgrade() {
                    window.clipboard().set_text(&text);
                }
            }
            Effect::CopyDiagnostics {} => (self.host.settings_act)(SettingsAct::Diagnostics),
            Effect::OpenLink { url } => launch(&url),
            Effect::Reveal { path } => {
                let path = Path::new(&path);
                if let Some(folder) = if path.is_dir() { Some(path) } else { path.parent() } {
                    launch(&gio::File::for_path(folder).uri());
                }
            }
            Effect::PickFile { purpose } => self.pick_file(purpose),
            Effect::PickProjectFile { name } => self.pick_project_file(name),
            Effect::InstallUserPath { .. } => {}
            Effect::Agent { request } => self.write(false, false, move |stream| {
                stream.request_settings_ai_change(&request).map(|result| result.outcome)
            }),
            Effect::Change {
                request: Change::ClearHistory {},
                ..
            } => (self.host.settings_act)(SettingsAct::ClearHistory),
            Effect::Change {
                request,
                return_to_parent,
            } => {
                self.asked.set(matches!(request, Change::AskZotero {}));
                self.write(return_to_parent, true, move |stream| {
                    stream.request_settings_change(&request).map(|result| result.notice)
                });
            }
        }
    }

    fn pick_project_file(self: &Rc<Self>, name: String) {
        let Some(window) = self.host.window.upgrade() else {
            return;
        };
        let dialog = gtk::FileDialog::builder()
            .modal(true)
            .title(word("settings-project-choose-bibliography"))
            .default_filter(&super::files_named(&["bib"]))
            .build();
        let content = Rc::downgrade(self);
        dialog.open(Some(&window), gio::Cancellable::NONE, move |response| {
            let file = response.ok().and_then(|file| file.path());
            if let Some(content) = content.upgrade()
                && let Some(file) = file.and_then(|path| path.into_os_string().into_string().ok())
            {
                content.perform(Effect::Change {
                    request: Change::SetProjectFile { name, file: Some(file) },
                    return_to_parent: false,
                });
            }
        });
    }

    fn pick_file(self: &Rc<Self>, purpose: SettingsFilePurpose) {
        let Some(window) = self.host.window.upgrade() else {
            return;
        };
        if matches!(purpose, SettingsFilePurpose::BackupFolder) {
            let dialog = gtk::FileDialog::builder()
                .modal(true)
                .title(word("settings-backup-folder"))
                .build();
            let content = Rc::downgrade(self);
            dialog.select_folder(Some(&window), gio::Cancellable::NONE, move |response| {
                let Some(content) = content.upgrade() else { return };
                if let Some(folder) = response.ok().and_then(crate::local_path) {
                    let request = Change::SetBackupFolder { folder: Some(folder) };
                    content.write(false, true, move |stream| {
                        stream.request_settings_change(&request).map(|result| result.notice)
                    });
                }
            });
            return;
        }
        use SettingsFilePurpose::*;
        let (title, suffixes, importing): (_, &[&str], _) = match purpose {
            KeptBib => ("settings-kept-bib-choose", &["bib"], false),
            ImportPreflight => (
                "import-preflight-choose",
                &["bib", "bibtex", "biblatex", "ris", "xml"],
                true,
            ),
            ImportStyle => ("settings-custom-style-load", &["csl"], true),
            ExportSettings => ("settings-export", &["json"], false),
            ImportSettings | InstallDirectory | BackupFolder => ("settings-import", &["json"], true),
        };
        let dialog = gtk::FileDialog::builder().modal(true).title(word(title)).build();
        if matches!(purpose, KeptBib) {
            dialog.set_initial_name(Some("Library.bib"));
        } else if matches!(purpose, ExportSettings) {
            let today = glib::DateTime::now_local().and_then(|now| now.format("%Y-%m-%d"));
            dialog.set_initial_name(today.ok().map(|day| format!("ibis-settings-{day}.json")).as_deref());
        }
        dialog.set_default_filter(Some(&super::files_named(suffixes)));
        let content = Rc::downgrade(self);
        let selected = move |response: Result<gio::File, glib::Error>| {
            let Some(content) = content.upgrade() else { return };
            if let Some(file) = response.ok().and_then(crate::local_path) {
                if matches!(purpose, ImportPreflight) {
                    content.host.open(Target::ImportPreflight { file: Some(file) });
                    return;
                }
                if matches!(purpose, KeptBib) {
                    content.write(false, true, move |stream| {
                        stream
                            .request_settings_change(&Change::KeepBib { file: Some(file) })
                            .map(|_| None)
                    });
                    return;
                }
                content.write(false, importing, move |stream| {
                    if matches!(purpose, ImportStyle) {
                        stream
                            .request_settings_change(&Change::ImportStyle { file })
                            .map(|_| None)
                    } else {
                        let request = ibis_core::contract::settings::SettingsBackupRequest { file };
                        if importing {
                            stream.request_settings_import(&request)
                        } else {
                            stream.request_settings_export(&request)
                        }
                        .map(|result| Some(result.message))
                    }
                });
            }
        };
        if importing {
            dialog.open(Some(&window), gio::Cancellable::NONE, selected);
        } else {
            dialog.save(Some(&window), gio::Cancellable::NONE, selected);
        }
    }

    fn write(
        self: &Rc<Self>,
        back: bool,
        saved: bool,
        call: impl FnOnce(&mut crate::engine::Stream) -> io::Result<Option<String>> + Send + 'static,
    ) {
        if self.busy.replace(true) {
            return;
        }
        if let Some(rows) = self.rows.upgrade() {
            rows.set_sensitive(false);
        }
        let content = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let (_relay, mut stream) = Process::start()?;
                call(&mut stream)
            })
            .await;
            let Some(content) = content.upgrade() else { return };
            content.busy.set(false);
            if let Some(rows) = content.rows.upgrade() {
                rows.set_sensitive(true);
            }
            match result {
                Ok(Ok(notice)) => {
                    if saved {
                        (content.host.settings_act)(SettingsAct::Read);
                    }
                    if back && let Some(navigation) = content.host.navigation.upgrade() {
                        navigation.pop();
                    } else {
                        content.read(notice);
                    }
                }
                // The engine's own refusal says what to do; anything else is a lost connection.
                Ok(Err(error)) if error.kind() == io::ErrorKind::InvalidInput => {
                    content.read(Some(error.to_string()));
                }
                _ => content.read(Some(word("picker-native-request-failed"))),
            }
        });
    }
}

fn launch(uri: &str) {
    let _ = gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>);
}

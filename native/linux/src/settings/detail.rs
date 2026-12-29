use super::{Focus, SettingsAct};
use crate::layout_tokens::design;
use crate::{engine::Process, word};
use adw::prelude::*;
use gtk::{gio, glib};
use ibis_core::contract::settings::{
    SettingsChangeRequest as Change, SettingsDetailAction as Effect, SettingsDetailControl as Control,
    SettingsDetailRequest, SettingsDetailTarget as Target, SettingsFileKind, SettingsFilePicker, SettingsTextKind,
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
    focus: Focus,
    /// Zotero asks the person in its own window, so its answer is read once they are back here.
    asked: Cell<bool>,
}

fn key_menu(label: &str, popover: &gtk::Popover) -> gtk::MenuButton {
    let name = format!("{} · {label}", word("settings-copy-key"));
    let menu = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .tooltip_text(&name)
        .valign(gtk::Align::Center)
        .popover(popover)
        .build();
    menu.update_property(&[gtk::accessible::Property::Label(&name)]);
    menu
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
            focus: Focus::default(),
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
                let (_session, mut stream) = Process::start()?;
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
                    let focused = content.focus.current(&rows);
                    content.focus.controls.borrow_mut().clear();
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
                    content.focus.restore(focused);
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
            let menu = key_menu(&row.label, &popover);
            self.focus.track(&row.id, 0, &menu);
            card.add_suffix(&menu);
        }
        let mut entry: Option<gtk::Widget> = None;
        // The field says its own label, so it stands alone.
        let mut named = false;
        for (index, control) in row.controls.into_iter().enumerate() {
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
                        self.focus.track(&row.id, index + 1, &link);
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
                    self.focus.track(&row.id, index + 1, &button);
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
                    self.focus.track(&row.id, index + 1, &switch);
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
                    self.focus.track(&row.id, index + 1, &choice);
                    card.add_suffix(&choice);
                }
                Control::Text {
                    value,
                    placeholder,
                    label,
                    typed,
                    entry: of,
                    return_to_parent,
                } => {
                    let content = Rc::downgrade(self);
                    let send = move |text: String| {
                        if let Some(content) = content.upgrade().filter(|_| !text.is_empty()) {
                            content.perform(Effect::Change {
                                request: Change::Enter {
                                    entry: of.clone(),
                                    text: Some(text),
                                },
                                return_to_parent,
                            });
                        }
                    };
                    if typed == SettingsTextKind::Secret {
                        let field = adw::PasswordEntryRow::builder()
                            .title(&placeholder)
                            .use_markup(false)
                            .show_apply_button(true)
                            .build();
                        field
                            .upcast_ref::<gtk::Widget>()
                            .update_property(&[gtk::accessible::Property::Description(&row.label)]);
                        field.connect_unmap(|field| field.set_text(""));
                        field.connect_apply(move |field| {
                            let text = field.text().trim().to_owned();
                            field.set_text("");
                            send(text);
                        });
                        entry = Some(field.upcast());
                        continue;
                    }
                    // A field for something new has a button that says so.
                    let adds = value.is_empty() && placeholder.is_empty();
                    let title = if placeholder.is_empty() {
                        row.label.clone()
                    } else {
                        format!("{} · {placeholder}", row.label)
                    };
                    let field = adw::EntryRow::builder()
                        .title(title)
                        .use_markup(false)
                        .text(&value)
                        .show_apply_button(!adds)
                        .input_purpose(super::input_purpose(typed))
                        .build();
                    let save = move |field: &adw::EntryRow| send(field.text().trim().to_owned());
                    if adds {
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
                        field
                            .upcast_ref::<gtk::Widget>()
                            .update_property(&[gtk::accessible::Property::Description(&label)]);
                        field.connect_apply(save);
                    }
                    entry = Some(field.upcast());
                    named = true;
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
            Effect::PickFile { picker } => self.pick_file(picker),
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

    fn pick_file(self: &Rc<Self>, picker: SettingsFilePicker) {
        let Some(window) = self.host.window.upgrade() else {
            return;
        };
        let dialog = gtk::FileDialog::builder().modal(true).title(&picker.title).build();
        dialog.set_initial_name(picker.name.as_deref());
        if !picker.extensions.is_empty() {
            let extensions: Vec<_> = picker.extensions.iter().map(String::as_str).collect();
            dialog.set_default_filter(Some(&super::files_named(&extensions)));
        }
        let content = Rc::downgrade(self);
        let chosen = move |response: Result<gio::File, glib::Error>| {
            let Some(content) = content.upgrade() else { return };
            if let Some(file) = response.ok().and_then(crate::local_path) {
                content.perform(match picker.entry {
                    Some(entry) => Effect::Change {
                        request: Change::Enter {
                            entry,
                            text: Some(file),
                        },
                        return_to_parent: false,
                    },
                    None => Effect::Navigate {
                        target: Target::ImportPreflight { file: Some(file) },
                    },
                });
            }
        };
        let window = Some(&window);
        match picker.kind {
            SettingsFileKind::Open => dialog.open(window, gio::Cancellable::NONE, chosen),
            SettingsFileKind::Save => dialog.save(window, gio::Cancellable::NONE, chosen),
            SettingsFileKind::Folder => dialog.select_folder(window, gio::Cancellable::NONE, chosen),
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
        let focused = self.rows.upgrade().and_then(|rows| {
            let focused = self.focus.current(&rows);
            rows.set_sensitive(false);
            focused
        });
        let content = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let (_session, mut stream) = Process::start()?;
                call(&mut stream)
            })
            .await;
            let Some(content) = content.upgrade() else { return };
            content.busy.set(false);
            if let Some(rows) = content.rows.upgrade() {
                rows.set_sensitive(true);
                if rows.root().is_some_and(|root| root.focus().is_none()) {
                    content.focus.restore(focused);
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn detail_reply_keeps_focus_and_names_the_key_menu() {
        adw::init().unwrap();
        let rows = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let window = gtk::Window::builder().child(&rows).build();
        let menu = key_menu("Invented service", &gtk::Popover::new());
        assert!(gtk::test_accessible_has_property(&menu, gtk::AccessibleProperty::Label));
        rows.append(&menu);
        let focus = Focus::default();
        let first = gtk::Switch::new();
        rows.append(&first);
        focus.track("service", 1, &first);
        window.present();
        assert!(first.grab_focus());
        let selected = focus.current(&rows);
        rows.set_sensitive(false);
        rows.set_sensitive(true);
        focus.restore(selected);
        let selected = focus.current(&rows);
        focus.controls.borrow_mut().clear();
        rows.remove(&first);
        let next = gtk::Switch::new();
        rows.append(&next);
        focus.track("service", 1, &next);
        focus.restore(selected);
        assert_eq!(rows.root().unwrap().focus(), Some(next.upcast()));
        window.close();
    }
}

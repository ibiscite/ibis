//! Per-user builds relaunch through the shared updater. System packages stay managed.

use crate::engine::Process;
use crate::word;
use adw::prelude::*;
use gtk::{gio, glib};
use ibis_core::contract::settings::{UpdateChannel, UpdatesRequest, UpdatesResult, UpdatesState};
use ibis_engine::settings::declaration::{ChoiceStyle, Control, Row, StatusEffect, StatusState, update_state};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// One place the status shows: General's Updates and About's version.
struct Status {
    row: adw::ActionRow,
    press: gtk::Button,
    notes: gtk::LinkButton,
}

enum ChannelChoice {
    Segmented(adw::ToggleGroup),
    Menu(gtk::DropDown, Vec<&'static str>),
}

pub struct Updates {
    statuses: RefCell<Vec<Status>>,
    checks: adw::SwitchRow,
    channel: adw::ActionRow,
    channel_choice: RefCell<Option<ChannelChoice>>,
    shown: RefCell<Option<UpdatesResult>>,
    busy: Cell<bool>,
    /// Set while a saved value is drawn, so drawing it sends nothing.
    applying: Cell<bool>,
}

impl Updates {
    pub fn new() -> Rc<Self> {
        let updates = Rc::new(Self {
            statuses: RefCell::default(),
            checks: adw::SwitchRow::builder().use_markup(false).build(),
            channel: adw::ActionRow::builder().use_markup(false).build(),
            channel_choice: RefCell::default(),
            shown: RefCell::default(),
            busy: Cell::new(false),
            applying: Cell::new(false),
        });
        updates.checks.connect_active_notify(glib::clone!(
            #[weak]
            updates,
            move |row| {
                if !updates.applying.get() {
                    updates.ask(UpdatesRequest::SetChecks { on: row.is_active() });
                }
            }
        ));
        updates
    }

    pub fn status_row(self: &Rc<Self>, row: &Row, words: &BTreeMap<&'static str, String>) -> adw::ActionRow {
        let press = gtk::Button::builder().valign(gtk::Align::Center).build();
        let notes = gtk::LinkButton::builder()
            .label(word("settings-updates-whats-new"))
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        let shown = adw::ActionRow::builder()
            .title(&words[row.label])
            .tooltip_text(&words[row.help])
            .use_markup(false)
            .build();
        shown.add_suffix(&notes);
        shown.add_suffix(&press);
        press.connect_clicked(glib::clone!(
            #[weak(rename_to = updates)]
            self,
            move |_| updates.pressed()
        ));
        self.statuses.borrow_mut().push(Status {
            row: shown.clone(),
            press,
            notes,
        });
        shown
    }

    fn each(&self, mut show: impl FnMut(&Status)) {
        for status in self.statuses.borrow().iter() {
            show(status);
        }
    }

    pub fn checks_row(&self, row: &Row, words: &BTreeMap<&'static str, String>) -> adw::ActionRow {
        self.checks.set_title(&words[row.label]);
        self.checks.set_subtitle(&words[row.help_line]);
        self.checks.set_tooltip_text(Some(&words[row.help]));
        self.checks.clone().upcast()
    }

    pub fn channel_row(self: &Rc<Self>, row: &Row, words: &BTreeMap<&'static str, String>) -> adw::ActionRow {
        self.channel.set_title(&words[row.label]);
        self.channel.set_subtitle(&words[row.help_line]);
        self.channel.set_tooltip_text(Some(&words[row.help]));
        if let Control::Choice { options, ref style, .. } = row.control {
            let select = glib::clone!(
                #[weak(rename_to = updates)]
                self,
                move |id: &str| {
                    if !updates.applying.get() {
                        let channel = if id == "nightly" {
                            UpdateChannel::Nightly
                        } else {
                            UpdateChannel::Stable
                        };
                        updates.ask(UpdatesRequest::SetChannel { channel });
                    }
                }
            );
            let label = gtk::accessible::Property::Label(&words[row.label]);
            let choice = if matches!(style, ChoiceStyle::Menu) {
                let labels = options
                    .iter()
                    .map(|option| words[option.label].as_str())
                    .collect::<Vec<_>>();
                let menu = gtk::DropDown::from_strings(&labels);
                menu.set_valign(gtk::Align::Center);
                menu.update_property(&[label]);
                menu.connect_selected_notify(move |menu| {
                    if let Some(option) = options.get(menu.selected() as usize) {
                        select(option.id);
                    }
                });
                self.channel.add_suffix(&menu);
                ChannelChoice::Menu(menu, options.iter().map(|option| option.id).collect())
            } else {
                let group = adw::ToggleGroup::builder().valign(gtk::Align::Center).build();
                group.upcast_ref::<gtk::Widget>().update_property(&[label]);
                for option in options {
                    group.add(
                        adw::Toggle::builder()
                            .name(option.id)
                            .label(&words[option.label])
                            .build(),
                    );
                }
                group.connect_active_name_notify(move |group| {
                    if let Some(id) = group.active_name() {
                        select(id.as_str());
                    }
                });
                self.channel.add_suffix(&group);
                ChannelChoice::Segmented(group)
            };
            self.channel_choice.replace(Some(choice));
        }
        self.channel.clone()
    }

    /// Read what the last check found, without going online.
    pub fn read(self: &Rc<Self>) {
        self.ask(UpdatesRequest::Read {});
    }

    fn pressed(self: &Rc<Self>) {
        let state = self.shown.borrow().as_ref().map(|shown| shown.state);
        match state.and_then(|state| effect(update_state(state.id()))) {
            Some(StatusEffect::InstallUpdate) => self.ask(UpdatesRequest::Install {}),
            Some(StatusEffect::RestartToUpdate) => {
                if !self.busy.get() && !relaunch() {
                    self.failed();
                }
            }
            _ => self.ask(UpdatesRequest::Check { now: true }),
        }
    }

    fn failed(&self) {
        self.each(|status| status.row.set_subtitle(&word("picker-native-request-failed")));
    }

    fn ask(self: &Rc<Self>, request: UpdatesRequest) {
        if self.busy.replace(true) {
            return;
        }
        self.checks.set_sensitive(false);
        self.channel.set_sensitive(false);
        let waiting = match (
            &request,
            self.shown.borrow().as_ref().and_then(|shown| shown.version.clone()),
        ) {
            (UpdatesRequest::Install {}, Some(version)) => {
                ibis_engine::catalogue::say(None, update_state("downloading").text, &[("value", &version)])
            }
            (UpdatesRequest::Check { .. } | UpdatesRequest::SetChannel { .. }, _) => {
                word(update_state("checking").text)
            }
            _ => String::new(),
        };
        if !waiting.is_empty() {
            self.each(|status| {
                status.row.set_subtitle(&waiting);
                status.press.set_sensitive(false);
            });
        }
        let updates = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let (_session, mut stream) = Process::start()?;
                let result = stream.request_app_updates(&request);
                let saved = if result.is_err()
                    && matches!(
                        request,
                        UpdatesRequest::SetChecks { .. } | UpdatesRequest::SetChannel { .. }
                    ) {
                    Process::start()
                        .ok()
                        .and_then(|(_session, mut stream)| stream.request_app_updates(&UpdatesRequest::Read {}).ok())
                } else {
                    None
                };
                Ok::<_, std::io::Error>((result, saved))
            })
            .await;
            let Some(updates) = updates.upgrade() else { return };
            updates.busy.set(false);
            updates.checks.set_sensitive(true);
            updates.channel.set_sensitive(true);
            updates.each(|status| status.press.set_sensitive(true));
            match result {
                Ok(Ok((Ok(result), _))) => {
                    let restart_failed = result.restart && !relaunch();
                    updates.show(result);
                    if restart_failed {
                        updates.failed();
                    }
                }
                failed => {
                    let saved = match failed {
                        Ok(Ok((_, Some(saved)))) => Some(saved),
                        _ => updates.shown.borrow().clone(),
                    };
                    if let Some(saved) = saved {
                        updates.show(saved);
                    }
                    updates.failed();
                }
            }
        });
    }

    fn show(&self, result: UpdatesResult) {
        self.applying.set(true);
        self.checks.set_visible(result.available);
        self.channel.set_visible(result.available);
        self.checks.set_active(result.checks);
        let id = if result.channel == UpdateChannel::Nightly {
            "nightly"
        } else {
            "stable"
        };
        match self.channel_choice.borrow().as_ref() {
            Some(ChannelChoice::Segmented(group)) => group.set_active_name(Some(id)),
            Some(ChannelChoice::Menu(menu, ids)) => {
                if let Some(index) = ids.iter().position(|option| *option == id) {
                    menu.set_selected(index as u32);
                }
            }
            None => {}
        }
        self.applying.set(false);
        let text = match result
            .checked_at
            .and_then(|at| glib::DateTime::from_unix_local(at as i64).ok())
        {
            Some(at) => result.text.replace(ibis_engine::updates::TIME, &when(&at)),
            None => result.text.replace(ibis_engine::updates::TIME, ""),
        };
        let declared = update_state(result.state.id());
        let label = declared.action.as_ref().map(|action| word(action.label));
        let suggested = !matches!(effect(declared), None | Some(StatusEffect::CheckForUpdates));
        self.each(|status| {
            // A copy Nix or another package manager installed only says so.
            status.row.set_visible(result.available || result.managed_by.is_some());
            status.press.set_visible(result.available && label.is_some());
            status.row.set_subtitle(&text);
            status.press.set_label(label.as_deref().unwrap_or_default());
            if suggested {
                status.press.add_css_class("suggested-action");
            } else {
                status.press.remove_css_class("suggested-action");
            }
            status.notes.set_visible(result.notes.is_some());
            if let Some(notes) = &result.notes {
                status.notes.set_uri(notes);
            }
        });
        *self.shown.borrow_mut() = Some(result);
    }
}

fn effect(state: &StatusState) -> Option<StatusEffect> {
    state.action.as_ref().map(|action| action.id)
}

/// The time as GNOME's clock shows it today, or the date before that.
pub(crate) fn when(at: &glib::DateTime) -> String {
    let today = glib::DateTime::now_local().ok().map(|now| now.ymd());
    let format = if today == Some(at.ymd()) { "%R" } else { "%x" };
    at.format(format).map(String::from).unwrap_or_default()
}

fn relaunch() -> bool {
    let Some(app) = gio::Application::default() else {
        return false;
    };
    let Ok(exe) = std::env::current_exe() else { return false };
    if std::process::Command::new(exe.with_file_name("ibis"))
        .arg("__apply_update")
        .arg(std::process::id().to_string())
        .spawn()
        .is_err()
    {
        return false;
    }
    app.quit();
    true
}

/// The engine owns the schedule. Activation opens the native settings action.
pub fn changed(app: &adw::Application, result: &UpdatesResult, told: &mut Option<String>) {
    crate::tray::set_update(result.menu_label.clone());
    if result.restart && !app.windows().iter().any(|window| window.is_visible()) && relaunch() {
        return;
    }
    if result.checks
        && result.state == UpdatesState::Available
        && let Some(version) = &result.version
        && told.as_ref() != Some(version)
    {
        let notification = gio::Notification::new(&word("app-update-offer-title"));
        notification.set_body(Some(&word("updates-available-body")));
        notification.set_default_action("app.settings");
        app.send_notification(Some("ibis-update"), &notification);
        *told = Some(version.clone());
    }
}

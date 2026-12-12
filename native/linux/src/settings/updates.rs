//! Updates on GNOME. The engine asks GitHub, downloads the new `.deb` and
//! checks it; the system's installer (App Center or Software) installs it,
//! asking for the password as it does for any package. Nothing downloads or
//! installs until the person presses Install Update.

use crate::engine::Process;
use crate::word;
use adw::prelude::*;
use gtk::{gio, glib};
use ibis_core::contract::settings::{UpdateChannel, UpdatesRequest, UpdatesResult, UpdatesState};
use ibis_engine::settings::declaration::{Control, Row};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// One place the status shows: General's Updates and About's version.
struct Status {
    row: adw::ActionRow,
    press: gtk::Button,
    notes: gtk::LinkButton,
}

pub struct Updates {
    statuses: RefCell<Vec<Status>>,
    checks: adw::SwitchRow,
    channel: adw::ComboRow,
    channels: RefCell<Vec<UpdateChannel>>,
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
            channel: adw::ComboRow::builder().use_markup(false).build(),
            channels: RefCell::default(),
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
        updates.channel.connect_selected_notify(glib::clone!(
            #[weak]
            updates,
            move |row| {
                let channel = updates.channels.borrow().get(row.selected() as usize).copied();
                if !updates.applying.get()
                    && let Some(channel) = channel
                {
                    updates.ask(UpdatesRequest::SetChannel { channel });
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
            move |press| updates.pressed(press)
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

    pub fn channel_row(&self, row: &Row, words: &BTreeMap<&'static str, String>) -> adw::ActionRow {
        self.channel.set_title(&words[row.label]);
        self.channel.set_subtitle(&words[row.help_line]);
        self.channel.set_tooltip_text(Some(&words[row.help]));
        if let Control::Choice { options, .. } = row.control {
            let labels: Vec<&str> = options.iter().map(|option| words[option.label].as_str()).collect();
            self.applying.set(true);
            self.channel.set_model(Some(&gtk::StringList::new(&labels)));
            self.applying.set(false);
            *self.channels.borrow_mut() = options
                .iter()
                .filter_map(|option| serde_json::from_value(serde_json::Value::from(option.id)).ok())
                .collect();
        }
        self.channel.clone().upcast()
    }

    /// Read what the last check found, without going online.
    pub fn read(self: &Rc<Self>) {
        self.ask(UpdatesRequest::Read {});
    }

    fn pressed(self: &Rc<Self>, press: &gtk::Button) {
        let shown = self.shown.borrow().clone();
        match shown.as_ref().map(|shown| (shown.state, shown.file.clone())) {
            Some((UpdatesState::Ready, Some(file))) => install(&file, press),
            Some((UpdatesState::Available, _)) => self.ask(UpdatesRequest::Install {}),
            _ => self.ask(UpdatesRequest::Check { now: true }),
        }
    }

    fn ask(self: &Rc<Self>, request: UpdatesRequest) {
        if self.busy.replace(true) {
            return;
        }
        let installing = matches!(request, UpdatesRequest::Install {});
        let waiting = match (
            &request,
            self.shown.borrow().as_ref().and_then(|shown| shown.version.clone()),
        ) {
            (UpdatesRequest::Install {}, Some(version)) => {
                ibis_engine::catalogue::say(None, "settings-updates-downloading", &[("value", &version)])
            }
            (UpdatesRequest::Check { .. } | UpdatesRequest::SetChannel { .. }, _) => word("settings-updates-checking"),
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
                let (_relay, mut stream) = Process::start()?;
                stream.updates(&request)
            })
            .await;
            let Some(updates) = updates.upgrade() else { return };
            updates.busy.set(false);
            updates.each(|status| status.press.set_sensitive(true));
            match result {
                Ok(Ok(result)) => {
                    let ready = result
                        .file
                        .clone()
                        .filter(|_| installing && result.state == UpdatesState::Ready);
                    updates.show(result);
                    if let Some(file) = ready
                        && let Some(status) = updates.statuses.borrow().first()
                    {
                        install(&file, &status.press);
                    }
                }
                _ => updates.each(|status| status.row.set_subtitle(&word("picker-native-request-failed"))),
            }
        });
    }

    fn show(&self, result: UpdatesResult) {
        self.applying.set(true);
        self.checks.set_visible(result.available);
        self.channel.set_visible(result.available);
        self.checks.set_active(result.checks);
        if let Some(index) = self
            .channels
            .borrow()
            .iter()
            .position(|channel| *channel == result.channel)
        {
            self.channel.set_selected(index as u32);
        }
        self.applying.set(false);
        let text = match result
            .checked_at
            .and_then(|at| glib::DateTime::from_unix_local(at as i64).ok())
        {
            Some(at) => result.text.replace(ibis_engine::updates::TIME, &when(&at)),
            None => result.text.replace(ibis_engine::updates::TIME, ""),
        };
        let label = word(match result.state {
            UpdatesState::Available => "settings-updates-install",
            UpdatesState::Ready => "settings-updates-restart",
            _ => "settings-updates-check-now",
        });
        self.each(|status| {
            // A copy Nix or another package manager installed only says so.
            status.row.set_visible(result.available || result.managed_by.is_some());
            status.press.set_visible(result.available);
            status.row.set_subtitle(&text);
            status.press.set_label(&label);
            if matches!(result.state, UpdatesState::Available | UpdatesState::Ready) {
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

/// The time as GNOME's clock shows it today, or the date before that.
fn when(at: &glib::DateTime) -> String {
    let today = glib::DateTime::now_local().ok().map(|now| now.ymd());
    let format = if today == Some(at.ymd()) { "%R" } else { "%x" };
    at.format(format).map(String::from).unwrap_or_default()
}

/// Hand the checked package to the system's installer, as a double-click
/// on the file in Files does.
fn install(file: &str, near: &impl IsA<gtk::Widget>) {
    let window = near.root().and_downcast::<gtk::Window>();
    gtk::FileLauncher::new(Some(&gio::File::for_path(file))).launch(window.as_ref(), None::<&gio::Cancellable>, |_| ());
}

/// Check in the background a few times a day, and say once per version
/// when a newer one is out. The engine skips the request while the last
/// check is fresh or checks are off.
pub fn watch(app: &adw::Application) {
    let told = Rc::new(RefCell::new(None::<String>));
    let check = glib::clone!(
        #[weak]
        app,
        #[strong]
        told,
        move || {
            let told = Rc::clone(&told);
            glib::spawn_future_local(async move {
                let result = gio::spawn_blocking(|| {
                    let (_relay, mut stream) = Process::start()?;
                    stream.updates(&UpdatesRequest::Check { now: false })
                })
                .await;
                let Ok(Ok(result)) = result else { return };
                crate::tray::set_update(result.menu_label.clone());
                let Some(version) = result.version.filter(|_| result.state == UpdatesState::Available) else {
                    return;
                };
                if told.borrow().as_deref() == Some(version.as_str()) {
                    return;
                }
                let say = |id| ibis_engine::catalogue::say(None, id, &[("value", version.as_str())]);
                let notification = gio::Notification::new(&say("updates-available-title"));
                notification.set_body(Some(&say("updates-available-body")));
                notification.set_default_action("app.settings");
                app.send_notification(Some("ibis-update"), &notification);
                told.replace(Some(version));
            });
        }
    );
    // Not at once: the first minutes after login belong to the person.
    glib::timeout_add_seconds_local_once(120, check.clone());
    glib::timeout_add_seconds_local(ibis_engine::updates::FRESH_SECONDS as u32, move || {
        check();
        glib::ControlFlow::Continue
    });
}

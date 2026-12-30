//! Per-user builds relaunch through the shared updater. System packages stay managed.

use crate::word;
use adw::prelude::*;
use gtk::{gio, glib};
use ibis_core::contract::settings::{UpdatesResult, UpdatesState};

/// The time as GNOME's clock shows it today, or the date before that.
pub(crate) fn when(at: &glib::DateTime) -> String {
    let today = glib::DateTime::now_local().ok().map(|now| now.ymd());
    let format = if today == Some(at.ymd()) { "%R" } else { "%x" };
    at.format(format).map(String::from).unwrap_or_default()
}

pub(super) fn relaunch() -> Option<gio::Application> {
    let app = gio::Application::default()?;
    let exe = std::env::current_exe().ok()?;
    std::process::Command::new(exe.with_file_name("ibis"))
        .arg("__apply_update")
        .arg(std::process::id().to_string())
        .spawn()
        .ok()?;
    Some(app)
}

/// The engine owns the schedule. Activation opens the native settings action.
pub fn changed(app: &adw::Application, result: &UpdatesResult, told: &mut Option<String>) {
    crate::tray::set_update(result.menu_label.clone());
    if result.restart
        && !app.windows().iter().any(|window| window.is_visible())
        && let Some(app) = relaunch()
    {
        app.quit();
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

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

thread_local! {
    static READY: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn ready() -> Option<String> {
    READY.with_borrow(Clone::clone)
}

fn version(state: UpdatesState, managed: bool, version: Option<String>) -> Option<String> {
    version.filter(|_| state == UpdatesState::Ready && !managed)
}

pub(crate) async fn still_ready(expected: &str) -> bool {
    let checked = crate::engine::system_call(|stream| {
        stream.request_app_updates(&ibis_core::contract::settings::UpdatesRequest::Read {})
    })
    .await;
    ready().as_deref() == Some(expected)
        && checked.is_ok_and(|s| version(s.state, s.managed_by.is_some(), s.version).as_deref() == Some(expected))
}

#[test]
fn only_an_unmanaged_download_can_be_relaunched() {
    let build = Some("1.2.3".to_string());
    assert_eq!(version(UpdatesState::Available, false, build.clone()), None);
    assert_eq!(version(UpdatesState::Ready, true, build.clone()), None);
    assert_eq!(version(UpdatesState::Ready, false, build.clone()), build);
}

pub(crate) fn relaunch() -> Option<gio::Application> {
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
    READY.set(version(
        result.state,
        result.managed_by.is_some(),
        result.version.clone(),
    ));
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

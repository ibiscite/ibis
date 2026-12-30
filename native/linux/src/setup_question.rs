//! The installer's question while Ibis is open: the new copy asks before it
//! takes the open one's place, because the installer has no window of its own.
use crate::{INSTALLED_ID, word};
use gtk::{gio, glib, prelude::*};
use ibis_engine::updates::SETUP_NOT_NOW;
use std::{
    cell::Cell,
    process::ExitCode,
    rc::Rc,
    time::{Duration, Instant},
};

/// How long an open Ibis may take to quit.
const QUITS: Duration = Duration::from_secs(15);

/// Nothing if the session bus did not say.
fn is_open(bus: &gio::DBusConnection) -> Option<bool> {
    bus.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        Some(&(INSTALLED_ID,).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        5000,
        gio::Cancellable::NONE,
    )
    .ok()
    .and_then(|answer| answer.get::<(bool,)>())
    .map(|(owned,)| owned)
}

fn quits(bus: &gio::DBusConnection) -> bool {
    // The action, no parameter, and no platform data: (sava{sv}).
    let quit = glib::Variant::tuple_from_iter([
        "make-way".to_variant(),
        Vec::<glib::Variant>::new().to_variant(),
        glib::VariantDict::new(None).end(),
    ]);
    let asked = bus.call_sync(
        Some(INSTALLED_ID),
        &format!("/{}", INSTALLED_ID.replace('.', "/")),
        "org.gtk.Actions",
        "Activate",
        Some(&quit),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        5000,
        gio::Cancellable::NONE,
    );
    let deadline = Instant::now() + QUITS;
    while asked.is_ok() && is_open(bus) != Some(false) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    is_open(bus) == Some(false)
}

fn ask(message: &str, detail: &str, buttons: &[&str]) -> i32 {
    let ended = glib::MainLoop::new(None, false);
    let chosen = Rc::new(Cell::new(0));
    let dialog = gtk::AlertDialog::builder()
        .message(message)
        .detail(detail)
        .buttons(buttons)
        .cancel_button(0)
        .default_button(i32::from(buttons.len() > 1))
        .build();
    dialog.choose(
        None::<&gtk::Window>,
        gio::Cancellable::NONE,
        glib::clone!(
            #[strong]
            ended,
            #[strong]
            chosen,
            move |answer| {
                chosen.set(answer.unwrap_or(0));
                ended.quit();
            }
        ),
    );
    ended.run();
    chosen.get()
}

/// The installer put everything back.
pub fn failed() -> ExitCode {
    if adw::init().is_err() {
        return ExitCode::FAILURE;
    }
    ask(
        &word("setup-failed"),
        &word("setup-failed-line"),
        &[&*word("maintenance-ok")],
    );
    ExitCode::SUCCESS
}

/// Success once no Ibis is open, and a failure if that can't be told or asked.
pub fn run() -> ExitCode {
    // Without a session bus no open Ibis can answer in the new copy's place.
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return ExitCode::SUCCESS;
    };
    match is_open(&bus) {
        Some(false) => return ExitCode::SUCCESS,
        Some(true) if adw::init().is_ok() => {}
        _ => return ExitCode::FAILURE,
    }
    let buttons = [&*word("setup-open-later"), &*word("setup-open-button")];
    if ask(&word("setup-open-title"), &word("setup-open-line"), &buttons) == 1 {
        if quits(&bus) {
            return ExitCode::SUCCESS;
        }
        ask(
            &word("setup-open-stuck"),
            &word("setup-open-stuck-line"),
            &[&*word("maintenance-ok")],
        );
    }
    ExitCode::from(SETUP_NOT_NOW)
}

//! GTK knows the display protocol. On Wayland, probe the running services
//! once, without starting a compositor or trusting a desktop environment name.
use gtk::{gdk, gio, prelude::*};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compositor {
    X11,
    Gnome,
    Kwin,
    Hyprland,
    OtherWayland,
}

impl Compositor {
    pub fn current() -> Self {
        static CURRENT: OnceLock<Compositor> = OnceLock::new();
        *CURRENT.get_or_init(|| {
            if gdk::Display::default().is_some_and(|display| display.is::<gdk4_x11::X11Display>()) {
                return Self::X11;
            }
            let bus = gio::Application::default()
                .filter(|app| app.is_registered())
                .and_then(|app| app.dbus_connection());
            Self::wayland(crate::hyprland::answers(), |name| {
                bus.as_ref().is_some_and(|bus| owner(bus, name).is_some())
            })
        })
    }

    fn wayland(hyprland: bool, running: impl Fn(&str) -> bool) -> Self {
        if hyprland {
            Self::Hyprland
        } else if running("org.kde.KWin") {
            Self::Kwin
        } else if running("org.gnome.Mutter.DisplayConfig") {
            Self::Gnome
        } else {
            Self::OtherWayland
        }
    }

    pub fn uses_keyboard_portal(self) -> bool {
        matches!(self, Self::Gnome | Self::Kwin | Self::OtherWayland)
    }
}

pub fn owner(bus: &gio::DBusConnection, name: &str) -> Option<String> {
    let reply = bus
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetNameOwner",
            Some(&(name,).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            300,
            gio::Cancellable::NONE,
        )
        .ok()?;
    Some(reply.get::<(String,)>()?.0)
}

#[cfg(test)]
mod tests {
    use super::Compositor::*;

    #[test]
    fn only_an_answering_compositor_selects_a_special_path() {
        assert_eq!(super::Compositor::wayland(true, |_| panic!("no bus probe")), Hyprland);
        assert_eq!(super::Compositor::wayland(false, |_| true), Kwin);
        assert_eq!(
            super::Compositor::wayland(false, |name| name == "org.gnome.Mutter.DisplayConfig"),
            Gnome
        );
        assert_eq!(super::Compositor::wayland(false, |_| false), OtherWayland);
        for desktop in [Gnome, Kwin, OtherWayland] {
            assert!(desktop.uses_keyboard_portal());
        }
        for desktop in [X11, Hyprland] {
            assert!(!desktop.uses_keyboard_portal());
        }
    }
}

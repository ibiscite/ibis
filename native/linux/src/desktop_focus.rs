//! Compare opaque window identities. Wayland's RemoteDesktop portal sends
//! keyboard events to the seat, so a grant alone is insufficient to paste.
use futures_util::StreamExt;
use gtk::{gdk, glib, prelude::*};
use ibis_core::destination::CopyReason;
use std::{cell::RefCell, rc::Rc, time::Instant};
use x11rb::{
    connection::Connection as _,
    protocol::{
        xproto::{self, ConnectionExt as _},
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
};
use zbus::{Address, Connection, MatchRule, MessageStream, message::Type};

/// What a paste attempt did: keys sent, nothing sent and why, or keys sent in part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paste {
    Sent,
    Refused(CopyReason),
    Partial,
}

#[derive(Clone, PartialEq, Eq)]
enum Target {
    X11(u32),
    Wayland(String, String),
}

#[derive(Default)]
pub struct Focus {
    target: RefCell<Option<Target>>,
    wayland: Rc<RefCell<Option<Target>>>,
    monitor: RefCell<Option<glib::JoinHandle<()>>>,
}

impl Focus {
    pub fn watch_wayland(&self) {
        if self.monitor.borrow().is_none() {
            let current = Rc::clone(&self.wayland);
            self.monitor.replace(Some(glib::spawn_future_local(async move {
                let _ = watch(&current).await;
                current.take();
            })));
        }
    }

    pub fn deactivate(&self) {
        if let Some(monitor) = self.monitor.take() {
            monitor.abort();
        }
        self.target.take();
        self.wayland.take();
    }

    pub fn capture(&self, window: &impl IsA<gtk::Window>) {
        let window = window.upcast_ref::<gtk::Window>();
        if window.is_active() {
            return;
        }
        if window
            .application()
            .is_some_and(|app| app.windows().iter().any(|window| window.is_active()))
        {
            self.target.take();
            return;
        }
        let display = gtk::prelude::WidgetExt::display(window);
        let target = if display.is::<gdk4_x11::X11Display>() {
            connect_x11(&display)
                .and_then(|connection| current_x11(&connection))
                .map(Target::X11)
                .filter(|target| {
                    window
                        .surface()
                        .and_downcast::<gdk4_x11::X11Surface>()
                        .is_none_or(|surface| *target != Target::X11(surface.xid() as u32))
                })
        } else {
            self.wayland.borrow().clone()
        };
        self.target.replace(target);
    }

    pub fn captured(&self) -> bool {
        self.target.borrow().is_some()
    }

    pub fn handoff(&self) {
        self.wayland.take();
    }

    pub async fn paste(
        &self,
        display: &gdk::Display,
        keyboard: Option<&crate::portal::Keyboard>,
        until: Instant,
        still_hidden: impl Fn() -> bool,
    ) -> Paste {
        let target = self.target.take();
        match target {
            Some(Target::X11(target)) => {
                let Some(connection) = connect_x11(display) else {
                    return Paste::Refused(CopyReason::PasteUnavailable);
                };
                // The window manager can move focus after GTK unmaps the picker.
                while still_hidden() && Instant::now() < until {
                    if current_x11(&connection) == Some(target) {
                        return paste_x11(&connection, target);
                    }
                    glib::timeout_future(std::time::Duration::from_millis(15)).await;
                }
                Paste::Refused(CopyReason::TargetChanged)
            }
            Some(target @ Target::Wayland(..)) => {
                let Some(keyboard) = keyboard else {
                    return Paste::Refused(CopyReason::PasteUnavailable);
                };
                let until = until - crate::portal::KEYBOARD_WRITE_BUDGET;
                let focused =
                    || still_hidden() && Instant::now() < until && self.wayland.borrow().as_ref() == Some(&target);
                while still_hidden() && Instant::now() < until {
                    if focused() {
                        return keyboard.paste(focused).await;
                    }
                    glib::timeout_future(std::time::Duration::from_millis(15)).await;
                }
                Paste::Refused(CopyReason::TargetChanged)
            }
            None => Paste::Refused(CopyReason::NoTarget),
        }
    }
}

impl Drop for Focus {
    fn drop(&mut self) {
        self.deactivate();
    }
}

pub fn is_x11(display: &gdk::Display) -> bool {
    display.is::<gdk4_x11::X11Display>()
}

pub fn is_wayland(display: &gdk::Display) -> bool {
    display.is::<gdk4_wayland::WaylandDisplay>()
}

fn connect_x11(display: &gdk::Display) -> Option<RustConnection> {
    let display = display.downcast_ref::<gdk4_x11::X11Display>()?;
    RustConnection::connect(Some(display.name().as_str()))
        .ok()
        .map(|(connection, _)| connection)
}

fn current_x11(connection: &RustConnection) -> Option<u32> {
    let focus = connection.get_input_focus().ok()?.reply().ok()?.focus;
    (focus > 1 && !connection.setup().roots.iter().any(|screen| screen.root == focus)).then_some(focus)
}

fn paste_x11(connection: &RustConnection, target: u32) -> Paste {
    let run = || -> Result<Paste, Box<dyn std::error::Error>> {
        let setup = connection.setup();
        let first = setup.min_keycode;
        let mapping = connection
            .get_keyboard_mapping(first, setup.max_keycode - first + 1)?
            .reply()?;
        let code = |keysym| {
            mapping
                .keysyms
                .chunks(usize::from(mapping.keysyms_per_keycode).max(1))
                .position(|symbols| symbols.first() == Some(&keysym))
                .map(|index| first + index as u8)
        };
        let (Some(ctrl), Some(v)) = (code(0xffe3), code(u32::from(b'v'))) else {
            return Ok(Paste::Refused(CopyReason::NonstandardShortcut));
        };
        connection.grab_server()?.check()?;
        let paste = (|| {
            if current_x11(connection) != Some(target) {
                return Ok(Paste::Refused(CopyReason::TargetChanged));
            }
            let modifiers = connection.query_pointer(target)?.reply()?.mask;
            use xproto::KeyButMask as Mask;
            // A held key would change what Ctrl+V does, so nothing is sent.
            if u16::from(modifiers & (Mask::SHIFT | Mask::CONTROL | Mask::MOD1 | Mask::MOD3 | Mask::MOD4 | Mask::MOD5))
                != 0
            {
                return Ok(Paste::Refused(CopyReason::PasteUnavailable));
            }
            let pressed = connection.query_keymap()?.reply()?.keys;
            let held = |k: u8| pressed[usize::from(k / 8)] & (1 << (k % 8)) != 0;
            if held(ctrl) || held(v) {
                return Ok(Paste::Refused(CopyReason::PasteUnavailable));
            }
            let key = |event, code| -> Result<(), Box<dyn std::error::Error>> {
                connection.xtest_fake_input(event, code, 0, 0, 0, 0, 0)?.check()?;
                Ok(())
            };
            if key(xproto::KEY_PRESS_EVENT, ctrl).is_err() {
                return Ok(Paste::Refused(CopyReason::PasteUnavailable));
            }
            let press_v = key(xproto::KEY_PRESS_EVENT, v);
            let release_v = key(xproto::KEY_RELEASE_EVENT, v);
            let release_ctrl = key(xproto::KEY_RELEASE_EVENT, ctrl);
            Ok(if press_v.and(release_v).and(release_ctrl).is_ok() {
                Paste::Sent
            } else {
                Paste::Partial
            })
        })();
        connection.ungrab_server()?.check()?;
        paste
    };
    run().unwrap_or(Paste::Refused(CopyReason::PasteUnavailable))
}

async fn watch(current: &RefCell<Option<Target>>) -> Result<(), Box<dyn std::error::Error>> {
    let session = Connection::session().await?;
    let address: String = session
        .call_method(
            Some("org.a11y.Bus"),
            "/org/a11y/bus",
            Some("org.a11y.Bus"),
            "GetAddress",
            &(),
        )
        .await?
        .body()
        .deserialize()?;
    let bus = zbus::connection::Builder::address(address.parse::<Address>()?)?
        .build()
        .await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface("org.a11y.atspi.Event.Window")?
        .build();
    let mut events = MessageStream::for_match_rule(rule, &bus, Some(16)).await?;
    bus.call_method(
        Some("org.a11y.atspi.Registry"),
        "/org/a11y/atspi/registry",
        Some("org.a11y.atspi.Registry"),
        "RegisterEvent",
        &("Window:", Vec::<String>::new(), ""),
    )
    .await?;
    while let Some(event) = events.next().await {
        let event = event?;
        let header = event.header();
        let (Some(sender), Some(path), Some(member)) = (header.sender(), header.path(), header.member()) else {
            continue;
        };
        let target = Target::Wayland(sender.to_string(), path.to_string());
        match member.as_str() {
            "Activate" => {
                current.replace(Some(target));
            }
            "Deactivate" | "Destroy" if current.borrow().as_ref() == Some(&target) => {
                current.take();
            }
            _ => {}
        }
    }
    Ok(())
}

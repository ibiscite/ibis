//! Compare opaque window identities. Wayland's RemoteDesktop portal sends
//! keyboard events to the seat, so a grant alone is insufficient to paste.
mod clue;
mod line;
pub(crate) use clue::Source as ClueSource;

use crate::{Compositor, kwin};
use futures_util::StreamExt;
use gtk::{gdk, glib, prelude::*};
use ibis_core::contract::TextKind;
use ibis_core::destination::{AppId, CopyReason, System, edits_any_text, text_in_title};
use ibis_native::paste::check_clipboard;
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Instant,
};
use x11rb::{
    connection::Connection as _,
    protocol::{
        res::{self, ConnectionExt as _},
        xproto::{self, ConnectionExt as _},
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
};
use zbus::{Address, Connection, MatchRule, MessageStream, message::Type};

const MUTTER_X11_FRAMES: &str = "mutter-x11-frames";

/// What a paste attempt did: keys sent, nothing sent and why, or keys sent in part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paste {
    Sent,
    Refused(CopyReason),
    Partial,
}

/// The app behind a captured window, where its process names it: a Flatpak's
/// ID, or the program's file name, as Windows names an app by its executable.
/// Formats and recent citations follow it; paste never depends on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub id: String,
    /// What the app's desktop entry calls it; never a window title.
    pub name: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
enum Target {
    X11(u32),
    AtSpi(String, String),
    Kwin(String),
    /// Hyprland's address for the window, from its own socket.
    Hyprland(String),
}

#[derive(Default)]
pub struct Focus {
    target: RefCell<Option<Target>>,
    foreground_document: RefCell<Option<String>>,
    /// The kind of file an editor's title names, kept until the next capture.
    text: Cell<Option<TextKind>>,
    app: RefCell<Option<App>>,
    kwin: OnceCell<Rc<kwin::Windows>>,
    at_spi: Rc<RefCell<Option<Target>>>,
    at_spi_pid: Rc<Cell<Option<u32>>>,
    field: Rc<clue::Field>,
    clue: RefCell<Option<Box<ClueSource>>>,
    field_monitor: RefCell<Option<glib::JoinHandle<()>>>,
    monitor: RefCell<Option<glib::JoinHandle<()>>>,
}

impl Focus {
    /// Formats and recents follow the app in front even with Paste off.
    pub fn watch(&self, kwin: Option<&Rc<kwin::Windows>>) {
        if let Some(windows) = kwin {
            self.kwin.get_or_init(|| Rc::clone(windows));
        } else if Compositor::current().uses_keyboard_portal() || Compositor::current() == Compositor::X11 {
            self.watch_at_spi();
        }
    }

    fn watch_at_spi(&self) {
        if self.monitor.borrow().is_none() {
            let field = self.field.clone();
            self.field_monitor.replace(Some(glib::spawn_future_local(async move {
                let _ = clue::watch(&field).await;
                field.take();
            })));
            let (current, pid) = (Rc::clone(&self.at_spi), Rc::clone(&self.at_spi_pid));
            self.monitor.replace(Some(glib::spawn_future_local(async move {
                let _ = watch(&current, &pid).await;
                current.take();
                pid.take();
            })));
        }
    }

    pub fn deactivate(&self) {
        if let Some(monitor) = self.field_monitor.take() {
            monitor.abort();
        }
        self.field.take();
        self.clue.take();
        if let Some(monitor) = self.monitor.take() {
            monitor.abort();
        }
        self.target.take();
        self.app.take();
        self.at_spi.take();
        self.at_spi_pid.take();
    }

    pub fn capture(&self, window: &impl IsA<gtk::Window>, shortcut: bool) {
        self.clue.take();
        self.foreground_document.take();
        self.text.take();
        // The Demo's own document stands for the app in front.
        if let Some(demo) = crate::demo_window::current() {
            self.target.take();
            self.app.replace(demo.app());
            return;
        }
        let window = window.upcast_ref::<gtk::Window>();
        // GTK 4.14 (Ubuntu 24.04) can leave a hidden window marked active, so only a shown one counts.
        let focused = |window: &gtk::Window| window.is_visible() && window.is_active();
        if focused(window) {
            return;
        }
        if window
            .application()
            .is_some_and(|app| app.windows().iter().any(focused))
        {
            self.target.take();
            self.app.take();
            return;
        }
        let display = gtk::prelude::WidgetExt::display(window);
        let (target, pid, class) = match Compositor::current() {
            Compositor::X11 => connect_x11(&display)
                .and_then(|connection| {
                    // Only offer a paste if the server can identify the client
                    // owning the clipboard at key dispatch, even across sandboxes.
                    x11rb::connection::RequestConnection::extension_information(&connection, res::X11_EXTENSION_NAME)
                        .ok()??;
                    let target = current_x11(&connection)?;
                    Some((target, pid_x11(&connection, target)))
                })
                .filter(|(target, _)| {
                    window
                        .surface()
                        .and_downcast::<gdk4_x11::X11Surface>()
                        .is_none_or(|surface| *target != surface.xid() as u32)
                })
                .map_or((None, None, None), |(target, pid)| {
                    (Some(Target::X11(target)), pid, None)
                }),
            Compositor::Hyprland => crate::hyprland::active()
                .filter(|front| front.pid != Some(std::process::id()))
                .map_or((None, None, None), |front| {
                    (Some(Target::Hyprland(front.address)), front.pid, front.class)
                }),
            Compositor::Kwin if let Some(windows) = self.kwin.get().filter(|windows| windows.available()) => {
                windows.active().map_or((None, None, None), |front| {
                    (Some(Target::Kwin(front.id)), front.pid, front.class)
                })
            }
            Compositor::Gnome | Compositor::Kwin | Compositor::OtherWayland => {
                self.watch_at_spi();
                let target = self.at_spi.borrow().clone();
                let pid = target.is_some().then(|| self.at_spi_pid.get()).flatten();
                (target, pid, None)
            }
        };
        let app = pid
            .filter(|pid| *pid != std::process::id())
            .and_then(app_of)
            .or_else(|| {
                class.map(|id| App {
                    name: desktop_name(&id),
                    id,
                })
            });
        if let (Some(pid), Some(app), Some(Target::AtSpi(..) | Target::X11(_))) = (pid, app.as_ref(), &target)
            && app.id != MUTTER_X11_FRAMES
        {
            self.clue.replace(self.source(pid, &app.id).map(Box::new));
        }
        let app = match app {
            // AT-SPI can report Mutter's frame process for an XWayland window.
            Some(app) if matches!(target, Some(Target::AtSpi(..))) && app.id == MUTTER_X11_FRAMES => app_xwayland(),
            app => app,
        };
        // Only an editor for any kind of text is asked for its title, and only the kind stays.
        let editor = app.as_ref().is_some_and(|app| {
            edits_any_text(&AppId {
                system: System::Linux,
                id: app.id.clone(),
            })
        });
        if editor {
            let title = match (&target, pid) {
                (Some(Target::Hyprland(address)), _) => crate::hyprland::title(address),
                (Some(Target::X11(_)), Some(pid)) => connect_x11(&display).and_then(|found| title_x11(&found, Some(pid))),
                (Some(Target::AtSpi(sender, path)), Some(pid)) => {
                    if app_of(pid).is_some_and(|app| app.id == MUTTER_X11_FRAMES) {
                        RustConnection::connect(None).ok().and_then(|(found, _)| title_x11(&found, None))
                    } else {
                        accessible_title(sender, path, pid)
                    }
                }
                _ => None,
            };
            self.text.set(title.as_deref().and_then(text_in_title));
        }
        if shortcut
            && app.is_some()
            && let (Some(Target::AtSpi(sender, path)), Some(pid)) = (&target, pid)
        {
            self.foreground_document.replace(document_url(sender, path, pid));
        }
        self.app.replace(app);
        self.target.replace(target);
    }

    pub fn take_document(&self) -> Option<String> {
        self.foreground_document.take()
    }

    pub fn text(&self) -> Option<TextKind> {
        self.text.get()
    }

    /// The app this capture can name, if any.
    pub fn app(&self) -> Option<App> {
        self.app.borrow().clone()
    }

    pub(crate) fn x11_target(&self) -> Option<u32> {
        match *self.target.borrow() {
            Some(Target::X11(window)) => Some(window),
            _ => None,
        }
    }

    pub fn captured(&self) -> bool {
        self.target.borrow().is_some()
    }

    /// An editor can change documents without changing its window ID.
    /// Only a new summon from the destination can bind it again.
    pub fn forget_target(&self) {
        self.target.take();
    }

    pub fn handoff(&self) {
        self.at_spi.take();
        if let Some(windows) = self.kwin.get() {
            windows.handoff();
        }
    }

    fn still_active(&self, target: &Target) -> bool {
        match target {
            Target::Kwin(id) => self.kwin.get().is_some_and(|windows| windows.still_active(id)),
            Target::AtSpi(..) => self.at_spi.borrow().as_ref() == Some(target),
            Target::X11(_) | Target::Hyprland(_) => false,
        }
    }

    pub async fn paste(
        &self,
        display: &gdk::Display,
        written: &gdk::ContentProvider,
        keyboard: Option<&crate::portal::Keyboard>,
        until: Instant,
        keep_target: bool,
        still_hidden: impl Fn() -> bool,
    ) -> Paste {
        let Some(target) = self.target.take() else {
            return Paste::Refused(CopyReason::NoTarget);
        };
        if Instant::now() >= until {
            return Paste::Refused(CopyReason::PasteExpired);
        }
        let result = self
            .paste_to(&target, display, written, keyboard, until, &still_hidden)
            .await;
        // A pinned picker can cite again into the same window. Every paste still checks
        // that actual focus returned to this exact target before it sends any keys.
        if result == Paste::Sent && keep_target && still_hidden() && self.target.borrow().is_none() {
            self.target.replace(Some(target));
        }
        result
    }

    async fn paste_to(
        &self,
        target: &Target,
        display: &gdk::Display,
        written: &gdk::ContentProvider,
        keyboard: Option<&crate::portal::Keyboard>,
        until: Instant,
        still_hidden: impl Fn() -> bool,
    ) -> Paste {
        let clipboard = display.clipboard();
        // The last question before each key goes out.
        let still_ours = || {
            check_clipboard(written, clipboard.content().as_ref())?;
            if let Some(watched) = written.downcast_ref::<crate::taken::Watched>() {
                watched.sending();
            }
            Ok(())
        };
        match target {
            Target::X11(target) => {
                let Some(connection) = connect_x11(display) else {
                    return Paste::Refused(CopyReason::PasteUnavailable);
                };
                let Some(group) = display
                    .downcast_ref::<gdk4_x11::X11Display>()
                    .and_then(|display| display.default_group().downcast::<gdk4_x11::X11Surface>().ok())
                else {
                    return Paste::Refused(CopyReason::PasteUnavailable);
                };
                display.flush();
                // The window manager can move focus after GTK unmaps the picker.
                while still_hidden() && Instant::now() < until {
                    if current_x11(&connection) == Some(*target) {
                        if let Err(reason) = still_ours() {
                            return Paste::Refused(reason);
                        }
                        return paste_x11(&connection, *target, group.xid() as u32);
                    }
                    glib::timeout_future(std::time::Duration::from_millis(15)).await;
                }
                Paste::Refused(CopyReason::TargetChanged)
            }
            Target::AtSpi(..) | Target::Kwin(_) => {
                let Some(keyboard) = keyboard else {
                    return Paste::Refused(CopyReason::PasteUnavailable);
                };
                let until = until - crate::portal::KEYBOARD_WRITE_BUDGET;
                let focused = || still_hidden() && Instant::now() < until && self.still_active(target);
                while still_hidden() && Instant::now() < until {
                    if focused() {
                        return keyboard
                            .paste(|| {
                                if !focused() {
                                    return Err(CopyReason::TargetChanged);
                                }
                                still_ours()
                            })
                            .await;
                    }
                    glib::timeout_future(std::time::Duration::from_millis(15)).await;
                }
                Paste::Refused(CopyReason::TargetChanged)
            }
            Target::Hyprland(address) => {
                // Wait for the compositor to return focus after hiding. The
                // Hyprland dispatcher checks the same address again when it runs.
                while still_hidden() && Instant::now() < until {
                    if crate::hyprland::active().is_some_and(|front| front.address == *address) {
                        return crate::hyprland::paste_into(address, || {
                            if !still_hidden() || Instant::now() >= until {
                                return Err(CopyReason::TargetChanged);
                            }
                            still_ours()
                        })
                        .await;
                    }
                    glib::timeout_future(std::time::Duration::from_millis(15)).await;
                }
                Paste::Refused(CopyReason::TargetChanged)
            }
        }
    }
}

pub(crate) fn app_class(class: Option<&str>) -> Option<String> {
    class
        .filter(|class| !class.is_empty() && class.len() <= 255 && !class.chars().any(char::is_control))
        .map(str::to_owned)
}

impl Drop for Focus {
    fn drop(&mut self) {
        self.deactivate();
    }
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

fn app_xwayland() -> Option<App> {
    // Mutter owns the X11 frames. The root property identifies the active client window.
    let (connection, screen) = RustConnection::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let pid = pid_x11(&connection, active_client(&connection, root)?)?;
    if pid == std::process::id() {
        return None;
    }
    app_of(pid).filter(|app| app.id != MUTTER_X11_FRAMES)
}

fn active_client(connection: &RustConnection, root: u32) -> Option<u32> {
    let atom = connection
        .intern_atom(true, b"_NET_ACTIVE_WINDOW")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let reply = connection
        .get_property(false, root, atom, xproto::AtomEnum::WINDOW, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    active_x11_window(&reply)
}

/// The title of the active client window, when it belongs to `pid` or none is asked for.
fn title_x11(connection: &RustConnection, pid: Option<u32>) -> Option<String> {
    let window = connection
        .setup()
        .roots
        .iter()
        .find_map(|screen| active_client(connection, screen.root))?;
    if pid.is_some() && pid_x11(connection, window) != pid {
        return None;
    }
    let atom = connection.intern_atom(true, b"_NET_WM_NAME").ok()?.reply().ok()?.atom;
    let reply = connection
        .get_property(false, window, atom, xproto::AtomEnum::ANY, 0, 1024)
        .ok()?
        .reply()
        .ok()?;
    String::from_utf8(reply.value).ok()
}

fn active_x11_window(reply: &xproto::GetPropertyReply) -> Option<u32> {
    if reply.type_ != u32::from(xproto::AtomEnum::WINDOW) || reply.value_len != 1 || reply.bytes_after != 0 {
        return None;
    }
    reply.value32()?.next().filter(|window| *window != x11rb::NONE)
}

/// The process the X server says owns a window, local clients only.
fn pid_x11(connection: &RustConnection, window: u32) -> Option<u32> {
    x11rb::connection::RequestConnection::extension_information(connection, res::X11_EXTENSION_NAME).ok()??;
    let spec = res::ClientIdSpec {
        client: window,
        mask: res::ClientIdMask::LOCAL_CLIENT_PID,
    };
    let reply = connection.res_query_client_ids(&[spec]).ok()?.reply().ok()?;
    reply
        .ids
        .iter()
        .find(|id| id.spec.mask == res::ClientIdMask::LOCAL_CLIENT_PID)
        .and_then(|id| id.value.first().copied())
}

fn app_of(pid: u32) -> Option<App> {
    let process = std::path::PathBuf::from(format!("/proc/{pid}"));
    let flatpak = std::fs::read_to_string(process.join("root/.flatpak-info"))
        .ok()
        .and_then(|info| {
            info.lines()
                .find_map(|line| line.strip_prefix("name="))
                .map(str::to_owned)
        });
    let id = match flatpak {
        Some(id) => id,
        None => {
            let program = std::fs::read_link(process.join("exe")).ok()?;
            let arguments: Vec<String> = std::fs::read(process.join("cmdline"))
                .ok()
                .map(|line| {
                    line.split(|byte| *byte == 0)
                        .map(|argument| String::from_utf8_lossy(argument).into_owned())
                        .collect()
                })
                .unwrap_or_default();
            ibis_core::destination::linux_program(program.file_name()?.to_str()?, &arguments)?
        }
    };
    (!id.is_empty() && !id.chars().any(char::is_control)).then(|| App {
        name: desktop_name(&id),
        id,
    })
}

thread_local! {
    static NAMES: RefCell<HashMap<String, Option<String>>> = RefCell::default();
}

/// The name of the desktop entry whose ID or program is `id`.
pub fn desktop_name(id: &str) -> Option<String> {
    if let Some(known) = NAMES.with_borrow(|names| names.get(id).cloned()) {
        return known;
    }
    let program_is = |path: &str| std::path::Path::new(path).file_name().is_some_and(|name| name == id);
    let name = gtk::gio::AppInfo::all()
        .into_iter()
        .find(|app| {
            app.id().is_some_and(|desktop| {
                desktop
                    .strip_suffix(".desktop")
                    .unwrap_or(&desktop)
                    .eq_ignore_ascii_case(id)
            }) || app
                .executable()
                .is_some_and(|program| program_is(&program.to_string_lossy()))
                || app.commandline().is_some_and(|line| {
                    line.to_string_lossy()
                        .split_whitespace()
                        .filter(|word| !word.contains('='))
                        .take(2)
                        .any(program_is)
                })
        })
        .map(|app| app.name().to_string());
    NAMES.with_borrow_mut(|names| names.insert(id.to_owned(), name.clone()));
    name
}

// Check X resource ownership for both the clipboard owner and paste target.
// A Flatpak's process ID need not match the server's.
pub(crate) fn same_x11_client(
    connection: &RustConnection,
    group: u32,
    owner: u32,
) -> Result<bool, x11rb::errors::ReplyError> {
    let clients = connection.res_query_clients()?.reply()?;
    Ok(owner != x11rb::NONE
        && clients.clients.iter().any(|client| {
            let owns = |id: u32| id & !client.resource_mask == client.resource_base;
            owns(group) && owns(owner)
        }))
}

fn paste_x11(connection: &RustConnection, target: u32, group: u32) -> Paste {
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
            // A SelectionClear event can still be in GTK's queue. Check the
            // actual selection owner under the same server grab as the keys.
            let atom = connection.intern_atom(true, b"CLIPBOARD")?.reply()?.atom;
            let owner = connection.get_selection_owner(atom)?.reply()?.owner;
            if !same_x11_client(connection, group, owner)? {
                return Ok(Paste::Refused(CopyReason::ClipboardChanged));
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
        // A lost acknowledgement after V cannot turn a possible paste into
        // a refusal. The connection closes on return and releases the grab.
        let released = connection.ungrab_server().is_ok_and(|cookie| cookie.check().is_ok());
        if !released && matches!(paste, Ok(Paste::Sent | Paste::Partial)) {
            return Ok(Paste::Partial);
        }
        paste
    };
    run().unwrap_or(Paste::Refused(CopyReason::PasteUnavailable))
}

async fn accessibility_bus() -> Result<Connection, Box<dyn std::error::Error>> {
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
    Ok(bus)
}

async fn sender_pid(bus: &Connection, sender: &str) -> Option<u32> {
    bus.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "GetConnectionUnixProcessID",
        &(sender,),
    )
    .await
    .ok()?
    .body()
    .deserialize()
    .ok()
}

/// Only ask the captured AT-SPI window itself, before the picker takes
/// focus. No window enumeration, accessible names or text. Most windows
/// don't implement Document and fall back to the file chooser.
/// The title of the window that sent its activation, from its own process.
fn accessible_title(sender: &str, path: &str, pid: u32) -> Option<String> {
    ask_accessible(async {
        let bus = accessibility_bus().await.ok()?;
        if sender_pid(&bus, sender).await? != pid {
            return None;
        }
        let reply = bus
            .call_method(
                Some(sender),
                path,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &("org.a11y.atspi.Accessible", "Name"),
            )
            .await
            .ok()?;
        let name: zbus::zvariant::OwnedValue = reply.body().deserialize().ok()?;
        String::try_from(name).ok()
    })
}

fn document_url(sender: &str, path: &str, pid: u32) -> Option<String> {
    ask_accessible(async {
        let bus = accessibility_bus().await.ok()?;
        if sender_pid(&bus, sender).await? != pid {
            return None;
        }
        let url: String = bus
            .call_method(
                Some(sender),
                path,
                Some("org.a11y.atspi.Document"),
                "GetAttributeValue",
                &("DocURL",),
            )
            .await
            .ok()?
            .body()
            .deserialize()
            .ok()?;
        if !url.starts_with("file:///") {
            return None;
        }
        let state: Vec<u32> = bus
            .call_method(Some(sender), path, Some("org.a11y.atspi.Accessible"), "GetState", &())
            .await
            .ok()?
            .body()
            .deserialize()
            .ok()?;
        const ACTIVE: u32 = 1 << 1;
        (state.first()? & ACTIVE != 0).then_some(url)
    })
}

/// One short read before the picker shows. An app that answers late says nothing.
fn ask_accessible(read: impl Future<Output = Option<String>>) -> Option<String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .ok()?;
    runtime.block_on(async {
        tokio::time::timeout(std::time::Duration::from_millis(40), read)
            .await
            .ok()
            .flatten()
    })
}

async fn watch(current: &RefCell<Option<Target>>, pid: &Cell<Option<u32>>) -> Result<(), Box<dyn std::error::Error>> {
    let bus = accessibility_bus().await?;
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
        let target = Target::AtSpi(sender.to_string(), path.to_string());
        match member.as_str() {
            "Activate" => {
                // The bus knows which process sent the event; a sandboxed
                // app's proxy names no app.
                let process = sender_pid(&bus, sender.as_str()).await;
                current.replace(Some(target));
                pid.set(process);
            }
            "Deactivate" | "Destroy" if current.borrow().as_ref() == Some(&target) => {
                current.take();
                pid.take();
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_x11_window_requires_a_single_window_id() {
        let mut reply = xproto::GetPropertyReply {
            format: 32,
            sequence: 0,
            length: 1,
            type_: xproto::AtomEnum::WINDOW.into(),
            bytes_after: 0,
            value_len: 1,
            value: 42u32.to_ne_bytes().to_vec(),
        };
        assert_eq!(active_x11_window(&reply), Some(42));

        reply.bytes_after = 4;
        assert_eq!(active_x11_window(&reply), None);
        reply.bytes_after = 0;
        reply.type_ = xproto::AtomEnum::CARDINAL.into();
        assert_eq!(active_x11_window(&reply), None);
        reply.type_ = xproto::AtomEnum::WINDOW.into();
        reply.format = 8;
        assert_eq!(active_x11_window(&reply), None);
        reply.format = 32;
        reply.value = x11rb::NONE.to_ne_bytes().to_vec();
        assert_eq!(active_x11_window(&reply), None);
    }
}

//! A session-only Plasma 6 script. KWin reads the file once, then reports
//! focus to this instance of Ibis. Nothing is installed or enabled in KWin.
use gtk::{gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    fs::OpenOptions,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    rc::Rc,
    time::Duration,
};
use tokio::sync::oneshot;

const SCRIPTING: &str = "org.kde.kwin.Scripting";
const PATH: &str = "/org/ibiscite/Ibis/Focus";
const INTERFACE: &str = "org.ibiscite.Ibis.Focus";
const TIMEOUT_MS: i32 = 500;

fn script(destination: &str) -> String {
    // Use strings for the QUuid and PID too, so the D-Bus signature is
    // independent of how Qt converts JS numbers and null windows.
    format!(
        r#"function report() {{
    const w = workspace.activeWindow;
    callDBus("{destination}", "{PATH}", "{INTERFACE}", "Activated",
             w ? String(w.internalId) : "", w ? String(w.pid) : "", w ? String(w.resourceClass) : "");
}}
workspace.windowActivated.connect(report);
report();
"#
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: String,
    pub pid: Option<u32>,
    pub class: Option<String>,
}

impl Window {
    fn parse(parameters: &glib::Variant) -> Option<Self> {
        let (id, pid, class) = parameters.get::<(String, String, String)>()?;
        let id = id.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or(&id);
        if !glib::uuid_string_is_valid(id) || id == "00000000-0000-0000-0000-000000000000" {
            return None;
        }
        let class = crate::desktop_focus::app_class(Some(&class));
        Some(Self {
            id: id.to_owned(),
            pid: pid.parse().ok().filter(|pid| *pid != 0),
            class,
        })
    }
}

#[derive(Default)]
pub struct Windows {
    active: RefCell<Option<Window>>,
    lost: Cell<bool>,
}

impl Windows {
    pub fn available(&self) -> bool {
        !self.lost.get()
    }

    pub fn active(&self) -> Option<Window> {
        self.active
            .borrow()
            .clone()
            .filter(|window| self.available() && window.pid != Some(std::process::id()))
    }

    pub fn handoff(&self) {
        // Only a new activation after hiding the picker can confirm the target.
        self.active.take();
    }

    pub fn still_active(&self, id: &str) -> bool {
        self.available() && self.active.borrow().as_ref().is_some_and(|window| window.id == id)
    }
}

/// Keep cleanup paired with loading, including a failed run or missing first report.
struct Script {
    bus: gio::DBusConnection,
    owner: String,
    name: String,
    registration: Option<gio::RegistrationId>,
}

impl Drop for Script {
    fn drop(&mut self) {
        // Shutdown is the last turn of the main loop. Address the original
        // owner, even if another compositor has since taken its bus name.
        let _ = self.bus.call_sync(
            Some(&self.owner),
            "/Scripting",
            SCRIPTING,
            "unloadScript",
            Some(&(&self.name,).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            TIMEOUT_MS,
            gio::Cancellable::NONE,
        );
        if let Some(registration) = self.registration.take() {
            let _ = self.bus.unregister_object(registration);
        }
    }
}

impl Script {
    async fn run(&self, file: &str) -> Option<()> {
        let result = self
            .bus
            .call_future(
                Some(&self.owner),
                "/Scripting",
                SCRIPTING,
                "loadScript",
                Some(&(file, &self.name).to_variant()),
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                TIMEOUT_MS,
            )
            .await
            .ok()?;
        let (id,) = result.get::<(i32,)>()?;
        if id < 0 {
            return None;
        }
        self.bus
            .call_future(
                Some(&self.owner),
                &format!("/Scripting/Script{id}"),
                "org.kde.kwin.Script",
                "run",
                None,
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                TIMEOUT_MS,
            )
            .await
            .ok()?;
        Some(())
    }
}

/// Wait for the initial report before the first picker takes focus. A missing
/// scripting interface or callback leaves AT-SPI as the source of window IDs.
pub async fn watch(app: &adw::Application) -> Option<Rc<Windows>> {
    let bus = app.dbus_connection()?;
    let owner = crate::compositor::owner(&bus, "org.kde.KWin")?;
    let destination = bus.unique_name()?;
    let windows = Rc::new(Windows::default());
    let node = gio::DBusNodeInfo::for_xml(&format!(
        r#"<node><interface name="{INTERFACE}">
        <method name="Activated"><arg type="s" direction="in"/><arg type="s" direction="in"/>
        <arg type="s" direction="in"/></method></interface></node>"#
    ))
    .ok()?;
    let (send, first) = oneshot::channel();
    let send = Cell::new(Some(send));
    let current = Rc::clone(&windows);
    let expected = owner.clone();
    let registration = bus
        .register_object(PATH, &node.lookup_interface(INTERFACE)?)
        .method_call(move |_, sender, _, _, _, parameters, invocation| {
            if sender != Some(&expected) {
                let error = "org.freedesktop.DBus.Error.AccessDenied";
                invocation.return_dbus_error(error, error);
                return;
            }
            let front = Window::parse(&parameters);
            let valid = front.is_some() || parameters == ("", "", "").to_variant();
            if !valid {
                current.lost.set(true);
            }
            current.active.replace(front);
            if let Some(send) = send.take() {
                let _ = send.send(valid);
            }
            invocation.return_value(None);
        })
        .build()
        .ok()?;
    let name = format!("ibis-focus-{}", glib::uuid_string_random());
    let monitor = Script {
        bus,
        owner,
        name,
        registration: Some(registration),
    };
    let file = glib::user_runtime_dir().join(format!("{}.js", monitor.name));
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)
        .ok()?;
    let started = async {
        output.write_all(script(&destination).as_bytes()).ok()?;
        monitor.run(file.to_str()?).await?;
        glib::future_with_timeout(Duration::from_millis(500), first)
            .await
            .ok()?
            .ok()?
            .then_some(())
    }
    .await;
    let _ = std::fs::remove_file(file);
    started?;

    let current = Rc::clone(&windows);
    let watcher = gio::bus_watch_name_on_connection(
        &monitor.bus,
        &monitor.owner,
        gio::BusNameWatcherFlags::NONE,
        |_, _, _| {},
        move |_, _| {
            current.lost.set(true);
            current.active.take();
        },
    );
    let cleanup = Cell::new(Some((monitor, watcher)));
    app.connect_shutdown(move |_| {
        if let Some((_monitor, watcher)) = cleanup.take() {
            gio::bus_unwatch_name(watcher);
        }
    });
    Some(windows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = "c44ea44d-09c1-4b28-81a6-362580f83b7a";
    const SECOND: &str = "4316fb1b-aa47-492f-95f2-5b662a0ac650";

    #[test]
    fn script_reports_now_and_on_activation_to_this_instance_only() {
        let js = script(":1.123");
        assert!(
            js.contains(r#"callDBus(":1.123", "/org/ibiscite/Ibis/Focus", "org.ibiscite.Ibis.Focus", "Activated""#)
        );
        assert!(js.contains("workspace.activeWindow"));
        assert!(js.contains("workspace.windowActivated.connect(report);\nreport();"));
        for field in ["internalId", "pid", "resourceClass"] {
            assert!(js.contains(&format!("String(w.{field})")));
        }
        assert!(!js.contains("caption"));
    }

    #[test]
    fn parses_qt_uuids_and_empty_or_malformed_reports() {
        let message = (format!("{{{FIRST}}}"), "4242", "invented-editor").to_variant();
        assert_eq!(
            Window::parse(&message),
            Some(Window {
                id: FIRST.into(),
                pid: Some(4242),
                class: Some("invented-editor".into()),
            })
        );
        for id in [
            "",
            "undefined",
            "[object Object]",
            "00000000-0000-0000-0000-000000000000",
        ] {
            assert_eq!(Window::parse(&(id, "4242", "invented-editor").to_variant()), None);
        }
        assert_eq!(Window::parse(&("", "", "").to_variant()), None);
        assert_eq!(Window::parse(&(FIRST, 42, "").to_variant()), None);
        let window = Window::parse(&(FIRST, "-1", "bad\nclass").to_variant()).unwrap();
        assert_eq!((window.pid, window.class), (None, None));
    }

    #[test]
    fn paste_needs_a_fresh_activation_of_the_same_window_even_with_the_same_pid() {
        let windows = Windows::default();
        let activate = |id: &str| {
            windows
                .active
                .replace(Window::parse(&(id, "4242", "invented-editor").to_variant()))
        };
        activate(FIRST);
        windows.handoff();
        assert!(!windows.still_active(FIRST));
        activate(SECOND);
        assert!(!windows.still_active(FIRST));
        activate(FIRST);
        assert!(windows.still_active(FIRST));
        windows.lost.set(true);
        assert!(!windows.still_active(FIRST));
    }
}

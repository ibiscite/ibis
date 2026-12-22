//! Run the desktop's shortcut session off the GTK main context and label it on arrival.
use gtk::{gdk, gio, glib::translate::IntoGlib, prelude::*};
use ibis_native::shortcut_portal::{Configure, Event, Failure, Portal};
use std::cell::Cell;
use std::{io, sync::Mutex, thread};
use tokio::{
    runtime,
    sync::{mpsc, oneshot},
};

pub enum Parent {
    Wayland(gdk4_wayland::WaylandToplevel, String),
    X11(gdk4_x11::X11Surface),
}

impl Parent {
    pub async fn export(surface: gdk::Surface) -> Option<Self> {
        if let Ok(surface) = surface.clone().downcast::<gdk4_x11::X11Surface>() {
            return Some(Self::X11(surface));
        }
        let surface = surface.downcast::<gdk4_wayland::WaylandToplevel>().ok()?;
        let (sender, receiver) = oneshot::channel();
        let sender = Cell::new(Some(sender));
        if !surface.export_handle(move |surface, handle| {
            if let (Some(sender), Ok(handle)) = (sender.take(), handle)
                && sender.send(handle.to_owned()).is_err()
            {
                surface.drop_exported_handle(handle);
            }
        }) {
            return None;
        }
        Some(Self::Wayland(surface, receiver.await.ok()?))
    }

    pub fn identifier(&self) -> String {
        match self {
            Self::Wayland(_, handle) => format!("wayland:{handle}"),
            Self::X11(surface) => format!("x11:{:x}", surface.xid()),
        }
    }
}

impl Drop for Parent {
    fn drop(&mut self) {
        if let Self::Wayland(surface, handle) = self
            && !surface.is_destroyed()
        {
            surface.drop_exported_handle(handle);
        }
    }
}

// The app has one shortcut session. ConfigureShortcuts must use that
// session's connection, and its timeouts run on the portal thread.
static CONFIGURE: Mutex<Option<(runtime::Handle, Configure)>> = Mutex::new(None);

pub async fn change(surface: Option<gdk::Surface>) -> bool {
    let session = CONFIGURE.lock().ok().and_then(|session| session.clone());
    if let Some((runtime, configure)) = session {
        let parent = match surface {
            Some(surface) => Parent::export(surface).await,
            None => None,
        };
        let id = parent.as_ref().map_or_else(String::new, Parent::identifier);
        if matches!(
            runtime.spawn(async move { configure.open(&id).await }).await,
            Ok(Ok(()))
        ) {
            return true;
        }
    }
    gio::Subprocess::newv(
        &["systemsettings".as_ref(), "kcm_keys".as_ref()],
        gio::SubprocessFlags::NONE,
    )
    .is_ok()
}

pub struct Updates(mpsc::UnboundedReceiver<Result<Event, Failure>>);

impl Updates {
    pub async fn recv(&mut self) -> Option<Result<Event, Failure>> {
        // The receiver runs on the GTK main context, where accelerator labels are available.
        match self.0.recv().await? {
            Ok(Event::Trigger(Some(label))) => Some(Ok(Event::Trigger(Some(display_label(label))))),
            update => Some(update),
        }
    }
}

fn display_label(label: String) -> String {
    // GNOME can wrap its accelerator in a translated instruction. Ibis already
    // supplies the surrounding sentence, so use the one GTK chord it contains.
    let mut accelerators = label
        .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '<' | '>' | '_' | '-')))
        .filter(|token| token.starts_with('<'))
        .filter_map(gtk::accelerator_parse)
        .filter(|(key, _)| key.into_glib() != 0);
    match (accelerators.next(), accelerators.next()) {
        (Some((key, modifiers)), None) => gtk::accelerator_get_label(key, modifiers).into(),
        _ => label,
    }
}

pub fn start(app_id: &'static str, parent: &Parent) -> io::Result<Updates> {
    let parent = parent.identifier();
    let description = crate::word("app-tray-open");
    let (send, receive) = mpsc::unbounded_channel();
    thread::Builder::new()
        .name("ibis-shortcut-portal".into())
        .spawn(move || {
            let result =
                runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                    .map_err(|_| Failure::Unavailable)
                    .and_then(|runtime| {
                        runtime.block_on(async {
                            let portal = Portal::connect(Some(app_id)).await?;
                            let configure = portal.configure();
                            if configure.supported()
                                && let Ok(mut session) = CONFIGURE.lock()
                            {
                                *session = Some((runtime.handle().clone(), configure));
                            }
                            // Dropping the GTK listener releases the session even
                            // while the desktop is waiting for consent.
                            let run = portal.run(&parent, &description, |event| {
                                let _ = send.send(Ok(event));
                            });
                            let result =
                                match futures_util::future::select(std::pin::pin!(run), std::pin::pin!(send.closed()))
                                    .await
                                {
                                    futures_util::future::Either::Left((result, _)) => result,
                                    futures_util::future::Either::Right(_) => Ok(()),
                                };
                            if let Ok(mut session) = CONFIGURE.lock() {
                                session.take();
                            }
                            result
                        })
                    });
            if let Err(failure) = result {
                let _ = send.send(Err(failure));
            }
        })?;
    Ok(Updates(receive))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plasma_labels_are_literal() {
        assert_eq!(display_label("Meta+Shift+Y".into()), "Meta+Shift+Y");
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display and LC_ALL=C.UTF-8"]
    fn formats_gtk_syntax_and_preserves_desktop_labels() {
        let modifiers = gdk::ModifierType::SHIFT_MASK | gdk::ModifierType::CONTROL_MASK;
        let expected = gtk::accelerator_get_label(gdk::Key::y, modifiers);
        for syntax in [
            "<Shift><Control>y",
            "Press <Shift><Control>y",
            "اضغط على <Shift><Control>y",
            "Drücken Sie »<Shift><Control>y«",
            "<Shift><Control>yを押す",
        ] {
            assert_eq!(display_label(syntax.into()), expected);
        }
        assert_eq!(display_label("<Control>plus".into()), "Ctrl++");
        assert_eq!(display_label("<Alt>Tab".into()), "Alt+Tab");
        for literal in [
            "Strg+Umschalt+Y",
            "F12",
            "<Control>",
            "<Control>unknown_key",
            "Press <Control>a or <Control>b",
        ] {
            assert_eq!(display_label(literal.into()), literal);
        }
    }

    #[gtk::test]
    #[ignore = "requires a disposable X11 display"]
    fn exports_the_visible_x11_parent() {
        let window = gtk::Window::new();
        window.present();
        let surface = window.surface().unwrap();
        let xid = surface.clone().downcast::<gdk4_x11::X11Surface>().unwrap().xid();
        let parent = gtk::glib::MainContext::default()
            .block_on(Parent::export(surface))
            .unwrap();
        assert_ne!(xid, 0);
        assert_eq!(parent.identifier(), format!("x11:{xid:x}"));
        window.close();
    }
}

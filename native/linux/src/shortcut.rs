//! Run the desktop's shortcut session off the GTK main context and label it on arrival.
use gtk::{gdk, glib::translate::IntoGlib, prelude::*};
use ibis_native::shortcut_portal::{Event, Failure, Portal};
use std::{io, thread};
use tokio::{runtime, sync::mpsc};

pub fn is_wayland() -> bool {
    gdk::Display::default().is_some_and(|display| display.type_().name() == "GdkWaylandDisplay")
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

pub fn start(app_id: Option<String>) -> io::Result<Updates> {
    let (send, receive) = mpsc::unbounded_channel();
    thread::Builder::new()
        .name("ibis-shortcut-portal".into())
        .spawn(move || {
            let result = runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .map_err(|_| Failure::Unavailable)
                .and_then(|runtime| {
                    runtime.block_on(async {
                        Portal::connect(app_id.as_deref())
                            .await?
                            .run(|event| {
                                let _ = send.send(Ok(event));
                            })
                            .await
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
    #[ignore = "requires a disposable GTK display and LC_ALL=C.UTF-8"]
    fn formats_gtk_syntax_and_preserves_desktop_labels() {
        gtk::init().expect("GTK test display");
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
            "Meta+Shift+Y",
            "Strg+Umschalt+Y",
            "F12",
            "<Control>",
            "<Control>unknown_key",
            "Press <Control>a or <Control>b",
        ] {
            assert_eq!(display_label(literal.into()), literal);
        }
    }
}

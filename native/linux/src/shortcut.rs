//! Run the desktop's shortcut session away from the GTK main context.
use gtk::{gdk, prelude::*};
use ibis_native::shortcut_portal::{Event, Failure, Portal};
use std::{io, thread};
use tokio::{runtime, sync::mpsc};

pub fn is_wayland() -> bool {
    gdk::Display::default().is_some_and(|display| display.type_().name() == "GdkWaylandDisplay")
}

type Updates = mpsc::UnboundedReceiver<Result<Event, Failure>>;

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
    Ok(receive)
}

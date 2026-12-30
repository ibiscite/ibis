//! Wayland doesn't say who reads the clipboard. Ibis hands out the citation
//! itself, so it can see that something took it after Ctrl+V. X11 can say more:
//! see `give_back`.
use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};
use std::{
    cell::{Cell, OnceCell},
    future::Future,
    pin::Pin,
    time::{Duration, Instant},
};

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Watched {
        pub content: OnceCell<gdk::ContentProvider>,
        pub sent: Cell<bool>,
        pub taken: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Watched {
        const NAME: &'static str = "IbisWatchedContent";
        type Type = super::Watched;
        type ParentType = gdk::ContentProvider;
    }

    impl ObjectImpl for Watched {}

    impl Watched {
        fn content(&self) -> &gdk::ContentProvider {
            self.content.get().expect("made with its content")
        }
    }

    impl ContentProviderImpl for Watched {
        fn formats(&self) -> gdk::ContentFormats {
            self.content().formats()
        }

        fn storable_formats(&self) -> gdk::ContentFormats {
            self.content().storable_formats()
        }

        fn write_mime_type_future(
            &self,
            mime_type: &str,
            stream: &gio::OutputStream,
            io_priority: glib::Priority,
        ) -> Pin<Box<dyn Future<Output = Result<(), glib::Error>> + 'static>> {
            let (this, sent) = (self.obj().clone(), self.sent.get());
            let write = self.content().write_mime_type_future(mime_type, stream, io_priority);
            Box::pin(async move {
                write.await?;
                // A clipboard manager that began before Ctrl+V proves nothing.
                if sent {
                    this.imp().taken.set(true);
                }
                Ok(())
            })
        }

        // GDK asks for plain text this way, and writes it itself.
        fn value(&self, type_: glib::Type) -> Result<glib::Value, glib::Error> {
            let value = self.content().value(type_)?;
            if self.sent.get() {
                self.taken.set(true);
            }
            Ok(value)
        }
    }
}

glib::wrapper! {
    pub struct Watched(ObjectSubclass<imp::Watched>) @extends gdk::ContentProvider;
}

impl Watched {
    pub fn new(content: gdk::ContentProvider) -> Self {
        let watched: Self = glib::Object::new();
        watched.imp().content.set(content).expect("a new object is empty");
        watched
    }

    /// The paste keys go out now. Only what is read from here on counts.
    pub fn sending(&self) {
        self.imp().sent.set(true);
    }

    /// Waits for an app to take the citation, as long as the clipboard is still ours.
    pub async fn taken(&self, current: impl Fn() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(1);
        while current() && Instant::now() < until {
            if self.imp().taken.get() {
                return true;
            }
            glib::timeout_future(Duration::from_millis(8)).await;
        }
        self.imp().taken.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_reader_after_the_keys_counts() {
        glib::MainContext::new()
            .with_thread_default(|| {
                let context = glib::MainContext::ref_thread_default();
                let html = glib::Bytes::from_static(b"<i>Tide</i>");
                let watched = Watched::new(gdk::ContentProvider::new_union(&[
                    gdk::ContentProvider::for_value(&"Tide".to_value()),
                    gdk::ContentProvider::for_bytes("text/html", &html),
                ]));
                assert!(watched.formats().contain_mime_type("text/html"));
                assert!(watched.formats().contains_type(glib::Type::STRING));
                let read = || {
                    let out = gio::MemoryOutputStream::new_resizable();
                    // Straight to our own part: the binding would wait for the app's main loop.
                    let write = ContentProviderImpl::write_mime_type_future(
                        watched.imp(),
                        "text/html",
                        out.upcast_ref(),
                        glib::Priority::DEFAULT,
                    );
                    context.block_on(write).unwrap();
                    out.close(gio::Cancellable::NONE).unwrap();
                    assert_eq!(out.steal_as_bytes(), html);
                };
                read();
                assert_eq!(
                    watched.value(glib::Type::STRING).unwrap().get::<String>().unwrap(),
                    "Tide"
                );
                assert!(!context.block_on(watched.taken(|| false)), "read before the keys");
                watched.sending();
                assert!(!context.block_on(watched.taken(|| false)), "nobody read it yet");
                read();
                assert!(context.block_on(watched.taken(|| true)));
            })
            .unwrap();
    }
}

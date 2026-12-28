//! Sending Ctrl+V is not proof that anyone requested the citation.
//! GDK buffers the write and may swallow an X error on close. Require the
//! destination to acknowledge the selection property on its own X client.
use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};
use std::{
    cell::{Cell, OnceCell, RefCell},
    future::Future,
    pin::Pin,
    time::Duration,
};

use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xproto::{AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, Property},
    },
    rust_connection::RustConnection,
};

struct Reader {
    x: RustConnection,
    leader: u32,
    written: Option<u32>,
    deleted: bool,
}

impl Reader {
    // GTK asks for the selection on its client leader. Watch only that
    // window, after buffering the citation and before GDK closes the stream.
    // This observes property events, never the contents of another window.
    fn watch(target: u32) -> Option<Self> {
        let x = super::connect(&gdk::Display::default()?)?;
        let atom = x.intern_atom(true, b"WM_CLIENT_LEADER").ok()?.reply().ok()?.atom;
        // GTK often gives keyboard focus to a child of its toplevel.
        let leader_of = |window| {
            let reply = x
                .get_property(false, window, atom, AtomEnum::WINDOW, 0, 1)
                .ok()?
                .reply()
                .ok()?;
            crate::desktop_focus::active_x11_window(&reply)
        };
        let leader = leader_of(target).or_else(|| leader_of(x.query_tree(target).ok()?.reply().ok()?.parent))?;
        if !crate::desktop_focus::same_x11_client(&x, target, leader).ok()? {
            return None;
        }
        x.change_window_attributes(
            leader,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .ok()?
        .check()
        .ok()?;
        Some(Self {
            x,
            leader,
            written: None,
            deleted: false,
        })
    }

    // Require a write near stream close and a matching delete by the
    // restoration deadline. Refuse ambiguous traffic and vanished windows.
    fn observe(&mut self) -> Option<()> {
        self.x.get_window_attributes(self.leader).ok()?.reply().ok()?;
        for _ in 0..32 {
            let e = match self.x.poll_for_event().ok()? {
                Some(Event::PropertyNotify(e)) => e,
                Some(_) => return None,
                None => return self.written.map(|_| ()),
            };
            if e.window != self.leader || e.response_type & 0x80 != 0 {
                return None;
            }
            if !self
                .x
                .get_atom_name(e.atom)
                .ok()?
                .reply()
                .ok()?
                .name
                .starts_with(b"GDK_SELECTION_")
            {
                continue;
            }
            match e.state {
                Property::NEW_VALUE if self.written.is_none() => self.written = Some(e.atom),
                Property::DELETE if self.written == Some(e.atom) && !self.deleted => self.deleted = true,
                // A prior format query can finish after our watch begins.
                // Only a delete of the observed write acknowledges this transfer.
                Property::DELETE if self.written != Some(e.atom) => (),
                _ => return None,
            }
        }
        None
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Transfer {
        pub data: OnceCell<gdk::ContentProvider>,
        pub target: Cell<Option<u32>>,
        pub pending: Cell<bool>,
        pub(super) reader: RefCell<Option<Reader>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Transfer {
        const NAME: &'static str = "IbisPasteTransfer";
        type Type = super::Transfer;
        type ParentType = gdk::ContentProvider;
    }

    impl ObjectImpl for Transfer {}

    impl gdk::subclass::prelude::ContentProviderImpl for Transfer {
        fn formats(&self) -> gdk::ContentFormats {
            self.data.get().unwrap().formats()
        }

        fn write_mime_type_future(
            &self,
            mime: &str,
            stream: &gio::OutputStream,
            priority: glib::Priority,
        ) -> Pin<Box<dyn Future<Output = Result<(), glib::Error>> + 'static>> {
            let write = self.data.get().unwrap().write_mime_type_future(mime, stream, priority);
            let receipt = self
                .target
                .take()
                .map(|target| (target, self.obj().clone(), stream.clone()));
            self.pending.set(receipt.is_some());
            self.reader.take();
            Box::pin(async move {
                write.await?;
                if let Some((target, receipt, stream)) = receipt
                    && receipt.imp().pending.get()
                    && let Some(mut reader) = Reader::watch(target)
                {
                    // GDK closes the stream asynchronously after our future
                    // returns. Allow a brief window to see its property write.
                    glib::timeout_add_local_once(Duration::from_millis(20), move || {
                        if receipt.imp().pending.replace(false) && stream.is_closed() && reader.observe().is_some() {
                            receipt.imp().reader.replace(Some(reader));
                        }
                    });
                }
                Ok(())
            })
        }

        fn value(&self, ty: glib::Type) -> Result<glib::Value, glib::Error> {
            self.data.get().unwrap().value(ty)
        }
    }
}

glib::wrapper! {
    pub struct Transfer(ObjectSubclass<imp::Transfer>) @extends gdk::ContentProvider;
}

impl Transfer {
    pub(super) fn track(&self, citation: &gdk::ContentProvider, text: &str) -> gdk::ContentProvider {
        // Supply the bytes directly so even a plain paste goes through the
        // observed stream, rather than GDK's implicit GValue serialization.
        let bytes = glib::Bytes::from(text.as_bytes());
        self.imp()
            .data
            .set(gdk::ContentProvider::new_union(&[
                gdk::ContentProvider::for_bytes("text/plain;charset=utf-8", &bytes),
                gdk::ContentProvider::for_bytes("text/plain", &bytes),
                citation.clone(),
            ]))
            .unwrap();
        self.clone().upcast()
    }

    pub(super) fn arm(&self, target: u32) {
        self.imp().target.set(Some(target));
    }

    pub(super) fn completed(&self) -> bool {
        self.imp().target.take();
        self.imp().pending.set(false);
        self.imp()
            .reader
            .take()
            .is_some_and(|mut reader| reader.observe().is_some() && reader.deleted)
    }
}

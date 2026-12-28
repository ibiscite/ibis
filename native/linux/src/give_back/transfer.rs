//! Sending Ctrl+V is not proof that anyone requested the citation.
//! Observe successful data writes, never requests for the list of formats.
use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};
use std::{
    cell::{Cell, OnceCell},
    future::Future,
    pin::Pin,
};

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Transfer {
        pub data: OnceCell<gdk::ContentProvider>,
        pub armed: Cell<bool>,
        pub completed: Cell<bool>,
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
            let receipt = self.armed.get().then(|| self.obj().clone());
            Box::pin(async move {
                write.await?;
                if let Some(receipt) = receipt {
                    receipt.imp().completed.set(true);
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

    pub(super) fn arm(&self) {
        self.imp().armed.set(true);
    }

    pub(super) fn completed(&self) -> bool {
        self.imp().completed.get()
    }
}

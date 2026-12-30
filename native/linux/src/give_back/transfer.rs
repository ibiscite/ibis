//! A paste needs a data request from the destination X client and its
//! acknowledgement of the exact reply. A format query or a read by a
//! clipboard manager cannot supply either half of the receipt.
use gdk4_x11::X11Display;
use gtk::{gdk, prelude::*};
use ibis_selection_request::Request;
use std::sync::{Arc, Mutex};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xproto::{ChangeWindowAttributesAux, ConnectionExt as _, EventMask, Property},
    },
    rust_connection::RustConnection,
};

#[derive(Clone, Copy)]
enum Receipt {
    Waiting,
    Reading(Request),
    /// Acknowledged, and its property is in use for something else since.
    Read,
    Refused,
}

struct Watch {
    x: RustConnection,
    destination: u32,
    receipt: Receipt,
    progress: Progress,
    plain: bool,
}

#[derive(Default)]
struct Progress {
    written: bool,
    deleted: bool,
}

impl Watch {
    // This runs before GDK handles the SelectionRequest. Subscribe before
    // it can write the property, without ever reading the property contents.
    fn requested(&mut self, request: Request) -> Option<()> {
        if let Receipt::Reading(first) = self.receipt
            && request.requestor == first.requestor
            && request.property == first.property
        {
            // Chromium asks for the formats again with the property the text
            // came in. The text has arrived if it took that out before. It may
            // read more, so the earlier clipboard doesn't come back.
            self.plain = false;
            self.receipt = self.completed().filter(|done| *done).map(|_| Receipt::Read)?;
            return Some(());
        }
        if matches!(self.receipt, Receipt::Refused | Receipt::Read) {
            return Some(());
        }
        let mime = self.x.get_atom_name(request.target).ok()?.reply().ok()?.name;
        if matches!(mime.as_slice(), b"TARGETS" | b"TIMESTAMP" | b"SAVE_TARGETS") {
            return Some(());
        }
        if !crate::desktop_focus::same_x11_client(&self.x, self.destination, request.requestor).ok()? {
            // An unrelated read cannot release this paste or allow restoration.
            self.plain = false;
            return Some(());
        }
        match mime.as_slice() {
            b"UTF8_STRING" | b"text/plain;charset=utf-8" | b"text/plain" => (),
            b"text/html" | b"text/rtf" | b"application/rtf" => self.plain = false,
            _ => return None,
        }
        if request.property == x11rb::NONE || !matches!(self.receipt, Receipt::Waiting) {
            return None;
        }
        self.x
            .change_window_attributes(
                request.requestor,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )
            .ok()?
            .check()
            .ok()?;
        self.receipt = Receipt::Reading(request);
        Some(())
    }

    fn completed(&mut self) -> Option<bool> {
        let request = match self.receipt {
            Receipt::Reading(request) => request,
            Receipt::Read => return Some(true),
            Receipt::Waiting | Receipt::Refused => return None,
        };
        // Drain through a round trip and reject a vanished requestor.
        self.x.get_window_attributes(request.requestor).ok()?.reply().ok()?;
        let done = acknowledged(request, &mut self.progress, || self.x.poll_for_event().ok());
        if done.is_none() {
            self.receipt = Receipt::Refused;
        }
        done
    }
}

fn acknowledged(
    request: Request,
    progress: &mut Progress,
    mut poll: impl FnMut() -> Option<Option<Event>>,
) -> Option<bool> {
    for _ in 0..32 {
        let e = match poll()? {
            Some(Event::PropertyNotify(e)) => e,
            Some(_) => return None,
            None => return Some(progress.deleted),
        };
        if e.window != request.requestor || e.response_type & 0x80 != 0 {
            return None;
        }
        if e.atom != request.property {
            continue;
        }
        match e.state {
            Property::NEW_VALUE if !progress.written => progress.written = true,
            Property::DELETE if progress.written && !progress.deleted => progress.deleted = true,
            _ => return None,
        }
    }
    None
}

pub(super) struct Transfer {
    _subscription: ibis_selection_request::Subscription,
    watch: Arc<Mutex<Watch>>,
}

impl Transfer {
    pub(super) fn arm(clipboard: &gdk::Clipboard, selection: &super::Selection, destination: u32) -> Option<Self> {
        let display = clipboard.display().downcast::<X11Display>().ok()?;
        let watch = Arc::new(Mutex::new(Watch {
            x: super::connect(display.upcast_ref())?,
            destination,
            receipt: Receipt::Waiting,
            progress: Progress::default(),
            plain: true,
        }));
        let observer = Arc::clone(&watch);
        let subscription = ibis_selection_request::connect(
            &display,
            selection.local_owner(clipboard)?,
            selection.clipboard,
            move |request| {
                if let Ok(mut watch) = observer.lock()
                    && watch.requested(request).is_none()
                {
                    watch.receipt = Receipt::Refused;
                }
            },
        )?;
        Some(Self {
            _subscription: subscription,
            watch,
        })
    }

    pub(super) fn completed(&self) -> bool {
        self.watch.lock().is_ok_and(|mut watch| watch.completed() == Some(true))
    }

    pub(super) fn restorable(&self) -> bool {
        self.watch
            .lock()
            .is_ok_and(|mut watch| watch.plain && watch.completed() == Some(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use x11rb::protocol::xproto::PropertyNotifyEvent;

    #[test]
    fn only_the_requested_property_can_acknowledge_the_reply() {
        let request = Request {
            requestor: 12,
            target: 34,
            property: 56,
        };
        let event = |atom, state| {
            Event::PropertyNotify(PropertyNotifyEvent {
                window: request.requestor,
                atom,
                state,
                ..Default::default()
            })
        };
        let confirmed = |events: Vec<Event>| {
            let mut events = events.into_iter();
            acknowledged(request, &mut Progress::default(), || Some(events.next())) == Some(true)
        };
        let write = || event(request.property, Property::NEW_VALUE);
        let delete = || event(request.property, Property::DELETE);
        let formats = || event(78, Property::NEW_VALUE);
        let read_formats = || event(78, Property::DELETE);
        assert!(!confirmed(vec![formats(), read_formats()]));
        assert!(!confirmed(vec![write(), read_formats()]));
        assert!(!confirmed(vec![delete(), write()]));
        assert!(!confirmed(vec![write(), delete(), write()]));
        assert!(confirmed(vec![formats(), write(), read_formats(), delete()]));
        let mut progress = Progress::default();
        for (event, done) in [(write(), false), (delete(), true)] {
            let mut next = Some(event);
            assert_eq!(acknowledged(request, &mut progress, || Some(next.take())), Some(done));
        }
    }
}

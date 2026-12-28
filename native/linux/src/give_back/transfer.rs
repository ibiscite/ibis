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
    Refused,
}

struct Watch {
    x: RustConnection,
    destination: u32,
    receipt: Receipt,
}

impl Watch {
    // This runs before GDK handles the SelectionRequest. Subscribe before
    // it can write the property, without ever reading the property contents.
    fn requested(&mut self, request: Request) -> Option<()> {
        if let Receipt::Reading(first) = self.receipt
            && request.requestor == first.requestor
            && request.property == first.property
        {
            return None;
        }
        if matches!(self.receipt, Receipt::Refused) {
            return Some(());
        }
        match self.x.get_atom_name(request.target).ok()?.reply().ok()?.name.as_slice() {
            b"TARGETS" | b"TIMESTAMP" | b"SAVE_TARGETS" => return Some(()),
            b"UTF8_STRING" | b"text/plain;charset=utf-8" | b"text/plain" => (),
            _ => return None,
        }
        if request.property == x11rb::NONE
            || !matches!(self.receipt, Receipt::Waiting)
            || !crate::desktop_focus::same_x11_client(&self.x, self.destination, request.requestor).ok()?
        {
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

    fn completed(&self) -> Option<bool> {
        let Receipt::Reading(request) = self.receipt else {
            return None;
        };
        // Drain through a round trip and reject a vanished requestor.
        self.x.get_window_attributes(request.requestor).ok()?.reply().ok()?;
        acknowledged(request, || self.x.poll_for_event().ok())
    }
}

fn acknowledged(request: Request, mut poll: impl FnMut() -> Option<Option<Event>>) -> Option<bool> {
    let mut written = false;
    let mut deleted = false;
    for _ in 0..32 {
        let e = match poll()? {
            Some(Event::PropertyNotify(e)) => e,
            Some(_) => return None,
            None => return Some(deleted),
        };
        if e.window != request.requestor || e.response_type & 0x80 != 0 {
            return None;
        }
        if e.atom != request.property {
            continue;
        }
        match e.state {
            Property::NEW_VALUE if !written => written = true,
            Property::DELETE if written && !deleted => deleted = true,
            _ => return None,
        }
    }
    None
}

pub(super) struct Transfer {
    subscription: ibis_selection_request::Subscription,
    watch: Arc<Mutex<Watch>>,
}

impl Transfer {
    pub(super) fn arm(clipboard: &gdk::Clipboard, selection: &super::Selection, destination: u32) -> Option<Self> {
        let display = clipboard.display().downcast::<X11Display>().ok()?;
        let watch = Arc::new(Mutex::new(Watch {
            x: super::connect(display.upcast_ref())?,
            destination,
            receipt: Receipt::Waiting,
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
        Some(Self { subscription, watch })
    }

    pub(super) fn completed(self) -> bool {
        drop(self.subscription);
        self.watch.lock().ok().and_then(|watch| watch.completed()) == Some(true)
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
            acknowledged(request, || Some(events.next())) == Some(true)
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
    }
}

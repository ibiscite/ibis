//! Keep an ordinary X11 copy through consecutive confirmed pastes. GDK's MIME
//! list hides unknown X targets, including some password-manager hints.
mod transfer;

use gdk4_x11::{X11Display, X11Surface};
use gtk::{gdk, glib, prelude::*};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xfixes::{ConnectionExt as _, SelectionEventMask},
        xproto::{
            Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, GetPropertyReply, Property,
            WindowClass,
        },
    },
    rust_connection::RustConnection,
};

const LIMIT: usize = 64 * 1024;
const FORMAT_BUDGET: Duration = Duration::from_millis(20);
const PASTE_RESERVE: Duration = Duration::from_millis(300);
const MARKER: &str = "_IBIS_CLIPBOARD_BARRIER";

fn connect(display: &gdk::Display) -> Option<RustConnection> {
    let display = display.downcast_ref::<X11Display>()?;
    if !display.name().starts_with(':')
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var_os("WAYLAND_SOCKET").is_some()
        || std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
    {
        return None;
    }
    let x = RustConnection::connect(Some(&display.name())).ok()?.0;
    if x.query_extension(b"XWAYLAND").ok()?.reply().ok()?.present {
        return None;
    }
    x.xfixes_query_version(2, 0).ok()?.reply().ok()?;
    Some(x)
}

pub fn supported(display: &gdk::Display) -> bool {
    connect(display).is_some()
}

// GTK and the observer use separate sockets. Even a round trip on
// GTK's connection wouldn't guarantee delivery to the observer yet.
// Never send the observer a request while GTK holds the X server.
fn await_marker(group: u32, marker: Atom, mut poll: impl FnMut() -> Option<Option<Event>>) -> bool {
    let until = Instant::now() + Duration::from_millis(8);
    while Instant::now() < until {
        match poll() {
            Some(Some(Event::PropertyNotify(e)))
                if e.atom == marker
                    && e.state == Property::NEW_VALUE
                    && e.window == group
                    && e.response_type & 0x80 == 0 =>
            {
                return true;
            }
            None | Some(Some(Event::XfixesSelectionNotify(_) | Event::Error(_))) => return false,
            Some(Some(_)) => (),
            Some(None) => std::thread::yield_now(),
        }
    }
    false
}

struct Selection {
    x: RustConnection,
    window: u32,
    clipboard: Atom,
    changed: Cell<bool>,
    received: Cell<Option<Atom>>,
}

impl Selection {
    fn watch(display: &gdk::Display) -> Option<Self> {
        let x = connect(display)?;
        let window = x.generate_id().ok()?;
        let clipboard = x.intern_atom(true, b"CLIPBOARD").ok()?.reply().ok()?.atom;
        x.create_window(
            0,
            window,
            x.setup().roots.first()?.root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &Default::default(),
        )
        .ok()?
        .check()
        .ok()?;
        x.xfixes_select_selection_input(
            window,
            clipboard,
            SelectionEventMask::SET_SELECTION_OWNER
                | SelectionEventMask::SELECTION_WINDOW_DESTROY
                | SelectionEventMask::SELECTION_CLIENT_CLOSE,
        )
        .ok()?
        .check()
        .ok()?;
        if x.get_selection_owner(clipboard).ok()?.reply().ok()?.owner == x11rb::NONE {
            return None;
        }
        Some(Self {
            x,
            window,
            clipboard,
            changed: Cell::new(false),
            received: Cell::default(),
        })
    }

    fn poll(&self) -> Option<Option<Event>> {
        let event = self.x.poll_for_event().ok()?;
        match &event {
            Some(Event::XfixesSelectionNotify(_)) => self.changed.set(true),
            Some(Event::SelectionNotify(e))
                if e.requestor == self.window && e.selection == self.clipboard && e.property == e.target =>
            {
                self.received.set(Some(e.target))
            }
            _ => {}
        }
        Some(event)
    }

    fn property(&self, target: Atom, kind: Atom, words: u32) -> Option<GetPropertyReply> {
        if self.received.take()? != target {
            return None;
        }
        let data = self
            .x
            .get_property(true, self.window, target, kind, 0, words)
            .ok()?
            .reply()
            .ok()?;
        (data.type_ == kind && data.bytes_after == 0).then_some(data)
    }

    // Only the format list has to arrive before the paste. Queue the text
    // conversion with the old owner and do not wait for a reply. Even a
    // blocked source cannot hold up Ctrl+V.
    async fn request(&self, until: Instant, current: impl Fn() -> bool) -> Option<Atom> {
        let x = &self.x;
        let targets = x.intern_atom(false, b"TARGETS").ok()?.reply().ok()?.atom;
        x.convert_selection(self.window, self.clipboard, targets, targets, x11rb::CURRENT_TIME)
            .ok()?;
        x.flush().ok()?;
        while Instant::now() < until && current() {
            match self.poll()? {
                Some(Event::SelectionNotify(_)) => break,
                Some(_) => return None,
                None => glib::timeout_future(Duration::from_millis(1)).await,
            }
        }
        let list = self.property(targets, AtomEnum::ATOM.into(), 32)?;
        let utf8 = ordinary_text(list.value32()?, |id| Some(x.get_atom_name(id).ok()?.reply().ok()?.name))?;
        if !current() || Instant::now() >= until {
            return None;
        }
        // A change of owner, even to a different copy from the same app,
        // invalidates the format check. No other client runs across this check.
        x.grab_server().ok()?.check().ok()?;
        let sent = (|| {
            if self.poll()?.is_some() {
                return None;
            }
            x.convert_selection(self.window, self.clipboard, utf8, utf8, x11rb::CURRENT_TIME)
                .ok()?;
            Some(utf8)
        })();
        x.ungrab_server().ok()?.check().ok()?;
        sent
    }

    // SelectionClear can still be queued in GTK. A marker on the same
    // connection as our XFixes subscription proves all earlier owner changes
    // arrived. Only GTK issues requests during its grab, never the observer.
    fn unchanged(&self, clipboard: &gdk::Clipboard, write: impl FnOnce() -> bool) -> Option<bool> {
        let display = clipboard.display().downcast::<X11Display>().ok()?;
        let group = display.default_group().downcast::<X11Surface>().ok()?;
        let marker = self.x.intern_atom(false, MARKER.as_bytes()).ok()?.reply().ok()?.atom;
        self.x
            .change_window_attributes(
                group.xid() as u32,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )
            .ok()?
            .check()
            .ok()?;
        display.grab();
        group.set_utf8_property(MARKER, Some(""));
        // Let GTK finish the write before starting the short allowance
        // for delivery on the observer socket. The observer only polls.
        display.sync();
        let clear = await_marker(group.xid() as u32, marker, || self.poll());
        let wrote = clear && !self.changed.get() && write();
        group.set_utf8_property(MARKER, None);
        display.ungrab();
        display.flush();
        Some(wrote)
    }

    fn local_owner(&self, clipboard: &gdk::Clipboard) -> Option<u32> {
        let group = clipboard
            .display()
            .downcast::<X11Display>()
            .ok()?
            .default_group()
            .downcast::<X11Surface>()
            .ok()?;
        let x = &self.x;
        let owner = x.get_selection_owner(self.clipboard).ok()?.reply().ok()?.owner;
        crate::desktop_focus::same_x11_client(x, group.xid() as u32, owner)
            .ok()?
            .then_some(owner)
    }

    fn original(&self, clipboard: &gdk::Clipboard, previous: &Previous) -> Option<gdk::ContentProvider> {
        let owner = self.local_owner(clipboard)?;
        // Exactly one selection change since publication, to our citation.
        let mut ours = false;
        for _ in 0..32 {
            match self.poll()? {
                Some(Event::XfixesSelectionNotify(e)) if !ours && e.owner == owner => ours = true,
                Some(Event::XfixesSelectionNotify(_)) => return None,
                Some(_) => {}
                None => break,
            }
        }
        if !ours {
            return None;
        }
        self.changed.set(false);
        Some(match previous {
            Previous::Restored(provider) => provider.clone(),
            Previous::External(target) => {
                let text = complete_text(self.property(*target, *target, (LIMIT / 4) as u32)?)?;
                gdk::ContentProvider::for_value(&text.to_value())
            }
        })
    }
}

fn ordinary_text(targets: impl Iterator<Item = Atom>, name: impl Fn(Atom) -> Option<Vec<u8>>) -> Option<Atom> {
    let mut utf8 = None;
    for target in targets {
        match name(target)?.as_slice() {
            b"UTF8_STRING" | b"text/plain;charset=utf-8" => utf8 = Some(target),
            b"TARGETS" | b"MULTIPLE" | b"TIMESTAMP" | b"SAVE_TARGETS" | b"STRING" | b"TEXT" | b"COMPOUND_TEXT"
            | b"text/plain" => {}
            _ => return None,
        }
    }
    utf8
}

fn complete_text(data: GetPropertyReply) -> Option<String> {
    if data.format != 8
        || data.bytes_after != 0
        || data.value.is_empty()
        || data.value.len() > LIMIT
        || data.value.contains(&0)
    {
        return None;
    }
    String::from_utf8(data.value).ok()
}

enum Previous {
    External(Atom),
    Restored(gdk::ContentProvider),
}

#[derive(Default)]
pub struct Clipboard {
    pub write: futures_util::lock::Mutex<()>,
    pub restored: glib::WeakRef<gdk::ContentProvider>,
    pending: RefCell<Weak<Pending>>,
}

pub struct Saved {
    selection: Selection,
    previous: Option<Previous>,
    state: Rc<Clipboard>,
}

pub struct Received {
    transfer: transfer::Transfer,
    until: Instant,
}

// Start watching before control returns to GTK after Ctrl+V. Keep the
// publisher locked even when give-back is disabled or there is no previous text.
pub async fn received(clipboard: &gdk::Clipboard, target: Option<u32>, current: impl Fn() -> bool) -> Option<Received> {
    let until = Instant::now() + Duration::from_secs(1);
    let transfer = target.and_then(|destination| {
        let selection = Selection::watch(&clipboard.display())?;
        transfer::Transfer::arm(clipboard, &selection, destination)
    });
    while current() && Instant::now() < until {
        if transfer.as_ref().is_some_and(transfer::Transfer::completed) {
            return Some(Received {
                transfer: transfer?,
                until,
            });
        }
        glib::timeout_future(Duration::from_millis(8)).await;
    }
    None
}

// A second paste can inherit this original only while the first transfer
// still qualifies for restoration. Its own publication gets a fresh XFixes watch.
struct Pending {
    saved: Saved,
    transfer: transfer::Transfer,
    written: gdk::ContentProvider,
    current: Box<dyn Fn() -> bool>,
    original: OnceCell<gdk::ContentProvider>,
}

impl Pending {
    fn original(&self, clipboard: &gdk::Clipboard) -> Option<gdk::ContentProvider> {
        if !(self.current)() || clipboard.content().as_ref() != Some(&self.written) || !self.transfer.restorable() {
            return None;
        }
        if let Some(provider) = self.original.get() {
            return Some(provider.clone());
        }
        let provider = self
            .saved
            .selection
            .original(clipboard, self.saved.previous.as_ref()?)?;
        self.original.set(provider.clone()).ok()?;
        Some(provider)
    }
}

impl Saved {
    pub async fn capture(
        clipboard: &gdk::Clipboard,
        delivery: &crate::delivery::Delivery,
        text: &str,
        deadline: Instant,
        current: impl Fn() -> bool,
    ) -> Option<Self> {
        // This is optional. A stalled owner never gets the paste's time budget.
        delivery.focus.x11_target()?;
        let state = &delivery.clipboard;
        let now = Instant::now();
        if deadline.saturating_duration_since(now) < PASTE_RESERVE {
            return None;
        }
        // A second citation can give back the first one's restored provider.
        // No other copy made in Ibis is eligible, even with identical bytes.
        let local = if clipboard.is_local() {
            Some(
                state
                    .restored
                    .upgrade()
                    .filter(|old| clipboard.content().as_ref() == Some(old))
                    .or_else(|| state.pending.borrow().upgrade()?.original(clipboard))?,
            )
        } else {
            None
        };
        let selection = Selection::watch(&clipboard.display())?;
        // A first acknowledgement of an incremental transfer is insufficient.
        // Stay below even a small server's single-request limit, with room
        // for the header. Use its base limit conservatively as a byte count.
        let single = usize::from(selection.x.setup().maximum_request_length).saturating_sub(1024);
        let previous = match local {
            _ if text.len() > single => None,
            Some(provider) => Some(Previous::Restored(provider)),
            None => selection
                .request(now + FORMAT_BUDGET, current)
                .await
                .map(Previous::External),
        };
        Some(Self {
            selection,
            previous,
            state: Rc::clone(state),
        })
    }

    pub fn publish(
        &self,
        clipboard: &gdk::Clipboard,
        citation: gdk::ContentProvider,
        write: impl FnOnce(&gdk::ContentProvider) -> bool,
    ) -> Option<gdk::ContentProvider> {
        // GTK may still show our last restoration if another app took the
        // selection before the XFixes watch began. Later changes reach unchanged().
        if matches!(self.previous, Some(Previous::Restored(_))) {
            self.selection.local_owner(clipboard)?;
        }
        self.selection
            .unchanged(clipboard, || write(&citation))?
            .then_some(citation)
    }

    pub fn sent(
        self,
        received: Received,
        clipboard: gdk::Clipboard,
        written: gdk::ContentProvider,
        current: impl Fn() -> bool + 'static,
    ) {
        if self.previous.is_none() {
            return;
        }
        let pending = Rc::new(Pending {
            saved: self,
            transfer: received.transfer,
            written,
            current: Box::new(current),
            original: OnceCell::new(),
        });
        pending.saved.state.pending.replace(Rc::downgrade(&pending));
        glib::timeout_add_local_once(received.until.saturating_duration_since(Instant::now()), move || {
            if let Some(provider) = pending.original(&clipboard)
                && pending
                    .saved
                    .selection
                    .unchanged(&clipboard, || clipboard.set_content(Some(&provider)).is_ok())
                    == Some(true)
            {
                pending.saved.state.restored.set(Some(&provider));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_observer_can_lag_but_a_selection_change_or_error_refuses_the_write() {
        use x11rb::protocol::xproto::PropertyNotifyEvent;
        let marker = || {
            Some(Some(Event::PropertyNotify(PropertyNotifyEvent {
                window: 12,
                atom: 34,
                state: Property::NEW_VALUE,
                ..Default::default()
            })))
        };
        let mut delayed = [Some(None), Some(None), marker()].into_iter();
        assert!(await_marker(12, 34, || delayed.next().unwrap()));
        for stop in [None, Some(Some(Event::XfixesSelectionNotify(Default::default())))] {
            let mut changed = [Some(None), stop, marker()].into_iter();
            assert!(!await_marker(12, 34, || changed.next().unwrap()));
        }
        assert!(!await_marker(12, 34, || Some(None)));
    }

    fn target(names: &[&str]) -> Option<Atom> {
        ordinary_text(0..names.len() as u32, |id| Some(names[id as usize].as_bytes().to_vec()))
    }

    #[test]
    fn every_offered_target_must_be_known_before_requesting_text() {
        assert_eq!(
            target(&["TARGETS", "UTF8_STRING", "TIMESTAMP", "TEXT", "STRING"]),
            Some(1)
        );
        assert_eq!(target(&["text/plain;charset=utf-8", "text/plain"]), Some(0));
        assert_eq!(target(&["STRING", "COMPOUND_TEXT"]), None);
        for extra in [
            "x-kde-passwordManagerHint",
            "application/x-kde-passwordManagerHint",
            "x-special/gnome-copied-files",
            "text/html",
            "image/png",
            "application/x-private",
            "sensitive",
            "unknown",
        ] {
            assert_eq!(target(&["UTF8_STRING", extra]), None, "{extra}");
        }
        assert_eq!(
            ordinary_text([1, 2].into_iter(), |id| (id == 1).then(|| b"UTF8_STRING".to_vec())),
            None
        );
    }

    #[test]
    fn incomplete_oversized_and_invalid_text_is_never_restored() {
        let read = |value, format, bytes_after| {
            complete_text(GetPropertyReply {
                value,
                format,
                bytes_after,
                ..Default::default()
            })
        };
        assert_eq!(
            read("Iris 🪶\n".as_bytes().to_vec(), 8, 0).as_deref(),
            Some("Iris 🪶\n")
        );
        assert!(read(vec![b'x'; LIMIT], 8, 0).is_some());
        assert!(read(vec![b'x'; LIMIT + 1], 8, 0).is_none());
        assert!(read(vec![b'x'], 8, 1).is_none());
        assert!(read(vec![b'x'], 16, 0).is_none());
        for bytes in [vec![], vec![0xff], vec![b'x', 0, b'y']] {
            assert!(read(bytes, 8, 0).is_none());
        }
    }
}

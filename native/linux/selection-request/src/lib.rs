//! Observe requests to this application's clipboard before GDK consumes
//! them. Keep the borrowed Xlib event inside this boundary.
use gdk4_x11::{
    X11Display,
    glib::{ffi, gobject_ffi as gobject, prelude::*, translate::IntoGlib},
    x11::xlib,
};
use std::ffi::c_ulong;

#[derive(Clone, Copy)]
pub struct Request {
    pub requestor: u32,
    pub target: u32,
    pub property: u32,
}

struct Observer {
    display: usize,
    owner: u32,
    selection: u32,
    receive: Box<dyn Fn(Request) + Send + Sync>,
}

pub struct Subscription {
    _display: X11Display,
    signal: u32,
    hook: c_ulong,
}

#[allow(unsafe_code)]
impl Drop for Subscription {
    fn drop(&mut self) {
        // SAFETY: This subscription owns the hook until removed here.
        unsafe { gobject::g_signal_remove_emission_hook(self.signal, self.hook) }
    }
}

#[allow(unsafe_code)]
pub fn connect(
    display: &X11Display,
    owner: u32,
    selection: u32,
    receive: impl Fn(Request) + Send + Sync + 'static,
) -> Option<Subscription> {
    unsafe extern "C" fn observe(
        _: *mut gobject::GSignalInvocationHint,
        count: u32,
        values: *const gobject::GValue,
        data: ffi::gpointer,
    ) -> ffi::gboolean {
        // SAFETY: GObject owns the observer while invoking the hook. The
        // public X11Display::xevent signal supplies the instance and a
        // nullable XEvent valid only during emission. Check the instance
        // and union tag before copying just our server-issued request IDs.
        unsafe {
            let observer = &*data.cast::<Observer>();
            if count == 2
                && gobject::g_value_get_object(values) as usize == observer.display
                && let Some(event) = gobject::g_value_get_pointer(values.add(1))
                    .cast::<xlib::XEvent>()
                    .as_ref()
                && event.get_type() == xlib::SelectionRequest
            {
                let r = &event.selection_request;
                if r.send_event == 0 && r.owner as u32 == observer.owner && r.selection as u32 == observer.selection {
                    (observer.receive)(Request {
                        requestor: r.requestor as u32,
                        target: r.target as u32,
                        property: r.property as u32,
                    });
                }
            }
        }
        ffi::GTRUE // Keep the hook. GDK still handles the event.
    }

    unsafe extern "C" fn release(data: ffi::gpointer) {
        // SAFETY: GLib calls this once after the last invocation.
        unsafe { drop(Box::from_raw(data.cast::<Observer>())) }
    }

    // GDK's clipboard stops normal signal handlers. A process-local emission
    // hook runs before them, without subscribing to other clients' input.
    // SAFETY: The instance keeps its class alive. Only this hook owns data.
    unsafe {
        let signal = gobject::g_signal_lookup(c"xevent".as_ptr(), X11Display::static_type().into_glib());
        if signal == 0 {
            return None;
        }
        let data = Box::into_raw(Box::new(Observer {
            display: display.as_ptr() as usize,
            owner,
            selection,
            receive: Box::new(receive),
        }))
        .cast();
        let hook = gobject::g_signal_add_emission_hook(signal, 0, Some(observe), data, Some(release));
        if hook == 0 {
            release(data);
            return None;
        }
        Some(Subscription {
            _display: display.clone(),
            signal,
            hook,
        })
    }
}

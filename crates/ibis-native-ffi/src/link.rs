//! Native callers own one opaque session and lend a context until close.
use crate::text::IbisUtf8;
use ibis_link::{Frame, Kind, Link};
use std::ffi::c_void;
use std::io;
use std::ptr;

type Callback = unsafe extern "C" fn(*mut c_void, u8, *const u8, usize);

fn guarded<T>(failed: T, run: impl FnOnce() -> T) -> T {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        Ok(value) => value,
        Err(payload) => {
            // Even a panic payload's destructor can panic.
            std::mem::forget(payload);
            failed
        }
    }
}

/// Blocking, any worker thread. Borrow both UTF-8 paths only for this call.
/// A null config selects the usual profile. The caller owns the result
/// until close. Null means no authenticated engine could be opened.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_link_open(program: IbisUtf8, config: IbisUtf8) -> *mut Link {
    guarded(ptr::null_mut(), || {
        // SAFETY: The caller lends readable paths until return.
        let (Ok(Some(program)), Ok(config)) = (unsafe { program.borrow() }, unsafe { config.borrow() }) else {
            return ptr::null_mut();
        };
        let kind = Kind::Picker {
            program: program.into(),
            config: config.map(Into::into),
        };
        ibis_link::open(kind).map_or(ptr::null_mut(), |link| Box::into_raw(Box::new(link)))
    })
}

/// Any thread before the first send. Borrow one live handle. The caller
/// keeps context and callback valid through close. The reader thread lends
/// bytes until callback return. Do not block, throw, send or close there.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_link_on_frame(handle: *const Link, callback: Option<Callback>, context: *mut c_void) -> bool {
    guarded(false, || {
        // SAFETY: The owner excludes close through this call.
        let (Some(link), Some(callback)) = (unsafe { handle.as_ref() }, callback) else {
            return false;
        };
        let context = context as usize;
        link.on_frame(move |frame| {
            let (event, bytes) = match frame {
                Frame::Reply(bytes) => (1, bytes),
                Frame::Change(bytes) => (2, bytes),
                Frame::Closed => (0, &[][..]),
            };
            // SAFETY: Close joins this reader before the caller can free its context.
            unsafe { callback(context as *mut c_void, event, bytes.as_ptr(), bytes.len()) };
        })
        .is_ok()
    })
}

/// One ordered worker per borrowed handle. Borrow the request until return.
/// The reply callback completes before success. 0 success, 1 disconnected,
/// 2 deadline, 3 malformed request. Never repeat a failed mutation.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_link_send(handle: *const Link, bytes: *const u8, length: usize) -> u8 {
    guarded(1, || {
        // SAFETY: The owner excludes close through this call.
        let Some(link) = (unsafe { handle.as_ref() }) else {
            return 1;
        };
        if bytes.is_null() || length == 0 || length > ibis_link::protocol::MAX_REQUEST_BYTES {
            return 3;
        }
        // SAFETY: The caller lends length readable bytes until return.
        match link.send(unsafe { std::slice::from_raw_parts(bytes, length) }) {
            Ok(_) => 0,
            Err(error) => match error.kind() {
                io::ErrorKind::TimedOut => 2,
                io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData => 3,
                _ => 1,
            },
        }
    })
}

/// Any thread, including during send. Borrow a live handle. True if this
/// session uses the private engine.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_link_private(handle: *const Link) -> bool {
    // SAFETY: The owner excludes close through this call.
    guarded(false, || unsafe { handle.as_ref() }.is_some_and(Link::is_private))
}

/// Any thread, including during send. Borrow a live handle. This snapshot
/// cannot grant a new paste or authorize a retry.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_link_alive(handle: *const Link) -> bool {
    // SAFETY: The owner excludes close through this call.
    guarded(false, || unsafe { handle.as_ref() }.is_some_and(Link::is_open))
}

/// Any thread, including during send. Borrow the handle and interrupt the
/// session. The owner must still close it once all calls have returned.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_link_cancel(handle: *const Link) {
    guarded((), || {
        // SAFETY: The owner excludes close through this call.
        if let Some(link) = unsafe { handle.as_ref() } {
            link.cancel();
        }
    });
}

/// Any non-callback thread, exclusively after all other calls return.
/// Consume the handle exactly once. No callbacks survive return.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_link_close(handle: *mut Link) {
    guarded((), || {
        if !handle.is_null() {
            // SAFETY: Sole ownership of the allocation returned by open.
            drop(unsafe { Box::from_raw(handle) });
        }
    });
}

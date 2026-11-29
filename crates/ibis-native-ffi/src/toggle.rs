use ibis_os::toggle::PendingReceipt;
use std::{ffi::CStr, os::unix::ffi::OsStrExt, path::Path};

// SAFETY: The exported symbol is unique. `path` is a NUL-terminated file
// name owned by the caller for this call. A non-null result must be answered
// exactly once with `ibis_native_answer_toggle`.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_open_toggle(path: *const std::ffi::c_char) -> *mut PendingReceipt {
    if path.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: The caller provides a NUL-terminated file name.
    let path = unsafe { CStr::from_ptr(path) };
    let path = Path::new(std::ffi::OsStr::from_bytes(path.to_bytes()));
    PendingReceipt::open_native(path).map_or(std::ptr::null_mut(), |receipt| Box::into_raw(Box::new(receipt)))
}

// SAFETY: The exported symbol is unique. `receipt` is an unanswered, non-null
// pointer returned by `ibis_native_open_toggle` and borrowed for this call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_toggle_is_current(receipt: *const PendingReceipt) -> bool {
    // SAFETY: The caller keeps the opened request alive while checking it.
    unsafe { &*receipt }.is_current_native()
}

// SAFETY: The exported symbol is unique. `receipt` is an unanswered, non-null
// pointer returned by `ibis_native_open_toggle`. This call consumes it.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_answer_toggle(receipt: *mut PendingReceipt, handled: bool) -> bool {
    // SAFETY: The caller returns the allocation once, transferring ownership.
    let receipt = unsafe { Box::from_raw(receipt) };
    handled && receipt.acknowledge().is_ok()
}

//! Text the shells lend for one call, and text copied back into their buffers.

#[cfg(any(target_os = "macos", windows))]
use ibis_core::contract::picker::DeliveryEffect;

/// UTF-8 bytes a shell lends for the length of one call.
#[repr(C)]
pub struct IbisUtf8 {
    pub(crate) data: *const u8,
    pub(crate) len: usize,
}

impl IbisUtf8 {
    /// The text, `None` for a null pointer with no length, or `Err` for bytes
    /// that are not UTF-8 or over 16 MiB.
    ///
    /// # Safety
    ///
    /// The caller keeps `len` bytes at `data` readable for the call.
    pub(crate) unsafe fn borrow(&self) -> Result<Option<&str>, ()> {
        if self.data.is_null() {
            return if self.len == 0 { Ok(None) } else { Err(()) };
        }
        if self.len > 16 * 1024 * 1024 {
            return Err(());
        }
        // SAFETY: The caller supplies one live readable allocation of `len`
        // bytes and keeps it through the call.
        let bytes = unsafe { std::slice::from_raw_parts(self.data, self.len) };
        std::str::from_utf8(bytes).map(Some).map_err(|_| ())
    }
}

/// Copy `text` into the caller's buffer: its length, or 0 when `out` is null
/// or the text does not fit.
///
/// # Safety
///
/// `out`, when not null, is writable for `capacity` bytes for the call.
pub(crate) unsafe fn give(text: &str, out: *mut u8, capacity: usize) -> usize {
    if out.is_null() || text.len() > capacity {
        return 0;
    }
    // SAFETY: `out` is non-null and writable for `capacity` bytes, checked
    // above to hold all of `text`; the two allocations cannot overlap.
    unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), out, text.len()) };
    text.len()
}

/// Hand the shell what became of a delivery, as the contract's own JSON, so
/// each reason has one name and reaches the picker's words unchanged.
///
/// # Safety
///
/// As [`give`].
#[cfg(any(target_os = "macos", windows))]
pub(crate) unsafe fn give_effect(effect: DeliveryEffect, out: *mut u8, capacity: usize) -> usize {
    let json = serde_json::to_string(&effect).unwrap_or_default();
    // SAFETY: The caller's buffer contract is passed on.
    unsafe { give(&json, out, capacity) }
}

/// Suggest a printed page for a transcription, or format only the selected
/// words with the page the person checked. No document or picker session.
// SAFETY: The symbol is unique. The shell keeps all slices readable and
// the separate output buffer writable for this call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_page_photo(
    text: IbisUtf8,
    page: IbisUtf8,
    prefix: IbisUtf8,
    out: *mut u8,
    capacity: usize,
) -> usize {
    use ibis_core::printed_page::{quotation, suggestion};

    // SAFETY: All three input buffers live through the call.
    let inputs = unsafe { (text.borrow(), page.borrow(), prefix.borrow()) };
    let result = match inputs {
        (Ok(Some(text)), Ok(None), Ok(None)) => suggestion(text).map(str::to_owned),
        (Ok(Some(text)), Ok(Some(page)), Ok(Some(prefix))) => quotation(text, page, prefix),
        _ => None,
    };
    // SAFETY: The caller lends a writable buffer of capacity bytes.
    result.map_or(0, |value| unsafe { give(&value, out, capacity) })
}

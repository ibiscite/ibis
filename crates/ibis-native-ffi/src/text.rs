//! Text the shells lend for one call, and text copied back into their buffers.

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

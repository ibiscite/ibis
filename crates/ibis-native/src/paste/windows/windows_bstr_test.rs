//! Exact owned BSTR access for the Windows qualification test only.
#![cfg(test)]

use crate::paste::notepad_test::{Failure, Stage};
use windows::{
    Win32::{
        Foundation::SysStringByteLen,
        System::Variant::{VARIANT, VT_BSTR},
    },
    core::BSTR,
};

/// Only owned UTF8 text leaves this borrowing boundary.
pub(super) fn owned_text(value: &VARIANT) -> Result<String, Failure> {
    if value.vt() != VT_BSTR {
        return Err(Failure::new(Stage::Read));
    }
    // SAFETY: The exact tag above excludes arrays and by-reference variants, so
    // bstrVal is the active owned member. The caller retains this valid VARIANT
    // immutably for this whole call on its read worker. This borrow neither
    // moves nor frees the ManuallyDrop<BSTR>, and never escapes its owner.
    let text: &BSTR = unsafe { &value.Anonymous.Anonymous.Anonymous.bstrVal };
    // SAFETY: text is that same live, immutable, SDK-owned BSTR (possibly null).
    // The SDK only reads its length prefix; no pointer or ownership changes.
    let bytes = unsafe { SysStringByteLen(text) };
    let units = text.len();
    if units > 4096 || bytes as usize != units * 2 {
        return Err(Failure::new(Stage::Read));
    }
    String::try_from(text).map_err(|_| Failure::new(Stage::Read))
}

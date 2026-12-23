//! In-process native effects for the picker shells: AppKit on macOS, Win32
//! on Windows. No daemon or citation engine code is linked here.
#![cfg(any(target_os = "macos", target_os = "windows"))]

#[cfg(target_os = "macos")]
mod clipboard;

#[allow(unsafe_code)]
mod language;
#[allow(unsafe_code)]
pub mod text;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod bridge;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod toggle;

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub mod windows;

// SAFETY: The symbol is unique and passes only scalar values.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_matches_held_return(press: u64, answer: u64, deliver: bool, same_query: bool) -> bool {
    ibis_core::contract::picker::matches_held_return(press, answer, deliver, same_query)
}

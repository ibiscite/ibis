//! In-process AppKit effects. No daemon or citation engine code is linked here.
#![cfg(target_os = "macos")]

mod clipboard;

#[allow(unsafe_code)]
mod bridge;
#[allow(unsafe_code)]
mod toggle;

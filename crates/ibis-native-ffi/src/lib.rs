//! In-process native effects for the picker shells: AppKit on macOS, Win32
//! on Windows. No daemon or citation engine code is linked here.
#![cfg(any(target_os = "macos", target_os = "windows"))]

#[cfg(target_os = "macos")]
mod clipboard;

#[allow(unsafe_code)]
mod language;
#[allow(unsafe_code)]
mod link;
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

//! Ibis's native calls, outside any window toolkit, so the desktop app, a
//! launcher or the command line can share them. Every
//! `unsafe` block of the paste proofs lives here, in modules that allow it
//! one by one; the host supplies windows, settings and the keyboard layout.
//! [`site`] reads which website is in front in a browser, as its site name.

pub mod language;
// GNOME owns delivery. It only shares the check for clipboard replacement.
#[cfg_attr(all(target_os = "linux", not(test)), path = "paste/check.rs")]
pub mod paste;
#[cfg(target_os = "linux")]
pub mod shortcut_portal;
pub mod site;

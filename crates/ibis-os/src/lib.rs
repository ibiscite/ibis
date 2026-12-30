//! The operating system calls Ibis's layers share: whole-file private writes,
//! bounded filesystem work, contained parser and worker panics, and the `ibis` command's
//! place on the system.
//!
//! It sits beside [`ibis-core`](../ibis_core/index.html), below everything else, and uses no other Ibis
//! crate, so core can stay pure ([docs/architecture.md](https://github.com/ibiscite/ibis/blob/main/docs/architecture.md#layers)).
//! The Rust API may change in any release before 1.0.

mod account;
pub mod atomic_file;
pub mod checked_file;
pub mod file_io;
pub mod folder;
#[cfg(unix)]
#[allow(unsafe_code)]
pub mod inheritance;
pub mod own;
pub mod panic_guard;
pub mod paths;
pub mod proxy;
pub mod scratch;
pub mod secrets;
pub mod sync;
#[cfg(any(target_os = "macos", test))]
pub mod toggle;
pub mod tools;
pub mod windows;

//! The engine and its clients use the same bounded frames.
pub use ibis_link::protocol::*;
mod client;
pub use client::PipeClient;

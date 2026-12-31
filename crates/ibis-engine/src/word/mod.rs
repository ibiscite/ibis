//! Citing in a document that is open in another app: what a document holds,
//! what to write into it, in which order, and what a stop means.
//!
//! [`run`] is the only order of steps. Desktop Word and Writer carry the steps
//! out as a [`Document`]. An app that Ibis can't call, such as Word's pane or
//! Google Docs, is asked for them one by one through an [`Exchange`].

mod exchange;
mod problem;
mod record;
pub use record::{StyleDocument, StyleUndo, restyle};
pub(crate) use record::{field, spot_name};
mod snapshot;
mod steps;
mod typed;
pub use typed::{Dialog, repair};

pub use exchange::{Answer, Exchange, Exchanges, Failure, Message, Refusal, Said, Start, Step, Stopped, Turn};
pub use problem::Problem;
pub use snapshot::{
    BIBLIOGRAPHY, DocField, Edit, HeldBy, InsertionPoint, PLACEHOLDER, PREF, Snapshot, WordCursor, is_citation,
    pref_pieces,
};
pub use steps::{
    Command, Document, Entry, Fields, Left, Look, Options, Outcome, UndoTarget, answered, carry, entries, run,
    run_shown, store,
};

#[cfg(all(test, any(target_os = "macos", windows)))]
pub(crate) use tests::Paper;
#[cfg(test)]
mod tests;

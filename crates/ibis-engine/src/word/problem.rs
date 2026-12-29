use ibis_core::contract::picker::{WordInsertion, WordRefusal};

/// Why a Word command stopped. The words never quote the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Word did not do what it was asked, with its error number when it gave one.
    Word(Option<i64>),
    /// Word failed to return a read-only response before the deadline.
    ReadTimedOut,
    /// No document is open in Word, or Word is not running.
    NoDocument,
    /// Another document came to the front while Ibis worked.
    Switched,
    /// The document changed between reading and writing.
    Changed,
    /// An interrupted mutation may still have reached Word.
    ChangeUnconfirmed,
    /// Word stopped answering while Ibis had turned Track Changes off.
    TrackingOff,
    /// A change stopped with only a part of it in the document.
    Halfway,
    /// The new citation could not be written, for this reason, and its empty
    /// field is still there.
    EmptyLeft(Box<Problem>),
    Damaged(String),
    /// The engine refused, with its reason.
    Refused(String),
    MissingStyle(String),
    /// The engine could not be asked.
    Engine,
    /// The selection is not in the main text.
    Selection,
    /// The document is read-only or protected against editing.
    Protected,
    /// macOS has not let Ibis control Word (Apple Events error -1743).
    Automation,
}

impl Problem {
    /// The same stop, for the app that asked.
    pub fn insertion(&self) -> WordInsertion {
        let reason = match self {
            Self::Damaged(message) => {
                return WordInsertion::Damaged {
                    message: message.clone(),
                };
            }
            Self::ChangeUnconfirmed | Self::Halfway | Self::EmptyLeft(_) => return WordInsertion::Unconfirmed {},
            Self::TrackingOff => return WordInsertion::TrackingOff {},
            Self::Automation => WordRefusal::Automation,
            Self::ReadTimedOut => WordRefusal::Failed,
            Self::Selection => WordRefusal::Selection,
            Self::Protected => WordRefusal::Protected,
            Self::NoDocument => WordRefusal::NoDocument,
            Self::Switched => WordRefusal::NotInFront,
            Self::Changed => WordRefusal::Changed,
            Self::MissingStyle(_) => WordRefusal::Style,
            Self::Refused(reason) => match reason.as_str() {
                "zotero-confirmation" => WordRefusal::Zotero,
                "unreadable-prefs" | "unreadable-field" | "same-id" => WordRefusal::Unreadable,
                "citation-changed" => WordRefusal::Changed,
                "kept-edited" => WordRefusal::Edited,
                "kept-held" => WordRefusal::Held,
                "reference" => WordRefusal::Reference,
                "another-work" => WordRefusal::AnotherWork,
                "citation" => WordRefusal::Citation,
                "locator-not-printed" => WordRefusal::Locator,
                "no-style" | "unknown-style" | "style-cannot-write" => WordRefusal::Style,
                "too-large" => WordRefusal::TooLarge,
                _ => WordRefusal::Failed,
            },
            Self::Word(_) | Self::Engine => WordRefusal::Failed,
        };
        WordInsertion::Refused { reason }
    }

    /// Whether the document was found to be another, or changed, before
    /// anything was done to it.
    pub(super) fn refused(&self) -> bool {
        if matches!(self, Self::Selection | Self::Protected) {
            return true;
        }
        matches!(self, Self::Switched | Self::Changed | Self::NoDocument)
    }

    /// Whether Track Changes may still be off, which a person has to know.
    pub(super) fn tracking_off(&self) -> bool {
        matches!(self, Self::TrackingOff)
    }

    pub fn sentence(&self) -> String {
        match self {
            Self::Damaged(message) => message.clone(),
            Self::Word(Some(code)) => format!("Word did not do it (error {code})."),
            Self::Word(None) => "Word did not do it.".to_owned(),
            Self::ReadTimedOut => "Word did not finish reading the document in time.".to_owned(),
            Self::NoDocument => "Open a document in Word first.".to_owned(),
            Self::Switched => "Another document came to the front; nothing more was changed.".to_owned(),
            Self::Changed => "The document changed while Ibis worked. Try again.".to_owned(),
            Self::ChangeUnconfirmed | Self::EmptyLeft(_) => {
                "Word didn’t confirm the change. Check the document before retrying.".to_owned()
            }
            Self::TrackingOff => crate::catalogue::text("word-pane-action-tracking", None, &[])
                .unwrap_or_else(|| Self::Halfway.sentence()),
            Self::Halfway => crate::catalogue::text("word-pane-action-halfway", None, &[])
                .unwrap_or_else(|| Self::Changed.sentence()),
            Self::MissingStyle(style) => {
                let message = Self::Refused("unknown-style".into()).sentence();
                if crate::outputs::is_custom_style(style) {
                    message
                } else {
                    format!("{style} — {message}")
                }
            }
            Self::Refused(reason) if reason == "citations-lost" => {
                crate::catalogue::text("word-pane-citations-lost", None, &[]).unwrap_or_else(|| reason.clone())
            }
            Self::Refused(reason) if reason == "no-citations" => "This document has no citations yet.".to_owned(),
            Self::Refused(reason) if reason == "no-style" => {
                "This document has no Ibis citations yet, so there is nothing to update.".to_owned()
            }
            Self::Refused(reason) => crate::catalogue::text(&format!("word-pane-refusal-{reason}"), None, &[])
                .unwrap_or_else(|| format!("Ibis could not write this citation: {reason}.")),
            Self::Engine => "Ibis could not be asked.".to_owned(),
            Self::Selection => crate::catalogue::text("word-pane-action-selection", None, &[])
                .unwrap_or_else(|| Self::Changed.sentence()),
            Self::Protected => crate::catalogue::text("word-pane-action-protected", None, &[])
                .unwrap_or_else(|| Self::Changed.sentence()),
            Self::Automation => "macOS hasn’t let Ibis control Word. In System Settings → Privacy & Security → \
                                 Automation, turn on Microsoft Word under Ibis."
                .to_owned(),
        }
    }
}

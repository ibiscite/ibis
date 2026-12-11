//! Why a write to a library refused, in one vocabulary for every front end:
//! the picker, the CLI, AI apps and the shells read the same refusal, with
//! its message and the step that fixes it.
use super::{ErrorCode, Problem, Recovery, RecoveryInfo};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Proposals waiting for the person at most.
pub const MAX_PENDING: usize = 100;
/// Bytes one proposal file holds at most.
pub const MAX_PROPOSAL_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WriteProblem {
    UnknownProposal,
    ProposalUnreadable,
    StoreUnreadable,
    NotSaved,
    TooMany,
    TooLarge,
    Decided,
    Invalid,
    NoTarget,
    UnknownLibrary,
    UnknownReference,
    LibraryKind,
    AlreadyInLibrary,
    NotOpen,
    Changed,
    FolderChanged,
    KeyTaken,
    NoFreeKey,
    Damaged,
    Repeated,
    Unreadable,
    BackupFailed,
    NotWritten,
    Cancelled,
    AddingDisabled,
    ZoteroAuthorization,
    ZoteroWrite,
    /// An identifier alone, which could not be looked up because Online actions are off.
    LookupOff,
    /// An identifier alone, which no catalogue record matched.
    LookupNotFound,
    /// An identifier alone, which the catalogue could not be asked about now.
    LookupUnavailable,
    /// The Zotero group lets this account read but not add.
    ZoteroReadOnly,
    /// Two `.bib` files define one `@string` differently, so they cannot be merged.
    StringConflict,
    /// Better BibTeX rewrites this `.bib` from Zotero, so an added entry would be lost.
    KeptByBetterBibtex,
    /// None of the free PDFs a change would save could be downloaded.
    NotDownloaded,
}

impl WriteProblem {
    /// The one mapping from a write refusal to its message and fix.
    pub fn problem(self) -> Problem {
        self.about(None)
    }

    /// [`Self::problem`], naming the input `field` that was refused.
    pub fn about(self, field: Option<&str>) -> Problem {
        use Recovery as R;
        // No catch-all: a new refusal cannot compile without a recovery decision.
        let recovery = match self {
            Self::UnknownProposal | Self::TooMany => R::ListProposals,
            Self::ProposalUnreadable | Self::Changed | Self::KeyTaken => R::ProposeAgain,
            Self::StoreUnreadable
            | Self::NotSaved
            | Self::FolderChanged
            | Self::BackupFailed
            | Self::NotWritten
            | Self::NotDownloaded
            | Self::ZoteroWrite
            | Self::LookupUnavailable => R::Retry,
            Self::Decided | Self::Cancelled => R::Close,
            Self::TooLarge | Self::Invalid | Self::LookupNotFound => R::EditInput,
            Self::LookupOff => R::ReviewSettings,
            Self::NoTarget
            | Self::UnknownLibrary
            | Self::LibraryKind
            | Self::NotOpen
            | Self::NoFreeKey
            | Self::ZoteroReadOnly
            | Self::KeptByBetterBibtex => R::ChooseLibrary,
            Self::UnknownReference | Self::AlreadyInLibrary => R::SearchReferences,
            Self::Damaged | Self::Repeated | Self::Unreadable | Self::StringConflict => R::ReviewLibrary,
            Self::AddingDisabled | Self::ZoteroAuthorization => R::ReviewLibrary,
        };
        let code = self.name();
        let mut id = format!("refusal-{code}");
        if field.is_some() {
            id.push_str("-field");
        }
        let mut info = RecoveryInfo::new(&id, recovery);
        if let Some(field) = field {
            info = info.argument(
                "field",
                field.chars().filter(|c| !c.is_control()).take(64).collect::<String>(),
            );
        }
        match self {
            Self::TooMany => info = info.argument("count", MAX_PENDING.to_string()),
            Self::TooLarge => info = info.argument("kib", (MAX_PROPOSAL_BYTES / 1024).to_string()),
            _ => {}
        }
        Problem { code, info }
    }

    /// The broad class of the refusal.
    pub fn code(self) -> ErrorCode {
        match self {
            Self::Cancelled => ErrorCode::Cancelled,
            Self::UnknownProposal | Self::UnknownLibrary | Self::UnknownReference | Self::LookupNotFound => {
                ErrorCode::NotFound
            }
            Self::Decided
            | Self::Invalid
            | Self::NoTarget
            | Self::LibraryKind
            | Self::AlreadyInLibrary
            | Self::KeptByBetterBibtex => ErrorCode::BadInput,
            _ => ErrorCode::SourceUnavailable,
        }
    }

    fn name(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|code| code.as_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

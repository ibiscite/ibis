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
    CollectionNeedsZotero,
    AlreadyInLibrary,
    NotOpen,
    Changed,
    /// Nothing is left that Ibis could take back: it is back already, or the
    /// words went with the process that kept them while history was off.
    NothingToUndo,
    FolderChanged,
    /// Something still uses what the change would rename or remove.
    StillUsed,
    KeyTaken,
    Damaged,
    /// Something in the file is never closed, so nothing after it is safe.
    NotClosed,
    /// An entry that can't be read looks like the reference to add.
    SameUnread,
    Repeated,
    Unreadable,
    BackupFailed,
    NotWritten,
    Cancelled,
    AddingDisabled,
    EditsDisabled,
    ZoteroAuthorization,
    /// zotero.org does not take the key kept here.
    ZoteroKey,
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
    /// Copied out of their `.bib` file, some entries would say something else.
    WouldChange,
    /// Better BibTeX rewrites this `.bib` from Zotero, so an added entry would be lost.
    KeptByBetterBibtex,
    /// The file the person chose is now reached through a link, or leads elsewhere.
    LinkMoved,
    /// None of the free PDFs a change would save could be downloaded.
    NotDownloaded,
    /// Files a change renamed are other files by now, so its undo moves nothing.
    FilesReplaced,
    /// The disk can't rename a file without a risk to another one.
    NoSafeRename,
    /// The library was not changed, and files renamed for it could not be named back.
    NotPutBack,
    /// A merge changed some of its files, and they could not be put back yet.
    MergeHalfway,
    /// Another change to the file hasn't ended yet.
    Busy,
    /// The record of changes is another version's, and this one can't follow it.
    NewerIbis,
    /// Two others saved the file while Ibis wrote. Both versions are there.
    OtherSave,
    /// Another program has the file open and could still write to it. Replaced, that
    /// save would reach nobody.
    OpenElsewhere,
    /// The system didn't say in time whether another program has the file open.
    OpenUnknown,
    /// Replacing one hard link would leave the other names behind.
    HardLink,
}

/// What became of one part of a change. Everything a person is told of a change
/// is made from these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Claim {
    /// A citation key, `@string{name}`, or empty for the whole file.
    pub spot: String,
    pub is: Became,
    /// For [`Became::Used`], the document or entry that uses it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// Ibis read the texts in the file's folder first, and none of them cites it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folder_asked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Became {
    /// Ibis wrote it, and it stands there.
    Done,
    NotDone,
    /// Ibis took it back.
    TakenBack,
    /// It stays: someone changed it since.
    Changed,
    /// It stays: something still uses it.
    Used,
    /// It stays: Ibis can't tell whether something uses it.
    CantTell,
    /// Someone else took it out before.
    Gone,
    /// Nobody can tell what became of it.
    Unknown,
}

impl Became {
    pub fn at(self, spot: impl Into<String>) -> Claim {
        Claim {
            spot: spot.into(),
            is: self,
            by: None,
            folder_asked: false,
        }
    }
}

impl Claim {
    /// Whether a change that was asked for is whole.
    pub fn all_done(claims: &[Self]) -> bool {
        claims.iter().all(|claim| claim.is == Became::Done)
    }

    /// Evidence for saying that Undo took every named change back.
    pub fn all_back(claims: &[Self]) -> bool {
        !claims.is_empty() && claims.iter().all(|claim| claim.is == Became::TakenBack)
    }

    /// Whether an Undo with these claims took nothing back. Without any claim it
    /// took all back.
    pub fn none_back(claims: &[Self]) -> bool {
        !claims.is_empty() && claims.iter().all(|claim| claim.is != Became::TakenBack)
    }
}

impl WriteProblem {
    /// Someone else has the file, or had it since Ibis looked, and Ibis wrote nothing.
    pub fn is_theirs(self) -> bool {
        matches!(self, Self::Changed | Self::OpenElsewhere | Self::OpenUnknown)
    }

    /// The one mapping from a write refusal to its message and fix.
    pub fn problem(self) -> Problem {
        self.about(None)
    }

    /// [`Self::problem`], naming the line in the way.
    pub fn on_line(self, line: Option<std::num::NonZeroU32>) -> Problem {
        let Problem { code, info } = self.problem();
        let info = match line {
            Some(line) => info.argument("line", line.to_string()),
            _ => info,
        };
        Problem { code, info }
    }

    /// [`Self::problem`], naming the first of the `files` it is about.
    pub fn naming(self, files: &[String]) -> Problem {
        let Problem { code, info } = self.problem();
        let info = match files {
            [] => info,
            files => info.argument("files", listed(files)),
        };
        Problem { code, info }
    }

    /// [`Self::naming`], with the `pdfs` that stay, if there are any.
    pub fn told(self, files: &[String], pdfs: &[String]) -> Problem {
        let problem = self.naming(files);
        if pdfs.is_empty() {
            problem
        } else {
            problem.with_pdfs(pdfs)
        }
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
            | Self::NotPutBack
            | Self::MergeHalfway
            | Self::ZoteroWrite
            | Self::OpenElsewhere
            | Self::OpenUnknown
            | Self::LookupUnavailable => R::Retry,
            Self::Decided
            | Self::StillUsed
            | Self::NothingToUndo
            | Self::Cancelled
            | Self::FilesReplaced
            | Self::NoSafeRename
            | Self::NewerIbis
            | Self::Busy
            | Self::OtherSave => R::Close,
            Self::TooLarge | Self::Invalid | Self::LookupNotFound => R::EditInput,
            Self::LookupOff | Self::EditsDisabled | Self::ZoteroKey => R::ReviewSettings,
            Self::NoTarget
            | Self::UnknownLibrary
            | Self::LibraryKind
            | Self::CollectionNeedsZotero
            | Self::NotOpen
            | Self::ZoteroReadOnly
            | Self::LinkMoved
            | Self::HardLink
            | Self::KeptByBetterBibtex => R::ChooseLibrary,
            Self::UnknownReference | Self::AlreadyInLibrary => R::SearchReferences,
            Self::Damaged
            | Self::NotClosed
            | Self::SameUnread
            | Self::Repeated
            | Self::Unreadable
            | Self::StringConflict
            | Self::WouldChange => R::ReviewLibrary,
            Self::AddingDisabled | Self::ZoteroAuthorization => R::ReviewLibrary,
        };
        let code = super::wire_name(self);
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
            Self::NotPutBack | Self::MergeHalfway | Self::FilesReplaced => info = info.argument("files", ""),
            Self::StillUsed => info = info.argument("files", "none"),
            Self::NotClosed | Self::SameUnread => info = info.argument("line", "none"),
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
            | Self::CollectionNeedsZotero
            | Self::AlreadyInLibrary
            | Self::LinkMoved
            | Self::HardLink
            | Self::NoSafeRename
            | Self::KeptByBetterBibtex => ErrorCode::BadInput,
            _ => ErrorCode::SourceUnavailable,
        }
    }
}

impl Problem {
    /// The same problem, saying too that the PDFs saved for the change stay
    /// beside the library, which was not changed: `pdfs` where their names are known.
    pub fn with_pdfs(self, pdfs: &[String]) -> Self {
        Self {
            info: self.info.with_pdfs(pdfs),
            ..self
        }
    }
}

impl RecoveryInfo {
    /// [`Problem::with_pdfs`].
    pub(super) fn with_pdfs(self, pdfs: &[String]) -> Self {
        self.argument("pdfs", if pdfs.is_empty() { "none".into() } else { listed(pdfs) })
    }
}

/// The first names, and a sign that there are more.
fn listed(files: &[String]) -> String {
    const MOST: usize = 5;
    let mut names: Vec<_> = files.iter().take(MOST).map(String::as_str).collect();
    if files.len() > MOST {
        names.push("…");
    }
    names.join(", ")
}

/// Read-only recovery, also after a restart. The random operation sent before
/// the write is the capability to ask about it. A missing receipt never authorizes another write.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WriteLookup {
    pub operation: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WriteTarget {
    Bibtex,
    Zotero,
    Project,
    Document,
    Clipboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WriteStatus {
    Committed,
    Undone,
    Refused,
    /// A missing reply or a send with no proof of insertion. Never replay.
    Unknown,
}

/// No content or paths. Operation is the delivery ID, proposal ID, review
/// fingerprint or Undo token known to the caller before dispatch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WriteOutcome {
    pub operation: String,
    pub target: WriteTarget,
    pub status: WriteStatus,
    pub effect: Option<super::picker::DeliveryEffect>,
    /// Only an exact, revision-checked Undo. A delivery can append to the
    /// project even if its independent native effect cannot be confirmed.
    pub undo: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct WriteResolution {
    pub outcome: WriteOutcome,
}

/// A provider that misses the capture budget leaves no saved contents.
/// A late completion cannot regain ownership, even for byte-identical copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardSettlement {
    Leave,
    Forget,
    GiveBack,
    KeepCitation,
}

impl ClipboardSettlement {
    pub fn decide((owner, written): (u32, isize), receipt: u32, current: isize, pasted: bool, captured: bool) -> Self {
        if owner != receipt {
            Self::Leave
        } else if written != current {
            Self::Forget
        } else if !pasted {
            Self::KeepCitation
        } else if captured {
            Self::GiveBack
        } else {
            Self::Forget
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ClipboardSettlement;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn restore_requires_the_same_paste_and_complete_capture(
            owner in 1u32..=u32::MAX, written in any::<isize>(),
            replaced in any::<bool>(), late in any::<bool>(), pasted in any::<bool>(), captured in any::<bool>(),
        ) {
            let receipt = if late { owner - 1 } else { owner };
            let current = written.wrapping_add(isize::from(replaced));
            let action = ClipboardSettlement::decide((owner, written), receipt, current, pasted, captured);
            prop_assert_eq!(action == ClipboardSettlement::Leave, late);
            prop_assert_eq!(action == ClipboardSettlement::GiveBack, !late && !replaced && pasted && captured);
            prop_assert_eq!(action == ClipboardSettlement::KeepCitation, !late && !replaced && !pasted);
        }
    }
}

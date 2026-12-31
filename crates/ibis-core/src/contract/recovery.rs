//! Presentation is engine data. Adding a diagnostic requires choosing its recovery here.
use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{EngineError, ErrorCode, ErrorReason, ItemRef};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Message {
    pub id: String,
    pub args: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<CitationSurface>,
}

/// Exactly one next action; absence must have an explicit, machine-readable reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum Recovery {
    ChooseOutput,
    ChooseStyle,
    ChooseForm,
    LocateFile,
    ChooseLibrary,
    OpenZoteroSharingHelp,
    OpenZotero,
    Retry,
    ChooseProject,
    RenameProject,
    RemoveProject,
    ReopenProjectMenu,
    FinishEditorRequest,
    ReviewSettings,
    EditCitation,
    EditLocator,
    EditInput,
    SearchReferences,
    SelectReferences,
    ReduceSelection,
    RemoveReferences,
    Close,
    ChooseLocale,
    ReviewLibrary,
    FreeDiskSpace,
    UpgradeIbis,
    ChooseBackup,
    DownloadFile,
    ChooseShortcut,
    OpenIbis,
    RestartSession,
    ListProposals,
    ProposeAgain,
    None { reason: NoRecoveryReason },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NoRecoveryReason {
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FocusTarget {
    FormatPicker,
    LibraryPicker,
    SourceFile,
    ZoteroSharingHelp,
    Search,
    Results,
    Locator,
    Citation,
    CitationForm,
    SessionReferences,
    Language,
    RecoveryAction,
    ProjectName,
    ProjectMenu,
    Settings,
    Request,
}

/// Focus is derived from the action, never independently chosen by a caller.
impl Recovery {
    pub fn focus(&self) -> FocusTarget {
        use FocusTarget as F;
        match self {
            Self::ChooseOutput | Self::ChooseStyle => F::FormatPicker,
            Self::ChooseForm => F::CitationForm,
            Self::LocateFile | Self::ChooseLibrary => F::LibraryPicker,
            Self::OpenZoteroSharingHelp => F::ZoteroSharingHelp,
            Self::ChooseProject | Self::RemoveProject | Self::ReopenProjectMenu => F::ProjectMenu,
            Self::RenameProject => F::ProjectName,
            Self::FinishEditorRequest => F::Citation,
            Self::ReviewSettings => F::Settings,
            Self::EditCitation => F::Citation,
            Self::EditLocator => F::Locator,
            Self::EditInput | Self::RestartSession => F::Request,
            Self::SearchReferences => F::Search,
            Self::SelectReferences | Self::ReduceSelection => F::Results,
            Self::RemoveReferences => F::SessionReferences,
            Self::ChooseLocale => F::Language,
            Self::ReviewLibrary => F::SourceFile,
            Self::None { .. } => F::RecoveryAction,
            Self::OpenZotero
            | Self::Retry
            | Self::FreeDiskSpace
            | Self::UpgradeIbis
            | Self::ChooseBackup
            | Self::DownloadFile
            | Self::ChooseShortcut
            | Self::OpenIbis
            | Self::ListProposals
            | Self::ProposeAgain
            | Self::Close => F::RecoveryAction,
        }
    }
}

/// Wording context only; operations choose their recovery before presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CitationSurface {
    Bibliography,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "PresentedRecovery", into = "PresentedRecovery")]
pub struct RecoveryInfo {
    pub message: Message,
    recovery: Recovery,
    /// Internal draft context for adapters that can focus a reference.
    pub item: Option<Box<ItemRef>>,
    pub citation_index: Option<usize>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct PresentedRecovery {
    message: Message,
    recovery: Recovery,
    focus: FocusTarget,
}

impl From<RecoveryInfo> for PresentedRecovery {
    fn from(info: RecoveryInfo) -> Self {
        let recovery = info.recovery();
        Self {
            focus: recovery.focus(),
            message: info.message,
            recovery,
        }
    }
}
impl From<PresentedRecovery> for RecoveryInfo {
    fn from(info: PresentedRecovery) -> Self {
        Self {
            message: info.message,
            recovery: info.recovery,
            item: None,
            citation_index: None,
        }
    }
}
impl JsonSchema for RecoveryInfo {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "RecoveryInfo".into()
    }
    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        PresentedRecovery::json_schema(generator)
    }
}

impl RecoveryInfo {
    pub fn recovery(&self) -> Recovery {
        self.recovery
    }
    pub fn new(id: &str, recovery: Recovery) -> Self {
        Self {
            message: Message {
                id: id.into(),
                args: BTreeMap::new(),
                context: None,
            },
            recovery,
            item: None,
            citation_index: None,
        }
    }
    pub fn argument(mut self, name: &str, value: impl Into<String>) -> Self {
        self.message.args.insert(name.into(), value.into());
        self
    }

    /// The reference to edit when a recovery belongs to one draft item.
    pub fn for_citation_item(mut self, index: usize, item: ItemRef) -> Self {
        self.item = Some(Box::new(item));
        self.citation_index = Some(index);
        self
    }
}

/// Front ends receive this same shape, without pre-rendered words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Problem {
    pub code: String,
    #[serde(flatten)]
    pub info: RecoveryInfo,
}

pub fn wire_name(code: impl Serialize) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

impl EngineError {
    pub fn recovery_info(self) -> RecoveryInfo {
        use Recovery as R;
        if let Some(error) = self.citation_error {
            return error.problem().info;
        }
        // Zotero is open, so "Open Zotero" would not help.
        let silent = self.reason == Some(ErrorReason::ZoteroSilent);
        if let Some(refusal) = self.refusal.filter(|_| !silent) {
            let info = refusal.on_line(self.detail.and_then(|detail| detail.line)).info;
            return if self.detail.is_some_and(|detail| detail.pdfs_stay) {
                info.with_pdfs(&[])
            } else {
                info
            };
        }
        if let Some(cause) = self.strict_cause {
            let mut info = match cause {
                super::StrictCause::Loss { .. } => RecoveryInfo::new("reason-strict-citation", R::ChooseStyle),
                super::StrictCause::Refused { error } => error.problem().info,
                super::StrictCause::Source { code, reason } => EngineError {
                    reason,
                    ..EngineError::new(code)
                }
                .recovery_info(),
                super::StrictCause::SourceWarning => RecoveryInfo::new("reason-strict-citation", R::ReviewLibrary),
            };
            info.message.id = "reason-strict-citation".into();
            return info;
        }
        if let Some(reason) = self.reason {
            // No catch-all: a new reason cannot compile without a recovery decision.
            let recovery = match reason {
                ErrorReason::StrictCitation => R::ReviewLibrary,
                ErrorReason::UnknownStyle | ErrorReason::MissingKey => R::ChooseStyle,
                ErrorReason::UnknownOutput => R::ChooseOutput,
                ErrorReason::UnknownLocale => R::ChooseLocale,
                ErrorReason::DuplicateKey => R::ReviewLibrary,
                ErrorReason::AmbiguousKey => R::SearchReferences,
                ErrorReason::DamagedEntry => R::ReviewLibrary,
                ErrorReason::MissingFile | ErrorReason::LinkRefused => R::LocateFile,
                ErrorReason::FileReadTimeout => R::Retry,
                ErrorReason::OnlineOnlyFile => R::DownloadFile,
                ErrorReason::FileChanging | ErrorReason::FilePermission => R::Retry,
                ErrorReason::PdfChanged => R::Close,
                ErrorReason::ProjectName => R::RenameProject,
                ErrorReason::AppMissing | ErrorReason::NotIbis | ErrorReason::PageImagesUnavailable => R::UpgradeIbis,
                ErrorReason::NoAnswer | ErrorReason::NotTaken => R::Retry,
                ErrorReason::SettingsReadTimeout
                | ErrorReason::OnlineService
                | ErrorReason::OnlineOffline
                | ErrorReason::OnlineLimited => R::Retry,
                ErrorReason::OnlineActionsOff
                | ErrorReason::OnlineServiceOff
                | ErrorReason::UnpaywallEmailMissing
                | ErrorReason::LabCatalogueMissing => R::ReviewSettings,
                ErrorReason::OnlineNotFound
                | ErrorReason::OnlineDoiRegistry
                | ErrorReason::OnlineInput
                | ErrorReason::OnlinePath
                | ErrorReason::OnlineUnknownPrefix
                | ErrorReason::OnlineBib
                | ErrorReason::FileNotChosen
                | ErrorReason::OnlinePdf
                | ErrorReason::ImportFormat => R::EditInput,
                ErrorReason::OnlineZotero => R::OpenZotero,
                ErrorReason::AiAddingDisabled | ErrorReason::ZoteroAddAuthorization | ErrorReason::TokenRefused => {
                    R::ReviewSettings
                }
                ErrorReason::AdditionDuplicate | ErrorReason::ReferenceGone => R::SearchReferences,
                ErrorReason::AdditionChanged => R::ReviewLibrary,
                ErrorReason::NoLibraryChosen => R::ChooseLibrary,
                ErrorReason::ZoteroSharingOff => R::OpenZoteroSharingHelp,
                ErrorReason::ZoteroProfileNeeded | ErrorReason::ZoteroNotFound => R::ChooseLibrary,
                ErrorReason::ZoteroNeedsOpening | ErrorReason::ZoteroUpdateNeeded => R::OpenZotero,
                ErrorReason::ZoteroNoSpace => R::FreeDiskSpace,
                ErrorReason::ZoteroReferenceNeeded => R::SearchReferences,
                ErrorReason::ZoteroPdfMissing => R::ReviewLibrary,
                ErrorReason::ZoteroPdfChoiceNeeded => R::EditInput,
                ErrorReason::CsvTemplate | ErrorReason::UnknownFormat => R::ChooseLibrary,
                ErrorReason::LibraryCutShort => R::ReviewLibrary,
                ErrorReason::DuplicateRecord | ErrorReason::RejectedRecord => R::EditInput,
                ErrorReason::NoAttachmentText
                | ErrorReason::NoPdfText
                | ErrorReason::NoPdfReader
                | ErrorReason::PdfIndexing => R::ReviewLibrary,
                ErrorReason::AttachmentOutsideLibrary | ErrorReason::ShortcutsPermission => R::ReviewSettings,
                ErrorReason::NoSuchPages
                | ErrorReason::QuoteNotFound
                | ErrorReason::QuoteMultiplePages
                | ErrorReason::QuoteNeedsPdf => R::EditInput,
                ErrorReason::DestinationExists
                | ErrorReason::DestinationInUse
                | ErrorReason::DestinationChanged
                | ErrorReason::DestinationUnwritable
                | ErrorReason::DocumentCitations
                | ErrorReason::NoDocumentCitations => R::EditInput,
                ErrorReason::SourceNotFound | ErrorReason::SourceLibraryNeeded | ErrorReason::SourceLibraryNotFound => {
                    R::ChooseLibrary
                }
                ErrorReason::SourceManagerClosed | ErrorReason::SourceFailed => R::Retry,
                ErrorReason::SourcePermission => R::ReviewSettings,
                ErrorReason::ZoteroWebKeyNeeded
                | ErrorReason::ZoteroWebKeyRefused
                | ErrorReason::StoreLocked
                | ErrorReason::StoreUnavailable
                | ErrorReason::StoreDenied
                | ErrorReason::StoreAmbiguous
                | ErrorReason::StoreFailed => R::ReviewSettings,
                ErrorReason::ZoteroWebUnfinished | ErrorReason::ZoteroSilent => R::Retry,
                ErrorReason::SettingsInvalid => R::ReviewSettings,
                ErrorReason::SettingsUnavailable | ErrorReason::SharedBibUnread => R::Retry,
                ErrorReason::SharedBibAddress | ErrorReason::LabCatalogueAddress => R::EditInput,
                ErrorReason::SharedBibNotFound => R::ReviewSettings,
            };
            return RecoveryInfo::new(&format!("reason-{}", wire_name(reason)), recovery);
        }
        let recovery = match self.code {
            ErrorCode::Usage | ErrorCode::BadInput => R::EditInput,
            ErrorCode::NotFound => R::SearchReferences,
            ErrorCode::SourceUnavailable => R::Retry,
            ErrorCode::ResourceLimit => R::ReduceSelection,
            ErrorCode::NewerFormat => R::UpgradeIbis,
            ErrorCode::Internal => R::Retry,
            ErrorCode::TimedOut | ErrorCode::AlreadyDelivered | ErrorCode::Cancelled => R::None {
                reason: NoRecoveryReason::Cancelled,
            },
        };
        RecoveryInfo::new(&format!("error-{}", wire_name(self.code)), recovery)
    }
}

impl From<EngineError> for Problem {
    fn from(error: EngineError) -> Self {
        if let Some(citation) = error.citation_error {
            return citation.problem();
        }
        if let Some(refusal) = error.refusal {
            return Self {
                code: wire_name(refusal),
                info: error.recovery_info(),
            };
        }
        Self {
            code: error.reason.map_or_else(|| wire_name(error.code), wire_name),
            info: error.recovery_info(),
        }
    }
}

// One definition owns each wire code, message id and recovery. Audience and
// named-reference wording are attributes of that same catalogue message.
macro_rules! citation_diagnostics {
    ($($variant:ident => $code:literal, $recovery:expr;)*) => {
        /// Fixed diagnostics never contain source data, paths or request text.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        pub enum CitationError {
            $(#[serde(rename = $code)] $variant,)*
            /// A code from a newer engine is never treated as success.
            #[serde(other)]
            #[schemars(skip)]
            Unknown,
        }
        impl CitationError {
            pub const ALL: [Self; [$(stringify!($variant)),*].len()] = [$(Self::$variant,)*];
            fn is_count_limit(self) -> bool {
                matches!(self, Self::TooManyItems | Self::TooManyKeys | Self::TooManyRecords | Self::TooManyRecordItems | Self::TooManyReferences)
            }
            pub fn message_id(self) -> &'static str {
                if self.is_count_limit() {
                    return "problem-too-many-items";
                }
                match self {
                    $(Self::$variant => concat!("problem-", $code),)*
                    Self::Unknown => "error-internal",
                }
            }
            pub fn problem(self) -> Problem {
                let (code, recovery) = match self {
                    $(Self::$variant => ($code, $recovery),)*
                    Self::Unknown => ("unknown", Recovery::Retry),
                };
                // Contract 1 classifies these inputs separately; only their words are shared.
                let code = match self {
                    Self::TooManyKeys | Self::TooManyRecords | Self::TooManyRecordItems => wire_name(EngineError::citation(self).code),
                    _ => code.into(),
                };
                let mut info = RecoveryInfo::new(self.message_id(), recovery);
                if self.is_count_limit() {
                    info = info.argument("count", crate::syntax::MAX_CITATION_ITEMS.to_string());
                }
                Problem { code, info }
            }
        }
    }
}
citation_diagnostics! {
    EmptySelection => "empty-selection", Recovery::SelectReferences;
    TooManyItems => "too-many-items", Recovery::ReduceSelection;
    TooManyKeys => "too-many-keys", Recovery::EditInput;
    TooManyRecords => "too-many-records", Recovery::ReduceSelection;
    TooManyRecordItems => "too-many-record-items", Recovery::EditInput;
    TooManyReferences => "invalid-too-many-items", Recovery::ReduceSelection;
    InvalidLocator => "invalid-locator", Recovery::EditLocator;
    InvalidRichText => "invalid-rich-text", Recovery::EditCitation;
    OutputTooLarge => "output-too-large", Recovery::ReduceSelection;
    UnsupportedForm => "unsupported-form", Recovery::ChooseForm;
    MissingItem => "missing-item", Recovery::SelectReferences;
    ChangedItem => "changed-item", Recovery::SelectReferences;
    MissingKey => "missing-key", Recovery::ChooseStyle;
    MissingDetails => "missing-details", Recovery::ReviewLibrary;
    IncompleteNames => "incomplete-names", Recovery::ReviewLibrary;
    MissingDoi => "missing-doi", Recovery::ChooseOutput;
    AmbiguousKey => "ambiguous-key", Recovery::ChooseStyle;
    ConflictingKey => "conflicting-key", Recovery::ChooseStyle;
    InvalidKey => "invalid-key", Recovery::ChooseOutput;
    RisName => "ris-name", Recovery::ChooseOutput;
    UnsupportedOutput => "unsupported-output", Recovery::ChooseOutput;
    UnsupportedTimestamp => "unsupported-timestamp", Recovery::ChooseOutput;
    InvalidLocale => "invalid-locale", Recovery::ChooseLocale;
    Cancelled => "cancelled", Recovery::None { reason: NoRecoveryReason::Cancelled };
    FormatterUnavailable => "formatter-unavailable", Recovery::Retry;
    AnnotationMismatch => "annotation-mismatch", Recovery::SelectReferences;
    NotCitable => "not-citable", Recovery::SelectReferences;
    NotFromZotero => "not-from-zotero", Recovery::ChooseOutput;
}

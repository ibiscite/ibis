//! Versioned JSON responses and stable process outcomes. Diagnostics are codes,
//! never an arbitrary error string that might disclose source data.

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// The wire contract this engine speaks, the envelope's `ibis` field. It is
/// separate from the package version and from what a citation means.
pub const CONTRACT_VERSION: u8 = 1;

/// Literal wire constants keep contradictory envelopes unrepresentable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version;
impl Serialize for Version {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(CONTRACT_VERSION)
    }
}
impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if u8::deserialize(deserializer)? == CONTRACT_VERSION {
            Ok(Self)
        } else {
            Err(de::Error::custom("unsupported ibis envelope version"))
        }
    }
}
impl JsonSchema for Version {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "EnvelopeVersion".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "integer", "const": CONTRACT_VERSION})
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status<const OK: bool>;
impl<const OK: bool> Serialize for Status<OK> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(OK)
    }
}
impl<'de, const OK: bool> Deserialize<'de> for Status<OK> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? == OK {
            Ok(Self)
        } else {
            Err(de::Error::custom("contradictory ibis envelope status"))
        }
    }
}
impl<const OK: bool> JsonSchema for Status<OK> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        if OK {
            "SuccessStatus".into()
        } else {
            "FailureStatus".into()
        }
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "boolean", "const": OK})
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Success<T> {
    ibis: Version,
    ok: Status<true>,
    pub data: T,
    /// `error` contradicts success even though additive response fields are allowed.
    #[serde(
        rename = "error",
        default,
        skip_serializing,
        deserialize_with = "reject_contradiction"
    )]
    #[schemars(skip)]
    error: (),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Failure<E = EngineError> {
    ibis: Version,
    ok: Status<false>,
    pub error: E,
    #[serde(
        rename = "data",
        default,
        skip_serializing,
        deserialize_with = "reject_contradiction"
    )]
    #[schemars(skip)]
    data: (),
}

fn reject_contradiction<'de, D: Deserializer<'de>>(_: D) -> Result<(), D::Error> {
    Err(de::Error::custom("contradictory ibis envelope field"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Envelope<T, E = EngineError> {
    Success(Success<T>),
    Failure(Failure<E>),
}

impl<T> Envelope<T> {
    pub fn success(data: T) -> Self {
        Self::Success(Success {
            ibis: Version,
            ok: Status,
            data,
            error: (),
        })
    }
    pub fn failure(error: impl Into<EngineError>) -> Self {
        Self::failure_with(error.into())
    }
}

impl<T, E> Envelope<T, E> {
    pub fn failure_with(error: E) -> Self {
        Self::Failure(Failure {
            ibis: Version,
            ok: Status,
            error,
            data: (),
        })
    }
    pub fn data(&self) -> Option<&T> {
        match self {
            Self::Success(value) => Some(&value.data),
            Self::Failure(_) => None,
        }
    }
    pub fn error(&self) -> Option<&E> {
        match self {
            Self::Failure(value) => Some(&value.error),
            Self::Success(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    Usage,
    BadInput,
    NotFound,
    SourceUnavailable,
    ResourceLimit,
    NewerFormat,
    Internal,
    Cancelled,
    TimedOut,
    AlreadyDelivered,
}

/// Why a request failed, when the code alone cannot tell a caller what to change.
/// Front ends choose their words from it; they never guess a reason from the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorReason {
    /// Strict citation policy found losses, refusals or unhealthy evidence.
    StrictCitation,
    /// No style has the requested id; `styles` lists them.
    UnknownStyle,
    /// No output has the requested id; `outputs` lists them.
    UnknownOutput,
    /// The requested locale is not bundled; `styles` lists the locales.
    UnknownLocale,
    /// The key is repeated in a library, so every entry under it is skipped.
    DuplicateKey,
    /// The entry with this key is damaged, so it is skipped; the library's
    /// warnings say where and why.
    DamagedEntry,
    /// Several references share the key.
    AmbiguousKey,
    /// A key output needs a citation key this reference does not have.
    MissingKey,
    /// The selected library file was moved, renamed or removed.
    MissingFile,
    /// The library file did not finish reading in time: its disk or network
    /// drive stopped delivering data, or earlier reads of it are still stuck.
    FileReadTimeout,
    /// The library file's data is in the cloud and not on this computer;
    /// it must be downloaded before Ibis can read it.
    OnlineOnlyFile,
    /// The library file changed while it was read: it is still being saved.
    FileChanging,
    /// The PDF was replaced since this window opened it.
    PdfChanged,
    /// A project can't have this name: another has it, or it is empty, too
    /// long or has characters no one can see.
    ProjectName,
    /// The operating system did not let Ibis open the library file.
    FilePermission,
    /// The path goes through a link Ibis can't follow: it leaves this
    /// computer's disks, runs in a circle or ends at another kind of file.
    LinkRefused,
    /// The program started as the Ibis app does not exist.
    AppMissing,
    /// The program started as the Ibis app is not Ibis.
    NotIbis,
    /// The Ibis app started but did not confirm the request in time.
    NoAnswer,
    /// The app never took the editable citation, and can't any more: nothing went in.
    NotTaken,
    /// The app's library settings did not finish loading in time.
    SettingsReadTimeout,
    OnlineActionsOff,
    /// The online service a request needs is switched off.
    OnlineServiceOff,
    /// Unpaywall is switched on but has no email address to send.
    UnpaywallEmailMissing,
    /// The device has no usable lab catalogue to ask.
    LabCatalogueMissing,
    LabCatalogueAddress,
    OnlineService,
    /// The online service could not be reached: no connection, or no answer in time.
    OnlineOffline,
    /// The online service is limiting requests for now.
    OnlineLimited,
    OnlineNotFound,
    OnlineDoiRegistry,
    OnlineInput,
    /// The text looks like the path of a file, and a path never goes online.
    OnlinePath,
    /// An identifier of a kind Ibis can't look up, such as `gem:lamp`.
    OnlineUnknownPrefix,
    OnlinePdf,
    OnlineZotero,
    OnlineBib,
    /// An AI app named a file that isn't in the folder of one the person chose.
    FileNotChosen,
    AiAddingDisabled,
    AdditionDuplicate,
    AdditionChanged,
    /// The reference was deleted while a window still showed it.
    ReferenceGone,
    ZoteroAddAuthorization,
    /// The service refused the sign-in token: it is wrong, expired or lacks
    /// the scope the request needs.
    TokenRefused,
    /// No library was named, and the Ibis app here has none chosen.
    NoLibraryChosen,
    /// The person has not let the Mac's Shortcuts use what this needs, or it is gone.
    ShortcutsPermission,
    /// Zotero is running but does not let other applications read it.
    ZoteroSharingOff,
    /// The local Zotero installation predates Zotero 10.
    ZoteroUpdateNeeded,
    /// Zotero is closed and which profile to read is not settled; name one.
    ZoteroProfileNeeded,
    /// A closed read is unsafe or impossible here; opening Zotero is the fix.
    ZoteroNeedsOpening,
    /// No Zotero library is on this computer.
    ZoteroNotFound,
    /// Reading Zotero's database needs a temporary copy and there is no room for it.
    ZoteroNoSpace,
    /// This link needs a reference from a Zotero library.
    ZoteroReferenceNeeded,
    /// No PDF matched the requested Zotero attachment.
    ZoteroPdfMissing,
    /// The reference has several PDFs. The caller must choose one.
    ZoteroPdfChoiceNeeded,
    /// A CSV file's first row does not name the columns of Ibis's template.
    CsvTemplate,
    /// Nothing has the key in what was read, and a library was too large to read whole.
    LibraryCutShort,
    /// The file is not a library Ibis reads: its name and contents make no
    /// supported library format, or it is a folder, not text, or not reference data.
    UnknownFormat,
    /// Two records a request sends share an `id`, `1` and `"1"` included.
    DuplicateRecord,
    /// A record a request sends was not valid CSL-JSON, so none is cited.
    RejectedRecord,
    /// The attachment has no text Ibis can read: Zotero has not indexed it,
    /// it is a link, or its file is missing, damaged or one Ibis cannot read.
    NoAttachmentText,
    /// The PDF has no searchable text.
    NoPdfText,
    /// The part of Ibis that reads PDFs is missing.
    NoPdfReader,
    PdfIndexing,
    ImportFormat,
    /// The resolved attachment file is outside its library's folder, and
    /// this computer has not explicitly allowed reading it.
    AttachmentOutsideLibrary,
    /// The attachment has no text for the pages asked for, or its pages are
    /// not known; `attachments` says which.
    NoSuchPages,
    /// The words were not found together on a PDF page.
    QuoteNotFound,
    /// Only PDFs can supply a quotation with a verified physical page.
    QuoteNeedsPdf,
    /// The words occur on more than one PDF page.
    QuoteMultiplePages,
    /// This computer has no helper that draws PDF pages: only the Mac app has one.
    PageImagesUnavailable,
    /// Something is already where a pack of references was to be written;
    /// Ibis never replaces it.
    DestinationExists,
    /// The person chose to replace a file that holds their library or the
    /// document itself; Ibis never replaces either.
    DestinationInUse,
    /// Ibis wrote the `.bib` there and someone changed it since; Ibis never
    /// replaces their work.
    DestinationChanged,
    /// A pack of references could not be written there: the place is not an
    /// absolute path, its folder is missing or read-only, or the disk is full.
    DestinationUnwritable,
    /// A manuscript could not supply a complete list of resolved citation keys.
    DocumentCitations,
    /// No supported citation markers with keys were found in the manuscript.
    NoDocumentCitations,
    /// No built-in or explicitly configured adapter could be started.
    SourceNotFound,
    /// The reference manager must be open to be read.
    SourceManagerClosed,
    /// Several of the manager's libraries could be meant; name one.
    SourceLibraryNeeded,
    /// None of the manager's libraries has the name given.
    SourceLibraryNotFound,
    /// The operating system did not let Ibis ask the reference manager.
    SourcePermission,
    /// The source adapter did not read the library: it could not, it
    /// stopped, it took too long or its answer was not one Ibis accepts.
    SourceFailed,
    /// A zotero.org library needs the person's API key, and none is saved.
    ZoteroWebKeyNeeded,
    /// zotero.org refused the API key: it is wrong, was deleted, or may no
    /// longer read the library.
    ZoteroWebKeyRefused,
    StoreLocked,
    StoreUnavailable,
    StoreDenied,
    StoreAmbiguous,
    StoreFailed,
    /// zotero.org was still sending the library when Ibis stopped for now;
    /// the next sync carries on from there.
    ZoteroWebUnfinished,
    /// Zotero is open but didn't answer in time.
    ZoteroSilent,
    /// The app's settings file isn't valid JSON or isn't a settings file
    /// this version reads; Settings shows it and can reset it.
    SettingsInvalid,
    /// The app's settings couldn't be read or saved for a moment, such as
    /// while another Ibis saves them. Nothing changed.
    SettingsUnavailable,
    /// A shared bibliography has no copy on this computer yet, and opening
    /// a library never goes online by itself.
    SharedBibUnread,
    /// The text given for a shared bibliography is not a public `https`
    /// address without a user name or password in it.
    SharedBibAddress,
    /// The web address of a shared bibliography has nothing there, or only
    /// answers people who sign in.
    SharedBibNotFound,
}

/// A fixed database identifier, never a name supplied by an untrusted source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ZoteroTable {
    Version,
    Libraries,
    Groups,
    Items,
    ItemTypesCombined,
    FieldsCombined,
    ItemData,
    ItemDataValues,
    Creators,
    CreatorTypes,
    ItemCreators,
    DeletedItems,
    ItemNotes,
    ItemAttachments,
    Tags,
    ItemTags,
    Collections,
    CollectionItems,
    DeletedCollections,
}
impl ZoteroTable {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Version => "version",
            Self::Libraries => "libraries",
            Self::Groups => "groups",
            Self::Items => "items",
            Self::ItemTypesCombined => "itemTypesCombined",
            Self::FieldsCombined => "fieldsCombined",
            Self::ItemData => "itemData",
            Self::ItemDataValues => "itemDataValues",
            Self::Creators => "creators",
            Self::CreatorTypes => "creatorTypes",
            Self::ItemCreators => "itemCreators",
            Self::DeletedItems => "deletedItems",
            Self::ItemNotes => "itemNotes",
            Self::ItemAttachments => "itemAttachments",
            Self::Tags => "tags",
            Self::ItemTags => "itemTags",
            Self::Collections => "collections",
            Self::CollectionItems => "collectionItems",
            Self::DeletedCollections => "deletedCollections",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ErrorDetail {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<ZoteroTable>,
    /// The line of the library file that is in the way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<std::num::NonZeroU32>,
    /// The library was not changed, and the PDFs saved for it stay beside it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pdfs_stay: bool,
}

/// The fact that prevents a strict citation, retained for every client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum StrictCause {
    Loss {
        loss: super::Loss,
    },
    Refused {
        error: super::CitationError,
    },
    Source {
        code: ErrorCode,
        reason: Option<ErrorReason>,
    },
    SourceWarning,
}

/// Like every result, an error accepts fields it does not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "PresentedError")]
pub struct EngineError {
    pub code: ErrorCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ErrorReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<ErrorDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strict_cause: Option<StrictCause>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citation_error: Option<super::CitationError>,
    /// Why a write to a library refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<super::write::WriteProblem>,
}
#[derive(Serialize, JsonSchema)]
struct PresentedError {
    code: ErrorCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<ErrorReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<ErrorDetail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    strict_cause: Option<StrictCause>,
    #[serde(skip_serializing_if = "Option::is_none")]
    citation_error: Option<super::CitationError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refusal: Option<super::write::WriteProblem>,
    #[serde(flatten)]
    info: super::RecoveryInfo,
}
impl From<EngineError> for PresentedError {
    fn from(error: EngineError) -> Self {
        Self {
            code: error.code,
            reason: error.reason,
            detail: error.detail,
            strict_cause: error.strict_cause,
            citation_error: error.citation_error,
            refusal: error.refusal,
            info: error.recovery_info(),
        }
    }
}
impl JsonSchema for EngineError {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "EngineError".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        PresentedError::json_schema(generator)
    }
}
impl EngineError {
    pub const fn new(code: ErrorCode) -> Self {
        Self {
            code,
            reason: None,
            detail: None,
            strict_cause: None,
            citation_error: None,
            refusal: None,
        }
    }
    pub const fn because(code: ErrorCode, reason: ErrorReason) -> Self {
        Self {
            code,
            reason: Some(reason),
            detail: None,
            strict_cause: None,
            citation_error: None,
            refusal: None,
        }
    }
    pub const fn citation(error: super::CitationError) -> Self {
        Self {
            code: if matches!(
                error,
                super::CitationError::OutputTooLarge
                    | super::CitationError::TooManyItems
                    | super::CitationError::TooManyRecords
            ) {
                ErrorCode::ResourceLimit
            } else {
                ErrorCode::BadInput
            },
            citation_error: Some(error),
            ..Self::new(ErrorCode::BadInput)
        }
    }
}
impl From<super::write::WriteProblem> for EngineError {
    fn from(refusal: super::write::WriteProblem) -> Self {
        Self {
            refusal: Some(refusal),
            ..Self::new(refusal.code())
        }
    }
}
impl From<ErrorCode> for EngineError {
    fn from(code: ErrorCode) -> Self {
        Self::new(code)
    }
}

/// Values are the public process contract; JSON-RPC uses ErrorCode instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum ExitCode {
    Ok = 0,
    Findings = 1,
    Usage = 2,
    BadInput = 3,
    NotFound = 4,
    SourceUnavailable = 5,
    NewerFormat = 6,
    /// Something was sent, and not every file is known to have arrived.
    Unconfirmed = 7,
    Internal = 70,
    Cancelled = 130,
}
impl ExitCode {
    pub fn from_check(clean: bool) -> Self {
        if clean { Self::Ok } else { Self::Findings }
    }

    pub const ALL: [Self; 10] = [
        Self::Ok,
        Self::Findings,
        Self::Usage,
        Self::BadInput,
        Self::NotFound,
        Self::SourceUnavailable,
        Self::NewerFormat,
        Self::Unconfirmed,
        Self::Internal,
        Self::Cancelled,
    ];
    pub const fn value(self) -> u8 {
        self as u8
    }
    /// What `ibis --help` and the command line guide say each code means.
    pub const fn meaning(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Findings => "findings",
            Self::Usage => "usage",
            Self::BadInput => "bad input",
            Self::NotFound => "not found",
            Self::SourceUnavailable => "source unavailable, resource limit or timed out",
            Self::NewerFormat => "newer format",
            Self::Unconfirmed => "sent, but not confirmed",
            Self::Internal => "internal",
            Self::Cancelled => "cancelled or already delivered",
        }
    }
}
impl ErrorCode {
    pub const ALL: [Self; 10] = [
        Self::Usage,
        Self::BadInput,
        Self::NotFound,
        Self::SourceUnavailable,
        Self::ResourceLimit,
        Self::NewerFormat,
        Self::Internal,
        Self::Cancelled,
        Self::TimedOut,
        Self::AlreadyDelivered,
    ];
    pub const fn exit_code(self) -> ExitCode {
        match self {
            Self::Usage => ExitCode::Usage,
            Self::BadInput => ExitCode::BadInput,
            Self::NotFound => ExitCode::NotFound,
            Self::SourceUnavailable | Self::ResourceLimit => ExitCode::SourceUnavailable,
            Self::NewerFormat => ExitCode::NewerFormat,
            Self::Internal => ExitCode::Internal,
            Self::TimedOut => ExitCode::SourceUnavailable,
            Self::AlreadyDelivered | Self::Cancelled => ExitCode::Cancelled,
        }
    }
}

impl From<ExitCode> for u8 {
    fn from(code: ExitCode) -> Self {
        code.value()
    }
}
impl TryFrom<u8> for ExitCode {
    type Error = &'static str;
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|code| code.value() == value)
            .ok_or("unknown ibis exit code")
    }
}
impl JsonSchema for ExitCode {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ExitCode".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "integer", "enum": [0,1,2,3,4,5,6,7,70,130]})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn exact_envelope_and_error_round_trips() -> Result<(), Box<dyn std::error::Error>> {
        for data in [Value::Null, json!([]), json!({"items": []}), json!("文字 العربية")] {
            let envelope = Envelope::success(data.clone());
            let wire = serde_json::to_value(&envelope)?;
            assert_eq!(wire, json!({"ibis":1,"ok":true,"data":data}));
            assert_eq!(serde_json::from_value::<Envelope<Value>>(wire)?, envelope);
        }
        for code in ErrorCode::ALL {
            let envelope = Envelope::<Value>::failure(code);
            assert_eq!(
                serde_json::from_value::<Envelope<Value>>(serde_json::to_value(&envelope)?)?,
                envelope
            );
        }
        for code in ExitCode::ALL {
            assert_eq!(serde_json::from_value::<ExitCode>(serde_json::to_value(code)?)?, code);
        }
        assert!(serde_json::from_value::<ExitCode>(json!(8)).is_err());
        assert_eq!(ExitCode::ALL.map(ExitCode::value), [0, 1, 2, 3, 4, 5, 6, 7, 70, 130]);
        assert_eq!(
            ErrorCode::ALL.map(|code| code.exit_code().value()),
            [2, 3, 4, 5, 5, 6, 70, 130, 5, 130]
        );
        Ok(())
    }

    #[test]
    fn contradictory_and_future_envelopes_are_refused() {
        for wire in [
            json!({"ibis":2,"ok":true,"data":[]}),
            json!({"ibis":1,"ok":false,"data":[]}),
            json!({"ibis":1,"ok":true,"error":{"code":"internal"}}),
            json!({"ibis":1,"ok":true,"data":[],"error":{"code":"internal"}}),
            json!({"ibis":1,"ok":false,"error":{"code":"unknown"}}),
            json!({"ibis":1,"ok":true}),
        ] {
            assert!(serde_json::from_value::<Envelope<Value>>(wire).is_err());
        }
    }
}

//! Supported tool validation outcomes: words and arguments stay in the catalogue.
use ibis_core::contract::{ErrorCode, Problem, Recovery as R, RecoveryInfo};

#[derive(serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ToolProblem {
    Arguments,
    UnknownArgument,
    Query,
    SearchFilter,
    Limit,
    Shorthand,
    Reference,
    StaleReference,
    Items,
    App,
    KeepOrder,
    Strict,
    OutputChoice,
    Format,
    CitationFormat,
    Style,
    Locale,
    KeyLocale,
    Form,
    HiddenCitation,
    RecordsOrItems,
    RecordsOrder,
    Records,
    Item,
    Text,
    Locator,
    OmitAuthor,
    EmptyOutput,
    NumberMinimum,
    NoLibrary,
    AttachmentText,
    Highlights,
    Paused,
    Disconnected,
    SavedThenOff,
    SearchDisabled,
    OutputsDisabled,
    Writes,
    Busy,
    ManuscriptKind,
    ManuscriptPath,
    Quotation,
    QuotationLocator,
    QuotationLost,
    Affix,
    Set,
    BibPath,
    Target,
    Project,
    NoProject,
}
impl ToolProblem {
    pub(super) fn problem(self, args: &[(&str, &str)]) -> (ErrorCode, Problem) {
        let (code, recovery) = match self {
            Self::Busy => (ErrorCode::SourceUnavailable, R::Retry),
            Self::NoLibrary => (ErrorCode::SourceUnavailable, R::ChooseLibrary),
            Self::AttachmentText
            | Self::Highlights
            | Self::Writes
            | Self::NoProject
            | Self::Paused
            | Self::Disconnected
            | Self::SavedThenOff
            | Self::SearchDisabled
            | Self::OutputsDisabled => (ErrorCode::SourceUnavailable, R::ReviewSettings),
            Self::StaleReference => (ErrorCode::NotFound, R::SearchReferences),
            Self::Query => (ErrorCode::BadInput, R::EditInput),
            Self::CitationFormat
            | Self::Format
            | Self::Style
            | Self::OutputChoice
            | Self::KeyLocale
            | Self::EmptyOutput
            | Self::QuotationLost => (ErrorCode::BadInput, R::ChooseStyle),
            Self::Locale => (ErrorCode::BadInput, R::ChooseLocale),
            Self::Locator | Self::QuotationLocator => (ErrorCode::BadInput, R::EditLocator),
            Self::Arguments
            | Self::UnknownArgument
            | Self::Limit
            | Self::Shorthand
            | Self::SearchFilter
            | Self::Reference
            | Self::Items
            | Self::App
            | Self::KeepOrder
            | Self::Strict
            | Self::Form
            | Self::HiddenCitation
            | Self::RecordsOrItems
            | Self::RecordsOrder
            | Self::Records
            | Self::Item
            | Self::Text
            | Self::Affix
            | Self::OmitAuthor
            | Self::NumberMinimum
            | Self::ManuscriptKind
            | Self::ManuscriptPath
            | Self::Quotation
            | Self::Set
            | Self::BibPath
            | Self::Target
            | Self::Project => (ErrorCode::BadInput, R::EditInput),
        };
        let name = serde_json::to_value(self)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        let mut info = RecoveryInfo::new(&format!("mcp-error-{name}"), recovery);
        for (name, value) in args {
            info = info.argument(name, *value);
        }
        (
            code,
            Problem {
                code: format!("invalid-{name}"),
                info,
            },
        )
    }
}

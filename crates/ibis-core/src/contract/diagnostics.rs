//! One offline diagnostics report a person can paste into a bug report,
//! instead of telemetry. Every field is a fixed code, a number, a flag or a
//! [`Token`], so no library text, citation, key, title or path can be carried:
//! a type with a free string field does not belong here.
use super::{ErrorCode, ErrorReason, LibraryKind};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

mod text;
pub use text::{code_name, render, render_unreachable, render_unreachable_json};

/// A short identifier from a fixed alphabet: a version, a build, an app's
/// bundle id, an error domain or code. Anything else, such as a path or a
/// sentence, is replaced by [`Token::REDACTED`] when it is made or read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Token(String);

impl Token {
    pub const REDACTED: &'static str = "redacted";
    const MAX_LEN: usize = 64;

    pub fn new(value: &str) -> Self {
        let allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'+');
        let valid = !value.is_empty() && value.len() <= Self::MAX_LEN && value.bytes().all(allowed);
        Self(if valid { value } else { Self::REDACTED }.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Token {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(|value| Self::new(&value))
    }
}

impl JsonSchema for Token {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "DiagnosticToken".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "description": "Letters, digits and . _ - + only, at most 64; anything else reads as `redacted`.",
            "pattern": "^[A-Za-z0-9._+-]{1,64}$",
        })
    }
}

impl std::fmt::Display for Token {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// An engine method's wire name, such as `picker/forms`. Made only from the
/// engine's own names, never from input; a read name of any other shape is
/// replaced by [`Token::REDACTED`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MethodName(std::borrow::Cow<'static, str>);

impl MethodName {
    pub const fn of(name: &'static str) -> Self {
        Self(std::borrow::Cow::Borrowed(name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for MethodName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        let word = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'-');
        let valid = name.len() <= 40 && name.split('/').count() <= 2 && name.split('/').all(word);
        Ok(Self(if valid { name } else { Token::REDACTED.to_owned() }.into()))
    }
}

impl JsonSchema for MethodName {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "DiagnosticMethod".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type": "string", "pattern": "^[a-z-]+(/[a-z-]+)?$"})
    }
}

impl std::fmt::Display for MethodName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// What a shell asks for: the report, with the facts only it knows.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticsRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<ShellFacts>,
}

/// The facts a native shell holds and the engine cannot see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShellFacts {
    pub system: ShellSystem,
    pub app_version: Token,
    pub app_build: Token,
    pub os_version: Token,
    /// The last reason the shell could not reach an engine, as its code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connection_error: Option<Token>,
    /// Whether the system lets Ibis paste (Accessibility on macOS).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paste_permission: Option<bool>,
    /// Whether another app holds secure keyboard entry, which blocks pasting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secure_input: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut_registered: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates: Option<UpdateFacts>,
    /// The latest deliveries, newest first, at most [`MAX_DELIVERIES`].
    #[serde(default)]
    pub deliveries: Vec<DeliveryFact>,
}

/// Deliveries a report keeps; a shell sending more is cut to these.
pub const MAX_DELIVERIES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ShellSystem {
    Macos,
    Windows,
    Linux,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UpdateFacts {
    /// An update is downloaded and waits for Ibis to be idle.
    pub staged: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_failure: Option<UpdateFailure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_grant_check: Option<UpdateGrantCheck>,
}

/// The updater's last failure, as its error domain and number only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UpdateFailure {
    pub domain: Token,
    pub code: i64,
    pub at_ms: u64,
}

/// Whether the paste permission survived the last update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UpdateGrantCheck {
    pub from_build: Token,
    pub to_build: Token,
    /// Unknown when the build that updated did not record it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<bool>,
    pub after: bool,
    pub at_ms: u64,
}

/// One delivery: which app it went to and how it ended. Never its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DeliveryFact {
    pub app: Token,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<Token>,
    pub outcome: DeliveryOutcome,
}

/// How a delivery ended: pasted, copied for one of these reasons, or failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DeliveryOutcome {
    Pasted,
    Copied,
    PasteOff,
    NoTarget,
    CopyOnly,
    TargetChanged,
    SecureField,
    SecureInput,
    PasteUnavailable,
    NoPermission,
    AccessibilityRequired,
    SelectionNotShown,
    ClipboardChanged,
    Failed,
}

/// What a person sends the project from Help: a problem or an idea.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FeedbackKind {
    Problem,
    Idea,
}

/// Ask for the public page where a person writes feedback. Only the shell's
/// system version travels, as a [`Token`]; the engine adds its own version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeedbackRequest {
    pub kind: FeedbackKind,
    /// The system's version as the shell reads it, for systems whose version
    /// the engine cannot read itself (Windows).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_version: Option<Token>,
}

/// The new-issue page, its form filled with the version and the system and
/// nothing else, for the shell to open in the browser. The person reads
/// everything before sending it, and nothing leaves until they do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FeedbackLink {
    pub url: String,
}

/// The new-issue page of `repository` for `kind`, with the issue form's
/// `version` and `os` fields filled in. Ideas carry the version only.
pub fn feedback_url(repository: &str, kind: FeedbackKind, version: &str, system: &str) -> String {
    let template = match kind {
        FeedbackKind::Problem => "bug_report.yml",
        FeedbackKind::Idea => "feature_request.yml",
    };
    let version = format!("Ibis {version}");
    let mut fields = vec![("template", template), ("version", version.as_str())];
    if kind == FeedbackKind::Problem && !system.is_empty() {
        fields.push(("os", system));
    }
    let base = format!("{}/issues/new", repository.trim_end_matches('/'));
    url::Url::parse_with_params(&base, fields).map_or(base, String::from)
}

/// The report: typed for tools, and `text` for a person to paste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiagnosticsReport {
    pub build: BuildIdentity,
    pub engine: AnsweringEngine,
    pub checks: Vec<DiagnosticCheck>,
    /// The libraries this engine has open, in its order.
    pub sources: Vec<SourceDiagnostic>,
    /// The latest refusals this engine answered, newest first.
    pub problems: Vec<ProblemNote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<ShellFacts>,
    /// The same report as plain text, one fact per line.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BuildIdentity {
    pub version: Token,
    pub contract: u64,
    /// Operating system and processor the engine was built for.
    pub platform: Token,
}

/// Which engine answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AnsweringEngine {
    /// The shared engine every Ibis process on this account uses.
    Daemon,
    /// The shell's own engine, started when the shared one could not be.
    Private,
    /// The engine inside the command that printed this report.
    InProcess,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiagnosticCheck {
    pub check: CheckName,
    pub status: CheckStatus,
    pub code: Token,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CheckName {
    Settings,
    /// Whether the libraries to check could be found, such as the app's settings naming them.
    Libraries,
    LibraryIds,
    /// Whether the app's source-adapter settings name only approved programs.
    SourceAdapters,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CheckStatus {
    Ok,
    Findings,
    Failed,
    NotChecked,
}

/// One open library, by kind and number, never by name, path or id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SourceDiagnostic {
    pub kind: LibraryKind,
    pub status: CheckStatus,
    pub references: u64,
    /// How Zotero was read, for a Zotero library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zotero_read: Option<ZoteroRead>,
    /// Warnings by code, with how many of each.
    pub warnings: Vec<WarningCount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_error: Option<ProblemCode>,
    /// When it was last read; absent when it was never read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at_ms: Option<u64>,
    /// Why it was not read, such as `library-missing`; then the counts are zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<Token>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ZoteroRead {
    /// From the running Zotero's local API.
    Live,
    /// From Zotero's database: it is closed, or runs with its local API off.
    Closed,
    /// From what Ibis saved at its last read, until Zotero answers.
    Cached,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WarningCount {
    pub code: Token,
    pub count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProblemCode {
    pub code: ErrorCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ErrorReason>,
}

/// One refusal: which method, and its `Problem` code. Never its message,
/// arguments or the item it was about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProblemNote {
    pub method: MethodName,
    pub code: Token,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_keeps_identifiers_and_redacts_anything_else() {
        for kept in [
            "com.example.writer",
            "0.9.0-nightly.20261202",
            "SUSparkleErrorDomain",
            "26.1",
        ] {
            assert_eq!(Token::new(kept).as_str(), kept);
        }
        for refused in [
            "",
            "/Users/someone/library.bib",
            "Invented Title",
            "a\nb",
            &"x".repeat(65),
        ] {
            assert_eq!(Token::new(refused).as_str(), Token::REDACTED, "{refused:?}");
        }
        let read: Token = serde_json::from_str(r#""C:\\Users\\someone""#).unwrap();
        assert_eq!(read.as_str(), Token::REDACTED);
        let method: MethodName = serde_json::from_str(r#""picker/forms""#).unwrap();
        assert_eq!(method.as_str(), "picker/forms");
        let path: MethodName = serde_json::from_str(r#""/home/someone/notes""#).unwrap();
        assert_eq!(path.as_str(), Token::REDACTED);
    }

    #[test]
    fn feedback_opens_the_issue_form_with_only_the_version_and_system() {
        let repository = "https://github.com/ibiscite/ibis";
        assert_eq!(
            feedback_url(
                repository,
                FeedbackKind::Problem,
                "0.4.2-nightly.20261211",
                "Ubuntu 26.04 LTS (GNOME, wayland)"
            ),
            "https://github.com/ibiscite/ibis/issues/new?template=bug_report.yml&version=Ibis+0.4.2-nightly.20261211&os=Ubuntu+26.04+LTS+%28GNOME%2C+wayland%29"
        );
        assert_eq!(
            feedback_url(repository, FeedbackKind::Idea, "0.4.2", "macOS 26.1"),
            "https://github.com/ibiscite/ibis/issues/new?template=feature_request.yml&version=Ibis+0.4.2"
        );
        assert_eq!(
            feedback_url(repository, FeedbackKind::Problem, "0.4.2", ""),
            "https://github.com/ibiscite/ibis/issues/new?template=bug_report.yml&version=Ibis+0.4.2"
        );
    }
}

//! Preview what the production readers would accept, without registering a
//! library or touching either the source file or an import destination.
use super::{Cancellation, DispatchResult, Engine, sources};
use ibis_core::contract::{EngineError, ErrorCode, ExitCode, Language, placeholder_citation_key};
use ibis_sources::{LoadedLibrary, SourceWarning, WarningCause, WarningCode, adapter};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MAX_REJECTIONS: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportPreflightRequest {
    pub file: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ImportPreflight {
    pub name: String,
    pub accepted: usize,
    pub rejected: usize,
    pub complete: bool,
    pub rejections: Vec<ImportRejection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ImportRejection {
    pub entry: Option<String>,
    pub line: Option<usize>,
    pub reason: ImportRejectionReason,
    pub field: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ImportRejectionReason {
    DuplicateKey,
    PlaceholderKey,
    TooLarge,
    Invalid { cause: WarningCause },
}

impl Engine {
    pub(crate) fn import_preflight(&self, path: &Path, cancel: &Cancellation) -> Result<ImportPreflight, EngineError> {
        if !path.is_absolute() {
            return Err(ErrorCode::BadInput.into());
        }
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        let (loaded, bibtex) = match extension.as_deref() {
            Some("bib" | "bibtex" | "biblatex" | "ris") => (
                ibis_sources::inspect_import(path, &|| cancel.is_cancelled()).map_err(sources::source_error)?,
                extension.as_deref() != Some("ris"),
            ),
            Some("xml") => {
                let reader = adapter::SourceAdapter::find(adapter::ENDNOTE, self.built_in_sources.as_deref(), None)
                    .map_err(sources::adapter_error)?;
                let path = path.to_str().ok_or(ErrorCode::BadInput)?;
                (
                    reader
                        .read(Some(path), &|| cancel.is_cancelled())
                        .map_err(sources::adapter_error)?
                        .loaded,
                    false,
                )
            }
            _ => {
                return Err(EngineError::because(
                    ErrorCode::BadInput,
                    ibis_core::contract::ErrorReason::ImportFormat,
                ));
            }
        };
        cancel.check()?;
        let mut report = inspect(loaded, bibtex);
        report.name = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        Ok(report)
    }
}

fn inspect(loaded: LoadedLibrary, bibtex: bool) -> ImportPreflight {
    use ImportRejectionReason::*;
    let records = loaded.snapshot.objects();
    let mut report = ImportPreflight {
        name: String::new(),
        accepted: 0,
        rejected: 0,
        complete: !loaded.cut_short,
        rejections: Vec::new(),
    };
    let mut keys = HashMap::<String, usize>::new();
    if bibtex {
        for key in loaded.duplicate_keys.keys() {
            keys.insert(key.to_ascii_lowercase(), 2);
        }
        for record in records.iter().filter_map(|object| object.object.as_record()) {
            if let Some(key) = record.citation_keys.first() {
                *keys.entry(key.value.to_ascii_lowercase()).or_default() += 1;
            }
        }
    }
    let warn = |warning: SourceWarning| {
        let reason = match warning.code {
            WarningCode::DuplicateKey => DuplicateKey,
            WarningCode::Syntax if warning.cause != Some(WarningCause::StringDefinition) => Invalid {
                cause: warning.cause.unwrap_or(WarningCause::Unreadable),
            },
            WarningCode::WorkLimit if !loaded.cut_short && warning.line.is_some() => TooLarge,
            _ => return None,
        };
        Some(ImportRejection {
            entry: warning
                .entry
                .or(warning.key.filter(|key| bibtex || !key.starts_with("ris:"))),
            line: warning.line,
            reason,
            field: warning.field,
        })
    };
    for issue in loaded.warnings.into_iter().filter_map(warn) {
        report.reject(issue);
    }
    for record in records.iter().filter_map(|object| object.object.as_record()) {
        let key = record
            .citation_keys
            .first()
            .map(|key| key.value.as_str())
            .filter(|_| bibtex);
        let reason = key.and_then(|key| {
            if placeholder_citation_key(key) {
                Some(PlaceholderKey)
            } else if keys.get(&key.to_ascii_lowercase()).is_some_and(|count| *count > 1) {
                Some(DuplicateKey)
            } else {
                None
            }
        });
        if let Some(reason) = reason {
            report.reject(ImportRejection {
                entry: key.map(|key| key.chars().take(256).collect()),
                line: None,
                reason,
                field: None,
            });
        } else {
            report.accepted += 1;
        }
    }
    report.rejections.sort_by_key(|row| row.line.unwrap_or(usize::MAX));
    report
}

impl ImportPreflight {
    fn reject(&mut self, rejection: ImportRejection) {
        self.rejected += 1;
        if self.rejections.len() < MAX_REJECTIONS {
            self.rejections.push(rejection);
        }
    }

    pub(crate) fn summary(&self, lang: Language) -> String {
        let mut summary = crate::catalogue::say(
            lang,
            "import-preflight-count",
            &[
                ("accepted", &self.accepted.to_string()),
                ("rejected", &self.rejected.to_string()),
            ],
        );
        if self.rejected > self.rejections.len() {
            summary.push('\n');
            summary.push_str(&crate::catalogue::say(
                lang,
                "import-preflight-more",
                &[("count", &(self.rejected - self.rejections.len()).to_string())],
            ));
        }
        if !self.complete {
            summary.push('\n');
            summary.push_str(&crate::catalogue::say(lang, "import-preflight-incomplete", &[]));
        }
        summary
    }
}

impl ImportRejection {
    pub(crate) fn label(&self, lang: Language) -> String {
        let line = self
            .line
            .map(|line| crate::catalogue::say(lang, "import-preflight-line", &[("line", &line.to_string())]));
        let entry = self
            .entry
            .as_deref()
            .map(|entry| entry.split_whitespace().collect::<Vec<_>>().join(" "));
        let label = entry.into_iter().chain(line).collect::<Vec<_>>().join(" · ");
        if label.is_empty() {
            crate::catalogue::say(lang, "import-preflight-entry", &[])
        } else {
            label
        }
    }

    pub(crate) fn explanation(&self, lang: Language) -> String {
        use ImportRejectionReason::*;
        let id = match self.reason {
            DuplicateKey => "import-preflight-duplicate".into(),
            PlaceholderKey => "import-preflight-placeholder".into(),
            TooLarge => "import-preflight-too-large".into(),
            Invalid { cause } => {
                let code = serde_json::to_value(cause).unwrap_or_default();
                format!("cause-{}", code.as_str().unwrap_or("unreadable"))
            }
        };
        let reason = crate::catalogue::say(lang, &id, &[]);
        self.field
            .as_ref()
            .map_or_else(|| reason.clone(), |field| format!("{reason} ({field})"))
    }
}

pub(crate) fn answer(
    engine: &Engine,
    request: ImportPreflightRequest,
    cancel: &Cancellation,
) -> Result<DispatchResult<ImportPreflight>, EngineError> {
    let data = engine.import_preflight(&request.file, cancel)?;
    let lang = Language::default();
    let mut report = vec![data.summary(lang)];
    report.extend(
        data.rejections
            .iter()
            .map(|row| format!("{} · {}", row.label(lang), row.explanation(lang))),
    );
    let exit_code = if data.rejected > 0 || !data.complete {
        ExitCode::Findings
    } else {
        ExitCode::Ok
    };
    DispatchResult {
        data,
        text: Some(report.join("\n")),
        exit_code,
        source_findings: false,
    }
    .bounded()
}

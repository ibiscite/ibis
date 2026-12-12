//! Why a library could not be opened or used, kept as values so that
//! decisions never depend on the wording shown to the user.

use std::fmt;

use ibis_core::contract::{
    EngineError, ErrorCode, ErrorReason, NoRecoveryReason, Problem, Recovery as R, RecoveryInfo,
};

/// Why a library could not be read or installed: the engine's own error, kept
/// with what was asked of it. Text is made only for the interface and the log,
/// from fixed messages without paths or content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// Opening a library file failed.
    File(EngineError),
    /// Reading the open library file again failed.
    FileRefresh(EngineError),
    /// Reading Zotero failed.
    Zotero(EngineError),
    /// Reading zotero.org failed.
    ZoteroWeb(EngineError),
    /// The file dialog returned something that is not a local file.
    NotLocal,
    /// The background load ended without a result.
    Stopped,
}

impl LoadError {
    /// A file has no readable snapshot.
    pub const FILE_UNAVAILABLE: Self = Self::File(EngineError::new(ErrorCode::SourceUnavailable));
    /// A file could not be read in time, or too many reads of it are still running.
    pub const FILE_TIMED_OUT: Self = Self::File(EngineError::because(
        ErrorCode::SourceUnavailable,
        ErrorReason::FileReadTimeout,
    ));
    const ZOTERO_UNAVAILABLE: Self = Self::Zotero(EngineError::new(ErrorCode::SourceUnavailable));

    /// The failure as a problem, whose message is the one `message_id` names.
    pub fn problem(self) -> Problem {
        let id = self.message_id();
        match self {
            Self::File(error) | Self::FileRefresh(error) => {
                let mut problem: Problem = error.into();
                if error.reason.is_none() && matches!(error.code, ErrorCode::BadInput | ErrorCode::ResourceLimit) {
                    problem.info = RecoveryInfo::new(&problem.info.message.id, R::ChooseLibrary);
                }
                problem.info.message.id = id.into();
                problem
            }
            Self::ZoteroWeb(error) => {
                let mut problem: Problem = error.into();
                if error.reason.is_none() {
                    problem.info = RecoveryInfo::new(&problem.info.message.id, R::Retry);
                }
                problem.info.message.id = id.into();
                problem
            }
            Self::Zotero(error) => {
                let mut problem: Problem = error.into();
                if error.reason.is_none() && error.code == ErrorCode::NotFound {
                    problem.info = RecoveryInfo::new(&problem.info.message.id, R::ChooseLibrary);
                }
                problem.info.message.id = id.into();
                problem
            }
            Self::NotLocal => Problem {
                code: "not-local".into(),
                info: RecoveryInfo::new("app-library-not-local", R::ChooseLibrary),
            },
            Self::Stopped => Problem {
                code: "cancelled".into(),
                info: RecoveryInfo::new(
                    "app-command-cancelled",
                    R::None {
                        reason: NoRecoveryReason::Cancelled,
                    },
                ),
            },
        }
    }

    pub(super) fn file(error: EngineError) -> Self {
        Self::stopped_or(error, Self::File)
    }
    pub(super) fn file_refresh(error: EngineError) -> Self {
        Self::stopped_or(error, Self::FileRefresh)
    }
    fn stopped_or(error: EngineError, failed: fn(EngineError) -> Self) -> Self {
        if error.code == ErrorCode::Cancelled {
            Self::Stopped
        } else {
            failed(error)
        }
    }

    /// Whether the references already loaded are still searched after this
    /// failure. Zotero's references stay through any failure.
    pub fn retains(self, has_references: bool, zotero: bool) -> bool {
        has_references
            && (zotero
                || match self {
                    Self::File(error) => crate::health::retains(&error, false),
                    Self::FileRefresh(error) => crate::health::retains(&error, true),
                    Self::Zotero(_) | Self::ZoteroWeb(_) => true,
                    Self::NotLocal | Self::Stopped => false,
                })
    }

    pub(super) fn with_snapshot_context(self, has_references: bool, zotero: bool) -> String {
        if self.retains(has_references, zotero) {
            // A reason is a whole sentence; here it leads into the rest.
            crate::catalogue::say(
                None,
                "app-library-kept",
                &[("error", self.to_string().trim_end_matches('.'))],
            )
        } else {
            self.to_string()
        }
    }

    /// The catalogue message that says what went wrong.
    pub fn message_id(self) -> &'static str {
        match self {
            Self::File(error) | Self::FileRefresh(error) => match (self, error.code) {
                _ if error.reason == Some(ErrorReason::MissingFile) => "app-library-file-moved",
                _ if error.reason == Some(ErrorReason::FileReadTimeout) => "app-library-file-timed-out",
                // The only words that ask for a download: the reader saw the file is online-only.
                _ if error.reason == Some(ErrorReason::OnlineOnlyFile) => "app-library-file-online-only",
                _ if error.reason == Some(ErrorReason::FileChanging) => "app-library-file-changing",
                _ if error.reason == Some(ErrorReason::FilePermission) => "app-library-file-permission",
                (_, ErrorCode::SourceUnavailable) => "app-library-file-unavailable",
                _ if error.reason == Some(ErrorReason::CsvTemplate) => "reason-csv-template",
                _ if error.reason == Some(ErrorReason::UnknownFormat) => "reason-unknown-format",
                (Self::File(_), ErrorCode::BadInput) => "app-library-file-invalid",
                (Self::File(_), ErrorCode::ResourceLimit) => "app-library-file-too-large",
                (_, ErrorCode::BadInput) => "app-library-file-unfinished",
                (_, ErrorCode::ResourceLimit) => "app-library-work-limit",
                _ => "app-library-file-not-utf8",
            },
            Self::Zotero(error) => match (error.reason, error.code) {
                (Some(ErrorReason::ZoteroUpdateNeeded), _) => "reason-zotero-update-needed",
                (Some(ErrorReason::ZoteroSharingOff), _) => "app-library-zotero-sharing-off",
                (Some(ErrorReason::ZoteroProfileNeeded), _) => "app-library-zotero-profile-needed",
                (Some(ErrorReason::ZoteroNeedsOpening), _) => "app-library-zotero-closed",
                (Some(ErrorReason::ZoteroNotFound), _) => "app-library-zotero-not-found",
                (Some(ErrorReason::ZoteroNoSpace), _) => "app-library-zotero-no-space",
                (_, ErrorCode::Cancelled) => "app-library-zotero-cancelled",
                (_, ErrorCode::ResourceLimit) => "app-library-zotero-work-limit",
                (_, ErrorCode::NewerFormat) => "app-library-zotero-newer",
                (_, ErrorCode::NotFound) => "app-library-zotero-group-not-found",
                _ => "app-library-zotero-try-again",
            },
            Self::ZoteroWeb(error) => match (error.reason, error.code) {
                (Some(ErrorReason::ZoteroWebKeyNeeded), _) => "app-library-zotero-web-key-needed",
                (Some(ErrorReason::ZoteroWebKeyRefused), _) => "app-library-zotero-web-key-refused",
                (Some(ErrorReason::ZoteroWebKeyStore), _) => "app-library-zotero-web-key-store",
                (Some(ErrorReason::ZoteroWebUnfinished), _) => "app-library-zotero-web-unfinished",
                (Some(ErrorReason::OnlineOffline), _) => "app-library-zotero-web-offline",
                (Some(ErrorReason::OnlineLimited), _) => "app-library-zotero-web-busy",
                (_, ErrorCode::NotFound) => "app-library-zotero-web-not-found",
                (_, ErrorCode::Cancelled) => "app-library-zotero-cancelled",
                (_, ErrorCode::ResourceLimit) => "app-library-zotero-work-limit",
                _ => "app-library-zotero-web-try-again",
            },
            Self::NotLocal => "app-library-not-local",
            Self::Stopped => "app-library-stopped",
        }
    }

    /// The failure a source without an answer in time reports.
    pub(super) fn unavailable(zotero: bool) -> Self {
        if zotero {
            Self::ZOTERO_UNAVAILABLE
        } else {
            Self::FILE_TIMED_OUT
        }
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::catalogue::say(None, self.message_id(), &[]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every value a code can take, from its own schema.
    fn every<T: schemars::JsonSchema + serde::de::DeserializeOwned>() -> Vec<T> {
        let schema = serde_json::to_value(schemars::schema_for!(T)).unwrap_or_default();
        let values = schema["enum"].as_array().cloned().or_else(|| {
            schema["oneOf"]
                .as_array()
                .map(|variants| variants.iter().map(|variant| variant["const"].clone()).collect())
        });
        let values: Vec<T> = values
            .unwrap_or_default()
            .into_iter()
            .filter_map(|value| serde_json::from_value(value).ok())
            .collect();
        assert!(!values.is_empty(), "the schema lists its values");
        values
    }

    #[test]
    fn a_file_without_an_answer_in_time_never_asks_for_a_download() {
        // The load supervisor's deadline and its full set of stuck reads.
        let error = LoadError::unavailable(false);
        assert_eq!(error, LoadError::FILE_TIMED_OUT);
        assert_eq!(error.message_id(), "app-library-file-timed-out");
        assert!(!error.to_string().contains("online-only"), "{error}");
    }

    #[test]
    fn only_an_online_only_file_is_told_to_download_and_a_moved_one_says_it_moved() {
        let asks_download = |text: &str| text.contains("download") || text.contains("online-only");
        for code in every::<ErrorCode>() {
            let mut errors = vec![EngineError::new(code)];
            errors.extend(
                every::<ErrorReason>()
                    .into_iter()
                    .map(|reason| EngineError::because(code, reason)),
            );
            for error in errors {
                let online_only = error.reason == Some(ErrorReason::OnlineOnlyFile);
                for load in [LoadError::File(error), LoadError::FileRefresh(error)] {
                    for text in [load.to_string(), load.with_snapshot_context(true, false)] {
                        assert_eq!(asks_download(&text), online_only, "{load:?}: {text}");
                    }
                }
            }
        }
        let moved = LoadError::FileRefresh(EngineError::because(
            ErrorCode::SourceUnavailable,
            ErrorReason::MissingFile,
        ));
        assert_eq!(
            moved.with_snapshot_context(true, false),
            crate::catalogue::say(
                None,
                "app-library-kept",
                &[("error", &crate::catalogue::say(None, "app-library-file-moved", &[]))]
            )
        );
    }

    #[test]
    fn every_library_failure_has_catalogue_words() {
        let mut loads = vec![LoadError::NotLocal, LoadError::Stopped];
        for code in every::<ErrorCode>() {
            let error = EngineError::new(code);
            loads.extend([
                LoadError::File(error),
                LoadError::FileRefresh(error),
                LoadError::Zotero(error),
            ]);
            loads.extend(every::<ErrorReason>().into_iter().flat_map(|reason| {
                [LoadError::Zotero, LoadError::File].map(|load| load(EngineError::because(code, reason)))
            }));
        }
        for error in loads {
            for text in [error.to_string(), error.with_snapshot_context(true, true)] {
                assert!(!text.is_empty() && !text.contains("app-"), "{text:?} is worded");
            }
        }
    }
}

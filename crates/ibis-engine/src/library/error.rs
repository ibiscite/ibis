//! Why a library could not be opened or used, kept as values so that
//! decisions never depend on the wording shown to the user.

use std::fmt;

use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};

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
    /// Fetching a shared bibliography, or reading its kept copy, failed.
    SharedBib(EngineError),
}

impl LoadError {
    /// The catalogue message that says what went wrong.
    pub fn message_id(self) -> &'static str {
        match self {
            Self::File(error) | Self::FileRefresh(error) => match (self, error.code) {
                _ if error.reason == Some(ErrorReason::MissingFile) => "app-library-file-moved",
                _ if error.reason == Some(ErrorReason::FileReadTimeout) => "app-library-file-timed-out",
                // Only these words ask for a download: the reader saw the file is online-only.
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
                (Some(ErrorReason::OnlineOnlyFile), _) => "app-library-zotero-online-only",
                (_, ErrorCode::Cancelled) => "app-library-zotero-cancelled",
                (_, ErrorCode::ResourceLimit) => "app-library-zotero-work-limit",
                (_, ErrorCode::NewerFormat) => "app-library-zotero-newer",
                (_, ErrorCode::NotFound) => "app-library-zotero-group-not-found",
                _ => "app-library-zotero-try-again",
            },
            Self::ZoteroWeb(error) => match (error.reason, error.code) {
                (Some(ErrorReason::ZoteroWebKeyNeeded), _) => "app-library-zotero-web-key-needed",
                (Some(ErrorReason::ZoteroWebKeyRefused), _) => "app-library-zotero-web-key-refused",
                (
                    Some(
                        ErrorReason::StoreLocked
                        | ErrorReason::StoreUnavailable
                        | ErrorReason::StoreDenied
                        | ErrorReason::StoreAmbiguous
                        | ErrorReason::StoreFailed,
                    ),
                    _,
                ) => crate::service::accounts::status(Err(error)),
                (Some(ErrorReason::ZoteroWebUnfinished), _) => "app-library-zotero-web-unfinished",
                (Some(ErrorReason::OnlineOffline), _) => "app-library-zotero-web-offline",
                (Some(ErrorReason::OnlineLimited), _) => "app-library-zotero-web-busy",
                (_, ErrorCode::NotFound) => "app-library-zotero-web-not-found",
                (_, ErrorCode::Cancelled) => "app-library-zotero-cancelled",
                (_, ErrorCode::ResourceLimit) => "app-library-zotero-work-limit",
                _ => "app-library-zotero-web-try-again",
            },
            Self::SharedBib(error) => match (error.reason, error.code) {
                (Some(ErrorReason::SharedBibUnread), _) => "app-library-shared-bib-unread",
                (Some(ErrorReason::SharedBibAddress), _) => "app-library-shared-bib-address",
                (Some(ErrorReason::SharedBibNotFound), _) => "app-library-shared-bib-not-found",
                (Some(ErrorReason::UnknownFormat), _) => "app-library-shared-bib-format",
                (Some(ErrorReason::OnlineActionsOff), _) => "app-library-shared-bib-online-off",
                (Some(ErrorReason::OnlineOffline), _) => "app-library-shared-bib-offline",
                (_, ErrorCode::ResourceLimit) => "app-library-shared-bib-too-large",
                _ => "app-library-shared-bib-try-again",
            },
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
                for load in [
                    LoadError::File(error),
                    LoadError::FileRefresh(error),
                    LoadError::Zotero(error),
                ] {
                    let text = load.to_string();
                    assert_eq!(asks_download(&text), online_only, "{load:?}: {text}");
                }
            }
        }
        let moved = LoadError::FileRefresh(EngineError::because(
            ErrorCode::SourceUnavailable,
            ErrorReason::MissingFile,
        ));
        assert_eq!(moved.message_id(), "app-library-file-moved");
    }

    #[test]
    fn every_library_failure_has_catalogue_words() {
        let mut loads = Vec::new();
        for code in every::<ErrorCode>() {
            let error = EngineError::new(code);
            loads.extend([
                LoadError::File(error),
                LoadError::FileRefresh(error),
                LoadError::Zotero(error),
                LoadError::SharedBib(error),
            ]);
            loads.extend(every::<ErrorReason>().into_iter().flat_map(|reason| {
                [LoadError::Zotero, LoadError::File, LoadError::SharedBib]
                    .map(|load| load(EngineError::because(code, reason)))
            }));
        }
        for error in loads {
            let text = error.to_string();
            assert!(!text.is_empty() && !text.contains("app-"), "{text:?} is worded");
        }
    }
}

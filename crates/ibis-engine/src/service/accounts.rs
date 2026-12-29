//! Native identities and account controls. Secrets never enter a settings snapshot.
use crate::Engine;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_os::secrets::{self, Account, SecretError};

pub(crate) const ZOTERO: Account = Account {
    service: "com.ibiscite.ibis",
    name: "zotero.org",
};

#[derive(Clone, Copy)]
pub(crate) struct ServiceAccount {
    /// What `ibis accounts` and Settings call it.
    pub name: &'static str,
    pub store: Account<'static>,
    pub label: &'static str,
    pub help: &'static str,
    pub manage: &'static str,
    pub dashboard: &'static str,
    /// Settings shows it only once a token is saved with `ibis accounts`.
    pub quiet: bool,
    /// The environment variable a server without a password store can use.
    pub environment: Option<&'static str>,
}

/// Looks reported cases up.
pub(crate) const COURTS: ServiceAccount = ServiceAccount {
    name: "courtlistener",
    store: Account {
        service: "com.ibiscite.ibis",
        name: "courtlistener.com",
    },
    label: "settings-online-service-court-listener",
    help: "account-courts-help",
    manage: "https://www.courtlistener.com/profile/api-token/",
    dashboard: "https://www.courtlistener.com/profile/",
    quiet: false,
    environment: Some("COURTLISTENER_API_TOKEN"),
};

pub(crate) const UPLOADS: [ServiceAccount; 3] = [
    ServiceAccount {
        name: "zenodo",
        // Preserve the Mac Keychain identity, including capitalization.
        store: Account {
            service: "com.ibiscite.ibis.native",
            name: "Zenodo",
        },
        label: "account-zenodo",
        help: "home-zenodo-token-help",
        manage: "https://zenodo.org/account/settings/applications",
        dashboard: "https://zenodo.org/me/uploads",
        quiet: false,
        environment: None,
    },
    ServiceAccount {
        name: "zenodo-sandbox",
        store: Account {
            service: "com.ibiscite.ibis.native",
            name: "Zenodo Sandbox",
        },
        label: "account-zenodo-sandbox",
        help: "account-sandbox-help",
        manage: "https://sandbox.zenodo.org/account/settings/applications",
        dashboard: "https://sandbox.zenodo.org/me/uploads",
        quiet: true,
        environment: None,
    },
    ServiceAccount {
        name: "gist",
        store: Account {
            service: "com.ibiscite.ibis",
            name: "gist.github.com",
        },
        label: "account-gist",
        help: "account-gist-help",
        manage: "https://github.com/settings/tokens",
        dashboard: "https://gist.github.com/",
        quiet: false,
        environment: None,
    },
];

/// The accounts of the services people are offered.
pub(crate) fn offered() -> impl Iterator<Item = ServiceAccount> {
    use crate::resting::{Resting, offered};
    let courts = offered(Resting::CaseChecks).then_some(COURTS);
    let uploads = offered(Resting::Uploads).then_some(UPLOADS);
    courts.into_iter().chain(uploads.into_iter().flatten())
}

pub(crate) fn store_error(error: SecretError) -> EngineError {
    EngineError::because(
        ErrorCode::SourceUnavailable,
        match error {
            SecretError::Locked => ErrorReason::StoreLocked,
            SecretError::Unavailable => ErrorReason::StoreUnavailable,
            SecretError::Denied => ErrorReason::StoreDenied,
            SecretError::Ambiguous => ErrorReason::StoreAmbiguous,
            SecretError::Failed => ErrorReason::StoreFailed,
        },
    )
}

pub(crate) fn status(saved: Result<bool, EngineError>) -> &'static str {
    match saved {
        Ok(true) => "settings-zotero-web-key-saved",
        Ok(false) => "settings-zotero-web-key-none",
        Err(error) => match error.reason {
            Some(ErrorReason::StoreDenied) => "reason-store-denied",
            Some(ErrorReason::StoreLocked) => "reason-store-locked",
            Some(ErrorReason::StoreUnavailable) => "reason-store-unavailable",
            Some(ErrorReason::StoreAmbiguous) => "reason-store-ambiguous",
            _ => "reason-store-failed",
        },
    }
}

pub(crate) fn read(account: Account) -> Result<Option<String>, EngineError> {
    if cfg!(test) {
        return Ok(None);
    }
    secrets::read(account).map_err(store_error)
}

pub(crate) fn change(account: Account, value: Option<&str>) -> Result<(), EngineError> {
    if cfg!(test) {
        return Err(store_error(SecretError::Unavailable));
    }
    match value {
        Some(value) => secrets::write(account, value),
        None => secrets::delete(account),
    }
    .map_err(store_error)
}

/// Where a token comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kept {
    PasswordStore,
    /// The environment variable a server without a password store can use.
    Environment,
}

/// The token a request to this service carries, and where it is kept. The one
/// saved wins; the environment counts only where nothing can be saved.
pub(crate) fn token(account: &ServiceAccount) -> Result<Option<(String, Kept)>, EngineError> {
    let environment = account.environment.and_then(|name| std::env::var(name).ok());
    chosen(read(account.store), environment)
}

fn chosen(
    saved: Result<Option<String>, EngineError>,
    environment: Option<String>,
) -> Result<Option<(String, Kept)>, EngineError> {
    match saved {
        Ok(token) => Ok(token.map(|token| (token, Kept::PasswordStore))),
        Err(error) if error.reason == Some(ErrorReason::StoreUnavailable) => environment
            .map(|token| token.trim().to_owned())
            .filter(|token| valid_token(token))
            .map(|token| Some((token, Kept::Environment)))
            .ok_or(error),
        Err(error) => Err(error),
    }
}

/// A short local key ID distinguishes accounts even when a provider does
/// not expose a username offline. Never display any part of the token.
pub(crate) fn key_id(token: &str) -> String {
    ibis_core::contract::Fingerprint::of_bytes(token.as_bytes()).as_str()[..8].to_owned()
}

pub(crate) fn valid_token(token: &str) -> bool {
    !token.is_empty() && token.len() <= 1024 && token.bytes().all(|b| b.is_ascii_graphic())
}

/// Keep a token, or with none forget the one kept.
pub(crate) fn save(account: &ServiceAccount, token: Option<&str>) -> Result<(), EngineError> {
    let token = token.map(str::trim);
    if token.is_some_and(|token| !valid_token(token)) {
        return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::UploadSignIn));
    }
    change(account.store, token)
}

impl Engine {
    pub(crate) fn change_account(&self, name: &str, value: Option<&str>) -> Result<(), EngineError> {
        if name == ZOTERO.name {
            return match value {
                Some(key) => self.save_zotero_web_key(key, &crate::Cancellation::default()).map(drop),
                None => self.forget_zotero_web(&[], true),
            };
        }
        let account = offered()
            .find(|account| account.name == name)
            .ok_or(ErrorCode::BadInput)?;
        save(&account, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_token_wins_and_the_environment_counts_only_without_a_password_store() {
        let environment = || Some(" from-server ".to_owned());
        let saved = |token: &str| Ok(Some(token.to_owned()));
        assert_eq!(
            chosen(saved("from-settings"), environment()).unwrap(),
            Some(("from-settings".into(), Kept::PasswordStore))
        );
        // Forgotten in Settings means forgotten.
        assert_eq!(chosen(Ok(None), environment()).unwrap(), None);
        assert!(chosen(Err(store_error(SecretError::Locked)), environment()).is_err());
        let nowhere = || Err(store_error(SecretError::Unavailable));
        assert_eq!(
            chosen(nowhere(), environment()).unwrap(),
            Some(("from-server".into(), Kept::Environment))
        );
        assert!(chosen(nowhere(), None).is_err());
    }

    #[test]
    fn account_status_does_not_collapse_a_store_problem_into_sign_out() {
        let mut states = std::collections::HashSet::from([status(Ok(false)), status(Ok(true))]);
        for error in [
            SecretError::Locked,
            SecretError::Unavailable,
            SecretError::Denied,
            SecretError::Ambiguous,
            SecretError::Failed,
        ] {
            assert!(states.insert(status(Err(store_error(error)))));
        }
        let all: Vec<_> = UPLOADS.iter().chain([&COURTS]).collect();
        for (i, entry) in all.iter().enumerate() {
            assert_ne!(entry.store, ZOTERO);
            assert!(
                all[..i]
                    .iter()
                    .all(|a| a.store != entry.store && a.name != entry.name && ZOTERO.name != entry.name)
            );
        }
    }
}

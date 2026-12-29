//! The online accounts whose tokens this computer's password store keeps for
//! Ibis. A token goes in and is never shown again.
use crate::service::accounts::{self, ServiceAccount};
use ibis_core::contract::settings::SettingsEntryPurpose as Purpose;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};

/// Where the token a service gets is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TokenPlace {
    PasswordStore,
    /// This computer has no password store, and the environment names the token.
    Environment,
    None,
}

/// One service's account, and where its token is kept.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SavedAccount {
    pub name: &'static str,
    pub token: TokenPlace,
    /// Where the person makes a token.
    pub manage: &'static str,
}

const fn name(account: &ServiceAccount) -> &'static str {
    match account.purpose {
        Purpose::ZenodoToken => "zenodo",
        Purpose::ZenodoSandboxToken => "zenodo-sandbox",
        Purpose::GistToken => "gist",
        _ => "courtlistener",
    }
}

/// The names [`save`] and [`forget`] take.
pub fn names() -> Vec<&'static str> {
    accounts::offered().map(|account| name(&account)).collect()
}

fn named(wanted: &str) -> Result<ServiceAccount, EngineError> {
    accounts::offered()
        .find(|account| name(account) == wanted)
        .ok_or_else(|| ErrorCode::BadInput.into())
}

/// Every account, with the token a request to it would carry.
pub fn list() -> Result<Vec<SavedAccount>, EngineError> {
    let found: Vec<_> = accounts::offered()
        .map(|account| (account, accounts::token(&account)))
        .collect();
    // Without a password store nothing else can be saved, which is no reason
    // to leave out the token that is used.
    let environment = found
        .iter()
        .any(|(_, token)| matches!(token, Ok(Some((_, accounts::Kept::Environment)))));
    found
        .into_iter()
        .map(|(account, token)| {
            let token = match token {
                Ok(Some((_, accounts::Kept::PasswordStore))) => TokenPlace::PasswordStore,
                Ok(Some((_, accounts::Kept::Environment))) => TokenPlace::Environment,
                Ok(None) => TokenPlace::None,
                Err(error) if environment && error.reason == Some(ErrorReason::StoreUnavailable) => TokenPlace::None,
                Err(error) => return Err(error),
            };
            Ok(SavedAccount {
                name: name(&account),
                token,
                manage: account.manage,
            })
        })
        .collect()
}

/// Keep `token` for the account called `wanted`, in place of any kept before.
pub fn save(wanted: &str, token: &str) -> Result<(), EngineError> {
    accounts::save(&named(wanted)?, Some(token))
}

pub fn forget(wanted: &str) -> Result<(), EngineError> {
    accounts::save(&named(wanted)?, None)
}

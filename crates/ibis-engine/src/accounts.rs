//! The online accounts whose tokens this computer's password store keeps for
//! Ibis. A token goes in and is never shown again.
use crate::service::accounts::{self, ServiceAccount};
use ibis_core::contract::settings::SettingsEntryPurpose as Purpose;
use ibis_core::contract::{EngineError, ErrorCode};

/// One service's account, and whether a token is saved for it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SavedAccount {
    pub name: &'static str,
    pub saved: bool,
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

/// Every account, with what the password store says about it.
pub fn list() -> Result<Vec<SavedAccount>, EngineError> {
    accounts::offered()
        .map(|account| {
            Ok(SavedAccount {
                name: name(&account),
                saved: accounts::read(account.store)?.is_some(),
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

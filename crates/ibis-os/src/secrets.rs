//! The system's own secret store, for keys the person gives Ibis: the
//! Keychain on macOS, Credential Manager on Windows, and the Secret Service
//! (GNOME Keyring, KWallet) on Linux. Every secret is kept under Ibis's own
//! name and an account such as `zotero.org`; nothing is written anywhere
//! else, and errors never carry the secret.

use std::fmt;

/// The native identity is stable even when labels or languages change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Account<'a> {
    pub service: &'static str,
    pub name: &'a str,
}

pub fn ibis(name: &str) -> Account<'_> {
    Account {
        service: "com.ibiscite.ibis",
        name,
    }
}

/// Why the secret store could not be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretError {
    /// This computer has no secret store Ibis can reach.
    Unavailable,
    /// The store is locked and was not unlocked, or the person declined.
    Locked,
    /// Access was denied or an explicit change was dismissed.
    Denied,
    /// Several native entries claim the same identity.
    Ambiguous,
    /// The store answered with an error.
    Failed,
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "this computer has no secret store Ibis can use",
            Self::Locked => "the secret store is locked",
            Self::Denied => "access to the secret store was denied",
            Self::Ambiguous => "multiple saved entries match this account",
            Self::Failed => "the secret store refused the request",
        })
    }
}

impl std::error::Error for SecretError {}

/// A test build keeps its own secrets, beside the person's and never in their place.
fn kept(account: Account<'_>) -> Account<'_> {
    if crate::own::may_touch() {
        return account;
    }
    Account {
        service: "com.ibiscite.ibis.test",
        ..account
    }
}

/// The secret kept for `account`, or `None` when there is none.
pub fn read(account: Account<'_>) -> Result<Option<String>, SecretError> {
    if crate::paths::test_profile() {
        return Ok(None);
    }
    platform::read(kept(account))
}

/// Keep `secret` for `account`, replacing any kept before.
pub fn write(account: Account<'_>, secret: &str) -> Result<(), SecretError> {
    if crate::paths::test_profile() {
        return Err(SecretError::Unavailable);
    }
    platform::write(kept(account), secret)
}

/// Forget the secret kept for `account`; nothing kept is not an error.
pub fn delete(account: Account<'_>) -> Result<(), SecretError> {
    if crate::paths::test_profile() {
        return Err(SecretError::Unavailable);
    }
    platform::delete(kept(account))
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{Account, SecretError};
    use crate::sync::MutexExt;
    use security_framework::{os::macos::keychain::SecKeychain, passwords};
    // Keychain interaction policy is process-wide. Serialize reads with changes.
    static ACCESS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    const NOT_FOUND: i32 = -25300;

    fn failed(error: &security_framework::base::Error) -> SecretError {
        match error.code() {
            // errSecInteractionNotAllowed, errSecAuthFailed, errSecUserCanceled
            -25308 => SecretError::Locked,
            -25293 | -128 => SecretError::Denied,
            // errSecNotAvailable, errSecNoSuchKeychain
            -25291 | -25294 => SecretError::Unavailable,
            _ => SecretError::Failed,
        }
    }

    pub fn read(account: Account<'_>) -> Result<Option<String>, SecretError> {
        let _access = ACCESS.recover_lock();
        let _silent = SecKeychain::user_interaction_allowed()
            .map_err(|e| failed(&e))?
            .then(SecKeychain::disable_user_interaction)
            .transpose()
            .map_err(|e| failed(&e))?;
        match passwords::get_generic_password(account.service, account.name) {
            Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| SecretError::Failed),
            Err(error) if error.code() == NOT_FOUND => Ok(None),
            Err(error) => Err(failed(&error)),
        }
    }

    pub fn write(account: Account<'_>, secret: &str) -> Result<(), SecretError> {
        let _access = ACCESS.recover_lock();
        passwords::set_generic_password(account.service, account.name, secret.as_bytes())
            .map_err(|error| failed(&error))
    }

    pub fn delete(account: Account<'_>) -> Result<(), SecretError> {
        let _access = ACCESS.recover_lock();
        match passwords::delete_generic_password(account.service, account.name) {
            Err(error) if error.code() != NOT_FOUND => Err(failed(&error)),
            _ => Ok(()),
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::{Account, SecretError};
    use keyring::{Entry, Error};

    fn failed(error: Error) -> SecretError {
        match error {
            Error::NoStorageAccess(_) => SecretError::Denied,
            Error::PlatformFailure(_) => SecretError::Unavailable,
            Error::Ambiguous(_) => SecretError::Ambiguous,
            _ => SecretError::Failed,
        }
    }

    fn entry(account: Account<'_>) -> Result<Entry, SecretError> {
        Entry::new(account.service, account.name).map_err(|_| SecretError::Failed)
    }

    pub fn read(account: Account<'_>) -> Result<Option<String>, SecretError> {
        match entry(account)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(failed(error)),
        }
    }

    pub fn write(account: Account<'_>, secret: &str) -> Result<(), SecretError> {
        entry(account)?.set_password(secret).map_err(failed)
    }

    pub fn delete(account: Account<'_>) -> Result<(), SecretError> {
        match entry(account)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(failed(error)),
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
#[path = "secrets_linux.rs"]
mod platform;

#[cfg(not(any(unix, windows)))]
mod platform {
    use super::{Account, SecretError};
    pub fn read(_: Account<'_>) -> Result<Option<String>, SecretError> {
        Err(SecretError::Unavailable)
    }
    pub fn write(_: Account<'_>, _: &str) -> Result<(), SecretError> {
        Err(SecretError::Unavailable)
    }
    pub fn delete(_: Account<'_>) -> Result<(), SecretError> {
        Err(SecretError::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_test_build_never_names_the_persons_own_keys() {
        let own = super::ibis("zotero.org");
        assert_ne!(super::kept(own).service, own.service);
    }
}

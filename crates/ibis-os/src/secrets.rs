//! The system's own secret store, for keys the person gives Ibis: the
//! Keychain on macOS, Credential Manager on Windows, and the Secret Service
//! (GNOME Keyring, KWallet) on Linux. Every secret is kept under Ibis's own
//! name and an account such as `zotero.org`. Test profiles use only a private
//! file of their own. Errors never carry the secret.

use crate::atomic_file::{AtomicFile, FileLock};
use crate::paths;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::{collections::BTreeMap, fs, io::Read, time::Duration};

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

/// Also a marked folder that may go online (`IBIS_TEST_PROFILE=0`): its keys
/// never reach the person's store, not even once the folder is cleared away
/// under a running Ibis.
fn in_test_profile() -> bool {
    static SEEN: AtomicBool = AtomicBool::new(false);
    let test = if paths::test_profile() {
        Some(true)
    } else {
        paths::test_config()
    };
    if test == Some(true) {
        SEEN.store(true, Relaxed);
    }
    // A folder that can't be read keeps every key back only until it can be.
    test.is_none() || SEEN.load(Relaxed)
}

/// The secret kept for `account`, or `None` when there is none.
pub fn read(account: Account<'_>) -> Result<Option<String>, SecretError> {
    read_with(account, platform::read)
}

fn read_with(
    account: Account<'_>,
    native: impl FnOnce(Account<'_>) -> Result<Option<String>, SecretError>,
) -> Result<Option<String>, SecretError> {
    if in_test_profile() {
        return match test_store(account, Action::Read) {
            Err(SecretError::Unavailable) => Ok(None),
            result => result,
        };
    }
    native(kept(account))
}

/// Keep `secret` for `account`, replacing any kept before.
pub fn write(account: Account<'_>, secret: &str) -> Result<(), SecretError> {
    if in_test_profile() {
        return test_store(account, Action::Write(secret)).map(drop);
    }
    platform::write(kept(account), secret)
}

/// Forget the secret kept for `account`; nothing kept is not an error.
pub fn delete(account: Account<'_>) -> Result<(), SecretError> {
    if in_test_profile() {
        return test_store(account, Action::Delete).map(drop);
    }
    platform::delete(kept(account))
}

/// Reserved even for temporary files. Never offer these as attachments.
pub const TEST_KEYS: &str = ".ibis-test-keys";

enum Action<'a> {
    Read,
    Write(&'a str),
    Delete,
}

fn test_store(account: Account<'_>, action: Action<'_>) -> Result<Option<String>, SecretError> {
    use SecretError::{Failed, Unavailable};
    let root = paths::marked_config().ok_or(Unavailable)?;
    let dir = root.join(TEST_KEYS);
    let path = dir.join("store");
    // The empty marker has a stable name across atomic replacements.
    let marker = fs::File::open(root.join(".ibis-test-profile")).map_err(|_| Unavailable)?;
    let _lock = FileLock::acquire(marker, Duration::from_secs(2)).map_err(|_| Failed)?;
    match fs::symlink_metadata(&dir) {
        Ok(m) if m.is_dir() && crate::checked_file::resident(&m) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && matches!(action, Action::Write(_)) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        _ => return Err(Unavailable),
    }
    let mut keys: BTreeMap<String, BTreeMap<String, String>> = match fs::symlink_metadata(&path) {
        Ok(m) if paths::single_file(&path, &m).unwrap_or(false) && m.len() <= paths::MAX_SETTINGS_BYTES => {
            let file = paths::open_private_file(&path).map_err(|_| Failed)?;
            serde_json::from_reader(file.take(paths::MAX_SETTINGS_BYTES)).map_err(|_| Failed)?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        _ => return Err(Failed),
    };
    let service = keys.entry(account.service.into()).or_default();
    let previous = service.remove(account.name);
    match action {
        Action::Read => return Ok(previous),
        Action::Delete if previous.is_none() => return Ok(None),
        Action::Delete => {}
        Action::Write(secret) => {
            service.insert(account.name.into(), secret.into());
        }
    }
    let bytes = serde_json::to_vec(&keys).map_err(|_| Failed)?;
    if bytes.len() as u64 > paths::MAX_SETTINGS_BYTES {
        return Err(Failed);
    }
    paths::private_cache_folder(&dir).map_err(|_| Failed)?;
    AtomicFile::new(&path, &bytes)
        .and_then(AtomicFile::replace)
        .map_err(|_| Failed)?;
    Ok(None)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_keys_stay_in_one_marked_profile() -> std::io::Result<()> {
        let account = ibis("zotero.org");
        if let Some(step) = std::env::var_os("IBIS_TRAP_CHILD") {
            assert_eq!(in_test_profile(), step != "normal");
            if step == "normal" {
                // A locked stand-in verifies normal routing without touching the real store.
                assert_eq!(
                    read_with(account, |_| Err(SecretError::Locked)),
                    Err(SecretError::Locked)
                );
                #[cfg(unix)]
                if !nix::unistd::Uid::effective().is_root() {
                    use std::os::unix::fs::PermissionsExt;
                    let config = paths::config_dir().unwrap();
                    fs::set_permissions(&config, fs::Permissions::from_mode(0o000))?;
                    let refused = in_test_profile();
                    fs::set_permissions(&config, fs::Permissions::from_mode(0o700))?;
                    assert!(refused, "the folder can't be read");
                    assert!(!in_test_profile(), "it can be read again");
                }
            } else if step == "refused" {
                assert_eq!(read(account), Ok(None));
                assert_eq!(write(account, "invented"), Err(SecretError::Unavailable));
                assert_eq!(delete(account), Err(SecretError::Unavailable));
            } else if step == "save" {
                assert_eq!(write(account, "first"), Ok(()));
                assert_eq!(write(ibis("other"), "invented"), Ok(()));
                assert_eq!(write(account, "second"), Ok(()));
            } else {
                assert_eq!(step, "forget");
                assert!(matches!(read(account), Ok(Some(s)) if s == "second"));
                assert_eq!(delete(account), Ok(()));
                assert_eq!(delete(account), Ok(()));
                assert_eq!(read(account), Ok(None));
                assert!(matches!(read(ibis("other")), Ok(Some(s)) if s == "invented"));
                fs::remove_file(paths::config_dir().unwrap().join(".ibis-test-profile"))?;
                assert!(in_test_profile(), "the folder was cleared away");
                assert_eq!(write(account, "invented"), Err(SecretError::Unavailable));
            }
            return Ok(());
        }
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let config = root.join("config");
        // As the person's own build runs, which may use an unmarked folder.
        let run_in = |config: &std::path::Path, step, mode| -> std::io::Result<()> {
            assert!(
                std::process::Command::new(std::env::current_exe()?)
                    .arg("test_keys_stay_in_one_marked_profile")
                    .env("IBIS_TRAP_CHILD", step)
                    .env_remove("IBIS_TEST_ROOT")
                    .env("IBIS_OWN_LIBRARY", "1")
                    .env("IBIS_CONFIG_DIR", config)
                    .env("IBIS_TEST_PROFILE", mode)
                    .status()?
                    .success()
            );
            Ok(())
        };
        let run = |step, mode| run_in(&config, step, mode);
        fs::create_dir(&config)?;
        run("refused", "1")?;
        fs::File::create_new(config.join(".ibis-test-profile"))?;
        run("save", "1")?;
        let demo = config.join("IbisDemo-1");
        fs::create_dir(&demo)?;
        run_in(&demo, "refused", "0")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            let file = fs::metadata(config.join(TEST_KEYS).join("store"))?;
            assert_eq!(file.permissions().mode() & 0o777, 0o600);
            let real = root.join("real");
            fs::rename(&config, &real)?;
            symlink(&real, &config)?;
            run("refused", "1")?;
            run("refused", "0")?;
            fs::remove_file(&config)?;
            fs::rename(real, &config)?;
        }
        let marker = config.join(".ibis-test-profile");
        fs::remove_file(&marker)?;
        run("normal", "0")?;
        fs::write(&marker, "not empty")?;
        run("refused", "0")?;
        fs::write(&marker, "")?;
        run("forget", "0")
    }

    #[test]
    fn a_test_build_never_names_the_persons_own_keys() {
        let own = super::ibis("zotero.org");
        assert_ne!(super::kept(own).service, own.service);
    }
}

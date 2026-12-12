//! The system's own secret store, for keys the person gives Ibis: the
//! Keychain on macOS, Credential Manager on Windows, and the Secret Service
//! (GNOME Keyring, KWallet) on Linux. Every secret is kept under Ibis's own
//! name and an account such as `zotero.org`; nothing is written anywhere
//! else, and errors never carry the secret.

use std::fmt;

/// The name Ibis keeps its secrets under.
pub const SERVICE: &str = "com.ibiscite.ibis";

/// Why the secret store could not be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretError {
    /// This computer has no secret store Ibis can reach.
    Unavailable,
    /// The store is locked and was not unlocked, or the person declined.
    Locked,
    /// The store answered with an error.
    Failed,
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "this computer has no secret store Ibis can use",
            Self::Locked => "the secret store is locked",
            Self::Failed => "the secret store refused the request",
        })
    }
}

impl std::error::Error for SecretError {}

/// The secret kept for `account`, or `None` when there is none.
pub fn read(account: &str) -> Result<Option<String>, SecretError> {
    platform::read(account)
}

/// Keep `secret` for `account`, replacing any kept before.
pub fn write(account: &str, secret: &str) -> Result<(), SecretError> {
    platform::write(account, secret)
}

/// Forget the secret kept for `account`; nothing kept is not an error.
pub fn delete(account: &str) -> Result<(), SecretError> {
    platform::delete(account)
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{SERVICE, SecretError};
    use security_framework::passwords;

    const NOT_FOUND: i32 = -25300;

    fn failed(error: &security_framework::base::Error) -> SecretError {
        match error.code() {
            // errSecInteractionNotAllowed, errSecAuthFailed, errSecUserCanceled
            -25308 | -25293 | -128 => SecretError::Locked,
            // errSecNotAvailable, errSecNoSuchKeychain
            -25291 | -25294 => SecretError::Unavailable,
            _ => SecretError::Failed,
        }
    }

    pub fn read(account: &str) -> Result<Option<String>, SecretError> {
        match passwords::get_generic_password(SERVICE, account) {
            Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| SecretError::Failed),
            Err(error) if error.code() == NOT_FOUND => Ok(None),
            Err(error) => Err(failed(&error)),
        }
    }

    pub fn write(account: &str, secret: &str) -> Result<(), SecretError> {
        passwords::set_generic_password(SERVICE, account, secret.as_bytes()).map_err(|error| failed(&error))
    }

    pub fn delete(account: &str) -> Result<(), SecretError> {
        match passwords::delete_generic_password(SERVICE, account) {
            Err(error) if error.code() != NOT_FOUND => Err(failed(&error)),
            _ => Ok(()),
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::{SERVICE, SecretError};
    use keyring::{Entry, Error};

    fn entry(account: &str) -> Result<Entry, SecretError> {
        Entry::new(SERVICE, account).map_err(|_| SecretError::Failed)
    }

    pub fn read(account: &str) -> Result<Option<String>, SecretError> {
        match entry(account)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(Error::NoEntry) => Ok(None),
            Err(Error::NoStorageAccess(_) | Error::PlatformFailure(_)) => Err(SecretError::Unavailable),
            Err(_) => Err(SecretError::Failed),
        }
    }

    pub fn write(account: &str, secret: &str) -> Result<(), SecretError> {
        entry(account)?.set_password(secret).map_err(|_| SecretError::Failed)
    }

    pub fn delete(account: &str) -> Result<(), SecretError> {
        match entry(account)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(_) => Err(SecretError::Failed),
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    //! The freedesktop.org Secret Service over D-Bus, with the plain
    //! session: the secret crosses only the person's own session bus.
    use super::{SERVICE, SecretError};
    use std::collections::HashMap;
    use std::time::Duration;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

    const BUS: &str = "org.freedesktop.secrets";
    const PATH: &str = "/org/freedesktop/secrets";
    const SECRETS: &str = "org.freedesktop.Secret.Service";
    const ITEM: &str = "org.freedesktop.Secret.Item";
    const COLLECTION: &str = "org.freedesktop.Secret.Collection";
    const DEFAULT: &str = "/org/freedesktop/secrets/aliases/default";
    /// How long the person has to answer an unlock prompt.
    const PROMPT_TIME: Duration = Duration::from_secs(120);

    type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

    fn failed(error: zbus::Error) -> SecretError {
        match error {
            zbus::Error::MethodError(name, _, _) if name.as_str() == "org.freedesktop.Secret.Error.IsLocked" => {
                SecretError::Locked
            }
            zbus::Error::MethodError(name, _, _)
                if name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown"
                    || name.as_str() == "org.freedesktop.DBus.Error.NameHasNoOwner" =>
            {
                SecretError::Unavailable
            }
            zbus::Error::Address(_) | zbus::Error::InputOutput(_) => SecretError::Unavailable,
            _ => SecretError::Failed,
        }
    }

    struct Store {
        connection: Connection,
        session: OwnedObjectPath,
    }

    impl Store {
        fn open() -> Result<Self, SecretError> {
            let connection = Connection::session().map_err(|_| SecretError::Unavailable)?;
            let reply = connection
                .call_method(
                    Some(BUS),
                    PATH,
                    Some(SECRETS),
                    "OpenSession",
                    &("plain", Value::from("")),
                )
                .map_err(failed)?;
            let (_, session): (OwnedValue, OwnedObjectPath) =
                reply.body().deserialize().map_err(|_| SecretError::Failed)?;
            Ok(Self { connection, session })
        }

        fn attributes(account: &str) -> HashMap<&str, &str> {
            HashMap::from([("service", SERVICE), ("account", account)])
        }

        /// Items kept for `account`: those unlocked, then those locked.
        fn search(&self, account: &str) -> Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>), SecretError> {
            let reply = self
                .connection
                .call_method(
                    Some(BUS),
                    PATH,
                    Some(SECRETS),
                    "SearchItems",
                    &(Self::attributes(account),),
                )
                .map_err(failed)?;
            reply.body().deserialize().map_err(|_| SecretError::Failed)
        }

        /// Unlock `objects`, asking the person when the store needs it.
        fn unlock(&self, objects: &[OwnedObjectPath], ask: bool) -> Result<(), SecretError> {
            if objects.is_empty() {
                return Ok(());
            }
            let paths: Vec<ObjectPath<'_>> = objects.iter().map(|path| path.as_ref()).collect();
            let reply = self
                .connection
                .call_method(Some(BUS), PATH, Some(SECRETS), "Unlock", &(paths,))
                .map_err(failed)?;
            let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
                reply.body().deserialize().map_err(|_| SecretError::Failed)?;
            self.prompt(&prompt, ask)
        }

        /// Show a prompt the store asked for and wait for its answer.
        fn prompt(&self, prompt: &OwnedObjectPath, ask: bool) -> Result<(), SecretError> {
            if prompt.as_str() == "/" {
                return Ok(());
            }
            if !ask {
                return Err(SecretError::Locked);
            }
            let proxy =
                Proxy::new(&self.connection, BUS, prompt.as_ref(), "org.freedesktop.Secret.Prompt").map_err(failed)?;
            let mut completed = proxy.receive_signal("Completed").map_err(failed)?;
            proxy.call_method("Prompt", &("",)).map_err(failed)?;
            let (sender, receiver) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let dismissed = completed
                    .next()
                    .and_then(|message| message.body().deserialize::<(bool, OwnedValue)>().ok())
                    .is_none_or(|(dismissed, _)| dismissed);
                let _ = sender.send(dismissed);
            });
            match receiver.recv_timeout(PROMPT_TIME) {
                Ok(false) => Ok(()),
                _ => Err(SecretError::Locked),
            }
        }

        fn secret(&self, item: &OwnedObjectPath) -> Result<Vec<u8>, SecretError> {
            let reply = self
                .connection
                .call_method(Some(BUS), item.as_ref(), Some(ITEM), "GetSecret", &(&self.session,))
                .map_err(failed)?;
            let (_, _, value, _): Secret = reply.body().deserialize().map_err(|_| SecretError::Failed)?;
            Ok(value)
        }
    }

    pub fn read(account: &str) -> Result<Option<String>, SecretError> {
        let store = Store::open()?;
        let (unlocked, locked) = store.search(account)?;
        let item = match (unlocked.first(), locked.first()) {
            (Some(item), _) => item.clone(),
            (None, Some(item)) => {
                // A read never asks: the person unlocks when they set a key.
                store.unlock(std::slice::from_ref(item), false)?;
                item.clone()
            }
            (None, None) => return Ok(None),
        };
        String::from_utf8(store.secret(&item)?)
            .map(Some)
            .map_err(|_| SecretError::Failed)
    }

    pub fn write(account: &str, secret: &str) -> Result<(), SecretError> {
        let store = Store::open()?;
        let collection = OwnedObjectPath::try_from(DEFAULT).map_err(|_| SecretError::Failed)?;
        store.unlock(std::slice::from_ref(&collection), true)?;
        let label = format!("Ibis: {account}");
        let properties: HashMap<&str, Value<'_>> = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from(label.as_str())),
            (
                "org.freedesktop.Secret.Item.Attributes",
                Value::from(Store::attributes(account)),
            ),
        ]);
        let value = (
            store.session.as_ref(),
            Vec::<u8>::new(),
            secret.as_bytes().to_vec(),
            "text/plain",
        );
        let reply = store
            .connection
            .call_method(
                Some(BUS),
                DEFAULT,
                Some(COLLECTION),
                "CreateItem",
                &(properties, value, true),
            )
            .map_err(failed)?;
        let (_, prompt): (OwnedObjectPath, OwnedObjectPath) =
            reply.body().deserialize().map_err(|_| SecretError::Failed)?;
        store.prompt(&prompt, true)
    }

    pub fn delete(account: &str) -> Result<(), SecretError> {
        let store = Store::open()?;
        let (unlocked, locked) = store.search(account)?;
        store.unlock(&locked, true)?;
        for item in unlocked.iter().chain(&locked) {
            let reply = store
                .connection
                .call_method(Some(BUS), item.as_ref(), Some(ITEM), "Delete", &())
                .map_err(failed)?;
            let prompt: OwnedObjectPath = reply.body().deserialize().map_err(|_| SecretError::Failed)?;
            store.prompt(&prompt, true)?;
        }
        Ok(())
    }
}

#[cfg(not(any(unix, windows)))]
mod platform {
    use super::SecretError;
    pub fn read(_: &str) -> Result<Option<String>, SecretError> {
        Err(SecretError::Unavailable)
    }
    pub fn write(_: &str, _: &str) -> Result<(), SecretError> {
        Err(SecretError::Unavailable)
    }
    pub fn delete(_: &str) -> Result<(), SecretError> {
        Err(SecretError::Unavailable)
    }
}

//! Secret Service on the same async-io runtime as the desktop portals.
//! Search is passive. Only a user-requested change can enter the prompt path.
use super::{Account, SecretError};
use futures_lite::{StreamExt, future};
use std::{collections::HashMap, time::Duration};
use zbus::zvariant::{OwnedObjectPath as Path, OwnedValue, Value};
use zbus::{Connection, Proxy};

const BUS: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";
const DEFAULT: &str = "/org/freedesktop/secrets/aliases/default";
const ITEM: &str = "org.freedesktop.Secret.Item";
type Secret = (Path, Vec<u8>, Vec<u8>, String);

impl From<zbus::Error> for SecretError {
    fn from(error: zbus::Error) -> Self {
        match error {
            zbus::Error::MethodError(name, _, _) => match name.as_str() {
                "org.freedesktop.Secret.Error.IsLocked" => Self::Locked,
                "org.freedesktop.DBus.Error.AccessDenied" | "org.freedesktop.DBus.Error.AuthFailed" => Self::Denied,
                "org.freedesktop.DBus.Error.ServiceUnknown" | "org.freedesktop.DBus.Error.NameHasNoOwner" => {
                    Self::Unavailable
                }
                _ => Self::Failed,
            },
            zbus::Error::Address(_) | zbus::Error::InputOutput(_) => Self::Unavailable,
            _ => Self::Failed,
        }
    }
}

enum Action<'a> {
    Read,
    Save(&'a str),
    Delete,
}

impl Action<'_> {
    // An ambiguous match can only be cleared by explicit sign-out.
    fn proceed(&self, count: usize, locked: bool) -> Result<bool, SecretError> {
        match self {
            Self::Delete => Ok(count != 0),
            _ if count > 1 => Err(SecretError::Ambiguous),
            Self::Read if locked => Err(SecretError::Locked),
            Self::Read => Ok(count != 0),
            Self::Save(_) => Ok(true),
        }
    }
}

fn run(account: Account, action: Action<'_>) -> Result<Option<String>, SecretError> {
    // A single deadline includes connecting, unlocking, prompting and committing.
    // Dropping the operation closes its private connection and signal stream.
    let seconds = if matches!(action, Action::Read) { 3 } else { 120 };
    async_io::block_on(future::or(
        async {
            async_io::Timer::after(Duration::from_secs(seconds)).await;
            Err(SecretError::Unavailable)
        },
        operate(account, action),
    ))
}

async fn prompt(bus: &Connection, path: &Path) -> Result<(), SecretError> {
    if path.as_str() == "/" {
        return Ok(());
    }
    let proxy = Proxy::new(bus, BUS, path.as_ref(), "org.freedesktop.Secret.Prompt").await?;
    let mut replies = proxy.receive_signal("Completed").await?;
    proxy.call::<_, _, ()>("Prompt", &("",)).await?;
    let reply = replies.next().await.ok_or(SecretError::Unavailable)?;
    let (dismissed, _): (bool, OwnedValue) = reply.body().deserialize()?;
    if dismissed { Err(SecretError::Denied) } else { Ok(()) }
}

async fn operate(account: Account, action: Action<'_>) -> Result<Option<String>, SecretError> {
    let bus = Connection::session().await?;
    let service = Proxy::new(&bus, BUS, ROOT, "org.freedesktop.Secret.Service").await?;
    let attrs = HashMap::from([("service", account.service), ("account", account.name)]);
    let (open, locked): (Vec<Path>, Vec<Path>) = service.call("SearchItems", &(&attrs,)).await?;
    let mut items = open;
    let mut unlock = locked.clone();
    items.extend(locked);
    if !action.proceed(items.len(), !unlock.is_empty())? {
        return Ok(None);
    }
    if items.is_empty() {
        unlock.push(Path::try_from(DEFAULT).map_err(|_| SecretError::Failed)?);
    }
    if !unlock.is_empty() {
        let (_, path): (Vec<Path>, Path) = service.call("Unlock", &(unlock,)).await?;
        prompt(&bus, &path).await?;
    }
    if matches!(action, Action::Delete) {
        for item in items {
            let proxy = Proxy::new(&bus, BUS, item.as_ref(), ITEM).await?;
            prompt(&bus, &proxy.call("Delete", &()).await?).await?;
        }
        return Ok(None);
    }
    let (_, session): (OwnedValue, Path) = service.call("OpenSession", &("plain", Value::from(""))).await?;
    if let Some(item) = items.first() {
        let proxy = Proxy::new(&bus, BUS, item.as_ref(), ITEM).await?;
        if let Action::Save(value) = action {
            let secret = (session, Vec::<u8>::new(), value.as_bytes(), "text/plain");
            proxy.call::<_, _, ()>("SetSecret", &(secret,)).await?;
        } else {
            let (_, _, bytes, _): Secret = proxy.call("GetSecret", &(session,)).await?;
            return String::from_utf8(bytes).map(Some).map_err(|_| SecretError::Failed);
        }
    } else if let Action::Save(value) = action {
        let collection = Proxy::new(&bus, BUS, DEFAULT, "org.freedesktop.Secret.Collection").await?;
        let props = HashMap::from([
            (
                "org.freedesktop.Secret.Item.Label",
                Value::from(format!("Ibis: {}", account.name)),
            ),
            ("org.freedesktop.Secret.Item.Attributes", Value::from(attrs)),
        ]);
        let secret = (session, Vec::<u8>::new(), value.as_bytes(), "text/plain");
        let (_, path): (Path, Path) = collection.call("CreateItem", &(props, secret, true)).await?;
        prompt(&bus, &path).await?;
    }
    Ok(None)
}

pub fn read(account: Account) -> Result<Option<String>, SecretError> {
    run(account, Action::Read)
}

pub fn write(account: Account, secret: &str) -> Result<(), SecretError> {
    run(account, Action::Save(secret)).map(drop)
}

pub fn delete(account: Account) -> Result<(), SecretError> {
    run(account, Action::Delete).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passive_reads_and_explicit_store_changes() {
        let save = Action::Save("invented");
        for (count, locked, read, write, delete) in [
            (0, false, Ok(false), Ok(true), Ok(false)),
            (1, false, Ok(true), Ok(true), Ok(true)),
            (1, true, Err(SecretError::Locked), Ok(true), Ok(true)),
            (
                2,
                true,
                Err(SecretError::Ambiguous),
                Err(SecretError::Ambiguous),
                Ok(true),
            ),
        ] {
            assert_eq!(Action::Read.proceed(count, locked), read);
            assert_eq!(save.proceed(count, locked), write);
            assert_eq!(Action::Delete.proceed(count, locked), delete);
        }
    }
}

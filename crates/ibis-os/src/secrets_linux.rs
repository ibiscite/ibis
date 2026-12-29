//! Secret Service on the same async-io runtime as the desktop portals.
//! Search is passive. Only a user-requested change can enter the prompt path.
use super::{Account, SecretError};
use futures_lite::{StreamExt, future};
use std::{collections::HashMap, time::Duration};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Proxy};

const BUS: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";
const DEFAULT: &str = "/org/freedesktop/secrets/aliases/default";
const ITEM: &str = "org.freedesktop.Secret.Item";
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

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

fn run(account: Account<'_>, action: Action<'_>) -> Result<Option<String>, SecretError> {
    // A single deadline includes connecting, unlocking, prompting and committing.
    // Dropping the operation closes its private connection and signal stream.
    let seconds = if matches!(action, Action::Read) { 3 } else { 120 };
    async_io::block_on(future::or(
        async {
            async_io::Timer::after(Duration::from_secs(seconds)).await;
            // A slow store is still a store: what it keeps isn't known.
            Err(SecretError::Failed)
        },
        async { operate(&Connection::session().await?, account, action).await },
    ))
}

async fn prompt(bus: &Connection, path: &OwnedObjectPath) -> Result<(), SecretError> {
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

async fn operate(bus: &Connection, account: Account<'_>, action: Action<'_>) -> Result<Option<String>, SecretError> {
    let service = Proxy::new(bus, BUS, ROOT, "org.freedesktop.Secret.Service").await?;
    let attrs = HashMap::from([("service", account.service), ("account", account.name)]);
    let (open, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = service.call("SearchItems", &(&attrs,)).await?;
    let mut items = open;
    let mut unlock = locked.clone();
    items.extend(locked);
    match action {
        Action::Delete if items.is_empty() => return Ok(None),
        Action::Delete => {} // Explicit sign-out removes all matching entries.
        _ if items.len() > 1 => return Err(SecretError::Ambiguous),
        Action::Read if !unlock.is_empty() => return Err(SecretError::Locked),
        Action::Read if items.is_empty() => return Ok(None),
        _ => {}
    }
    if items.is_empty() {
        unlock.push(OwnedObjectPath::try_from(DEFAULT).map_err(|_| SecretError::Failed)?);
    }
    if !unlock.is_empty() {
        let (_, path): (Vec<OwnedObjectPath>, OwnedObjectPath) = service.call("Unlock", &(unlock,)).await?;
        prompt(bus, &path).await?;
    }
    if matches!(action, Action::Delete) {
        for item in items {
            let proxy = Proxy::new(bus, BUS, item.as_ref(), ITEM).await?;
            prompt(bus, &proxy.call("Delete", &()).await?).await?;
        }
        return Ok(None);
    }
    let (_, session): (OwnedValue, OwnedObjectPath) = service.call("OpenSession", &("plain", Value::from(""))).await?;
    if let Some(item) = items.first() {
        let proxy = Proxy::new(bus, BUS, item.as_ref(), ITEM).await?;
        if let Action::Save(value) = action {
            let secret = (session, Vec::<u8>::new(), value.as_bytes(), "text/plain");
            proxy.call::<_, _, ()>("SetSecret", &(secret,)).await?;
        } else {
            let (_, _, bytes, _): Secret = proxy.call("GetSecret", &(session,)).await?;
            return String::from_utf8(bytes).map(Some).map_err(|_| SecretError::Failed);
        }
    } else if let Action::Save(value) = action {
        let collection = Proxy::new(bus, BUS, DEFAULT, "org.freedesktop.Secret.Collection").await?;
        let props = HashMap::from([
            (
                "org.freedesktop.Secret.Item.Label",
                Value::from(format!("Ibis: {}", account.name)),
            ),
            ("org.freedesktop.Secret.Item.Attributes", Value::from(attrs)),
        ]);
        let secret = (session, Vec::<u8>::new(), value.as_bytes(), "text/plain");
        let (_, path): (OwnedObjectPath, OwnedObjectPath) =
            collection.call("CreateItem", &(props, secret, true)).await?;
        prompt(bus, &path).await?;
    }
    Ok(None)
}

pub fn read(account: Account<'_>) -> Result<Option<String>, SecretError> {
    run(account, Action::Read)
}

pub fn write(account: Account<'_>, secret: &str) -> Result<(), SecretError> {
    run(account, Action::Save(secret)).map(drop)
}

pub fn delete(account: Account<'_>) -> Result<(), SecretError> {
    run(account, Action::Delete).map(drop)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use zbus::connection::Builder;

    struct Store;
    #[zbus::interface(name = "org.freedesktop.Secret.Service")]
    impl Store {
        fn search_items(
            &self,
            attrs: HashMap<String, String>,
        ) -> zbus::fdo::Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)> {
            assert_eq!(attrs["service"], "invented.service");
            let path = OwnedObjectPath::try_from("/item").unwrap();
            Ok(match attrs["account"].as_str() {
                "locked" => (vec![], vec![path]),
                "absent" => (vec![], vec![]),
                "two" => (vec![path.clone()], vec![path]),
                "denied" => return Err(zbus::fdo::Error::AccessDenied("blocked".into())),
                _ => (vec![path], vec![]),
            })
        }

        fn open_session(&self, algorithm: &str, _input: Value<'_>) -> (Value<'static>, OwnedObjectPath) {
            assert_eq!(algorithm, "plain");
            (Value::from(""), OwnedObjectPath::try_from("/session").unwrap())
        }
    }

    struct Item(Option<Vec<u8>>);
    #[zbus::interface(name = "org.freedesktop.Secret.Item")]
    impl Item {
        fn get_secret(&self, session: OwnedObjectPath) -> Secret {
            (session, vec![], self.0.clone().unwrap(), "text/plain".into())
        }
        fn set_secret(&mut self, secret: Secret) {
            self.0 = Some(secret.2);
        }
        fn delete(&mut self) -> OwnedObjectPath {
            self.0 = None;
            OwnedObjectPath::try_from("/").unwrap()
        }
    }

    #[test]
    fn isolated_peer_checks_identity_passive_reads_denial_and_replacement() {
        async_io::block_on(async {
            let (service, client) = UnixStream::pair().unwrap();
            let server = Builder::async_io_unix_stream(service)
                .server(zbus::Guid::generate())
                .unwrap()
                .p2p()
                .serve_at(ROOT, Store)
                .unwrap()
                .serve_at("/item", Item(Some(b"test".to_vec())))
                .unwrap();
            let client = Builder::async_io_unix_stream(client)
                .p2p()
                .method_timeout(Duration::from_secs(2));
            let (store, bus) = future::try_zip(server.build(), client.build()).await.unwrap();
            let run = |name, action| {
                operate(
                    &bus,
                    Account {
                        service: "invented.service",
                        name,
                    },
                    action,
                )
            };
            assert_eq!(run("locked", Action::Read).await, Err(SecretError::Locked));
            assert_eq!(run("two", Action::Read).await, Err(SecretError::Ambiguous));
            assert_eq!(run("two", Action::Save("new")).await, Err(SecretError::Ambiguous));
            assert_eq!(run("absent", Action::Delete).await, Ok(None));
            assert_eq!(run("absent", Action::Read).await, Ok(None));
            assert_eq!(run("denied", Action::Read).await, Err(SecretError::Denied));
            assert_eq!(run("one", Action::Read).await, Ok(Some("test".into())));
            assert_eq!(run("one", Action::Save("next")).await, Ok(None));
            assert_eq!(run("one", Action::Read).await, Ok(Some("next".into())));
            assert_eq!(run("one", Action::Delete).await, Ok(None));
            let item = store.object_server().interface::<_, Item>("/item").await.unwrap();
            assert!(item.get().await.0.is_none());
        })
    }
}

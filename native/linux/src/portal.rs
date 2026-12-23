//! Request paths are known before a portal call. Install the match first so a
//! fast response (including a restored permission) cannot pass the shell by.
use crate::desktop_focus::Paste;
use futures_util::StreamExt;
use gtk::glib;
use ibis_core::destination::CopyReason;
use std::{collections::HashMap, io, time::Duration};
use zbus::{
    Connection, MatchRule, MessageStream, Proxy,
    message::Type,
    zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Str},
};

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const ROOT: &str = "/org/freedesktop/portal/desktop";
const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";
const REQUEST: &str = "org.freedesktop.portal.Request";
const KEYBOARD: u32 = 1;
const KEY_REPLY: Duration = Duration::from_millis(80);
pub const KEYBOARD_WRITE_BUDGET: Duration = Duration::from_millis(420);

type Options = HashMap<String, OwnedValue>;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub enum Failure {
    Refused,
    Unavailable,
}

struct Portal {
    connection: Connection,
    owner: String,
}

impl Portal {
    async fn open() -> Result<Self> {
        let connection = Connection::session().await?;
        let registration = connection
            .call_method(
                Some(SERVICE),
                ROOT,
                Some("org.freedesktop.host.portal.Registry"),
                "Register",
                &(crate::application_id(), Options::new()),
            )
            .await;
        let owner = match registration
            .ok()
            .and_then(|message| message.header().sender().map(ToString::to_string))
        {
            Some(owner) => owner,
            None => zbus::fdo::DBusProxy::new(&connection)
                .await?
                .get_name_owner(SERVICE.try_into()?)
                .await?
                .to_string(),
        };
        Ok(Self { connection, owner })
    }

    async fn proxy(&self, interface: &'static str) -> zbus::Result<Proxy<'_>> {
        Proxy::new(&self.connection, self.owner.as_str(), ROOT, interface).await
    }

    async fn request<B: serde::Serialize + DynamicType>(
        &self,
        interface: &'static str,
        method: &str,
        body: impl FnOnce(String) -> B,
    ) -> Result<(u32, Options)> {
        let token = format!("ibis_{}", glib::uuid_string_random().replace('-', ""));
        let sender = self
            .connection
            .unique_name()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?
            .as_str()
            .trim_start_matches(':')
            .replace('.', "_");
        let path = format!("{ROOT}/request/{sender}/{token}");
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(self.owner.as_str())?
            .path(path.as_str())?
            .interface(REQUEST)?
            .member("Response")?
            .build();
        let mut responses = MessageStream::for_match_rule(rule, &self.connection, Some(2)).await?;
        let proxy = self.proxy(interface).await?;
        let handle: OwnedObjectPath = proxy.call(method, &body(token)).await?;
        if handle.as_str() != path {
            return Err(io::Error::from(io::ErrorKind::InvalidData).into());
        }
        let response = responses
            .next()
            .await
            .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))??;
        Ok(response.body().deserialize()?)
    }
}

fn string(value: &str) -> OwnedValue {
    Str::from(value).into()
}

fn options(token: &str) -> Options {
    Options::from([("handle_token".into(), string(token))])
}

fn accepted((answer, values): (u32, Options)) -> Result<Options> {
    if answer == 0 {
        Ok(values)
    } else {
        Err(io::Error::from(io::ErrorKind::PermissionDenied).into())
    }
}

/// Check whether the portal has a saved screenshot grant for Ibis.
pub async fn screenshot_granted() -> bool {
    const STORE: &str = "org.freedesktop.impl.portal.PermissionStore";
    let permission = async {
        let response = Connection::session()
            .await?
            .call_method(
                Some(STORE),
                "/org/freedesktop/impl/portal/PermissionStore",
                Some(STORE),
                "GetPermission",
                &("screenshot", "screenshot", crate::application_id()),
            )
            .await?;
        response.body().deserialize::<Vec<String>>()
    };
    matches!(
        glib::future_with_timeout(Duration::from_secs(1), permission).await,
        Ok(Ok(values)) if values == ["yes"]
    )
}

/// Take a full-screen screenshot and return the URI of the saved image.
pub async fn screenshot(parent: &str) -> std::result::Result<String, Failure> {
    let request = async {
        let portal = Portal::open().await.map_err(|_| Failure::Unavailable)?;
        let answer = portal
            .request("org.freedesktop.portal.Screenshot", "Screenshot", |token| {
                // Ibis draws its own area selection over the whole screen:
                // GNOME's interactive tool took no area in a real test.
                let mut opts = options(&token);
                opts.insert("interactive".into(), false.into());
                (parent, opts)
            })
            .await;
        match answer {
            Ok((0, mut values)) => values
                .remove("uri")
                .and_then(|uri| String::try_from(uri).ok())
                .ok_or(Failure::Unavailable),
            Ok((1, _)) => Err(Failure::Refused),
            _ => Err(Failure::Unavailable),
        }
    };
    // The first capture may wait on GNOME's permission question.
    glib::future_with_timeout(Duration::from_secs(300), request)
        .await
        .unwrap_or(Err(Failure::Unavailable))
}

pub async fn request_login(parent: &str, enabled: bool, reason: &str) -> std::result::Result<bool, Failure> {
    let request = async {
        let portal = Portal::open().await.map_err(|error| login_failure(error.as_ref()))?;
        login(&portal, parent, enabled, reason).await
    };
    glib::future_with_timeout(Duration::from_secs(120), request)
        .await
        .unwrap_or(Err(Failure::Refused))
}

fn login_failure(error: &(dyn std::error::Error + 'static)) -> Failure {
    match error.downcast_ref::<zbus::Error>() {
        Some(zbus::Error::FDO(error))
            if matches!(
                **error,
                zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_)
            ) =>
        {
            Failure::Unavailable
        }
        Some(zbus::Error::MethodError(name, _, _))
            if matches!(
                name.as_str(),
                "org.freedesktop.DBus.Error.ServiceUnknown"
                    | "org.freedesktop.DBus.Error.NameHasNoOwner"
                    | "org.freedesktop.DBus.Error.UnknownInterface"
                    | "org.freedesktop.DBus.Error.UnknownMethod"
                    | "org.freedesktop.portal.Error.NotImplemented"
            ) =>
        {
            Failure::Unavailable
        }
        _ => Failure::Refused,
    }
}

async fn login(portal: &Portal, parent: &str, enabled: bool, reason: &str) -> std::result::Result<bool, Failure> {
    if parent.is_empty() {
        return Err(Failure::Refused);
    }
    let answer = portal
        .request("org.freedesktop.portal.Background", "RequestBackground", |token| {
            let mut opts = options(&token);
            opts.insert("autostart".into(), enabled.into());
            opts.insert("reason".into(), string(reason));
            (parent, opts)
        })
        .await;
    match answer {
        Ok((0, mut answer)) => answer
            .remove("autostart")
            .and_then(|value| bool::try_from(value).ok())
            .ok_or(Failure::Refused),
        Ok(_) => Err(Failure::Refused),
        Err(error) => Err(login_failure(error.as_ref())),
    }
}

pub struct Keyboard {
    portal: Portal,
    session: OwnedObjectPath,
}

impl Keyboard {
    pub async fn start(parent: &str, restore: Option<&str>) -> Option<(Self, Option<String>)> {
        glib::future_with_timeout(Duration::from_secs(120), async {
            Self::connect(Portal::open().await?, parent, restore).await
        })
        .await
        .ok()?
        .ok()
    }

    async fn connect(portal: Portal, parent: &str, restore: Option<&str>) -> Result<(Self, Option<String>)> {
        if portal.proxy(REMOTE).await?.get_property::<u32>("version").await? < 2 {
            return Err(io::Error::from(io::ErrorKind::Unsupported).into());
        }
        let mut created = accepted(
            portal
                .request(REMOTE, "CreateSession", |token| {
                    let mut opts = options(&token);
                    opts.insert("session_handle_token".into(), string(&token));
                    opts
                })
                .await?,
        )?;
        // The portal's original session_handle was typed as a string.
        let handle = created
            .remove("session_handle")
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
        let session = if let Ok(path) = OwnedObjectPath::try_from(handle.try_clone()?) {
            path
        } else {
            OwnedObjectPath::try_from(String::try_from(handle)?)?
        };
        accepted(
            portal
                .request(REMOTE, "SelectDevices", |token| {
                    let mut opts = options(&token);
                    opts.insert("types".into(), KEYBOARD.into());
                    opts.insert("persist_mode".into(), 2u32.into());
                    if let Some(restore) = restore {
                        opts.insert("restore_token".into(), string(restore));
                    }
                    (&session, opts)
                })
                .await?,
        )?;
        let mut started = accepted(
            portal
                .request(REMOTE, "Start", |token| (&session, parent, options(&token)))
                .await?,
        )?;
        let devices = started.remove("devices").and_then(|value| u32::try_from(value).ok());
        if devices != Some(KEYBOARD) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
        }
        let token = started
            .remove("restore_token")
            .and_then(|value| String::try_from(value).ok());
        Ok((Self { portal, session }, token))
    }

    pub async fn paste(&self, check: impl Fn() -> std::result::Result<(), CopyReason>) -> Paste {
        let Ok(Ok(proxy)) = glib::future_with_timeout(KEY_REPLY, self.portal.proxy(REMOTE)).await else {
            return Paste::Refused(CopyReason::PasteUnavailable);
        };
        if let Err(reason) = check() {
            return Paste::Refused(reason);
        }
        let key = |keysym, pressed: bool| {
            let body = (&self.session, Options::new(), keysym, u32::from(pressed));
            let proxy = &proxy;
            async move {
                matches!(
                    glib::future_with_timeout(KEY_REPLY, proxy.call::<_, _, ()>("NotifyKeyboardKeysym", &body)).await,
                    Ok(Ok(()))
                )
            }
        };
        let control = 0xffe3i32;
        let v = i32::from(b'v');
        if !key(control, true).await {
            key(control, false).await;
            return Paste::Refused(CopyReason::PasteUnavailable);
        }
        // Awaiting the portal can let another window or clipboard owner take over.
        if let Err(reason) = check() {
            key(control, false).await;
            return Paste::Refused(reason);
        }
        let pressed = key(v, true).await;
        let released = key(v, false).await;
        let control_released = key(control, false).await;
        if pressed && released && control_released {
            Paste::Sent
        } else {
            Paste::Partial
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::RefCell,
        sync::{Arc, Mutex},
    };

    #[test]
    fn login_uses_the_autostart_file_only_if_the_portal_is_missing() {
        let message = zbus::message::Message::signal("/", "org.example.Portal", "Error")
            .unwrap()
            .build(&())
            .unwrap();
        let error = |name: &'static str| zbus::Error::MethodError(name.try_into().unwrap(), None, message.clone());
        assert!(matches!(
            login_failure(&error("org.freedesktop.DBus.Error.UnknownMethod")),
            Failure::Unavailable
        ));
        assert!(matches!(
            login_failure(&error("org.freedesktop.portal.Error.NotAllowed")),
            Failure::Refused
        ));
        assert!(matches!(
            login_failure(&io::Error::from(io::ErrorKind::TimedOut)),
            Failure::Refused
        ));
    }

    async fn answer(
        bus: &Connection,
        header: &zbus::message::Header<'_>,
        mut opts: Options,
        code: u32,
        result: Options,
    ) -> OwnedObjectPath {
        let token = String::try_from(opts.remove("handle_token").unwrap()).unwrap();
        let sender = header.sender().unwrap().as_str();
        let element = sender.trim_start_matches(':').replace('.', "_");
        let path = OwnedObjectPath::try_from(format!("{ROOT}/request/{element}/{token}")).unwrap();
        bus.emit_signal(Some(sender), path.as_str(), REQUEST, "Response", &(code, result))
            .await
            .unwrap();
        path
    }

    struct Background;

    #[zbus::interface(name = "org.freedesktop.portal.Background")]
    impl Background {
        async fn request_background(
            &self,
            parent: &str,
            opts: Options,
            #[zbus(connection)] bus: &Connection,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) -> OwnedObjectPath {
            let enabled = bool::try_from(&opts["autostart"]).unwrap();
            assert!(!<&str>::try_from(&opts["reason"]).unwrap().is_empty());
            // An unparented prompt must never reach the service.
            assert!(!parent.is_empty());
            let status = u32::from(parent == "wayland:cancelled");
            answer(
                bus,
                &header,
                opts,
                status,
                Options::from([("autostart".into(), enabled.into())]),
            )
            .await
        }
    }

    #[gtk::test]
    #[ignore = "requires a disposable session bus"]
    fn background_reads_autostart_and_refusal_from_the_portal() {
        gtk::glib::MainContext::default().block_on(async {
            let host = zbus::connection::Builder::session()
                .unwrap()
                .serve_at(ROOT, Background)
                .unwrap()
                .build()
                .await
                .unwrap();
            let portal = Portal {
                connection: Connection::session().await.unwrap(),
                owner: host.unique_name().unwrap().to_string(),
            };
            assert!(matches!(
                login(&portal, "x11:123", true, "Invented reason").await,
                Ok(true)
            ));
            assert!(matches!(
                login(&portal, "x11:123", false, "Invented reason").await,
                Ok(false)
            ));
            assert!(matches!(
                login(&portal, "wayland:cancelled", true, "Invented reason").await,
                Err(Failure::Refused)
            ));
            assert!(matches!(
                login(&portal, "", true, "Invented reason").await,
                Err(Failure::Refused)
            ));
        });
    }

    type Keys = Arc<Mutex<Vec<(i32, u32)>>>;
    struct Remote(Keys);
    const TEST_SESSION: &str = "/org/freedesktop/portal/desktop/session/ibis_test";

    #[zbus::interface(name = "org.freedesktop.portal.RemoteDesktop")]
    impl Remote {
        #[zbus(property, name = "version")]
        fn version(&self) -> u32 {
            2
        }

        async fn create_session(
            &self,
            opts: Options,
            #[zbus(connection)] bus: &Connection,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) -> OwnedObjectPath {
            answer(
                bus,
                &header,
                opts,
                0,
                Options::from([("session_handle".into(), string(TEST_SESSION))]),
            )
            .await
        }

        async fn select_devices(
            &self,
            session: OwnedObjectPath,
            opts: Options,
            #[zbus(connection)] bus: &Connection,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) -> OwnedObjectPath {
            assert_eq!(session.as_str(), TEST_SESSION);
            assert_eq!(u32::try_from(&opts["types"]).unwrap(), KEYBOARD);
            assert_eq!(u32::try_from(&opts["persist_mode"]).unwrap(), 2);
            assert_eq!(<&str>::try_from(&opts["restore_token"]).unwrap(), "invented-token");
            answer(bus, &header, opts, 0, Options::new()).await
        }

        async fn start(
            &self,
            session: OwnedObjectPath,
            parent: &str,
            opts: Options,
            #[zbus(connection)] bus: &Connection,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) -> OwnedObjectPath {
            assert_eq!(session.as_str(), TEST_SESSION);
            assert_eq!(parent, "wayland:invented-parent");
            answer(
                bus,
                &header,
                opts,
                0,
                Options::from([
                    ("devices".into(), KEYBOARD.into()),
                    ("restore_token".into(), string("replacement-token")),
                ]),
            )
            .await
        }

        fn notify_keyboard_keysym(&self, session: OwnedObjectPath, _opts: Options, key: i32, state: u32) {
            assert_eq!(session.as_str(), TEST_SESSION);
            self.0.lock().unwrap().push((key, state));
        }
    }

    #[gtk::test]
    #[ignore = "requires a disposable session bus"]
    fn remote_desktop_restores_keyboard_only_and_sends_the_paste_chord() {
        gtk::glib::MainContext::default().block_on(async {
            let keys = Keys::default();
            let host = zbus::connection::Builder::session()
                .unwrap()
                .serve_at(ROOT, Remote(keys.clone()))
                .unwrap()
                .build()
                .await
                .unwrap();
            let portal = Portal {
                connection: Connection::session().await.unwrap(),
                owner: host.unique_name().unwrap().to_string(),
            };
            let (keyboard, token) = Keyboard::connect(portal, "wayland:invented-parent", Some("invented-token"))
                .await
                .unwrap();
            assert_eq!(token.as_deref(), Some("replacement-token"));
            for reason in [CopyReason::TargetChanged, CopyReason::ClipboardChanged] {
                let checks = RefCell::new([Ok(()), Err(reason)].into_iter());
                assert_eq!(
                    keyboard.paste(|| checks.borrow_mut().next().unwrap()).await,
                    Paste::Refused(reason)
                );
                assert_eq!(*keys.lock().unwrap(), [(0xffe3, 1), (0xffe3, 0)]);
                keys.lock().unwrap().clear();
            }
            assert_eq!(keyboard.paste(|| Ok(())).await, Paste::Sent);
            assert_eq!(*keys.lock().unwrap(), [(0xffe3, 1), (118, 1), (118, 0), (0xffe3, 0)]);
        });
    }
}

//! Linux XDG GlobalShortcuts client. The desktop owns the trigger and consent.

use std::{
    collections::HashMap,
    future::{Future, poll_fn},
    pin::Pin,
    sync::atomic::{AtomicU64, Ordering},
    task::Poll,
    time::Duration,
};
use zbus::{
    Connection, MatchRule, Message, MessageStream, Proxy,
    export::futures_core::Stream,
    message::Sequence,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

type Dict = HashMap<String, OwnedValue>;
type Shortcuts = Vec<(String, Dict)>;
const SERVICE: &str = "org.freedesktop.portal.Desktop";
const ROOT: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
const REGISTRY: &str = "org.freedesktop.host.portal.Registry";
const ID: &str = "open-ibis";
const CALL: Duration = Duration::from_secs(10);
const RESPONSE: Duration = Duration::from_secs(120);

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Unavailable,
    Denied,
    NeedsLauncher,
}

impl From<()> for Failure {
    fn from((): ()) -> Self {
        Self::Unavailable
    }
}

fn successful((code, values): (u32, Dict)) -> Result<Dict, Failure> {
    match code {
        0 => Ok(values),
        1 => Err(Failure::Denied),
        _ => Err(Failure::Unavailable),
    }
}

fn session_handle(mut values: Dict) -> Result<OwnedObjectPath, ()> {
    let value = values.remove("session_handle").ok_or(())?;
    OwnedObjectPath::try_from(String::try_from(value).map_err(|_| ())?).map_err(|_| ())
}

fn trigger(shortcuts: Shortcuts) -> Option<String> {
    let (_, mut options) = shortcuts.into_iter().find(|(id, _)| id == ID)?;
    let text = String::try_from(options.remove("trigger_description")?).ok()?;
    (!text.is_empty() && text.len() <= 1024 && !text.chars().any(char::is_control)).then_some(text)
}

fn binding(description: &str) -> (&'static str, HashMap<&'static str, Value<'_>>) {
    (
        ID,
        HashMap::from([
            ("description", Value::from(description)),
            ("preferred_trigger", Value::from("CTRL+SHIFT+y")),
        ]),
    )
}

async fn bounded<T, E>(future: impl std::future::Future<Output = Result<T, E>>) -> Result<T, ()> {
    tokio::time::timeout(CALL, future)
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
}

enum Request<'a> {
    Create,
    Bind(&'a OwnedObjectPath, &'a str, &'a str),
    List(&'a OwnedObjectPath),
}

fn create_failure(error: zbus::Error) -> Failure {
    match error {
        zbus::Error::MethodError(name, Some(reason), _)
            if name.as_str() == "org.freedesktop.portal.Error.NotAllowed" && reason == "An app id is required" =>
        {
            Failure::NeedsLauncher
        }
        _ => Failure::Unavailable,
    }
}

/// Subscription is installed before sending, including for immediate responses.
async fn request(proxy: &Proxy<'_>, request: Request<'_>) -> Result<(Dict, Sequence), Failure> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let token = format!("ibis_{}", SERIAL.fetch_add(1, Ordering::Relaxed));
    let sender = proxy.connection().unique_name().ok_or(())?.as_str()[1..].replace('.', "_");
    let path = format!("{ROOT}/request/{sender}/{token}");
    let response = bounded(Proxy::new(
        proxy.connection(),
        proxy.destination().clone(),
        path.as_str(),
        "org.freedesktop.portal.Request",
    ))
    .await?;
    let mut signals = bounded(response.receive_signal("Response")).await?;
    let mut options = HashMap::from([("handle_token", Value::from(token.as_str()))]);
    let returned: OwnedObjectPath = match request {
        Request::Create => {
            options.insert("session_handle_token", Value::from(token.as_str()));
            tokio::time::timeout(CALL, proxy.call("CreateSession", &(options,)))
                .await
                .map_err(|_| ())?
                .map_err(create_failure)?
        }
        Request::Bind(session, parent, description) => {
            bounded(proxy.call("BindShortcuts", &(session, vec![binding(description)], parent, options))).await?
        }
        Request::List(session) => bounded(proxy.call("ListShortcuts", &(session, options))).await?,
    };
    if returned.as_str() != path {
        return Err(Failure::Unavailable);
    }
    let response_signal = poll_fn(|cx| Pin::new(&mut signals).poll_next(cx));
    // Consent belongs to the person. Keep waiting for a reply or for the
    // session/portal to close, even if they leave the dialog open.
    let result = match request {
        Request::Bind(..) => Ok(response_signal.await),
        _ => tokio::time::timeout(RESPONSE, response_signal).await,
    };
    match result {
        Ok(Some(message)) => Ok((
            successful(message.body().deserialize().map_err(|_| ())?)?,
            message.recv_position(),
        )),
        _ => {
            let _ = bounded(response.call::<_, _, ()>("Close", &())).await;
            Err(Failure::Unavailable)
        }
    }
}

#[derive(PartialEq, Eq)]
pub enum Event {
    WaitingForApproval,
    Trigger(Option<String>),
    Activated(Option<String>),
}

// Tokens are opaque, native-only focus authorization: never serialize, persist
// or expose them to diagnostics/WebView events. The GTK adapter consumes them.
impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WaitingForApproval => f.write_str("WaitingForApproval"),
            Self::Trigger(label) => f.debug_tuple("Trigger").field(label).finish(),
            Self::Activated(_) => f.write_str("Activated([redacted])"),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Signal {
    Event(Event),
    Closed,
}

fn focus_token(token: Option<String>) -> Option<String> {
    token.filter(|value| !value.is_empty() && value.len() <= 4096 && !value.contains('\0'))
}

fn signal(message: &Message, session: &OwnedObjectPath) -> Option<Signal> {
    let header = message.header();
    if header.interface()?.as_str() == "org.freedesktop.portal.Session"
        && header.path()?.as_str() == session.as_str()
        && header.member()?.as_str() == "Closed"
    {
        let _: (Dict,) = message.body().deserialize().ok()?;
        return Some(Signal::Closed);
    }
    if header.path()?.as_str() != ROOT || header.interface()?.as_str() != INTERFACE {
        return None;
    }
    match header.member()?.as_str() {
        "Activated" => {
            let (handle, id, _, mut options): (OwnedObjectPath, String, u64, Dict) =
                message.body().deserialize().ok()?;
            (handle == *session && id == ID).then(|| {
                let token = focus_token(
                    options
                        .remove("activation_token")
                        .and_then(|value| String::try_from(value).ok()),
                );
                Signal::Event(Event::Activated(token))
            })
        }
        "ShortcutsChanged" => {
            let (handle, shortcuts): (OwnedObjectPath, Shortcuts) = message.body().deserialize().ok()?;
            (handle == *session).then(|| Signal::Event(Event::Trigger(trigger(shortcuts))))
        }
        _ => None,
    }
}

/// Session setup is separate from binding so the activation listener can be
/// installed and drained before BindShortcuts presents the consent dialog.
pub struct Portal {
    connection: Connection,
    owner: String,
    session: OwnedObjectPath,
    owner_changes: MessageStream,
    configure: Configure,
}

#[derive(Clone)]
pub struct Configure {
    connection: Connection,
    owner: String,
    session: OwnedObjectPath,
    version: u32,
}

impl Configure {
    pub fn supported(&self) -> bool {
        self.version >= 2
    }

    pub async fn open(&self, parent: &str) -> Result<(), Failure> {
        if !self.supported() || parent.is_empty() {
            return Err(Failure::Unavailable);
        }
        let proxy = bounded(Proxy::new(&self.connection, self.owner.as_str(), ROOT, INTERFACE)).await?;
        bounded(proxy.call::<_, _, ()>("ConfigureShortcuts", &(&self.session, parent, Dict::new())))
            .await
            .map_err(Into::into)
    }
}

impl Portal {
    pub fn configure(&self) -> Configure {
        self.configure.clone()
    }

    pub async fn connect(app_id: Option<&str>) -> Result<Self, Failure> {
        let connection = bounded(Connection::session()).await?;
        let bus = bounded(zbus::fdo::DBusProxy::new(&connection)).await?;
        // Subscribe before activation/owner resolution/session creation: even
        // a still-live unique connection may stop owning the portal meanwhile.
        // Even release/reacquisition by that connection invalidates this setup.
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")
            .map_err(|_| ())?
            .path("/org/freedesktop/DBus")
            .map_err(|_| ())?
            .interface("org.freedesktop.DBus")
            .map_err(|_| ())?
            .member("NameOwnerChanged")
            .map_err(|_| ())?
            .arg(0, SERVICE)
            .map_err(|_| ())?
            .build();
        let owner_changes = bounded(MessageStream::for_match_rule(rule, &connection, Some(64))).await?;
        let registered_owner = if let Some(app_id) = app_id {
            // Register is the first portal call on this peer and activates the service.
            // A sandbox or launcher can already provide an identity if registration fails.
            bounded(connection.call_method(Some(SERVICE), ROOT, Some(REGISTRY), "Register", &(app_id, Dict::new())))
                .await
                .ok()
                .and_then(|reply| reply.header().sender().map(ToString::to_string))
        } else {
            let service = bounded(Proxy::new(&connection, SERVICE, ROOT, INTERFACE)).await?;
            let _: u32 = bounded(service.get_property("version")).await?;
            None
        };
        let owner = match registered_owner {
            Some(owner) => owner,
            None => bounded(bus.get_name_owner(SERVICE.try_into().map_err(|_| ())?))
                .await?
                .to_string(),
        };
        let proxy = bounded(Proxy::new(&connection, owner.as_str(), ROOT, INTERFACE)).await?;
        // Configuration capability must belong to the same unique owner as
        // the session, even if the service changed hands during activation.
        let version: u32 = bounded(proxy.get_property("version")).await?;
        if version == 0 {
            return Err(Failure::Unavailable);
        }
        let session = session_handle(request(&proxy, Request::Create).await?.0)?;
        let configure = Configure {
            connection: connection.clone(),
            owner: owner.clone(),
            session: session.clone(),
            version,
        };
        Ok(Self {
            connection: connection.clone(),
            owner,
            session,
            owner_changes,
            configure,
        })
    }

    /// Consume the session so BindShortcuts cannot be repeated or run concurrently.
    /// Drain before and during Bind/List, including while consent is pending.
    /// Activation is coalesced until consent succeeds; denial emits no events.
    /// Closed/owner loss/transport failure ends this session. App wiring and owner restart
    /// recovery remain separate; callbacks must not block this signal loop.
    pub async fn run(self, parent: &str, description: &str, mut emit: impl FnMut(Event)) -> Result<(), Failure> {
        if parent.is_empty() || description.is_empty() {
            return Err(Failure::Unavailable);
        }
        let Self {
            connection,
            owner,
            session,
            mut owner_changes,
            configure: _,
        } = self;
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(owner.as_str())
            .map_err(|_| ())?
            .path_namespace(ROOT)
            .map_err(|_| ())?
            .build();
        let mut signals = bounded(MessageStream::for_match_rule(rule, &connection, Some(64))).await?;
        let mut binding = std::pin::pin!(Self::bind(&connection, &owner, &session, parent, description));
        emit(Event::WaitingForApproval);
        let mut ready = false;
        let mut completed = None;
        let mut remaining = 0usize;
        let mut activation = None;
        let mut changed = None;
        loop {
            enum Next {
                Bound(Result<(Option<String>, Sequence), Failure>),
                Signal(Option<zbus::Result<Message>>),
                Owner(Option<zbus::Result<Message>>),
            }
            let next = poll_fn(|cx| {
                // Ownership loss wins over buffered consent/activation events.
                if let Poll::Ready(message) = Pin::new(&mut owner_changes).poll_next(cx) {
                    return Poll::Ready(Next::Owner(message));
                }
                if !ready
                    && completed.is_none()
                    && let Poll::Ready(result) = binding.as_mut().poll(cx)
                {
                    completed = Some(result);
                    remaining = signals.max_queued();
                }
                // All earlier signals are already queued. One queue's capacity
                // drains them (including Closed) without starvation by new signals.
                if (completed.is_none() || remaining > 0)
                    && let Poll::Ready(message) = Pin::new(&mut signals).poll_next(cx)
                {
                    remaining = remaining.saturating_sub(1);
                    return Poll::Ready(Next::Signal(message));
                }
                completed
                    .take()
                    .map_or(Poll::Pending, |result| Poll::Ready(Next::Bound(result)))
            })
            .await;
            match next {
                Next::Bound(result) => {
                    let (initial, position) = result?;
                    ready = true;
                    let newer = changed.take().filter(|(_, sequence)| *sequence > position);
                    emit(Event::Trigger(newer.map(|(label, _)| label).unwrap_or(initial)));
                    if let Some(event) = activation.take() {
                        emit(event);
                    }
                }
                Next::Signal(Some(Ok(message))) => match signal(&message, &session) {
                    Some(Signal::Closed) => return Err(Failure::Unavailable),
                    Some(Signal::Event(event)) if ready => emit(event),
                    // Keep the latest event, even when its optional token is absent
                    // or malformed: retaining an older authorization would reuse it.
                    Some(Signal::Event(event @ Event::Activated(_))) => activation = Some(event),
                    Some(Signal::Event(Event::Trigger(label))) => changed = Some((label, message.recv_position())),
                    Some(Signal::Event(Event::WaitingForApproval)) => {}
                    None => {}
                },
                Next::Signal(_) => return Err(Failure::Unavailable),
                Next::Owner(Some(Ok(message))) => {
                    let (name, old, new): (String, String, String) = message.body().deserialize().map_err(|_| ())?;
                    if name == SERVICE && old == owner && new != owner {
                        return Err(Failure::Unavailable);
                    }
                }
                Next::Owner(_) => return Err(Failure::Unavailable),
            }
            tokio::task::yield_now().await;
        }
    }

    async fn bind(
        connection: &Connection,
        owner: &str,
        session: &OwnedObjectPath,
        parent: &str,
        description: &str,
    ) -> Result<(Option<String>, Sequence), Failure> {
        let proxy = bounded(Proxy::new(connection, owner, ROOT, INTERFACE)).await?;
        let bound = request(&proxy, Request::Bind(session, parent, description)).await?;
        let listed = request(&proxy, Request::List(session)).await.unwrap_or(bound);
        Ok((
            listed
                .0
                .get("shortcuts")
                .and_then(|value| value.try_clone().ok())
                .and_then(|value| Shortcuts::try_from(value).ok())
                .and_then(trigger),
            listed.1,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dict(key: &str, text: &str) -> Dict {
        HashMap::from([(key.into(), zbus::zvariant::Str::from(text).into())])
    }

    #[test]
    fn session_handle_is_a_string_and_failures_are_not_success() {
        assert!(session_handle(dict("session_handle", "/session/one")).is_ok());
        assert!(session_handle(dict("session_handle", "bad path")).is_err());
        assert!(session_handle(HashMap::from([("session_handle".into(), 4u32.into())])).is_err());
        assert!(session_handle(HashMap::new()).is_err());
        assert_eq!(successful((1, HashMap::new())), Err(Failure::Denied));
        assert_eq!(successful((2, HashMap::new())), Err(Failure::Unavailable));
        assert!(successful((0, HashMap::new())).is_ok());
    }

    #[test]
    fn only_the_desktop_trigger_for_our_action_is_displayed() {
        let entry = |id: &str, label: &str| (id.into(), dict("trigger_description", label));
        assert_eq!(
            trigger(vec![entry("other", "wrong"), entry(ID, "Strg+Umschalt+Y")]),
            Some("Strg+Umschalt+Y".into())
        );
        assert_eq!(trigger(vec![]), None);
        assert_eq!(trigger(vec![entry(ID, "")]), None);
        assert_eq!(trigger(vec![entry(ID, &"x".repeat(1025))]), None);
        assert_eq!(trigger(vec![entry(ID, "bad\nlabel")]), None);
        let options = binding("Öffnen");
        assert_eq!(<&str>::try_from(&options.1["description"]).ok(), Some("Öffnen"));
        assert_eq!(options.0, ID);
        assert_eq!(
            <&str>::try_from(&options.1["preferred_trigger"]).ok(),
            Some("CTRL+SHIFT+y")
        );
    }

    #[test]
    fn signals_require_our_session_action_interface_and_well_formed_body() -> Result<(), Box<dyn std::error::Error>> {
        let session = OwnedObjectPath::try_from(format!("{ROOT}/session/one"))?;
        let other = OwnedObjectPath::try_from(format!("{ROOT}/session/other")).map_err(zbus::Error::from)?;
        let activated = |path: &str, interface: &str, handle: &OwnedObjectPath, id: &str| -> zbus::Result<Message> {
            Message::signal(path, interface, "Activated")?.build(&(handle, id, 0u64, Dict::new()))
        };
        assert_eq!(
            signal(&activated(ROOT, INTERFACE, &session, ID)?, &session),
            Some(Signal::Event(Event::Activated(None)))
        );
        for message in [
            activated(ROOT, INTERFACE, &other, ID)?,
            activated(ROOT, INTERFACE, &session, "other-action")?,
            activated(other.as_str(), INTERFACE, &session, ID)?,
            activated(ROOT, "org.example.Other", &session, ID)?,
            Message::signal(ROOT, INTERFACE, "Activated")?.build(&("malformed",))?,
        ] {
            assert_eq!(signal(&message, &session), None);
        }
        let changed = |shortcuts: Shortcuts| -> zbus::Result<Message> {
            Message::signal(ROOT, INTERFACE, "ShortcutsChanged")?.build(&(&session, shortcuts))
        };
        assert_eq!(
            signal(&changed(vec![])?, &session),
            Some(Signal::Event(Event::Trigger(None)))
        );
        assert_eq!(
            signal(
                &changed(vec![(ID.into(), dict("trigger_description", "bad\nlabel"))])?,
                &session
            ),
            Some(Signal::Event(Event::Trigger(None)))
        );
        let closed = |path: &str| -> zbus::Result<Message> {
            Message::signal(path, "org.freedesktop.portal.Session", "Closed")?.build(&(Dict::new(),))
        };
        assert_eq!(signal(&closed(session.as_str())?, &session), Some(Signal::Closed));
        assert_eq!(signal(&closed(other.as_str())?, &session), None);
        Ok(())
    }

    #[test]
    fn focus_tokens_reject_empty_oversized_and_nul_values_before_ffi() {
        assert_eq!(
            focus_token(Some("synthetic-研究-<opaque>".into())),
            Some("synthetic-研究-<opaque>".into())
        );
        for token in [
            None,
            Some(String::new()),
            Some("x".repeat(4097)),
            Some("bad\0token".into()),
        ] {
            assert_eq!(focus_token(token), None);
        }
    }

    #[test]
    fn activation_tokens_stay_native_and_debug_is_redacted() -> Result<(), Box<dyn std::error::Error>> {
        let session = OwnedObjectPath::try_from(format!("{ROOT}/session/one"))?;
        let token = "synthetic-token-研究-<opaque>";
        for (options, expected) in [
            (dict("activation_token", token), Some(token.to_string())),
            (dict("activation_token", ""), None),
            (Dict::new(), None),
            (HashMap::from([("activation_token".into(), 4u32.into())]), None),
        ] {
            let message = Message::signal(ROOT, INTERFACE, "Activated")?.build(&(&session, ID, 0u64, options))?;
            assert_eq!(
                signal(&message, &session),
                Some(Signal::Event(Event::Activated(expected)))
            );
        }
        let event = Event::Activated(Some(token.to_string()));
        let debug = format!("{event:?}");
        assert_eq!(debug, "Activated([redacted])");
        assert!(!debug.contains(token));
        Ok(())
    }

    mod private_bus {
        use super::*;
        use std::sync::{Arc, Mutex, atomic::AtomicU32};

        const APP_ID: &str = "org.example.Ibis";
        const PARENT: &str = "wayland:synthetic-toplevel";
        type Registration = Arc<Mutex<Option<String>>>;

        struct Fake(Arc<AtomicU32>, Option<Registration>);
        struct Registry(Registration);

        #[derive(Debug, zbus::DBusError)]
        #[zbus(prefix = "org.freedesktop.portal.Error")]
        enum CreateError {
            NotAllowed(String),
            #[zbus(error)]
            ZBus(zbus::Error),
        }

        #[zbus::interface(name = "org.freedesktop.host.portal.Registry")]
        impl Registry {
            fn register(&self, app_id: &str, options: Dict, #[zbus(header)] header: zbus::message::Header<'_>) {
                assert_eq!(app_id, APP_ID);
                assert!(options.is_empty());
                let sender = header.sender().expect("registration sender");
                assert!(self.0.lock().unwrap().replace(sender.to_string()).is_none());
            }
        }

        async fn respond(
            code: u32,
            values: Dict,
            options: Dict,
            connection: &Connection,
            header: zbus::message::Header<'_>,
        ) -> zbus::fdo::Result<OwnedObjectPath> {
            let sender = header
                .sender()
                .ok_or_else(|| zbus::fdo::Error::Failed("sender".into()))?;
            let token = <&str>::try_from(&options["handle_token"]).map_err(zbus::Error::from)?;
            let sender_path = sender.as_str()[1..].replace('.', "_");
            let path = OwnedObjectPath::try_from(format!("{ROOT}/request/{sender_path}/{token}"))
                .map_err(zbus::Error::from)?;
            // Deliberately respond before returning the request handle.
            connection
                .emit_signal(
                    Some(sender.as_str()),
                    &path,
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(code, values),
                )
                .await?;
            Ok(path)
        }

        async fn emit(
            connection: &Connection,
            member: &str,
            body: &(impl zbus::export::serde::Serialize + zbus::zvariant::DynamicType),
        ) -> zbus::Result<()> {
            connection
                .emit_signal(None::<&str>, ROOT, INTERFACE, member, body)
                .await
        }

        #[zbus::interface(name = "org.freedesktop.portal.GlobalShortcuts")]
        impl Fake {
            #[zbus(property, name = "version")]
            async fn version(&self, #[zbus(connection)] connection: &Connection) -> zbus::fdo::Result<u32> {
                if let Some(registration) = &self.1 {
                    assert!(registration.lock().unwrap().is_some(), "Register must precede version");
                }
                if self.0.load(Ordering::Relaxed) == 7 {
                    // Ownership changes before GetNameOwner or CreateSession.
                    connection.release_name(SERVICE).await?;
                    connection
                        .request_name_with_flags(SERVICE, zbus::fdo::RequestNameFlags::AllowReplacement.into())
                        .await?;
                }
                Ok(match self.0.load(Ordering::Relaxed) {
                    13 => 1,
                    14 => 0,
                    _ => 2,
                })
            }

            async fn configure_shortcuts(
                &self,
                session: OwnedObjectPath,
                parent: String,
                options: Dict,
            ) -> zbus::fdo::Result<()> {
                assert_ne!(self.0.load(Ordering::Relaxed), 13, "version 1 must never be configured");
                assert_eq!(session.as_str(), format!("{ROOT}/session/fake"));
                assert_eq!(parent, PARENT);
                assert!(options.is_empty());
                Ok(())
            }

            async fn create_session(
                &self,
                options: Dict,
                #[zbus(connection)] connection: &Connection,
                #[zbus(header)] header: zbus::message::Header<'_>,
            ) -> Result<OwnedObjectPath, CreateError> {
                if let Some(registration) = &self.1 {
                    assert_eq!(
                        registration.lock().unwrap().as_deref(),
                        header.sender().map(|sender| sender.as_str()),
                        "Register and CreateSession must use the same D-Bus peer"
                    );
                }
                let code = self.0.load(Ordering::Relaxed);
                if code == 16 {
                    return Err(CreateError::NotAllowed("An app id is required".into()));
                }
                if code == 6 {
                    // The unique connection stays alive and responds, without Closed.
                    connection.release_name(SERVICE).await?;
                }
                respond(
                    if code >= 6 { 0 } else { code },
                    dict("session_handle", &format!("{ROOT}/session/fake")),
                    options,
                    connection,
                    header,
                )
                .await
                .map_err(zbus::Error::from)
                .map_err(Into::into)
            }

            async fn bind_shortcuts(
                &self,
                session: OwnedObjectPath,
                shortcuts: Shortcuts,
                parent: String,
                options: Dict,
                #[zbus(connection)] connection: &Connection,
                #[zbus(header)] header: zbus::message::Header<'_>,
            ) -> zbus::fdo::Result<OwnedObjectPath> {
                assert_eq!(shortcuts.len(), 1);
                assert_eq!(parent, PARENT);
                assert_eq!(shortcuts[0].0, ID);
                assert_eq!(<&str>::try_from(&shortcuts[0].1["description"]).ok(), Some("Öffnen"));
                assert_eq!(
                    <&str>::try_from(&shortcuts[0].1["preferred_trigger"]).ok(),
                    Some("CTRL+SHIFT+y")
                );
                let other = OwnedObjectPath::try_from(format!("{ROOT}/session/other")).map_err(zbus::Error::from)?;
                // Exceed zbus's default signal queue while the method is pending.
                for _ in 0..128 {
                    emit(connection, "Activated", &(&other, ID, 0u64, Dict::new())).await?;
                }
                let code = self.0.load(Ordering::Relaxed);
                for id in ["other-action", ID] {
                    let options = if matches!(code, 1..=3 | 10..=12) {
                        dict("activation_token", "synthetic-old-token")
                    } else {
                        Dict::new()
                    };
                    emit(connection, "Activated", &(&session, id, 0u64, options)).await?;
                }
                if code >= 10 {
                    let latest = match code {
                        10 => dict("activation_token", "synthetic-latest-token"),
                        11 => Dict::new(),
                        _ => HashMap::from([("activation_token".into(), 4u32.into())]),
                    };
                    emit(connection, "Activated", &(&session, ID, 0u64, latest)).await?;
                    // A wrong action must not replace our latest token.
                    emit(
                        connection,
                        "Activated",
                        &(&session, "other-action", 0u64, dict("activation_token", "wrong-token")),
                    )
                    .await?;
                }
                emit(connection, "Activated", &("malformed",)).await?;
                for (handle, label) in [(&session, "Alt+Y"), (&other, "wrong")] {
                    emit(
                        connection,
                        "ShortcutsChanged",
                        &(handle, vec![(ID.to_string(), dict("trigger_description", label))]),
                    )
                    .await?;
                }
                let code = self.0.load(Ordering::Relaxed);
                respond(
                    if code >= 3 { 0 } else { code },
                    Dict::new(),
                    options,
                    connection,
                    header,
                )
                .await
            }

            async fn list_shortcuts(
                &self,
                session: OwnedObjectPath,
                options: Dict,
                #[zbus(connection)] connection: &Connection,
                #[zbus(header)] header: zbus::message::Header<'_>,
            ) -> zbus::fdo::Result<OwnedObjectPath> {
                if self.0.load(Ordering::Relaxed) == 3 {
                    connection
                        .emit_signal(
                            None::<&str>,
                            &session,
                            "org.freedesktop.portal.Session",
                            "Closed",
                            &(Dict::new(),),
                        )
                        .await?;
                }
                let label = if self.0.load(Ordering::Relaxed) == 15 {
                    ""
                } else {
                    "Ctrl+Shift+Y"
                };
                let shortcuts = vec![(ID.to_string(), dict("trigger_description", label))];
                let values = HashMap::from([(
                    "shortcuts".into(),
                    Value::new(shortcuts).try_to_owned().map_err(zbus::Error::from)?,
                )]);
                let path = respond(0, values, options, connection, header).await?;
                if self.0.load(Ordering::Relaxed) == 4 {
                    emit(
                        connection,
                        "ShortcutsChanged",
                        &(&session, vec![(ID.to_string(), dict("trigger_description", "Alt+Y"))]),
                    )
                    .await?;
                }
                if self.0.load(Ordering::Relaxed) == 5 {
                    let server = connection.clone();
                    let active = self.0.clone();
                    connection
                        .executor()
                        .spawn(
                            async move {
                                while active.load(Ordering::Relaxed) == 5 {
                                    if emit(&server, "Activated", &(&session, "other-action", 0u64, Dict::new()))
                                        .await
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                            },
                            "portal-test-flood",
                        )
                        .detach();
                }
                Ok(path)
            }
        }

        #[test]
        fn immediate_response_on_a_private_bus() -> Result<(), Box<dyn std::error::Error>> {
            if std::env::var_os("IBIS_PRIVATE_PORTAL_TEST").is_none() {
                // Nix builds have no host /etc/dbus-1/session.conf.
                let config_dir = tempfile::tempdir()?;
                let config = config_dir.path().join("session.conf");
                std::fs::write(
                    &config,
                    r#"<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen>
<policy context="default"><allow send_destination="*"/><allow eavesdrop="true"/>
<allow own="*"/></policy></busconfig>"#,
                )?;
                let status = std::process::Command::new("dbus-run-session")
                    .arg("--config-file")
                    .arg(config)
                    .arg("--")
                    .arg(std::env::current_exe()?)
                    .args([
                        "--exact",
                        "shortcut_portal::tests::private_bus::immediate_response_on_a_private_bus",
                    ])
                    .env("IBIS_PRIVATE_PORTAL_TEST", "1")
                    .status()?;
                assert!(status.success());
                return Ok(());
            }
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(async {
                    let code = Arc::new(AtomicU32::new(0));
                    let server = zbus::connection::Builder::session()?
                        .name(SERVICE)?
                        .serve_at(ROOT, Fake(code.clone(), None))?
                        .build()
                        .await?;
                    let portal = Portal::connect(None).await.map_err(|_| "session failed")?;
                    assert_eq!(portal.session.as_str(), format!("{ROOT}/session/fake"));
                    assert_eq!(portal.configure.version, 2);
                    assert_eq!(portal.configure.open("").await, Err(Failure::Unavailable));
                    assert_eq!(portal.configure.open(PARENT).await, Ok(()));
                    code.store(13, Ordering::Relaxed);
                    let v1 = Portal::connect(Some(APP_ID))
                        .await
                        .map_err(|_| "version 1 session failed")?;
                    assert_eq!(v1.configure.version, 1);
                    assert_eq!(v1.configure.open(PARENT).await, Err(Failure::Unavailable));
                    code.store(14, Ordering::Relaxed);
                    assert!(matches!(Portal::connect(None).await, Err(Failure::Unavailable)));
                    code.store(16, Ordering::Relaxed);
                    assert!(matches!(
                        Portal::connect(Some(APP_ID)).await,
                        Err(Failure::NeedsLauncher)
                    ));
                    for response in [0, 1, 2, 3, 4, 5, 10, 11, 12, 15] {
                        code.store(0, Ordering::Relaxed);
                        let portal = Portal::connect(None).await.map_err(|_| "session failed")?;
                        code.store(response, Ordering::Relaxed);
                        let mut events = Vec::new();
                        let mut close_task = None;
                        let session = portal.session.clone();
                        let result = tokio::time::timeout(Duration::from_secs(3), async {
                            let result = portal
                                .run(PARENT, "Öffnen", |event| {
                                    if matches!(event, Event::Activated(_)) {
                                        code.store(0, Ordering::Relaxed);
                                        let server = server.clone();
                                        let session = session.clone();
                                        close_task = Some(tokio::spawn(async move {
                                            server
                                                .emit_signal(
                                                    None::<&str>,
                                                    &session,
                                                    "org.freedesktop.portal.Session",
                                                    "Closed",
                                                    &(Dict::new(),),
                                                )
                                                .await
                                        }));
                                    }
                                    events.push(event);
                                })
                                .await;
                            if let Some(task) = close_task {
                                task.await??;
                            }
                            Ok::<_, Box<dyn std::error::Error>>(result)
                        })
                        .await
                        .map_err(|_| "signal draining must not hang")??;
                        if matches!(response, 0 | 4 | 5 | 10..=12 | 15) {
                            let label = match response {
                                15 => None, // Hyprland succeeds with an empty trigger; activation must still work.
                                4 => Some("Alt+Y".into()),
                                _ => Some("Ctrl+Shift+Y".into()),
                            };
                            let token = (response == 10).then(|| "synthetic-latest-token".to_string());
                            assert_eq!(
                                events,
                                [
                                    Event::WaitingForApproval,
                                    Event::Trigger(label),
                                    Event::Activated(token)
                                ]
                            );
                        } else {
                            assert_eq!(events, [Event::WaitingForApproval], "consent failure must not activate");
                        }
                        assert_eq!(
                            result,
                            Err(if response == 1 {
                                Failure::Denied
                            } else {
                                Failure::Unavailable
                            })
                        );
                    }
                    code.store(1, Ordering::Relaxed);
                    assert!(matches!(Portal::connect(None).await, Err(Failure::Denied)));
                    code.store(2, Ordering::Relaxed);
                    assert!(matches!(Portal::connect(None).await, Err(Failure::Unavailable)));
                    ownership_changes_end_managed_sessions(&server, &code).await?;
                    server.release_name(SERVICE).await?;
                    registers_with_each_new_portal_owner().await?;
                    Ok(())
                })
        }

        async fn registers_with_each_new_portal_owner() -> Result<(), Box<dyn std::error::Error>> {
            for _ in 0..2 {
                let registration = Arc::new(Mutex::new(None));
                let service = zbus::connection::Builder::session()?
                    .name(SERVICE)?
                    .serve_at(ROOT, Registry(registration.clone()))?
                    .serve_at(ROOT, Fake(Arc::new(AtomicU32::new(0)), Some(registration)))?
                    .build()
                    .await?;
                let portal = Portal::connect(Some(APP_ID))
                    .await
                    .map_err(|_| "registered session failed")?;
                assert_eq!(
                    Some(portal.owner.as_str()),
                    service.unique_name().map(|name| name.as_str())
                );
                service.release_name(SERVICE).await?;
            }
            Ok(())
        }

        async fn ownership_changes_end_managed_sessions(
            server: &Connection,
            code: &Arc<AtomicU32>,
        ) -> Result<(), Box<dyn std::error::Error>> {
            let replacement = zbus::connection::Builder::session()?
                .serve_at(ROOT, Fake(Arc::new(AtomicU32::new(0)), None))?
                .build()
                .await?;
            for phase in [6, 7, 8, 9] {
                server.release_name(SERVICE).await?;
                server
                    .request_name_with_flags(SERVICE, zbus::fdo::RequestNameFlags::AllowReplacement.into())
                    .await?;
                code.store(if phase <= 7 { phase } else { 0 }, Ordering::Relaxed);
                let portal = Portal::connect(None).await.map_err(|_| "owner-loss setup failed")?;
                code.store(0, Ordering::Relaxed);
                if phase >= 8 {
                    server.request_name("org.example.Unrelated").await?;
                    server.release_name("org.example.Unrelated").await?;
                    server
                        .emit_signal(
                            None::<&str>,
                            "/org/freedesktop/DBus",
                            "org.freedesktop.DBus",
                            "NameOwnerChanged",
                            &(SERVICE, portal.owner.as_str(), ""),
                        )
                        .await?;
                }
                let mut events = Vec::new();
                let mut change_task = None;
                let result = tokio::time::timeout(Duration::from_secs(3), async {
                    let result = portal
                        .run(PARENT, "Öffnen", |event| {
                            if matches!(event, Event::Trigger(_)) && phase >= 8 {
                                let old = server.clone();
                                let new = replacement.clone();
                                change_task = Some(tokio::spawn(async move {
                                    if phase == 8 {
                                        old.release_name(SERVICE).await?;
                                    } else {
                                        let flags = zbus::fdo::RequestNameFlags::ReplaceExisting
                                            | zbus::fdo::RequestNameFlags::DoNotQueue;
                                        new.request_name_with_flags(SERVICE, flags).await?;
                                    }
                                    // A stale old-owner activation must not escape after loss.
                                    let session = OwnedObjectPath::try_from(format!("{ROOT}/session/fake"))?;
                                    emit(&old, "Activated", &(&session, ID, 0u64, Dict::new())).await
                                }));
                            }
                            events.push(event);
                        })
                        .await;
                    if let Some(task) = change_task {
                        task.await??;
                    }
                    Ok::<_, Box<dyn std::error::Error>>(result)
                })
                .await
                .map_err(|_| "owner loss without Closed must terminate the session")??;
                assert_eq!(result, Err(Failure::Unavailable));
                if phase <= 7 {
                    assert_eq!(
                        events,
                        [Event::WaitingForApproval],
                        "ownership loss must precede activation"
                    );
                } else {
                    assert_eq!(
                        events,
                        [
                            Event::WaitingForApproval,
                            Event::Trigger(Some("Ctrl+Shift+Y".into())),
                            Event::Activated(None)
                        ]
                    );
                }
                replacement.release_name(SERVICE).await?;
            }
            Ok(())
        }
    }
}

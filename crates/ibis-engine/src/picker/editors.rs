//! The engine's Cite as You Write endpoint. One waiting request belongs to
//! one picker opening and ends with that opening or its HTTP connection.

mod http;

use crate::cayw::{self, CaywOutput, CaywPick, Refusal};
use crate::events::Subscription;
use crate::google_docs::GoogleDocs;
use crate::outputs::{self, OutputInfo};
use crate::settings::{self, EditorEndpoint, Owner};
use ibis_core::contract::events::Event;
use ibis_core::contract::picker::{DeliveryId, PickerPickResult, PickerWordCitation};
use ibis_core::contract::settings::SettingsEditorEndpoint;
use ibis_core::contract::{CitationForm, EngineError, OutputSpec};
use ibis_os::sync::MutexExt;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(super) struct Request {
    pub id: String,
    pub format: std::borrow::Cow<'static, OutputInfo>,
    pub form: CitationForm,
    pub copy: bool,
    /// A Google document asks, not a text editor.
    pub docs: bool,
}

struct Pending {
    request: Request,
    claimed: bool,
    until: Instant,
    answer: Option<mpsc::SyncSender<http::Answer>>,
}

#[derive(Default)]
struct State {
    shells: Vec<Weak<Subscription>>,
    generation: u64,
    listener: Option<(EditorEndpoint, http::Listener, std::fs::File)>,
    pending: Option<Pending>,
    // Never advertise or reopen an address that another process might have
    // learned, even if saving the change that turns it off failed.
    refused: Option<EditorEndpoint>,
    note: Option<&'static str>,
}

pub struct Editors {
    owner: Arc<Owner>,
    issuer: Option<u64>,
    /// Serialize bind and shutdown without holding state while joining the listener.
    lifecycle: Mutex<()>,
    state: Mutex<State>,
}

impl Editors {
    pub(super) fn new(owner: Arc<Owner>) -> Arc<Self> {
        let issuer = getrandom::u64().ok();
        Arc::new(Self {
            owner,
            issuer,
            lifecycle: Mutex::default(),
            state: Mutex::default(),
        })
    }

    pub(super) fn attach(self: &Arc<Self>, changes: &Arc<Subscription>) -> Attached {
        let _lifecycle = self.lifecycle.recover_lock();
        let shell = Arc::downgrade(changes);
        self.state.recover_lock().shells.push(shell.clone());
        self.refresh_listener();
        changes.view(self.state.recover_lock().event());
        Attached(self.clone(), shell)
    }

    fn configured(&self) -> Option<EditorEndpoint> {
        self.owner.view().cites().ok()?.device.editor_endpoint.clone()
    }

    /// Settings changes take effect before the reply. The settings stream also
    /// takes up outside edits published by the settings owner.
    pub(super) fn refresh(self: &Arc<Self>) {
        let _lifecycle = self.lifecycle.recover_lock();
        self.refresh_listener();
    }

    fn refresh_listener(self: &Arc<Self>) {
        let mut state = self.state.recover_lock();
        let wanted = self.configured();
        if state
            .listener
            .as_ref()
            .is_some_and(|(endpoint, ..)| Some(endpoint) == wanted.as_ref())
        {
            return;
        }
        if let Some(listener) = state.listener.take() {
            let pending = state.pending.take();
            self.notify(&mut state);
            drop(state);
            drop(listener);
            drop(pending);
            state = self.state.recover_lock();
        }
        let Some(wanted) = wanted else {
            if state.refused.is_none() {
                state.note = None;
            }
            return;
        };
        if state.shells.is_empty() || state.refused.as_ref() == Some(&wanted) {
            return;
        }
        if wanted.port < 1024
            || wanted.port == 23_119
            || wanted.token.len() != 32
            || !wanted.token.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            state.note = Some("citations-editor-bad-setting");
            return;
        }
        // A private picker and a warm daemon can share this profile. Only
        // the lock holder can treat a bind failure as an unrelated listener.
        let Ok(lock) = ibis_os::atomic_file::open_private(&self.owner.path().with_file_name("editor.lock")) else {
            state.note = Some("citations-editor-unavailable");
            return;
        };
        if lock.try_lock().is_err() {
            return;
        }
        match http::Listener::bind(&wanted, Arc::downgrade(self)) {
            Ok(listener) => {
                state.listener = Some((wanted, listener, lock));
                state.refused = None;
                state.note = None;
            }
            Err(error) if matches!(error.kind(), io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied) => {
                state.refused = Some(wanted.clone());
                state.note = Some("citations-editor-port-in-use");
                drop(state);
                let _ = self.owner.change(|saved| {
                    if saved.device.editor_endpoint.as_ref() == Some(&wanted) {
                        saved.device.editor_endpoint = None;
                    }
                    Ok::<_, settings::SettingsError>(())
                });
            }
            Err(_) => state.note = Some("citations-editor-unavailable"),
        }
    }

    pub(super) fn status(self: &Arc<Self>) -> SettingsEditorEndpoint {
        self.refresh();
        self.current_status()
    }

    pub(super) fn change<T>(
        self: &Arc<Self>,
        save: impl FnOnce() -> Result<T, EngineError>,
    ) -> Result<(T, SettingsEditorEndpoint), EngineError> {
        let _lifecycle = self.lifecycle.recover_lock();
        let saved = save()?;
        self.state.recover_lock().note = None;
        self.refresh_listener();
        Ok((saved, self.current_status()))
    }

    fn current_status(&self) -> SettingsEditorEndpoint {
        let state = self.state.recover_lock();
        let saved = self.configured();
        let on = saved.is_some() && saved != state.refused;
        let address = state.listener.as_ref().and_then(|(endpoint, ..)| {
            (saved.as_ref() == Some(endpoint))
                .then(|| format!("http://127.0.0.1:{}/{}/{}", endpoint.port, endpoint.token, cayw::PATH))
        });
        let note = state
            .note
            .or_else(|| (on && address.is_none()).then_some("citations-editor-unavailable"))
            .and_then(|id| crate::catalogue::text(id, None, &[]));
        SettingsEditorEndpoint { on, address, note }
    }

    /// Only the connection that opened a request may answer or dismiss it.
    pub(super) fn claim(&self, id: &str, continuing: bool) -> Option<Request> {
        let mut state = self.state.recover_lock();
        if !self.pending_enabled(&state) {
            return None;
        }
        let pending = state.pending.as_mut()?;
        if pending.request.id != id || pending.claimed != continuing || Instant::now() >= pending.until {
            return None;
        }
        pending.claimed = true;
        Some(pending.request.clone())
    }

    pub(super) fn waiting(&self, id: &str) -> bool {
        let state = self.state.recover_lock();
        self.pending_enabled(&state)
            && state
                .pending
                .as_ref()
                .is_some_and(|pending| pending.claimed && pending.request.id == id && Instant::now() < pending.until)
    }

    /// Whether all of the citation went out in time; `None` when it was never
    /// handed over. After `Some(false)` the editor may have it all the same.
    pub(super) fn answer(
        &self,
        id: &str,
        delivery: &DeliveryId,
        text: String,
        live: Option<PickerWordCitation>,
        until: Instant,
    ) -> Option<bool> {
        let (written, result) = mpsc::sync_channel(1);
        let until = {
            let mut state = self.state.recover_lock();
            let pending = state.pending.as_mut().filter(|p| p.claimed && p.request.id == id)?;
            let until = until.min(pending.until);
            let sender = pending.answer.take()?;
            let answer = http::Answer {
                delivery: delivery.clone(),
                text,
                live,
                written,
                until,
            };
            sender.try_send(answer).ok()?;
            until
        };
        Some(result.recv_timeout(until.saturating_duration_since(Instant::now())) == Ok(true))
    }

    pub(super) fn cancel(&self, id: &str) {
        let mut state = self.state.recover_lock();
        if state.pending.take_if(|pending| pending.request.id == id).is_some() {
            self.notify(&mut state);
        }
    }

    fn notify(&self, state: &mut State) {
        state.generation += 1;
        for changes in state.shells.iter().filter_map(Weak::upgrade) {
            changes.view(state.event());
        }
    }

    fn enabled(&self, state: &State) -> bool {
        // An external edit can precede its watch notification.
        state.listener.as_ref().is_some_and(|(endpoint, ..)| {
            settings::load(self.owner.path())
                .cites()
                .is_ok_and(|saved| saved.device.editor_endpoint.as_ref() == Some(endpoint))
        })
    }

    /// Whether the person still allows whoever asked.
    fn pending_enabled(&self, state: &State) -> bool {
        if state.pending.as_ref().is_some_and(|pending| pending.request.docs) {
            self.docs_connected()
        } else {
            self.enabled(state)
        }
    }

    fn docs_connected(&self) -> bool {
        settings::load(self.owner.path())
            .cites()
            .is_ok_and(|saved| saved.device.google_docs.as_ref().is_some_and(GoogleDocs::connected))
    }

    fn ready(&self) -> bool {
        let state = self.state.recover_lock();
        self.enabled(&state)
            && self
                .owner
                .view()
                .cites()
                .is_ok_and(|saved| saved.portable.library.is_some())
    }

    fn begin(
        &self,
        pick: CaywPick,
        stopped: &AtomicBool,
        until: Instant,
    ) -> Result<(String, mpsc::Receiver<http::Answer>), Refusal> {
        let loaded = self.owner.view();
        let saved = loaded.cites().map_err(|_| Refusal::Unavailable)?;
        let format = pick_format(&pick, saved)?;
        let mut state = self.state.recover_lock();
        if stopped.load(Ordering::Acquire) || !self.enabled(&state) {
            return Err(Refusal::Unavailable);
        }
        self.ask(&mut state, format, pick.form, pick.clipboard, false, until)
    }

    /// The desktop picker, for a Google document in `style`. It asks nothing
    /// while no window of Ibis could open.
    pub(super) fn begin_docs(self: &Arc<Self>, style: &str) -> Result<Asked, Refusal> {
        let named = |style: &str| outputs::named(&OutputSpec::Csl { style: style.into() });
        // A document can come from someone with a style this computer lacks. The
        // document formats what it gets in its own, so any will do to choose in.
        let format = named(style)
            .or_else(|| named(outputs::DEFAULT_STYLE))
            .ok_or(Refusal::Format)?;
        let mut state = self.state.recover_lock();
        if state.shells.iter().all(|shell| shell.strong_count() == 0) || !self.docs_connected() {
            return Err(Refusal::Unavailable);
        }
        let until = Instant::now() + LAPSE;
        let (id, answer) = self.ask(&mut state, format, CitationForm::Normal, false, true, until)?;
        Ok(Asked {
            editors: self.clone(),
            id,
            answer,
        })
    }

    fn ask(
        &self,
        state: &mut State,
        format: std::borrow::Cow<'static, OutputInfo>,
        form: CitationForm,
        copy: bool,
        docs: bool,
        until: Instant,
    ) -> Result<(String, mpsc::Receiver<http::Answer>), Refusal> {
        let issuer = self.issuer.ok_or(Refusal::Unavailable)?;
        // One that lapsed makes way.
        state.pending.take_if(|pending| Instant::now() >= pending.until);
        if state.pending.is_some() {
            return Err(Refusal::Busy);
        }
        let id = format!("{issuer:016x}-{:016x}", state.generation);
        let (answer, receive) = mpsc::sync_channel(1);
        state.pending = Some(Pending {
            request: Request {
                id: id.clone(),
                format,
                form,
                copy,
                docs,
            },
            claimed: false,
            until,
            answer: Some(answer),
        });
        self.notify(state);
        Ok((id, receive))
    }
}

/// A request for a Google document lapses this long after its last wait.
const LAPSE: Duration = Duration::from_secs(10);
/// How long one wait holds its connection.
const WAIT: Duration = Duration::from_secs(1);

/// A Google document's request. It ends with the connection that holds it.
pub(super) struct Asked {
    editors: Arc<Editors>,
    id: String,
    answer: mpsc::Receiver<http::Answer>,
}

impl Asked {
    pub(super) fn wait(&self) -> PickerPickResult {
        {
            let mut state = self.editors.state.recover_lock();
            let now = Instant::now();
            // One that lapsed, or made way for another, never gets an answer.
            let pending = state
                .pending
                .as_mut()
                .filter(|p| p.request.id == self.id && now < p.until);
            let Some(pending) = pending else {
                return PickerPickResult::Ended {};
            };
            pending.until = now + LAPSE;
        }
        match self.answer.recv_timeout(WAIT) {
            Ok(answer) => {
                let citation = answer.live.filter(|_| Instant::now() < answer.until);
                let _ = answer.written.try_send(citation.is_some());
                citation.map_or(PickerPickResult::Ended {}, |citation| PickerPickResult::Picked {
                    citation,
                })
            }
            Err(mpsc::RecvTimeoutError::Timeout) => PickerPickResult::Waiting {},
            Err(mpsc::RecvTimeoutError::Disconnected) => PickerPickResult::Ended {},
        }
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.editors.cancel(&self.id);
    }
}

fn pick_format(pick: &CaywPick, saved: &settings::Settings) -> Result<std::borrow::Cow<'static, OutputInfo>, Refusal> {
    // An HTTP request does not authorize Ibis to read a document or a
    // bibliography. The native picker searches the library chosen in Ibis.
    if pick.has_context {
        return Err(Refusal::Option);
    }
    if matches!(pick.output, CaywOutput::Key(_)) && pick.csl.is_some() {
        return Err(Refusal::Option);
    }
    let default = outputs::or_default(saved.portable.output.as_deref());
    let style = pick
        .csl
        .as_deref()
        .map(|style| style.strip_suffix(".csl").unwrap_or(style))
        .unwrap_or_else(|| match &default.output {
            OutputSpec::Csl { style } => style,
            _ => outputs::DEFAULT_STYLE,
        });
    let spec = pick.spec(style);
    outputs::named(&spec)
        .filter(|output| output.forms.contains(&pick.form))
        .ok_or(Refusal::Format)
}

/// Losing the last waiting shell closes the port and the request.
pub(super) struct Attached(Arc<Editors>, Weak<Subscription>);

impl State {
    fn event(&self) -> Event {
        Event::Editor {
            request: self
                .pending
                .as_ref()
                .filter(|p| !p.claimed)
                .map(|p| p.request.id.clone()),
        }
    }
}

impl Drop for Attached {
    fn drop(&mut self) {
        let _lifecycle = self.0.lifecycle.recover_lock();
        let mut state = self.0.state.recover_lock();
        state.shells.retain(|shell| !shell.ptr_eq(&self.1));
        if state.shells.is_empty() {
            let listener = state.listener.take();
            let pending = state.pending.take();
            self.0.notify(&mut state);
            drop(state);
            drop(listener);
            drop(pending);
        }
    }
}

#[cfg(test)]
#[test]
#[allow(clippy::unwrap_used)]
fn a_google_documents_request_that_lapsed_or_made_way_ends() {
    let folder = tempfile::tempdir().unwrap();
    let editors = Editors::new(Arc::new(Owner::open(folder.path().join("settings.json"))));
    let ask = || {
        let format = outputs::named(&OutputSpec::Csl {
            style: outputs::DEFAULT_STYLE.into(),
        });
        let mut state = editors.state.recover_lock();
        let until = Instant::now() + LAPSE;
        let (id, answer) = editors
            .ask(&mut state, format.unwrap(), CitationForm::Normal, false, true, until)
            .ok()
            .unwrap();
        Asked {
            editors: editors.clone(),
            id,
            answer,
        }
    };
    let lapse = || editors.state.recover_lock().pending.as_mut().unwrap().until = Instant::now();
    let first = ask();
    assert!(matches!(first.wait(), PickerPickResult::Waiting {}));
    lapse();
    assert!(matches!(first.wait(), PickerPickResult::Ended {}));
    let second = ask();
    assert!(matches!(first.wait(), PickerPickResult::Ended {}));
    assert!(matches!(second.wait(), PickerPickResult::Waiting {}));
}

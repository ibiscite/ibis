//! The daemon's Cite as You Write endpoint. One waiting request belongs to
//! one picker opening and ends with that opening or its HTTP connection.

mod http;

use crate::app_context::output;
use crate::cayw::{self, CaywOutput, CaywPick, Refusal};
use crate::outputs::{self, OutputInfo};
use crate::settings::{self, EditorEndpoint, Owner};
use ibis_core::contract::picker::PickerEditorWaitResult;
use ibis_core::contract::settings::SettingsEditorEndpoint;
use ibis_core::contract::{CitationForm, EngineError};
use ibis_os::sync::MutexExt;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

#[derive(Clone)]
pub(super) struct Request {
    pub id: String,
    pub format: std::borrow::Cow<'static, OutputInfo>,
    pub form: CitationForm,
    pub copy: bool,
}

struct Pending {
    request: Request,
    claimed: bool,
    answer: Option<mpsc::SyncSender<http::Answer>>,
}

#[derive(Default)]
struct State {
    shells: usize,
    generation: u64,
    listener: Option<(EditorEndpoint, http::Listener)>,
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
    changed: Condvar,
}

impl Editors {
    pub(super) fn new(owner: Arc<Owner>) -> Arc<Self> {
        let issuer = getrandom::u64().ok();
        Arc::new(Self {
            owner,
            issuer,
            lifecycle: Mutex::default(),
            // A shell can tell when its first wait has reached the daemon.
            state: Mutex::new(State {
                generation: issuer.map_or(1, |nonce| nonce >> 16),
                ..State::default()
            }),
            changed: Condvar::new(),
        })
    }

    pub(super) fn attach(self: &Arc<Self>) -> Attached {
        let _lifecycle = self.lifecycle.recover_lock();
        self.state.recover_lock().shells += 1;
        Attached(Arc::clone(self))
    }

    fn configured(&self) -> Option<EditorEndpoint> {
        self.owner.view().cites().ok()?.device.editor_endpoint.clone()
    }

    /// Settings changes take effect before the reply. Each waiting turn also
    /// takes up outside edits published by the settings owner.
    fn refresh(self: &Arc<Self>) {
        let _lifecycle = self.lifecycle.recover_lock();
        self.refresh_listener();
    }

    fn refresh_listener(self: &Arc<Self>) {
        let mut state = self.state.recover_lock();
        let wanted = self.configured();
        if state
            .listener
            .as_ref()
            .is_some_and(|(endpoint, _)| Some(endpoint) == wanted.as_ref())
        {
            return;
        }
        if let Some((_, listener)) = state.listener.take() {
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
        if state.shells == 0 || state.refused.as_ref() == Some(&wanted) {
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
        match http::Listener::bind(&wanted, Arc::downgrade(self)) {
            Ok(listener) => {
                state.listener = Some((wanted, listener));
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
        let address = state.listener.as_ref().and_then(|(endpoint, _)| {
            (saved.as_ref() == Some(endpoint))
                .then(|| format!("http://127.0.0.1:{}/{}/{}", endpoint.port, endpoint.token, cayw::PATH))
        });
        let note = state
            .note
            .or_else(|| (on && address.is_none()).then_some("citations-editor-unavailable"))
            .and_then(|id| crate::catalogue::text(id, None, &[]));
        SettingsEditorEndpoint { on, address, note }
    }

    pub(super) fn wait(self: &Arc<Self>, after: u64, draining: &AtomicBool) -> PickerEditorWaitResult {
        self.refresh();
        let state = self.state.recover_lock();
        let timeout = if state.listener.is_some() { 10 } else { 15 };
        let (state, _) = self
            .changed
            .wait_timeout_while(state, Duration::from_secs(timeout), |state| {
                state.generation == after && !draining.load(Ordering::Acquire)
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        PickerEditorWaitResult {
            generation: state.generation,
            request: state
                .pending
                .as_ref()
                .filter(|pending| !pending.claimed)
                .map(|pending| pending.request.id.clone()),
        }
    }

    /// Only the connection that opened a request may answer or dismiss it.
    pub(super) fn claim(&self, id: &str, continuing: bool) -> Option<Request> {
        let mut state = self.state.recover_lock();
        if !self.enabled(&state) {
            return None;
        }
        let pending = state.pending.as_mut()?;
        if pending.request.id != id || (pending.claimed && !continuing) {
            return None;
        }
        pending.claimed = true;
        Some(pending.request.clone())
    }

    pub(super) fn waiting(&self, id: &str) -> bool {
        let state = self.state.recover_lock();
        self.enabled(&state) && state.pending.as_ref().is_some_and(|pending| pending.request.id == id)
    }

    pub(super) fn answer(&self, id: &str, text: String) -> bool {
        let (written, result) = mpsc::sync_channel(1);
        {
            let mut state = self.state.recover_lock();
            if !self.enabled(&state) {
                return false;
            }
            let Some(sender) = state
                .pending
                .as_mut()
                .filter(|pending| pending.request.id == id)
                .and_then(|pending| pending.answer.take())
            else {
                return false;
            };
            let _ = sender.try_send(http::Answer { text, written });
        }
        let sent = result.recv_timeout(http::WRITE_DEADLINE).unwrap_or(false);
        self.cancel(id);
        sent
    }

    pub(super) fn cancel(&self, id: &str) {
        let mut state = self.state.recover_lock();
        if state.pending.take_if(|pending| pending.request.id == id).is_some() {
            self.notify(&mut state);
        }
    }

    /// End long polls so the daemon can shut down.
    pub fn wake(&self) {
        self.notify(&mut self.state.recover_lock());
    }

    fn notify(&self, state: &mut State) {
        state.generation += 1;
        self.changed.notify_all();
    }

    fn enabled(&self, state: &State) -> bool {
        state
            .listener
            .as_ref()
            .is_some_and(|(endpoint, _)| self.configured().as_ref() == Some(endpoint))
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

    fn begin(&self, pick: CaywPick, stopped: &AtomicBool) -> Result<(String, mpsc::Receiver<http::Answer>), Refusal> {
        let loaded = self.owner.view();
        let saved = loaded.cites().map_err(|_| Refusal::Unavailable)?;
        let format = pick_format(&pick, saved)?;
        let issuer = self.issuer.ok_or(Refusal::Unavailable)?;
        let mut state = self.state.recover_lock();
        if stopped.load(Ordering::Acquire) || !self.enabled(&state) {
            return Err(Refusal::Unavailable);
        }
        if state.pending.is_some() {
            return Err(Refusal::Busy);
        }
        let id = format!("{issuer:016x}-{:016x}", state.generation);
        let (answer, receive) = mpsc::sync_channel(1);
        state.pending = Some(Pending {
            request: Request {
                id: id.clone(),
                format,
                form: pick.form,
                copy: pick.clipboard,
            },
            claimed: false,
            answer: Some(answer),
        });
        self.notify(&mut state);
        Ok((id, receive))
    }
}

fn pick_format(pick: &CaywPick, saved: &settings::Settings) -> Result<std::borrow::Cow<'static, OutputInfo>, Refusal> {
    // An HTTP request does not authorize Ibis to read a document or a
    // bibliography. The native picker searches the library chosen in Ibis.
    if pick.document.is_some() || pick.bibliography.is_some() {
        return Err(Refusal::Option);
    }
    if matches!(pick.output, CaywOutput::Key(_)) && pick.csl.is_some() {
        return Err(Refusal::Option);
    }
    let default = output::stored(saved.portable.output.as_deref());
    let style = pick
        .csl
        .as_deref()
        .map(|style| style.strip_suffix(".csl").unwrap_or(style))
        .unwrap_or_else(|| output::default_style(&default));
    let spec = pick.spec(style);
    outputs::named(&spec)
        .filter(|output| output.forms.contains(&pick.form))
        .ok_or(Refusal::Format)
}

/// Losing the last waiting shell closes the port and the request.
pub(super) struct Attached(Arc<Editors>);

impl Drop for Attached {
    fn drop(&mut self) {
        let _lifecycle = self.0.lifecycle.recover_lock();
        let mut state = self.0.state.recover_lock();
        state.shells -= 1;
        if state.shells == 0 {
            let listener = state.listener.take();
            let pending = state.pending.take();
            self.0.notify(&mut state);
            drop(state);
            drop(listener);
            drop(pending);
        }
    }
}

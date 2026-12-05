//! The daemon's Cite as You Write endpoint. One waiting request belongs to
//! one picker opening and ends with that opening or its HTTP connection.

mod http;

use crate::app_context::output;
use crate::cayw::{self, CaywOutput, CaywPick, Refusal};
use crate::outputs::{self, OutputInfo};
use crate::settings::{self, EditorEndpoint, Owner};
use ibis_core::contract::CitationForm;
use ibis_core::contract::picker::PickerEditorWaitResult;
use ibis_core::contract::settings::SettingsEditorEndpoint;
use ibis_os::sync::MutexExt;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) struct Request {
    pub id: u64,
    pub format: &'static OutputInfo,
    pub form: CitationForm,
    pub copy: bool,
}

struct Pending {
    request: Request,
    claimed: bool,
    answer: mpsc::SyncSender<String>,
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

impl State {
    fn close(&mut self) {
        self.listener = None;
        self.pending = None;
    }
}

pub struct Editors {
    owner: Arc<Owner>,
    state: Mutex<State>,
    changed: Condvar,
}

impl Editors {
    pub(super) fn new(owner: Arc<Owner>) -> Arc<Self> {
        Arc::new(Self {
            owner,
            // A shell can tell when its first wait has reached the daemon.
            state: Mutex::new(State {
                generation: 1,
                ..State::default()
            }),
            changed: Condvar::new(),
        })
    }

    pub(super) fn attach(self: &Arc<Self>) -> Attached {
        self.state.recover_lock().shells += 1;
        Attached(Arc::clone(self))
    }

    fn configured(&self) -> Option<EditorEndpoint> {
        self.owner.view().cites().ok()?.device.editor_endpoint.clone()
    }

    /// Settings changes take effect before the reply. Each waiting turn also
    /// takes up outside edits published by the settings owner.
    fn refresh(self: &Arc<Self>) {
        let mut state = self.state.recover_lock();
        let wanted = self.configured();
        if state
            .listener
            .as_ref()
            .is_some_and(|(endpoint, _)| Some(endpoint) == wanted.as_ref())
        {
            return;
        }
        if state.listener.is_some() {
            state.close();
            self.notify(&mut state);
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
        let state = self.state.recover_lock();
        let saved = self.configured();
        let on = saved.is_some() && saved != state.refused;
        let address = state.listener.as_ref().and_then(|(endpoint, _)| {
            (saved.as_ref() == Some(endpoint)).then(|| {
                format!(
                    "http://127.0.0.1:{}/{}/{}?format=pandoc",
                    endpoint.port,
                    endpoint.token,
                    cayw::PATH
                )
            })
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
            request: state.pending.as_ref().map(|pending| pending.request.id),
        }
    }

    /// Only the connection that opened a request may answer or dismiss it.
    pub(super) fn claim(&self, id: u64, continuing: bool) -> Option<Request> {
        let mut state = self.state.recover_lock();
        if !self.enabled(&state) {
            return None;
        }
        let pending = state.pending.as_mut()?;
        if pending.request.id != id || (pending.claimed && !continuing) {
            return None;
        }
        pending.claimed = true;
        Some(pending.request)
    }

    pub(super) fn waiting(&self, id: u64) -> bool {
        let state = self.state.recover_lock();
        self.enabled(&state) && state.pending.as_ref().is_some_and(|pending| pending.request.id == id)
    }

    pub(super) fn answer(&self, id: u64, text: String) -> bool {
        self.finish(id, Some(text))
    }

    pub(super) fn cancel(&self, id: u64) {
        self.finish(id, None);
    }

    fn finish(&self, id: u64, text: Option<String>) -> bool {
        let mut state = self.state.recover_lock();
        let Some(pending) = state.pending.take_if(|pending| pending.request.id == id) else {
            return false;
        };
        let sent = text.is_some_and(|text| self.enabled(&state) && pending.answer.try_send(text).is_ok());
        self.notify(&mut state);
        sent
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

    fn begin(&self, pick: CaywPick, stopped: &AtomicBool) -> Result<(u64, mpsc::Receiver<String>), Refusal> {
        let loaded = self.owner.view();
        let saved = loaded.cites().map_err(|_| Refusal::Unavailable)?;
        let format = pick_format(&pick, saved)?;
        // Exact in JSON readers that represent numbers as doubles, and
        // independent of the previous daemon's request numbers.
        let id = getrandom::u64().map_err(|_| Refusal::Unavailable)? >> 12;
        let mut state = self.state.recover_lock();
        if stopped.load(Ordering::Acquire) || !self.enabled(&state) {
            return Err(Refusal::Unavailable);
        }
        if state.pending.is_some() {
            return Err(Refusal::Busy);
        }
        let (answer, receive) = mpsc::sync_channel(1);
        state.pending = Some(Pending {
            request: Request {
                id,
                format,
                form: pick.form,
                copy: pick.clipboard,
            },
            claimed: false,
            answer,
        });
        self.notify(&mut state);
        Ok((id, receive))
    }
}

fn pick_format(pick: &CaywPick, saved: &settings::Settings) -> Result<&'static OutputInfo, Refusal> {
    // An HTTP request does not authorize Ibis to read a document or a
    // bibliography. The native picker searches the library chosen in Ibis.
    if pick.document.is_some() || pick.bibliography.is_some() {
        return Err(Refusal::Option);
    }
    if matches!(pick.output, CaywOutput::Key(_)) && pick.csl.is_some() {
        return Err(Refusal::Option);
    }
    let style = pick
        .csl
        .as_deref()
        .map(|style| style.strip_suffix(".csl").unwrap_or(style))
        .unwrap_or_else(|| output::default_style(output::stored(saved.portable.output.as_deref())));
    let spec = pick.spec(style);
    outputs::named(&spec)
        .filter(|output| output.forms.contains(&pick.form))
        .ok_or(Refusal::Format)
}

/// Losing the last waiting shell closes the port and the request.
pub(super) struct Attached(Arc<Editors>);

impl Drop for Attached {
    fn drop(&mut self) {
        let mut state = self.0.state.recover_lock();
        state.shells -= 1;
        if state.shells == 0 {
            state.close();
        }
    }
}

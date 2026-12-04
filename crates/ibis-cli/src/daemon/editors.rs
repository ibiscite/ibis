//! The editor endpoint in the warm engine (decision 0065). It listens on
//! `127.0.0.1` only while the person has switched it on and a picker shell
//! waits for editor requests on a connection of its own, so a request is
//! never left waiting for a picker that is not there. Closing the last such
//! connection closes the port and ends the waiting request.
use ibis_core::contract::OutputSpec;
use ibis_core::contract::picker::{PickerEditorWaitResult, PickerEditorWaiting};
use ibis_core::contract::settings::{EditorEndpointProblem, SettingsEditorEndpoint};
use ibis_engine::app_context::output;
use ibis_engine::cayw::{CaywOutput, CaywPick, Refusal};
use ibis_engine::editors::{self, EditorRequest, Listening, Pending};
use ibis_engine::settings::{self, EditorEndpoint, Owner};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::Duration;

/// A waiting shell asks again after this long with nothing new. A shell that
/// quit is noticed then, so while listening the port stays open at most this
/// long after it.
const WAIT_LISTENING: Duration = Duration::from_secs(10);
/// With nothing listening, under the shells' 30-second read timeout.
const WAIT_IDLE: Duration = Duration::from_secs(25);

pub(crate) struct Editors {
    owner: Arc<Owner>,
    pending: Pending,
    state: Mutex<State>,
    changed: Condvar,
    /// One change of what is listening at a time.
    applying: Mutex<()>,
    me: Weak<Editors>,
}

#[derive(Default)]
struct State {
    shells: usize,
    generation: u64,
    listening: Option<(EditorEndpoint, Listening<Editors>)>,
    problem: Option<EditorEndpointProblem>,
    /// An address whose port another program held. It never opens again,
    /// even when forgetting it could not be saved.
    refused: Option<EditorEndpoint>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Editors {
    pub(crate) fn new(owner: Arc<Owner>) -> Arc<Self> {
        let editors = Arc::new_cyclic(|me| Self {
            owner: Arc::clone(&owner),
            pending: Pending::default(),
            // A shell's first wait, after 0, is answered at once.
            state: Mutex::new(State {
                generation: 1,
                ..State::default()
            }),
            changed: Condvar::new(),
            applying: Mutex::new(()),
            me: me.clone(),
        });
        // A hand edit or another window's change applies too. The listener
        // runs on the settings turn, so the change is applied beside it.
        let me = Arc::downgrade(&editors);
        owner.on_publish(move |_| {
            let me = me.clone();
            let _ = std::thread::Builder::new()
                .name("ibis-editor-settings".into())
                .spawn(move || {
                    if let Some(editors) = me.upgrade() {
                        editors.apply();
                    }
                });
        });
        editors
    }

    /// A shell now waits for requests until the guard drops.
    pub(crate) fn attach(&self) -> Attached {
        let first = {
            let mut state = locked(&self.state);
            state.shells += 1;
            state.shells == 1
        };
        if first {
            self.apply();
        }
        Attached(self.me.clone())
    }

    /// Open, keep or close the listener to match the saved setting and the
    /// shells waiting. A port another program holds forgets the saved
    /// address: whoever holds it could learn the token from an editor.
    pub(crate) fn apply(&self) {
        let _applying = locked(&self.applying);
        let wanted = self
            .owner
            .read()
            .cites()
            .ok()
            .and_then(|saved| saved.device.editor_endpoint.clone());
        let closing = {
            let mut state = locked(&self.state);
            let keep = state.shells > 0
                && wanted.is_some()
                && state.listening.as_ref().map(|(endpoint, _)| endpoint) == wanted.as_ref();
            if keep {
                return;
            }
            if wanted.is_none() {
                // A port in use is why the switch went off: it stays said
                // until the next open succeeds.
                state.problem = state
                    .problem
                    .filter(|problem| *problem == EditorEndpointProblem::PortInUse);
            }
            state.listening.take()
        };
        // Closing ends the waiting request, which reports a change: never under the lock.
        drop(closing);
        let Some(wanted) = wanted else { return };
        {
            let state = locked(&self.state);
            if state.shells == 0 || state.refused.as_ref() == Some(&wanted) {
                return;
            }
        }
        let Some(me) = self.me.upgrade() else { return };
        let opened = if editors::usable(&wanted) {
            editors::listen(wanted.port, wanted.token.clone(), me).map_err(|_| EditorEndpointProblem::PortInUse)
        } else {
            Err(EditorEndpointProblem::BadSetting)
        };
        let mut state = locked(&self.state);
        match opened {
            Ok(listening) => {
                state.problem = None;
                state.listening = Some((wanted, listening));
            }
            Err(problem) => {
                state.problem = Some(problem);
                if problem == EditorEndpointProblem::PortInUse {
                    state.refused = Some(wanted.clone());
                }
                drop(state);
                if problem == EditorEndpointProblem::PortInUse {
                    let _ = self.owner.change(|saved| {
                        if saved.device.editor_endpoint.as_ref() == Some(&wanted) {
                            saved.device.editor_endpoint = None;
                        }
                        Ok::<_, settings::SettingsError>(())
                    });
                }
            }
        }
    }

    /// What Settings shows, from what is listening now.
    pub(crate) fn status(&self, mut saved: SettingsEditorEndpoint) -> SettingsEditorEndpoint {
        // A port in use switched it off after `saved` was read.
        saved.on = self
            .owner
            .read()
            .cites()
            .is_ok_and(|current| current.device.editor_endpoint.is_some());
        let state = locked(&self.state);
        saved.address = state.listening.as_ref().map(|(endpoint, _)| editors::address(endpoint));
        saved.problem = state.problem;
        saved
    }

    /// Wait for a request to begin or end, or for a while.
    pub(crate) fn wait(&self, after: u64) -> PickerEditorWaitResult {
        let state = locked(&self.state);
        let wait = if state.listening.is_some() {
            WAIT_LISTENING
        } else {
            WAIT_IDLE
        };
        let (state, _) = self
            .changed
            .wait_timeout_while(state, wait, |state| state.generation == after)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        PickerEditorWaitResult {
            generation: state.generation,
            waiting: self
                .pending
                .current()
                .map(|request| PickerEditorWaiting { request: request.id }),
        }
    }

    /// The request `id`, while it waits.
    pub(crate) fn request(&self, id: u64) -> Option<EditorRequest> {
        self.pending.current().filter(|request| request.id == id)
    }

    /// Give `id` its citation. False when it has ended, so nothing is sent.
    pub(crate) fn answer(&self, id: u64, text: &str) -> bool {
        let answered = self.pending.answer(id, text);
        self.notify();
        answered
    }

    /// The person closed the picker that was answering `id`.
    pub(crate) fn cancel(&self, id: u64) {
        if self.pending.cancel(id) {
            self.notify();
        }
    }

    /// Answer every waiting shell now, as when the engine drains.
    pub(crate) fn wake(&self) {
        self.notify();
    }

    fn notify(&self) -> bool {
        let mut state = locked(&self.state);
        state.generation += 1;
        self.changed.notify_all();
        state.shells > 0
    }
}

impl editors::Host for Editors {
    fn pending(&self) -> &Pending {
        &self.pending
    }

    fn ready(&self) -> bool {
        locked(&self.state).shells > 0
    }

    fn output(&self, pick: &CaywPick) -> Result<OutputSpec, Refusal> {
        let loaded = self.owner.read();
        let saved = loaded.cites().map_err(|_| Refusal::Option)?;
        if pick.document.is_some() || pick.bibliography.is_some() || pick.csl.is_some() {
            let writing = settings::writings::from_context(
                saved,
                pick.document.as_deref(),
                pick.bibliography.as_deref(),
                pick.csl.as_deref(),
            )
            .map_err(|_| Refusal::Option)?;
            if let Some(writing) = writing {
                // The picker cannot yet keep to a project's own bibliography.
                return if writing.bibliography.is_some() {
                    Err(Refusal::Option)
                } else {
                    Ok(writing.format)
                };
            }
        }
        Ok(match &pick.output {
            CaywOutput::Key(spec) => spec.clone(),
            CaywOutput::Style => OutputSpec::Csl {
                style: output::default_style(output::stored(saved.portable.output.as_deref())).to_owned(),
            },
        })
    }

    fn changed(&self) -> bool {
        self.notify()
    }
}

/// A shell waiting for editor requests. The last one to go closes the port.
pub(crate) struct Attached(Weak<Editors>);

impl Drop for Attached {
    fn drop(&mut self) {
        let Some(editors) = self.0.upgrade() else { return };
        let _applying = locked(&editors.applying);
        let closing = {
            let mut state = locked(&editors.state);
            state.shells -= 1;
            if state.shells > 0 {
                return;
            }
            state.listening.take()
        };
        drop(closing);
    }
}

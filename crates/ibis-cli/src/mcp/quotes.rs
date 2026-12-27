//! Worker copies stage privately until the answer is sent. Only the warm
//! daemon can hand an offer to an already connected desktop.
use super::{Arc, Mutex, MutexExt, Session};
use ibis_engine::preview::QuoteSession;
use ibis_engine::settings::{Owner, agent_access::QuoteReopen};
use ibis_engine::{Engine, QuoteLocation};
use std::sync::OnceLock;

#[derive(Default)]
pub(super) struct Quotes {
    owner: Option<Arc<Owner>>,
    session: Arc<Mutex<Option<QuoteSession>>>,
    staged: OnceLock<Update>,
}

// Only successful quote replies replace this connection's previous offer.
// A read, a failed retry or a cancelled reply leaves it alone.
enum Update {
    Offer(Box<(QuoteLocation, QuoteReopen)>),
    Withdraw,
}

impl Clone for Quotes {
    fn clone(&self) -> Self {
        Self {
            owner: self.owner.clone(),
            session: self.session.clone(),
            staged: OnceLock::new(),
        }
    }
}

impl std::fmt::Debug for Quotes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Quotes").finish_non_exhaustive()
    }
}

impl Session {
    pub fn with_desktop(mut self, owner: Arc<Owner>) -> Self {
        if self.access_path() == Some(owner.path()) {
            self.quotes.owner = Some(owner);
            self.quotes.restart(self.settings_client.as_deref());
        }
        self
    }
}

impl Quotes {
    pub(super) fn has_owner(&self) -> bool {
        self.owner.is_some()
    }

    pub(super) fn stage(&self, location: QuoteLocation, guard: QuoteReopen) {
        let _ = self.staged.set(Update::Offer(Box::new((location, guard))));
    }

    pub(super) fn withdraw_on_success(&self) {
        let _ = self.staged.set(Update::Withdraw);
    }

    pub(super) fn finish(&mut self, engine: &Engine, success: bool) {
        if let Some(pending) = self.staged.take()
            && success
            && let Some(session) = self.session.recover_lock().as_ref()
        {
            match pending {
                Update::Offer(pair) => {
                    let (location, guard) = *pair;
                    session.publish(engine, location, guard);
                }
                Update::Withdraw => session.withdraw(),
            }
        }
    }

    pub(super) fn close(&self) {
        *self.session.recover_lock() = None;
    }

    pub(super) fn restart(&mut self, app: Option<&str>) {
        self.close();
        self.session = Arc::new(Mutex::new(
            self.owner.clone().map(|owner| QuoteSession::new(owner, app)),
        ));
    }
}

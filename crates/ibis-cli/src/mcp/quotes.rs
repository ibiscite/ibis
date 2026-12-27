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
    staged: OnceLock<Box<(QuoteLocation, QuoteReopen)>>,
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
    pub(super) fn stage(&self, location: QuoteLocation, guard: QuoteReopen) {
        let _ = self.staged.set(Box::new((location, guard)));
    }

    pub(super) fn finish(&mut self, engine: &Engine, success: bool) {
        if let Some(pending) = self.staged.take()
            && success
            && let Some(session) = self.session.recover_lock().as_ref()
        {
            let (location, guard) = *pending;
            session.publish(engine, location, guard);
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

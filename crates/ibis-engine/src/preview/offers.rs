//! One short-lived Reader handoff per connected assistant. Only a live
//! desktop receives the opaque name, never a snapshot or a resumed journal.
use crate::events::Subscription;
use crate::settings::{Owner, agent_access::QuoteReopen};
use crate::{Engine, QuoteLocation, catalogue};
use ibis_core::contract::{EngineError, ErrorCode, events::Event};
use ibis_os::sync::MutexExt;
use std::sync::{Arc, Weak};
use std::time::Instant;

#[derive(Default)]
pub(crate) struct Offers {
    desktop: Weak<Subscription>,
    pending: Vec<Pending>,
    shown: Option<String>,
}

// The allocation identifies the connection, even for two copies of one app.
struct Client {
    app: Option<String>,
}

struct Pending {
    session: Arc<Client>,
    id: String,
    engine: Engine,
    location: QuoteLocation,
    guard: QuoteReopen,
}

/// Dropped when the MCP connection closes, before its workers drain.
pub struct QuoteSession {
    owner: Arc<Owner>,
    session: Arc<Client>,
}

impl QuoteSession {
    pub fn new(owner: Arc<Owner>, app: Option<&str>) -> Self {
        Self {
            owner,
            session: Arc::new(Client {
                app: app.map(str::to_owned),
            }),
        }
    }

    pub fn withdraw(&self) {
        self.owner.quotes.recover_lock().remove(&self.session);
    }

    /// Called only after the worker has sent the verified answer.
    pub fn publish(&self, engine: &Engine, location: QuoteLocation, guard: QuoteReopen) {
        let mut offers = self.owner.quotes.recover_lock();
        offers.remove(&self.session);
        let Some(desktop) = offers.desktop.upgrade() else {
            return;
        };
        let Ok(id) = crate::library::identity::random_id() else {
            return;
        };
        offers.pending.push(Pending {
            session: self.session.clone(),
            id,
            engine: engine.clone(),
            location,
            guard,
        });
        desktop.wake();
    }
}

impl Drop for QuoteSession {
    fn drop(&mut self) {
        self.withdraw();
    }
}

impl Offers {
    fn remove(&mut self, session: &Arc<Client>) {
        let count = self.pending.len();
        self.pending.retain(|offer| !Arc::ptr_eq(&offer.session, session));
        if self.pending.len() != count
            && let Some(desktop) = self.desktop.upgrade()
        {
            desktop.wake();
        }
    }

    pub(crate) fn attach(&mut self, desktop: &Arc<Subscription>) {
        *self = Self {
            desktop: Arc::downgrade(desktop),
            ..Self::default()
        };
    }

    pub(crate) fn detach(&mut self, desktop: &Arc<Subscription>) {
        if self.desktop.ptr_eq(&Arc::downgrade(desktop)) {
            *self = Self::default();
        }
    }

    pub(crate) fn deadline(&self, desktop: &Arc<Subscription>) -> Option<Instant> {
        if !self.desktop.ptr_eq(&Arc::downgrade(desktop)) {
            return None;
        }
        self.pending.iter().map(|offer| offer.guard.deadline()).min()
    }

    /// Generate a worker event at drain time. The journal never retains the
    /// token among its resumable views, even when a settings event coalesces.
    pub(crate) fn change(&mut self, desktop: &Arc<Subscription>, owner: &Owner) -> Option<Event> {
        if !self.desktop.ptr_eq(&Arc::downgrade(desktop)) {
            return None;
        }
        if !self.pending.is_empty() {
            let loaded = crate::settings::load_at_once(owner.path());
            self.pending.retain(|pending| {
                loaded
                    .cites()
                    .is_ok_and(|s| pending.guard.current(s, pending.session.app.as_deref()))
            });
        }
        let latest = self.pending.last();
        let offer = latest.map(|pending| pending.id.clone());
        if self.shown == offer {
            return None;
        }
        self.shown.clone_from(&offer);
        let label = latest
            .and_then(|pending| {
                let page = pending.location.pdf_page().to_string();
                match pending.session.app.as_deref().and_then(crate::agent_apps::label) {
                    Some(app) => catalogue::text("preview-quote-from-app", None, &[("app", app), ("page", &page)]),
                    None => catalogue::text("preview-quote-from-assistant", None, &[("page", &page)]),
                }
            })
            .unwrap_or_default();
        Some(Event::QuoteOffer { offer, label })
    }

    pub(crate) fn claim<T>(
        &mut self,
        owner: &Owner,
        id: &str,
        start: impl FnOnce(Engine, QuoteLocation) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        let desktop = self.desktop.upgrade().ok_or(ErrorCode::NotFound)?;
        if self.shown.as_deref() != Some(id) || self.pending.last().is_none_or(|p| p.id != id) {
            return Err(ErrorCode::NotFound.into());
        }
        let Pending {
            session,
            engine,
            location,
            guard,
            ..
        } = self.pending.pop().ok_or(ErrorCode::NotFound)?;
        desktop.wake();
        let library = location.library(&engine)?;
        guard
            .open_if_current(owner.path(), session.app.as_deref(), &library, || {
                start(engine, location)
            })
            .ok_or(ErrorCode::NotFound)?
    }
}

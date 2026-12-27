//! A connection owns one Reader offer. Worker copies share the slot but
//! stage their answers privately until the transport accepts the reply.
use super::Session;
use ibis_core::contract::LibraryId;
use ibis_engine::QuoteLocation;
use ibis_engine::settings::agent_access::QuoteReopen;
use ibis_os::sync::MutexExt;
use std::sync::{Arc, Mutex, OnceLock, Weak};

#[derive(Default)]
pub(super) struct Quotes {
    slot: Arc<Mutex<Slot>>,
    staged: OnceLock<Box<Pending>>,
}

#[derive(Default)]
struct Slot {
    closed: bool,
    current: Option<Box<Pending>>,
}

struct Pending {
    identity: Arc<()>,
    library: LibraryId,
    location: QuoteLocation,
    guard: QuoteReopen,
}

/// A stale click cannot take a newer offer, even for the same words.
pub struct QuoteOffer(Weak<()>);

impl Clone for Quotes {
    fn clone(&self) -> Self {
        Self {
            slot: self.slot.clone(),
            staged: OnceLock::new(),
        }
    }
}

impl std::fmt::Debug for Quotes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Quotes").finish_non_exhaustive()
    }
}

impl Quotes {
    pub(super) fn stage(&self, library: LibraryId, location: QuoteLocation, guard: QuoteReopen) {
        let _ = self.staged.set(Box::new(Pending {
            identity: Arc::new(()),
            library,
            location,
            guard,
        }));
    }

    pub(super) fn finish(&mut self, success: bool) {
        if let Some(pending) = self.staged.take()
            && success
        {
            let mut slot = self.slot.recover_lock();
            if !slot.closed {
                slot.current = Some(pending);
            }
        }
    }

    pub(super) fn close(&self) {
        let mut slot = self.slot.recover_lock();
        slot.closed = true;
        slot.current = None;
    }
}

impl Session {
    /// Local only. Holding the identity cannot keep an offer or its session alive.
    pub fn pending_quote(&self) -> Option<QuoteOffer> {
        let mut slot = self.quotes.slot.recover_lock();
        let pending = slot.current.as_ref()?;
        let loaded = ibis_engine::settings::load_at_once(self.access_path()?);
        if !loaded.cites().is_ok_and(|saved| {
            pending
                .guard
                .current(saved, self.settings_client.as_deref(), &pending.library)
        }) {
            slot.current = None;
            return None;
        }
        Some(QuoteOffer(Arc::downgrade(&pending.identity)))
    }

    /// On the final local click, enqueue only. Resolve the location into
    /// Reader work off the settings writer lock, never in an MCP reply.
    pub fn open_quote<T>(&self, offer: &QuoteOffer, enqueue: impl FnOnce(QuoteLocation) -> T) -> Option<T> {
        let mut slot = self.quotes.slot.recover_lock();
        if !Arc::ptr_eq(&slot.current.as_ref()?.identity, &offer.0.upgrade()?) {
            return None;
        }
        let Pending {
            guard,
            library,
            location,
            ..
        } = *slot.current.take()?;
        guard.open_if_current(self.access_path()?, self.settings_client.as_deref(), &library, || {
            enqueue(location)
        })
    }
}

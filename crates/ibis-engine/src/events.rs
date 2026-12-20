//! One publication order per library selection or settings profile. The
//! snapshot cut and fan-out share a lock. No transport I/O takes that lock.
use crate::delivered::MAX_KEPT;
use ibis_core::contract::{
    EngineError, ErrorCode,
    events::{Change, ChangeSnapshot, Event},
    picker::{DeliveryAck, DeliveryEffect, DeliveryId, PickerOpenResult},
};
use ibis_os::sync::MutexExt;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

const QUEUE: usize = 16;
const SUBSCRIBERS: usize = 64;

#[derive(Default)]
pub(crate) struct Feed(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    epoch: u64,
    sequence: u64,
    current: Option<Change>,
    listeners: BTreeMap<String, Listener>,
    // Only statuses, bounded like the durable at-most-once claims.
    receipts: VecDeque<Change>,
}

struct Listener {
    wake: Box<dyn Fn() + Send + Sync>,
    pending: VecDeque<Change>,
    opening: Option<Change>,
}

impl Listener {
    fn push(&mut self, mut change: Change) {
        let idle = self.pending.is_empty();
        if self
            .pending
            .front()
            .is_some_and(|c| matches!(c.event, Event::Resync {}))
        {
            return;
        }
        // Move a superseding view to the back, never reorder it ahead of
        // an intervening acknowledgement.
        if !matches!(change.event, Event::Delivery { .. }) {
            self.pending
                .retain(|old| std::mem::discriminant(&old.event) != std::mem::discriminant(&change.event));
        }
        if self.pending.len() == QUEUE {
            self.pending.clear();
            change.event = Event::Resync {};
        }
        self.pending.push_back(change);
        if idle {
            (self.wake)();
        }
    }
}

impl State {
    fn change(&mut self, session: Option<String>, event: Event) -> Change {
        self.sequence += 1;
        let revision = match &event {
            Event::Opened { opening } => opening.revision,
            _ => self.sequence,
        };
        Change {
            epoch: self.epoch,
            sequence: self.sequence,
            session,
            revision,
            event,
        }
    }
}

impl Feed {
    pub(crate) fn publish(&self, event: Event) {
        let mut state = self.0.recover_lock();
        // Epochs distinguish a replacement selection or process, including
        // for clients whose JSON numbers stop at 53 bits.
        if state.epoch == 0 {
            state.epoch = getrandom::u64().unwrap_or_default() % ((1 << 53) - 1) + 1;
        }
        let change = state.change(None, event);
        for listener in state.listeners.values_mut() {
            listener.push(change.clone());
        }
        state.current = Some(change);
    }

    /// Wake only signals readiness (try_send), never waits for the reader.
    pub(crate) fn subscribe(
        &self,
        resume: Option<String>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Subscription, EngineError> {
        let mut state = self.0.recover_lock();
        if state.listeners.len() >= SUBSCRIBERS {
            return Err(ErrorCode::ResourceLimit.into());
        }
        let native = matches!(state.current.as_ref().map(|c| &c.event), Some(Event::Settings { .. }));
        let id = match resume {
            Some(id) if !native || state.listeners.contains_key(&id) => return Err(ErrorCode::BadInput.into()),
            Some(id) if state.receipts.iter().any(|c| c.session.as_ref() == Some(&id)) => id,
            _ => {
                let mut bytes = [0; 16];
                getrandom::fill(&mut bytes).map_err(|_| ErrorCode::Internal)?;
                format!("{:032x}", u128::from_le_bytes(bytes))
            }
        };
        state.listeners.insert(
            id.clone(),
            Listener {
                wake: Box::new(wake),
                pending: VecDeque::new(),
                opening: None,
            },
        );
        Ok(Subscription {
            state: self.0.clone(),
            id,
            native,
        })
    }
}

/// The handle, never a caller-supplied routing ID, owns the private queue.
pub struct Subscription {
    state: Arc<Mutex<State>>,
    id: String,
    native: bool,
}

impl Subscription {
    pub fn snapshot(&self) -> ChangeSnapshot {
        let mut state = self.state.recover_lock();
        let opening = state.listeners.get_mut(&self.id).and_then(|listener| {
            listener.pending.clear();
            listener.opening.clone()
        });
        let mut changes: Vec<_> = state.current.iter().cloned().chain(opening).collect();
        changes.extend(
            state
                .receipts
                .iter()
                .filter(|c| c.session.as_ref() == Some(&self.id))
                .cloned(),
        );
        changes.sort_unstable_by_key(|c| c.sequence);
        ChangeSnapshot {
            epoch: state.epoch,
            sequence: state.sequence,
            session: self.native.then(|| self.id.clone()),
            changes,
        }
    }

    pub fn drain(&self) -> VecDeque<Change> {
        self.state
            .recover_lock()
            .listeners
            .get_mut(&self.id)
            .map(|listener| std::mem::take(&mut listener.pending))
            .unwrap_or_default()
    }

    pub(crate) fn clear_opening(&self) {
        if let Some(listener) = self.state.recover_lock().listeners.get_mut(&self.id) {
            listener.opening = None;
            listener.pending.retain(|c| !matches!(c.event, Event::Opened { .. }));
        }
    }

    pub(crate) fn opened(&self, opening: PickerOpenResult) {
        let mut state = self.state.recover_lock();
        let change = state.change(
            Some(self.id.clone()),
            Event::Opened {
                opening: Arc::new(opening),
            },
        );
        if let Some(listener) = state.listeners.get_mut(&self.id) {
            listener.opening = Some(change.clone());
            listener.push(change);
        }
    }

    pub(crate) fn delivery(&self, delivery: DeliveryId, ack: DeliveryAck, effect: Option<DeliveryEffect>) {
        let mut state = self.state.recover_lock();
        state.receipts.retain(|c| {
            c.session.as_ref() != Some(&self.id)
                || !matches!(&c.event, Event::Delivery { delivery: prior, .. } if *prior == delivery)
        });
        let change = state.change(Some(self.id.clone()), Event::Delivery { delivery, ack, effect });
        if state.receipts.len() == MAX_KEPT {
            state.receipts.pop_front();
        }
        state.receipts.push_back(change.clone());
        if let Some(listener) = state.listeners.get_mut(&self.id) {
            listener.push(change);
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.state.recover_lock().listeners.remove(&self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Portable, native::preferences};
    use proptest::prelude::*;
    use serde_json::json;

    fn settings(paste: bool) -> Event {
        Event::Settings {
            preferences: preferences(&Portable {
                paste: Some(paste),
                ..Default::default()
            }),
            pause_ai: false,
            readable: true,
        }
    }

    fn delivery(id: usize) -> DeliveryId {
        format!("{id:032x}").try_into().unwrap()
    }

    proptest! {
        #[test]
        fn every_snapshot_is_an_ordered_cut(turns in prop::collection::vec((any::<bool>(), any::<bool>()), 1..80)) {
            let feed = Feed::default();
            feed.publish(settings(false));
            let slow = feed.subscribe(None, || {}).unwrap();
            let fast = feed.subscribe(None, || {}).unwrap();
            let mut previous = slow.snapshot();
            for (paste, snapshot) in turns {
                feed.publish(settings(paste));
                let change = fast.drain().pop_front().unwrap();
                prop_assert_eq!(change.epoch, previous.epoch);
                prop_assert!(change.sequence > previous.sequence);
                if snapshot {
                    previous = slow.snapshot();
                    prop_assert_eq!(previous.sequence, change.sequence);
                    prop_assert_eq!(json!(previous.changes), json!([change]));
                    prop_assert!(slow.drain().is_empty());
                } else {
                    let changes = slow.drain();
                    prop_assert_eq!(json!(changes), json!([change]));
                }
            }
        }
    }

    #[test]
    fn only_the_owner_reconciles_its_writes_after_overflow_or_disconnect() {
        let feed = Feed::default();
        feed.publish(settings(true));
        let first = feed.subscribe(None, || {}).unwrap();
        let second = feed.subscribe(None, || {}).unwrap();
        let initial = first.snapshot();
        assert!(feed.subscribe(initial.session.clone(), || {}).is_err());
        for id in 0..=QUEUE {
            first.delivery(delivery(id), DeliveryAck::Written, None);
        }
        feed.publish(settings(false));
        let pending = first.drain();
        assert_eq!(pending.len(), 1);
        assert!(matches!(pending[0].event, Event::Resync {}));
        assert_eq!(second.snapshot().changes.len(), 1);
        let latest = first.snapshot();
        assert_eq!(latest.changes.len(), QUEUE + 2);
        assert!(
            latest
                .changes
                .windows(2)
                .all(|pair| pair[0].sequence < pair[1].sequence)
        );
        for (id, change) in latest.changes[..=QUEUE].iter().enumerate() {
            assert_eq!(change.session, initial.session);
            assert_eq!(
                json!(change.event),
                json!({
                    "kind":"delivery","delivery":delivery(id),"ack":"written","effect":null
                })
            );
        }
        drop(first);
        let reconnected = feed.subscribe(initial.session, || {}).unwrap();
        assert_eq!(json!(reconnected.snapshot()), json!(latest));
        assert!(reconnected.drain().is_empty());
        let other = Feed::default();
        other.publish(settings(false));
        let fresh = other.subscribe(latest.session, || {}).unwrap().snapshot();
        assert_ne!(fresh.epoch, initial.epoch);
        assert_eq!(fresh.changes.len(), 1);
    }

    #[test]
    fn superseding_a_view_keeps_intervening_acknowledgements_in_order() {
        let feed = Feed::default();
        feed.publish(settings(true));
        let sub = feed.subscribe(None, || {}).unwrap();
        feed.publish(settings(false));
        sub.delivery(delivery(1), DeliveryAck::Held, None);
        feed.publish(settings(true));
        sub.delivery(delivery(1), DeliveryAck::Held, Some(DeliveryEffect::WordInserted {}));
        let pending = sub.drain();
        assert_eq!(pending.iter().map(|c| c.sequence).collect::<Vec<_>>(), [3, 4, 5]);
        let latest = sub.snapshot();
        assert_eq!(latest.changes.len(), 2);
        assert_eq!(json!(latest.changes[1].event)["effect"]["outcome"], "word-inserted");
    }
}

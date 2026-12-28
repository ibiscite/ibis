//! One publication order per library selection or settings profile. The
//! snapshot cut and fan-out share a lock. No transport I/O takes that lock.
use crate::delivered::MAX_KEPT;
use ibis_core::contract::{
    EngineError, ErrorCode,
    events::{Change, ChangeSnapshot, Event},
    home::HomeJobState,
    picker::{DeliveryAck, PickerOpenResult},
    write::WriteOutcome,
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
    current: Vec<Change>,
    listeners: BTreeMap<String, Listener>,
    // No windows, drafts or handles survive disconnect.
    disconnected: VecDeque<(String, VecDeque<Change>)>,
}

struct Listener {
    wake: Box<dyn Fn() + Send + Sync>,
    pending: VecDeque<Change>,
    views: Vec<Change>,
    job: Option<Change>,
    receipts: VecDeque<Change>,
    resync: bool,
}

impl Listener {
    fn push(&mut self, mut change: Change) {
        let idle = self.pending.is_empty();
        if self.resync {
            return;
        }
        // Move a superseding view to the back, never reorder it ahead of
        // an intervening acknowledgement.
        if !matches!(change.event, Event::Delivery { .. }) {
            self.pending.retain(|old| {
                matches!(&old.event, Event::Job { job } if !job.running)
                    || std::mem::discriminant(&old.event) != std::mem::discriminant(&change.event)
            });
        }
        if self.pending.len() == QUEUE {
            self.pending.clear();
            self.resync = true;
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
            Event::Job { job } => job.id,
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
        state
            .current
            .retain(|old| std::mem::discriminant(&old.event) != std::mem::discriminant(&change.event));
        state.current.push(change);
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
        let native = state
            .current
            .iter()
            .any(|change| matches!(change.event, Event::Settings { .. }));
        let previous = if let Some(id) = resume {
            if !native || state.listeners.contains_key(&id) {
                return Err(ErrorCode::BadInput.into());
            }
            state
                .disconnected
                .iter()
                .position(|(prior, _)| *prior == id)
                .and_then(|index| state.disconnected.remove(index))
        } else {
            None
        };
        let (id, receipts) = if let Some(previous) = previous {
            previous
        } else {
            let mut bytes = [0; 16];
            getrandom::fill(&mut bytes).map_err(|_| ErrorCode::Internal)?;
            (format!("{:032x}", u128::from_le_bytes(bytes)), VecDeque::new())
        };
        state.listeners.insert(
            id.clone(),
            Listener {
                wake: Box::new(wake),
                pending: VecDeque::new(),
                views: Vec::new(),
                job: None,
                receipts,
                resync: false,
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
    pub(crate) fn wake(&self) {
        if let Some(listener) = self.state.recover_lock().listeners.get(&self.id) {
            (listener.wake)();
        }
    }

    pub fn snapshot(&self) -> ChangeSnapshot {
        let mut state = self.state.recover_lock();
        let mut changes = state.current.clone();
        if let Some(listener) = state.listeners.get_mut(&self.id) {
            listener.pending.clear();
            listener.resync = false;
            changes.extend(listener.views.iter().cloned());
            changes.extend(listener.job.clone());
            changes.extend(listener.receipts.iter().cloned());
        }
        changes.sort_unstable_by_key(|c| c.sequence);
        ChangeSnapshot {
            epoch: state.epoch,
            sequence: state.sequence,
            session: self.native.then(|| self.id.clone()),
            changes,
        }
    }

    pub fn drain(&self) -> VecDeque<Change> {
        self.drain_workers(Vec::new())
    }

    /// Completed worker results are already bounded by the session's job
    /// permits. Stamp them on the writer's drain, so a coalesced wake or an
    /// overflowing settings queue cannot lose a terminal result or its lease.
    pub(crate) fn drain_workers(&self, workers: Vec<(u64, Event)>) -> VecDeque<Change> {
        let mut state = self.state.recover_lock();
        let Some(listener) = state.listeners.get_mut(&self.id) else {
            return VecDeque::new();
        };
        let mut pending = std::mem::take(&mut listener.pending);
        for (revision, event) in workers {
            let mut change = state.change(Some(self.id.clone()), event);
            change.revision = revision;
            pending.push_back(change);
        }
        pending
    }

    pub(crate) fn job(&self, job: Arc<HomeJobState>) {
        let mut state = self.state.recover_lock();
        let change = state.change(Some(self.id.clone()), Event::Job { job });
        if let Some(listener) = state.listeners.get_mut(&self.id) {
            listener.job = Some(change.clone());
            listener.push(change);
        }
    }

    pub(crate) fn clear_job(&self) {
        if let Some(listener) = self.state.recover_lock().listeners.get_mut(&self.id) {
            listener.job = None;
            listener.pending.retain(|c| !matches!(c.event, Event::Job { .. }));
        }
    }

    pub(crate) fn clear_opening(&self) {
        if let Some(listener) = self.state.recover_lock().listeners.get_mut(&self.id) {
            let keep = |c: &Change| !matches!(c.event, Event::Opened { .. } | Event::WordSuggestion { .. });
            listener.views.retain(keep);
            listener.pending.retain(keep);
        }
    }

    pub(crate) fn opened(&self, opening: PickerOpenResult) {
        self.view(Event::Opened {
            opening: Arc::new(opening),
        });
    }

    pub(crate) fn view(&self, event: Event) {
        let mut state = self.state.recover_lock();
        let change = state.change(Some(self.id.clone()), event);
        if let Some(listener) = state.listeners.get_mut(&self.id) {
            listener
                .views
                .retain(|c| std::mem::discriminant(&c.event) != std::mem::discriminant(&change.event));
            listener.views.push(change.clone());
            listener.push(change);
        }
    }

    pub(crate) fn session(&self) -> &str {
        &self.id
    }

    pub(crate) fn delivery(&self, ack: Option<DeliveryAck>, outcome: WriteOutcome) {
        let mut state = self.state.recover_lock();
        let operation = &outcome.operation;
        if let Some(listener) = state.listeners.get_mut(&self.id) {
            listener
                .receipts
                .retain(|c| !matches!(&c.event, Event::Delivery { outcome, .. } if &outcome.operation == operation));
        }
        let change = state.change(Some(self.id.clone()), Event::Delivery { ack, outcome });
        if let Some(listener) = state.listeners.get_mut(&self.id) {
            if listener.receipts.len() == MAX_KEPT {
                listener.receipts.pop_front();
            }
            listener.receipts.push_back(change.clone());
            listener.push(change);
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let mut state = self.state.recover_lock();
        if let Some((id, listener)) = state.listeners.remove_entry(&self.id)
            && !listener.receipts.is_empty()
        {
            if state.disconnected.len() == SUBSCRIBERS {
                state.disconnected.pop_front();
            }
            state.disconnected.push_back((id, listener.receipts));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Portable, native::preferences};
    use ibis_core::contract::{
        picker::DeliveryEffect,
        write::{WriteStatus, WriteTarget},
    };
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

    fn delivery(id: usize) -> WriteOutcome {
        WriteOutcome {
            operation: format!("{id:032x}"),
            target: WriteTarget::Document,
            status: WriteStatus::Unknown,
            effect: None,
            undo: None,
        }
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
    fn library_publication_keeps_settings_and_the_native_session_in_the_snapshot() {
        let feed = Feed::default();
        feed.publish(settings(true));
        feed.publish(Event::Library {
            libraries: 1,
            objects: 2,
        });
        let snapshot = feed.subscribe(None, || {}).unwrap().snapshot();
        assert!(snapshot.session.is_some());
        assert!(matches!(snapshot.changes[0].event, Event::Settings { .. }));
        assert!(matches!(snapshot.changes[1].event, Event::Library { objects: 2, .. }));
    }

    #[test]
    fn desktop_changes_stay_with_their_subscriber_and_reconcile_after_idle() {
        let feed = Feed::default();
        feed.publish(settings(true));
        let (send, receive) = std::sync::mpsc::channel();
        let desktop = feed.subscribe(None, move || send.send(()).unwrap()).unwrap();
        let pane = feed.subscribe(None, || {}).unwrap();
        desktop.view(Event::Editor {
            request: Some("invented".into()),
        });
        desktop.view(Event::Editor { request: None });
        assert_eq!(receive.try_iter().count(), 1);
        assert!(matches!(desktop.drain()[0].event, Event::Editor { request: None }));
        assert_eq!(desktop.snapshot().changes.len(), 2);
        assert!(pane.drain().is_empty());
        assert_eq!(pane.snapshot().changes.len(), 1);
        assert!(receive.try_recv().is_err());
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
            first.delivery(Some(DeliveryAck::Written), delivery(id));
        }
        feed.publish(settings(false));
        let pending = first.drain_workers(vec![(
            17,
            Event::Preview {
                job: 17,
                reply: Arc::new(ibis_core::contract::preview::PreviewReply::Cancelled {}),
            },
        )]);
        assert_eq!(pending.len(), 2);
        assert!(matches!(pending[0].event, Event::Resync {}));
        assert!(matches!(pending[1].event, Event::Preview { job: 17, .. }));
        assert!(pending[1].sequence > pending[0].sequence);
        assert_eq!(pending[1].revision, 17);
        assert_eq!(pending[1].session, initial.session);
        assert_eq!(second.snapshot().changes.len(), 1);
        // Another busy session cannot evict this one's unobserved outcomes.
        for id in 100..100 + MAX_KEPT {
            second.delivery(Some(DeliveryAck::Written), delivery(id));
        }
        feed.publish(settings(true));
        let latest = first.snapshot();
        assert_eq!(latest.changes.len(), QUEUE + 2);
        assert!(first.drain().is_empty());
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
                    "kind":"delivery","ack":"written","outcome":delivery(id)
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
    fn home_progress_coalesces_and_only_its_window_can_recover_the_result() {
        let feed = Feed::default();
        feed.publish(settings(false));
        let home = feed.subscribe(None, || {}).unwrap();
        let other = feed.subscribe(None, || {}).unwrap();
        let session = home.snapshot().session;
        let publish = |id, running| {
            home.job(Arc::new(HomeJobState {
                id,
                status: String::new(),
                running,
                cancellable: running,
                opened_document: None,
                result: None,
            }));
        };
        for _ in 0..=QUEUE {
            publish(1, true);
        }
        publish(1, false);
        publish(2, true);
        let pending = home.drain();
        assert_eq!(pending.iter().map(|c| c.revision).collect::<Vec<_>>(), [1, 2]);
        for id in 0..=QUEUE {
            home.delivery(Some(DeliveryAck::Written), delivery(id));
        }
        publish(2, false);
        assert!(matches!(home.drain()[0].event, Event::Resync {}));
        let latest = home.snapshot().changes.pop().unwrap();
        assert_eq!(latest.session, session);
        assert!(matches!(latest.event, Event::Job { job } if job.id == 2 && !job.running));
        assert!(other.drain().is_empty());
        assert_eq!(other.snapshot().changes.len(), 1);
        drop(home);
        let resumed = feed.subscribe(session, || {}).unwrap();
        assert!(
            !resumed
                .snapshot()
                .changes
                .iter()
                .any(|c| matches!(c.event, Event::Job { .. }))
        );
    }

    #[test]
    fn superseding_a_view_keeps_intervening_acknowledgements_in_order() {
        let feed = Feed::default();
        feed.publish(settings(true));
        let sub = feed.subscribe(None, || {}).unwrap();
        feed.publish(settings(false));
        sub.delivery(Some(DeliveryAck::Held), delivery(1));
        feed.publish(settings(true));
        sub.delivery(
            Some(DeliveryAck::Held),
            WriteOutcome {
                effect: Some(DeliveryEffect::WordInserted {}),
                status: WriteStatus::Committed,
                ..delivery(1)
            },
        );
        let pending = sub.drain();
        assert_eq!(pending.iter().map(|c| c.sequence).collect::<Vec<_>>(), [3, 4, 5]);
        let latest = sub.snapshot();
        assert_eq!(latest.changes.len(), 2);
        assert_eq!(
            json!(latest.changes[1].event)["outcome"]["effect"]["outcome"],
            "word-inserted"
        );
    }
}

//! What the engine tells a window without being asked. A subscription is one
//! ordered queue on one connection: first what stands now, then each change.
//! No transport I/O takes the lock.
use ibis_core::contract::{EngineError, ErrorCode, events::Event, home::HomeJobState};
use ibis_os::sync::MutexExt;
use std::collections::{BTreeMap, VecDeque};
use std::mem::discriminant;
use std::sync::{Arc, Mutex};

const SUBSCRIBERS: usize = 64;

#[derive(Default)]
pub(crate) struct Feed(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    /// The latest event for everyone, for a window that subscribes later.
    current: Option<Event>,
    listeners: BTreeMap<u64, Listener>,
    next: u64,
}

struct Listener {
    wake: Box<dyn Fn() + Send + Sync>,
    pending: VecDeque<Event>,
}

impl Listener {
    /// A newer event replaces the waiting one of its kind, so the queue is
    /// never longer than the kinds there are. How each job ended
    /// and every task stay.
    fn push(&mut self, event: Event) {
        self.pending.retain(|old| {
            matches!(old, Event::Job { job } if !job.running)
                || matches!(old, Event::Task { .. })
                || discriminant(old) != discriminant(&event)
        });
        self.pending.push_back(event);
        (self.wake)();
    }
}

impl Feed {
    pub(crate) fn publish(&self, event: Event) {
        let mut state = self.0.recover_lock();
        for listener in state.listeners.values_mut() {
            listener.push(event.clone());
        }
        state.current = Some(event);
    }

    /// Wake only signals readiness (try_send), never waits for the reader.
    pub(crate) fn subscribe(&self, wake: impl Fn() + Send + Sync + 'static) -> Result<Subscription, EngineError> {
        let mut state = self.0.recover_lock();
        if state.listeners.len() >= SUBSCRIBERS {
            return Err(ErrorCode::ResourceLimit.into());
        }
        state.next += 1;
        let id = state.next;
        let pending = state.current.iter().cloned().collect();
        state.listeners.insert(
            id,
            Listener {
                wake: Box::new(wake),
                pending,
            },
        );
        Ok(Subscription {
            state: self.0.clone(),
            id,
        })
    }
}

/// One window's queue. It ends with the handle.
pub struct Subscription {
    state: Arc<Mutex<State>>,
    id: u64,
}

impl Subscription {
    fn with<T>(&self, run: impl FnOnce(&mut Listener) -> T) -> Option<T> {
        self.state.recover_lock().listeners.get_mut(&self.id).map(run)
    }

    pub(crate) fn wake(&self) {
        self.with(|listener| (listener.wake)());
    }

    pub fn drain(&self) -> VecDeque<Event> {
        self.with(|listener| std::mem::take(&mut listener.pending))
            .unwrap_or_default()
    }

    /// Tell this window alone.
    pub(crate) fn view(&self, event: Event) {
        self.with(|listener| listener.push(event));
    }

    pub(crate) fn job(&self, job: Arc<HomeJobState>) {
        self.view(Event::Job { job });
    }

    pub(crate) fn clear_job(&self) {
        self.with(|listener| listener.pending.retain(|event| !matches!(event, Event::Job { .. })));
    }

    /// The opening ended: what waits about it is old.
    pub(crate) fn clear_opening(&self) {
        self.with(|listener| {
            listener
                .pending
                .retain(|event| !matches!(event, Event::Opened { .. } | Event::WordSuggestion { .. }));
        });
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

    proptest! {
        #[test]
        fn a_window_always_ends_on_the_latest_value(turns in prop::collection::vec((any::<bool>(), 0..4u8), 1..80)) {
            let feed = Feed::default();
            feed.publish(settings(false));
            let mut windows = vec![(feed.subscribe(|| {}).unwrap(), None)];
            for (paste, step) in turns {
                feed.publish(settings(paste));
                if step == 0 && windows.len() < 8 {
                    windows.push((feed.subscribe(|| {}).unwrap(), None));
                }
                for (window, seen) in windows.iter_mut().skip(usize::from(step == 1)) {
                    let mut events = window.drain();
                    prop_assert!(events.len() <= 1);
                    *seen = events.pop_back().or(seen.take());
                    prop_assert_eq!(json!(seen), json!(settings(paste)));
                }
            }
        }
    }

    #[test]
    fn a_window_hears_what_stands_first_and_only_its_own_news() {
        let feed = Feed::default();
        feed.publish(settings(true));
        let (send, receive) = std::sync::mpsc::channel();
        let desktop = feed.subscribe(move || send.send(()).unwrap()).unwrap();
        let pane = feed.subscribe(|| {}).unwrap();
        assert!(matches!(desktop.drain().make_contiguous(), [Event::Settings { .. }]));
        desktop.view(Event::Editor {
            request: Some("invented".into()),
        });
        desktop.view(Event::Editor { request: None });
        assert_eq!(receive.try_iter().count(), 2, "a wake may repeat, never be missing");
        assert!(matches!(
            desktop.drain().make_contiguous(),
            [Event::Editor { request: None }]
        ));
        assert_eq!(pane.drain().len(), 1);
        assert!(receive.try_recv().is_err());
    }

    #[test]
    fn progress_is_replaced_and_every_ending_is_kept() {
        let feed = Feed::default();
        let home = feed.subscribe(|| {}).unwrap();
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
        for _ in 0..20 {
            publish(1, true);
        }
        publish(1, false);
        publish(2, true);
        publish(2, false);
        let ended: Vec<_> = home
            .drain()
            .into_iter()
            .map(|event| match event {
                Event::Job { job } => (job.id, job.running),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(ended, [(1, false), (2, false)]);
        publish(3, false);
        home.clear_job();
        assert!(home.drain().is_empty());
    }
}

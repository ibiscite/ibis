//! Only replaceable questions run here. The ordered runner owns all delivery and saves.
use crate::Cancellation;
use ibis_os::sync::{MutexExt, attempt, recover};
use std::collections::VecDeque;
use std::sync::{Condvar, LazyLock, Mutex};

const WORKERS: usize = 3;
static QUESTIONS: LazyLock<Queue> = LazyLock::new(|| {
    for _ in 0..WORKERS {
        std::thread::spawn(|| {
            loop {
                let job = QUESTIONS.take();
                if !job.cancel.is_cancelled() {
                    let _ = attempt(job.run);
                }
            }
        });
    }
    Queue::default()
});

struct Job {
    cancel: Cancellation,
    run: Box<dyn FnOnce() + Send>,
}

#[derive(Default)]
struct Queue {
    waiting: Mutex<VecDeque<Job>>,
    ready: Condvar,
}

impl Queue {
    fn push(&self, cancel: Cancellation, run: impl FnOnce() + Send + 'static) {
        let mut waiting = self.waiting.recover_lock();
        // Known::Slot stops the previous question of this kind before starting
        // its replacement. That also covers a cancelled or reopened picker.
        waiting.retain(|job| !job.cancel.is_cancelled());
        waiting.push_back(Job {
            cancel,
            run: Box::new(run),
        });
        self.ready.notify_one();
    }

    fn take(&self) -> Job {
        let mut waiting = self.waiting.recover_lock();
        loop {
            if let Some(job) = waiting.pop_front() {
                return job;
            }
            waiting = recover(self.ready.wait(waiting));
        }
    }
}

pub(super) fn start(cancel: Cancellation, run: impl FnOnce() + Send + 'static) {
    QUESTIONS.push(cancel, run);
}

#[test]
fn only_the_newest_waiting_search_survives_alongside_other_questions() {
    // Keep the workers busy by not taking anything until the burst is over.
    let queue = Queue::default();
    let other = Cancellation::default();
    queue.push(other.clone(), || {});
    let mut search = Cancellation::default();
    for _ in 0..1000 {
        search.cancel();
        search = Cancellation::default();
        queue.push(search.clone(), || {});
    }
    assert_eq!(queue.waiting.recover_lock().len(), 2);
    assert!(queue.take().cancel.same(&other));
    assert!(queue.take().cancel.same(&search));
}

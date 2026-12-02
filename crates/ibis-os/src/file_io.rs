//! Bounded waits for read-only filesystem work. A stalled driver keeps its
//! permit until it returns; cancellation and deadlines discard late answers.
//!
//! A scope's budget counts only time spent waiting on its filesystem calls, so
//! the caller's own work between calls (hashing, parsing, settling) never uses
//! it. A call that reports [`Progress`] tops its deadline back up to a full
//! budget each time; one that stops reporting runs out as before.
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Cancelled,
    TimedOut,
    Capacity,
    Worker,
}

/// Capacity policy belongs to the caller. Optional work cannot consume the
/// slots reserved for required reads, and never queues behind them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    Wait,
    Immediate,
    Optional,
}

pub type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

pub struct Scope<'a> {
    budget: Duration,
    left: Cell<Duration>,
    now: Clock,
    pub cancelled: &'a dyn Fn() -> bool,
}

impl<'a> Scope<'a> {
    pub fn new(cancelled: &'a dyn Fn() -> bool, budget: Duration) -> Self {
        Self::with_clock(cancelled, budget, Arc::new(Instant::now))
    }

    pub fn with_clock(cancelled: &'a dyn Fn() -> bool, budget: Duration, now: Clock) -> Self {
        Self {
            budget,
            left: Cell::new(budget),
            now,
            cancelled,
        }
    }

    /// The waiting this scope may still spend, between calls.
    pub fn remaining(&self) -> Result<Duration, Error> {
        if (self.cancelled)() {
            return Err(Error::Cancelled);
        }
        let left = self.left.get();
        if left.is_zero() { Err(Error::TimedOut) } else { Ok(left) }
    }

    fn start(&self) -> Call<'_, 'a> {
        let now = (self.now)();
        Call {
            scope: self,
            progress: Progress(Arc::new(Deadline {
                until: Mutex::new(now + self.left.get()),
                budget: self.budget,
                now: self.now.clone(),
                over: AtomicBool::new(false),
            })),
        }
    }
}

/// One call's deadline, shared with its worker. Once the call has returned
/// to its caller, a late worker can no longer extend it and its answer is
/// dropped; a worker that is still working keeps its slot until it returns.
struct Deadline {
    until: Mutex<Instant>,
    budget: Duration,
    now: Clock,
    over: AtomicBool,
}

/// What a filesystem call reports while it works.
#[derive(Clone)]
pub struct Progress(Arc<Deadline>);

impl Progress {
    /// A unit of real progress: the call may wait a full budget from now.
    /// An expired or finished call stays expired.
    pub fn advance(&self) {
        let deadline = &*self.0;
        if deadline.over.load(Ordering::Acquire) {
            return;
        }
        let now = (deadline.now)();
        let mut until = deadline.until.lock().unwrap_or_else(|e| e.into_inner());
        if now < *until {
            *until = (*until).max(now + deadline.budget);
        }
    }

    /// Whether the call's time is up or its caller has stopped waiting.
    pub fn passed(&self) -> bool {
        self.left().is_zero()
    }

    fn left(&self) -> Duration {
        let deadline = &*self.0;
        if deadline.over.load(Ordering::Acquire) {
            return Duration::ZERO;
        }
        let until = *deadline.until.lock().unwrap_or_else(|e| e.into_inner());
        until.saturating_duration_since((deadline.now)())
    }
}

struct Call<'s, 'a> {
    scope: &'s Scope<'a>,
    progress: Progress,
}

impl Call<'_, '_> {
    fn remaining(&self) -> Result<Duration, Error> {
        if (self.scope.cancelled)() {
            return Err(Error::Cancelled);
        }
        let left = self.progress.left();
        if left.is_zero() { Err(Error::TimedOut) } else { Ok(left) }
    }
}

impl Drop for Call<'_, '_> {
    /// Whatever the call did not wait stays with the scope for its next call.
    fn drop(&mut self) {
        let left = self.progress.left();
        self.progress.0.over.store(true, Ordering::Release);
        self.scope.left.set(left);
    }
}

#[derive(Default)]
struct InFlight {
    total: usize,
    optional: usize,
}

#[derive(Clone)]
pub struct Pool {
    state: Arc<(Mutex<InFlight>, Condvar)>,
    limit: usize,
    optional_limit: usize,
}

struct Permit(Pool, Admission);
impl Drop for Permit {
    fn drop(&mut self) {
        let (count, available) = &*self.0.state;
        let mut count = count.lock().unwrap_or_else(|e| e.into_inner());
        count.total -= 1;
        if self.1 == Admission::Optional {
            count.optional -= 1;
        }
        available.notify_one();
    }
}

impl Pool {
    pub fn new(limit: usize, optional_limit: usize) -> Self {
        Self {
            state: Arc::default(),
            limit,
            optional_limit,
        }
    }

    pub fn run<T: Send + 'static>(
        &self,
        scope: &Scope<'_>,
        admission: Admission,
        operation: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Error> {
        self.run_reporting(scope, admission, move |_| operation())
    }

    /// [`Pool::run`] for work that reports its progress, such as a long read.
    pub fn run_reporting<T: Send + 'static>(
        &self,
        scope: &Scope<'_>,
        admission: Admission,
        operation: impl FnOnce(&Progress) -> T + Send + 'static,
    ) -> Result<T, Error> {
        scope.remaining()?;
        // Waiting for a slot held by a stalled call is filesystem waiting too.
        let call = scope.start();
        let (count, available) = &*self.state;
        let mut count = count.lock().map_err(|_| Error::Worker)?;
        if (admission == Admission::Optional && count.optional >= self.optional_limit)
            || (admission != Admission::Wait && count.total >= self.limit)
        {
            return Err(Error::Capacity);
        }
        while count.total >= self.limit {
            let remaining = call.remaining()?;
            count = available
                .wait_timeout(count, remaining.min(Duration::from_millis(5)))
                .map_err(|_| Error::Worker)?
                .0;
        }
        call.remaining()?;
        count.total += 1;
        if admission == Admission::Optional {
            count.optional += 1;
        }
        drop(count);
        let permit = Permit(self.clone(), admission);
        let (send, result) = mpsc::sync_channel(1);
        let progress = call.progress.clone();
        std::thread::Builder::new()
            .name("ibis-file-io".into())
            .spawn(move || {
                let _permit = permit;
                let _ = send.send(operation(&progress));
            })
            .map_err(|_| Error::Worker)?;
        loop {
            let remaining = call.remaining()?;
            match result.recv_timeout(remaining.min(Duration::from_millis(5))) {
                Ok(answer) => {
                    call.remaining()?;
                    return Ok(answer);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::Worker),
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn late_answers_are_discarded_when_cancelled() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let cancelled = Arc::new(AtomicBool::new(false));
        let signal = cancelled.clone();
        let check = || cancelled.load(Ordering::Acquire);
        assert_eq!(
            Pool::new(1, 0).run(
                &Scope::new(&check, Duration::from_secs(1)),
                Admission::Wait,
                move || {
                    signal.store(true, Ordering::Release);
                    42
                }
            ),
            Err(Error::Cancelled)
        );
    }

    /// A clock only the test moves, shared with the worker.
    fn clock() -> (Arc<Mutex<Instant>>, Clock) {
        let time = Arc::new(Mutex::new(Instant::now()));
        let read = time.clone();
        (time, Arc::new(move || *read.lock().unwrap()))
    }

    #[test]
    fn progress_and_the_callers_own_work_never_use_up_the_budget() {
        let (time, now) = clock();
        let scope = Scope::with_clock(&|| false, Duration::from_secs(1), now);
        let pool = Pool::new(1, 0);
        let worker = time.clone();
        // Three seconds of steady progress, each step well inside the budget.
        let answer = pool.run_reporting(&scope, Admission::Wait, move |progress| {
            for _ in 0..5 {
                *worker.lock().unwrap() += Duration::from_millis(600);
                progress.advance();
            }
            42
        });
        assert_eq!(answer, Ok(42));
        assert_eq!(scope.remaining(), Ok(Duration::from_secs(1)));
        // Ten seconds of the caller's own work between calls costs nothing.
        *time.lock().unwrap() += Duration::from_secs(10);
        assert_eq!(scope.remaining(), Ok(Duration::from_secs(1)));
        let worker = time.clone();
        assert_eq!(
            pool.run(&scope, Admission::Wait, move || {
                *worker.lock().unwrap() += Duration::from_millis(400);
            }),
            Ok(())
        );
        assert_eq!(scope.remaining(), Ok(Duration::from_millis(600)));
    }

    #[test]
    fn a_call_without_progress_times_out_for_good() {
        let (time, now) = clock();
        let scope = Scope::with_clock(&|| false, Duration::from_secs(1), now);
        let pool = Pool::new(1, 0);
        let worker = time.clone();
        let (release, stalled) = mpsc::channel::<()>();
        let (done, finished) = mpsc::channel();
        assert_eq!(
            pool.run_reporting(&scope, Admission::Wait, move |progress| {
                *worker.lock().unwrap() += Duration::from_secs(2);
                let _ = stalled.recv();
                // A late report must not revive the call or its scope.
                progress.advance();
                let _ = done.send(progress.passed());
            }),
            Err(Error::TimedOut)
        );
        assert_eq!(scope.remaining(), Err(Error::TimedOut));
        drop(release);
        assert_eq!(finished.recv(), Ok(true));
        assert_eq!(scope.remaining(), Err(Error::TimedOut));
        assert_eq!(pool.run(&scope, Admission::Wait, || ()), Err(Error::TimedOut));
    }
}

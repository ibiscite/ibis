use std::sync::Mutex;
use std::time::Duration;

/// One in-flight native query, with no queue. A timed-out worker retains its
/// permit until it actually exits; busy callers immediately use their fallback.
#[derive(Default)]
pub struct QueryWorker(pub std::sync::Arc<std::sync::atomic::AtomicBool>);

/// Fixed transport failures, without native/provider messages. A timeout is
/// distinct from a later caller finding that same query still in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryFailure {
    Busy,
    Spawn(Option<i32>),
    Timeout,
    Disconnected,
}

struct QueryPermit(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for QueryPermit {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}

impl QueryWorker {
    pub fn run<T: Send + 'static>(&self, limit: Duration, query: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        self.run_result(limit, query).ok()
    }

    pub fn run_result<T: Send + 'static>(
        &self,
        limit: Duration,
        query: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, QueryFailure> {
        self.0
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::Acquire,
                std::sync::atomic::Ordering::Relaxed,
            )
            .map_err(|_| QueryFailure::Busy)?;
        run_query(QueryPermit(self.0.clone()), limit, query)
    }
}

/// A stuck provider blocks only its target process. No queue or idle entries;
/// at most four native queries may remain outstanding across all processes.
#[derive(Default)]
pub struct PasswordQueries(pub std::sync::Arc<Mutex<Vec<i32>>>);

const PASSWORD_QUERY_LIMIT: usize = 4;

struct PasswordPermit {
    active: std::sync::Arc<Mutex<Vec<i32>>>,
    pid: i32,
}

impl Drop for PasswordPermit {
    fn drop(&mut self) {
        if let Ok(mut active) = self.active.lock() {
            active.retain(|pid| *pid != self.pid);
        }
    }
}

impl PasswordQueries {
    /// The optional search text can time out after the worker identified the
    /// field. Freeze just the ID available at return, never a late answer.
    #[cfg(any(target_os = "windows", test))]
    pub(super) fn selection(
        &self,
        pid: i32,
        limit: Duration,
        read: impl FnOnce(&std::sync::OnceLock<Vec<i32>>) -> Option<super::capture::SelectedText> + Send + 'static,
    ) -> (Option<Vec<i32>>, Option<super::capture::SelectedText>) {
        let observed = std::sync::Arc::new(std::sync::OnceLock::new());
        let worker = observed.clone();
        let search = self.run(pid, limit, move || read(&worker)).flatten();
        (observed.get().cloned(), search)
    }

    pub fn run<T: Send + 'static>(
        &self,
        pid: i32,
        limit: Duration,
        query: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        let mut active = self.0.lock().ok()?;
        if active.len() >= PASSWORD_QUERY_LIMIT || active.contains(&pid) {
            return None;
        }
        active.push(pid);
        drop(active);
        run_query(
            PasswordPermit {
                active: self.0.clone(),
                pid,
            },
            limit,
            query,
        )
        .ok()
    }
}

fn run_query<T: Send + 'static>(
    permit: impl Send + 'static,
    limit: Duration,
    query: impl FnOnce() -> T + Send + 'static,
) -> Result<T, QueryFailure> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .spawn(move || {
            let _permit = permit;
            let _ = sender.send(query());
        })
        .map_err(|error| QueryFailure::Spawn(error.raw_os_error()))?;
    receiver.recv_timeout(limit).map_err(|error| match error {
        std::sync::mpsc::RecvTimeoutError::Timeout => QueryFailure::Timeout,
        std::sync::mpsc::RecvTimeoutError::Disconnected => QueryFailure::Disconnected,
    })
}

pub fn display_name(
    worker: &QueryWorker,
    executable: String,
    query: impl FnOnce() -> Option<String> + Send + 'static,
) -> String {
    worker
        .run(Duration::from_millis(50), query)
        .flatten()
        .unwrap_or(executable)
}

//! Bounded readiness waits for integration tests.

use std::fmt::Display;
use std::io;
use std::time::{Duration, Instant};

// Some integration tests supply their own timing limits.
#[allow(dead_code)]
pub const READINESS_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The probe returns a value when ready or the last observed state to retry.
/// Probes should return promptly so the wait can enforce its deadline.
pub fn wait_for<T, State: Display>(
    condition: &str,
    timeout: Duration,
    mut probe: impl FnMut() -> Result<T, State>,
) -> io::Result<T> {
    let started = Instant::now();
    loop {
        let state = match probe() {
            Ok(ready) => return Ok(ready),
            Err(state) => state,
        };
        let elapsed = started.elapsed();
        let remaining = timeout.saturating_sub(elapsed);
        if remaining.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("timed out after {elapsed:.2?} waiting for {condition}; last state: {state}"),
            ));
        }
        std::thread::sleep(POLL_INTERVAL.min(remaining));
    }
}

//! One bounded request to a source adapter or its native helper.

#[allow(
    unsafe_code,
    reason = "The shared parser memory ceiling queries the child's footprint on macOS"
)]
pub(crate) mod ceiling;

#[cfg(unix)]
#[allow(
    unsafe_code,
    reason = "waitid retains the group leader; sigaction installs the executable's termination flag handler"
)]
mod unix;
#[cfg(windows)]
#[allow(unsafe_code, reason = "Win32 Job Objects contain descendants from launch")]
pub(crate) mod windows;

use std::io::{self, Read, Write};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(unix)]
use unix::pipe;
#[cfg(unix)]
pub use unix::{
    ClientOperation, GUARD_ARGUMENT, Termination, detach, exit_on_termination, guard_daemon_children, run_guard,
};

const POLL_MS: u8 = 5;
const POLL: Duration = Duration::from_millis(POLL_MS as u64);
/// Parser children share the PDF reader's two-GiB ceiling.
pub(crate) const MAX_MEMORY_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Fixed reasons, never the child's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildError {
    Unavailable,
    TimedOut,
    Failed,
    TooLarge,
}

/// Bounds for one supervised subprocess exchange.
pub struct Limits {
    pub time: Duration,
    pub stdout: u64,
    /// None discards diagnostics.
    pub stderr: Option<u64>,
    /// None leaves memory unbounded for non-parser helpers.
    pub memory: Option<u64>,
}

/// Run one request in a supervised process tree.
pub fn run(
    command: Command,
    request: &[u8],
    limits: Limits,
    cancelled: &dyn Fn() -> bool,
) -> Result<Output, ChildError> {
    exchange(command, request, limits, cancelled, true, None)?.output()
}

/// Returns as soon as the output ends with `marker`, which only a complete
/// answer may hold; the child then has 30 seconds to end by itself. The limit
/// includes the marker. Diagnostics are discarded.
#[cfg(unix)]
pub fn run_until_marker(
    command: Command,
    request: &[u8],
    time: Duration,
    stdout: u64,
    marker: &[u8],
) -> Result<Vec<u8>, ChildError> {
    if marker.is_empty() {
        return Err(ChildError::Failed);
    }
    let limits = Limits {
        time,
        stdout,
        stderr: None,
        memory: None,
    };
    match exchange(command, request, limits, &|| false, true, Some(marker))? {
        Reply::Marked(bytes) => Ok(bytes),
        Reply::Exited(_) => Err(ChildError::Failed),
    }
}

enum Reply {
    Exited(Output),
    #[cfg(unix)]
    Marked(Vec<u8>),
}

impl Reply {
    fn output(self) -> Result<Output, ChildError> {
        match self {
            Self::Exited(output) => Ok(output),
            #[cfg(unix)]
            Self::Marked(_) => Err(ChildError::Failed),
        }
    }
}

/// EndNote's fixed, leaf helper joins its adapter's process group so the
/// engine can kill both even when it cancels during an Apple Event. When
/// invoked outside that boundary, the helper gets its own group.
#[cfg(all(target_os = "macos", feature = "endnote"))]
pub(crate) fn run_helper(command: Command, request: &[u8], limits: Limits) -> Result<Output, ChildError> {
    use nix::unistd::{getpgid, getpgrp, getpid, getppid};
    let group = getpgrp();
    let in_adapter_group = group == getpid() || getpgid(Some(getppid())).is_ok_and(|parent| parent != group);
    exchange(command, request, limits, &|| false, !in_adapter_group, None)?.output()
}

fn exchange(
    mut command: Command,
    request: &[u8],
    limits: Limits,
    cancelled: &dyn Fn() -> bool,
    own_group: bool,
    marker: Option<&[u8]>,
) -> Result<Reply, ChildError> {
    // Register before spawn, including the launch window. The executable's
    // signal waiter cannot exit until every registered exchange has reaped.
    #[cfg(unix)]
    let _active = unix::Active::new();
    #[cfg(unix)]
    let cancelled = || unix::terminating() || cancelled();
    let deadline = Instant::now() + limits.time;
    if cancelled() || limits.time.is_zero() {
        return Err(ChildError::TimedOut);
    }
    command.env_clear();
    #[cfg(windows)]
    {
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
    }
    ceiling::Ceiling::prepare(&mut command);
    #[cfg(unix)]
    let guard = {
        crate::pdf::inheritance::restrict(&mut command).map_err(|_| ChildError::Unavailable)?;
        if own_group {
            unix::Guard::start(&mut command).map_err(|_| ChildError::Unavailable)?
        } else {
            None
        }
    };
    let child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if limits.stderr.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .map_err(|_| ChildError::Unavailable)?;
    let tree = Tree::new(child, own_group, limits.memory)?;
    #[cfg(unix)]
    let tree = {
        let mut tree = tree;
        tree.guard = guard;
        tree
    };
    let stop = AtomicBool::new(false);
    let stopped = &stop;
    thread::scope(move |scope| {
        // Drop the tree before the scope joins workers, including if a caller panics.
        let mut tree = tree;
        let result = (|| {
            let input = tree.child.stdin.take().ok_or(ChildError::Unavailable)?;
            let stdout = tree.child.stdout.take().ok_or(ChildError::Unavailable)?;
            let mut input = pipe(input, stopped).map_err(|_| ChildError::Unavailable)?;
            let stdout = pipe(stdout, stopped).map_err(|_| ChildError::Unavailable)?;
            let (send, events) = mpsc::channel();
            worker(scope, &send, "stdin", move || {
                Event::Input(input.write_all(request).map_err(|_| ChildError::Failed))
            })?;
            worker(scope, &send, "stdout", move || {
                Event::Output(match marker {
                    Some(end) => read_marked(stdout, limits.stdout, end),
                    None => read_bounded(stdout, limits.stdout),
                })
            })?;
            if let Some((stderr, limit)) = tree.child.stderr.take().zip(limits.stderr) {
                let stderr = pipe(stderr, stopped).map_err(|_| ChildError::Unavailable)?;
                worker(scope, &send, "stderr", move || {
                    Event::Diagnostics(read_bounded(stderr, limit))
                })?;
            }
            drop(send);

            let mut stdin_done = false;
            let mut stdout = None;
            let mut stderr = limits.stderr.is_none().then(Vec::new);
            let mut status = None;
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if cancelled() || remaining.is_zero() {
                    return Err(ChildError::TimedOut);
                }
                if tree
                    .ceiling
                    .as_ref()
                    .is_some_and(|ceiling| ceiling.exceeded(&tree.child))
                {
                    return Err(ChildError::TooLarge);
                }
                #[cfg(unix)]
                if marker.is_some()
                    && stdin_done
                    && let Some(bytes) = stdout.take()
                {
                    return Ok(Reply::Marked(bytes));
                }
                if status.is_none() && tree.exited()? {
                    status = Some(tree.finish(false)?);
                }
                if stdin_done
                    && let (Some(status), Some(stdout), Some(stderr)) = (status, stdout.as_mut(), stderr.as_mut())
                {
                    return Ok(Reply::Exited(Output {
                        status,
                        stdout: std::mem::take(stdout),
                        stderr: std::mem::take(stderr),
                    }));
                }
                match events.recv_timeout(remaining.min(POLL)) {
                    Ok(Event::Input(result)) => {
                        result?;
                        stdin_done = true;
                    }
                    Ok(Event::Output(result)) => stdout = Some(result?),
                    Ok(Event::Diagnostics(result)) => stderr = Some(result?),
                    Err(RecvTimeoutError::Timeout) => {}
                    // All of the workers have returned. Only the leader is outstanding.
                    Err(RecvTimeoutError::Disconnected) if stdin_done && stdout.is_some() && stderr.is_some() => {
                        thread::sleep(remaining.min(POLL));
                    }
                    Err(RecvTimeoutError::Disconnected) => return Err(ChildError::Failed),
                }
            }
        })();
        stopped.store(true, Ordering::Relaxed);
        if result.is_err() && !tree.reaped {
            let _ = tree.finish(true);
        }
        #[cfg(unix)]
        if matches!(result, Ok(Reply::Marked(_))) && !tree.reaped {
            // Keep the group and its signal registration together until reaped.
            // If spawn fails, dropping the tuple stops the tree before unregistering.
            let pending = (tree, _active);
            let _ = thread::Builder::new().name("ibis-child-reap".into()).spawn(move || {
                let mut pending = pending;
                let until = Instant::now() + Duration::from_secs(30);
                while !unix::terminating() && Instant::now() < until {
                    match pending.0.exited() {
                        Ok(false) => thread::sleep(Duration::from_millis(50)),
                        Ok(true) => {
                            let _ = pending.0.finish(false);
                            break;
                        }
                        Err(_) => break,
                    }
                }
                drop(pending);
            });
        }
        // The stdin/stdout/stderr workers return before the scope exits,
        // including on timeout and overflow.
        result
    })
}

fn worker<'scope>(
    scope: &'scope thread::Scope<'scope, '_>,
    send: &mpsc::Sender<Event>,
    name: &str,
    task: impl FnOnce() -> Event + Send + 'scope,
) -> Result<(), ChildError> {
    let send = send.clone();
    thread::Builder::new()
        .name(format!("ibis-child-{name}"))
        .spawn_scoped(scope, move || {
            let _ = send.send(task());
        })
        .map(|_| ())
        .map_err(|_| ChildError::Unavailable)
}

enum Event {
    Input(Result<(), ChildError>),
    Output(Result<Vec<u8>, ChildError>),
    Diagnostics(Result<Vec<u8>, ChildError>),
}

fn read_marked(stream: impl Read, limit: u64, marker: &[u8]) -> Result<Vec<u8>, ChildError> {
    let mut stream = stream.take(limit.saturating_add(1));
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        let count = match stream.read(&mut buffer) {
            Ok(0) => return Err(ChildError::Failed),
            Ok(n) => n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(ChildError::Failed),
        };
        bytes.extend_from_slice(&buffer[..count]);
        if bytes.len() as u64 > limit {
            return Err(ChildError::TooLarge);
        }
        if bytes.ends_with(marker) {
            bytes.truncate(bytes.len() - marker.len());
            return Ok(bytes);
        }
    }
}

/// Read at most one byte beyond the allowance, returning immediately at the limit
/// violation even if the producer is still writing.
pub(crate) fn read_bounded(stream: impl Read, limit: u64) -> Result<Vec<u8>, ChildError> {
    let mut bytes = Vec::new();
    stream
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ChildError::Failed)?;
    if bytes.len() as u64 > limit {
        return Err(ChildError::TooLarge);
    }
    Ok(bytes)
}

#[cfg(windows)]
fn pipe<T>(stream: T, _stop: &AtomicBool) -> io::Result<T> {
    Ok(stream)
}

struct Tree {
    child: Child,
    reaped: bool,
    #[cfg(unix)]
    own_group: bool,
    #[cfg(unix)]
    guard: Option<unix::Guard>,
    ceiling: Option<ceiling::Ceiling>,
}

impl Tree {
    fn new(child: Child, own_group: bool, memory: Option<u64>) -> Result<Self, ChildError> {
        #[cfg(windows)]
        let _ = own_group;
        let mut tree = Self {
            child,
            reaped: false,
            #[cfg(unix)]
            own_group,
            #[cfg(unix)]
            guard: None,
            ceiling: None,
        };
        tree.ceiling = Some(ceiling::Ceiling::start(&tree.child, memory).map_err(|_| ChildError::Unavailable)?);
        Ok(tree)
    }

    fn exited(&mut self) -> Result<bool, ChildError> {
        #[cfg(unix)]
        let exited = unix::exited(&self.child);
        #[cfg(windows)]
        let exited = self.child.try_wait().map(|status| status.is_some());
        match exited {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(false),
            result => result.map_err(|_| ChildError::Failed),
        }
    }

    fn finish(&mut self, abort: bool) -> Result<std::process::ExitStatus, ChildError> {
        #[cfg(unix)]
        if self.own_group && self.guard.take().is_none() {
            use nix::sys::signal::{Signal, killpg};
            use nix::unistd::Pid;
            if let Ok(id) = i32::try_from(self.child.id()) {
                let _ = killpg(Pid::from_raw(id), Signal::SIGKILL);
            }
        }
        if abort {
            let _ = self.child.kill();
        }
        let status = self.child.wait().map_err(|_| ChildError::Failed)?;
        self.reaped = true;
        let exceeded = self.ceiling.as_ref().is_some_and(ceiling::Ceiling::was_exceeded);
        // Ends the Windows job; elsewhere the ceiling holds nothing to close.
        self.ceiling = None;
        if exceeded {
            Err(ChildError::TooLarge)
        } else {
            Ok(status)
        }
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        if !self.reaped {
            let _ = self.finish(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn marked(script: &str, time: Duration) -> Result<Vec<u8>, ChildError> {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        run_until_marker(command, b"", time, 32, b"#end")
    }

    #[cfg(unix)]
    #[test]
    fn marked_answer_precedes_exit_and_the_child_is_reaped() {
        use nix::errno::Errno;
        use nix::sys::signal::kill;
        use nix::unistd::Pid;

        let start = Instant::now();
        let bytes = marked("printf '%s#end' $$; exec /bin/sleep 3", Duration::from_secs(6)).unwrap();
        assert!(start.elapsed() < Duration::from_secs(2));
        let pid = Pid::from_raw(std::str::from_utf8(&bytes).unwrap().parse().unwrap());
        assert_eq!(kill(pid, None), Ok(()));
        while kill(pid, None) != Err(Errno::ESRCH) {
            assert!(start.elapsed() < Duration::from_secs(6));
            thread::sleep(Duration::from_millis(50));
        }
    }

    #[cfg(unix)]
    #[test]
    fn marked_answer_requires_the_whole_marker_within_bounds_and_time() {
        let time = Duration::from_secs(2);
        assert_eq!(marked("printf '#end'", time).unwrap(), b"");
        assert_eq!(
            marked("printf 'a\n#other\n#e'; printf nd", time).unwrap(),
            b"a\n#other\n"
        );
        for script in ["exit 0", "printf ok", "printf 'ok#en'", "kill -9 $$"] {
            assert_eq!(marked(script, time), Err(ChildError::Failed));
        }
        assert_eq!(marked("printf '%029d#end' 0", time), Err(ChildError::TooLarge));
        assert_eq!(
            marked("exec /bin/sleep 10", Duration::from_millis(100)),
            Err(ChildError::TimedOut)
        );
    }

    #[test]
    #[ignore = "subprocess helper; allocates only when run by the bounded child runner"]
    fn document_memory_child() {
        let mut request = Vec::new();
        std::io::stdin().take(16).read_to_end(&mut request).unwrap();
        if request != b"grow" {
            return;
        }
        let blocks: Vec<_> = (0..16).map(|_| vec![1_u8; 16 * 1024 * 1024]).collect();
        // Longer than nextest lets a test run: only being stopped ends it in time.
        std::thread::sleep(Duration::from_secs(600));
        drop(blocks);
    }

    #[test]
    fn a_document_child_past_the_shared_memory_ceiling_is_stopped() {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "child::tests::document_memory_child", "--ignored", "--quiet"]);
        assert!(matches!(
            run(
                command,
                b"grow",
                Limits {
                    time: Duration::from_secs(120),
                    stdout: 1024,
                    stderr: None,
                    memory: Some(64 * 1024 * 1024),
                },
                &|| false,
            ),
            Err(ChildError::TooLarge)
        ));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "subprocess helper; reports whether the bounded child runner gave it a console window"]
    fn console_window_child() {
        let mut request = Vec::new();
        std::io::stdin().take(16).read_to_end(&mut request).unwrap();
        if request != b"console" {
            return;
        }
        let window = windows::has_console_window();
        print!("console window: {}", if window { "present" } else { "none" });
    }

    /// The engine daemon has no console, so a child given none would open a window.
    #[cfg(windows)]
    #[test]
    fn a_child_never_gets_a_console_window() {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args([
            "--exact",
            "child::tests::console_window_child",
            "--ignored",
            "--nocapture",
        ]);
        let limits = Limits {
            time: Duration::from_secs(20),
            stdout: 4096,
            stderr: None,
            memory: None,
        };
        let output = run(command, b"console", limits, &|| false).unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.contains("console window: none"), "{text}");
    }
}

//! Ordered JSON-RPC execution. The reader can cancel running or queued requests.
#![forbid(unsafe_code)]
use crate::{
    app_libraries,
    rpc::{self, Message, RequestId},
};
use ibis_core::contract::{EngineError, ErrorCode, events::Change};
use ibis_engine::{
    Cancellation, DispatchResult, Engine, LibrarySubscription, LibrarySubscriptionClose, Method,
    citations::SessionId,
    protocol::{self, FrameError},
    request::LibrariesRequest,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, Write},
    sync::{Arc, mpsc},
    thread,
};

type Dispatch = dyn Fn(Method, &Value, &Cancellation) -> Result<DispatchResult, EngineError> + Send + Sync;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Public,
    Reading,
}

impl Access {
    fn message(self, frame: &Value) -> Message<'_> {
        match self {
            Self::Public => rpc::parse_message(frame),
            Self::Reading => rpc::parse_message_for(frame, |name| {
                let method = Method::parse(name).ok()?;
                matches!(
                    method,
                    Method::Search
                        | Method::Outline
                        | Method::FindIn
                        | Method::Read
                        | Method::Quote
                        | Method::ZoteroLink
                )
                .then_some(method)
            }),
        }
    }
}

struct Job {
    id: Option<RequestId>,
    method: Method,
    params: Value,
    cancel: Cancellation,
    dispatch: Arc<Dispatch>,
    revision: u64,
    citation: Option<ibis_engine::citations::ReservedCitation>,
}

/// What a request runs on. A refresh can replace it between requests;
/// accepted work finishes on the engine that accepted it.
struct Target {
    dispatch: Arc<Dispatch>,
    citations: Option<(Engine, SessionId)>,
    /// Why the chosen libraries did not open: methods that read them say so.
    problem: Option<EngineError>,
}

impl Target {
    fn open(engine: Engine, problem: Option<EngineError>) -> Result<(Self, LibrarySubscription), FrameError> {
        let changes = engine.subscribe().map_err(|_| FrameError::Io)?;
        let session = engine.citations().open().map_err(|_| FrameError::Io)?;
        let dispatching = engine.clone();
        Ok((
            Self {
                dispatch: Arc::new(move |method, params, cancel| match problem {
                    Some(problem) if method.reads_app() => Err(problem),
                    _ => dispatching.dispatch(method, params, cancel),
                }),
                citations: Some((engine, session)),
                problem,
            },
            changes,
        ))
    }
    fn close(self) {
        if let Some((engine, session)) = self.citations {
            engine.citations().close(session);
        }
    }
}

/// Whether the executable should use the framed server's interruptible stdin.
pub fn uses_framed_stdio(arguments: &[std::ffi::OsString]) -> bool {
    // Only this command has --stdio. Confirm with the usual parser, since
    // global options may precede the command or take a value of their own.
    arguments.iter().any(|argument| argument == "--stdio")
        && crate::command()
            .try_get_matches_from(arguments)
            .is_ok_and(|parsed| parsed.subcommand_name() == Some("serve"))
}

pub fn serve<R: BufRead, W: Write + Send>(engine: Engine, reader: R, writer: W) -> Result<(), FrameError> {
    serve_refreshing(engine, reader, writer, || None)
}

pub(crate) fn serve_reading(
    engine: Engine,
    reader: impl BufRead,
    mut writer: impl Write + Send,
) -> Result<(), FrameError> {
    let (target, changes) = Target::open(engine, None)?;
    // A read-only stream has one immutable selection. Subscribe before
    // announcing it, so a file change cannot slip through during startup.
    protocol::write_frame(
        &mut writer,
        &library_changed(json!({"revision":1, "condition":"ready"})),
    )?;
    run_with_changes(target, Some(changes), reader, writer, &mut || None, Access::Reading)
}

/// A new engine, and why its libraries did not open if they did not.
pub type Refreshed = Option<(Engine, Option<EngineError>)>;

/// Before each request, `refresh` may hand over a new engine (the app chose
/// other libraries). Later requests run on it and the client hears
/// `ibis/libraryChanged`, as for any other library change.
pub fn serve_refreshing<R: BufRead, W: Write + Send>(
    engine: Engine,
    reader: R,
    writer: W,
    mut refresh: impl FnMut() -> Refreshed,
) -> Result<(), FrameError> {
    let (target, changes) = Target::open(engine, None)?;
    run_with_changes(target, Some(changes), reader, writer, &mut refresh, Access::Public)
}

#[cfg(test)]
fn run<R: BufRead, W: Write + Send>(dispatch: Arc<Dispatch>, reader: R, writer: W) -> Result<(), FrameError> {
    let target = Target {
        dispatch,
        citations: None,
        problem: None,
    };
    run_with_changes(target, None, reader, writer, &mut || None, Access::Public)
}

fn forward<'scope>(
    scope: &'scope thread::Scope<'scope, '_>,
    changes: LibrarySubscription,
    output: mpsc::SyncSender<Value>,
    access: Access,
) -> (LibrarySubscriptionClose, thread::ScopedJoinHandle<'scope, ()>) {
    let close = changes.close_handle();
    let forwarding = scope.spawn(move || {
        // Reading streams start at the opening's revision and never switch
        // selections. Public RPC retains its existing invalidation message.
        let mut revision = 1_u64;
        while changes.recv().is_ok() {
            let params = match access {
                Access::Reading => {
                    revision += 1;
                    json!({"revision": revision})
                }
                Access::Public => json!({}),
            };
            if output.send(library_changed(params)).is_err() {
                break;
            }
        }
    });
    (close, forwarding)
}

pub(crate) fn changed(change: &Change) -> Value {
    json!({"jsonrpc":"2.0","method":"ibis/changed","params":change})
}

pub(crate) fn library_changed(params: Value) -> Value {
    json!({"jsonrpc":"2.0","method":"ibis/libraryChanged","params":params})
}

fn replaces_open(previous: &LibrariesRequest, next: &LibrariesRequest) -> bool {
    matches!(
        (previous, next),
        (LibrariesRequest::OpenZotero { .. }, LibrariesRequest::OpenZotero { .. })
            | (
                LibrariesRequest::OpenZoteroWeb { .. },
                LibrariesRequest::OpenZoteroWeb { .. }
            )
    ) || previous == next
}

fn run_with_changes<R: BufRead, W: Write + Send>(
    mut target: Target,
    changes: Option<LibrarySubscription>,
    mut reader: R,
    writer: W,
    refresh: &mut dyn FnMut() -> Refreshed,
    access: Access,
) -> Result<(), FrameError> {
    thread::scope(|scope| {
        let (output, frames) = mpsc::sync_channel::<Value>(8);
        let writing = scope.spawn(move || {
            let mut writer = writer;
            for message in frames {
                protocol::write_frame(&mut writer, &message)?;
            }
            Ok(())
        });
        let mut listening = None;
        let mut forwarding = vec![];
        if let Some(changes) = changes {
            let (close, thread) = forward(scope, changes, output.clone(), access);
            listening = Some(close);
            forwarding.push(thread);
        }
        let mut retired = vec![];
        let mut revision = 0;
        let (requests, jobs) = mpsc::sync_channel::<Job>(8);
        let (completed, finished) = mpsc::channel::<RequestId>();
        let worker_output = output.clone();
        let working = scope.spawn(ibis_engine::catalogue::carried(move || {
            let mut opened = Vec::<LibrariesRequest>::new();
            let mut replayed = 0;
            for job in jobs {
                let result = ibis_os::sync::attempt(|| {
                    job.cancel.check()?;
                    let explicit = (job.method == Method::Libraries)
                        .then(|| app_libraries::explicit_open(&job.params))
                        .flatten();
                    let replaying = job.revision != replayed && job.method.reads_app();
                    if replaying {
                        // Earlier queued opens have now finished. A replacement
                        // can resolve an explicit choice that has gone missing.
                        for open in opened
                            .iter()
                            .filter(|open| explicit.as_ref().is_none_or(|next| !replaces_open(open, next)))
                        {
                            let params =
                                serde_json::to_value(open).map_err(|_| EngineError::new(ErrorCode::Internal))?;
                            (job.dispatch)(Method::Libraries, &params, &job.cancel)?;
                        }
                    }
                    let result = if let Some(citation) = job.citation {
                        let request: ibis_core::contract::CitationRequest = serde_json::from_value(job.params.clone())
                            .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
                        let prepared = citation.prepare(&request, false)?;
                        DispatchResult::citation(
                            ibis_engine::health::Checked {
                                value: prepared.result().clone(),
                                source_health: prepared.source_health().clone(),
                            },
                            request.items.len(),
                            &request.output,
                        )?
                        .wire()?
                    } else {
                        (job.dispatch)(job.method, &job.params, &job.cancel)?
                    };
                    if replaying {
                        replayed = job.revision;
                    }
                    if let Some(open) = explicit {
                        opened.retain(|previous| !replaces_open(previous, &open));
                        opened.push(open);
                    }
                    job.cancel.check()?;
                    Ok(result)
                })
                .unwrap_or(Err(EngineError::new(ErrorCode::Internal)));
                if let Some(id) = job.id {
                    let mut reply = match result {
                        Ok(result) => rpc::success(&id, result.data),
                        Err(error) => rpc::failure(Some(&id), error),
                    };
                    if ibis_engine::wire::encode(&reply, protocol::MAX_RESPONSE_BYTES).is_err() {
                        reply = rpc::failure(Some(&id), EngineError::new(ErrorCode::ResourceLimit));
                    }
                    // Retire this token before exposing its reply, so ID reuse is fresh.
                    let _ = completed.send(id);
                    if worker_output.send(reply).is_err() {
                        break;
                    }
                }
            }
        }));
        let mut active = HashMap::<RequestId, Cancellation>::new();
        let transport = (|| {
            loop {
                let frame = match protocol::read_frame(&mut reader) {
                    Ok(Some(frame)) => frame,
                    Ok(None) => return Ok(()),
                    Err(error) => {
                        output.send(rpc::parse_error()).map_err(|_| FrameError::Io)?;
                        if error == FrameError::InvalidJson {
                            continue;
                        }
                        return Err(error);
                    }
                };
                for id in finished.try_iter() {
                    active.remove(&id);
                }
                let reply = match access.message(&frame) {
                    Message::Cancel(id) => {
                        if let Some(cancel) = active.get(&id) {
                            cancel.cancel();
                        }
                        None
                    }
                    Message::Ignore => None,
                    Message::Reply(reply) => Some(reply),
                    // The Library sends reads with IDs and cancels them by ID.
                    Message::Request(request) if access == Access::Reading && request.id.is_none() => None,
                    Message::Request(request) => {
                        if let Some((engine, problem)) = refresh() {
                            let (next, changes) = Target::open(engine, problem)?;
                            revision += 1;
                            retired.push(std::mem::replace(&mut target, next));
                            // Closing the old subscription ends its forwarder.
                            let (close, thread) = forward(scope, changes, output.clone(), access);
                            listening = Some(close);
                            forwarding.push(thread);
                            output.send(library_changed(json!({}))).map_err(|_| FrameError::Io)?;
                        }
                        if request.id.as_ref().is_some_and(|id| active.contains_key(id)) {
                            Some(rpc::invalid_request(None))
                        } else {
                            let cancel = Cancellation::default();
                            // Never block the reader on a full queue: it must still read cancels.
                            match requests.try_send(Job {
                                id: request.id.clone(),
                                method: request.method,
                                params: request.params.clone(),
                                dispatch: target.dispatch.clone(),
                                revision,
                                citation: if request.method == Method::Cite && target.problem.is_none() {
                                    target
                                        .citations
                                        .as_ref()
                                        .map(|(engine, session)| engine.citations().reserve(*session, cancel.clone()))
                                        .transpose()
                                        .map_err(|_| FrameError::Io)?
                                } else {
                                    None
                                },
                                cancel: cancel.clone(),
                            }) {
                                Ok(()) => {
                                    if let Some(id) = request.id {
                                        active.insert(id, cancel);
                                    }
                                    None
                                }
                                Err(mpsc::TrySendError::Full(_)) => request.id.as_ref().map(rpc::busy),
                                Err(mpsc::TrySendError::Disconnected(_)) => return Err(FrameError::Io),
                            }
                        }
                    }
                };
                if let Some(reply) = reply {
                    output.send(reply).map_err(|_| FrameError::Io)?;
                }
            }
        })();
        // A closed Library view has no remaining reader. Public stdio clients
        // can instead close input while waiting for the replies they queued.
        if access == Access::Reading {
            for cancel in active.values() {
                cancel.cancel();
            }
        }
        drop(requests);
        let worked = working.join().map_err(|_| FrameError::Io);
        drop(listening);
        for thread in forwarding {
            thread.join().map_err(|_| FrameError::Io)?;
        }
        for target in retired.into_iter().chain([target]) {
            target.close();
        }
        drop(output);
        let result = writing.join().map_err(|_| FrameError::Io)?;
        transport.and(worked).and(result)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{self, BufReader, Cursor, Read},
        time::{Duration, Instant},
    };
    struct Input {
        chunks: mpsc::Receiver<Vec<u8>>,
        current: Cursor<Vec<u8>>,
    }
    impl Read for Input {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            loop {
                let count = self.current.read(bytes)?;
                if count > 0 {
                    return Ok(count);
                }
                match self.chunks.recv() {
                    Ok(chunk) => self.current = Cursor::new(chunk),
                    Err(_) => return Ok(0),
                }
            }
        }
    }
    struct Output {
        frames: mpsc::Sender<Vec<u8>>,
        current: Vec<u8>,
    }
    impl Write for Output {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.current.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            self.frames
                .send(std::mem::take(&mut self.current))
                .map_err(|_| io::Error::other("closed"))
        }
    }
    fn send(input: &mpsc::Sender<Vec<u8>>, message: Value) {
        let mut bytes = vec![];
        protocol::write_frame(&mut bytes, &message).unwrap();
        input.send(bytes).unwrap();
    }
    fn reply(output: &mpsc::Receiver<Vec<u8>>) -> Value {
        let bytes = output.recv_timeout(Duration::from_secs(5)).unwrap();
        protocol::read_frame(&mut Cursor::new(bytes)).unwrap().unwrap()
    }
    #[test]
    fn library_changes_are_native_notifications_without_paths() {
        let engine = Engine::new().unwrap();
        let changes = engine.subscribe().unwrap();
        let (input, chunks) = mpsc::channel();
        let (frames, output) = mpsc::channel();
        let dispatch_engine = engine.clone();
        let server = thread::spawn(move || {
            let target = Target {
                dispatch: Arc::new(move |method, params, cancel| dispatch_engine.dispatch(method, params, cancel)),
                citations: None,
                problem: None,
            };
            run_with_changes(
                target,
                Some(changes),
                BufReader::new(Input {
                    chunks,
                    current: Cursor::new(vec![]),
                }),
                Output {
                    frames,
                    current: vec![],
                },
                &mut || None,
                Access::Public,
            )
        });
        engine
            .publish_library(&ibis_sources::LoadedLibrary::new(
                ibis_core::contract::LibraryId::digest(b"synthetic event"),
                ibis_core::contract::LibraryKind::Snapshot,
                ibis_engine::SourceCapability::SNAPSHOT,
                ibis_core::contract::Snapshot::new(vec![]).unwrap(),
            ))
            .unwrap();
        let bytes = output.recv_timeout(Duration::from_secs(5)).unwrap();
        let message = protocol::read_frame(&mut Cursor::new(bytes)).unwrap().unwrap();
        assert_eq!(message["method"], "ibis/libraryChanged");
        assert_eq!(message["params"], json!({}));
        assert!(message.get("id").is_none());
        let notification = message.to_string();
        assert!(!notification.contains("path"));
        assert!(!notification.contains("synthetic event"));
        drop(input);
        assert!(server.join().unwrap().is_ok());
    }
    #[test]
    fn queued_requests_are_ordered_bounded_and_cancellable() {
        let (input, chunks) = mpsc::channel();
        let (frames, output) = mpsc::channel();
        let (started, ready) = mpsc::channel();
        let dispatch = Arc::new(move |_: Method, params: &Value, cancel: &Cancellation| {
            started.send(params["position"].clone()).unwrap();
            if params["position"] == 0 {
                let began = Instant::now();
                while !cancel.is_cancelled() {
                    assert!(began.elapsed() < Duration::from_secs(5));
                    thread::yield_now();
                }
                cancel.check()?;
            }
            Ok(DispatchResult {
                data: params["position"].clone(),
                exit_code: ibis_core::contract::ExitCode::Ok,
                text: None,
                source_findings: false,
            })
        });
        let server = thread::spawn(move || {
            run(
                dispatch,
                BufReader::new(Input {
                    chunks,
                    current: Cursor::new(vec![]),
                }),
                Output {
                    frames,
                    current: vec![],
                },
            )
        });
        send(
            &input,
            json!({"jsonrpc":"2.0","id":0,"method":"search","params":{"position":0}}),
        );
        assert_eq!(ready.recv_timeout(Duration::from_secs(5)).unwrap(), 0);
        for id in 1..=8 {
            send(
                &input,
                json!({"jsonrpc":"2.0","id":id,"method":"search","params":{"position":id}}),
            );
        }
        send(&input, json!({"jsonrpc":"2.0","id":9,"method":"libraries"}));
        assert_eq!(reply(&output)["error"]["message"], "Server busy");
        send(&input, json!({"jsonrpc":"2.0","id":1,"method":"libraries"}));
        assert_eq!(reply(&output)["error"]["code"], -32600);
        for id in [1, 0] {
            send(
                &input,
                json!({"jsonrpc":"2.0","method":"$/cancelRequest","params":{"id":id}}),
            );
        }
        for id in 0..=8 {
            let response = reply(&output);
            assert_eq!(response["id"], id);
            if id <= 1 {
                assert_eq!(response["error"]["data"]["code"], "cancelled");
            } else {
                assert_eq!(response["result"], id);
                assert_eq!(ready.recv_timeout(Duration::from_secs(5)).unwrap(), id);
            }
        }
        // A cancelled queued ID and a refused ID can both be reused.
        for id in [1, 9] {
            send(
                &input,
                json!({"jsonrpc":"2.0","id":id,"method":"search","params":{"position":id}}),
            );
            assert_eq!(reply(&output)["result"], id);
        }
        drop(input);
        assert!(server.join().unwrap().is_ok());
    }
    #[test]
    fn worker_panics_are_fixed_errors_and_later_requests_complete() {
        const CHILD: &str = "IBIS_RPC_PANIC_CHILD";
        if std::env::var_os(CHILD).is_none() {
            for close_stderr in [false, true] {
                let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "server::tests::worker_panics_are_fixed_errors_and_later_requests_complete",
                        "--nocapture",
                    ])
                    .env(CHILD, "1")
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn()
                    .unwrap();
                if close_stderr {
                    drop(child.stderr.take());
                }
                let began = Instant::now();
                while child.try_wait().unwrap().is_none() {
                    if began.elapsed() > Duration::from_secs(10) {
                        let _ = child.kill();
                        let _ = child.wait();
                        panic!("panic-guard subprocess timed out");
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                let output = child.wait_with_output().unwrap();
                assert!(output.status.success());
                if !close_stderr {
                    assert_eq!(
                        String::from_utf8_lossy(&output.stderr),
                        "Ibis worker panic: synthetic worker failure\n"
                    );
                }
                assert!(!String::from_utf8_lossy(&output.stdout).contains("synthetic worker failure"));
            }
            return;
        }

        let dispatch = Arc::new(|_: Method, params: &Value, _: &Cancellation| {
            assert!(params["panic"] != true, "synthetic worker failure");
            Ok(DispatchResult {
                data: json!([]),
                exit_code: ibis_core::contract::ExitCode::Ok,
                text: None,
                source_findings: false,
            })
        });
        let mut input = vec![];
        for message in [
            json!({"jsonrpc":"2.0","id":1,"method":"search","params":{"panic":true}}),
            json!({"jsonrpc":"2.0","id":2,"method":"libraries"}),
        ] {
            protocol::write_frame(&mut input, &message).unwrap();
        }
        let mut output = vec![];
        run(dispatch, Cursor::new(input), &mut output).unwrap();
        let mut reader = Cursor::new(output);
        let failed = protocol::read_frame(&mut reader).unwrap().unwrap();
        assert_eq!(failed["id"], 1);
        assert_eq!(failed["error"]["code"], -32603);
        assert_eq!(failed["error"]["data"]["code"], "internal");
        assert!(!failed.to_string().contains("synthetic worker failure"));
        let next = protocol::read_frame(&mut reader).unwrap().unwrap();
        assert_eq!(next["id"], 2);
        assert_eq!(next["result"], json!([]));
        assert_eq!(protocol::read_frame(&mut reader).unwrap(), None);
    }
}

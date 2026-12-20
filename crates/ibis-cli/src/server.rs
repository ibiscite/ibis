//! Ordered JSON-RPC execution. The reader can cancel running or queued requests.
#![forbid(unsafe_code)]
use crate::{
    app_libraries,
    rpc::{self, Message, RequestId},
};
use ibis_core::contract::{EngineError, ErrorCode, events::Change};
use ibis_engine::{
    Cancellation, DispatchResult, Engine, Method, ShellMethod,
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
    fn message(self, frame: &Value) -> Message<'_, Option<Method>> {
        rpc::parse_message_for(frame, |name| {
            if name == ShellMethod::ChangesSubscribe.as_str() {
                return Some(None);
            }
            let method = Method::parse(name).ok()?;
            (self == Self::Public
                || matches!(
                    method,
                    Method::Search
                        | Method::Outline
                        | Method::FindIn
                        | Method::Read
                        | Method::Quote
                        | Method::ZoteroLink
                ))
            .then_some(Some(method))
        })
    }
}

enum Output {
    Reply(Value),
    Subscribe(RequestId),
    Selection(Arc<Target>),
    Wake,
}

struct Job {
    id: Option<RequestId>,
    method: Option<Method>,
    params: Value,
    cancel: Cancellation,
    target: Arc<Target>,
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
    fn open(engine: Engine, problem: Option<EngineError>) -> Result<Self, FrameError> {
        let session = engine.citations().open().map_err(|_| FrameError::Io)?;
        let dispatching = engine.clone();
        Ok(Self {
            dispatch: Arc::new(move |method, params, cancel| match problem {
                Some(problem) if method.reads_app() => Err(problem),
                _ => dispatching.dispatch(method, params, cancel),
            }),
            citations: Some((engine, session)),
            problem,
        })
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        if let Some((engine, session)) = &self.citations {
            engine.citations().close(*session);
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

pub(crate) fn serve_reading(engine: Engine, reader: impl BufRead, writer: impl Write + Send) -> Result<(), FrameError> {
    run_with_changes(
        Target::open(engine, None)?,
        reader,
        writer,
        &mut || None,
        Access::Reading,
    )
}

/// A new engine, and why its libraries did not open if they did not.
pub type Refreshed = Option<(Engine, Option<EngineError>)>;

/// Before each request, `refresh` may hand over a new engine (the app chose
/// other libraries). Later requests run on it and the client hears
/// the new selection on its change subscription.
pub fn serve_refreshing<R: BufRead, W: Write + Send>(
    engine: Engine,
    reader: R,
    writer: W,
    mut refresh: impl FnMut() -> Refreshed,
) -> Result<(), FrameError> {
    run_with_changes(
        Target::open(engine, None)?,
        reader,
        writer,
        &mut refresh,
        Access::Public,
    )
}

#[cfg(test)]
fn run<R: BufRead, W: Write + Send>(dispatch: Arc<Dispatch>, reader: R, writer: W) -> Result<(), FrameError> {
    let target = Target {
        dispatch,
        citations: None,
        problem: None,
    };
    run_with_changes(target, reader, writer, &mut || None, Access::Public)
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
    target: Target,
    mut reader: R,
    writer: W,
    refresh: &mut dyn FnMut() -> Refreshed,
    access: Access,
) -> Result<(), FrameError> {
    thread::scope(|scope| {
        let (send, frames) = mpsc::sync_channel(8);
        let output = Arc::new(send);
        let wake = Arc::downgrade(&output);
        let mut target = Arc::new(target);
        let mut selection = target.clone();
        let writing = scope.spawn(move || {
            let listen = |target: &Target| {
                let wake = wake.clone();
                let (engine, _) = target.citations.as_ref().ok_or(FrameError::Io)?;
                engine
                    .subscribe(move || {
                        if let Some(send) = wake.upgrade() {
                            let _ = send.try_send(Output::Wake);
                        }
                    })
                    .map_err(|_| FrameError::Io)
            };
            let mut changes = None;
            let mut writer = writer;
            let mut subscribed = false;
            let mut revision = 1_u64;
            if access == Access::Reading {
                changes = Some(listen(&selection)?);
                protocol::write_frame(
                    &mut writer,
                    &library_changed(json!({"revision":revision,"condition":"ready"})),
                )?;
            }
            for message in frames {
                match message {
                    Output::Reply(reply) => protocol::write_frame(&mut writer, &reply)?,
                    Output::Subscribe(id) => {
                        if changes.is_none() {
                            changes = Some(listen(&selection)?);
                        }
                        let snapshot = changes.as_ref().ok_or(FrameError::Io)?.snapshot();
                        protocol::write_frame(&mut writer, &rpc::success(&id, json!(snapshot)))?;
                        subscribed = true;
                    }
                    Output::Selection(next) => {
                        selection = next;
                        if subscribed {
                            let next = listen(&selection)?;
                            for change in next.snapshot().changes {
                                protocol::write_frame(&mut writer, &changed(&change))?;
                            }
                            changes = Some(next);
                        }
                    }
                    Output::Wake => {}
                }
                // A full output queue also wakes this writer. Checking after
                // each frame keeps publishers independent of a stalled pipe.
                if let Some(changes) = &changes {
                    for change in changes.drain() {
                        let notice = if subscribed {
                            changed(&change)
                        } else {
                            revision += 1;
                            library_changed(json!({"revision":revision}))
                        };
                        protocol::write_frame(&mut writer, &notice)?;
                    }
                }
            }
            Ok(())
        });
        let mut revision = 0;
        let (requests, jobs) = mpsc::sync_channel::<Job>(8);
        let (completed, finished) = mpsc::channel::<RequestId>();
        let worker_output = output.clone();
        let working = scope.spawn(ibis_engine::catalogue::carried(move || {
            let mut opened = Vec::<LibrariesRequest>::new();
            let mut replayed = 0;
            let mut selected = 0;
            for job in jobs {
                // Change sources at the same boundary as the ordered jobs.
                // The reader may already be several selections ahead.
                if selected != job.revision {
                    selected = job.revision;
                    if worker_output.send(Output::Selection(job.target.clone())).is_err() {
                        break;
                    }
                }
                let Some(method) = job.method else {
                    let Some(id) = job.id else { continue };
                    let reply = match job.cancel.check() {
                        Err(error) => Output::Reply(rpc::failure(Some(&id), error)),
                        Ok(()) if job.params.is_null() || job.params == json!({}) => Output::Subscribe(id.clone()),
                        Ok(()) => Output::Reply(rpc::failure(Some(&id), ErrorCode::BadInput.into())),
                    };
                    let _ = completed.send(id);
                    if worker_output.send(reply).is_err() {
                        break;
                    }
                    continue;
                };
                let result = ibis_os::sync::attempt(|| {
                    job.cancel.check()?;
                    let explicit = (method == Method::Libraries)
                        .then(|| app_libraries::explicit_open(&job.params))
                        .flatten();
                    let replaying = job.revision != replayed && method.reads_app();
                    if replaying {
                        // Earlier queued opens have now finished. A replacement
                        // can resolve an explicit choice that has gone missing.
                        for open in opened
                            .iter()
                            .filter(|open| explicit.as_ref().is_none_or(|next| !replaces_open(open, next)))
                        {
                            let params =
                                serde_json::to_value(open).map_err(|_| EngineError::new(ErrorCode::Internal))?;
                            (job.target.dispatch)(Method::Libraries, &params, &job.cancel)?;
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
                        (job.target.dispatch)(method, &job.params, &job.cancel)?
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
                    if worker_output.send(Output::Reply(reply)).is_err() {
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
                        output
                            .send(Output::Reply(rpc::parse_error()))
                            .map_err(|_| FrameError::Io)?;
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
                            target = Arc::new(Target::open(engine, problem)?);
                            revision += 1;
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
                                target: target.clone(),
                                revision,
                                citation: if request.method == Some(Method::Cite) && target.problem.is_none() {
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
                    output.send(Output::Reply(reply)).map_err(|_| FrameError::Io)?;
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
        let (input, chunks) = mpsc::channel();
        let (frames, output) = mpsc::channel();
        let dispatch_engine = engine.clone();
        let server = thread::spawn(move || {
            serve(
                dispatch_engine,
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
            json!({"jsonrpc":"2.0","method":"changes/subscribe","id":1,"params":{"session":"foreign"}}),
        );
        assert_eq!(reply(&output)["error"]["code"], -32602);
        send(&input, json!({"jsonrpc":"2.0","method":"changes/subscribe","id":2}));
        let snapshot = reply(&output)["result"].clone();
        assert!(snapshot["session"].is_null());
        engine
            .publish_library(&ibis_sources::LoadedLibrary::new(
                ibis_core::contract::LibraryId::digest(b"synthetic event"),
                ibis_core::contract::LibraryKind::Snapshot,
                ibis_engine::SourceCapability::SNAPSHOT,
                ibis_core::contract::Snapshot::new(vec![]).unwrap(),
            ))
            .unwrap();
        assert_eq!(
            reply(&output),
            json!({
                "jsonrpc":"2.0","method":"ibis/changed",
                "params":{"epoch":snapshot["epoch"], "sequence":2, "session":null, "revision":2,
                    "event":{"kind":"library","libraries":1,"objects":0}}
            })
        );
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

//! Only the initial RPC owns the picker turn. Wait for its scoped terminal
//! event off the queue, including events already buffered by the pipe reader.
use crate::engine::{Completion, Process, Stream};
use futures_util::future::{Either, select};
use gtk::{gio, glib};
use ibis_core::contract::preview::PreviewReply as Reply;
use ibis_engine::{ShellRow, preview::contract::*, shell_methods};
use serde_json::Value;
use std::{
    cell::Cell,
    future::Future,
    io,
    pin::Pin,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::sync::broadcast;

pub type Result = io::Result<(Reply, broadcast::Receiver<Completion>)>;
type Turn = Pin<Box<dyn Future<Output = Result>>>;
type Transport = dyn Fn(&'static str, Value) -> Turn;
#[derive(Default)]
struct Connection {
    stream: Arc<tokio::sync::Mutex<Option<(Process, Stream)>>>,
    generation: AtomicU64,
}

impl Connection {
    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    async fn turn(self: Arc<Self>, generation: u64, method: &'static str, params: Value) -> Result {
        // Keep selection and clear requests in the order GTK sent them.
        let mut stream = self.stream.clone().lock_owned().await;
        if self.generation() != generation {
            return Err(failed());
        }
        gio::spawn_blocking(move || {
            if stream.is_none() {
                *stream = Some(Process::start_picker()?);
            }
            let (_, pipe) = stream.as_mut().ok_or_else(failed)?;
            let reply = pipe.preview_turn(method, params);
            if reply.as_ref().is_err_and(|e| e.kind() != io::ErrorKind::InvalidInput) {
                self.generation.fetch_add(1, Ordering::Release);
                stream.take();
            }
            reply
        })
        .await
        .map_err(|_| failed())?
    }
}

thread_local! {
    static STANDALONE: Arc<Connection> = Arc::default();
}

#[derive(Clone)]
pub struct Client {
    pub picker: Option<u64>,
    retry_open: bool,
    send_turn: Rc<Transport>,
    current: Rc<dyn Fn() -> bool>,
}

// An addition is already committed to the picker, even if the reader has moved on.
fn added(reply: &Reply) -> Option<PreviewNext> {
    match reply {
        Reply::Effect {
            value: PreviewEffect::Added { next, .. },
            ..
        } => Some(*next),
        _ => None,
    }
}

impl Client {
    pub fn new(
        picker: Option<u64>,
        current: impl Fn() -> bool + 'static,
        f: impl Fn(&'static str, Value) -> Turn + 'static,
    ) -> Self {
        Self {
            picker,
            retry_open: false,
            send_turn: Rc::new(f),
            current: Rc::new(current),
        }
    }

    pub fn standalone() -> Self {
        let connection = STANDALONE.with(Arc::clone);
        let generation = Rc::new(Cell::new(connection.generation()));
        let bound = generation.clone();
        let live = connection.clone();
        let mut client = Self::new(
            None,
            move || bound.get() == live.generation(),
            move |method, params| {
                if method == shell_methods::PreviewOpen::METHOD.as_str() {
                    generation.set(connection.generation());
                }
                Box::pin(connection.clone().turn(generation.get(), method, params))
            },
        );
        client.retry_open = true;
        client
    }

    /// Quote handles and all subsequent Reader turns belong to the subscription
    /// that offered them. A Reader must never keep that subscription alive.
    pub fn desktop(stream: &Arc<tokio::sync::Mutex<Stream>>) -> Self {
        let live = Arc::downgrade(stream);
        let pipe = live.clone();
        Self::new(
            None,
            move || live.upgrade().is_some(),
            move |method, params| {
                let pipe = pipe.clone();
                Box::pin(async move {
                    let mut stream = pipe.upgrade().ok_or_else(failed)?.lock_owned().await;
                    gio::spawn_blocking(move || stream.preview_turn(method, params))
                        .await
                        .map_err(|_| failed())?
                })
            },
        )
    }

    pub fn current(&self) -> bool {
        (self.current)()
    }

    async fn send<M: ShellRow<Result = Reply>>(&self, params: &M::Params) -> Result {
        if M::METHOD != shell_methods::PreviewOpen::METHOD && !self.current() {
            return Err(failed());
        }
        let answer = (self.send_turn)(M::METHOD.as_str(), serde_json::to_value(params)?).await?;
        self.current().then_some(answer).ok_or_else(failed)
    }

    pub(crate) async fn request<M: ShellRow<Result = Reply>>(
        &self,
        params: &M::Params,
        current: impl Fn() -> bool,
    ) -> io::Result<Reply> {
        self.request_until::<M>(params, current, std::future::pending::<()>())
            .await
    }

    pub(crate) async fn request_until<M: ShellRow<Result = Reply>>(
        &self,
        params: &M::Params,
        current: impl Fn() -> bool,
        cancel: impl Future,
    ) -> io::Result<Reply> {
        if !current() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let first = self.send::<M>(params).await;
        // A dead standalone pipe was discarded by the transport. Only a fresh open
        // makes sense on a new connection: document ids belong to the old one.
        let (reply, mut completions) = if self.retry_open
            && M::METHOD == shell_methods::PreviewOpen::METHOD
            && first.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::BrokenPipe)
            && current()
        {
            self.send::<M>(params).await?
        } else {
            first?
        };
        let Reply::Started { job, wait_seconds } = reply else {
            return (added(&reply).is_some() || current())
                .then_some(reply)
                .ok_or_else(|| io::ErrorKind::Interrupted.into());
        };
        let terminal = glib::future_with_timeout(Duration::from_secs(wait_seconds.unwrap_or(20)), async {
            loop {
                let (id, reply) = completions
                    .recv()
                    .await
                    .map_err(|_| failed())?
                    .ok_or(io::ErrorKind::InvalidData)?;
                if id == job {
                    return Ok(Arc::unwrap_or_clone(reply));
                }
            }
        });
        // Get the job id even if the page changed while the initial turn was pending.
        let terminal = match select(std::pin::pin!(cancel), std::pin::pin!(terminal)).await {
            Either::Left(_) => Err(io::ErrorKind::Interrupted.into()),
            Either::Right((result, _)) => result.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into())),
        };
        if !self.current() {
            return Err(failed());
        }
        if terminal.as_ref().is_ok_and(|reply| added(reply).is_some()) {
            return terminal;
        }
        if terminal.is_err() || !current() {
            let _ = self
                .send::<shell_methods::PreviewCancel>(&PreviewJobRequest { job })
                .await;
            return Err(terminal.err().unwrap_or_else(|| io::ErrorKind::Interrupted.into()));
        }
        match terminal? {
            Reply::Cancelled {} => Err(io::ErrorKind::Interrupted.into()),
            Reply::Started { .. } => Err(io::ErrorKind::InvalidData.into()),
            reply => Ok(reply),
        }
    }

    /// Deliver the picker notification before discarding stale reader effects.
    pub async fn reader_action(
        &self,
        params: &PreviewActRequest,
        current: impl Fn() -> bool,
        picker_updated: &dyn Fn(PreviewNext),
    ) -> io::Result<Reply> {
        let reply = self.request_preview_act(params, &current).await?;
        if let Some(next) = added(&reply) {
            picker_updated(next);
            if !current() {
                return Err(io::ErrorKind::Interrupted.into());
            }
        }
        Ok(reply)
    }

    pub async fn act(
        &self,
        params: PreviewActRequest,
        current: impl Fn() -> bool,
    ) -> std::result::Result<ibis_core::contract::preview::PreviewEffect, String> {
        match self.request_preview_act(&params, current).await {
            Ok(Reply::Effect { value, .. }) => Ok(value),
            Ok(Reply::Failure { message, .. }) => Err(message),
            _ => Err(crate::word("picker-native-request-failed")),
        }
    }

    pub async fn close(&self, doc: u64) {
        let _ = self
            .send::<shell_methods::PreviewClose>(&PreviewDocRequest { doc })
            .await;
    }

    pub async fn texture_bytes(
        &self,
        doc: u64,
        page: u32,
        scale: u32,
        clip: Option<ibis_engine::preview::PixelRect>,
        prefetch: bool,
        current: impl Fn() -> bool,
    ) -> io::Result<(ibis_engine::preview::PixelRect, Vec<u8>)> {
        let Reply::Tile { value: tile } = self
            .request_preview_tile(
                &PreviewTileRequest {
                    doc,
                    page,
                    scale,
                    clip,
                    prefetch: Some(prefetch),
                },
                &current,
            )
            .await?
        else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        let actual = ibis_engine::preview::PixelRect {
            x: tile.x,
            y: tile.y,
            width: tile.width,
            height: tile.height,
        };
        let bytes = if !current() {
            Err(io::ErrorKind::Interrupted.into())
        } else if let Some(expected) = actual.byte_len().filter(|_| clip.is_none_or(|wanted| wanted == actual)) {
            gio::spawn_blocking(move || {
                use std::io::Read;
                let mut bytes = Vec::with_capacity(expected);
                std::fs::File::open(tile.path)?
                    .take(expected as u64 + 1)
                    .read_to_end(&mut bytes)?;
                if bytes.len() != expected {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                Ok(bytes)
            })
            .await
            .map_err(|_| failed())
            .and_then(|result| result)
        } else {
            Err(io::ErrorKind::InvalidData.into())
        };
        let _ = self
            .send::<shell_methods::PreviewRelease>(&PreviewReleaseRequest { doc, lease: tile.lease })
            .await;
        if !current() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if !self.current() {
            return Err(failed());
        }
        Ok((actual, bytes?))
    }
}

pub fn item_target(
    item: &ibis_core::contract::ItemRef,
    attachment: Option<ibis_core::contract::Fingerprint>,
) -> PreviewTargetRequest {
    PreviewTargetRequest::Item {
        item: ibis_engine::request::ItemSelector::Id(item.clone()),
        attachment,
    }
}

fn failed() -> io::Error {
    io::ErrorKind::BrokenPipe.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn reused_document_numbers_do_not_reach_a_new_connection() {
        let client = Client::standalone();
        let old = client.clone();
        assert!(client.current());
        STANDALONE.with(|connection| connection.generation.fetch_add(1, Ordering::Release));
        assert!(!old.current());
        assert!(Client::standalone().current());
    }

    #[test]
    fn committed_additions_refresh_the_picker_once_even_if_the_reader_moved_on() {
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| {
                context.block_on(async {
                    let added = || PreviewEffect::Added {
                        next: PreviewNext::Deliver,
                        notice: None,
                    };
                    for buffered in [false, true] {
                        let copy = PreviewEffect::Copy {
                            text: "Old passage".into(),
                            html: None,
                            rtf: None,
                            notice: None,
                        };
                        for (action, value, stale, expected) in [
                            (PreviewAction::Cite, added(), false, 1),
                            (PreviewAction::Resume, added(), true, 1),
                            (PreviewAction::CopyWithCitation, copy, true, 0),
                            (
                                PreviewAction::Cite,
                                PreviewEffect::Page {
                                    problem: "Old page".into(),
                                },
                                true,
                                0,
                            ),
                            (
                                PreviewAction::Share,
                                PreviewEffect::File {
                                    path: "Old".into(),
                                    name: "File".into(),
                                },
                                true,
                                0,
                            ),
                        ] {
                            let current = Rc::new(Cell::new(true));
                            let live = current.clone();
                            let client = Client::new(
                                Some(1),
                                || true,
                                move |method, _| {
                                    let (tx, rx) = broadcast::channel(1);
                                    if method == "preview/cancel" {
                                        assert_eq!(expected, 0);
                                        return Box::pin(async move { Ok((Reply::Empty {}, rx)) });
                                    }
                                    assert_eq!(method, "preview/act");
                                    live.set(!stale);
                                    let mut reply = Reply::Effect {
                                        value: value.clone(),
                                        relabeled: Vec::new(),
                                        selected: None,
                                        menu: None,
                                    };
                                    if buffered {
                                        assert!(tx.send(Some((1, Arc::new(reply)))).is_ok());
                                        reply = Reply::Started {
                                            job: 1,
                                            wait_seconds: None,
                                        };
                                    }
                                    Box::pin(async move { Ok((reply, rx)) })
                                },
                            );
                            let updates = Cell::new(0);
                            let request = PreviewActRequest::new(1, action);
                            let result = client
                                .reader_action(&request, || current.get(), &|_| updates.set(updates.get() + 1))
                                .await;
                            assert_eq!(updates.get(), expected);
                            assert_eq!(
                                result.err().map(|e| e.kind()),
                                stale.then_some(io::ErrorKind::Interrupted)
                            );
                        }
                    }
                })
            })
            .unwrap();
    }

    #[test]
    fn restart_drops_immediate_and_buffered_answers_and_never_sends_cleanup() {
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| {
                context.block_on(async {
                    for buffered in [false, true] {
                        let live = Rc::new(Cell::new(true));
                        let check = live.clone();
                        let restart = live.clone();
                        let (events, _) = broadcast::channel(1);
                        let sender = events.clone();
                        let client = Client::new(
                            None,
                            move || check.get(),
                            move |method, _| {
                                assert_eq!(method, "preview/act");
                                assert!(live.get());
                                let reply = if buffered {
                                    Reply::Started {
                                        job: 1,
                                        wait_seconds: None,
                                    }
                                } else {
                                    live.set(false);
                                    Reply::Empty {}
                                };
                                let recv = sender.subscribe();
                                Box::pin(async move { Ok((reply, recv)) })
                            },
                        );
                        let request = PreviewActRequest::new(1, PreviewAction::Share);
                        let mut answer = std::pin::pin!(client.request_preview_act(&request, || true));
                        if buffered {
                            assert!(futures_util::poll!(&mut answer).is_pending());
                            restart.set(false);
                            assert!(events.send(Some((1, Arc::new(Reply::Empty {})))).is_ok());
                        }
                        assert!(answer.await.is_err());
                        client.close(1).await;
                        assert!(client.request_preview_act(&request, || true).await.is_err());
                    }
                })
            })
            .unwrap();
    }

    #[test]
    fn only_a_standalone_connection_retries_open_after_disconnect() {
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let mut client = Client::new(
            None,
            || true,
            move |_, _| {
                count.set(count.get() + 1);
                Box::pin(async { Err(failed()) })
            },
        );
        glib::MainContext::new().block_on(async {
            let mut open = PreviewOpenRequest {
                target: PreviewTargetRequest::Quote { offer: "live".into() },
                library_file: None,
                printed: None,
                words: None,
                peek: None,
                handoff: None,
            };
            assert!(client.request_preview_open(&open, || true).await.is_err());
            assert_eq!(calls.replace(0), 1);
            client.retry_open = true;
            open.target = PreviewTargetRequest::File {
                path: "tides.pdf".into(),
            };
            assert!(client.request_preview_open(&open, || true).await.is_err());
            assert_eq!(calls.get(), 2);
            assert!(
                client
                    .request_preview_page(&PreviewPageRequest { doc: 1, page: 1 }, || true)
                    .await
                    .is_err()
            );
            assert_eq!(calls.get(), 3);
        });
    }

    #[test]
    fn a_page_change_cancels_recognition_without_a_completion() {
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| {
                context.block_on(async {
                    let cancelled = Rc::new(Cell::new(false));
                    let sent = cancelled.clone();
                    let (events, _) = broadcast::channel(1);
                    let client = Client::new(
                        None,
                        || true,
                        move |method, params| {
                            let reply = if method == "preview/cancel" {
                                assert_eq!(params, serde_json::json!({"job":7}));
                                sent.set(true);
                                Reply::Empty {}
                            } else {
                                assert_eq!(method, "preview/act");
                                Reply::Started {
                                    job: 7,
                                    wait_seconds: None,
                                }
                            };
                            let recv = events.subscribe();
                            Box::pin(async move { Ok((reply, recv)) })
                        },
                    );
                    let (generation, mut changes) = tokio::sync::watch::channel(0);
                    let params = PreviewActRequest::new(3, PreviewAction::ReadPage);
                    let mut request = std::pin::pin!(client.request_until::<shell_methods::PreviewAct>(
                        &params,
                        || *generation.borrow() == 0,
                        changes.changed(),
                    ));
                    assert!(futures_util::poll!(&mut request).is_pending());
                    generation.send_modify(|turn| *turn += 1);
                    let result = futures_util::poll!(&mut request);
                    assert!(matches!(result, std::task::Poll::Ready(Err(e)) if e.kind() == io::ErrorKind::Interrupted));
                    assert!(cancelled.get());
                })
            })
            .unwrap();
    }

    #[test]
    fn early_changes_are_scoped_and_superseded_jobs_are_cancelled() {
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| {
                context.block_on(async {
                    for (frame, stale, expected) in [
                        (Some(Reply::Empty {}), false, None),
                        (None, false, Some(io::ErrorKind::InvalidData)),
                        (Some(Reply::Cancelled {}), false, Some(io::ErrorKind::Interrupted)),
                        (Some(Reply::Empty {}), true, Some(io::ErrorKind::Interrupted)),
                    ] {
                        let cancelled = Rc::new(Cell::new(false));
                        let sent = cancelled.clone();
                        let client = Client::new(
                            None,
                            || true,
                            move |method, params| {
                                let (send, recv) = broadcast::channel(4);
                                let reply = if method == "preview/cancel" {
                                    assert_eq!(params, serde_json::json!({"job":7}));
                                    sent.set(true);
                                    Reply::Empty {}
                                } else {
                                    assert_eq!(method, "preview/page");
                                    assert_eq!(params, serde_json::json!({"doc":3,"page":2}));
                                    assert!(send.send(Some((6, Arc::new(Reply::Cancelled {})))).is_ok());
                                    assert!(send.send(frame.clone().map(|reply| (7, Arc::new(reply)))).is_ok());
                                    Reply::Started {
                                        job: 7,
                                        wait_seconds: None,
                                    }
                                };
                                Box::pin(async move { Ok((reply, recv)) })
                            },
                        );
                        let started = Cell::new(false);
                        let result = client
                            .request_preview_page(&PreviewPageRequest { doc: 3, page: 2 }, || {
                                !started.replace(true) || !stale
                            })
                            .await;
                        assert_eq!(result.err().map(|e| e.kind()), expected);
                        assert_eq!(cancelled.get(), stale || expected == Some(io::ErrorKind::InvalidData));
                    }
                })
            })
            .unwrap();
    }
}

//! Only the initial RPC owns the picker turn. Wait for its scoped terminal
//! event off the queue, including events already buffered by the pipe reader.
use crate::engine::{Completion, Process, Stream};
use crate::saves::Save;
use futures_util::future::{Either, select};
use gtk::{gio, glib};
use ibis_core::contract::preview::PreviewReply as Reply;
use ibis_engine::{ShellRow, preview::contract::*, shell_methods};
use serde_json::Value;
use std::{cell::RefCell, future::Future, io, pin::Pin, rc::Rc, sync::Arc, time::Duration};
use tokio::sync::broadcast;

pub type Result = io::Result<(Reply, broadcast::Receiver<Completion>)>;
type Turn = Pin<Box<dyn Future<Output = Result>>>;
type Transport = dyn Fn(&'static str, Value) -> Turn;
// Every handle stays bound to the subscription that issued it. A reader
// surviving its engine must open the PDF again before it has a new handle.
thread_local! {
    static STANDALONE: RefCell<Option<(Process, Arc<tokio::sync::Mutex<Stream>>)>> = const { RefCell::new(None) };
}

#[derive(Clone)]
pub struct Client {
    pub picker: Option<u64>,
    pub session: Option<u64>,
    send_turn: Rc<Transport>,
    current: Rc<dyn Fn() -> bool>,
}

impl Client {
    pub fn new(
        picker: Option<u64>,
        current: impl Fn() -> bool + 'static,
        f: impl Fn(&'static str, Value) -> Turn + 'static,
    ) -> Self {
        Self {
            picker,
            session: picker,
            send_turn: Rc::new(f),
            current: Rc::new(current),
        }
    }

    pub fn standalone() -> Self {
        STANDALONE.with_borrow_mut(|slot| {
            if slot.as_ref().is_none_or(|(process, _)| process.lost()) {
                let Ok((process, stream)) = Process::start_picker() else {
                    return Self::new(None, || false, |_, _| Box::pin(async { Err(failed()) }));
                };
                let id = process.id();
                let lost = process.when_lost();
                glib::spawn_future_local(async move {
                    if lost.await.is_ok() {
                        crate::preview_window::resume(id, Client::standalone);
                    }
                });
                *slot = Some((process, Arc::new(tokio::sync::Mutex::new(stream))));
            }
            let (process, stream) = slot.as_ref().unwrap();
            let mut client = Self::desktop(stream);
            client.session = Some(process.id());
            client.current = process.live();
            client
        })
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
        if !self.current() {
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
        use ibis_engine::ShellMethod::{PreviewAct, PreviewLink};
        // Only these two change something. Their answer can come long after the request.
        let save = matches!(M::METHOD, PreviewAct | PreviewLink).then(Save::begin);
        let answer = self.answer::<M>(params, current, cancel).await;
        if let Some(save) = save {
            save.end(&answer);
        }
        answer
    }

    async fn answer<M: ShellRow<Result = Reply>>(
        &self,
        params: &M::Params,
        current: impl Fn() -> bool,
        cancel: impl Future,
    ) -> io::Result<Reply> {
        if !current() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let (reply, mut completions) = self.send::<M>(params).await?;
        let Reply::Started { job, wait_seconds } = reply else {
            return current()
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

    pub async fn screen(&self, doc: u64, input: PreviewInput, current: impl Fn() -> bool) -> io::Result<PreviewScreen> {
        match self
            .request_preview_place(&PreviewPlaceRequest { doc, input }, current)
            .await?
        {
            Reply::Screen { value } if value.doc == doc => Ok(*value),
            Reply::Cancelled {} => Err(io::ErrorKind::Interrupted.into()),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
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
        glib::MainContext::new()
            .with_thread_default(|| {
                let client = Client::standalone();
                let old = client.clone();
                assert!(client.current());
                STANDALONE.with_borrow_mut(Option::take);
                assert!(!old.current());
                assert!(Client::standalone().current());
            })
            .unwrap();
    }

    #[test]
    fn only_current_actions_reach_the_window_or_picker() {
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
                            (PreviewAction::Resume, added(), true, 0),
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
                            let result = client.request_preview_act(&request, || current.get()).await;
                            if matches!(
                                result,
                                Ok(Reply::Effect {
                                    value: PreviewEffect::Added { .. },
                                    ..
                                })
                            ) {
                                updates.set(updates.get() + 1);
                            }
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
    fn a_request_never_replays_itself_after_disconnect() {
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let client = Client::new(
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
            open.target = PreviewTargetRequest::File {
                path: "tides.pdf".into(),
            };
            assert!(client.request_preview_open(&open, || true).await.is_err());
            assert_eq!(calls.get(), 1);
            assert!(
                client
                    .request_preview_page(&PreviewPageRequest { doc: 1, page: 1 }, || true)
                    .await
                    .is_err()
            );
            assert_eq!(calls.get(), 2);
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

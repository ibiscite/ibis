//! Only the initial RPC owns the picker turn. Wait for its scoped terminal
//! event off the queue, including events already buffered by the pipe reader.
use crate::engine::{Completion, Process, Stream};
use futures_util::future::{Either, select};
use gtk::{gio, glib};
use ibis_core::contract::preview::PreviewReply as Reply;
use ibis_engine::{ShellRow, preview::contract::*, shell_methods};
use serde_json::Value;
use std::{
    future::Future,
    io,
    pin::Pin,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::broadcast;

pub type Result = io::Result<(Reply, broadcast::Receiver<Completion>)>;
type Turn = Pin<Box<dyn Future<Output = Result>>>;
type Transport = dyn Fn(&'static str, Value) -> Turn;
type Connection = Arc<Mutex<Option<(Process, Stream)>>>;

thread_local! {
    static STANDALONE: Connection = Arc::default();
}

#[derive(Clone)]
pub struct Client {
    pub picker: Option<u64>,
    send_turn: Rc<Transport>,
}

impl Client {
    pub fn new(picker: Option<u64>, f: impl Fn(&'static str, Value) -> Turn + 'static) -> Self {
        Self {
            picker,
            send_turn: Rc::new(f),
        }
    }

    pub fn standalone() -> Self {
        Self::new(None, move |method, params| {
            let connection = STANDALONE.with(Arc::clone);
            Box::pin(async move {
                gio::spawn_blocking(move || {
                    let mut connection = connection.lock().map_err(|_| failed())?;
                    if connection.is_none() {
                        *connection = Some(Process::start_picker()?);
                    }
                    let (_, stream) = connection.as_mut().ok_or_else(failed)?;
                    let reply = stream.preview_turn(method, params);
                    // Any other fault closed the connection: the next question starts a new one.
                    if reply
                        .as_ref()
                        .is_err_and(|error| error.kind() != io::ErrorKind::InvalidInput)
                    {
                        connection.take();
                    }
                    reply
                })
                .await
                .map_err(|_| failed())?
            })
        })
    }

    async fn send<M: ShellRow<Result = Reply>>(&self, params: &M::Params) -> Result {
        (self.send_turn)(M::METHOD.as_str(), serde_json::to_value(params)?).await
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
        let (reply, mut completions) = if self.picker.is_none()
            && M::METHOD == shell_methods::PreviewOpen::METHOD
            && first.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::BrokenPipe)
            && current()
        {
            self.send::<M>(params).await?
        } else {
            first?
        };
        let Reply::Started { job, wait_seconds } = reply else {
            return Ok(reply);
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
        Ok((actual, bytes?))
    }
}

pub fn item_target(item: &ibis_core::contract::ItemRef) -> PreviewTargetRequest {
    PreviewTargetRequest::Item {
        item: ibis_engine::request::ItemSelector::Id(item.clone()),
        attachment: None,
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
    fn a_dead_standalone_connection_retries_open_only_once() {
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let client = Client::new(None, move |_, _| {
            count.set(count.get() + 1);
            Box::pin(async { Err(failed()) })
        });
        glib::MainContext::new().block_on(async {
            let open = PreviewOpenRequest {
                target: PreviewTargetRequest::File {
                    path: "tides.pdf".into(),
                },
                library_file: None,
                printed: None,
                words: None,
                peek: None,
                handoff: None,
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
                    let client = Client::new(None, move |method, params| {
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
                    });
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
                        let client = Client::new(None, move |method, params| {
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
                        });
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

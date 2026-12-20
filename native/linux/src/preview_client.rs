//! Only the initial RPC owns the picker turn. Wait for its scoped terminal
//! event off the queue, including events already buffered by the pipe reader.
use crate::engine::{Completion, Process, Stream};
use gtk::{gio, glib};
use ibis_core::contract::preview::PreviewReply as Reply;
use serde_json::{Value, json};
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
pub struct Client(Rc<Transport>);

impl Client {
    pub fn new(f: impl Fn(&'static str, Value) -> Turn + 'static) -> Self {
        Self(Rc::new(f))
    }

    pub fn standalone() -> Self {
        Self::new(move |method, params| {
            let connection = STANDALONE.with(Arc::clone);
            Box::pin(async move {
                gio::spawn_blocking(move || {
                    let mut connection = connection.lock().map_err(|_| failed())?;
                    if connection.is_none() {
                        *connection = Some(Process::start_picker()?);
                    }
                    let (_, stream) = connection.as_mut().ok_or_else(failed)?;
                    stream.preview_turn(method, params)
                })
                .await
                .map_err(|_| failed())?
            })
        })
    }

    pub async fn request(&self, method: &'static str, params: Value, current: impl Fn() -> bool) -> io::Result<Reply> {
        if !current() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let (reply, mut completions) = (self.0)(method, params).await?;
        let Reply::Started { job } = reply else {
            return Ok(reply);
        };
        let terminal = glib::future_with_timeout(Duration::from_secs(20), async {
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
        })
        .await
        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
        if terminal.is_err() || !current() {
            let _ = (self.0)("preview/cancel", json!({"job":job})).await;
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
        params: Value,
        current: impl Fn() -> bool,
    ) -> io::Result<ibis_core::contract::preview::PreviewEffect> {
        match self.request("preview/act", params, current).await? {
            Reply::Effect { value } => Ok(value),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    pub async fn close(&self, doc: u64) {
        let _ = (self.0)("preview/close", json!({ "doc": doc })).await;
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
            .request(
                "preview/tile",
                json!({ "doc": doc, "page": page, "scale": scale, "clip": clip, "prefetch": prefetch }),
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
        let _ = (self.0)("preview/release", json!({ "doc": doc, "lease": tile.lease })).await;
        if !current() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok((actual, bytes?))
    }
}

pub fn item_target(item: &ibis_core::contract::ItemRef) -> Value {
    json!({ "kind": "item", "item": { "by": "id", "value": item } })
}

fn failed() -> io::Error {
    io::ErrorKind::BrokenPipe.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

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
                        let client = Client::new(move |method, params| {
                            let (send, recv) = broadcast::channel(4);
                            let reply = if method == "preview/cancel" {
                                assert_eq!(params, json!({"job":7}));
                                sent.set(true);
                                Reply::Empty {}
                            } else {
                                assert!(send.send(Some((6, Arc::new(Reply::Cancelled {})))).is_ok());
                                assert!(send.send(frame.clone().map(|reply| (7, Arc::new(reply)))).is_ok());
                                Reply::Started { job: 7 }
                            };
                            Box::pin(async move { Ok((reply, recv)) })
                        });
                        let started = Cell::new(false);
                        let result = client
                            .request("preview/open", json!({}), || !started.replace(true) || !stale)
                            .await;
                        assert_eq!(result.err().map(|e| e.kind()), expected);
                        assert_eq!(cancelled.get(), stale || expected == Some(io::ErrorKind::InvalidData));
                    }
                })
            })
            .unwrap();
    }
}

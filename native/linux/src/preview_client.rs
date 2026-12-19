//! Native-only preview turns. Polls give the originating picker connection
//! back between turns so its keys and delivery can continue to run.
use crate::engine::{Process, Stream};
use gtk::{gio, glib};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    future::Future,
    io,
    pin::Pin,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

pub type Result = io::Result<Value>;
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
                        *connection = Some(Process::start()?);
                    }
                    let (_, stream) = connection.as_mut().ok_or_else(failed)?;
                    stream.preview_turn(method, params)
                })
                .await
                .map_err(|_| failed())?
            })
        })
    }

    pub async fn request<T: DeserializeOwned>(
        &self,
        method: &'static str,
        params: Value,
        current: impl Fn() -> bool,
    ) -> io::Result<T> {
        if !current() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut reply = (self.0)(method, params).await?;
        while let Some(job) = reply["pending"].as_u64() {
            glib::timeout_future(Duration::from_millis(20)).await;
            if !current() {
                let _ = (self.0)("preview/cancel", json!({ "job": job })).await;
                return Err(io::ErrorKind::Interrupted.into());
            }
            reply = (self.0)("preview/poll", json!({ "job": job })).await?;
        }
        serde_json::from_value(reply).map_err(io::Error::other)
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
        #[derive(serde::Deserialize)]
        struct Tile {
            path: std::path::PathBuf,
            lease: u64,
            x: u32,
            y: u32,
            width: u32,
            height: u32,
        }
        let tile: Tile = self
            .request(
                "preview/tile",
                json!({ "doc": doc, "page": page, "scale": scale, "clip": clip, "prefetch": prefetch }),
                &current,
            )
            .await?;
        let bytes = if current() {
            gio::spawn_blocking(move || std::fs::read(tile.path))
                .await
                .map_err(|_| failed())
                .and_then(|result| result)
        } else {
            Err(io::ErrorKind::Interrupted.into())
        };
        let _ = (self.0)("preview/release", json!({ "doc": doc, "lease": tile.lease })).await;
        let clip = ibis_engine::preview::PixelRect {
            x: tile.x,
            y: tile.y,
            width: tile.width,
            height: tile.height,
        };
        Ok((clip, bytes?))
    }
}

pub fn item_target(item: &ibis_core::contract::ItemRef) -> Value {
    json!({ "kind": "item", "item": { "by": "id", "value": item } })
}

fn failed() -> io::Error {
    io::ErrorKind::BrokenPipe.into()
}

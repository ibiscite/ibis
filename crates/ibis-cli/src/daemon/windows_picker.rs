//! Temporary stdio envelope for PickerEngine.cs. No engine or fallback here.
use super::picker::Pipes;
use ibis_link::transport::{MAX_CONNECTIONS, WRITE_TIMEOUT, decode};
use ibis_link::{Frame, Kind, Link, protocol};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, BufReader};
use std::sync::{Arc, mpsc};
use std::time::Instant;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Packet {
    channel: std::num::NonZeroU64,
    frame: Option<Value>,
}

fn connect(channel: Option<u64>, output: Pipes) -> io::Result<Arc<Link>> {
    let link = Arc::new(ibis_link::open(Kind::Pane)?);
    let weak = Arc::downgrade(&link);
    link.on_frame(move |event| {
        let message = match event {
            Frame::Reply(bytes) | Frame::Change(bytes) => {
                let Ok(frame) = serde_json::from_slice::<Value>(bytes) else {
                    return;
                };
                match channel {
                    Some(channel) => json!({"channel":channel, "frame":frame}),
                    None => frame,
                }
            }
            Frame::Closed if channel.is_some() => json!({"channel":channel}),
            Frame::Closed => return,
        };
        if output.send(&message, Instant::now() + WRITE_TIMEOUT).is_err()
            && let Some(link) = weak.upgrade()
        {
            link.cancel();
        }
    })?;
    Ok(link)
}

pub fn picker_daemon(app: bool) -> io::Result<()> {
    let mut input = BufReader::new(io::stdin());
    let output = Pipes::writer(io::stdout());
    if !app {
        let link = connect(None, output)?;
        while let Some(frame) = protocol::read_frame(&mut input).map_err(super::frame_error)? {
            link.send(&serde_json::to_vec(&frame)?)?;
        }
        return Ok(());
    }
    let mut channels = BTreeMap::new();
    while let Some(packet) = decode::<Packet>(protocol::read_frame(&mut input))? {
        let id = packet.channel.get();
        let Some(frame) = packet.frame else {
            if let Some((link, _)) = channels.remove(&id) {
                let link: Arc<Link> = link;
                link.cancel();
            }
            continue;
        };
        if channels.len() >= MAX_CONNECTIONS && !channels.contains_key(&id) {
            output.send(&json!({"channel":id}), Instant::now() + WRITE_TIMEOUT)?;
            continue;
        }
        if let std::collections::btree_map::Entry::Vacant(entry) = channels.entry(id) {
            let Ok(link) = connect(Some(id), output.clone()) else {
                output.send(&json!({"channel":id}), Instant::now() + WRITE_TIMEOUT)?;
                continue;
            };
            let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(8);
            entry.insert((link.clone(), tx));
            std::thread::Builder::new().spawn(move || {
                for bytes in rx {
                    if link.send(&bytes).is_err() {
                        break;
                    }
                }
                link.close();
            })?;
        }
        let (link, tx) = &channels[&id];
        if tx.try_send(serde_json::to_vec(&frame)?).is_err() {
            link.cancel();
        }
    }
    for (link, _) in channels.into_values() {
        link.cancel();
    }
    Ok(())
}

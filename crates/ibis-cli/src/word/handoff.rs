//! The desktop picker is the only producer, over the app's private pipe.
//! A pane can claim one offer, then ask to write once formatting is done.
//! Until the app confirms focus at that point a timeout is safe to paste.
use super::{BufRead, Instant, Mutex, Value, Write, json, protocol};
use ibis_core::contract::picker::PickerWordCitation;
use ibis_engine::ShellMethod;
use std::sync::mpsc::{self, Sender};

#[derive(Default)]
pub(super) struct Handoff(Mutex<Option<Offer>>);

struct Offer {
    id: u64,
    citation: Option<PickerWordCitation>,
    events: Sender<Event>,
}

enum Event {
    Taken,
    Ready(Sender<bool>),
    Finished { written: bool },
}

impl Handoff {
    pub(super) fn serve(&self, input: &mut impl BufRead, output: &mut impl Write) -> Result<(), protocol::FrameError> {
        for id in 1.. {
            let Some(frame) = protocol::read_frame(input)? else {
                break;
            };
            let citation = serde_json::from_value(frame).map_err(|_| protocol::FrameError::InvalidJson)?;
            let until = Instant::now() + ShellMethod::DeliveryReceipt.deadline().duration();
            let left = || until.saturating_duration_since(Instant::now());
            let (events, replies) = mpsc::channel();
            *self.lock() = Some(Offer {
                id,
                citation: Some(citation),
                events,
            });
            let mut outcome = "refused";
            if let Ok(Event::Taken) = replies.recv_timeout(ShellMethod::Deliver.deadline().duration().min(left()))
                && let Ok(Event::Ready(permit)) = replies.recv_timeout(left())
            {
                protocol::write_frame(output, &json!("ready"))?;
                if protocol::read_frame(input)? == Some(Value::Bool(true)) && permit.send(true).is_ok() {
                    // Even a lost reply may mean a field was written. Never paste twice.
                    outcome = match replies.recv_timeout(left()) {
                        Ok(Event::Finished { written: true }) => "written",
                        _ => "unconfirmed",
                    };
                }
            }
            *self.lock() = None;
            protocol::write_frame(output, &json!(outcome))?;
        }
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Offer>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn call(&self, params: &Value) -> Value {
        let mut pending = self.lock();
        let Some(offer) = pending.as_mut() else {
            return Value::Null;
        };
        let action = params["action"].as_str();
        if action == Some("poll") && offer.citation.is_some() {
            return json!(offer.id);
        }
        if params["id"].as_u64() != Some(offer.id) {
            return Value::Null;
        }
        match action {
            Some("take") if let Some(citation) = offer.citation.take() => {
                let _ = offer.events.send(Event::Taken);
                json!(citation)
            }
            Some("ready") if offer.citation.is_none() => {
                let (send, receive) = mpsc::channel();
                let _ = offer.events.send(Event::Ready(send));
                drop(pending);
                Value::Bool(
                    receive
                        .recv_timeout(ShellMethod::Deliver.deadline().duration())
                        .unwrap_or(false),
                )
            }
            Some("finish") if offer.citation.is_none() => {
                let _ = offer.events.send(Event::Finished {
                    written: params["outcome"] == "written",
                });
                Value::Null
            }
            _ => Value::Null,
        }
    }
}

//! Pure picker session driver. Feed events in order and execute the returned
//! actions in order. The transport owns authentication, framing and deadlines.
//! It must check the peer and delivery fence before performing a native write.

use std::collections::VecDeque;

use ibis_core::contract::ItemRef;
use ibis_core::contract::picker::{
    DeliveryId, PickerActionId, PickerDeliverRequest, PickerDeliverResult, PickerIntent, PickerOpenRequest,
    PickerOpenResult, PickerState,
};

/// Correlates a completion with the action that caused it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token(u64);

/// Input from the shell. The shell supplies the query and highlight it actually
/// displayed at Return, and a fresh delivery ID for each press.
pub enum Input {
    Open(PickerOpenRequest),
    Intent(PickerIntent),
    Return {
        query: String,
        seen: Option<ItemRef>,
        delivery: DeliveryId,
        paste: bool,
    },
    Close,
    Retry,
}

pub enum View {
    Opened(Box<PickerOpenResult>),
    State(Box<PickerState>),
    RequestFailed,
    Disconnected,
    DeliveryFinished { copied: bool },
}

/// Translate wire completions and native effects into local events. Echo the
/// token from the action that started the operation. Disconnected uses the
/// connection token, even if a request or delivery is in flight.
pub enum Event {
    Input(Input),
    Connected(Token),
    Handshaken(Token),
    Disconnected(Token),
    Opened(Token, Box<PickerOpenResult>),
    State(Token, Box<PickerState>),
    Rejected(Token),
    Granted(Token, PickerDeliverResult),
    Written(Token, bool),
    /// The acknowledgement frame was sent. The daemon sends no reply to it.
    Acknowledged(Token),
}

pub enum Action {
    Connect(Token),
    Handshake(Token),
    Disconnect(Token),
    Open(Token, PickerOpenRequest),
    Act(Token, PickerIntent),
    Deliver(Token, PickerDeliverRequest),
    /// Perform the native clipboard write and any granted paste before reporting Written.
    Write(Token, PickerDeliverResult),
    Acknowledge(Token, bool),
    View(View),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Connecting,
    Handshaking,
    Opening(Token),
    Acting(Token),
    Delivering(Token),
    Writing(Token),
    Acknowledging(Token, bool),
}

struct Return {
    query: String,
    seen: Option<ItemRef>,
    delivery: DeliveryId,
    paste: bool,
}

#[derive(Default)]
pub struct Session {
    serial: u64,
    link: Option<Token>,
    phase: Option<Phase>,
    opening: Option<PickerOpenRequest>,
    queue: VecDeque<PickerIntent>,
    pending_return: Option<Return>,
    latest: Option<Snapshot>,
    recovering: bool,
    after_write: Option<Input>,
}

struct Snapshot {
    revision: u64,
    query: String,
    highlight: Option<ItemRef>,
    decided: bool,
    copy: bool,
    deliver: bool,
    preview: Option<(String, String)>,
}

impl From<&PickerState> for Snapshot {
    fn from(state: &PickerState) -> Self {
        let enabled = |id| {
            state
                .screen
                .actions
                .iter()
                .any(|action| action.id == id && action.enabled)
        };
        Self {
            revision: state.revision,
            query: state.query.clone(),
            highlight: state.highlight.clone(),
            decided: state.citation_decided,
            copy: enabled(PickerActionId::Copy),
            deliver: enabled(PickerActionId::Deliver),
            preview: state
                .preview
                .as_ref()
                .map(|p| (p.ticket.clone(), p.content_hash.clone())),
        }
    }
}

impl Session {
    pub fn advance(&mut self, event: Event) -> Vec<Action> {
        let mut actions = Vec::new();
        match event {
            Event::Input(input) => self.input(input, &mut actions),
            Event::Connected(link) if self.link == Some(link) && self.phase == Some(Phase::Connecting) => {
                self.phase = Some(Phase::Handshaking);
                actions.push(Action::Handshake(link));
            }
            Event::Handshaken(link) if self.link == Some(link) && self.phase == Some(Phase::Handshaking) => {
                if let Some(request) = &mut self.opening {
                    let open = PickerOpenRequest {
                        app: request.app.clone(),
                        file: request.file.clone(),
                        identity: request.identity.clone(),
                        site: request.site.clone(),
                        language: request.language,
                        reload: request.reload,
                        resume: request.resume,
                    };
                    request.resume = true;
                    request.reload = false;
                    let token = self.token();
                    self.phase = Some(Phase::Opening(token));
                    actions.push(Action::Open(token, open));
                }
            }
            Event::Disconnected(link) if self.link == Some(link) => {
                if let Some(Phase::Acknowledging(_, copied)) = self.phase {
                    actions.push(Action::View(View::DeliveryFinished { copied }));
                }
                self.reset(&mut actions);
                actions.push(Action::View(View::Disconnected));
                if let Some(input) = self.after_write.take() {
                    self.input(input, &mut actions);
                } else if !self.recovering {
                    self.resume(&mut actions);
                }
            }
            Event::Opened(token, reply) if self.phase == Some(Phase::Opening(token)) => {
                self.recovering = false;
                self.latest = Some(Snapshot::from(&reply.state));
                self.phase = Some(Phase::Idle);
                actions.push(Action::View(View::Opened(reply)));
            }
            Event::State(token, reply) if self.phase == Some(Phase::Acting(token)) => {
                self.phase = Some(Phase::Idle);
                if self.latest.as_ref().is_none_or(|state| reply.revision > state.revision) {
                    self.latest = Some(Snapshot::from(reply.as_ref()));
                    if self.queue.is_empty() {
                        actions.push(Action::View(View::State(reply)));
                    }
                } else {
                    self.pending_return = None;
                    if let Some(state) = &mut self.latest {
                        state.preview = None;
                    }
                }
            }
            Event::Rejected(token) => self.rejected(token, &mut actions),
            Event::Granted(token, grant) if self.phase == Some(Phase::Delivering(token)) => {
                self.phase = Some(Phase::Writing(token));
                actions.push(Action::Write(token, grant));
            }
            Event::Written(token, copied) if self.phase == Some(Phase::Writing(token)) => {
                self.phase = Some(Phase::Acknowledging(token, copied));
                actions.push(Action::Acknowledge(token, copied));
            }
            Event::Acknowledged(token) => {
                if let Some(Phase::Acknowledging(active, copied)) = self.phase
                    && token == active
                {
                    self.phase = Some(Phase::Idle);
                    actions.push(Action::View(View::DeliveryFinished { copied }));
                    if let Some(input) = self.after_write.take() {
                        self.input(input, &mut actions);
                    } else {
                        self.refresh_after_delivery(copied);
                    }
                }
            }
            _ => {}
        }
        self.pump(&mut actions);
        actions
    }

    fn input(&mut self, input: Input, actions: &mut Vec<Action>) {
        match input {
            Input::Open(_) | Input::Close
                if matches!(self.phase, Some(Phase::Writing(_) | Phase::Acknowledging(..))) =>
            {
                self.after_write = Some(input);
            }
            Input::Open(request) => {
                self.reset(actions);
                self.opening = Some(request);
                self.recovering = false;
                self.connect(actions);
            }
            Input::Close => {
                self.reset(actions);
                self.opening = None;
            }
            Input::Retry if self.link.is_none() => self.resume(actions),
            Input::Intent(intent) if self.accepting_input() => {
                if !matches!(
                    intent,
                    PickerIntent::NoticeFeedback { .. }
                        | PickerIntent::NoticeContext { .. }
                        | PickerIntent::Presentation { .. }
                ) {
                    self.pending_return = None;
                }
                if self.queue.back().is_some_and(|previous| replaces(&intent, previous)) {
                    self.queue.pop_back();
                }
                self.queue.push_back(intent);
            }
            Input::Return {
                query,
                seen,
                delivery,
                paste,
            } if self.accepting_input() => {
                self.pending_return = Some(Return {
                    query,
                    seen,
                    delivery,
                    paste,
                });
            }
            _ => {}
        }
    }

    fn accepting_input(&self) -> bool {
        !self.recovering
            && matches!(
                self.phase,
                Some(Phase::Connecting | Phase::Handshaking | Phase::Opening(_) | Phase::Acting(_) | Phase::Idle)
            )
    }

    fn rejected(&mut self, token: Token, actions: &mut Vec<Action>) {
        match self.phase {
            Some(Phase::Opening(active)) if active == token => self.reset(actions),
            Some(Phase::Acting(active)) if active == token => {
                self.phase = Some(Phase::Idle);
                if let Some(state) = &mut self.latest {
                    state.preview = None;
                }
                self.pending_return = None;
            }
            Some(Phase::Delivering(active)) if active == token => {
                self.phase = Some(Phase::Idle);
                self.refresh_after_delivery(false);
            }
            _ => return,
        }
        actions.push(Action::View(View::RequestFailed));
    }

    fn refresh_after_delivery(&mut self, copied: bool) {
        if let Some(state) = &self.latest {
            // A successful acknowledgement clears the engine's query. After a
            // failure, rerun the same search to obtain a fresh preview ticket.
            // Typing preserves a still-present highlight and its chosen status.
            let query = if copied { String::new() } else { state.query.clone() };
            self.queue.push_back(PickerIntent::Type { query });
        }
    }

    fn pump(&mut self, actions: &mut Vec<Action>) {
        if self.phase != Some(Phase::Idle) {
            return;
        }
        if let Some(intent) = self.queue.pop_front() {
            let token = self.token();
            self.phase = Some(Phase::Acting(token));
            actions.push(Action::Act(token, intent));
            return;
        }
        let Some(press) = self.pending_return.take() else {
            return;
        };
        let Some(state) = self.latest.as_mut() else { return };
        if state.query != press.query
            || (!state.decided && (press.seen.is_none() || press.seen != state.highlight))
            || !(if press.paste { state.deliver } else { state.copy })
        {
            return;
        }
        if let Some((ticket, content_hash)) = state.preview.take() {
            let token = self.token();
            self.phase = Some(Phase::Delivering(token));
            actions.push(Action::Deliver(
                token,
                PickerDeliverRequest {
                    ticket,
                    content_hash,
                    paste: press.paste,
                    delivery: press.delivery,
                },
            ));
        }
    }

    fn reset(&mut self, actions: &mut Vec<Action>) {
        if let Some(link) = self.link.take() {
            actions.push(Action::Disconnect(link));
        }
        self.phase = None;
        self.queue.clear();
        self.pending_return = None;
        self.latest = None;
    }

    fn resume(&mut self, actions: &mut Vec<Action>) {
        if self.opening.is_some() {
            self.recovering = true;
            self.connect(actions);
        }
    }

    fn connect(&mut self, actions: &mut Vec<Action>) {
        let link = self.token();
        self.link = Some(link);
        self.phase = Some(Phase::Connecting);
        actions.push(Action::Connect(link));
    }

    fn token(&mut self) -> Token {
        self.serial += 1;
        Token(self.serial)
    }
}

fn replaces(intent: &PickerIntent, previous: &PickerIntent) -> bool {
    use PickerIntent::{Details, NoticeContext, Presentation, Type};
    match (intent, previous) {
        (Type { .. }, Type { .. })
        | (NoticeContext { .. }, NoticeContext { .. })
        | (Presentation { .. }, Presentation { .. }) => true,
        (Details { item, .. }, Details { item: previous, .. }) => item == previous,
        _ => false,
    }
}

#[cfg(test)]
mod tests;

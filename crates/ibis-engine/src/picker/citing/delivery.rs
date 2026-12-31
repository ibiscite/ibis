//! Where the citation goes, and what became of it.
use super::draft::Edit;
use super::view::{Offer, Work};
use super::{Out, Press, Session, Shown};
use crate::picker::delivery;
use ibis_core::contract::Language;
use ibis_core::contract::picker::{DeliveryAction, DeliveryIntent, DeliveryPlan, PickerStatus};
use ibis_core::destination::{AppId, CopyReason};

/// The app the picker opened over, and what may be done there.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::picker) struct Front {
    pub app: Option<AppId>,
    pub label: Option<String>,
    /// Why Ibis may not paste there.
    pub refusal: Option<CopyReason>,
    /// The system can paste text there now.
    pub pastes: bool,
    /// Citations in Word and Writer stay editable.
    pub fields: bool,
    pub correcting: bool,
    pub pane: bool,
    /// Writer's add-on puts it in, without a paste.
    pub writer: bool,
    /// An editor asked for the citation.
    pub editor: bool,
    pub form: ibis_core::contract::CitationForm,
    /// The format remembered for this place.
    pub format: Option<String>,
    pub locale: Option<String>,
}

/// What reaches the document. An offer names all of it, so a citation that turns out plain
/// or loses its page is shown before it goes anywhere.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::picker) struct Arrives {
    pub format: String,
    pub app: Option<String>,
    pub action: DeliveryAction,
    pub reason: Option<CopyReason>,
    /// It stays editable there.
    pub live: bool,
    pub left_out: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::picker) enum Way {
    /// What the main button says.
    Main,
    Copy,
    Bibliography,
}

/// One citation on its way out. The app asks for it by its ticket.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::picker) struct Order {
    pub id: u64,
    pub placeholder: Option<String>,
    pub ticket: String,
    pub content_hash: String,
    pub intent: DeliveryIntent,
    pub action: DeliveryAction,
    pub live: bool,
    pub shares: bool,
}

#[derive(Default)]
pub(in crate::picker) enum Delivery {
    #[default]
    Idle,
    /// Nothing was written. It is said once.
    Failed(PickerStatus),
    Out(Sent),
    /// It may be in the document. It is not sent again by itself.
    Unknown(Sent),
}

#[derive(Clone)]
pub(in crate::picker) struct Sent {
    opening: u64,
    id: u64,
    /// The references that went, which a success takes out. Others were added since.
    added: Vec<u64>,
    typing: u64,
    pub(super) way: Way,
    pub(super) offer: Offer,
}

pub(in crate::picker) enum Outcome {
    Arrived,
    NotWritten(PickerStatus),
    Unknown,
}

impl Sent {
    pub(super) fn matches(&self, s: &Shown) -> bool {
        if self.offer.works.is_empty() {
            return self.typing == s.typing;
        }
        s.offer.as_ref().is_some_and(|o| {
            o.excerpt == self.offer.excerpt
                && o.works == self.offer.works
                && o.front == self.offer.front
                && o.style == self.offer.style
                && o.keep_order == self.offer.keep_order
        })
    }
}

impl Front {
    pub fn plan(&self, language: Language, editable: bool, shares: bool) -> (DeliveryPlan, bool) {
        if self.editor {
            return (delivery::editor_plan(language), false);
        }
        let plan = |reason, copy| delivery::plan(language, crate::SYSTEM, self.label.clone(), reason, copy, shares);
        if self.pane {
            let mut insertion = plan(None, true);
            insertion.action = DeliveryAction::SendToEditor;
            return (insertion, self.fields && editable && !shares);
        }
        let inserts = self.writer || self.app.as_ref().is_some_and(ibis_core::destination::takes_word_fields);
        if inserts && self.fields && editable && !shares && delivery::only_keys_refused(self.app.as_ref(), self.refusal)
        {
            return (plan(None, false), true);
        }
        let plan = plan(self.refusal.filter(|_| !shares), !self.pastes);
        let live = editable && delivery::word_paste(&plan, self.app.as_ref(), self.fields);
        (plan, live)
    }
}

impl Session {
    pub(in crate::picker) fn still_offered(&self, order: &Order) -> bool {
        let Delivery::Out(sent) = &self.delivery else {
            return false;
        };
        sent.id == order.id
            && match &order.placeholder {
                Some(mark) => {
                    sent.typing == self.person.field.number()
                        && sent.offer.front == self.known.front
                        && self.placeholder().as_ref() == Some(mark)
                }
                None => self.delivery_offer().as_ref() == Some(&sent.offer),
            }
    }

    // A single literal search that Word can read back. Library filters are private.
    pub(super) fn placeholder(&self) -> Option<String> {
        let query = self.person.field.text().trim();
        let rows = self.known.rows_now(&self.person)?;
        (self.desktop()
            && self.refused.is_none()
            && self.correction.is_none()
            && self.lookup.is_none()
            && self.review.is_none()
            && rows.entry.is_none()
            && self.person.draft.is_empty()
            && self.citation().is_empty()
            && self.excerpt.is_none()
            && !query.is_empty()
            && !query.contains(['[', ']', ';'])
            && !query.contains(char::is_control)
            && ibis_core::search::query::filter_tokens(query).next().is_none())
        .then(|| format!("[cite: {query}]"))
    }

    pub(super) fn send_placeholder(&mut self, mark: String, front: Front, out: &mut Vec<Out>) {
        if self.sent().is_some() || self.known.front != front || self.placeholder().as_ref() != Some(&mark) {
            return;
        }
        let (plan, _) = front.plan(self.language, false, false);
        self.last_order += 1;
        let id = self.last_order;
        self.delivery = Delivery::Out(Sent {
            id,
            opening: self.opening,
            typing: self.person.field.number(),
            added: vec![],
            way: Way::Main,
            offer: Offer {
                front,
                works: vec![],
                excerpt: None,
                style: None,
                keep_order: false,
                arrives: None,
            },
        });
        out.push(Out::Deliver(Order {
            id,
            ticket: format!("placeholder-{id}"),
            content_hash: ibis_core::contract::Fingerprint::of_bytes(mark.as_bytes())
                .as_str()
                .into(),
            placeholder: Some(mark),
            intent: DeliveryIntent::Return {
                shown: plan.action,
                shown_reason: plan.reason,
            },
            action: plan.action,
            live: false,
            shares: false,
        }));
    }

    pub(super) fn send(&mut self, way: Way, out: &mut Vec<Out>) {
        if self.correction.is_some() && way != Way::Main {
            return;
        }
        let Some(offer) = self.offer() else { return };
        let (Some(arrives), Some(citation)) = (&offer.arrives, self.known.citation_now()) else {
            return;
        };
        let (shown, shown_reason) = (arrives.action, arrives.reason);
        let copies = shown == DeliveryAction::Copy;
        let intent = match way {
            Way::Main => DeliveryIntent::Return { shown, shown_reason },
            Way::Copy => DeliveryIntent::Copy {},
            Way::Bibliography if citation.bibliography.is_none() => return,
            Way::Bibliography if copies => DeliveryIntent::CopyBibliography {},
            Way::Bibliography => DeliveryIntent::ReturnBibliography { shown, shown_reason },
        };
        self.last_order += 1;
        let order = Order {
            id: self.last_order,
            placeholder: None,
            ticket: citation.shown.ticket.clone(),
            content_hash: citation.shown.content_hash.clone(),
            intent,
            action: if way == Way::Copy { DeliveryAction::Copy } else { shown },
            live: way == Way::Main && arrives.live,
            shares: crate::outputs::find(&arrives.format).is_some_and(|output| output.exports_records),
        };
        self.delivery = Delivery::Out(Sent {
            opening: self.opening,
            id: order.id,
            added: self.person.draft.order(),
            typing: self.person.field.number(),
            way,
            offer,
        });
        out.push(Out::Deliver(order));
    }

    /// What the app says became of an order. It counts only once, and for that order only.
    pub(super) fn receipt(&mut self, order: u64, outcome: Outcome, out: &mut Vec<Out>) {
        let sent = match std::mem::take(&mut self.delivery) {
            Delivery::Out(sent) | Delivery::Unknown(sent) if sent.id == order => sent,
            other => {
                self.delivery = other;
                return;
            }
        };
        // Its ticket is used up, whatever happened: the next press needs a new one.
        self.known.spent = order;
        match outcome {
            Outcome::Arrived => self.arrived(&sent, out),
            Outcome::NotWritten(status) => self.delivery = Delivery::Failed(status),
            Outcome::Unknown => self.delivery = Delivery::Unknown(sent),
        }
    }

    fn arrived(&mut self, sent: &Sent, out: &mut Vec<Out>) {
        // A pane keeps its draft and recent choices in this opening only.
        if self.known.front.pane {
            let recent = std::sync::Arc::make_mut(&mut self.known.recent);
            for work in sent.offer.works.iter().rev() {
                recent.retain(|item| item != &work.item);
                recent.insert(0, work.item.clone());
            }
            recent.truncate(20);
        }
        self.excerpt = None;
        if sent.offer.works.is_empty() {
            self.copied = false;
            let message = self.confirmation.get_or_insert_with(String::new);
            if !message.is_empty() {
                message.push(' ');
            }
            message.push_str(&crate::catalogue::say(self.language, "picker-placeholder-fill", &[]));
        }
        if self.correction.is_some() {
            self.refused = Some("picker-corrected");
        }
        // A placeholder sends no references or one-time choices.
        if !sent.offer.works.is_empty() {
            self.person.undo.retain_mut(|edit| edit.forget(&sent.added, sent.id));
            self.person.redo.retain_mut(|edit| edit.forget(&sent.added, sent.id));
            let draft = &mut self.person.draft;
            let removed = draft.apply(Edit::Take(sent.added.clone())).is_some();
            // The first subsequent choice goes back to the default, not
            // the options consumed by the citation now in the document.
            let mut reset = false;
            if let Some(Edit::Style { style, .. }) =
                self.person.undo.iter_mut().find(|e| matches!(e, Edit::Style { .. }))
            {
                *style = None;
            } else if draft.style == sent.offer.style || self.fixed_style {
                reset |= draft.style.take().is_some();
            }
            if let Some(Edit::Order { keep, .. }) =
                self.person.undo.iter_mut().find(|e| matches!(e, Edit::Order { .. }))
            {
                *keep = false;
            } else if sent.offer.keep_order {
                reset |= std::mem::take(&mut draft.keep_order);
            }
            if removed || reset {
                self.save(out);
            }
        }
        if (self.opening == sent.opening && self.person.field.number() == sent.typing)
            || (self.opening != sent.opening && self.person.field.number() == 0)
        {
            self.clear_search(out);
        }
    }

    /// "It's there" or "Put it in again", after an order nobody could confirm.
    pub(super) fn settle_unknown(&mut self, again: bool, screen: &Shown, out: &mut Vec<Out>) {
        let Delivery::Unknown(sent) = &self.delivery else {
            return;
        };
        if screen.unknown != Some(sent.id) {
            return;
        }
        let sent = sent.clone();
        self.delivery = Delivery::Idle;
        if again && sent.offer.works.is_empty() {
            if self.opening == sent.opening
                && sent.typing == self.person.field.number()
                && let Some(mark) = self.placeholder()
            {
                self.send_placeholder(mark, sent.offer.front, out);
            }
        } else if again {
            self.hold(Press::Cite(sent.way), sent.offer);
        } else {
            self.arrived(&sent, out);
        }
    }

    /// Cite another paper of the list than the marked one, as a click does. The screen
    /// offered it with everything else it would cite.
    pub(super) fn cite_row(&mut self, screen: &Shown, place: usize, way: Way, out: &mut Vec<Out>) {
        let pick = &screen.picks[place];
        self.person
            .field
            .choose(pick, &screen.words, Some((screen.number, place)));
        let Some(mut offer) = screen.offer.clone() else { return };
        // The paper marked there was only typed, so this one takes its place, the last.
        let mut work = Work::of(&pick.row);
        if screen.marked_typed
            && let Some(marked) = offer.works.pop()
        {
            work.details = marked.details;
        }
        if work.details.locator.is_none() {
            work.proposed = pick.page.clone();
        }
        if !offer.works.iter().any(|w| w.item == work.item) {
            offer.works.push(work);
        }
        self.ask(out);
        if offer.arrives.is_some() {
            self.hold(Press::Cite(way), offer);
        }
    }

    pub(super) fn sent(&self) -> Option<&Sent> {
        match &self.delivery {
            Delivery::Out(sent) | Delivery::Unknown(sent) => Some(sent),
            _ => None,
        }
    }

    pub(super) fn unknown(&self) -> Option<u64> {
        match &self.delivery {
            Delivery::Unknown(sent) => Some(sent.id),
            _ => None,
        }
    }

    pub(super) fn failure(&self) -> Option<&PickerStatus> {
        match &self.delivery {
            Delivery::Failed(status) => Some(status),
            _ => None,
        }
    }
}

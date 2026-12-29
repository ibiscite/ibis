use super::*;

/// A screen a shell may have shown: what a press on it takes.
pub(super) struct Shown {
    revision: u64,
    query: String,
    scopes: Vec<String>,
    highlight: Option<ItemRef>,
    /// Every row an arrow can reach, with the works a press on it cites.
    rows: Vec<(ItemRef, Vec<Taken>)>,
    added: Vec<u64>,
    cites: Vec<Taken>,
    /// How many of `cites`, the last ones, only the highlighted row brings.
    marked: usize,
    /// Where a click or the arrows went from this screen, before the next one was drawn.
    moved_to: Option<ItemRef>,
    /// The words an arrow was last pressed over from this screen.
    arrow_in: Option<String>,
    /// What the delivery button said it does, where there was one.
    plan: Option<Plan>,
    editable: bool,
    /// What the reference list row said it does.
    list: Option<Plan>,
    offer: Option<Offer>,
    placeholder: Option<Placeholder>,
}

/// One work a press would cite. A library can put another one under the same key.
#[derive(Clone, PartialEq)]
pub(super) struct Taken {
    item: ItemRef,
    cite: Fingerprint,
    page: Page,
}

#[derive(Clone, PartialEq)]
enum Page {
    /// None, or the person's own.
    Typed(Option<Locator>),
    /// Ibis read it from a highlight.
    Proposed(Locator),
}

impl Taken {
    /// Whether a press that saw this takes what is there now. A page typed since is the
    /// person's own; one that Ibis proposes must have been on the screen.
    fn becomes(&self, now: &Self) -> bool {
        let page = match (&self.page, &now.page) {
            (_, Page::Typed(Some(_))) | (Page::Typed(_), Page::Typed(None)) => true,
            (seen, now) => seen == now,
        };
        page && self.item == now.item && self.cite == now.cite
    }
}

impl Shown {
    /// What this screen cites with a press on `row`, which takes the place of the
    /// highlighted one. A command has nothing of its own to cite.
    fn takes(&self, row: Option<&ItemRef>) -> Vec<Taken> {
        let mut cites = self.cites.clone();
        let row = row.and_then(|row| self.rows.iter().find(|(id, _)| id == row));
        if let Some((_, works)) = row.filter(|(_, works)| !works.is_empty()) {
            cites.truncate(cites.len() - self.marked);
            for work in works {
                if !cites.iter().any(|cited| cited.item == work.item) {
                    cites.push(work.clone());
                }
            }
        }
        cites
    }
}

/// What Return does on a screen.
#[derive(Clone, PartialEq)]
enum Offer {
    /// The explanation already visible beside the citation, if any.
    Deliver(Option<String>),
    /// Save the reviewed addition, and cite it as this where it can follow at once.
    Confirm(Fingerprint, Option<Cited>),
    Recover(PickerActionId),
    /// Look the text up, which sends this.
    LookUp(Option<String>),
    /// Search again as this, without the filters that hide every match.
    Lift(String),
}

/// What Return would cite: the text, and the references behind it, which can
/// change under the same numbers.
#[derive(Clone, PartialEq)]
struct Cited {
    text: String,
    entries: Vec<(ItemRef, PickerDetails)>,
}

impl Cited {
    /// Only the reviewed row may change identity. Two different papers can both render as [1].
    fn saved_as(&self, reviewed: &ItemRef, saved: &ItemRef, state: &PickerState) -> bool {
        state.highlight.as_ref() == Some(saved)
            && self.entries.iter().any(|(id, _)| id == reviewed)
            && self
                .entries
                .iter()
                .map(|(id, details)| (if id == reviewed { saved } else { id }, details))
                .eq(state.citation.iter().map(|entry| (&entry.row.id, &entry.details)))
            && shown_citation(&state.screen).as_ref() == Some(&self.text)
    }
}

impl Offer {
    fn of(state: &PickerState) -> Option<Self> {
        let screen = &state.screen;
        match screen.enter_action? {
            PickerEnterAction::Deliver => Some(Self::Deliver(screen.left_out.clone())),
            PickerEnterAction::ConfirmAddition => {
                let review = screen.addition.as_ref()?.review.as_ref()?;
                let text = review.cite_label.is_some().then(|| shown_citation(screen)).flatten();
                let cited = text.map(|text| Cited {
                    text,
                    entries: state
                        .citation
                        .iter()
                        .map(|entry| (entry.row.id.clone(), entry.details.clone()))
                        .collect(),
                });
                Some(Self::Confirm(review.confirm.clone(), cited))
            }
            PickerEnterAction::Recovery => {
                let primary = screen.empty.as_ref()?.primary.as_ref()?;
                Some(match primary.intent.as_deref() {
                    Some(PickerIntent::Type { query }) => Self::Lift(query.clone()),
                    Some(PickerIntent::Online {
                        command: PickerActionId::LookupOnline,
                        sends,
                    }) => Self::LookUp(sends.clone()),
                    _ => Self::Recover(primary.id),
                })
            }
            PickerEnterAction::RunPalette => {
                // Only the marked row with its line on screen may send anything.
                screen.lookup_line.as_ref()?;
                let lookup = |action: &&PickerAction| action.id == PickerActionId::LookupOnline;
                match screen.actions.iter().find(lookup)?.intent.as_deref()? {
                    PickerIntent::Online { sends, .. } => Some(Self::LookUp(sends.clone())),
                    _ => None,
                }
            }
        }
    }
}

/// The citation as this screen shows it, unless it is one from before.
fn shown_citation(screen: &PickerScreen) -> Option<String> {
    let waiting = screen.shown_preview.as_ref().filter(|_| !screen.preview_pending);
    let ready = screen.preview.as_ref().map(|preview| preview.text.clone());
    ready.or_else(|| waiting.map(|shown| shown.text.clone()))
}

/// What Shift+Return was pressed for without adding it.
pub(super) struct NotAdded {
    words: String,
    /// The row that was marked then.
    found: Option<ItemRef>,
    /// The library was still opening, so its answer decides.
    waits: bool,
}

type Plan = (DeliveryAction, Option<CopyReason>);

#[derive(Clone, PartialEq)]
pub(super) struct Placeholder {
    text: String,
    plan: Plan,
}

impl Placeholder {
    pub(super) fn label(&self, language: Language) -> String {
        let id = match self.plan.0 {
            DeliveryAction::Paste => "picker-placeholder-paste",
            DeliveryAction::Copy | DeliveryAction::SendToEditor => "picker-placeholder-copy",
        };
        catalogue::say(language, id, &[("mark", &self.text)])
    }
}

impl PickerSession {
    pub(super) fn placeholder_row(&self, item: &ItemRef) -> bool {
        matches!(
            self.palette_commands.get(item),
            Some((PickerActionId::LeavePlaceholder, ..))
        )
    }

    /// One local search, exactly as Word's Find Placeholders can read it.
    /// A filter is private to the library and a semicolon starts another work.
    pub(super) fn placeholder(&self) -> Option<Placeholder> {
        let query = self.reference_query().trim();
        if !self.opening.ready()
            || self.practice
            || self.word_pane()
            || self.asked_from_outside()
            || self.has_citation()
            || self.waiting.is_some()
            || self.online.has_lookup()
            || self.online.reviews()
            || self.online.waits()
            || query.is_empty()
            || query.contains(['[', ']', ';'])
            || query.contains(char::is_control)
            || filter_tokens(query).next().is_some()
        {
            return None;
        }
        let plan = crate::picker::delivery::plan(
            self.language,
            crate::SYSTEM,
            self.delivery_target(),
            self.delivery_refusal(),
            !self.paste_ready(),
            false,
        );
        Some(Placeholder {
            text: format!("[cite: {query}]"),
            plan: (plan.action, plan.reason),
        })
    }

    pub(super) fn leave_placeholder(&mut self, engine: &Engine, press: Press) -> Result<PickerState, EngineError> {
        let Some(mark) = press
            .placeholder
            .filter(|mark| self.placeholder().as_ref() == Some(mark))
        else {
            return Ok(self.state(engine));
        };
        if self.palette_open {
            self.close_palette(engine)?;
        }
        let mut state = self.state(engine);
        let (shown, shown_reason) = mark.plan;
        let order = PickerDelivery {
            placeholder: true,
            press: press.id.unwrap_or_default(),
            ticket: format!(
                "placeholder-{}",
                getrandom::u64().map_err(|_| ErrorCode::SourceUnavailable)?
            ),
            content_hash: Fingerprint::of_bytes(mark.text.as_bytes()).as_str().to_owned(),
            intent: DeliveryIntent::Return { shown, shown_reason },
            waiting: None,
        };
        self.placeholder_order = Some((order.clone(), mark.text));
        state.deliver = Some(order);
        Ok(state)
    }

    /// Only the engine's own text and the exact action shown can leave this opening.
    pub(in crate::picker) fn take_placeholder(
        &mut self,
        request: &PickerDeliverRequest,
    ) -> Result<Option<String>, EngineError> {
        let Some((order, text)) = self.placeholder_order.take() else {
            return Ok(None);
        };
        if order.ticket != request.ticket
            || order.content_hash != request.content_hash
            || order.intent != request.intent
        {
            return Err(ErrorCode::Cancelled.into());
        }
        Ok(Some(text))
    }
}

/// A press, with what was on screen when it was made.
pub(super) struct Press {
    id: Option<u64>,
    variant: DeliveryVariant,
    copy: bool,
    /// The person had typed on since that screen, and pressed no arrow over what it then found.
    ahead: bool,
    /// The row it was made on.
    seen: Option<ItemRef>,
    /// What it cites. None once the review of an addition settled that.
    takes: Option<Vec<Taken>>,
    plan: Option<Plan>,
    /// Whether the button said that the citation stays editable, where one was shown.
    editable: Option<bool>,
    list: Option<Plan>,
    offer: Option<Offer>,
    placeholder: Option<Placeholder>,
}

impl Press {
    pub(super) fn with_command(self, variant: DeliveryVariant, seen: Option<ItemRef>) -> Self {
        Self { variant, seen, ..self }
    }

    /// What the screen said this delivery does. A press made before the screen
    /// said anything asks for a paste: the person's own setting then decides, as
    /// for any paste.
    fn said(&self) -> Plan {
        match self.variant {
            DeliveryVariant::ReferenceList => self.list,
            _ => self.plan,
        }
        .unwrap_or((DeliveryAction::Paste, None))
    }
}

fn becomes(seen: &[Taken], now: &[Taken]) -> bool {
    seen.len() == now.len() && seen.iter().zip(now).all(|(seen, now)| seen.becomes(now))
}

/// More screens than a shell can fall behind while a person types.
const SHOWN: usize = 64;

impl PickerSession {
    pub(super) fn scope_query(&self, shown: u64, index: usize) -> Option<String> {
        let screen = self
            .shown
            .iter()
            .rfind(|s| s.revision == shown && s.query == self.query)?;
        screen.scopes.get(index).cloned()
    }

    pub(super) fn note_shown(
        &mut self,
        state: &PickerState,
        (cites, marked): (Vec<Taken>, usize),
        placeholder: Option<Placeholder>,
    ) {
        if self.shown.len() == SHOWN {
            self.shown.pop_front();
        }
        let offer = Offer::of(state);
        let delivers = state
            .screen
            .actions
            .iter()
            .any(|action| action.id == PickerActionId::Deliver && action.enabled);
        let rows: Vec<_> = self
            .listed(state.palette.is_some())
            .into_iter()
            .map(|row| (row.clone(), self.works_of(&row)))
            .collect();
        let mut shown = Shown {
            revision: state.revision,
            query: state.query.clone(),
            scopes: state
                .screen
                .scope_suggestions
                .iter()
                .flatten()
                .map(|choice| choice.query.clone())
                .collect(),
            highlight: state.highlight.clone(),
            rows,
            added: state
                .citation
                .iter()
                .filter_map(|entry| entry.edit_target.occurrence)
                .collect(),
            cites,
            marked,
            moved_to: None,
            arrow_in: None,
            plan: (delivers || matches!(offer, Some(Offer::Confirm(_, Some(_)))))
                .then_some((state.screen.delivery_plan.action, state.screen.delivery_plan.reason)),
            editable: self.promises_editable,
            list: state
                .screen
                .reference_list
                .as_ref()
                .map(|list| (list.plan.action, list.plan.reason)),
            placeholder,
            offer,
        };
        // While the library loads its row is there to see, but not yet cited.
        if self.opening.loading() {
            let cited = shown.cites.len();
            shown.cites = shown.takes(shown.highlight.as_ref());
            shown.marked = shown.cites.len() - cited;
        }
        // The line can still say how the citation was, with another page than the rows.
        if state.screen.preview_pending
            && let Some((_, before)) = &self.last_shown
        {
            for work in &mut shown.cites {
                if let Some(said) = before.iter().find(|said| said.item == work.item) {
                    work.page = said.page.clone();
                }
            }
        }
        self.shown.push_back(shown);
    }

    /// The person cited this in the PDF window, which showed the paper and the page.
    pub(super) fn saw_citation(&mut self) {
        let cites = self.taken(&self.pending());
        for screen in &mut self.shown {
            (screen.cites, screen.marked, screen.moved_to) = (cites.clone(), 0, None);
        }
    }

    /// The works of a citation, in the order they were added. A style can show another.
    pub(super) fn taken(&self, citation: &[PickerEntry]) -> Vec<Taken> {
        let taken = |entry: &PickerEntry| Taken {
            item: entry.row.id.clone(),
            cite: entry.row.cite.clone(),
            page: self
                .proposed_in(entry)
                .cloned()
                .map_or_else(|| Page::Typed(entry.details.locator.clone()), Page::Proposed),
        };
        citation.iter().map(taken).collect()
    }

    /// What a press on this row cites. One row can stand for a whole citation made before.
    fn works_of(&self, row: &ItemRef) -> Vec<Taken> {
        let taken = |row: &PickerRow, page| Taken {
            item: row.id.clone(),
            cite: row.cite.clone(),
            page,
        };
        if let Some(again) = self.again_row(row) {
            let entries = again.entries.iter();
            return entries
                .map(|(row, details, _)| taken(row, Page::Typed(details.locator.clone())))
                .collect();
        }
        let page = || match self.typed_locator(row) {
            None => self
                .proposed_page(row)
                .cloned()
                .map_or(Page::Typed(None), Page::Proposed),
            typed => Page::Typed(typed.cloned()),
        };
        let row = self.rows().find(|there| there.id == *row);
        row.map(|row| taken(row, page())).into_iter().collect()
    }

    /// The screen a press names, or the newest one for a command that is run by its name.
    fn shown_as(&self, revision: Option<u64>) -> Option<&Shown> {
        match revision {
            Some(revision) => self.shown.iter().rfind(|screen| screen.revision == revision),
            None => self.shown.back(),
        }
    }

    /// Whether adding puts on the shelf what that screen had in its citation.
    pub(super) fn adds(&self, shown: Option<u64>, details: Option<&ItemRef>) -> bool {
        let entries = self.pending();
        let takes = self
            .shown_as(shown)
            .map(|screen| screen.takes(screen.moved_to.as_ref()));
        takes.is_some_and(|takes| !takes.is_empty() && becomes(&takes, &self.taken(&entries)))
            && details.is_none_or(|item| entries.iter().any(|entry| !entry.added && entry.row.id == *item))
    }

    /// Add what the pressed screen showed. Words typed ahead of the screen add their one
    /// clear match, which stands on the shelf before anything can cite it. Nothing is
    /// guessed: the picker says what it did not add, as the person may be typing on.
    pub(super) fn add_shown(
        &mut self,
        engine: &Engine,
        shown: Option<u64>,
        details: Option<&ItemRef>,
    ) -> Result<(), EngineError> {
        let words = self.query.trim().to_owned();
        let found = self.highlight.clone();
        let before = self.draft.added.len();
        let seen = self.adds(shown, details);
        let ahead = self.opening.loading() || self.shown_as(shown).is_none_or(|screen| screen.query != self.query);
        if seen || ahead && details.is_none() && found.as_ref().is_some_and(|item| self.typed_best(item)) {
            self.add_pending(engine, false, false)?;
        }
        if self.draft.added.len() > before {
            self.not_added.retain(|missed| missed.words != words);
        } else if (ahead || !seen && found.is_some())
            && !words.is_empty()
            && self.not_added.iter().all(|missed| missed.words != words)
        {
            let waits = self.opening.loading();
            self.not_added.push(NotAdded { words, found, waits });
        }
        Ok(())
    }

    /// Presses made while the library was opening add what it has, in their order.
    pub(super) fn add_waiting(&mut self, engine: &Engine) {
        if !self.opening.ready() || self.not_added.iter().all(|missed| !missed.waits) {
            return;
        }
        let query = self.query.clone();
        let mut last = String::new();
        for missed in std::mem::take(&mut self.not_added) {
            last.clone_from(&missed.words);
            let typed = missed.waits && self.act(engine, PickerIntent::Type { query: last.clone() }).is_ok();
            let before = self.draft.added.len();
            let clear = self.highlight.as_ref().is_some_and(|item| self.typed_best(item));
            if !typed || !clear || self.add_pending(engine, false, false).is_err() || self.draft.added.len() == before {
                self.not_added.push(NotAdded { waits: false, ..missed });
            }
        }
        if query.trim() != last || !self.query.is_empty() {
            let _ = self.act(engine, PickerIntent::Type { query });
        }
    }

    /// Stands until each of them is on the shelf.
    pub(super) fn not_added(&self) -> Option<PickerNotice> {
        let missed = self.not_added.iter().filter(|missed| {
            let there = |item: &ItemRef| self.draft.added.iter().any(|entry| entry.row.id == *item);
            !missed.found.as_ref().is_some_and(there)
        });
        let words: Vec<_> = missed.map(|missed| missed.words.as_str()).collect();
        (!words.is_empty()).then(|| {
            notice::remark(catalogue::say(
                self.language,
                "picker-not-added",
                &[("words", &words.join(", "))],
            ))
        })
    }

    /// Two presses before a redraw take two rows from the same screen.
    pub(super) fn backspace(&mut self, shown: u64) {
        if let Some(screen) = self.shown.iter_mut().rfind(|s| s.revision == shown)
            && let Some(id) = screen.added.pop()
            && let Some(index) = self.draft.added.iter().position(|entry| entry.occurrence == id)
        {
            self.remove_added(index);
        }
    }

    /// An arrow after a click starts from the row that was clicked.
    pub(super) fn point_on_screens(&mut self, item: &ItemRef) {
        for screen in &mut self.shown {
            if screen.rows.iter().any(|(row, _)| row == item) {
                screen.moved_to = Some(item.clone());
            }
        }
    }

    /// The row an arrow meant on the screen it was pressed on.
    pub(super) fn move_on_screen(&mut self, shown: Option<u64>, step: i32) -> Option<ItemRef> {
        let revision = shown.unwrap_or(self.revision);
        let screen = self.shown.iter_mut().rfind(|screen| screen.revision == revision)?;
        screen.arrow_in = Some(self.query.clone());
        let from = screen.moved_to.as_ref().or(screen.highlight.as_ref());
        let rows: Vec<_> = screen.rows.iter().map(|(row, _)| row.clone()).collect();
        screen.moved_to = moved(&rows, from, step);
        screen.moved_to.clone()
    }

    /// The picker closed. Its screens say nothing about the next opening, where
    /// an app can still name the last one it drew.
    pub(super) fn forget_shown(&mut self) {
        self.placeholder_order = None;
        self.shown.clear();
        self.closed_at = self.revision;
    }

    /// `state` replaced what was on screen without the person asking to see it: a
    /// press ran a command, or a refused search was taken back. A press made on an
    /// earlier screen meant that one, so it does nothing here. Typing starts afresh.
    pub(in crate::picker) fn retire_presses(&mut self, state: &PickerState) {
        self.presses_from = state.revision;
    }

    /// The next screen is about something else, so no press made before it counts.
    pub(in crate::picker) fn retire_screens(&mut self) {
        self.presses_from = self.revision + 1;
        self.held_return = None;
    }

    /// What a press on this screen meant. `None` on one that was retired, or that the
    /// engine no longer knows.
    pub(super) fn press(
        &self,
        id: Option<u64>,
        shown: Option<u64>,
        variant: DeliveryVariant,
        copy: bool,
        clicked: Option<&ItemRef>,
    ) -> Option<Press> {
        if shown.is_some_and(|revision| revision < self.presses_from) {
            return None;
        }
        let screen = self.shown_as(shown)?;
        let same_search = screen.query == self.query;
        let on = clicked.or(screen.moved_to.as_ref());
        let row = on.or(screen.highlight.as_ref());
        let leaves = palette::command_id(PickerActionId::LeavePlaceholder);
        let placeholder = screen.placeholder.as_ref().filter(|_| row == Some(&leaves));
        if placeholder.is_some() && (!same_search || variant != DeliveryVariant::Primary || copy) {
            return None;
        }
        // A pane has no button of its own to hold to: only what it cites must have been on screen.
        let button = !self.word_pane();
        Some(Press {
            id,
            variant,
            copy,
            ahead: !same_search && screen.arrow_in.as_ref() != Some(&self.query),
            seen: row.cloned(),
            takes: Some(screen.takes(on)),
            plan: screen.plan.filter(|_| button),
            editable: button.then_some(screen.editable),
            list: screen.list.filter(|_| button),
            offer: screen.offer.clone().filter(|_| button && same_search),
            placeholder: placeholder.filter(|_| button).cloned(),
        })
    }

    /// Return decides here, once, for every shell. It never delivers a row the
    /// person has not seen: the citation must cite the highlight that was on
    /// screen when Return was pressed, or only what was added before.
    pub(super) fn enter(
        &mut self,
        engine: &Engine,
        press: Press,
        clicked: Option<ItemRef>,
        page: Option<PickerEnterPage>,
        run_action: bool,
    ) -> Result<PickerState, EngineError> {
        let below = self.palette_input().is_none();
        let command = match &clicked {
            Some(item) => self.palette_rows.contains(item),
            // Only the command that was on screen runs, as only a paper that was is cited.
            None => run_action && self.marks_command(),
        };
        // A stale Return on a placeholder cannot cite a paper or run a different command.
        if press.placeholder.is_some()
            && !clicked
                .as_ref()
                .or(self.palette_highlight.as_ref())
                .is_some_and(|id| self.placeholder_row(id))
        {
            return Ok(self.state(engine));
        }
        if command || !below {
            // In the open commands, words typed ahead of the screen run the first one they find.
            let first = press.ahead && !below && self.palette_rows.first() == self.palette_highlight.as_ref();
            let unseen = clicked.is_none() && press.seen != self.palette_highlight && !first;
            if unseen || !below && !run_action {
                return Ok(self.state(engine));
            }
            if below
                && let Some(item) = clicked.as_ref().or(self.palette_highlight.as_ref())
                && self.lookup_row(item)
            {
                // Clicking from a paper marks the row first. Only a press on
                // its full disclosure can send anything.
                self.mark(item.clone());
                let shown = self.state(engine);
                let Some(Offer::LookUp(sends)) = press.offer.clone().filter(|_| press.offer == Offer::of(&shown))
                else {
                    return Ok(shown);
                };
                self.run_online(engine, PickerActionId::LookupOnline, sends.as_deref())?;
                let state = self.state(engine);
                self.retire_presses(&state);
                return Ok(state);
            }
            let state = self.run_palette(engine, clicked.as_ref(), press)?;
            self.retire_presses(&state);
            return Ok(state);
        }
        if press.variant == DeliveryVariant::ReferenceList {
            if self.chooses_first(engine, None)? {
                let state = self.state(engine);
                self.retire_presses(&state);
                return Ok(state);
            }
            self.prepare_reference_list(engine)?;
            let mut state = self.state(engine);
            self.delivery(&mut state, press, None);
            return Ok(state);
        }
        // On one of several works found, a press chooses it. Citing it is the next one.
        let meant = clicked.as_ref().or(press
            .seen
            .as_ref()
            .filter(|seen| self.highlight.as_ref() == Some(*seen)));
        if let Some(item) = meant.cloned()
            && self.chooses_first(engine, Some(&item))?
        {
            let state = self.state(engine);
            self.retire_presses(&state);
            return Ok(state);
        }
        let mut state = self.state(engine);
        // An arrow can be ahead of the screen: then the person left the lookup for this paper.
        let left_lookup = matches!(press.offer, Some(Offer::LookUp(_)))
            && self.chosen.is_some()
            && self.chosen == self.highlight
            && self.palette_highlight.is_none();
        // Return on a lookup or a review meant that one. It never cites what took its place.
        if !left_lookup
            && matches!(
                press.offer,
                Some(Offer::LookUp(_) | Offer::Confirm(..) | Offer::Lift(_))
            )
            && Offer::of(&state) != press.offer
        {
            return Ok(state);
        }
        // What the button said holds. If the citation can't be editable after all, or a
        // setting changed, the button says so first, and the next Return decides.
        if press.editable == Some(true)
            && !self.promises_editable
            && press.variant == DeliveryVariant::Primary
            && !press.copy
        {
            self.retire_presses(&state);
            return Ok(state);
        }
        self.promises_editable = press.editable.unwrap_or(self.promises_editable);
        // A clicked reference delivers itself; only Return follows what the screen offers next.
        if run_action && clicked.is_none() {
            // A review or a recovery that arrived since the press is shown first,
            // and the next Return decides.
            let offer = Offer::of(&state)
                .filter(|offer| matches!(offer, Offer::Deliver(_)) || press.offer.as_ref() == Some(offer));
            match offer {
                Some(Offer::Deliver(_)) => {}
                Some(Offer::Confirm(confirm, cited)) => {
                    let editable = self.promises_editable;
                    let reviewed = press.seen.as_ref().filter(|id| self.lookup_item(id));
                    self.confirm_lookup(engine, confirm)?;
                    let mut state = self.state(engine);
                    // It is cited only as it was shown. Otherwise it is saved, and the next Return cites.
                    if let Some(cited) = cited
                        && let Some(reviewed) = reviewed
                        && let Some(saved) = self.online.saved_item()
                        && cited.saved_as(reviewed, saved, &state)
                        && self.promises_editable == editable
                    {
                        let press = Press {
                            seen: Some(saved.clone()),
                            // saved_as already checked the whole citation, including the new ID.
                            takes: None,
                            ..press
                        };
                        self.delivery(&mut state, press, None);
                    }
                    self.retire_presses(&state);
                    return Ok(state);
                }
                Some(Offer::LookUp(sends)) => {
                    self.run_online(engine, PickerActionId::LookupOnline, sends.as_deref())?;
                    let state = self.state(engine);
                    self.retire_presses(&state);
                    return Ok(state);
                }
                Some(Offer::Lift(query)) => {
                    let state = self.apply_intent(engine, PickerIntent::Type { query })?;
                    self.retire_presses(&state);
                    return Ok(state);
                }
                Some(Offer::Recover(action)) => {
                    state.effect = Some(PickerEffect::Run { action });
                    self.retire_presses(&state);
                    return Ok(state);
                }
                None => return Ok(state),
            }
        }
        // Never another paper's citation instead of the one that was clicked. A citation
        // made before stands as one row for all its papers.
        if clicked.is_some_and(|item| {
            self.again_row(&item).is_none() && !state.citation.iter().any(|entry| entry.row.id == item)
        }) {
            return Ok(state);
        }
        self.delivery(&mut state, press, page);
        Ok(state)
    }

    /// Send the citation, if it is the one the screen of this press had. Anything else, a
    /// better match or another work under the same key, is shown first.
    pub(super) fn delivery(&mut self, state: &mut PickerState, mut press: Press, page: Option<PickerEnterPage>) {
        let Some(preview) = &state.screen.preview else { return };
        // A page chosen in Peek was seen there, and goes only while it is the citation's.
        if let Some(PickerEnterPage { item, locator }) = page {
            let holds = |entry: &PickerEntry| entry.row.id == item && entry.details.locator.as_ref() == Some(&locator);
            if !state.citation.iter().any(holds) {
                return;
            }
            for work in press.takes.iter_mut().flatten().filter(|work| work.item == item) {
                work.page = Page::Proposed(locator.clone());
            }
        }
        if press.variant != DeliveryVariant::ReferenceList
            && press
                .takes
                .as_ref()
                .is_some_and(|takes| !becomes(takes, &self.taken(&self.pending())))
        {
            return;
        }
        // When Return beats the preview, say it once on this ticket’s receipt.
        self.receipt_loss = if press.variant == DeliveryVariant::Primary
            && !matches!(&press.offer, Some(Offer::Deliver(line)) if *line == state.screen.left_out)
        {
            state.screen.left_out.take().map(|line| (preview.ticket.clone(), line))
        } else {
            None
        };
        let (shown, shown_reason) = press.said();
        let waits = !press.copy
            && press.variant == DeliveryVariant::Primary
            && shown == DeliveryAction::Paste
            && self.app_takes_it();
        state.deliver = Some(PickerDelivery {
            placeholder: false,
            waiting: waits.then(|| {
                let app = self.delivery_target().unwrap_or_default();
                crate::catalogue::say(self.language, "picker-delivery-waiting", &[("app", &app)])
            }),
            press: press.id.unwrap_or_default(),
            ticket: preview.ticket.clone(),
            content_hash: preview.content_hash.clone(),
            intent: match (press.variant, press.copy) {
                (DeliveryVariant::Bibliography, true) => DeliveryIntent::CopyBibliography {},
                (DeliveryVariant::Bibliography, false) => DeliveryIntent::ReturnBibliography { shown, shown_reason },
                (DeliveryVariant::Copy, _) | (_, true) => DeliveryIntent::Copy {},
                (DeliveryVariant::Primary | DeliveryVariant::ReferenceList, false) => {
                    DeliveryIntent::Return { shown, shown_reason }
                }
            },
        });
    }

    /// Everything cited in this app since Ibis opened, as the citation.
    fn prepare_reference_list(&mut self, engine: &Engine) -> Result<(), EngineError> {
        let list = self.reference_list(engine).ok_or(ErrorCode::BadInput)?;
        let kind = self.reference_list_kind().ok_or(ErrorCode::BadInput)?;
        self.save_format_undo(true);
        self.query.clear();
        self.leave_palette();
        self.palette_feedback = None;
        self.online.reset();
        self.search(engine)?;
        self.clear_selection();
        let language = self.language;
        let row_details = self.choices.details;
        let rows = list
            .items
            .iter()
            .filter_map(|id| crate::picker::row(list.snapshot.get(id)?, language, row_details))
            .map(|row| {
                (
                    row,
                    PickerDetails {
                        form: (kind == ReferenceListKind::Bibliography).then_some(CitationForm::BibliographyOnly),
                        ..PickerDetails::default()
                    },
                )
            });
        if kind == ReferenceListKind::Bibtex {
            self.draft.held = Some(REFERENCE_LIST_RECORDS.into());
        }
        self.replace_added(rows);
        if let Some(lost) = (list.lost > 0)
            .then(|| crate::catalogue::count_in(language, "picker-citation-missing", list.lost))
            .flatten()
        {
            self.set_remark(lost);
        }
        self.draft.keep_order = false;
        self.prepared_reference_list = Some(list.epoch);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picker::tests::{act, delivered, library, ready_library, scope, session, two_books};
    use serde_json::json;

    fn locator(value: &str) -> Locator {
        Locator {
            term: ibis_core::contract::LocatorTerm::Page,
            value: value.into(),
        }
    }

    fn propose(picker: &mut PickerSession, item: &ItemRef, page: Option<&str>) {
        let pages = &mut picker.found.as_mut().unwrap().evidence.pages;
        pages.remove(item);
        if let Some(page) = page {
            pages.insert(item.clone(), locator(page));
        }
    }

    fn page(state: &PickerState) -> Option<&str> {
        Some(state.citation[0].details.locator.as_ref()?.value.as_str())
    }

    /// A press on `shown`, as the desktop apps send it, or as the panes do.
    fn press(shown: &PickerState, pane: bool, click: bool) -> serde_json::Value {
        let row = &shown.highlight;
        let mut press = json!({"intent":"enter","shown":shown.revision,"run_action":!pane && !click});
        if click {
            press["clicked"] = json!(row);
        }
        press
    }

    #[test]
    fn finishing_indexing_without_new_rows_keeps_the_lookup_press() {
        let (_dir, engine) = two_books();
        let mut picker = session(&engine, "apa");
        let shown = act(&mut picker, &engine, json!({"intent":"type","query":"zzqxv"}));
        assert!(shown.screen.lookup_line.is_some());
        assert!(picker.screen_text(&[]).unwrap().is_none());
        picker.early = Some(1);
        assert!(picker.search_late(&engine).is_none());
        assert!(picker.screen_problem.is_some());
        assert_eq!(
            picker.revision, shown.revision,
            "the screen that stays is still the current one"
        );
        act(&mut picker, &engine, press(&shown, false, false));
        assert!(picker.awaiting_lookup_consent());
    }

    #[test]
    fn return_waits_for_a_shorter_shelf() {
        for reload in [false, true] {
            let (dir, engine) = two_books();
            let mut picker = session(&engine, "pandoc");
            act(
                &mut picker,
                &engine,
                json!({"intent":"type","query":"lanterns; bridges"}),
            );
            let shown = act(&mut picker, &engine, json!({"intent":"add"}));
            assert_eq!(shown.citation.len(), 2);
            let first = &shown.citation[0].row.id;
            if reload {
                let resume = picker.take_resume(true).unwrap();
                let mut loading = ready_library();
                loading.library.as_mut().unwrap().condition = PickerLibraryCondition::Loading;
                picker.open(
                    &engine,
                    loading,
                    scope("pandoc"),
                    vec![],
                    Language::English,
                    Some(resume.while_loading()),
                );
                assert!(act(&mut picker, &engine, press(&shown, false, false)).deliver.is_none());
                let path = dir.path().join("invented.csljson");
                let mut books: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                books.remove(0);
                std::fs::write(&path, serde_json::to_vec(&books).unwrap()).unwrap();
                engine.open_file_id(&path, &Cancellation::default()).unwrap();
                let ready = picker.complete_library(&engine, ready_library(), Some(resume));
                assert!(ready.deliver.is_none());
                assert_eq!(picker.missing().len(), 1);
            } else {
                act(&mut picker, &engine, json!({"intent":"remove","item":first}));
            }
            let changed = act(&mut picker, &engine, press(&shown, false, false));
            assert!(changed.deliver.is_none());
            let sent = act(&mut picker, &engine, press(&changed, false, false));
            assert_eq!(delivered(&engine, &sent).items(), [shown.citation[1].row.id.clone()]);
        }
    }

    #[test]
    fn clicking_a_removed_result_cannot_restore_a_replacement_under_its_key() {
        let mut book = json!({"id":"fen", "citation-key":"fen2023", "type":"book", "title":"Fen charts"});
        let (dir, engine) = library(vec![book.clone()]);
        let mut picker = session(&engine, "apa");
        let found = act(&mut picker, &engine, json!({"intent":"type","query":"fen 17"}));
        let added = act(&mut picker, &engine, json!({"intent":"toggle","item":found.highlight}));
        let empty = act(
            &mut picker,
            &engine,
            json!({"intent":"backspace","shown":added.revision}),
        );
        assert!(empty.citation.is_empty());
        assert!(empty.highlight.is_some());

        book["title"] = json!("Fen plants");
        let path = dir.path().join("invented.csljson");
        std::fs::write(&path, serde_json::to_vec(&vec![book]).unwrap()).unwrap();
        engine.open_file_id(&path, &Cancellation::default()).unwrap();
        picker.refresh(&engine);
        let changed = act(&mut picker, &engine, press(&empty, false, true));
        assert_eq!(changed.highlight, empty.highlight);
        assert_eq!(changed.citation[0].row.title, "Fen plants");
        assert!(changed.deliver.is_none());
        assert!(
            act(&mut picker, &engine, press(&changed, false, true))
                .deliver
                .is_some()
        );
    }

    #[test]
    fn down_and_return_wait_for_a_different_work_under_the_same_key() {
        let mut books = vec![
            json!({"id":"marsh","type":"book","title":"Marsh Lanterns","DOI":"10.5555/marsh"}),
            json!({"id":"lake","type":"book","title":"Lake Lanterns","DOI":"10.5555/lake"}),
        ];
        let (dir, engine) = library(books.clone());
        let mut picker = session(&engine, "apa");
        let shown = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
        let second = &shown.screen.sections[0].rows[1];
        let book = books.iter_mut().find(|book| book["title"] == second.title).unwrap();
        book["author"] = json!([{"family":"Reed"}]);
        book["DOI"] = json!("10.5555/other");
        let path = dir.path().join("invented.csljson");
        std::fs::write(&path, serde_json::to_vec(&books).unwrap()).unwrap();
        engine.open_file_id(&path, &Cancellation::default()).unwrap();
        picker.refresh(&engine);
        let step = json!({"intent":"move","step":1,"shown":shown.revision});
        act(&mut picker, &engine, step);
        let changed = act(&mut picker, &engine, press(&shown, false, false));
        assert_eq!(changed.highlight.as_ref(), Some(&second.id));
        assert_ne!(changed.citation[0].row.cite, second.cite);
        assert!(changed.deliver.is_none());
        assert!(
            act(&mut picker, &engine, press(&changed, false, false))
                .deliver
                .is_some()
        );
    }

    #[test]
    fn a_typed_page_keeps_the_earlier_work_and_the_paper_behind_each_key() {
        let book = |key: &str, title: &str| json!({"id":key,"citation-key":key,"type":"book","title":title});
        for (index, replacement) in [
            (0, book("lake", "Lake Lanterns")),
            (0, book("marsh", "Lake Lanterns")),
            (1, book("coast", "Tide Studies")),
            (1, book("charts", "Tide Studies")),
        ] {
            let mut books = vec![book("marsh", "Marsh Lanterns"), book("charts", "Tide Tables")];
            let (dir, engine) = library(books.clone());
            let mut picker = session(&engine, "pandoc");
            let shown = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns; tide"}));
            let typed = json!({"intent":"type","query":"lanterns; tide 12"});
            act(&mut picker, &engine, typed.clone());
            let fast = act(&mut picker, &engine, press(&shown, false, false));
            assert!(fast.deliver.is_some());
            assert_eq!(fast.citation[1].details.locator, Some(locator("12")));

            let shown = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns; tide"}));
            let path = dir.path().join("invented.csljson");
            books[index] = replacement;
            std::fs::write(&path, serde_json::to_vec(&books).unwrap()).unwrap();
            engine.open_file_id(&path, &Cancellation::default()).unwrap();
            picker.refresh(&engine);
            assert!(act(&mut picker, &engine, press(&shown, false, false)).deliver.is_none());
            act(&mut picker, &engine, typed);
            let changed = act(&mut picker, &engine, press(&shown, false, false));
            assert!(changed.deliver.is_none());
            assert!(
                act(&mut picker, &engine, press(&changed, false, false))
                    .deliver
                    .is_some()
            );
        }
    }

    #[test]
    fn return_waits_for_a_replaced_first_paper_even_when_the_highlight_stays() {
        let book = |key: &str, title: &str| json!({"id":key,"citation-key":key,"type":"book","title":title});
        for (pane, down) in [(false, false), (true, false), (false, true)] {
            let mut books = vec![book("marsh", "Marsh Lanterns"), book("charts", "Tide Tables")];
            if down {
                books.push(book("bay", "Tide Studies"));
            }
            let (dir, engine) = library(books.clone());
            let mut picker = session(&engine, "pandoc");
            picker.presentation.word_pane = pane;
            let shown = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns; tide"}));
            assert_eq!(shown.citation.len(), 2);
            assert_eq!(shown.highlight.as_ref(), Some(&shown.citation[1].row.id));
            let selected = if down {
                let step = json!({"intent":"move","step":1,"shown":shown.revision});
                let moved = act(&mut picker, &engine, step);
                assert_ne!(moved.highlight, shown.highlight);
                assert!(act(&mut picker, &engine, press(&shown, pane, false)).deliver.is_some());
                moved.highlight
            } else {
                shown.highlight.clone()
            };

            let path = dir.path().join("invented.csljson");
            books[0] = book("lake", "Lake Lanterns");
            std::fs::write(&path, serde_json::to_vec(&books).unwrap()).unwrap();
            engine.open_file_id(&path, &Cancellation::default()).unwrap();
            picker.refresh(&engine);

            let changed = act(&mut picker, &engine, press(&shown, pane, false));
            assert_eq!(changed.highlight, selected);
            assert_ne!(changed.citation[0].row.id, shown.citation[0].row.id);
            assert!(changed.deliver.is_none());
            let sent = act(&mut picker, &engine, press(&changed, pane, false));
            assert_eq!(
                delivered(&engine, &sent).items(),
                [changed.citation[0].row.id.clone(), selected.unwrap()]
            );
        }
    }

    #[test]
    fn a_late_search_reports_a_changed_first_reference_with_the_same_last_rows() {
        let (dir, engine) = library(vec![
            json!({"id":"marsh","type":"book","title":"Marsh Lanterns"}),
            json!({"id":"tide","type":"book","title":"Tide Tables"}),
        ]);
        let mut picker = session(&engine, "apa");
        let found = act(
            &mut picker,
            &engine,
            json!({"intent":"type","query":"lanterns zephyrs"}),
        );
        let paper = &found.screen.sections[0].rows[0];
        act(&mut picker, &engine, json!({"intent":"highlight","item":paper.id}));
        let shown = act(
            &mut picker,
            &engine,
            json!({"intent":"type","query":"lanterns zephyrs; tide"}),
        );
        assert_eq!(shown.citation.len(), 2);
        let path = dir.path().join("invented.csljson");
        let mut books: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for id in ["east", "west"] {
            books.push(json!({"id":id,"type":"book","title":"Lanterns Zephyrs"}));
        }
        std::fs::write(&path, serde_json::to_vec(&books).unwrap()).unwrap();
        engine.open_file_id(&path, &Cancellation::default()).unwrap();
        picker.early = Some(1);
        let changed = picker.search_late(&engine).unwrap();
        assert!(shown.screen.references().eq(changed.screen.references()));
        assert!(picker.blocked());
        assert!(
            changed
                .status
                .iter()
                .any(|status| status.cause == PickerProblemKind::UnmatchedReference)
        );
        assert!(changed.screen.preview.is_none());
    }

    #[test]
    fn a_late_search_replaces_the_unfinished_pdf_count_with_or_without_matches() {
        let (_dir, engine) = two_books();
        let unread = [crate::service::UnreadPdfs {
            reason: crate::service::UnreadReason::StillReading,
            count: Some(3),
        }];
        for query in ["zirconium", "lanterns"] {
            let mut picker = session(&engine, "apa");
            let complete = act(&mut picker, &engine, json!({"intent":"type","query":query}));
            let found = picker.found.as_mut().unwrap();
            if complete.citation.is_empty() {
                found.empty_search = crate::no_matches_unread(&unread, picker.language);
            } else {
                found.hint = crate::service::unread_summary(&unread, picker.language);
            }
            let shown = picker.state(&engine);
            assert!(shown.reads_as.as_ref().unwrap().contains("still reading"));
            picker.early = Some(3);
            let finished = picker.search_late(&engine).unwrap();
            assert_eq!(finished.reads_as, complete.reads_as);
            assert!(picker.search_late(&engine).is_none());
            if !complete.citation.is_empty() {
                assert!(act(&mut picker, &engine, press(&shown, false, false)).deliver.is_some());
            }
        }
    }

    #[test]
    fn a_proposed_page_is_delivered_only_as_it_was_on_screen() {
        let (_dir, engine) = two_books();
        for (pane, click, add) in [
            (false, false, false),
            (false, true, false),
            (false, false, true),
            (true, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            let case = format!("pane {pane}, click {click}, add {add}");
            let mut picker = session(&engine, "apa");
            picker.presentation.word_pane = pane;
            let typed = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
            let item = typed.highlight.clone().unwrap();

            propose(&mut picker, &item, Some("37"));
            let mut shown = picker.state(&engine);
            assert_eq!(page(&shown), Some("37"), "{case}");
            propose(&mut picker, &item, Some("42"));
            if add {
                // Added before the changed page was drawn: the press still names the old screen.
                act(&mut picker, &engine, json!({"intent":"add"}));
                shown.highlight = None;
            }
            let changed = act(&mut picker, &engine, press(&shown, pane, click));
            assert!(changed.deliver.is_none(), "{case}: 42 was never on screen");
            assert_eq!(page(&changed), Some("42"), "{case}");
            assert!(
                act(&mut picker, &engine, press(&shown, pane, click)).deliver.is_none(),
                "{case}: a second press on the old screen"
            );
            let sent = act(&mut picker, &engine, press(&changed, pane, click && !add));
            assert!(sent.deliver.is_some(), "{case}");
            assert_eq!(page(&sent), Some("42"), "{case}");

            if !add {
                // Its highlight is gone: the citation without a page is shown first too.
                propose(&mut picker, &item, None);
                let gone = act(&mut picker, &engine, press(&sent, pane, click));
                assert!(gone.deliver.is_none() && page(&gone).is_none(), "{case}");
                let sent = act(&mut picker, &engine, press(&gone, pane, click));
                assert!(sent.deliver.is_some(), "{case}");
            }
        }
    }

    #[test]
    fn waiting_for_formatting_alone_does_not_cost_another_return() {
        let (_dir, engine) = two_books();
        let mut picker = session(&engine, "apa");
        picker.defer_preview(true);
        let found = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
        propose(&mut picker, found.highlight.as_ref().unwrap(), Some("42"));
        for retained in [false, true] {
            picker.forget_preview();
            picker.defer_preview(true);
            let rows = picker.state(&engine);
            assert!(rows.screen.preview_pending);
            assert_eq!(rows.screen.shown_preview.is_some(), retained);
            let sent = act(&mut picker, &engine, press(&rows, false, false));
            assert!(sent.deliver.is_some());
            assert_eq!(page(&sent), Some("42"));
        }
    }

    #[test]
    fn a_press_that_names_no_screen_never_delivers_a_proposed_page() {
        let (_dir, engine) = two_books();
        let mut picker = session(&engine, "apa");
        let typed = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
        let item = typed.highlight.unwrap();
        let blind = json!({"intent":"enter","run_action":true});
        assert!(act(&mut picker, &engine, blind.clone()).deliver.is_some());
        propose(&mut picker, &item, Some("37"));
        assert!(act(&mut picker, &engine, blind).deliver.is_none());
    }

    #[test]
    fn a_proposed_page_is_still_one_after_the_draft_comes_back() {
        let (_dir, engine) = two_books();
        for typed in ["lanterns", "lanterns, p. 40"] {
            let mut picker = session(&engine, "apa");
            let found = act(&mut picker, &engine, json!({"intent":"type","query":typed}));
            propose(&mut picker, found.highlight.as_ref().unwrap(), Some("37"));
            picker.state(&engine);
            act(&mut picker, &engine, json!({"intent":"add"}));
            let saved = serde_json::to_string(&picker.draft()).unwrap();

            let mut picker = session(&engine, "apa");
            picker.restore_citation(&engine, serde_json::from_str(&saved).unwrap());
            let shown = picker.state(&engine);
            let press = json!({"intent":"enter","shown":shown.revision,"run_action":true});
            let sent = act(&mut picker, &engine, press);
            assert!(sent.deliver.is_some(), "{typed}");
        }
    }

    #[test]
    fn a_typed_page_wins_over_a_proposal_nobody_saw() {
        let (_dir, engine) = two_books();
        let mut picker = session(&engine, "apa");
        let typed = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns, p. 40"}));
        let item = typed.highlight.clone().unwrap();
        propose(&mut picker, &item, Some("37"));
        let sent = act(
            &mut picker,
            &engine,
            json!({"intent":"enter","shown":typed.revision,"run_action":true}),
        );
        assert_eq!(page(&sent), Some("40"));
        assert!(sent.deliver.is_some());
    }

    #[test]
    fn a_clear_repeat_cites_the_page_typed_on_the_second_mention_at_once() {
        let (_dir, engine) = two_books();
        let mut picker = session(&engine, "apa");
        let first = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
        let query = "lanterns; lanterns, p. 63";
        let shown = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        let sent = act(&mut picker, &engine, press(&first, false, false));
        let citation = delivered(&engine, &sent);
        assert_eq!(citation.items(), [first.highlight.unwrap()]);
        assert!(shown.reads_as.unwrap().contains("63"));
        assert_eq!(shown.screen.preview.unwrap().text, "(Vale, 2024, p. 63)");
        assert_eq!(citation.result().text, "(Vale, 2024, p. 63)");
    }

    #[test]
    fn a_page_typed_on_a_repeat_wins_over_the_first_mentions_proposal() {
        let (_dir, engine) = two_books();
        let mut picker = session(&engine, "apa");
        let query = "lanterns; lanterns, p. 63;";
        act(&mut picker, &engine, json!({"intent":"type","query":query}));
        picker.found.as_mut().unwrap().segments[0].proposed = Some(locator("42"));
        let shown = picker.state(&engine);
        let sent = act(&mut picker, &engine, press(&shown, false, false));
        assert_eq!(page(&shown), Some("63"));
        assert_eq!(shown.screen.preview.unwrap().text, "(Vale, 2024, p. 63)");
        assert_eq!(delivered(&engine, &sent).result().text, "(Vale, 2024, p. 63)");
    }

    fn add_suggested_page(engine: &Engine) -> PickerSession {
        let mut picker = session(engine, "apa");
        let typed = act(&mut picker, engine, json!({"intent":"type","query":"lanterns"}));
        propose(&mut picker, &typed.highlight.unwrap(), Some("42"));
        let shown = picker.state(engine);
        let added = act(&mut picker, engine, json!({"intent":"add","shown":shown.revision}));
        assert_eq!(page(&added), Some("42"));
        picker
    }

    #[test]
    fn seeing_a_suggested_page_still_allows_a_typed_page_to_replace_it() {
        let (_dir, engine) = two_books();
        let mut picker = add_suggested_page(&engine);
        let shown = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns, p. 63"}));
        assert_eq!(page(&shown), Some("63"));
        let sent = act(&mut picker, &engine, json!({"intent":"enter","run_action":true}));
        assert_eq!(delivered(&engine, &sent).result().text, "(Vale, 2024, p. 63)");
    }

    #[test]
    fn return_accepts_a_typed_page_equal_to_an_added_suggestion_before_redraw() {
        let (_dir, engine) = two_books();
        let mut picker = add_suggested_page(&engine);
        act(&mut picker, &engine, json!({"intent":"type","query":"lanterns, p. 42"}));
        let sent = act(&mut picker, &engine, json!({"intent":"enter","run_action":true}));
        assert_eq!(delivered(&engine, &sent).result().text, "(Vale, 2024, p. 42)");
    }

    #[test]
    fn add_keeps_the_first_typed_page_after_a_trailing_semicolon() {
        let (_dir, engine) = two_books();
        let mut picker = add_suggested_page(&engine);
        let query = "lanterns, p. 17; lanterns, p. 63;";
        act(&mut picker, &engine, json!({"intent":"type","query":query}));
        let added = act(&mut picker, &engine, json!({"intent":"add"}));
        assert!(added.query.is_empty());
        assert_eq!(page(&added), Some("17"));
        let sent = act(&mut picker, &engine, json!({"intent":"enter","run_action":true}));
        assert_eq!(delivered(&engine, &sent).result().text, "(Vale, 2024, p. 17)");
    }

    #[test]
    fn typing_the_suggested_page_keeps_it_through_undo_and_draft_restore() {
        let (_dir, engine) = two_books();
        let mut picker = add_suggested_page(&engine);
        act(&mut picker, &engine, json!({"intent":"type","query":"lanterns, p. 42"}));
        let added = act(&mut picker, &engine, json!({"intent":"add"}));
        assert_eq!(page(&added), Some("42"));
        let saved = serde_json::to_string(&picker.draft()).unwrap();
        let later =
            |picker: &mut PickerSession| act(picker, &engine, json!({"intent":"type","query":"lanterns, p. 63"}));
        let direct = later(&mut picker);
        act(&mut picker, &engine, json!({"intent":"type","query":""}));
        let item = &added.citation[0].row.id;
        let removed = act(&mut picker, &engine, json!({"intent":"remove","item":item}));
        assert!(removed.citation.is_empty());
        let back = act(&mut picker, &engine, json!({"intent":"undo"}));
        assert_eq!(page(&back), Some("42"));
        let undone = later(&mut picker);

        let mut picker = session(&engine, "apa");
        picker.restore_citation(&engine, serde_json::from_str(&saved).unwrap());
        let restored = later(&mut picker);
        assert_eq!([page(&direct), page(&undone), page(&restored)], [Some("42"); 3]);
    }

    #[test]
    fn an_added_page_is_the_persons_once_they_change_it() {
        let (_dir, engine) = two_books();
        let mut picker = session(&engine, "apa");
        let typed = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
        let item = typed.highlight.clone().unwrap();
        propose(&mut picker, &item, Some("37"));
        let shown = picker.state(&engine);
        let added = act(&mut picker, &engine, json!({"intent":"add"}));
        assert_eq!(page(&added), Some("37"));
        // The page was beside the row, so a Return typed right behind Add still counts.
        assert!(act(&mut picker, &engine, press(&shown, false, false)).deliver.is_some());

        let removed = act(&mut picker, &engine, json!({"intent":"remove","item":item}));
        assert!(removed.citation.is_empty());
        let back = act(&mut picker, &engine, json!({"intent":"undo"}));
        assert_eq!(page(&back), Some("37"), "Undo keeps an added page");

        let target = serde_json::to_value(&back.citation[0].edit_target).unwrap();
        let details = json!({"locator":{"term":"page","value":"51"}});
        let edited = act(
            &mut picker,
            &engine,
            json!({"intent":"details","target":target,"details":details}),
        );
        assert_eq!(page(&edited), Some("51"));
        assert!(act(&mut picker, &engine, press(&shown, false, false)).deliver.is_some());
    }

    #[test]
    fn return_after_new_words_shows_the_best_match_before_it_cites() {
        let (_dir, engine) = two_books();
        for pane in [false, true] {
            let mut picker = session(&engine, "apa");
            picker.presentation.word_pane = pane;
            let shown = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
            let next = act(&mut picker, &engine, json!({"intent":"type","query":"bridges"}));
            assert_ne!(shown.highlight, next.highlight);
            let early = press(&shown, pane, false);
            let first = act(&mut picker, &engine, early);
            assert!(first.deliver.is_none());
            let sent = act(&mut picker, &engine, press(&first, pane, false));
            assert!(sent.deliver.is_some());
            assert_eq!(sent.citation[0].row.id, next.citation[0].row.id);
        }
    }

    #[test]
    fn repeating_a_paper_with_an_ambiguous_locator_needs_a_choice() {
        let (_dir, engine) = library(vec![
            json!({"id":"vale", "title":"Imaginary lanterns", "type":"book"}),
            json!({"id":"fen", "title":"Imaginary bridges", "type":"book"}),
        ]);
        let mut picker = session(&engine, "apa");
        act(&mut picker, &engine, json!({"intent":"type","query":"imaginary"}));
        let first = picker.rows().next().unwrap().title.clone();
        let query = format!("{first}; imaginary, p. 63");
        let shown = act(&mut picker, &engine, json!({"intent":"type","query":query}));
        assert_eq!(shown.citation.len(), 1);
        assert_eq!(page(&shown), Some("63"));
        let sent = act(&mut picker, &engine, press(&shown, false, false));
        assert!(sent.deliver.is_some());
        assert_eq!(page(&sent), Some("63"));
    }

    #[test]
    fn typing_and_adding_the_proposed_page_makes_it_the_persons_own() {
        let (_dir, engine) = two_books();
        let mut picker = session(&engine, "apa");
        let typed = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
        propose(&mut picker, &typed.highlight.unwrap(), Some("42"));
        let shown = picker.state(&engine);
        act(&mut picker, &engine, json!({"intent":"add","shown":shown.revision}));
        act(&mut picker, &engine, json!({"intent":"type","query":"lanterns, p. 42"}));
        let added = act(&mut picker, &engine, json!({"intent":"add"}));
        assert_eq!(page(&added), Some("42"));
        let again = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns, p. 63"}));
        assert_eq!(page(&again), Some("42"));
    }

    #[test]
    fn typing_that_changes_the_selected_paper_shows_the_new_page_before_delivery() {
        let (_dir, engine) = library(vec![
            json!({"id":"vale", "title":"Imaginary lanterns", "type":"book"}),
            json!({"id":"fen", "title":"Imaginary bridges", "type":"book"}),
        ]);
        for next in [None, Some("57")] {
            let mut picker = session(&engine, "apa");
            act(&mut picker, &engine, json!({"intent":"type","query":"imaginary"}));
            let rows: Vec<_> = picker.rows().cloned().collect();
            propose(&mut picker, &rows[0].id, Some("42"));
            propose(&mut picker, &rows[1].id, next);
            let shown = picker.state(&engine);
            assert_eq!(page(&shown), Some("42"));
            act(&mut picker, &engine, json!({"intent":"type","query":rows[1].title}));
            propose(&mut picker, &rows[1].id, next);
            let changed = act(&mut picker, &engine, press(&shown, false, false));
            assert_eq!(changed.highlight.as_ref(), Some(&rows[1].id));
            assert!(changed.deliver.is_none());
            assert_eq!(page(&changed), next);
            let sent = act(&mut picker, &engine, press(&changed, false, false));
            assert!(sent.deliver.is_some());
            assert_eq!(page(&sent), next);
        }
    }

    #[test]
    fn adding_then_typing_before_redraw_keeps_the_page_on_the_first_work() {
        let (_dir, engine) = two_books();
        let mut picker = session(&engine, "apa");
        let first = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
        propose(&mut picker, first.highlight.as_ref().unwrap(), Some("42"));
        let shown = picker.state(&engine);
        act(&mut picker, &engine, json!({"intent":"add","shown":shown.revision}));
        act(&mut picker, &engine, json!({"intent":"type","query":"bridges"}));
        let early = act(&mut picker, &engine, press(&shown, false, false));
        assert!(early.deliver.is_none(), "the second work was not on screen");
        let sent = act(&mut picker, &engine, press(&early, false, false));
        assert!(sent.deliver.is_some());
        assert_eq!(sent.citation.len(), 2);
        // The style orders them by title.
        for entry in &sent.citation {
            let locator = entry.details.locator.as_ref().map(|page| page.value.as_str());
            let first = entry.row.id == shown.citation[0].row.id;
            assert_eq!(locator, first.then_some("42"));
        }
    }

    #[test]
    fn dragging_or_copying_an_unselected_row_uses_its_own_page() {
        let (_dir, engine) = library(vec![
            json!({"id":"vale", "title":"Imaginary lanterns", "type":"book"}),
            json!({"id":"fen", "title":"Imaginary bridges", "type":"book"}),
        ]);
        let mut picker = session(&engine, "apa");
        act(&mut picker, &engine, json!({"intent":"type","query":"imaginary"}));
        let rows: Vec<_> = picker.rows().map(|row| row.id.clone()).collect();
        propose(&mut picker, &rows[0], Some("12"));
        propose(&mut picker, &rows[1], Some("37"));
        let shown = picker.state(&engine);
        assert_eq!(page(&shown), Some("12"));
        let item = rows[1].clone();
        let content = picker
            .drag(
                &engine,
                PickerDragRequest {
                    revision: shown.revision,
                    item: Some(item.clone()),
                },
            )
            .unwrap();
        assert!(content.text.contains("37"), "{}", content.text);
        let copy = picker
            .act(
                &engine,
                PickerIntent::RowAction {
                    item,
                    action: PickerRowAction::CopyCitation,
                },
            )
            .unwrap();
        assert_eq!(copy.effect, Some(PickerEffect::CopyCitation { content }));
    }

    #[test]
    fn delayed_adds_wait_for_an_unseen_highlight_page() {
        let (_dir, engine) = library(vec![
            json!({"id":"vale", "title":"Imaginary lanterns", "type":"book"}),
            json!({"id":"fen", "title":"Imaginary bridges", "type":"book"}),
        ]);
        let mut picker = session(&engine, "apa");
        let empty = picker.state(&engine);
        let found = act(&mut picker, &engine, json!({"intent":"type","query":"imaginary"}));
        let second = &found.screen.sections[0].rows[1].id;
        propose(&mut picker, second, Some("37"));
        let down = act(
            &mut picker,
            &engine,
            json!({"intent":"move","step":1,"shown":empty.revision}),
        );
        assert_eq!(page(&down), Some("37"));
        let queued = act(&mut picker, &engine, json!({"intent":"add","shown":empty.revision}));
        assert!(!queued.citation[0].added);
        let seen = act(&mut picker, &engine, json!({"intent":"add","shown":down.revision}));
        assert!(seen.citation[0].added);
        assert_eq!(page(&seen), Some("37"));
    }

    #[test]
    fn a_row_moved_to_brings_the_page_that_was_beside_it() {
        let (_dir, engine) = library(vec![
            json!({"id":"vale", "title":"Imaginary lanterns", "type":"book"}),
            json!({"id":"fen", "title":"Imaginary bridges", "type":"book"}),
        ]);
        let mut picker = session(&engine, "apa");
        let typed = act(&mut picker, &engine, json!({"intent":"type","query":"imaginary"}));
        let rows: Vec<_> = picker.rows().map(|row| row.id.clone()).collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(typed.highlight.as_ref(), Some(&rows[0]));
        propose(&mut picker, &rows[0], Some("12"));
        propose(&mut picker, &rows[1], Some("37"));
        let shown = picker.state(&engine);
        assert_eq!(page(&shown), Some("12"));
        act(&mut picker, &engine, json!({"intent":"move","step":1}));
        let sent = act(&mut picker, &engine, press(&shown, false, false));
        assert_eq!((page(&sent), sent.highlight.as_ref()), (Some("37"), Some(&rows[1])));
        assert!(sent.deliver.is_some());
    }
}

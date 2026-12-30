//! A writing app owns the open document. The only way to it is the
//! connection that supplied this reading. A file name never opens one.
use super::*;
use std::collections::BTreeMap;

/// None at a name means it occurred twice or was unsafe to edit.
#[derive(Clone)]
pub(crate) struct Page {
    pub document: Document,
    pub marks: Vec<Fingerprint>,
    pub fields: BTreeMap<String, Option<Text>>,
}

impl Page {
    fn last(&self, book: &Logbook) -> Option<(Fingerprint, Record)> {
        book.undoable()
            .into_iter()
            .rev()
            .find(|(_, record)| matches!(record.change.steps.as_slice(), [step] if step.document == self.document))
    }

    /// Read-only. Never skip a blocked change and offer an older one.
    pub fn undo_offer(&self, settings: &Path) -> Option<Fingerprint> {
        let (id, record) = self.last(&Logbook::beside(settings))?;
        let seen = self.look(&record.change.steps[0]).ok()?;
        seen.now.iter().all(|state| *state == Now::After).then_some(id)
    }

    pub fn add(&mut self, name: String, text: Option<Text>) {
        self.fields.entry(name).and_modify(|held| *held = None).or_insert(text);
    }

    fn in_writer(&self) -> bool {
        matches!(self.document, Document::App { app, .. } if app == crate::FieldsApp::Libreoffice)
    }

    fn print(&self, name: &str) -> Result<Option<Fingerprint>, WriteError> {
        match self.fields.get(name) {
            Some(None) => Err(WriteProblem::Changed.into()),
            Some(Some(held)) => Ok(Some(held.print.clone())),
            None => Ok(None),
        }
    }

    pub fn look(&self, step: &Step) -> Result<Seen, WriteError> {
        if self.document != step.document {
            return Err(WriteProblem::Changed.into());
        }
        let now = step
            .edits
            .iter()
            .map(|edit| {
                let Ok(seen) = self.print(&edit.spot) else {
                    return Now::Changed;
                };
                let gone = seen.is_none();
                if seen.as_ref() == edit.before.as_ref().map(|side| &side.print) {
                    Now::Before
                } else if seen.as_ref() == edit.after.as_ref().map(|side| &side.print) {
                    Now::After
                } else {
                    // Word writes the mark last. While the old mark still stands,
                    // either the instruction or its result may have gone in first.
                    let parts = |side: &Option<Text>| {
                        serde_json::from_str::<(String, String, bool)>(side.as_ref()?.text.as_ref()?).ok()
                    };
                    if let Some(seen) = seen
                        && matches!(self.document, Document::App { app, .. } if app == crate::FieldsApp::Word)
                        && step.created.as_ref().is_some_and(|mark| self.marks.contains(mark))
                        && let Some((code, text, _)) = parts(&edit.before)
                        && let Some((new_code, new_text, note)) = parts(&edit.after)
                    {
                        let stands = |code: &str, text: &str| {
                            crate::word::field(code, text, note).is_ok_and(|field| field.print == seen)
                        };
                        if stands(&code, &new_text) {
                            return Now::Split(true);
                        }
                        if stands(&new_code, &text) {
                            return Now::Split(false);
                        }
                    }
                    if gone { Now::Gone } else { Now::Changed }
                }
            })
            .collect();
        Ok(Seen {
            now,
            marked: self.marks.contains(&step.mark),
        })
    }

    /// A new insertion also has to prove its cursor to the app.
    pub fn check(&self, order: &Order<'_>) -> Result<(), WriteError> {
        for m in order.moves(&self.document)? {
            let side = if m.back { &m.edit.after } else { &m.edit.before };
            if self.print(&m.edit.spot)?.as_ref() != side.as_ref().map(|text| &text.print) {
                return Err(WriteProblem::Changed.into());
            }
        }
        Ok(())
    }
}

/// Compare this reading again in the app before changing anything.
/// Write the mark last and read the result from the same open document.
pub(crate) type Client<'a> = dyn Fn(Option<(&Page, &Order<'_>)>) -> Result<Page, WriteError> + 'a;

pub(crate) struct Connected<'a> {
    pub document: &'a Document,
    pub client: Box<Client<'a>>,
}

pub(crate) fn mark() -> Fingerprint {
    Fingerprint::of_bytes(Proposals::new_id().as_bytes())
}

impl Carrier for Connected<'_> {
    fn settle(&self, _: &Locked) -> Result<(), WriteError> {
        Ok(())
    }

    fn look(&self, step: &Step) -> Result<Seen, WriteError> {
        (self.client)(None)?.look(step)
    }

    fn print(&self, spot: &str) -> Result<Option<Fingerprint>, WriteError> {
        let page = (self.client)(None)?;
        if &page.document != self.document {
            return Err(WriteProblem::Changed.into());
        }
        page.print(spot)
    }

    fn review(&self, _: &Proposals, _: &[Move<'_>], _: &[&Path]) -> Result<Review, WriteError> {
        Ok(Review {
            input: None,
            mark: mark(),
            needed: vec![],
        })
    }

    fn carry_out(
        &self,
        order: &Order<'_>,
        check: &dyn Fn(Option<Staged>) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        let page = (self.client)(None)?;
        page.check(order)?;
        check(None)?;
        let next = (self.client)(Some((&page, order)))?;
        let moves = order.moves(&next.document)?;
        let done = moves.iter().all(|m| {
            let side = if m.back { &m.edit.before } else { &m.edit.after };
            next.print(&m.edit.spot)
                .is_ok_and(|seen| seen.as_ref() == side.as_ref().map(|text| &text.print))
        });
        if !done || !next.marks.contains(order.mark) {
            return Err(WriteProblem::NotWritten.into());
        }
        Ok(())
    }
}

/// Apps which can only ask receive their order and report back on a later
/// turn. Only the open record, never a second copy, survives a disconnect.
pub(crate) struct Pending {
    book: Logbook,
    permit: Permit,
    _alone: Option<Locked>,
}

/// Writer's changes hold the writers' lock from the record to the last look.
fn alone(settings: &Path, page: &Page) -> Result<Option<Locked>, WriteError> {
    let writer = page.in_writer();
    writer.then(|| Proposals::beside(settings).lock()).transpose()
}

pub(crate) enum Reversal<T> {
    Ready(Box<Pending>, T),
    Left(Vec<Claim>),
}

impl Pending {
    pub fn start(settings: &Path, page: &Page, step: Step, action: &str) -> Result<Self, WriteError> {
        let book = Logbook::beside(settings);
        if step.edits.is_empty() || page.look(&step)?.now.iter().any(|n| *n != Now::Before) {
            return Err(WriteProblem::Changed.into());
        }
        let alone = alone(settings, page)?;
        if book.reconnect(page, alone.as_ref())? {
            return Err(WriteProblem::Changed.into());
        }
        let change = Change::by_person(action, step.document.place(), vec![step])?;
        let id = book.begin(change)?;
        let permit = book.start(&id, 0)?;
        permit.check()?;
        Ok(Self {
            book,
            permit,
            _alone: alone,
        })
    }

    pub fn back<T>(
        settings: &Path,
        page: &Page,
        named: Option<&Fingerprint>,
        prepare: impl FnOnce(&Step, &[super::Edit]) -> Option<T>,
    ) -> Result<Reversal<T>, WriteError> {
        let book = Logbook::beside(settings);
        let alone = alone(settings, page)?;
        book.reconnect(page, alone.as_ref())?;
        let (id, mut record) = page.last(&book).ok_or(WriteProblem::NothingToUndo)?;
        if named.is_some_and(|name| *name != id) {
            return Err(WriteProblem::Changed.into());
        }
        let was = record.states.clone();
        Logbook::plan_undo(
            &Proposals::beside(settings),
            Some(&|_| Ok(page.clone())),
            &Cancellation::default(),
            &mut record,
            |_| true,
        )?;
        let mut step = record.asked(0);
        let mut states = record.states[0].iter();
        step.edits.retain(|_| states.next() == Some(&State::TakingBack));
        let Some(inverse) = (!step.edits.is_empty())
            .then(|| prepare(&step, &record.change.steps[0].edits))
            .flatten()
        else {
            for state in &mut record.states[0] {
                if *state == State::TakingBack {
                    *state = State::Left(Why::Changed);
                }
            }
            let claims = record.change.steps[0]
                .edits
                .iter()
                .zip(&record.states[0])
                .zip(&was[0])
                .filter(|(_, state)| state.stands())
                .map(|((edit, state), _)| state.claim(&page.document, edit))
                .collect();
            book.start_back(&id, &record, &was)?;
            let _turn = book.turn()?;
            book.close(&id);
            return Ok(Reversal::Left(claims));
        };
        let permit = permit(&id, &record, 0, true)?;
        book.start_back(&id, &record, &was)?;
        permit.check()?;
        let pending = Self {
            book,
            permit,
            _alone: alone,
        };
        Ok(Reversal::Ready(Box::new(pending), inverse))
    }

    pub fn until(&self) -> u64 {
        self.permit.until / 1_000_000
    }

    pub fn left(self) -> Result<Vec<Claim>, WriteError> {
        let record = self.book.record(&self.permit.change).ok_or(WriteProblem::Changed)?;
        let step = &record.change.steps[0];
        let left = State::Left(Why::Changed);
        self.book.became(&self.permit, |_| left.clone())?;
        Ok(step
            .edits
            .iter()
            .zip(&record.states[0])
            .filter(|(_, s)| s.open() || s.stands())
            .map(|(e, s)| {
                if s.open() {
                    left.claim(&step.document, e)
                } else {
                    s.claim(&step.document, e)
                }
            })
            .collect())
    }

    pub fn confirmed(self, confirmed: bool) -> Result<(), WriteError> {
        self.permit.check()?;
        self.book
            .became(&self.permit, |_| if confirmed { State::Done } else { State::Unknown })?;
        if confirmed {
            Ok(())
        } else {
            Err(WriteProblem::NotWritten.into())
        }
    }

    pub fn finish(self, page: &Page) -> Result<Vec<Claim>, WriteError> {
        let record = self.book.record(&self.permit.change).ok_or(WriteProblem::Changed)?;
        let step = &record.asked(0);
        let seen = page.look(step)?;
        let states = came(step, &record.states[0], &seen);
        self.book.became(&self.permit, |at| states[at].clone())?;
        // Name what went away on Undo of an insertion. Restoring the
        // numbering of later citations did not remove them.
        let removed = states
            .iter()
            .zip(&step.edits)
            .zip(&record.states[0])
            .any(|((s, e), was)| *was == State::TakingBack && *s == State::TakenBack && e.before.is_none());
        Ok(states
            .iter()
            .zip(&step.edits)
            .zip(&record.states[0])
            .filter(|(_, was)| was.open() || matches!(was, State::Left(_)))
            .filter(|((state, edit), _)| !removed || **state != State::TakenBack || edit.before.is_none())
            .map(|((state, edit), _)| state.claim(&step.document, edit))
            .collect())
    }
}

impl Logbook {
    /// An answer can still arrive while a permit runs. A competing pane
    /// must wait. Once it expires only a new reading can settle the step.
    /// In Writer whoever has the lock knows that the Ibis before it is gone,
    /// and Writer reads only after it took back what that Ibis had begun.
    /// Return true if a Word field still stands halfway through its write.
    pub fn reconnect(&self, page: &Page, alone: Option<&Locked>) -> Result<bool, WriteError> {
        let ended = alone.is_some() && page.in_writer();
        let _turn = self.turn()?;
        let mut inventory = self.scan()?;
        for (id, record) in inventory.open {
            let [step] = record.change.steps.as_slice() else {
                continue;
            };
            if step.document != page.document {
                continue;
            }
            if !ended && now() <= record.at.saturating_add(step.limit().as_nanos() as u64) {
                return Err(WriteProblem::Changed.into());
            }
            let path = self.dir.join(format!("{OPEN}{}", id.as_str()));
            let bytes = std::fs::read(&path).map_err(|_| WriteProblem::NotSaved)?;
            making::finish_line(&path, &bytes).map_err(|_| WriteProblem::NotSaved)?;
            let step = record.asked(0);
            let states = came(&step, &record.states[0], &page.look(&step)?);
            if states.iter().any(|s| matches!(s, State::Interrupted(_))) {
                inventory.interrupted.push(id.clone());
            }
            self.add(&id, &said(0, states), true)?;
            self.close(&id);
        }
        Ok(inventory.interrupted.iter().any(|id| {
            let Some(record) = self.record(id) else { return false };
            let [step] = record.change.steps.as_slice() else {
                return false;
            };
            page.look(step).is_ok_and(|seen| {
                seen.now
                    .iter()
                    .zip(&record.states[0])
                    .any(|(now, state)| matches!((now, state), (Now::Split(a), State::Interrupted(b)) if a == b))
            })
        }))
    }
}

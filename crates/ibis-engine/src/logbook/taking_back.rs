//! Ask what still stands and who still needs it before taking anything back.
use super::*;

pub(super) struct UndoPlan {
    inputs: Vec<Option<bib::Input>>,
    basis: Option<PathBuf>,
}

impl Logbook {
    /// Take the change back, from its last step to its first, as far as it
    /// still stands and nothing needs it. Says what became of each spot that
    /// still stood, as far as the record knew.
    pub fn undo(&self, files: &Locked, id: &Fingerprint, cancel: &Cancellation) -> Result<Vec<Claim>, WriteError> {
        self.undo_in(files, None, id, cancel)
    }

    pub fn undo_in(
        &self,
        files: &Locked,
        client: Option<&app::Client<'_>>,
        id: &Fingerprint,
        cancel: &Cancellation,
    ) -> Result<Vec<Claim>, WriteError> {
        self.known()?;
        let undoable = |record: &Record| !record.under_way() && record.undoable();
        let record = self.record(id).ok_or(WriteProblem::NothingToUndo)?;
        if !undoable(&record) {
            return Err(if record.under_way() {
                WriteProblem::Changed
            } else {
                WriteProblem::NothingToUndo
            }
            .into());
        }
        if !record.change.renamed.is_empty() {
            let [step] = record.change.steps.as_slice() else {
                return Err(WriteProblem::Invalid.into());
            };
            let path = step.document.file().ok_or(WriteProblem::Invalid)?;
            let seen = step.document.connected(client)?.look(step)?;
            let names = record
                .change
                .renamed
                .iter()
                .filter(|(file, _)| {
                    step.edits
                        .iter()
                        .zip(&record.states[0])
                        .zip(&seen.now)
                        .any(|((edit, state), now)| {
                            state.stands() && *now == Now::After && (edit.spot.is_empty() || edit.spot == file.key)
                        })
                })
                .cloned()
                .collect::<Vec<_>>();
            if names.is_empty() {
                return Err(WriteError::naming(
                    WriteProblem::Changed,
                    record.change.renamed.iter().map(|(file, _)| file.to.as_str()),
                ));
            }
            crate::write::files::check_named(path, &names, cancel)?;
        }
        // Ask who still cites a carried paper only once its text is back.
        // A stop between the two leaves every cited paper in place.
        if matches!(record.change.undo, Undo::List { .. })
            && record.change.steps.len() > 1
            && matches!(record.change.steps[0].document, Document::Bib { .. })
        {
            let text = self.take_back(files, client, id, cancel, record, |doc| {
                matches!(doc, Document::Text { .. })
            })?;
            let Some(list) = self.record(id).filter(undoable) else {
                return Ok(text);
            };
            let bib = |doc: &Document| matches!(doc, Document::Bib { .. });
            let remaining = list
                .change
                .steps
                .iter()
                .zip(&list.states)
                .filter(|(step, _)| bib(&step.document))
                .flat_map(|(step, states)| {
                    step.edits
                        .iter()
                        .zip(states)
                        .filter(|(edit, state)| state.stands() && edit.has_way_back())
                        .map(|(edit, _)| State::Left(Why::CantTell(None)).claim(&step.document, edit))
                })
                .collect::<Vec<_>>();
            let mut claims = match self.take_back(files, client, id, cancel, list, bib) {
                Ok(claims) => claims,
                Err(_) if !Claim::none_back(&text) => remaining,
                Err(error) => return Err(error),
            };
            claims.extend(text);
            return Ok(claims);
        }
        self.take_back(files, client, id, cancel, record, |_| true)
    }

    pub(super) fn plan_undo(
        files: &Proposals,
        client: Option<&app::Client<'_>>,
        cancel: &Cancellation,
        record: &mut Record,
        include: impl Fn(&Document) -> bool,
    ) -> Result<UndoPlan, WriteError> {
        let ours = |edit: &Edit, state: &State| state.stands() && edit.has_way_back();
        let was = record.states.clone();
        let steps = &record.change.steps;
        let mut marks = vec![None; steps.len()];
        record.originals = steps
            .iter()
            .map(|step| step.document.file().and_then(file::identity))
            .collect();
        let mut inputs = vec![None; steps.len()];
        // Only an unchanged draft naming the original list alone is independent of the copy.
        // A text that got papers with copied lines, and reads as it did before, needs none of them:
        // it already cited them without having them.
        let basis = match steps.as_slice() {
            _ if matches!(record.change.undo, Undo::List { .. }) => match &record.change.undo {
                Undo::List { paper: Some(paper), .. } if as_before(steps, paper) => Some(paper.as_path()),
                _ => None,
            },
            [step] if record.change.undo == Undo::Copy && relied(steps, 0, &[]).is_ok() => {
                match step.relies.as_slice() {
                    [
                        Relied {
                            document: Document::Bib { path: source },
                            ..
                        },
                        Relied {
                            document: Document::Text { path },
                            print,
                            ..
                        },
                    ] => {
                        let named =
                            crate::service::document::sibling_bibliography(&crate::chosen::Chosen::saved(path), cancel);
                        named
                            .filter(|(file, seen)| file == source && Some(seen) == print.as_ref())
                            .map(|_| path.as_path())
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        for (at, step) in steps.iter().enumerate().rev() {
            if !include(&step.document) || !step.edits.iter().zip(&was[at]).any(|(edit, state)| ours(edit, state)) {
                continue;
            }
            let carrier = step.document.connected(client)?;
            let now = match carrier.look(step) {
                Ok(seen) => seen.now,
                Err(_) if steps.len() > 1 => {
                    for (edit, state) in step.edits.iter().zip(&mut record.states[at]) {
                        if ours(edit, state) {
                            *state = State::Left(Why::CantTell(Some(step.document.place())));
                        }
                    }
                    continue;
                }
                Err(error) => return Err(error),
            };
            for (place, now) in now.into_iter().enumerate() {
                if !ours(&step.edits[place], &was[at][place]) {
                    continue;
                }
                let mut later = steps.iter().zip(&record.states).skip(at + 1);
                let needed = later.find_map(|(step, states)| {
                    let mut edits = step.edits.iter().zip(states);
                    let (_, state) = edits.find(|(edit, state)| {
                        (state.stands() || **state == State::Unknown) && edit.needs.contains(&(at, place))
                    })?;
                    let name = step.document.place();
                    Some(if *state == State::Unknown {
                        Why::CantTell(Some(name))
                    } else {
                        Why::Used(name)
                    })
                });
                let renamed = matches!((now, &step.document), (Now::Before | Now::Gone, Document::Bib { .. }))
                    && (step.document.file()).is_some_and(|path| super::bib::renamed(path, &step.edits[place]));
                let now = if renamed { Now::Changed } else { now };
                record.states[at][place] = match (now, needed) {
                    (Now::Before, _) => State::Gone,
                    // An addition is over. What Ibis changed can still come back with an older copy.
                    (Now::Gone, _) if step.edits[place].before.is_none() => State::Gone,
                    (Now::Gone, _) => State::Left(Why::Gone),
                    (Now::Split(result), None) if was[at][place] == State::Interrupted(result) => State::TakingBack,
                    _ if matches!(was[at][place], State::Interrupted(_)) => was[at][place].clone(),
                    (Now::Split(_) | Now::Changed, _) => State::Left(Why::Changed),
                    (Now::After, Some(why)) => State::Left(why),
                    (Now::After, None) => State::TakingBack,
                };
            }
            // One that stays can need another.
            loop {
                let states = record.states[at].iter().enumerate();
                let going = states.filter(|(_, state)| **state == State::TakingBack);
                let going: Vec<_> = going.map(|(place, _)| place).collect();
                if going.is_empty() {
                    break;
                }
                let moves: Vec<_> = going
                    .iter()
                    .map(|place| Move {
                        edit: &step.edits[*place],
                        back: true,
                    })
                    .collect();
                let needed = match carrier.review(files, &moves, basis.as_slice()) {
                    Ok(review)
                        if matches!(step.document, Document::Bib { .. })
                            && review
                                .input
                                .as_ref()
                                .is_some_and(|input| Some(&input.file) != step.created.as_ref()) =>
                    {
                        (0..going.len()).map(|place| (place, Why::Changed)).collect()
                    }
                    Ok(review) if review.needed.is_empty() => {
                        marks[at] = Some(review.mark);
                        inputs[at] = review.input;
                        break;
                    }
                    Ok(review) => review.needed,
                    Err(_) => (0..going.len()).map(|place| (place, Why::CantTell(None))).collect(),
                };
                for (place, why) in needed {
                    record.states[at][going[place]] = State::Left(why);
                }
            }
        }
        record.back = marks;
        Ok(UndoPlan {
            inputs,
            basis: basis.map(Path::to_owned),
        })
    }

    pub(super) fn start_back(&self, id: &Fingerprint, record: &Record, was: &[Vec<State>]) -> Result<(), WriteError> {
        let _turn = self.turn()?;
        self.available(&record.change)?;
        // Someone can have added a line meanwhile.
        if self.record(id).is_none_or(|record| record.states != was) {
            return Err(WriteProblem::Changed.into());
        }
        let open = self.dir.join(format!("{OPEN}{}", id.as_str()));
        disk::rename(&self.place(id), &open).map_err(|_| WriteProblem::NotSaved)?;
        // The names and spots to go back to, which a finished one doesn't keep.
        if record.private {
            let mut record = record.clone();
            for step in &mut record.change.steps {
                step.staged = None;
            }
            return write(&open, &record);
        }
        let states = record.states.clone();

        self.add(
            id,
            &Line::Undo {
                states,
                marks: record.back.clone(),
                originals: record.originals.clone(),
                at: now(),
            },
            true,
        )
    }

    fn take_back(
        &self,
        files: &Locked,
        client: Option<&app::Client<'_>>,
        id: &Fingerprint,
        cancel: &Cancellation,
        mut record: Record,
        include: impl Fn(&Document) -> bool,
    ) -> Result<Vec<Claim>, WriteError> {
        let ours = |edit: &Edit, state: &State| state.stands() && edit.has_way_back();
        let was = record.states.clone();
        let steps = record.change.steps.clone();
        let UndoPlan { mut inputs, basis } = Self::plan_undo(files, client, cancel, &mut record, &include)?;
        let basis = basis.as_deref();
        self.start_back(id, &record, &was)?;
        for at in (0..steps.len()).rev() {
            let going = &record.states[at].clone();
            if !going.contains(&State::TakingBack) {
                continue;
            }
            let step = &record.asked(at);
            let carrier = step.document.connected(client)?;
            let permit = permit(id, &record, at, true)?;
            let mut order = step.order(&permit, going);
            order.input = inputs[at].take();
            let used = std::cell::RefCell::new(None);
            let sent = std::cell::Cell::new(false);
            let output = std::cell::Cell::new(None);
            let check = |staged: Option<Staged>| {
                if let Some(input) = &order.input
                    && input.drafts_changed(
                        step.document.file().ok_or(WriteProblem::Invalid)?,
                        order.temporary.get(),
                    )
                {
                    let skip: Vec<_> = basis
                        .into_iter()
                        .chain(order.temporary.get().map(PathBuf::as_path))
                        .collect();
                    let review = carrier.review(files, &order.moves, &skip)?;
                    used.replace(Some(review.needed));
                    return Err(WriteProblem::Changed.into());
                }
                match basis {
                    Some(paper) if matches!(record.change.undo, Undo::List { .. }) => {
                        if !as_before(&steps, paper) {
                            return Err(WriteProblem::Changed.into());
                        }
                    }
                    Some(_) => relied(&steps, at, &[])?,
                    None => {}
                }
                if let Some(staged) = staged {
                    let _turn = self.turn()?;
                    output.set(Some(staged.clone()));
                    self.add(id, &Line::Staged { step: at, staged }, true)?;
                }
                permit.check()?;
                cancel.check().map_err(|_| WriteProblem::Cancelled)?;
                sent.set(true);
                Ok(())
            };
            let Err(error) = file::carry(carrier.as_ref(), &order, &record.change.renamed, &check) else {
                // Not written down, the next look finds it. The person is told now.
                let _ = self.ended(&permit, State::Done);
                if let Some(path) = step.document.file() {
                    file::watch(path, Some(files));
                }
                let going = record.states[at].iter_mut().filter(|state| state.runs(true));
                going.for_each(|state| *state = State::TakenBack);
                continue;
            };
            if let Some(needed) = used.into_inner() {
                // Nothing in this staged file went in. Name only the actual users.
                let moving = record.states[at].iter_mut().filter(|state| state.runs(true));
                for (moving, state) in moving.enumerate() {
                    let why = needed.iter().find(|(i, _)| *i == moving).map(|(_, why)| why.clone());
                    *state = State::Left(why.unwrap_or(Why::CantTell(None)));
                }
                self.became(&permit, |i| record.states[at][i].clone())?;
                continue;
            }
            if !record.change.renamed.is_empty() && error.kind() == WriteProblem::NotPutBack {
                return Err(error);
            }
            if let Ok(seen) = carrier.look(step) {
                let mut step = step.clone();
                step.staged = output.take();
                let mut came = came(&step, going, &seen);
                if !sent.get() || error.kind().is_theirs() {
                    for (place, state) in going.iter().enumerate() {
                        if state.runs(true) && seen.now[place] == Now::Before {
                            came[place] = State::Gone;
                        }
                    }
                }
                let _ = self.became(&permit, |at| came[at].clone());
                record.states[at] = came;
            } else {
                // Leave it open on disk for recovery. Report what we know now,
                // including any document already taken back.
                for state in record.states[at].iter_mut().filter(|s| s.runs(true)) {
                    *state = State::Unknown;
                }
            }
            // An earlier try can have taken some back.
            let news = |(is, was): (&State, &State)| *is == State::TakenBack && is != was;
            if record.states[at].iter().zip(&was[at]).any(news)
                || going
                    .iter()
                    .zip(&record.states[at])
                    .all(|(before, after)| !before.runs(true) || *after == State::Gone)
            {
                continue;
            }
            // Nothing was sent for the steps before it.
            for before in 0..at {
                let skipped = self::permit(id, &record, before, true)?;
                let left = State::Left(Why::CantTell(Some(step.document.place())));
                let _ = self.became(&skipped, |_| left.clone());
                let going = record.states[before].iter_mut().filter(|state| state.runs(true));
                going.for_each(|state| *state = left.clone());
            }
            if !record.states.iter().flatten().zip(was.iter().flatten()).any(news) {
                return Err(error);
            }
            break;
        }
        let _turn = self.turn();
        self.close(id);
        let documents = steps.iter().flat_map(|step| step.edits.iter().map(|_| &step.document));
        let edits = record.edits().zip(was.iter().flatten()).zip(documents);
        let edits = edits.filter(|(((edit, _), was), document)| include(document) && ours(edit, was));
        let claims = edits
            .map(|(((edit, state), _), document)| {
                let claim = state.claim(document, edit);
                // The paper that got it still cites it, without it, as before.
                Claim {
                    folder_asked: claim.folder_asked && basis.is_none(),
                    ..claim
                }
            })
            .collect();
        Ok(claims)
    }
}

/// Whether the text at `paper` reads as it did when the change was planned.
fn as_before(steps: &[Step], paper: &Path) -> bool {
    let mut inputs = steps.iter().flat_map(|step| &step.relies);
    inputs
        .find(|input| matches!(&input.document, Document::Text { path } if path == paper))
        .is_some_and(|input| {
            let now = input.document.carrier().and_then(|text| text.print(&input.spot));
            input.print.is_some() && now.is_ok_and(|now| now == input.print)
        })
}

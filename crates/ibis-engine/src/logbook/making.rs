//! Record the plan, allow each write and settle interrupted changes.
use super::*;
use crate::catalogue::Notice;

impl Logbook {
    /// Write `change` down. When this returns, the disk has all of it, and its
    /// first step may start.
    pub fn begin(&self, change: Change) -> Result<Fingerprint, WriteError> {
        let _turn = self.turn()?;
        for (at, step) in change.steps.iter().enumerate() {
            let prior = &change.steps[..at];
            // A file is swapped once. A service can need several requests.
            if step.document.file().is_some() && store::overlaps(&step.document, prior)
                || step
                    .edits
                    .iter()
                    .flat_map(|edit| &edit.needs)
                    .any(|&(on, place)| prior.get(on).and_then(|s| s.edits.get(place)).is_none())
            {
                return Err(WriteProblem::Invalid.into());
            }
        }
        let latest = self.available(&change)?;
        let id = Fingerprint::of_bytes(format!("change {}", Proposals::new_id()).as_bytes());
        let mut record = Record {
            logbook: VERSION,
            // The clock can be put back. The newest change is still the last.
            at: now().max(latest.saturating_add(1)),
            states: change
                .steps
                .iter()
                .map(|step| vec![State::Planned; step.edits.len()])
                .collect(),
            change,
            back: Vec::new(),
            originals: Vec::new(),
            collection: None,
            warned: false,
            private: false,
        };
        record.private = self.history_off() && record.change.leaves_words();
        write(&self.dir.join(format!("{OPEN}{}", id.as_str())), &record)?;
        Ok(id)
    }

    /// Inspect the documents without holding the logbook turn. Reserve the
    /// step only if the same plan is still waiting when we take the turn.
    pub fn start(&self, id: &Fingerprint, step: usize) -> Result<Permit, WriteError> {
        let record = self.record(id).ok_or(WriteProblem::Changed)?;
        let states = record.states.get(step).ok_or(WriteProblem::Changed)?;
        if !states.iter().all(|state| *state == State::Planned)
            || record.states.iter().flatten().any(|state| state.runs(false))
        {
            return Err(WriteProblem::Changed.into());
        }
        relied(&record.change.steps, step, &record.states)?;
        required(&record.change.steps, step, &record.states)?;
        let _turn = self.turn()?;
        let inventory = self.scan()?;
        inventory.check(&record.change.steps)?;
        if !inventory
            .open
            .iter()
            .any(|(key, current)| key == id && current.states == record.states)
        {
            return Err(WriteProblem::Changed.into());
        }
        let mut record = record;
        record.states[step].fill(State::Started);
        let permit = permit(id, &record, step, false)?;
        self.add(id, &said(step, record.states[step].clone()), true)?;
        Ok(permit)
    }

    /// What became of all that `permit` allowed: done, not done or unknown. The
    /// steps that need it don't start without it. A late "done" leaves the
    /// step open until its document is read again. An answer
    /// without a permit that runs changes nothing.
    pub fn ended(&self, permit: &Permit, is: State) -> Result<(), WriteError> {
        let is = match (permit.back, is) {
            (_, State::Unknown) => State::Unknown,
            (false, State::Done) => State::Done,
            (false, State::NotDone) => State::NotDone,
            (true, State::Done) => State::TakenBack,
            (true, State::NotDone) => State::Done,
            _ => return Err(WriteProblem::Invalid.into()),
        };
        self.became(permit, |_| is.clone())
    }

    /// The same, with an answer for each edit by its place in the step.
    pub(super) fn became(&self, permit: &Permit, is: impl Fn(usize) -> State) -> Result<(), WriteError> {
        let _turn = self.turn()?;
        let id = &permit.change;
        let mut record = self.record(id).ok_or(WriteProblem::Changed)?;
        let steps = &record.change.steps;
        let here = steps
            .get(permit.step)
            .is_some_and(|step| step.document == permit.document);
        if !here || !record.states[permit.step].iter().any(|state| state.runs(permit.back)) {
            return Err(WriteProblem::Changed.into());
        }
        if self::permit(id, &record, permit.step, permit.back)?.proof != permit.proof {
            return Err(WriteProblem::Changed.into());
        }
        let late = permit.check().is_err();
        let mut states = record.states[permit.step].clone();
        for (at, state) in states
            .iter_mut()
            .enumerate()
            .filter(|(_, state)| state.runs(permit.back))
        {
            *state = is(at);
        }
        let claims = if permit.back { State::TakenBack } else { State::Done };
        let remote = matches!(
            permit.document,
            Document::App { .. } | Document::Zotero { .. } | Document::Upload { .. }
        );
        let expired = late && states.contains(&claims);
        if remote && expired {
            states.fill(State::Unknown);
        }
        // A slow exchange may outlive the permit. The reply proves nothing
        // then. Read the file as after a stop before offering Undo.
        let _again;
        if expired && !remote {
            let step = record.asked(permit.step);
            if step.staged.is_none() {
                return Ok(());
            }
            drop(_turn);
            let seen = step.document.carrier()?.look(&step)?;
            if came(&step, &record.states[permit.step], &seen) != states {
                return Ok(());
            }
            _again = self.turn()?;
            let current = self.record(id).ok_or(WriteProblem::Changed)?;
            if current.states != record.states || current.asked(permit.step) != step {
                return Err(WriteProblem::Changed.into());
            }
        }
        self.add(id, &said(permit.step, states.clone()), remote)?;
        record.states[permit.step] = states;
        for at in permit.step + 1..steps.len() {
            let missing = |(on, edit): &(usize, usize)| match record.states[*on][*edit] {
                State::Done => false,
                State::Planned | State::Started => *on == permit.step,
                _ => true,
            };
            let missing = steps[at].edits.iter().flat_map(|edit| &edit.needs).any(missing);
            if !permit.back && record.states[at].contains(&State::Planned) && missing {
                record.states[at].fill(State::NotDone);
                self.add(id, &said(at, record.states[at].clone()), false)?;
            }
        }
        self.close(id);
        if expired && remote {
            return Err(WriteProblem::NotWritten.into());
        }
        Ok(())
    }

    /// Make the change in files, which nobody else of Ibis writes to while the
    /// caller has `files`. `check` is the caller's last look. When one spot
    /// differs, nothing starts. When one differs later, what doesn't need it
    /// goes on, and the record says what became of each step. An error means
    /// that nothing was done.
    pub fn make(
        &self,
        files: &Locked,
        change: Change,
        check: &dyn Fn() -> Result<(), WriteError>,
    ) -> Result<Receipt, WriteError> {
        self.make_in(files, None, change, check)
    }

    pub fn make_in(
        &self,
        files: &Locked,
        client: Option<&app::Client<'_>>,
        mut change: Change,
        check: &dyn Fn() -> Result<(), WriteError>,
    ) -> Result<Receipt, WriteError> {
        self.known()?;
        for (at, step) in change.steps.iter().enumerate() {
            relied(&change.steps, at, &[])?;
            if step
                .document
                .connected(client)?
                .look(step)?
                .now
                .iter()
                .any(|now| *now != Now::Before)
            {
                return Err(WriteProblem::Changed.into());
            }
        }
        let renamed = change.renamed.clone();
        // A question can wait for days. Record what would be written now.
        for step in &mut change.steps {
            if step.document.file().is_some() {
                let moves: Vec<_> = step.edits.iter().map(|edit| Move { edit, back: false }).collect();
                let review = step.document.connected(client)?.review(files, &moves, &[])?;
                if !review.needed.is_empty() {
                    let users: std::collections::BTreeSet<_> = (review.needed.iter())
                        .filter_map(|(_, why)| match why {
                            Why::Used(by) | Why::CantTell(Some(by)) => Some(by.as_str()),
                            Why::Changed | Why::Gone | Why::CantTell(None) => None,
                        })
                        .collect();
                    return Err(WriteError::naming(WriteProblem::StillUsed, users.into_iter()));
                }
                step.mark = review.mark;
            }
        }
        let mut steps = change.steps.clone();
        let mut staged = Vec::new();
        if steps.len() > 1 {
            for step in &steps {
                staged.push(file::prepare(step)?);
            }
        }
        let id = self.begin(change)?;
        let planned = |step: &Step| vec![State::Planned; step.edits.len()];
        // What is known here, also where it can't be written down.
        let mut states: Vec<_> = steps.iter().map(planned).collect();
        for step in &steps {
            let free = |spot: &str| step.edits.iter().any(|edit| edit.spot == spot && edit.before.is_none());
            self.gone(&step.document, &free)?;
        }
        let mut problem = None;
        for at in 0..steps.len() {
            let step = &steps[at];
            let permit = match self.start(&id, at) {
                Ok(permit) => permit,
                Err(error) => {
                    problem.get_or_insert(error);
                    // Nothing was sent. It is so already when it needed one that didn't come.
                    let _turn = self.turn();
                    let _ = self.add(&id, &said(at, vec![State::NotDone; step.edits.len()]), false);
                    self.close(&id);
                    states[at].fill(State::NotDone);
                    continue;
                }
            };
            let carrier = step.document.connected(client)?;
            let sent = std::cell::Cell::new(false);
            let identity = std::cell::Cell::new(None);
            let last = |staged: Option<Staged>| {
                permit.check()?;
                relied(&steps, at, &states)?;
                check()?;
                required(&steps, at, &states)?;
                if let Some(staged) = staged {
                    let _turn = self.turn()?;
                    if staged.replaces.is_none() {
                        identity.set(Some(staged.file.clone()));
                    }
                    self.add(&id, &Line::Staged { step: at, staged }, true)?;
                }
                permit.check()?;
                sent.set(true);
                Ok(())
            };
            let started = vec![State::Started; step.edits.len()];
            let mut order = step.order(&permit, &started);
            let ready = staged.get_mut(at).and_then(Option::take);
            let send = || -> Result<(), WriteError> {
                if order.moves.iter().any(|m| m.edit.before.is_some()) {
                    let skip = ready.as_ref().map(|file| file.staged_path());
                    let review = carrier.review(files, &order.moves, skip.as_slice())?;
                    if !review.needed.is_empty() {
                        return Err(WriteProblem::Changed.into());
                    }
                    order.input = review.input;
                }
                order.staged.set(ready);
                file::carry(carrier.as_ref(), &order, &renamed, &last)?;
                if let Some(path) = step.document.file() {
                    file::watch(path, Some(files));
                }
                Ok(())
            };
            // Not written down, the next look finds it.
            let _ = match send() {
                Ok(()) => {
                    states[at].fill(State::Done);
                    self.ended(&permit, State::Done)
                }
                Err(error) => {
                    if !renamed.is_empty() && error.kind() == WriteProblem::NotPutBack {
                        // Recovery still has names to put right.
                        return Err(error);
                    }
                    let nothing = !sent.get() || error.kind().is_theirs();
                    problem.get_or_insert(error);
                    if nothing {
                        // The same words there now are someone else's.
                        let _ = self.ended(&permit, State::NotDone);
                        states[at].fill(State::NotDone);
                        continue;
                    }
                    // The file can hold it although the disk complained.
                    states[at].fill(State::Unknown);
                    let Some(record) = self.record(&id) else { continue };
                    let step = &record.change.steps[at];
                    let Ok(seen) = carrier.look(step) else { continue };
                    let came = came(step, &started, &seen);
                    states[at].clone_from(&came);
                    self.became(&permit, |at| came[at].clone())
                }
            };
            drop(carrier);
            steps[at].created = identity.take();
        }
        let all = || states.iter().flatten();
        if let Some(problem) = problem.filter(|_| !all().any(|state| *state == State::Done)) {
            if all().all(|state| *state == State::NotDone) {
                let _ = std::fs::remove_file(self.place(&id));
            }
            return Err(problem);
        }
        let edits = steps.iter().zip(&states).flat_map(|(step, states)| {
            let edits = step.edits.iter().zip(states);
            edits.map(|(edit, state)| state.claim(&step.document, edit))
        });
        Ok(Receipt {
            claims: edits.collect(),
            change: id,
        })
    }

    /// What earlier changes put at a spot of `document` that is `free` stands
    /// there no more. Their Undo must not take what comes there next for it.
    fn gone(&self, document: &Document, free: &dyn Fn(&str) -> bool) -> Result<(), WriteError> {
        let _turn = self.turn()?;
        for (id, mut record) in self.undoable() {
            let mut changed = false;
            for (step, states) in record.change.steps.iter_mut().zip(&mut record.states) {
                if step.document != *document {
                    continue;
                }
                for (edit, state) in step.edits.iter_mut().zip(states) {
                    if state.stands() && edit.has_way_back() && free(&edit.spot) {
                        *state = State::Gone;
                        edit.drop_text();
                        changed = true;
                    }
                }
            }
            if changed {
                write(&self.place(&id), &record)?;
            }
        }
        Ok(())
    }

    /// End what a stop left under way in files, by what stands there. Whoever
    /// has `files` knows that no program is still at it.
    pub fn settle(&self, files: &Locked) {
        self.settle_in(files, None)
    }

    pub fn settle_in(&self, files: &Locked, client: Option<&app::Client<'_>>) {
        let open: Vec<_> = self.places().into_iter().filter(|(_, _, open)| *open).collect();
        // Taken before the records are read, so none of them goes on meanwhile.
        let alone = (!open.is_empty()).then(|| files.alone_in_zotero()).flatten();
        for (id, path, _) in open {
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let record = match read(&bytes, true) {
                Read::Known(record) => record,
                Read::Newer => continue,
                Read::Damaged => {
                    files.damaged(&path);
                    continue;
                }
            };
            if record
                .change
                .steps
                .iter()
                .any(|step| matches!(step.document, Document::App { .. }) && step.document.connected(client).is_err())
            {
                continue;
            }
            let zotero = |step: &Step| matches!(step.document, Document::Zotero { .. });
            if alone.is_none() && record.change.steps.iter().any(zotero) {
                continue;
            }
            let Ok(_turn) = self.turn() else { return };
            // It may have ended since it was read.
            let uploads = |step: &Step| matches!(step.document, Document::Upload { .. });
            if record.change.steps.iter().any(uploads) && (self.is_uploading(&id) || !path.exists()) {
                continue;
            }
            if finish_line(&path, &bytes).is_err() {
                continue;
            }
            let ended = record.change.steps.iter().enumerate().try_for_each(|(at, _)| {
                let states = &record.states[at];
                let step = &record.asked(at);
                if !states.iter().any(|state| state.open()) {
                    return Ok(());
                }
                if states.iter().all(|state| *state == State::Planned) {
                    return self.add(&id, &said(at, vec![State::NotDone; states.len()]), false);
                }
                let mut is = if matches!(step.document, Document::Zotero { .. } | Document::Upload { .. }) {
                    states
                        .iter()
                        .map(|state| match state {
                            State::Planned => State::NotDone,
                            State::Started | State::TakingBack => State::Unknown,
                            other => other.clone(),
                        })
                        .collect()
                } else {
                    let carrier = step.document.connected(client)?;
                    carrier.settle(files)?;
                    if !record.change.renamed.is_empty() {
                        let path = step.document.file().ok_or(WriteProblem::Invalid)?;
                        if !file::recover_names(files, path, &record.change.renamed, record.warned)? {
                            if !record.warned {
                                self.add(&id, &Line::Warned, true)?;
                            }
                            return Err(WriteProblem::Changed.into());
                        }
                    }
                    came(step, states, &carrier.look(step)?)
                };
                if states.contains(&State::TakingBack)
                    && let Some(path) = step.document.file()
                {
                    let old = record.originals.get(at).and_then(Option::as_ref);
                    let same = old.is_some() && old == file::identity(path).as_ref();
                    for (was, now) in states.iter().zip(&mut is) {
                        // Undo swaps files. An edit in the original can still be put back.
                        if *was == State::TakingBack && !same && matches!(*now, State::Done | State::Left(Why::Changed))
                        {
                            *now = State::Unknown;
                        }
                    }
                }
                let undo = states.contains(&State::TakingBack);
                let claims: Vec<_> = step
                    .edits
                    .iter()
                    .zip(states)
                    .zip(&is)
                    .filter(|((_, was), now)| **was == State::TakingBack || **now == State::Unknown)
                    .map(|((edit, _), now)| now.claim(&step.document, edit))
                    .collect();
                if !claims.is_empty() {
                    files.report(Notice::File {
                        file: step.document.place(),
                        undo,
                        claims,
                    })?;
                }
                self.add(&id, &said(at, is), false)
            });
            if (ended.is_ok() || !record.warned)
                && let Some(current) = self.record(&id)
                && output::copies(files, &current).unwrap_or(false)
                && ended.is_err()
            {
                let _ = self.add(&id, &Line::Warned, true);
            }
            if ended.is_err()
                && !record.warned
                && matches!(record.change.undo, Undo::List { .. })
                && let Some(list) = record
                    .change
                    .steps
                    .iter()
                    .find(|s| matches!(s.document, Document::Bib { .. }))
                && files
                    .report(Notice::List {
                        file: list.document.place(),
                        parts: vec![],
                    })
                    .is_ok()
            {
                let _ = self.add(&id, &Line::Warned, true);
            }
            // A stop between the list and its drafts can leave a citation
            // pointing to the other work with the same key.
            if ended.is_ok() {
                if let Some(current) = self.record(&id)
                    && let Undo::List { file, .. } = &current.change.undo
                {
                    let undo = !current.back.is_empty();
                    let goal = if undo { State::TakenBack } else { State::Done };
                    let mut states = current.states.iter().flatten();
                    if states.clone().any(|s| *s == goal) && states.any(|s| *s != goal) {
                        let parts = current
                            .change
                            .steps
                            .iter()
                            .zip(&current.states)
                            .map(|(step, states)| Notice::File {
                                file: step.document.place(),
                                undo,
                                claims: step
                                    .edits
                                    .iter()
                                    .zip(states)
                                    .map(|(edit, s)| s.claim(&step.document, edit))
                                    .collect(),
                            })
                            .collect();
                        if files
                            .report(Notice::List {
                                file: crate::write::place(file),
                                parts,
                            })
                            .is_err()
                        {
                            continue;
                        }
                    }
                }
                self.close(&id);
            }
        }
    }
}

// End the last complete line before recovery appends anything to it.
pub(super) fn finish_line(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if bytes.ends_with(b"\n") {
        return Ok(());
    }
    match bytes.iter().rposition(|b| *b == b'\n') {
        Some(end) if serde_json::from_slice::<Line>(&bytes[end + 1..]).is_err() => disk::put(path, &bytes[..=end]),
        _ => disk::add(path, b"\n", true),
    }
}

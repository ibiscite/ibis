//! One Word history, held only for the life of its style receipt.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Checkpoint {
    After,
    // Word leaves custom document properties out of Undo.
    BeforeWithNewPreferences,
    Before,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Present,
    Removed,
    Other,
}

pub trait History {
    fn matches(&self, point: Checkpoint) -> bool;
    fn last(&self) -> Option<Mark>;
    fn first(&self) -> Option<Mark>;
    fn undo_one(&mut self) -> Option<bool>;
    fn recover(&mut self) -> bool;
    fn redo(&mut self, steps: usize) -> bool;
    fn pieces(&self) -> usize;
    fn put(&mut self, index: usize, before: bool) -> bool;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Restored(usize),
    Elsewhere,
    Refused,
    StillChanged,
    Unconfirmed,
}

impl Outcome {
    pub fn message(&self, back: Option<&str>) -> String {
        let id = match self {
            Self::Restored(_) => "document-style-restored",
            Self::Elsewhere | Self::Refused => "document-style-refused",
            Self::StillChanged => "document-style-kept",
            Self::Unconfirmed => "document-style-incomplete",
        };
        let message = crate::catalogue::say(None, id, &[]);
        match (self, back) {
            (Self::Refused | Self::StillChanged, Some(back)) => format!("{message} {back}"),
            _ => message,
        }
    }
}

pub fn undo(history: &mut impl History) -> Outcome {
    use Checkpoint::*;
    if !history.matches(After) {
        return Outcome::Refused;
    }
    let mut steps = 0;
    let mut seen = false;
    let mut covered = false;
    let mut restoring = false;
    let mut unanswered = false;
    // Typing in this paper during the walk comes off with the next Undo.
    // It can clear Redo, so finish the walk even when the person types.
    loop {
        match history.undo_one() {
            Some(true) => {}
            Some(false) => break,
            None => {
                unanswered = true;
                break;
            }
        }
        steps += 1;
        if steps == 1 {
            match history.last() {
                Some(Mark::Removed) => {}
                Some(Mark::Present) => {
                    covered = true;
                    break;
                }
                _ => break,
            }
        }
        match history.first() {
            Some(Mark::Present) => seen = true,
            Some(Mark::Removed) if seen => {
                if history.matches(BeforeWithNewPreferences) {
                    restoring = true;
                    if (0..history.pieces()).all(|i| history.put(i, true)) && history.matches(Before) {
                        return Outcome::Restored(steps);
                    }
                }
                break;
            }
            Some(_) if !seen => {}
            _ => break,
        }
    }
    if !history.recover() {
        return Outcome::Unconfirmed;
    }
    if restoring {
        // A failed write may have landed. Replace every piece, even after a failure.
        for i in 0..history.pieces() {
            history.put(i, false);
        }
    }
    let redone = steps == 0 || history.redo(steps);
    if !history.matches(After) || unanswered || !redone {
        Outcome::Unconfirmed
    } else if covered {
        Outcome::Refused
    } else {
        Outcome::StillChanged
    }
}

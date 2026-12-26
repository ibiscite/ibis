//! One Word history, held only for the life of its style receipt.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Checkpoint {
    After,
    /// Word leaves custom document properties out of Undo.
    BeforeWithNewPreferences,
    Before,
}

pub trait History {
    fn matches(&self, point: Checkpoint) -> bool;
    /// Each write checks the same document is still in front and nobody has typed.
    fn undo_one(&mut self) -> bool;
    fn redo(&mut self, steps: usize) -> bool;
    /// The first change has disappeared. An unreadable answer stops the search.
    fn at_start(&self) -> Option<bool>;
    fn restore_preferences(&mut self) -> bool;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Restored(usize),
    Refused,
    StillChanged,
    Unconfirmed,
}

impl Outcome {
    pub fn message(&self, back: Option<&str>) -> String {
        let id = match self {
            Self::Restored(_) => "document-style-restored",
            Self::Refused => "document-style-refused",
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

/// The limit only stops a search. No estimate of Word's formatting steps authorizes a write.
pub fn undo(history: &mut impl History, limit: usize) -> Outcome {
    use Checkpoint::*;
    if !history.matches(After) {
        return Outcome::Refused;
    }
    let mut steps = 0;
    loop {
        match history.at_start() {
            Some(true) if history.matches(BeforeWithNewPreferences) => {
                return if history.restore_preferences() && history.matches(Before) {
                    Outcome::Restored(steps)
                } else {
                    Outcome::Unconfirmed
                };
            }
            Some(false) if steps < limit && history.undo_one() => steps += 1,
            _ => break,
        }
    }
    // Never search past the first edit, even if something else doesn't match.
    let answered = steps == 0 || history.redo(steps);
    if history.matches(After) && answered {
        Outcome::StillChanged
    } else {
        Outcome::Unconfirmed
    }
}

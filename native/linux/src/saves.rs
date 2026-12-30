//! Quit waits for every request that may change something, whichever window
//! made it, from the moment it is made until its answer.
use ibis_core::contract::home::{CardAct, HomeLibraryChange, HomeWork};
use ibis_engine::{ShellRow, Turn};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

static UNDER_WAY: AtomicUsize = AtomicUsize::new(0);
static FAILED: AtomicUsize = AtomicUsize::new(0);

/// One request that Quit waits for. Dropped without an answer, it failed.
#[derive(Debug)]
pub(crate) struct Save {
    answered: bool,
}

impl Save {
    pub(crate) fn begin() -> Self {
        UNDER_WAY.fetch_add(1, SeqCst);
        Self { answered: false }
    }

    /// Only what may not be sent twice may change something.
    pub(crate) fn of<M: ShellRow>() -> Option<Self> {
        (M::METHOD.turn() == Turn::Change).then(Self::begin)
    }

    /// Library jobs that write what is nowhere else yet. Checks and exports can be asked for again.
    pub(crate) fn of_work(work: &HomeWork) -> Option<Self> {
        let saves = match work {
            HomeWork::LibraryChange { change } => !matches!(
                change,
                HomeLibraryChange::ReadIntake { .. } | HomeLibraryChange::ReadMerge { .. }
            ),
            HomeWork::Card { act, .. } => matches!(act, CardAct::Press { .. }),
            HomeWork::UndoRename { .. } => true,
            _ => false,
        };
        saves.then(Self::begin)
    }

    pub(crate) fn end<T, E>(mut self, answer: &Result<T, E>) {
        self.answered = answer.is_ok();
    }
}

impl Drop for Save {
    fn drop(&mut self) {
        if !self.answered {
            FAILED.fetch_add(1, SeqCst);
        }
        UNDER_WAY.fetch_sub(1, SeqCst);
    }
}

pub(crate) fn under_way() -> bool {
    UNDER_WAY.load(SeqCst) > 0
}

/// How many failed so far: Ibis stays open when one fails while Quit waits.
pub(crate) fn failed() -> usize {
    FAILED.load(SeqCst)
}

#[test]
fn quit_waits_for_every_save_and_hears_of_one_that_failed() {
    let (before, ok, refused) = (failed(), Ok::<_, ()>(()), Err::<(), _>(()));
    let (first, second) = (Save::begin(), Save::begin());
    first.end(&ok);
    assert!(under_way() && failed() == before);
    second.end(&ok);
    assert!(!under_way() && failed() == before);
    // Refused, or its window's connection ended before it was sent.
    Save::begin().end(&refused);
    drop(Save::begin());
    assert!(!under_way() && failed() == before + 2);

    // A press holds Quit from the moment it waits in the queue; a read never does.
    let press = Save::of::<ibis_engine::shell_methods::Press>();
    assert!(press.is_some() && under_way());
    drop(press);
    assert!(Save::of::<ibis_engine::shell_methods::HomeOverview>().is_none());
    let undo = Save::of_work(&HomeWork::UndoRename { change: ibis_core::contract::Fingerprint::of_bytes(b"invented") });
    assert!(undo.is_some());
}

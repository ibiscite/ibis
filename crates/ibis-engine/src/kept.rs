//! The `.bib` Ibis keeps of the open libraries, at a file the person chose in
//! Settings, for apps that read one file instead of asking Ibis: Zettlr,
//! Typst, LaTeX editors, Pandoc, and Overleaf through a synced folder.
//!
//! After each picker turn the open library's snapshot is compared with the
//! one last written; a changed library is exported again off the turn's
//! thread, one write at a time, the newest change last. The export is
//! `export-bib` over every reference, so the file follows the same rules as
//! `ibis bib export --to`: sorted by key, untouched when already current, and
//! never written over a `.bib` that Ibis did not write.
use crate::service::bibfile::{ExportBibRequest, keep_path};
use crate::{Cancellation, Engine};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

/// How the last write to a kept file went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub at: SystemTime,
    /// References in the file.
    pub references: usize,
    /// References left out: no citation key, or a key another has.
    pub left_out: usize,
    pub error: Option<EngineError>,
}

struct Job {
    engine: Engine,
    file: PathBuf,
    revision: String,
}

#[derive(Default)]
struct Keeper {
    /// The file and library snapshot written last, or tried last.
    done: Option<(PathBuf, String)>,
    running: bool,
    /// The newest change while a write runs; it replaces an older one.
    waiting: Option<Job>,
    outcomes: BTreeMap<PathBuf, Outcome>,
}

static KEEPER: Mutex<Keeper> = Mutex::new(Keeper {
    done: None,
    running: false,
    waiting: None,
    outcomes: BTreeMap::new(),
});

fn lock() -> MutexGuard<'static, Keeper> {
    KEEPER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keep `file` current with `engine`'s libraries: a cheap comparison when
/// nothing changed, otherwise a write in the background.
pub fn check(engine: &Engine, file: Option<&Path>) {
    let Some(file) = file else { return };
    let Ok(snapshot) = engine.snapshot() else { return };
    let revision = snapshot.fingerprints().full.as_str().to_owned();
    let mut keeper = lock();
    let same = |path: &Path, seen: &str| path == file && seen == revision;
    if keeper.done.as_ref().is_some_and(|(path, seen)| same(path, seen))
        || keeper
            .waiting
            .as_ref()
            .is_some_and(|job| same(&job.file, &job.revision))
    {
        return;
    }
    let job = Job {
        engine: engine.clone(),
        file: file.to_owned(),
        revision,
    };
    if keeper.running {
        keeper.waiting = Some(job);
        return;
    }
    keeper.running = true;
    drop(keeper);
    let spawned = std::thread::Builder::new()
        .name("ibis-kept-bib".into())
        .spawn(move || run(job));
    if spawned.is_err() {
        lock().running = false;
    }
}

fn run(mut job: Job) {
    loop {
        let outcome = write(&job.engine, &job.file);
        let mut keeper = lock();
        keeper.outcomes.insert(job.file.clone(), outcome);
        keeper.done = Some((job.file, job.revision));
        match keeper.waiting.take() {
            Some(next) => job = next,
            None => {
                keeper.running = false;
                return;
            }
        }
    }
}

/// Write every reference in the open libraries to `file` now.
pub fn write(engine: &Engine, file: &Path) -> Outcome {
    let request = ExportBibRequest {
        items: Vec::new(),
        document: None,
        library: true,
        destination: Some(file.to_owned()),
        dialect: None,
        exporter: None,
    };
    let at = SystemTime::now();
    match engine.export_bib(&request, &Cancellation::default()) {
        Ok(checked) => Outcome {
            at,
            references: checked.value.keys.len(),
            left_out: checked.value.left_out.len(),
            error: None,
        },
        Err(error) => Outcome {
            at,
            references: 0,
            left_out: 0,
            error: Some(error),
        },
    }
}

/// How the last write to `file` in this process went.
pub fn outcome(file: &Path) -> Option<Outcome> {
    lock().outcomes.get(file).cloned()
}

/// Whether Ibis may keep `file`: an absolute `.bib` path in a folder that
/// exists, either new or a file Ibis wrote. The path comes back as kept.
pub fn accepts(file: &Path) -> Result<PathBuf, EngineError> {
    let bib = file
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("bib"));
    if !bib {
        return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownFormat));
    }
    let path = keep_path(file)?;
    let candidate = path.clone();
    let ours = ibis_sources::inspect_io(move || {
        use std::io::Read;
        let marker = crate::service::bibfile::BIB_MARKER.as_bytes();
        let mut start = Vec::with_capacity(marker.len());
        match std::fs::File::open(&candidate) {
            Ok(file) => file
                .take(marker.len() as u64)
                .read_to_end(&mut start)
                .is_ok_and(|_| start.is_empty() || start == marker),
            Err(failure) => failure.kind() == std::io::ErrorKind::NotFound,
        }
    })
    .ok_or(ErrorCode::SourceUnavailable)?;
    if !ours {
        return Err(EngineError::because(
            ErrorCode::BadInput,
            ErrorReason::DestinationExists,
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_bib_or_one_ibis_wrote_is_accepted() {
        let folder = tempfile::tempdir().unwrap();
        let new = folder.path().join("library.bib");
        assert!(accepts(&new).is_ok());
        assert_eq!(
            accepts(&folder.path().join("library.json")).unwrap_err().reason,
            Some(ErrorReason::UnknownFormat)
        );
        assert!(accepts(Path::new("relative.bib")).is_err());
        let hand = folder.path().join("hand.bib");
        std::fs::write(&hand, "@book{invented, title={Invented}}\n").unwrap();
        assert_eq!(accepts(&hand).unwrap_err().reason, Some(ErrorReason::DestinationExists));
        let ours = folder.path().join("ours.bib");
        std::fs::write(&ours, crate::service::bibfile::BIB_MARKER).unwrap();
        assert!(accepts(&ours).is_ok());
    }
}

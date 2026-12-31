//! A job belongs to the library and the check it was pressed on, from the press
//! to the last write. A page carries its [`HomeBasis`], a press gives it back,
//! and only this file compares them: an app keeps no list of its own.

use super::{Job, Session, State, Words, Work, library_source};
use crate::picker::connection::Selection;
use crate::settings::{self, LibrarySetting, Settings};
use ibis_core::contract::home::*;
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint};
use ibis_os::sync::MutexExt;
use std::path::Path;
use std::sync::Arc;

/// The library a window works on: the same choice gives the same answer on
/// every connection, so a reconnect is no switch.
pub(super) fn library(source: Option<&LibrarySetting>, saved: Option<&Settings>) -> Fingerprint {
    let choice = source.map(|source| Selection::new(source.clone(), saved));
    Fingerprint::of_bytes(&serde_json::to_vec(&choice).unwrap_or_default())
}

pub(super) fn chosen(library_file: Option<&String>, settings: &Path) -> Fingerprint {
    let loaded = settings::load(settings);
    let defaults = Settings::default();
    let saved = loaded.cites().unwrap_or(&defaults);
    // The worker says what is wrong with a file that can't be named.
    let source = library_source(library_file.cloned(), saved).ok().flatten();
    library(source.as_ref(), Some(saved))
}

#[derive(PartialEq, Eq)]
enum Needs {
    /// It starts from nothing shown, or names what it was offered on.
    Nothing,
    Library,
    Check,
}

/// What a press must name. A new kind of work can't compile without an answer here.
fn needs(work: &HomeWork) -> Needs {
    use HomeWork::*;
    match work {
        ChooseDocument { .. }
        | OpenDocument { .. }
        | CheckDocument { .. }
        | CheckDocumentLocal { .. }
        | RecheckDocument { .. }
        | CheckDocumentForShortcut { .. }
        | UndoRename { .. }
        | Offered { .. }
        | Answered { .. }
        | SaveRevision { .. }
        | Card { .. }
        | AcknowledgeShare { .. }
        | Send { .. } => Needs::Nothing,
        ShareCard { source, .. } | PrepareShare { source, .. } => match source {
            HomePackSource::Draft { .. } | HomePackSource::Document { .. } => Needs::Nothing,
            HomePackSource::Selection { .. } | HomePackSource::Shown { .. } => Needs::Library,
            HomePackSource::CheckedDocument { .. } => Needs::Check,
        },
        ExportDocument { .. } | FinishDocument { .. } => Needs::Check,
        CopyCitation { .. }
        | ReviewBibliography { .. }
        | OpenReference { .. }
        | ExportReferences { .. }
        | Ability { .. } => Needs::Library,
        LibraryChange { change } => match change {
            HomeLibraryChange::DropFiles { .. }
            | HomeLibraryChange::ReadMerge { .. }
            | HomeLibraryChange::ReadIntake { .. } => Needs::Nothing,
            HomeLibraryChange::Save { .. } | HomeLibraryChange::Undo { .. } | HomeLibraryChange::AttachPdf { .. } => {
                Needs::Library
            }
        },
    }
}

/// Whether this work reads a new library as readily as the last one.
fn starts_over(work: &HomeWork) -> bool {
    use HomeWork::*;
    matches!(
        work,
        ChooseDocument { .. }
            | OpenDocument { .. }
            | CheckDocument { .. }
            | CheckDocumentLocal { .. }
            | RecheckDocument { .. }
            | CheckDocumentForShortcut { .. }
    )
}

/// Why a press comes too late, as the message to say. A press that should name
/// its page and doesn't is a fault in the app.
pub(super) fn refusal(
    state: &State,
    here: &Fingerprint,
    request: &HomeStartRequest,
) -> Result<Option<&'static str>, EngineError> {
    if starts_over(&request.work) {
        return Ok(None);
    }
    let needs = needs(&request.work);
    let Some(basis) = &request.basis else {
        return if needs == Needs::Nothing {
            Ok(None)
        } else {
            Err(ErrorCode::BadInput.into())
        };
    };
    let report = basis
        .check
        .and_then(|check| state.memory.document.as_ref().filter(|report| report.revision == check));
    // A manuscript that names its own bibliography reads the same one after a switch.
    if basis.library != *here && !report.is_some_and(|report| report.own) {
        return Ok(Some("home-library-switched"));
    }
    if needs != Needs::Check || report.is_some() {
        return Ok(None);
    }
    // A newer report stands on the page, or there is none left at all.
    Ok(Some(if state.memory.document.is_some() {
        "home-checked-again"
    } else {
        "home-report-changed"
    }))
}

impl Job {
    /// Nothing more of this job is shown, prepared or written. What was
    /// already written stands, and is said.
    pub(super) fn stop(&mut self, switched: bool) {
        if !self.state.cancellable || switched && self.own {
            return;
        }
        self.switched |= switched;
        let current = Arc::make_mut(&mut self.state);
        current.cancellable = false;
        if matches!(current.result, Some(HomeResult::Card { .. })) {
            current.result = None;
            current.running = false;
            current.status = self.words.stopped(self.switched);
            self.prepared = None;
        } else {
            current.status = self.words.get("home-cancelling");
        }
        self.cancel.cancel();
        self.publish();
    }
}

impl Words {
    pub(super) fn stopped(self, switched: bool) -> String {
        self.get(if switched {
            "home-library-switched"
        } else {
            "home-cancelled"
        })
    }
}

impl Session {
    /// The library this request is for. A different one than before ends what
    /// was started or shown for the last.
    pub(super) fn arrive(&mut self, library_file: Option<&String>, settings: &Path) -> Fingerprint {
        let here = chosen(library_file, settings);
        let before = self.here.replace((library_file.cloned(), here.clone()));
        if before.is_some_and(|(_, before)| before != here) {
            self.card = Default::default();
            if let Some(job) = self.state.recover_lock().last.as_mut().filter(|job| job.state.running) {
                job.stop(true);
            }
        }
        here
    }

    /// Settings were saved. Another library there ends the running job, and the
    /// document whose report came from the last one is named to be checked again.
    pub(crate) fn settings_saved(&mut self, settings: &Path) -> Option<String> {
        let (file, _) = self.here.clone()?;
        let here = self.arrive(file.as_ref(), settings);
        let state = self.state.recover_lock();
        // A press can bring the new library before this event does, so ask the report, not the last press.
        let report = state
            .memory
            .document
            .as_ref()
            .filter(|report| !report.own && report.library != Some(here))?;
        Some(report.checked.as_ref()?.path.clone())
    }
}

impl Work {
    pub(crate) fn basis(&self) -> HomeBasis {
        HomeBasis {
            library: self.library.clone(),
            check: (self.offers != 0).then_some(self.offers),
        }
    }

    /// Settings can name another library before their event arrives. Look
    /// again right before anything is written or handed over.
    pub(super) fn still_here(&self) -> Result<(), String> {
        if self.own.get() || self.progress.id == 0 || chosen(self.library_file.as_ref(), &self.settings) == self.library
        {
            return Ok(());
        }
        self.progress.update(|job, _| job.switched = true);
        self.cancel.cancel();
        Err(self.words.stopped(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::tests::{Fixture, LIBRARY};
    use std::fs;

    /// A manuscript checked against one library, and another that holds a
    /// different work under the same key.
    struct Switch {
        f: Fixture,
        first: String,
        second: String,
        manuscript: String,
        items: Vec<ibis_core::contract::ItemRef>,
        report: HomeBasis,
    }

    impl Switch {
        fn new(text: &str) -> Self {
            let mut f = Fixture::new();
            let (first, second) = (f.path("test.bib"), f.path("other.bib"));
            fs::write(&second, LIBRARY.replace("An Invented Lantern", "Quite Another Lantern")).unwrap();
            let manuscript = f.path("draft.md");
            fs::write(&manuscript, text).unwrap();
            let report = f.report(HomeWork::CheckDocumentLocal {
                path: manuscript.clone(),
            });
            let tools = report.tools.unwrap();
            Self {
                f,
                first,
                second,
                manuscript,
                items: tools.items,
                report: tools.basis,
            }
        }

        /// Every job that writes, copies, opens or prepares something from the report.
        fn jobs(&self, to: &str) -> Vec<HomeWork> {
            let (path, items) = (self.manuscript.clone(), self.items.clone());
            vec![
                HomeWork::ExportDocument {
                    path: path.clone(),
                    format: HomeExportFormat::Bibtex,
                    destination: to.into(),
                    style: None,
                    replace: false,
                },
                HomeWork::FinishDocument {
                    path: path.clone(),
                    destination: to.into(),
                    style: None,
                    replace: false,
                },
                HomeWork::ExportReferences {
                    view: None,
                    items: items.clone(),
                    format: HomeExportFormat::Bibtex,
                    destination: to.into(),
                    style: None,
                    replace: false,
                },
                HomeWork::OpenReference { item: items[0].clone() },
                HomeWork::CopyCitation {
                    items: items.clone(),
                    app: None,
                },
                HomeWork::ReviewBibliography {
                    view: None,
                    items,
                    style: None,
                },
                HomeWork::ShareCard {
                    source: HomePackSource::CheckedDocument { path },
                    way: None,
                    style: None,
                },
            ]
        }

        fn check_again(&mut self, library: &str) -> HomeReport {
            let path = self.manuscript.clone();
            let state = self
                .f
                .run_from(Some(library.into()), HomeWork::RecheckDocument { path });
            let Some(HomeResult::Report { report }) = state.result else {
                panic!("{}", state.status)
            };
            report
        }
    }

    fn says(id: &str) -> String {
        Words(Default::default()).get(id)
    }

    /// Ubuntu, 12-30: the file was saved on disk, which started a new check. An
    /// export waited behind it, and the library was switched before its turn. The
    /// new check then vouched for the other library's work under the same key.
    #[test]
    fn a_press_never_acts_on_the_library_that_was_switched_to() {
        let mut s = Switch::new("Read [@lantern2026].\n");
        let to = s.f.path("late.md");
        let (second, basis) = (s.second.clone(), s.report.clone());
        s.check_again(&second);
        for work in s.jobs(&to) {
            let late = s.f.press(Some(second.clone()), basis.clone(), work);
            assert!(late.result.is_none());
            assert_eq!(late.status, says("home-library-switched"));
            assert!(!Path::new(&to).exists());
        }
        // The new report's own buttons work.
        let basis = s.check_again(&second).tools.unwrap().basis;
        let export = s.jobs(&to).swap_remove(0);
        assert!(s.f.press(Some(second), basis, export).result.is_some());
        assert!(fs::read_to_string(&to).unwrap().contains("Quite Another Lantern"));
    }

    #[test]
    fn a_whole_document_is_only_written_from_the_check_it_was_pressed_on() {
        let mut s = Switch::new("Read [@lantern2026].\n");
        let to = s.f.path("late.md");
        let (first, basis) = (s.first.clone(), s.report.clone());
        s.check_again(&first);
        for work in s.jobs(&to).into_iter().take(2) {
            let late = s.f.press(Some(first.clone()), basis.clone(), work);
            assert!(late.result.is_none());
            assert_eq!(late.status, says("home-checked-again"));
        }
        assert!(!Path::new(&to).exists());
    }

    #[test]
    fn a_manuscript_with_its_own_bibliography_is_no_part_of_a_switch() {
        let mut s = Switch::new("---\nbibliography: test.bib\n---\nRead [@lantern2026].\n");
        let to = s.f.path("own.md");
        let export = s.jobs(&to).swap_remove(0);
        let (second, basis) = (s.second.clone(), s.report.clone());
        let done = s.f.press(Some(second), basis, export);
        assert!(done.result.is_some(), "{}", done.status);
        assert!(fs::read_to_string(&to).unwrap().contains("Invented Lantern"));
    }

    #[test]
    fn a_press_that_names_no_page_is_refused() {
        let s = Switch::new("Read [@lantern2026].\n");
        let state = s.f.jobs.state.recover_lock();
        for work in s.jobs("late.md") {
            let request = HomeStartRequest {
                language: Default::default(),
                library_file: Some(s.first.clone()),
                basis: None,
                work,
            };
            assert!(refusal(&state, &s.report.library, &request).is_err());
        }
    }

    #[test]
    fn another_library_in_settings_names_the_document_to_check_again() {
        let mut s = Switch::new("Read [@lantern2026].\n");
        let choose = |s: &Switch, file: &str| {
            fs::write(
                &s.f.settings,
                serde_json::json!({"online_actions":false,"library":{"bibtex":file}}).to_string(),
            )
            .unwrap();
        };
        choose(&s, &s.first);
        let path = s.manuscript.clone();
        let checked = s.f.run_from(None, HomeWork::CheckDocumentLocal { path: path.clone() });
        let Some(HomeResult::Report { report }) = checked.result else {
            panic!("{}", checked.status)
        };
        assert_eq!(s.f.jobs.settings_saved(&s.f.settings), None);
        choose(&s, &s.second);
        // A press that comes before the event is refused, and the document is still named.
        for work in s.jobs("late.md") {
            let state = s.f.press(None, report.tools.as_ref().unwrap().basis.clone(), work);
            assert_eq!(state.status, says("home-library-switched"));
        }
        assert_eq!(s.f.jobs.settings_saved(&s.f.settings), Some(path.clone()));
        assert!(
            s.f.run_from(None, HomeWork::CheckDocumentLocal { path })
                .result
                .is_some()
        );
        assert_eq!(s.f.jobs.settings_saved(&s.f.settings), None);
    }

    #[test]
    fn a_switch_ends_a_running_job_with_one_sentence() {
        for writes in [false, true] {
            let (cancelled, card) = (
                crate::Cancellation::default(),
                HomeResult::Read {
                    item: Switch::new("Read [@lantern2026].\n").items[0].clone(),
                },
            );
            let mut s = Session::default();
            let changes = Arc::new(crate::events::Feed::default().subscribe(|| ()).unwrap());
            let mut job = Job::new(1, Words(Default::default()), changes, false, writes);
            job.cancel = cancelled.clone();
            s.state.recover_lock().last = Some(job);
            let progress = crate::home::Progress {
                id: 1,
                session: Arc::downgrade(&s.state),
            };
            s.cancel(1, true).unwrap();
            assert!(cancelled.is_cancelled());
            progress.finish(Ok(card), None, |_, _| ());
            let state = s.state.recover_lock();
            let state = &state.last.as_ref().unwrap().state;
            // What was written before the switch arrived is said, not hidden.
            assert_eq!(state.result.is_some(), writes);
            if !writes {
                assert_eq!(state.status, says("home-library-switched"));
            }
        }
    }
}

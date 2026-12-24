//! What a report or the overview offers, remembered until a newer one takes
//! its place. An app holds only an offer's number, so it cannot lose a field
//! or ask for a change that was not offered. A new fix is a new `Target`.

use super::Words;
use super::attention::Line;
use super::checked_library::CheckedLibrary;
use crate::Engine;
use crate::request::{BibRequest, CitedAs};
use crate::write::bibtools::BibResult;
use ibis_core::contract::change::EntryFields;
use ibis_core::contract::home::*;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, LibraryId};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    CheckDocument {
        path: String,
    },
    OpenDocument {
        path: String,
    },
    /// The library's own file, in whatever app edits it.
    OpenFile {
        path: String,
    },
    Reveal {
        path: String,
    },
    OpenLink {
        url: String,
    },
    ReviewAdditions,
    /// The library's references that match, for the person to change there.
    SearchLibrary {
        query: String,
    },
    /// Lines of what needs attention that the person leaves as they are.
    Leave {
        lines: Vec<Fingerprint>,
    },
    ShowAgain {
        lines: Vec<Fingerprint>,
    },
    CheckLibrary,
    /// Without `confirm`, only show what the collection would hold.
    ZoteroCollection {
        path: String,
        library: LibraryId,
        name: String,
        confirm: Option<Fingerprint>,
    },
    Archive {
        url: String,
    },
    Rename(Rename),
    /// Add references to the manuscript's own `.bib` under the keys it cites.
    Add {
        document: String,
        file: PathBuf,
        entries: Vec<CitedAs>,
    },
    TidyFile {
        path: PathBuf,
    },
    RenameFiles {
        path: PathBuf,
    },
    FreePdfs {
        path: PathBuf,
    },
    /// What a library check corrects in its own file.
    Correct {
        path: PathBuf,
        set: Vec<EntryFields>,
    },
}

/// Write `to` for `from` on `line` of the manuscript `original` names.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rename {
    pub path: String,
    pub line: usize,
    pub from: String,
    pub to: String,
    pub shown: HomeLineChange,
    pub original: Fingerprint,
}

impl Target {
    /// How an app carries this out.
    pub(crate) fn shape(&self, offer: HomeOffer) -> HomeTarget {
        match self {
            Self::CheckDocument { path } => HomeTarget::CheckDocument { path: path.clone() },
            Self::OpenDocument { path } | Self::OpenFile { path } => HomeTarget::OpenDocument { path: path.clone() },
            Self::Reveal { path } => HomeTarget::Reveal { path: path.clone() },
            Self::OpenLink { url } => HomeTarget::OpenLink { url: url.clone() },
            Self::SearchLibrary { query } => HomeTarget::SearchLibrary { query: query.clone() },
            Self::ReviewAdditions => HomeTarget::ReviewAdditions {},
            Self::CheckLibrary => HomeTarget::CheckLibrary {},
            Self::ZoteroCollection { .. }
            | Self::Archive { .. }
            | Self::Rename(_)
            | Self::Leave { .. }
            | Self::ShowAgain { .. } => HomeTarget::Run {
                offer,
                clears_report: self.ends_report(),
            },
            Self::Add { document, .. } => HomeTarget::Change {
                offer,
                recheck: Some(document.clone()),
            },
            Self::TidyFile { .. } | Self::RenameFiles { .. } | Self::FreePdfs { .. } | Self::Correct { .. } => {
                HomeTarget::Change { offer, recheck: None }
            }
        }
    }

    /// A write that must not be started twice from one report.
    pub(super) fn ends_report(&self) -> bool {
        matches!(self, Self::Rename(_) | Self::ZoteroCollection { confirm: Some(_), .. })
    }

    /// The bibliography change this offers and the file it changes.
    fn change(&self, apply: Option<Fingerprint>) -> Option<(BibRequest, &Path)> {
        let fix = |path: &PathBuf, tidy, files, pdfs, set: &[EntryFields], apply| BibRequest::Fix {
            path: path.clone(),
            keys: None,
            documents: Vec::new(),
            journals: tidy,
            capitals: tidy,
            sort: false,
            files,
            pdfs,
            set: set.to_vec(),
            apply,
        };
        Some(match self {
            Self::Add { file, entries, .. } => (
                BibRequest::Add {
                    path: file.clone(),
                    entries: entries.clone(),
                    apply,
                },
                file,
            ),
            Self::TidyFile { path } => (fix(path, true, false, false, &[], apply), path),
            Self::RenameFiles { path } => (fix(path, false, true, false, &[], apply), path),
            Self::FreePdfs { path } => (fix(path, false, false, true, &[], apply), path),
            Self::Correct { path, set } => (fix(path, false, false, false, set, apply), path),
            _ => return None,
        })
    }
}

pub(super) struct Offers {
    pub revision: u64,
    /// By number.
    pub targets: Vec<Target>,
    /// The document a report can export, and whether it can finish it.
    pub saves: Option<(String, bool)>,
    /// A document's changes read the library its check read.
    pub engine: Option<Engine>,
}

/// Unique across connections, so an offer made before a reconnect finds
/// nothing. JSON numbers are exact to 53 bits.
pub(super) fn revision() -> Result<u64, EngineError> {
    let bits = getrandom::u64().map_err(|_| ErrorCode::Internal)?;
    Ok((bits >> 11).max(1))
}

/// A document's report and the overview are shown at once, and each ends only
/// when a newer one of its kind arrives.
#[derive(Default)]
pub(super) struct Memory {
    pub document: Option<Offers>,
    pub overview: Option<Offers>,
    /// What the last library check found, for the overview.
    pub checked: Option<Arc<CheckedLibrary>>,
}

impl Memory {
    pub(super) fn find(&self, offer: HomeOffer) -> Option<(&Offers, &Target)> {
        [&self.document, &self.overview]
            .into_iter()
            .flatten()
            .find(|offers| offers.revision == offer.revision)
            .and_then(|offers| Some((offers, offers.targets.get(offer.number)?)))
    }

    /// The overview's actions and lines. Reading the same ones again keeps
    /// their revision, so it cannot end a review that is open.
    pub(super) fn overview(
        &mut self,
        words: Words,
        tools: Vec<Target>,
        lines: Vec<Line>,
    ) -> Result<(Vec<HomeAction>, Vec<HomeFinding>), EngineError> {
        let targets: Vec<Target> = tools
            .iter()
            .cloned()
            .chain(
                lines
                    .iter()
                    .flat_map(|line| line.target.clone().into_iter().chain(line.leave())),
            )
            .collect();
        let revision = match &self.overview {
            Some(last) if last.targets == targets => last.revision,
            _ => revision()?,
        };
        let mut actions = targets
            .iter()
            .enumerate()
            .map(|(number, target)| words.action(HomeOffer { revision, number }, target));
        let tools = actions.by_ref().take(tools.len()).collect();
        let attention = lines
            .into_iter()
            .map(|line| HomeFinding {
                action: line.target.as_ref().and_then(|_| actions.next()),
                leave: line.leave().and_then(|_| actions.next()),
                ..line.finding
            })
            .collect();
        drop(actions);
        self.overview = Some(Offers {
            revision,
            targets,
            saves: None,
            engine: None,
        });
        Ok((tools, attention))
    }

    pub(super) fn change(&self, request: HomeChange) -> Result<Change, EngineError> {
        match request {
            HomeChange::Undo { path, token } => Ok(Change {
                request: BibRequest::Undo {
                    path: path.into(),
                    token,
                },
                engine: None,
                offered: None,
            }),
            HomeChange::Offered { offer, apply } => self
                .find(offer)
                .and_then(|(offers, target)| {
                    let (request, file) = target.change(apply)?;
                    Some(Change {
                        offered: Some((offer, file.to_string_lossy().into_owned())),
                        request,
                        engine: offers.engine.clone(),
                    })
                })
                .ok_or_else(|| EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged)),
        }
    }
}

/// A `bib/run` from the window, as the plain request it stands for.
pub(crate) struct Change {
    pub request: BibRequest,
    pub engine: Option<Engine>,
    offered: Option<(HomeOffer, String)>,
}

impl Change {
    pub(crate) fn reply(self, words: Words, result: BibResult) -> HomeChangeResult {
        match (result, self.offered) {
            (BibResult::Preview(change), Some((offer, _))) => HomeChangeResult::Preview {
                apply: HomeChange::Offered {
                    offer,
                    apply: Some(change.changes.confirm.clone()),
                },
                changes: change.changes,
            },
            (BibResult::Applied(change), Some((_, path))) => HomeChangeResult::Applied {
                undo: change.undo.map(|token| HomeChange::Undo { path, token }),
                changes: change.changes,
            },
            (BibResult::Undone {}, None) => HomeChangeResult::Undone {},
            (BibResult::Refused { refusal, line }, _) => HomeChangeResult::Refused {
                message: words.refused(refusal, line),
            },
            _ => HomeChangeResult::Refused {
                message: words.get("picker-native-request-failed"),
            },
        }
    }
}

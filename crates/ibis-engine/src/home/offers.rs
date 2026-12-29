//! What a report or the overview offers, remembered until a newer one takes
//! its place. An app holds only an offer's number, so it cannot lose a field
//! or ask for a change that was not offered. A new fix is a new `Target`.

use super::Words;
use crate::Engine;
use crate::request::{AbilityRequest, BibRequest, CitedAs};
use crate::write::bibtools::BibResult;
use ibis_core::contract::change::EntryFields;
use ibis_core::contract::home::*;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, ItemRef, LibraryId};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    CheckDocument {
        path: String,
    },
    CompareReply {
        path: String,
    },
    RevealReply {
        path: String,
    },
    CopyReply {
        text: String,
        message: String,
    },
    OpenDocument {
        path: String,
    },
    Reveal {
        path: String,
    },
    OpenLink {
        url: String,
    },
    CheckLibrary,
    SaveRevision {
        key: String,
        confirm: Fingerprint,
        file: HomeSave,
    },
    Merge,
    /// Without `confirm`, only show what the collection would hold.
    ZoteroCollection {
        path: String,
        library: LibraryId,
        name: String,
        confirm: Option<Fingerprint>,
    },
    /// Check the document against a reference set saved beside it. Nothing is written.
    CompareSet {
        path: String,
        set: PathBuf,
    },
    /// Look for the new pages of the document's quotations. Nothing is written.
    PageReview {
        path: String,
    },
    /// The review of those pages on screen, whose ticked corrections can be saved.
    PageCorrections {
        path: String,
    },
    /// The words stay behind an opaque offer. Only an answered preview can go online.
    FreeQuote {
        path: String,
        doi: String,
        quote: String,
        confirm: Option<Fingerprint>,
    },
    BackToCheck {
        path: String,
    },
    Archive {
        url: String,
    },
    /// Until every DOI has been `shown`, only show them, with a form for the label and the date.
    NewWorks {
        path: String,
        dois: Vec<String>,
        unresolved: usize,
        shown: bool,
    },
    /// Run an ability on the document a report is about. Its form can be answered once it was `shown`.
    Ability {
        request: AbilityRequest,
        shown: bool,
    },
    /// Ask which document a paragraph was copied from, show what its citations
    /// need here, or do what was shown.
    Carry {
        path: String,
        from: Option<PathBuf>,
        confirm: Option<Fingerprint>,
    },
    Rename(Rename),
    /// Choose the reference a `[cite: …]` mark stands for.
    ChooseMark(Mark),
    /// Write the citation a mark stands for.
    FillMark(Mark, HomeLineChange),
    /// Add references to the manuscript's own `.bib` under the keys it cites.
    Add {
        document: String,
        file: PathBuf,
        entries: Vec<CitedAs>,
    },
    /// Give the entries of a `.bib` that have no citation key one each.
    GiveKeys {
        path: PathBuf,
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
    pub problem: crate::DocumentProblem,
    pub path: String,
    pub line: usize,
    pub from: String,
    pub to: String,
    pub shown: HomeLineChange,
    pub original: Fingerprint,
    pub work: Fingerprint,
}

/// A `[cite: …]` mark in a text file, and the references chosen for it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mark {
    pub path: String,
    pub place: ibis_core::contract::Place,
    /// As the document has them.
    pub words: String,
    /// The words looked up: the mark's own, or others typed for it.
    pub search: String,
    /// One for each reference settled so far.
    pub picks: Vec<ItemRef>,
    pub original: Fingerprint,
}

impl Target {
    /// How an app carries this out.
    pub(crate) fn shape(&self, offer: HomeOffer) -> HomeTarget {
        match self {
            Self::CheckDocument { path } => HomeTarget::CheckDocument { path: path.clone() },
            Self::CompareReply { path } => HomeTarget::CompareReply {
                path: path.clone(),
                extensions: crate::reviewer_reply::EXTENSIONS
                    .iter()
                    .map(|ext| (*ext).into())
                    .collect(),
            },
            Self::CopyReply { text, message } => HomeTarget::CopyReply {
                text: text.clone(),
                message: message.clone(),
            },
            Self::OpenDocument { path } => HomeTarget::OpenDocument { path: path.clone() },
            Self::Reveal { path } | Self::RevealReply { path } => HomeTarget::Reveal { path: path.clone() },
            Self::OpenLink { url } => HomeTarget::OpenLink { url: url.clone() },
            Self::Merge => HomeTarget::Merge {
                extensions: vec!["bib".into()],
            },
            Self::SaveRevision { file, .. } => HomeTarget::SaveRevision {
                offer,
                file: file.clone(),
            },
            Self::CheckLibrary => HomeTarget::CheckLibrary {},
            Self::ZoteroCollection { .. }
            | Self::CompareSet { .. }
            | Self::PageReview { .. }
            | Self::PageCorrections { .. }
            | Self::FreeQuote { .. }
            | Self::BackToCheck { .. }
            | Self::Archive { .. }
            | Self::NewWorks { .. }
            | Self::Ability { .. }
            | Self::Carry { .. }
            | Self::ChooseMark(_)
            | Self::FillMark(..)
            | Self::Rename(_) => HomeTarget::Run {
                offer,
                clears_report: self.ends_report(),
            },
            Self::Add { document, .. } => HomeTarget::Change {
                offer,
                recheck: Some(document.clone()),
            },
            Self::GiveKeys { .. }
            | Self::TidyFile { .. }
            | Self::RenameFiles { .. }
            | Self::FreePdfs { .. }
            | Self::Correct { .. } => HomeTarget::Change { offer, recheck: None },
        }
    }

    /// A write that must not be started twice from one report.
    pub(super) fn ends_report(&self) -> bool {
        matches!(
            self,
            Self::Rename(_)
                | Self::FillMark(..)
                | Self::Carry { confirm: Some(_), .. }
                | Self::ZoteroCollection { confirm: Some(_), .. }
        )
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
            missing_keys: false,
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
            Self::GiveKeys { path } => {
                let mut request = fix(path, false, false, false, &[], apply);
                if let BibRequest::Fix { missing_keys, .. } = &mut request {
                    *missing_keys = true;
                }
                (request, path)
            }
            Self::TidyFile { path } => (fix(path, true, false, false, &[], apply), path),
            Self::RenameFiles { path } => (fix(path, false, true, false, &[], apply), path),
            Self::FreePdfs { path } => (fix(path, false, false, true, &[], apply), path),
            Self::Correct { path, set } => (fix(path, false, false, false, set, apply), path),
            _ => return None,
        })
    }
}

pub(super) struct Offers {
    pub checked: Option<super::shown::Checked>,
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

/// A document's report, a library check's report and the overview are shown
/// at once, and each ends only when a newer one of its kind arrives.
#[derive(Default)]
pub(super) struct Memory {
    /// The document last checked with Check Document, which may ask online services.
    pub online: Option<String>,
    pub document: Option<Offers>,
    pub library: Option<Offers>,
    pub overview: Option<Offers>,
    /// The files behind the document's report.
    pub sources: Option<super::live::Sources>,
}

impl Memory {
    pub(super) fn find(&self, offer: HomeOffer) -> Option<(&Offers, &Target)> {
        [&self.document, &self.library, &self.overview]
            .into_iter()
            .flatten()
            .find(|offers| offers.revision == offer.revision)
            .and_then(|offers| Some((offers, offers.targets.get(offer.number)?)))
    }

    /// The overview's actions. Reading the same ones again keeps their
    /// revision, so it cannot end a review that is open.
    pub(super) fn overview(&mut self, words: Words, targets: Vec<Target>) -> Result<Vec<HomeAction>, EngineError> {
        let revision = match &self.overview {
            Some(last) if last.targets == targets => last.revision,
            _ => revision()?,
        };
        let actions = targets
            .iter()
            .enumerate()
            .map(|(number, target)| words.action(HomeOffer { revision, number }, target))
            .collect();
        self.overview = Some(Offers {
            revision,
            targets,
            saves: None,
            checked: None,
            engine: None,
        });
        Ok(actions)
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
    pub(super) fn reply(self, words: Words, result: BibResult) -> HomeChangeResult {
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
            (BibResult::Undone { pdfs, claims }, None) => HomeChangeResult::Undone {
                message: words.left(&pdfs, &claims),
            },
            (
                BibResult::Refused {
                    refusal,
                    line,
                    files,
                    pdfs,
                    ..
                },
                _,
            ) => HomeChangeResult::Refused {
                message: words.refused(refusal, line, &files, &pdfs),
            },
            _ => HomeChangeResult::Refused {
                message: words.get("picker-native-request-failed"),
            },
        }
    }
}

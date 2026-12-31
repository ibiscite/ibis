//! What a report or the overview offers, remembered until a newer one takes
//! its place. An app holds only an offer's number, so it cannot lose a field
//! or ask for a change that was not offered.

use super::Words;
use crate::request::{AbilityRequest, BibRequest};
use crate::write::bibtools::BibResult;
use crate::{
    Engine,
    chosen::Chosen,
    picker::connection::Selection,
    settings::{LibrarySetting, Settings},
};
use ibis_core::contract::home::*;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, LibraryId};
use std::path::PathBuf;

/// Remember both the choice (including local Zotero's profile) and what the
/// window actually opened. A different file may now stand behind the same link.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Displayed {
    selection: Selection,
    pub(crate) real: Option<PathBuf>,
    revisions: std::collections::BTreeMap<LibraryId, Fingerprint>,
}

impl Displayed {
    pub(crate) fn read(engine: &Engine, source: &LibrarySetting, saved: Option<&Settings>) -> Option<Self> {
        let real = match source {
            LibrarySetting::Bibtex(path) => Some(Chosen::file(path).ok()?.into()),
            _ => None,
        };
        let revisions = engine
            .libraries()
            .ok()?
            .libraries
            .into_iter()
            .map(|info| (info.id, info.revision))
            .collect();
        Some(Self {
            selection: Selection::new(source.clone(), saved),
            real,
            revisions,
        })
    }

    pub(crate) fn chosen(&self, source: &LibrarySetting, saved: &Settings) -> bool {
        self.selection == Selection::new(source.clone(), Some(saved))
            && match source {
                LibrarySetting::Bibtex(path) => {
                    Chosen::file(path).is_ok_and(|file| self.real.as_deref() == Some(&*file))
                }
                _ => true,
            }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    CheckDocument {
        path: String,
    },
    WithFile {
        id: &'static str,
        path: String,
        extensions: &'static [&'static str],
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
    LibraryReport {
        id: &'static str,
        displayed: Box<Displayed>,
    },
    SaveRevision {
        displayed: Box<Displayed>,
        key: String,
        confirm: Fingerprint,
        file: HomeSave,
    },
    /// A system control that needs no stored engine offer.
    System(Box<HomeAction>),
    Prepared(crate::abilities::window::Prepared),
    BackToCheck {
        path: String,
    },
    /// Run an ability on the document a report is about. Its form can be answered once it was `shown`.
    Ability {
        request: AbilityRequest,
        shown: Option<Fingerprint>,
    },
    /// Ask which document a paragraph was copied from, show what its citations
    /// need here, or do what was shown.
    Carry {
        path: String,
        from: Option<PathBuf>,
        confirm: Option<Fingerprint>,
    },
    /// A typed preview, bound to this offer. Only its confirmation can change.
    Bib(Box<crate::abilities::bib::Review>),
}

impl Target {
    /// How an app carries this out.
    pub(crate) fn shape(&self, offer: HomeOffer) -> HomeTarget {
        match self {
            Self::CheckDocument { path } => HomeTarget::CheckDocument { path: path.clone() },
            Self::WithFile { path, extensions, .. } => HomeTarget::WithFile {
                offer,
                path: path.clone(),
                extensions: extensions.iter().map(|ext| (*ext).into()).collect(),
            },
            Self::OpenDocument { path } => HomeTarget::OpenDocument { path: path.clone() },
            Self::Reveal { path } => HomeTarget::Reveal { path: path.clone() },
            Self::OpenLink { url } => HomeTarget::OpenLink { url: url.clone() },
            Self::System(action) => action.target.clone(),
            Self::SaveRevision { file, .. } => HomeTarget::SaveRevision {
                offer,
                file: file.clone(),
            },
            Self::LibraryReport { .. } => HomeTarget::LibraryReport { offer },
            Self::Prepared(_) | Self::BackToCheck { .. } | Self::Ability { .. } | Self::Carry { .. } => {
                HomeTarget::Run {
                    offer,
                    clears_report: self.ends_report(),
                }
            }
            Self::Bib(review) => HomeTarget::Change {
                offer,
                recheck: review.recheck.clone(),
            },
        }
    }

    /// A write that must not be started twice from one report.
    pub(super) fn ends_report(&self) -> bool {
        matches!(self, Self::WithFile { .. } | Self::Carry { confirm: Some(_), .. })
            || matches!(self, Self::Prepared(job) if job.writes)
    }
}

pub(super) struct Offers {
    pub pages: super::card::Pages,
    pub checked: Option<super::shown::Checked>,
    pub revision: u64,
    /// By number.
    pub targets: Vec<Target>,
    /// The document a report can export, and whether it can finish it.
    pub saves: Option<(String, bool)>,
    /// A document's changes read the library its check read.
    pub engine: Option<Engine>,
    /// The document names its own bibliography, so another library changes nothing in it.
    pub own: bool,
    /// The library a report was read from. The overview says none.
    pub library: Option<Fingerprint>,
}

/// Unique across connections, so an offer made before a reconnect finds
/// nothing. JSON numbers are exact to 53 bits.
pub(super) fn revision() -> Result<u64, EngineError> {
    let bits = getrandom::u64().map_err(|_| ErrorCode::Internal)?;
    Ok((bits >> 11).max(1))
}

/// What one document's report said Check Document would send, and which of it
/// the person has sent. A later check of the document sends only that again.
#[derive(Clone, Default)]
pub(crate) struct Asked {
    pub path: String,
    pub shown: crate::online::Outgoing,
    pub approved: crate::online::Outgoing,
}

/// A document's report, a library check's report and the overview are shown
/// at once, and each ends only when a newer one of its kind arrives.
#[derive(Default)]
pub(super) struct Memory {
    pub online: Asked,
    /// The selected document survives a report refresh. Only a new selection
    /// or a closed session retires its file buttons.
    pub files: Vec<(HomeOffer, Target)>,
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
            .filter(|(_, target)| !matches!(target, Target::WithFile { .. }))
    }

    /// The overview's actions. Reading the same ones again keeps their
    /// revision, so it cannot end a review that is open.
    pub(super) fn overview(&mut self, words: Words, targets: Vec<Target>) -> Result<Vec<HomeAction>, EngineError> {
        let revision = match &self.overview {
            Some(last) if last.targets == targets => last.revision,
            _ => {
                let reports = |target: &&Target| matches!(target, Target::LibraryReport { .. });
                if let Some(last) = &self.overview
                    && !last.targets.iter().filter(reports).eq(targets.iter().filter(reports))
                {
                    self.library = None;
                }
                revision()?
            }
        };
        let actions = targets
            .iter()
            .enumerate()
            .map(|(number, target)| words.action(HomeOffer { revision, number }, target))
            .collect();
        self.overview = Some(Offers {
            pages: Default::default(),
            revision,
            targets,
            saves: None,
            checked: None,
            own: false,
            library: None,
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
                    let Target::Bib(review) = target else { return None };
                    let (request, file) = review.confirm(apply)?;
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

//! A project `.bib` beside the libraries, never among them: its keys are
//! compared exactly as the citation would emit them, and it owns no records.
use super::*;
use crate::chosen::{Chosen, NamedByApp};
use crate::write::{self, Proposals, WriteError, WriteProblem};
use ibis_core::contract::write::Claim;
use ibis_os::sync::MutexExt;
use std::path::{Path, PathBuf};

const MAX_KEYS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectAssessmentState {
    /// The citation may be used; its key checks say what to look at.
    Ready,
    /// A key known to name a different work.
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectAssessment {
    pub state: ProjectAssessmentState,
    pub name: String,
    pub checks: Vec<ProjectKey>,
    pub message: Option<String>,
    /// Keys with contradictory work identifiers, not mere metadata differences.
    pub conflicts: Vec<String>,
}
impl ProjectAssessment {
    pub fn can_copy(&self) -> bool {
        self.state == ProjectAssessmentState::Ready
    }
}

/// A request-local writing context, with the ordinary citation contract kept
/// intact. Paths are native input only; the check names just its bibliography.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WritingCitation {
    pub name: String,
    pub citation: CitationResult,
    pub bibliography: Option<ProjectResult>,
    pub assessment: Option<ProjectAssessment>,
    /// The libraries the citation was made from, as they were then.
    pub source_health: super::health::SourceHealth,
}
impl WritingCitation {
    pub fn schema() -> serde_json::Value {
        schemars::schema_for!(Self).into()
    }
}

/// One key against the chosen file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectKey {
    pub key: String,
    pub check: KeyCheck,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectResult {
    /// The file's name, never its folder.
    pub name: String,
    pub keys: Vec<ProjectKey>,
    /// Why this read could not be used; the answers then say "could not check".
    pub problem: Option<ProjectProblem>,
    /// Lines that could not be read, which is why nothing can be called missing.
    pub damaged_lines: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mutation: Option<ProjectMutation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum ProjectMutation {
    Appended {
        keys: Vec<String>,
        undo: Fingerprint,
    },
    Unchanged,
    Undone {
        /// What became of each entry.
        claims: Vec<Claim>,
    },
    Refused {
        problem: ibis_core::contract::Problem,
    },
}

impl From<Option<write::project::Appended>> for ProjectMutation {
    fn from(appended: Option<write::project::Appended>) -> Self {
        match appended {
            Some(appended) => Self::Appended {
                keys: appended.keys,
                undo: appended.undo,
            },
            None => Self::Unchanged,
        }
    }
}

impl ProjectMutation {
    pub fn outcome(&self, operation: &str) -> Option<write::WriteOutcome> {
        use write::{WriteOutcome, WriteStatus, WriteTarget};
        let (status, undo) = match self {
            Self::Appended { undo, .. } => (WriteStatus::Committed, Some(undo.as_str().to_owned())),
            Self::Unchanged => return None,
            Self::Undone { claims } if Claim::none_back(claims) => (WriteStatus::Refused, None),
            Self::Undone { .. } => (WriteStatus::Undone, None),
            Self::Refused { .. } => (WriteStatus::Refused, None),
        };
        Some(WriteOutcome {
            operation: operation.into(),
            target: WriteTarget::Project,
            status,
            effect: None,
            undo,
        })
    }
}

impl ProjectResult {
    /// Every key is in the file, as far as a check can say.
    pub fn settled(&self) -> bool {
        if let Some(mutation) = &self.mutation {
            return match mutation {
                ProjectMutation::Refused { .. } => false,
                ProjectMutation::Undone { claims } => !Claim::none_back(claims),
                _ => true,
            };
        }
        self.problem.is_none() && self.keys.iter().all(|key| matches!(key.check, KeyCheck::In { .. }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum EntryResult {
    /// The entry as written, with the `@string`, `crossref` and `xdata` it needs.
    Entry {
        key: String,
        text: String,
    },
    Refused {
        reason: EntryRefusal,
    },
}

/// The name a person knows the file by. No folder ever leaves the engine.
pub fn project_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

impl Engine {
    /// The settings file whose journal and grants every write uses.
    pub(crate) fn write_settings(&self) -> Result<std::path::PathBuf, WriteError> {
        self.online_settings
            .clone()
            .ok_or_else(|| WriteProblem::NotSaved.into())
    }

    pub(crate) fn project_store(&self) -> Result<Proposals, WriteError> {
        self.online_settings
            .as_deref()
            .map(Proposals::beside)
            .ok_or_else(|| WriteProblem::NotSaved.into())
    }

    /// Resolve keys through the same path as an ordinary citation, then apply
    /// one explicit project's output and bibliography. GUI selection is absent.
    pub fn cite_writing_keys(
        &self,
        writing: &crate::settings::writings::Writing,
        request: &KeyCitationRequest,
        cancel: &Cancellation,
    ) -> Result<WritingCitation, EngineError> {
        let mut request = request.clone();
        request.output = writing.format.clone();
        let request = self.key_citation_request(&request, cancel)?;
        self.writing_citation(writing, &request, true, cancel)
    }

    /// This immutable writing owns the request's format. Its optional .bib is
    /// advice unless an emitted key is known to identify a different work.
    pub fn cite_writing(
        &self,
        writing: &crate::settings::writings::Writing,
        request: &CitationRequest,
        cancel: &Cancellation,
    ) -> Result<WritingCitation, EngineError> {
        self.writing_citation(writing, request, false, cancel)
    }

    pub(crate) fn writing_citation(
        &self,
        writing: &crate::settings::writings::Writing,
        request: &CitationRequest,
        by_key: bool,
        cancel: &Cancellation,
    ) -> Result<WritingCitation, EngineError> {
        crate::settings::writings::validate(std::slice::from_ref(writing)).map_err(|_| error(ErrorCode::BadInput))?;
        let mut request = request.clone();
        request.output = writing.format.clone();
        let prepared = self.prepare_consulting(&request, by_key, cancel)?;
        let check = self.writing_prepared(writing, &request, &prepared, cancel)?;
        if self.online_settings.is_none()
            || check.assessment.as_ref().is_some_and(|check| !check.can_copy())
            || check.bibliography.as_ref().is_some_and(ProjectResult::settled)
        {
            return Ok(check);
        }
        let Some(mutation) = self.append_writing_prepared(writing, &prepared, cancel) else {
            return Ok(check);
        };
        let mut checked = if matches!(mutation, ProjectMutation::Appended { .. }) {
            self.writing_prepared(writing, &request, &prepared, &Cancellation::default())?
        } else {
            check
        };
        if let Some(bibliography) = &mut checked.bibliography {
            bibliography.mutation = Some(mutation);
        }
        Ok(checked)
    }

    fn append_writing_prepared(
        &self,
        writing: &crate::settings::writings::Writing,
        prepared: &super::PreparedCitation,
        cancel: &Cancellation,
    ) -> Option<ProjectMutation> {
        let path = writing
            .bibliography
            .as_deref()
            .filter(|_| writing.appends() && prepared.uses_citation_keys())?;
        let records: Vec<_> = prepared.records().collect();
        prepared.result().copy_content(records.len())?;
        let kept = self.online_settings.as_deref();
        let real = kept.map(|settings| crate::settings::keep_followed(settings, path));
        let path = real.as_deref().unwrap_or(path);
        Some(
            self.project_store()
                .and_then(|store| {
                    write::project::append(&store, &write::project::fresh(path, None)?, &records, &|| true, cancel)
                })
                .map(ProjectMutation::from)
                .unwrap_or_else(|error| ProjectMutation::Refused { problem: error.into() }),
        )
    }

    /// Check a citation already prepared for `request` against `writing`, as
    /// [`Engine::cite_writing`] does once it has prepared one.
    pub fn writing_prepared(
        &self,
        writing: &crate::settings::writings::Writing,
        request: &CitationRequest,
        prepared: &super::PreparedCitation,
        cancel: &Cancellation,
    ) -> Result<WritingCitation, EngineError> {
        crate::settings::writings::validate(std::slice::from_ref(writing)).map_err(|_| error(ErrorCode::BadInput))?;
        let source_health = prepared.source_health().clone();
        let mut assessment = None;
        let mut evidence = CitationProjectCheck {
            revision: Fingerprint::of_bytes(&serde_json::to_vec(writing).map_err(|_| error(ErrorCode::Internal))?)
                .as_str()
                .to_owned(),
            bibliography: None,
            checked_at_ms: None,
        };
        let checked = if prepared.uses_citation_keys() {
            writing
                .bibliography
                .as_ref()
                .map(|path| {
                    cancel.check()?;
                    let read = write::project::keys(path, None);
                    cancel.check()?;
                    evidence.bibliography = read.fingerprint().cloned();
                    evidence.checked_at_ms = read.current_complete().then(now_ms);
                    let project = prepared.project_evidence(&read, |_, _| {});
                    let keys = project.checks.clone();
                    assessment = Some(project);
                    Ok::<_, EngineError>(ProjectResult {
                        name: project_name(path),
                        keys,
                        problem: read.problem(),
                        damaged_lines: read.damaged_lines().to_vec(),
                        mutation: None,
                    })
                })
                .transpose()?
        } else {
            None
        };
        if request.strict
            && prepared.uses_citation_keys()
            && (checked.as_ref().is_none_or(|check| !check.settled())
                || assessment.as_ref().is_some_and(|check| !check.can_copy()))
        {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::StrictCitation));
        }
        let mut citation = prepared.result().clone();
        if let Some(receipt) = &mut citation.receipt {
            receipt.project = Some(evidence);
        }
        if assessment.as_ref().is_some_and(|check| !check.can_copy()) {
            citation = CitationResult::new(
                String::new(),
                None,
                None,
                DisplayTree::default(),
                citation
                    .outcomes
                    .into_iter()
                    .map(|outcome| match outcome {
                        ItemOutcome::Rendered { item } => ItemOutcome::Refused {
                            item,
                            error: CitationError::ConflictingKey,
                        },
                        refused => refused,
                    })
                    .collect(),
                citation.losses,
                citation.notices,
            )
            .with_warnings(citation.warnings);
        }
        Ok(WritingCitation {
            name: writing.name.clone(),
            citation,
            bibliography: checked,
            assessment,
            source_health,
        })
    }
    pub(super) fn project(
        &self,
        request: &ProjectRequest,
        cancel: &Cancellation,
    ) -> Result<super::health::Checked<ProjectResult>, EngineError> {
        if request.keys.len() > MAX_KEYS
            || request.undo.is_some() && (request.append || !request.keys.is_empty())
            || request.append && request.keys.is_empty()
        {
            return Err(error(ErrorCode::BadInput));
        }
        cancel.check()?;
        let path = std::path::absolute(&request.path).map_err(|_| error(ErrorCode::BadInput))?;
        let mutation = if let Some(undo) = &request.undo {
            Some(
                self.project_store()
                    .and_then(|store| write::change::undo(&store, &path, undo, cancel))
                    .map(|undone| ProjectMutation::Undone { claims: undone.claims }),
            )
        } else if request.append {
            let state = self.state()?;
            let mut records = Vec::new();
            for key in &request.keys {
                let pick = select(
                    state.index.snapshot(),
                    &state.libraries,
                    &ItemSelector::Key(key.clone()),
                )?;
                let LibraryObject::Record(record) = &pick.object else {
                    return Err(error(ErrorCode::NotFound));
                };
                records.push(record);
            }
            Some(
                self.project_store()
                    .and_then(|store| {
                        write::project::append(&store, &write::project::fresh(&path, None)?, &records, &|| true, cancel)
                    })
                    .map(ProjectMutation::from),
            )
        } else {
            None
        };
        let read = write::project::keys(&path, None);
        // Cancellation cannot turn a committed mutation into a missing receipt.
        if mutation.is_none() {
            cancel.check()?;
        }
        let mut answer = self.project_checks_checked(&read, &project_name(&path), &request.keys)?;
        answer.value.mutation = mutation.map(|mutation| {
            mutation.unwrap_or_else(|failure| ProjectMutation::Refused {
                problem: failure.into(),
            })
        });
        Ok(answer)
    }

    /// Check exact keys across all loaded libraries and report their health.
    fn project_checks_checked(
        &self,
        read: &ProjectRead,
        name: &str,
        keys: &[String],
    ) -> Result<super::health::Checked<ProjectResult>, EngineError> {
        let state = self.state()?;
        let keys = keys
            .iter()
            .map(|key| {
                let selector = ItemSelector::Key(key.clone());
                let record = match select(state.index.snapshot(), &state.libraries, &selector) {
                    Ok(SnapshotObject {
                        object: LibraryObject::Record(record),
                        ..
                    }) => Some(record),
                    _ => None,
                };
                ProjectKey {
                    key: key.clone(),
                    check: read.check(key, record),
                }
            })
            .collect();
        Ok(super::health::Checked {
            source_health: super::health::SourceHealth::of(state.libraries.values()),
            value: ProjectResult {
                name: name.to_owned(),
                keys,
                problem: read.problem(),
                damaged_lines: read.damaged_lines().to_vec(),
                mutation: None,
            },
        })
    }

    pub(super) fn entry_checked(
        &self,
        request: &EntryRequest,
        cancel: &Cancellation,
    ) -> Result<super::health::Checked<EntryResult>, EngineError> {
        cancel.check()?;
        let state = self.state()?;
        let selected = select(state.index.snapshot(), &state.libraries, &request.item)?;
        let source_health = super::consulted(&state, &request.item, &selected.object.id().library);
        let checked = |value| super::health::Checked {
            value,
            source_health: source_health.clone(),
        };
        let LibraryObject::Record(record) = &selected.object else {
            return Err(error(ErrorCode::NotFound));
        };
        let key = match record.citation_key() {
            Ok(Some(key)) => key.to_owned(),
            _ => {
                return Ok(checked(EntryResult::Refused {
                    reason: EntryRefusal::NoOriginal,
                }));
            }
        };
        let Some(path) = self.file_path(&selected.object.id().library)? else {
            return Ok(checked(EntryResult::Refused {
                reason: EntryRefusal::NoOriginal,
            }));
        };
        let answer = ibis_sources::original_entry(&path, selected.object.id(), &key, &selected.fingerprints.cite);
        cancel.check()?;
        Ok(checked(match answer {
            Ok(text) => EntryResult::Entry { key, text },
            Err(reason) => EntryResult::Refused { reason },
        }))
    }

    pub(crate) fn file_path(&self, library: &LibraryId) -> Result<Option<PathBuf>, EngineError> {
        let registry = self.shared.sources.recover_lock();
        Ok(registry.file_path(library))
    }

    /// The files the person chose: every open library file and each project's
    /// `.bib`, at the real place seen when they chose it, so a link pointed
    /// elsewhere since then carries nothing along.
    fn chosen_files(&self) -> Vec<Chosen> {
        let open = self.shared.sources.recover_lock().file_paths();
        let mut chosen: Vec<Chosen> = open
            .into_iter()
            .filter_map(|(path, library)| {
                let real = Chosen::file(&path).ok()?;
                let same = real
                    .canonicalize()
                    .is_ok_and(|seen| ibis_sources::library_id(&seen) == library);
                same.then_some(real)
            })
            .collect();
        if let Some(settings) = self.online_settings.as_deref()
            && let Ok(saved) = crate::settings::load(settings).cites()
        {
            let projects = &saved.device.writings;
            chosen.extend(
                projects
                    .iter()
                    .filter_map(|project| project.bibliography.as_deref())
                    .map(Chosen::saved)
                    .filter(Chosen::stands),
            );
        }
        chosen
    }

    /// Whether this is one of the files the person chose, by whatever name.
    pub(crate) fn chose(&self, path: &Path) -> bool {
        self.chosen_files().iter().any(|chosen| same_file(chosen, path))
    }

    /// Where a path in a request is read, and whether it is the person's own
    /// choice. Every request that takes a path asks here. One an AI app named
    /// is the person's choice only when it leads to a file they chose. In that
    /// file's folder it is read where it leads. Anywhere else it comes back as
    /// named, for a reader that refuses every link.
    pub(crate) fn asked(&self, path: &Path) -> Result<(PathBuf, bool), EngineError> {
        if !self.for_ai_app {
            return Ok((path.to_owned(), true));
        }
        let named = NamedByApp::new(path).ok_or_else(|| error(ErrorCode::BadInput))?;
        let chosen = self.chosen_files();
        Ok(match named.beside(&chosen) {
            Some(real) => {
                let own = chosen.iter().any(|file| **file == *real);
                (real, own)
            }
            None => (path.to_owned(), false),
        })
    }

    pub(crate) fn proposal_path(&self, library: &LibraryId) -> Option<PathBuf> {
        self.shared.sources.recover_lock().proposal_path(library)
    }
}

/// Whether both names lead to one file.
pub(crate) fn same_file(one: &Path, other: &Path) -> bool {
    one.canonicalize()
        .is_ok_and(|one| other.canonicalize().is_ok_and(|other| one == other))
}

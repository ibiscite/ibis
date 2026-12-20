//! Desktop automation uses the same library, formatter and manuscript reader
//! as the picker and CLI. The shell owns operating-system effects.

use crate::request::SearchRequest;
use crate::{Cancellation, Engine, ExportRequest, ExportResult, outputs, settings};
use ibis_core::contract::system_actions::*;
use ibis_core::contract::{
    CitationForm, CitationItem, CitationRequest, CitationResult, EngineError, ErrorCode, ErrorReason, Fingerprint,
    ItemRef, Language, LibraryId, OutputSpec, Record, Snapshot,
};
use ibis_core::identifier::{self, Identifier};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SEARCH_LIMIT: usize = 40;
const SELECTION_LIMIT: usize = 1000;
const SPOTLIGHT_PAGE: usize = 250;
const SPOTLIGHT_GRANTS: usize = 64;

/// Pages of an index rebuild use one immutable read. The next refresh reads
/// the source again. A grant or source change invalidates an unfinished batch.
#[derive(Default)]
pub(crate) struct Spotlight {
    batch: Option<IndexBatch>,
}

#[derive(PartialEq, Eq)]
struct IndexScope {
    source: Option<settings::LibrarySetting>,
    profile: Option<String>,
    grants: BTreeSet<LibraryId>,
}

struct IndexBatch {
    scope: IndexScope,
    snapshot: Arc<Snapshot>,
    libraries: BTreeSet<LibraryId>,
    revision: Fingerprint,
}

/// Cold launches and second-instance opens share this exact, read-only grammar.
/// Decode once, preserving literal + (including C++), and reject malformed escapes.
pub fn picker_link(url: &str) -> Option<String> {
    const MAX: usize = 16 * 1024;
    let (address, query) = url.split_once("?q=")?;
    if !address.eq_ignore_ascii_case("ibis://cite")
        || query.len() > MAX * 3
        || query.contains(['&', '#'])
        || query.split('%').skip(1).any(|part| {
            !part
                .as_bytes()
                .get(..2)
                .is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit))
        })
    {
        return None;
    }
    let decoded = percent_encoding::percent_decode_str(query).decode_utf8().ok()?;
    let text = decoded.trim();
    (!text.is_empty()
        && text.len() <= MAX
        && !decoded
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')))
    .then(|| text.to_owned())
}

pub(crate) fn perform(
    request: SystemActionRequest,
    settings: &Path,
    engine: impl FnOnce() -> Result<Engine, EngineError>,
    spotlight: &mut Spotlight,
) -> Result<SystemActionResult, EngineError> {
    if let SystemAction::PickerLink { url } = request.action {
        return Ok(SystemActionResult::Text {
            text: picker_link(&url).ok_or(ErrorCode::BadInput)?,
        });
    }
    if let SystemAction::FixCitation { text, review, index } = request.action {
        return Ok(SystemActionResult::CitationReview {
            review: fix_citation(request.language, &text, *review, index)?,
        });
    }
    let loaded = settings::load(settings);
    let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
    let cancel = Cancellation::default();
    let action = request.action;
    match action {
        SystemAction::AiStatus {} => {
            let progress = engine()?.pdf_index_status();
            let pdf_index = (progress.waiting + progress.ready + progress.failed > 0)
                .then(|| crate::service::reading::index_progress_text(&progress, request.language));
            return Ok(SystemActionResult::AiStatus {
                paused: saved.device.pause_ai,
                last_request_ms: settings::agent_access::last_request(settings).map(|time| time.saturating_mul(1000)),
                pdf_index,
                history_enabled: saved.portable.recent_citations(),
            });
        }
        SystemAction::AiAdditions { offset } => {
            return Ok(SystemActionResult::AiAdditions {
                state: crate::write::review_state(settings, request.language, offset)?,
            });
        }
        SystemAction::McpSetup { client } => {
            let home = crate::agent_apps::Home::here().ok_or(ErrorCode::SourceUnavailable)?;
            return Ok(SystemActionResult::Text {
                text: crate::agent_apps::setup_for(&home, &client)?,
            });
        }
        SystemAction::McpClients {} => {
            return Ok(SystemActionResult::McpClients {
                clients: crate::agent_apps::setup_clients(),
            });
        }
        SystemAction::DoiQuery { ref selection } => {
            let text = identifier::public_doi(selection)
                .or_else(|| {
                    let dois = identifier::dois_in(selection);
                    let [only] = dois.try_into().ok()?;
                    Some(only)
                })
                .ok_or_else(crate::online::input)?;
            return Ok(SystemActionResult::Text { text });
        }
        SystemAction::SpotlightPage { offset, revision } => {
            return spotlight.page(saved, engine, offset, revision, &cancel);
        }
        SystemAction::SpotlightOpen { .. } if saved.device.spotlight_libraries.is_empty() => {
            return Err(ErrorCode::NotFound.into());
        }
        _ => {}
    }
    let indexing = matches!(
        action,
        SystemAction::SpotlightLibraries {} | SystemAction::SpotlightOpen { .. }
    );
    let engine = engine()?;
    open(&engine, saved, if indexing { None } else { request.file }, &cancel)?;
    let snapshot = engine.snapshot()?;
    let citation = match action {
        SystemAction::VerifyCitations { text } => {
            if text.trim().is_empty() {
                let message = crate::catalogue::say(request.language, "verify-empty-clipboard", &[]);
                return Ok(SystemActionResult::CitationReview {
                    review: CitationReview {
                        rows: Vec::new(),
                        copy: citation_copy(request.language, text, 0),
                        message: Some(message.clone()),
                        report: message,
                        library: None,
                    },
                });
            }
            let engine = engine.with_online_settings(settings.to_path_buf());
            let input = crate::VerifyRequest {
                text,
                online: engine.online_actions_enabled(),
                // A person asked to check this text, so titles are searched too.
                search: engine.online_actions_enabled(),
            };
            let result = engine.verify(&input, &cancel)?;
            return Ok(SystemActionResult::CitationReview {
                review: result
                    .value
                    .picker_review(request.language, engine.default_add_library(), input.text),
            });
        }
        SystemAction::Search { query } => {
            let hits = engine.search(&search_request(query, SEARCH_LIMIT), &cancel)?.hits;
            return Ok(SystemActionResult::References {
                references: hits
                    .iter()
                    .filter_map(|hit| hit.item.object.as_record())
                    .map(|record| reference(record, request.language))
                    .collect(),
            });
        }
        SystemAction::References { ids } => {
            if ids.len() > SELECTION_LIMIT {
                return Err(ErrorCode::ResourceLimit.into());
            }
            return Ok(SystemActionResult::References {
                references: ids
                    .iter()
                    .filter_map(|id| resolve(&snapshot, id))
                    .map(|record| reference(record, request.language))
                    .collect(),
            });
        }
        SystemAction::Cite {
            ids,
            format,
            bibliography,
        } => {
            let items = selection(&snapshot, &ids)?;
            render(&engine, items, format.as_deref(), bibliography, saved, &cancel)?
        }
        SystemAction::DocumentBibliography { path, style } => {
            let output = format(style.as_deref(), true, saved)?;
            let exported = engine.export_document(
                &ExportRequest {
                    document: local_path(path)?,
                    output,
                    destination: None,
                },
                &cancel,
            )?;
            match exported.value {
                ExportResult::Exported {
                    read,
                    records: Some(records),
                    ..
                } if read.settled() && exported.source_health.is_ok() => {
                    let count = records.outcomes.len();
                    copy_content(*records, count)?
                }
                _ => {
                    return Err(EngineError::because(
                        ErrorCode::BadInput,
                        ErrorReason::DocumentCitations,
                    ));
                }
            }
        }
        SystemAction::Lookup { identifier } => {
            let id = identifier::parse_lookup(&identifier).ok_or_else(crate::online::input)?;
            let candidates = identifier_matches(&engine, &id, &cancel)?;
            let text = match candidates.as_slice() {
                [item] => render(&engine, vec![item.clone()], None, true, saved, &cancel)?.text,
                [] => {
                    crate::online::lookup(
                        &engine.with_online_settings(settings.to_path_buf()),
                        crate::online::LookupRequest {
                            identifier,
                            pdf: None,
                            style: None,
                        },
                        &cancel,
                    )?
                    .data
                    .citation
                }
                _ => return Err(ErrorCode::BadInput.into()),
            };
            return Ok(SystemActionResult::Text { text });
        }
        SystemAction::SpotlightLibraries {} => {
            return Ok(SystemActionResult::SpotlightLibraries {
                libraries: engine
                    .libraries()?
                    .libraries
                    .into_iter()
                    .filter_map(|library| {
                        let name = engine.picker_library_name(&library.id)?;
                        Some(SpotlightLibrary {
                            enabled: saved.device.spotlight_libraries.contains(&library.id),
                            id: library.id,
                            name,
                        })
                    })
                    .collect(),
            });
        }
        SystemAction::SpotlightOpen { id } => {
            let record = resolve(&snapshot, &id).ok_or(ErrorCode::NotFound)?;
            let authorized = saved.device.spotlight_libraries.contains(&record.id.library)
                && engine
                    .libraries()?
                    .libraries
                    .iter()
                    .any(|library| library.id == record.id.library && library.refresh_error.is_none());
            if !authorized {
                return Err(ErrorCode::NotFound.into());
            }
            return Ok(SystemActionResult::Text { text: id });
        }
        SystemAction::PickerLink { .. }
        | SystemAction::FixCitation { .. }
        | SystemAction::Recent { .. }
        | SystemAction::McpSetup { .. }
        | SystemAction::McpClients {}
        | SystemAction::AiStatus {}
        | SystemAction::AiAdditions { .. }
        | SystemAction::SpotlightPage { .. }
        | SystemAction::DoiQuery { .. } => {
            return Err(ErrorCode::Usage.into());
        }
    };
    Ok(SystemActionResult::Citation { citation })
}

pub(crate) fn citation_copy(language: Language, text: String, count: usize) -> CitationCopy {
    let label = if count == 0 {
        crate::catalogue::say(language, "verify-copy-original", &[])
    } else {
        crate::catalogue::say(language, "verify-copy-corrected", &[("count", &count.to_string())])
    };
    CitationCopy { text, label, count }
}

/// All spans address the original clipboard text. Only publish a new review
/// after the entire selection has passed the bounds and overlap checks.
pub(crate) fn fix_citation(
    language: Language,
    text: &str,
    mut review: CitationReview,
    index: usize,
) -> Result<CitationReview, EngineError> {
    if text.len() > crate::MAX_VERIFY_BYTES {
        return Err(ErrorCode::ResourceLimit.into());
    }
    let row = review
        .rows
        .get_mut(index)
        .filter(|row| !row.fix.is_empty())
        .ok_or(ErrorCode::BadInput)?;
    row.fixed = true;
    fn span(edit: &CitationCorrection) -> (usize, usize, &str) {
        (edit.start, edit.end, &edit.text)
    }
    let edits: BTreeSet<_> = review
        .rows
        .iter()
        .filter(|row| row.fixed)
        .flat_map(|row| row.fix.iter().map(span))
        .collect();
    let mut corrected = String::with_capacity(text.len());
    let mut cursor = 0;
    for &(start, end, replacement) in &edits {
        if start >= end || text.get(start..end).is_none() {
            return Err(ErrorCode::BadInput.into());
        }
        corrected.push_str(text.get(cursor..start).ok_or(ErrorCode::BadInput)?);
        corrected.push_str(replacement);
        cursor = end;
    }
    corrected.push_str(&text[cursor..]);
    review.copy = citation_copy(language, corrected, edits.len());
    // A numbered reference can be cited more than once. One fix can
    // resolve every occurrence, or just the shared part of another row.
    let fixed: Vec<_> = review
        .rows
        .iter()
        .map(|row| !row.fix.is_empty() && row.fix.iter().all(|edit| edits.contains(&span(edit))))
        .collect();
    for (row, fixed) in review.rows.iter_mut().zip(fixed) {
        if fixed {
            row.fixed = true;
            row.label = crate::catalogue::say(language, "verify-fixed", &[]);
            row.detail.clear();
        }
    }
    Ok(review)
}

fn mark_added(review: &mut CitationReview, identifier: &str, language: Language) {
    for row in &mut review.rows {
        if row.identifier.as_deref() == Some(identifier) {
            row.identifier = None;
            row.status = CitationReviewStatus::InLibrary;
            if !row.fixed {
                row.label = crate::catalogue::say(language, "verify-added", &[]);
                row.detail.clear();
            }
        }
    }
}

pub(crate) fn change_reference(
    request: SystemReferenceChange,
    path: &Path,
    engine: impl FnOnce() -> Result<Engine, EngineError>,
) -> Result<SystemReferenceChanged, EngineError> {
    let cancel = Cancellation::default();
    match request {
        SystemReferenceChange::AddVerifiedCitation {
            file,
            index,
            language,
            mut review,
        } => {
            let library = review.library.as_ref().ok_or(ErrorCode::BadInput)?;
            let identifier = review
                .rows
                .get(index)
                .and_then(|row| row.identifier.clone())
                .ok_or(ErrorCode::BadInput)?;
            let loaded = settings::load(path);
            let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
            let engine = engine()?;
            open(&engine, saved, file, &cancel)?;
            engine.add_verified_citation(path, library, &identifier, &cancel)?;
            mark_added(&mut review, &identifier, language);
            return Ok(SystemReferenceChanged {
                completed: true,
                review: Some(*review),
            });
        }
        SystemReferenceChange::ReviewAiAddition { decision } => {
            engine()?.review_ai_addition(path, decision, &cancel)?;
        }
        SystemReferenceChange::AuthorizeZoteroAdds {} => crate::write::authorize_zotero(path)?,
    }
    Ok(SystemReferenceChanged {
        completed: true,
        review: None,
    })
}

pub(crate) fn open(
    engine: &Engine,
    saved: &settings::Settings,
    file: Option<String>,
    cancel: &Cancellation,
) -> Result<(), EngineError> {
    let chosen = file.map(local_path).transpose()?.map(settings::LibrarySetting::Bibtex);
    let source = chosen.as_ref().or_else(|| {
        saved
            .portable
            .library
            .as_ref()
            .filter(|_| saved.portable.search_library())
    });
    if let Some(source) = source {
        crate::picker::open_library(engine, source, false, saved.device.zotero_profile.as_deref(), cancel)?;
    }
    Ok(())
}

fn local_path(path: String) -> Result<PathBuf, EngineError> {
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(ErrorCode::BadInput.into());
    }
    Ok(path)
}

fn resolve<'a>(snapshot: &'a Snapshot, id: &str) -> Option<&'a Record> {
    snapshot.get(snapshot.resolve_opaque(id)?)?.object.as_record()
}

fn reference(record: &Record, language: Language) -> SystemReference {
    let summary = record.summary();
    SystemReference {
        id: record.id.opaque_reference(),
        title: summary
            .title
            .or_else(|| record.citation_key().ok().flatten().map(str::to_owned))
            .unwrap_or_else(|| {
                crate::catalogue::text_in(language, "picker-native-untitled", None, &[]).unwrap_or_default()
            }),
        authors: summary.authors.into_iter().map(|author| author.name).collect(),
        year: summary.year,
    }
}

fn selection(snapshot: &Snapshot, ids: &[String]) -> Result<Vec<ItemRef>, EngineError> {
    if ids.is_empty() || ids.len() > SELECTION_LIMIT {
        return Err(ErrorCode::BadInput.into());
    }
    ids.iter()
        .map(|id| {
            resolve(snapshot, id)
                .map(|record| record.id.clone())
                .ok_or(ErrorCode::NotFound.into())
        })
        .collect()
}

fn search_request(query: String, limit: usize) -> SearchRequest {
    SearchRequest {
        query,
        limit,
        libraries: None,
        tag: None,
        collection: None,
        interpret_locator: false,
        display: None,
        context: None,
    }
}

fn identifier_matches(engine: &Engine, id: &Identifier, cancel: &Cancellation) -> Result<Vec<ItemRef>, EngineError> {
    let matches = |id: &Identifier| -> Result<Vec<ItemRef>, EngineError> {
        let query = format!("{}:{}", id.kind, id.value);
        Ok(engine
            .search(&search_request(query, 2), cancel)?
            .hits
            .iter()
            .filter_map(|hit| hit.item.object.as_record())
            .filter(|record| identifier::of_record(record).contains(id))
            .map(|record| record.id.clone())
            .collect())
    };
    let items = matches(id)?;
    if items.is_empty() && id.kind == "arxiv" {
        matches(&Identifier::new("doi", identifier::arxiv_doi(&id.value)))
    } else {
        Ok(items)
    }
}

fn format(id: Option<&str>, bibliography: bool, saved: &settings::Settings) -> Result<OutputSpec, EngineError> {
    let selected = id
        .map(outputs::find)
        .unwrap_or_else(|| {
            let default = saved.portable.output.as_deref().and_then(outputs::find);
            if bibliography {
                default
                    .filter(|entry| matches!(entry.output, OutputSpec::Csl { .. }))
                    .or_else(|| outputs::find(outputs::DEFAULT_STYLE))
            } else {
                default.or_else(|| outputs::find(outputs::DEFAULT_STYLE))
            }
        })
        .ok_or(ErrorCode::BadInput)?;
    if bibliography && !matches!(selected.output, OutputSpec::Csl { .. }) {
        return Err(ErrorCode::BadInput.into());
    }
    Ok(selected.output.clone())
}

pub(crate) fn render(
    engine: &Engine,
    items: Vec<ItemRef>,
    id: Option<&str>,
    bibliography: bool,
    saved: &settings::Settings,
    cancel: &Cancellation,
) -> Result<SystemCitation, EngineError> {
    let output = format(id, bibliography, saved)?;
    let count = items.len();
    let result = engine.cite(
        &CitationRequest {
            strict: false,
            form: if bibliography {
                CitationForm::BibliographyOnly
            } else {
                CitationForm::Normal
            },
            items: items
                .into_iter()
                .map(|item| CitationItem {
                    item,
                    expected_cite: None,
                    form: None,
                    locator: None,
                    prefix: Vec::new(),
                    suffix: Vec::new(),
                    suppress_author: false,
                    annotation: None,
                    expected_annotation_cite: None,
                })
                .collect(),
            keep_order: false,
            output,
            input_language: None,
            output_locale: saved.portable.citation_locale.clone(),
        },
        cancel,
    )?;
    copy_content(result, count)
}

fn copy_content(result: CitationResult, count: usize) -> Result<SystemCitation, EngineError> {
    result.copy_content(count).ok_or(ErrorCode::BadInput)?;
    Ok(SystemCitation {
        text: result.text,
        html: result.html,
        rtf: result.rtf,
    })
}

fn empty_page() -> SystemActionResult {
    SystemActionResult::SpotlightPage {
        page: SpotlightPage {
            revision: None,
            entries: Vec::new(),
            next: None,
        },
    }
}

impl Spotlight {
    fn page(
        &mut self,
        saved: &settings::Settings,
        engine: impl FnOnce() -> Result<Engine, EngineError>,
        offset: usize,
        expected: Option<Fingerprint>,
        cancel: &Cancellation,
    ) -> Result<SystemActionResult, EngineError> {
        let scope = IndexScope {
            source: saved
                .portable
                .library
                .clone()
                .filter(|_| saved.portable.search_library()),
            profile: saved.device.zotero_profile.clone(),
            grants: saved.device.spotlight_libraries.clone(),
        };
        if scope.source.is_none() || scope.grants.is_empty() {
            self.batch = None;
            return Ok(empty_page());
        }
        if offset == 0 {
            self.batch = None;
            let engine = engine()?;
            open(&engine, saved, None, cancel)?;
            let snapshot = engine.snapshot()?;
            let libraries: BTreeSet<_> = engine
                .libraries()?
                .libraries
                .into_iter()
                .filter(|library| scope.grants.contains(&library.id) && library.refresh_error.is_none())
                .map(|library| library.id)
                .collect();
            if libraries.is_empty() {
                return Ok(empty_page());
            }
            let revision = Fingerprint::of_bytes(
                &serde_json::to_vec(&(&libraries, &snapshot.fingerprints().full)).map_err(|_| ErrorCode::Internal)?,
            );
            if expected.as_ref() == Some(&revision) {
                return Ok(SystemActionResult::SpotlightPage {
                    page: SpotlightPage {
                        revision: Some(revision),
                        entries: Vec::new(),
                        next: None,
                    },
                });
            }
            self.batch = Some(IndexBatch {
                scope,
                snapshot,
                libraries,
                revision,
            });
        } else if !self
            .batch
            .as_ref()
            .is_some_and(|batch| batch.scope == scope && expected.as_ref() == Some(&batch.revision))
        {
            self.batch = None;
            return Err(ErrorCode::Cancelled.into());
        }
        let batch = self.batch.as_ref().ok_or(ErrorCode::Cancelled)?;
        let objects = batch.snapshot.objects().get(offset..).ok_or(ErrorCode::BadInput)?;
        let mut records = objects.iter().enumerate().filter_map(|(index, object)| {
            let record = object.object.as_record()?;
            if !batch.libraries.contains(&record.id.library) {
                return None;
            }
            Some((
                offset + index,
                SpotlightReference {
                    id: record.id.opaque_reference(),
                    title: record.summary().title?,
                },
            ))
        });
        let entries = records.by_ref().take(SPOTLIGHT_PAGE).map(|(_, entry)| entry).collect();
        let next = records.next().map(|(index, _)| index);
        let revision = Some(batch.revision.clone());
        if next.is_none() {
            self.batch = None;
        }
        Ok(SystemActionResult::SpotlightPage {
            page: SpotlightPage {
                revision,
                entries,
                next,
            },
        })
    }
}

pub(crate) fn change_spotlight(
    request: SpotlightChangeRequest,
    owner: &settings::Owner,
    engine: impl FnOnce() -> Result<Engine, EngineError>,
) -> Result<SpotlightChangeResult, EngineError> {
    let SpotlightChangeRequest { library, enabled } = request;
    let loaded = owner.read();
    let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
    if enabled {
        let engine = engine()?;
        open(&engine, saved, None, &Cancellation::default())?;
        if !engine
            .libraries()?
            .libraries
            .iter()
            .any(|open| open.id == library && open.refresh_error.is_none())
        {
            return Err(ErrorCode::NotFound.into());
        }
    }
    let source = saved.portable.library.clone();
    let profile = saved.device.zotero_profile.clone();
    let (_, result) = owner
        .change(|current| {
            if enabled {
                if current.portable.library != source
                    || current.device.zotero_profile != profile
                    || !current.portable.search_library()
                {
                    return Err(settings::SettingsError::Changed);
                }
                let grants = &mut current.device.spotlight_libraries;
                if grants.len() >= SPOTLIGHT_GRANTS && !grants.contains(&library) {
                    return Err(settings::SettingsError::Invalid("too many Spotlight libraries".into()));
                }
                grants.insert(library);
            } else {
                current.device.spotlight_libraries.remove(&library);
            }
            Ok(SpotlightChangeResult { enabled })
        })
        .map_err(|error| error.code())?;
    Ok(result)
}

/// What setup has done on this computer.
#[derive(serde::Serialize, serde::Deserialize, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WordStatus {
    /// Desktop Word is on this computer.
    pub word: bool,
    /// The certificate and key exist and load.
    pub certificate: bool,
    /// This account trusts the certificate.
    pub trusted: bool,
    /// Word lists the add-in.
    pub add_in: bool,
    /// Something answers on the pane's port.
    pub serving: bool,
    /// What answers on the port is not Ibis.
    pub port_busy: bool,
    /// The certificate has ended or soon will: setup makes a new one.
    pub renew: bool,
    /// Word lists an older add-in than this Ibis serves.
    pub outdated: bool,
    /// Word lists the add-in, but this command cannot read Word's copy (on
    /// a Mac, privacy protection can allow a look but not a read), so it
    /// cannot tell whether it is current.
    pub unreadable: bool,
}

impl WordStatus {
    pub fn ready(self) -> bool {
        self.certificate && self.trusted && self.add_in && !self.renew && !self.outdated
    }

    pub fn state(self) -> WordState {
        match self {
            _ if self.ready() && self.port_busy => WordState::PortBusy,
            _ if self.ready() && !self.serving => WordState::Stopped,
            _ if self.ready() => WordState::Ready,
            Self { word: false, .. } => WordState::NoWord,
            Self { renew: true, .. } => WordState::Expired,
            Self { outdated: true, .. } => WordState::Outdated,
            _ => WordState::Needed,
        }
    }
}

/// The platform helper reports its observations once, for the terminal and the RPC.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct WordReport {
    #[serde(flatten)]
    pub details: WordStatus,
    pub state: WordState,
    pub ready: bool,
    #[serde(flatten)]
    pub copies: Option<WordCopies>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum WordState {
    PortBusy,
    Stopped,
    Ready,
    NoWord,
    Expired,
    Outdated,
    Needed,
}

/// Both Settings and Welcome send back the exact control the engine offered.
pub(crate) fn integration(request: IntegrationRequest) -> Result<IntegrationResult, EngineError> {
    use IntegrationAction::*;
    let language = request.language;
    let text = |id| crate::catalogue::say(language, id, &[]);
    match &request.action {
        WordStatus {} | SetUpWord {} | RemoveWord {} => word_integration(request),
        LibreOfficeStatus {} | AddToLibreOffice {} => {
            use crate::libreoffice::{self, State};
            let mut state = libreoffice::status().state;
            let mut problem = None;
            if matches!(request.action, AddToLibreOffice {}) && matches!(state, State::Needed | State::Outdated) {
                if libreoffice::setup().is_err() {
                    problem = Some(text("libreoffice-addon-failed"));
                }
                // Opening the extension only starts LibreOffice's consent flow.
                state = libreoffice::status().state;
            }
            let (status, label) = match state {
                State::NoLibreOffice => ("settings-libreoffice-missing", None),
                State::Ready => ("settings-libreoffice-ready", None),
                State::Needed => ("settings-libreoffice-needed", Some("settings-libreoffice-add")),
                State::Outdated => ("settings-libreoffice-outdated", Some("settings-libreoffice-update")),
            };
            Ok(IntegrationResult {
                status: text(status),
                problem,
                button: label.map(|label| button(language, label, AddToLibreOffice {})),
                ..Default::default()
            })
        }
        ObsidianStatus {} | SetUpVault { .. } | RemoveVault { .. } | UpdateVaults {} => {
            use crate::obsidian;
            let profile = obsidian::profile();
            let profile = profile.as_deref();
            let mut problem = None;
            let mut reopen = None;
            if let SetUpVault { path } | RemoveVault { path } = &request.action {
                let setup = matches!(request.action, SetUpVault { .. });
                // A stale switch or an arbitrary path must never grant vault access.
                let folder = Path::new(path);
                if !folder.is_absolute()
                    || !obsidian::status(profile)
                        .iter()
                        .any(|v| v.path == folder && v.installed != setup)
                {
                    return Err(ErrorCode::BadInput.into());
                }
                match obsidian::change(profile, folder, setup) {
                    Ok(_) if setup => reopen = Some(folder),
                    Ok(_) => (),
                    Err(_) => problem = Some(text("settings-obsidian-failed")),
                }
            } else if matches!(request.action, UpdateVaults {}) && obsidian::update(profile).is_err() {
                problem = Some(text("settings-obsidian-failed"));
            }
            let vaults = obsidian::status(profile);
            Ok(IntegrationResult {
                status: if vaults.is_empty() {
                    text("settings-obsidian-none")
                } else {
                    String::new()
                },
                vaults: vaults
                    .into_iter()
                    .map(|v| {
                        let mut row = vault_row(language, &v);
                        if Some(v.path.as_path()) == reopen {
                            row.status.push('\n');
                            row.status.push_str(&text("settings-obsidian-reopen"));
                        }
                        row
                    })
                    .collect(),
                problem,
                ..Default::default()
            })
        }
    }
}

fn button(language: Language, label: &str, action: IntegrationAction) -> IntegrationButton {
    IntegrationButton {
        label: crate::catalogue::say(language, label, &[]),
        action,
        progress: None,
        before: None,
    }
}

fn vault_row(language: Language, vault: &crate::obsidian::Vault) -> IntegrationVault {
    use crate::obsidian::State as VaultState;
    use IntegrationAction::*;
    let path = vault.path.display().to_string();
    let name = vault
        .path
        .file_name()
        .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
    let status = match vault.state() {
        VaultState::Absent => "settings-obsidian-vault-off",
        VaultState::Outdated => "settings-obsidian-vault-outdated",
        VaultState::Disabled => "settings-obsidian-vault-disabled",
        VaultState::Enabled => "settings-obsidian-vault-on",
    };
    let toggle = if vault.installed {
        RemoveVault { path: path.clone() }
    } else {
        SetUpVault { path: path.clone() }
    };
    IntegrationVault {
        name,
        path,
        installed: vault.installed,
        status: crate::catalogue::say(language, status, &[]),
        toggle,
        update: (vault.state() == VaultState::Outdated)
            .then(|| button(language, "settings-obsidian-update", UpdateVaults {})),
    }
}

/// The bundled command owns the platform-specific certificate and add-in
/// installation. Never expose its terminal diagnostics to the app.
fn word_integration(request: IntegrationRequest) -> Result<IntegrationResult, EngineError> {
    use IntegrationAction::*;
    if !cfg!(any(target_os = "macos", windows)) {
        return Err(ErrorCode::Usage.into());
    }
    let program = std::env::current_exe().map_err(|_| EngineError::new(ErrorCode::Internal))?;
    let run = |verb: &str| {
        let mut command = std::process::Command::new(&program);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let output = command
            .args(["--json", "word", verb])
            .stdin(std::process::Stdio::null())
            .output()
            .ok()?;
        output.status.success().then_some(output.stdout)
    };
    let language = request.language;
    let read = || {
        let bytes = run("status")?;
        let WordReport { mut state, copies, .. } = serde_json::from_slice(&bytes).ok()?;
        if state == WordState::Stopped && request.server_ready == Some(true) {
            state = WordState::Ready;
        }
        let mut result = word_row(
            language,
            state,
            copies.is_some() && request.placement_blocked == Some(true),
        );
        result.copies = copies;
        Some(result)
    };
    let failed = || crate::catalogue::say(language, "picker-native-request-failed", &[]);
    let retry = || IntegrationResult {
        status: failed(),
        button: Some(button(language, "settings-word-try-again", WordStatus {})),
        ..Default::default()
    };
    let Some(current) = read() else { return Ok(retry()) };
    let verb = match request.action {
        SetUpWord {} => "setup",
        RemoveWord {} => "remove",
        _ => return Ok(current),
    };
    if !current.button.is_some_and(|b| b.action == request.action) {
        return Err(ErrorCode::BadInput.into());
    }
    let success = run(verb).is_some();
    let mut result = read().unwrap_or_else(retry);
    if success && matches!(request.action, RemoveWord {}) {
        result.word_server = Some(WordServerChange::Stop);
    } else if !success {
        result.problem = Some(failed());
    }
    Ok(result)
}

fn word_row(language: Language, state: WordState, blocked: bool) -> IntegrationResult {
    use IntegrationAction::*;
    use WordEffect::*;
    use WordState::*;
    let (status, due) = match state {
        Ready | Outdated if blocked => (
            "refresh-blocked",
            Some(("show-files", WordStatus {}, Some(RevealFiles))),
        ),
        Ready => ("ready", Some(("remove", RemoveWord {}, None))),
        NoWord => ("missing", None),
        Needed => ("needed", Some(("set-up", SetUpWord {}, Some(StopServer)))),
        Expired => ("expired", Some(("renew", SetUpWord {}, Some(StopServer)))),
        Outdated => ("outdated", Some(("update", SetUpWord {}, Some(StopServer)))),
        Stopped => ("stopped", Some(("restart", WordStatus {}, Some(RestartServer)))),
        PortBusy => ("port-busy", Some(("try-again", WordStatus {}, Some(RestartServer)))),
    };
    let text = |id: &str| crate::catalogue::say(language, &format!("settings-word-{id}"), &[]);
    IntegrationResult {
        status: text(status),
        button: due.map(|(label, action, before)| IntegrationButton {
            label: text(label),
            before,
            progress: match action {
                SetUpWord {} => Some(text("working")),
                RemoveWord {} => Some(text("removing")),
                _ => None,
            },
            action,
        }),
        word_server: (state == Stopped).then_some(WordServerChange::Start),
        ..Default::default()
    }
}

/// Uninstall and repair, for Settings on every system: the plan, then the same
/// plan carried out. The work is the `ibis` command's own, run from the
/// executable serving this engine, so the terminal and Settings never differ.
pub(crate) fn maintain(request: MaintenanceRequest) -> Result<MaintenanceResult, EngineError> {
    let program = std::env::current_exe().map_err(|_| EngineError::new(ErrorCode::Internal))?;
    maintain_with(&program, request)
}

pub(crate) fn maintain_with(program: &Path, request: MaintenanceRequest) -> Result<MaintenanceResult, EngineError> {
    let name = match request.action {
        MaintenanceAction::Uninstall => "uninstall",
        MaintenanceAction::Repair => "repair",
    };
    // The command plans, and with --plan carries out only the plan it fingerprinted: a plan
    // that changed after it was shown is refused there, where the work happens.
    let run = |flags: &[&str]| -> Result<(Vec<MaintenanceStep>, Fingerprint), EngineError> {
        let output = std::process::Command::new(program)
            .args(["--json", name])
            .args(flags)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|_| EngineError::new(ErrorCode::Internal))?;
        let reply: serde_json::Value =
            serde_json::from_slice(&output.stdout).map_err(|_| EngineError::new(ErrorCode::Internal))?;
        if reply["error"]["code"] == "bad-input" {
            return Err(EngineError::new(ErrorCode::BadInput));
        }
        let steps = serde_json::from_value(reply["data"]["steps"].clone())
            .map_err(|_| EngineError::new(ErrorCode::Internal))?;
        let plan =
            serde_json::from_value(reply["data"]["plan"].clone()).map_err(|_| EngineError::new(ErrorCode::Internal))?;
        Ok((steps, plan))
    };
    let Some(confirmed) = request.apply else {
        let (planned, plan) = run(&["--dry-run"])?;
        return Ok(maintenance_dialog(request.action, planned, plan, false));
    };
    let (steps, plan) = run(&["--yes", "--plan", confirmed.as_str()])?;
    Ok(maintenance_dialog(request.action, steps, plan, true))
}

/// The words Settings shows for a plan or its result, so every system says
/// the same thing.
fn maintenance_dialog(
    action: MaintenanceAction,
    mut steps: Vec<MaintenanceStep>,
    plan: Fingerprint,
    applied: bool,
) -> MaintenanceResult {
    use crate::catalogue::say;
    let verb = match action {
        MaintenanceAction::Uninstall => "remove",
        MaintenanceAction::Repair => "repair",
    };
    for step in &mut steps {
        let kind = match step.kind {
            MaintenanceKind::Word => "word",
            MaintenanceKind::Obsidian => "obsidian",
            MaintenanceKind::AiApp => "ai",
            MaintenanceKind::Cache => "cache",
        };
        // A vault by its folder's name; the full path is in the target.
        let name = match step.kind {
            MaintenanceKind::Obsidian => Path::new(&step.target)
                .file_name()
                .map_or_else(|| step.target.clone(), |name| name.to_string_lossy().into_owned()),
            _ => step.target.clone(),
        };
        let line = say(None, &format!("maintenance-step-{kind}-{verb}"), &[("target", &name)]);
        step.line = match step.outcome {
            MaintenanceOutcome::Failed => say(
                None,
                "maintenance-step-failed",
                &[("step", &line), ("detail", &step.detail)],
            ),
            _ => line,
        };
    }
    let list = steps
        .iter()
        .map(|step| format!("- {}", step.line))
        .collect::<Vec<_>>()
        .join("\n");
    let joined = |first: String| {
        if list.is_empty() {
            first
        } else {
            format!("{first}\n\n{list}")
        }
    };
    let failed = steps.iter().any(|step| step.outcome == MaintenanceOutcome::Failed);
    let system = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    };
    let (title, message, confirm) = match (action, applied) {
        (MaintenanceAction::Repair, false) if steps.is_empty() => (
            say(None, "maintenance-repair-nothing", &[]),
            say(None, "maintenance-repair-nothing-line", &[]),
            None,
        ),
        (_, false) => (
            say(None, &format!("maintenance-{verb}-title"), &[]),
            joined(say(None, &format!("maintenance-{verb}-line"), &[])),
            Some(say(None, &format!("maintenance-{verb}-button"), &[])),
        ),
        (_, true) if failed => (say(None, "maintenance-failed", &[]), list.clone(), None),
        (MaintenanceAction::Repair, true) => (say(None, "maintenance-repair-done", &[]), list.clone(), None),
        (MaintenanceAction::Uninstall, true) => (
            say(None, "maintenance-remove-done", &[]),
            say(None, &format!("maintenance-remove-done-line-{system}"), &[]),
            None,
        ),
    };
    let dismiss = say(
        None,
        if confirm.is_some() {
            "settings-cancel"
        } else {
            "maintenance-ok"
        },
        &[],
    );
    MaintenanceResult {
        action,
        steps,
        plan,
        applied,
        title,
        message,
        confirm,
        dismiss,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn setup_picker_links_open_only_a_query_without_a_library() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Spotlight::default();
        let mut open = |url: &str| {
            let request = serde_json::from_value(serde_json::json!({
                "language": "en-US", "action": {"action":"picker-link","url":url}
            }))
            .ok()?;
            match perform(
                request,
                &dir.path().join("none"),
                || panic!("opened a library"),
                &mut session,
            )
            .ok()?
            {
                SystemActionResult::Text { text } => Some(text),
                _ => None,
            }
        };
        for _ in 0..2 {
            assert_eq!(
                open("ibis://cite?q=Invented%20C++%20%26%20Book").as_deref(),
                Some("Invented C++ & Book")
            );
            for url in [
                "ibis://open?q=book",
                "ibis://cite?file=%2Finvented.bib",
                "ibis://cite?q=a&q=b",
                "ibis://user@cite?q=a",
                "ibis://cite?q=a#write",
                "ibis://cite?q=hello%00world",
                "ibis://cite?q=%20",
                "ibis://cite?q=%FF",
                "ibis://cite?q=%",
                "ibis://cite?q=a&paste=1",
                &format!("ibis://cite?q={}", "a".repeat(16385)),
            ] {
                assert!(open(url).is_none(), "{url}");
            }
        }
    }

    #[test]
    fn word_recovery_never_prompts_for_trust_to_restart_or_reveal() {
        use IntegrationAction::*;
        use WordEffect::*;
        use WordState::*;
        for language in Language::ALL {
            let row = |state, blocked| word_row(language, state, blocked);
            for state in [Stopped, PortBusy] {
                let button = row(state, false).button.unwrap();
                assert_eq!(button.before, Some(RestartServer));
                assert_eq!(button.action, WordStatus {});
                assert!(button.progress.is_none());
            }
            assert!(row(NoWord, false).button.is_none());
            for state in [Ready, Outdated] {
                let shown = row(state, true);
                assert_eq!(shown.button.unwrap().before, Some(RevealFiles));
                assert!(!shown.status.starts_with("settings-"));
            }
            for state in [Expired, Outdated, Needed] {
                let button = row(state, false).button.unwrap();
                assert_eq!(button.action, SetUpWord {});
                assert!(button.progress.is_some());
            }
            assert_eq!(row(Ready, false).button.unwrap().action, RemoveWord {});
        }
    }

    const REFERENCES: &str = r#"
@book{lantern, title={Invented Lanterns}, author={Vale, Ada}, year={2026}, doi={10.98765/invented}}
@book{bridge, title={Invented Bridges}, author={Fen, Mira}, year={2025}, isbn={9780306406157}}
@article{kite, title={Invented Kites}, author={Oro, Teo}, year={2024}, eprint={2412.01234}, archiveprefix={arXiv}}
"#;

    struct Library {
        _root: tempfile::TempDir,
        library: PathBuf,
        settings: settings::Owner,
        spotlight: std::cell::RefCell<Spotlight>,
    }

    impl Library {
        fn new(contents: &str) -> Self {
            let root = tempfile::tempdir().unwrap();
            let directory = root.path().canonicalize().unwrap();
            let library = directory.join("invented.bib");
            fs::write(&library, contents).unwrap();
            let settings = settings::Owner::open(directory.join("settings.json"));
            settings
                .change(|saved| {
                    saved.portable.library = Some(settings::LibrarySetting::Bibtex(library.clone()));
                    // Tests stay offline: no lookup reaches a real server.
                    saved.portable.online_actions = Some(false);
                    Ok::<_, settings::SettingsError>(())
                })
                .unwrap();
            Self {
                _root: root,
                library,
                settings,
                spotlight: std::cell::RefCell::default(),
            }
        }

        fn call(&self, action: SystemAction) -> Result<SystemActionResult, EngineError> {
            let request = SystemActionRequest {
                action,
                language: Language::English,
                file: None,
            };
            perform(
                request,
                self.settings.path(),
                test_engine,
                &mut self.spotlight.borrow_mut(),
            )
        }
    }

    fn test_engine() -> Result<Engine, EngineError> {
        Ok(Engine::new()?.without_file_watches().with_documents_in_process())
    }

    #[test]
    fn citation_review_fixes_use_the_original_snapshot_and_count_distinct_spans() {
        let fixture = Library::new(REFERENCES);
        let text =
            "Café ☀\nVale, A. (2020). Invented Lanterns. doi:10.98765/invented\nFen, M. (2021). Invented Bridges.";
        let Ok(SystemActionResult::CitationReview { mut review }) =
            fixture.call(SystemAction::VerifyCitations { text: text.into() })
        else {
            panic!("expected a review")
        };
        assert_eq!(review.copy.text, text);
        assert_eq!(review.copy.count, 0);
        assert_eq!(review.copy.label, "Copy Original Text");
        assert_eq!(review.rows.len(), 2);
        // A second occurrence shares the same bibliography entry.
        review.rows.push(review.rows[0].clone());
        let fix = |review, index| {
            let action = SystemAction::FixCitation {
                text: text.into(),
                review: Box::new(review),
                index,
            };
            let Ok(SystemActionResult::CitationReview { review }) = fixture.call(action) else {
                panic!("expected a corrected review")
            };
            review
        };
        let review = fix(review, 2);
        assert!(review.rows[0].fixed && review.rows[2].fixed && !review.rows[1].fixed);
        assert_eq!(review.rows[0].label, "Fixed");
        assert_eq!(review.copy.text, text.replace("2020", "2026"));
        assert_eq!(review.copy.label, "Copy Corrected Text (1)");
        let review = fix(review, 1);
        assert_eq!(review.copy.count, 2);
        assert_eq!(review.copy.text, text.replace("2020", "2026").replace("2021", "2025"));
        assert_eq!(review.copy.label, "Copy Corrected Text (2)");
    }

    #[test]
    fn citation_review_marks_repeated_identifiers_only_after_add_succeeds() {
        let fixture = Library::new(REFERENCES);
        let id = "10.5555/beacon";
        let Ok(SystemActionResult::CitationReview { mut review }) = fixture.call(SystemAction::VerifyCitations {
            text: format!("{id}\n{id}"),
        }) else {
            panic!("expected a review")
        };
        assert!(review.library.is_some());
        assert_eq!(review.rows.len(), 2);
        // The lookup was offered while online, then Online actions were turned off.
        for row in &mut review.rows {
            row.identifier = Some(id.into());
            row.status = CitationReviewStatus::FoundOnline;
        }
        let request = SystemReferenceChange::AddVerifiedCitation {
            index: 0,
            language: Language::English,
            review: Box::new(review.clone()),
            file: None,
        };
        assert!(change_reference(request, fixture.settings.path(), test_engine).is_err());
        assert_eq!(fs::read_to_string(&fixture.library).unwrap(), REFERENCES);
        mark_added(&mut review, id, Language::English);
        assert!(review.rows.iter().all(|row| row.identifier.is_none()
            && row.label == "Added"
            && matches!(row.status, CitationReviewStatus::InLibrary)));
    }

    #[test]
    fn citation_review_rejects_conflicting_or_invalid_utf8_spans() {
        let language = Language::English;
        let text = "é123";
        let edit = |start, end| CitationCorrection {
            start,
            end,
            text: "lantern".into(),
        };
        let row = CitationReviewRow {
            citation: text.into(),
            label: "Found online".into(),
            detail: String::new(),
            status: CitationReviewStatus::FoundOnline,
            fix: vec![edit(2, 4)],
            fixed: false,
            identifier: Some("10.98765/invented".into()),
        };
        let review = CitationReview {
            copy: citation_copy(language, text.into(), 0),
            rows: vec![row],
            message: None,
            report: String::new(),
            library: None,
        };
        assert!(fix_citation(language, text, review.clone(), 1).is_err());
        for bad in [
            edit(0, 1),
            edit(3, 5),
            edit(4, 3),
            edit(4, 6),
            CitationCorrection {
                text: "conflict".into(),
                ..edit(2, 4)
            },
        ] {
            let mut attempt = review.clone();
            attempt.rows[0].fix.push(bad);
            assert!(fix_citation(language, text, attempt, 0).is_err());
        }
        let mut review = review;
        review.rows[0].fix.extend([edit(2, 4), edit(0, 2)]);
        let review = fix_citation(language, text, review, 0).unwrap();
        assert_eq!(review.copy.text, "lanternlantern3");
        assert_eq!(review.copy.count, 2);
    }

    #[test]
    fn finds_stable_entities_and_cites_the_selection_or_document() {
        let fixture = Library::new(REFERENCES);
        let Ok(SystemActionResult::References { references }) = fixture.call(SystemAction::Search {
            query: "lanterns".into(),
        }) else {
            panic!("expected references")
        };
        let [reference] = references.as_slice() else {
            panic!("one reference")
        };
        assert_eq!(reference.title, "Invented Lanterns");
        assert!(reference.id.starts_with("id:"));
        assert!(!reference.id.contains("lantern"));
        let id = reference.id.clone();
        let Ok(SystemActionResult::References { references }) =
            fixture.call(SystemAction::Search { query: id.clone() })
        else {
            panic!("expected reference")
        };
        assert_eq!(references[0].id, id);
        let cite = |ids, format: &str, bibliography| {
            fixture.call(SystemAction::Cite {
                ids,
                format: Some(format.into()),
                bibliography,
            })
        };
        let Ok(SystemActionResult::Citation { citation }) = cite(vec![id.clone()], "pandoc", false) else {
            panic!("expected key citation")
        };
        assert_eq!(citation.text, "[@lantern]");
        let Ok(SystemActionResult::Citation { citation }) = cite(vec![id.clone()], "apa", true) else {
            panic!("expected bibliography")
        };
        assert!(citation.text.to_lowercase().contains("invented lanterns"));
        assert!(citation.rtf.is_some());
        assert_eq!(
            cite(vec![id, "id:missing".into()], "apa", false).err().unwrap().code,
            ErrorCode::NotFound
        );

        let document = fixture.library.with_extension("md");
        fs::write(&document, "A citation [@lantern] and a second [@bridge].\n").unwrap();
        let export = || {
            fixture.call(SystemAction::DocumentBibliography {
                path: document.to_str().unwrap().into(),
                style: Some("apa".into()),
            })
        };
        let Ok(SystemActionResult::Citation { citation }) = export() else {
            panic!("expected manuscript bibliography")
        };
        let bibliography = citation.text.to_lowercase();
        assert!(bibliography.contains("invented bridges") && bibliography.contains("invented lanterns"));
        fs::write(document.clone(), "A missing reference [@missing].\n").unwrap();
        assert_eq!(export().err().unwrap().reason, Some(ErrorReason::DocumentCitations));
    }

    #[test]
    fn identifier_lookup_prefers_local_matches_and_respects_the_online_switch() {
        let fixture = Library::new(REFERENCES);
        for (identifier, title) in [
            ("https://doi.org/10.98765/invented", "Invented lanterns"),
            ("ISBN 9780306406157", "Invented bridges"),
            ("arXiv:2412.01234", "Invented kites"),
        ] {
            let result = fixture.call(SystemAction::Lookup {
                identifier: identifier.into(),
            });
            let Ok(SystemActionResult::Text { text }) = result else {
                panic!("expected local reference for {identifier}")
            };
            assert!(text.to_lowercase().contains(&title.to_lowercase()), "{text}");
        }
        assert_eq!(
            fixture
                .call(SystemAction::Lookup {
                    identifier: "10.98765/missing".into()
                })
                .err()
                .unwrap()
                .reason,
            Some(ErrorReason::OnlineActionsOff)
        );
    }

    #[test]
    fn spotlight_publishes_titles_only_after_grant_and_rejects_a_stale_page() {
        let contents: String = (0..=SPOTLIGHT_PAGE)
            .map(|index| {
                format!(
                    "@article{{key{index},title={{Invented Reference {index}}},abstract={{Invented private text}}}}\n"
                )
            })
            .collect();
        let fixture = Library::new(&contents);
        let get_page = |offset, revision| match fixture.call(SystemAction::SpotlightPage { offset, revision }) {
            Ok(SystemActionResult::SpotlightPage { page }) => Ok(page),
            Err(error) => Err(error),
            _ => panic!("expected a Spotlight page"),
        };
        assert!(get_page(0, None).unwrap().revision.is_none());
        let Ok(SystemActionResult::SpotlightLibraries { libraries }) =
            fixture.call(SystemAction::SpotlightLibraries {})
        else {
            panic!("expected libraries")
        };
        let [library] = libraries.as_slice() else {
            panic!("one library")
        };
        assert!(!library.enabled);
        let grant = |enabled| {
            change_spotlight(
                SpotlightChangeRequest {
                    library: library.id.clone(),
                    enabled,
                },
                &fixture.settings,
                test_engine,
            )
            .unwrap()
        };
        assert!(grant(true).enabled);
        let first = get_page(0, None).unwrap();
        assert_eq!(first.entries.len(), SPOTLIGHT_PAGE);
        let second = get_page(first.next.unwrap(), first.revision.clone()).unwrap();
        assert_eq!(second.entries.len(), 1);
        assert!(!first.entries.iter().any(|entry| entry.id == second.entries[0].id));
        assert!(get_page(0, first.revision.clone()).unwrap().entries.is_empty());
        let id = first.entries[0].id.clone();
        let open = || fixture.call(SystemAction::SpotlightOpen { id: id.clone() });
        assert!(matches!(open(), Ok(SystemActionResult::Text { text }) if text == id));
        let before_edit = get_page(0, None).unwrap();
        fs::write(
            &fixture.library,
            contents.replace("Invented Reference 0", "Updated Reference 0"),
        )
        .unwrap();
        let remaining = get_page(before_edit.next.unwrap(), before_edit.revision.clone()).unwrap();
        assert_eq!(remaining.revision, before_edit.revision);
        let edited = get_page(0, None).unwrap();
        assert_ne!(edited.revision, before_edit.revision);
        assert_eq!(
            get_page(first.next.unwrap(), first.revision).err().unwrap().code,
            ErrorCode::Cancelled
        );
        let before_revoke = get_page(0, None).unwrap();
        assert!(!grant(false).enabled);
        assert!(
            get_page(before_revoke.next.unwrap(), before_revoke.revision)
                .unwrap()
                .entries
                .is_empty()
        );
        assert!(get_page(0, None).unwrap().revision.is_none());
        assert_eq!(open().err().unwrap().code, ErrorCode::NotFound);
    }
}

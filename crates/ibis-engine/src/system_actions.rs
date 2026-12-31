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
const DESKTOP_LIMIT: usize = 10;
const SPOTLIGHT_PAGE: usize = 250;
/// The most libraries one kind of permission may name.
const GRANTS: usize = 64;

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

/// A file's name decides, as its import does, once it is known not to be a folder.
/// Only the Library takes several files.
fn dropped(language: Language, place: DropPlace, paths: Vec<String>) -> DroppedFiles {
    let refused = |id| DroppedFiles::Refused {
        text: crate::catalogue::say(language, id, &[]),
    };
    let named = |path: &str, names: &[&str]| {
        Path::new(path)
            .extension()
            .is_some_and(|ext| names.iter().any(|name| ext.eq_ignore_ascii_case(name)))
    };
    let pdf = |path: &str| named(path, &["pdf"]);
    let library = |path: &str| crate::names_a_library(Path::new(path));
    // The review in the Library names what it could not read, so one file it
    // can use is enough.
    let imports = |path: &String| is_folder(path) || pdf(path) || library(path) || named(path, &["txt"]);
    if place == DropPlace::Library && paths.iter().any(imports) {
        return DroppedFiles::Import { paths };
    }
    let [path] = match <[String; 1]>::try_from(paths) {
        Ok(one) => one,
        Err(_) => return refused("drop-one-file"),
    };
    if is_folder(&path) {
        return match place {
            DropPlace::Picker => DroppedFiles::OpenLibrary { path },
            _ => refused("drop-unsupported"),
        };
    }
    if pdf(&path) {
        return DroppedFiles::LookUpPdf { path };
    }
    if named(&path, crate::home::document::EXTENSIONS)
        || (place == DropPlace::Window
            && crate::abilities::file_checks().any(|ability| ability.accepts_file(Path::new(&path))))
    {
        return DroppedFiles::OpenDocument { path };
    }
    match place {
        DropPlace::Picker if library(&path) => DroppedFiles::OpenLibrary { path },
        DropPlace::Window if library(&path) => refused("drop-on-library"),
        _ => refused("drop-unsupported"),
    }
}

fn is_folder(path: &str) -> bool {
    let path = PathBuf::from(path);
    ibis_sources::inspect_io(move || path.is_dir()).unwrap_or_default()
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
    if let SystemAction::DropFiles { place, paths } = request.action {
        return Ok(SystemActionResult::DroppedFiles {
            dropped: dropped(request.language, place, paths),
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
            let paused = saved.device.pause_ai;
            return Ok(SystemActionResult::AiStatus {
                paused,
                can_pause: paused || crate::agent_apps::any_connected(),
                last_request_ms: (!paused)
                    .then(|| settings::agent_access::last_request(settings))
                    .flatten()
                    .map(|time| time.saturating_mul(1000)),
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
        SystemAction::DesktopSearch { ref query }
            if query.trim().chars().nth(1).is_none() || !desktop_enabled(saved) =>
        {
            return Ok(SystemActionResult::DesktopResults { rows: Vec::new() });
        }
        SystemAction::SpotlightPage { offset, revision } => {
            return spotlight.page(saved, engine, offset, revision, &cancel);
        }
        SystemAction::DesktopReferences { .. } if !desktop_enabled(saved) => {
            return Ok(SystemActionResult::DesktopResults { rows: Vec::new() });
        }
        SystemAction::SpotlightOpen { .. } if !desktop_enabled(saved) => {
            return Err(ErrorCode::NotFound.into());
        }
        _ => {}
    }
    if for_shortcuts(&action) {
        return shortcut(action, request.language, &engine()?, saved, settings, &cancel);
    }
    let desktop = matches!(
        action,
        SystemAction::SpotlightLibraries {}
            | SystemAction::SpotlightOpen { .. }
            | SystemAction::DesktopSearch { .. }
            | SystemAction::DesktopReferences { .. }
    );
    let engine = engine()?;
    let file = if desktop { None } else { request.file };
    let local_selection = matches!(action, SystemAction::CheckCopiedCitation { .. });
    if local_selection
        && file.is_none()
        && let Some(settings::LibrarySetting::ZoteroWeb(web)) = saved.chosen()
    {
        // Even a normal open of a complete Zotero copy can schedule a sync.
        engine.open_kept_zotero_web(web.libraries(), &cancel)?;
    } else {
        open(&engine, saved, file, &cancel)?;
    }
    let snapshot = engine.snapshot()?;
    match action {
        SystemAction::VerifyCitations { text } => verify_citations(&engine, request.language, text, settings, &cancel),
        SystemAction::CheckCopiedCitation { text } => check_copied_citation(&engine, request.language, text, &cancel),
        SystemAction::DesktopSearch { query } => {
            let libraries = granted_libraries(&engine, &saved.device.spotlight_libraries)?;
            let mut rows = Vec::new();
            if !libraries.is_empty() {
                let mut search = search_request(query, DESKTOP_LIMIT);
                search.libraries = Some(libraries.into_iter().collect());
                rows = engine
                    .search(&search, &cancel)?
                    .hits
                    .iter()
                    .filter_map(|hit| desktop_row(&hit.item, request.language))
                    .collect();
            }
            Ok(SystemActionResult::DesktopResults { rows })
        }
        SystemAction::DesktopReferences { ids } => {
            let libraries = granted_libraries(&engine, &saved.device.spotlight_libraries)?;
            let rows = ids
                .iter()
                .take(DESKTOP_LIMIT)
                .filter_map(|id| snapshot.resolve_opaque(id))
                .filter(|item| libraries.contains(&item.library))
                .filter_map(|item| desktop_row(snapshot.get(item)?, request.language))
                .collect();
            Ok(SystemActionResult::DesktopResults { rows })
        }
        SystemAction::SpotlightLibraries {} => Ok(SystemActionResult::SpotlightLibraries {
            libraries: engine
                .libraries()?
                .libraries
                .into_iter()
                .filter_map(|library| {
                    let name = engine.picker_library_name(&library.id)?;
                    Some(SpotlightLibrary {
                        enabled: saved.device.spotlight_libraries.contains(&library.id),
                        shortcuts: saved.device.shortcuts_libraries.contains(&library.id),
                        id: library.id,
                        name,
                    })
                })
                .collect(),
        }),
        SystemAction::SpotlightOpen { id } => {
            let record = resolve(&snapshot, &id).ok_or(ErrorCode::NotFound)?;
            if !granted_libraries(&engine, &saved.device.spotlight_libraries)?.contains(&record.id.library) {
                return Err(ErrorCode::NotFound.into());
            }
            Ok(SystemActionResult::Text { text: id })
        }
        SystemAction::PickerLink { .. }
        | SystemAction::DropFiles { .. }
        | SystemAction::FixCitation { .. }
        | SystemAction::Recent { .. }
        | SystemAction::McpSetup { .. }
        | SystemAction::McpClients {}
        | SystemAction::AiStatus {}
        | SystemAction::AiAdditions { .. }
        | SystemAction::SpotlightPage { .. }
        | SystemAction::DoiQuery { .. }
        | SystemAction::Search { .. }
        | SystemAction::References { .. }
        | SystemAction::Cite { .. }
        | SystemAction::DocumentBibliography { .. }
        | SystemAction::Lookup { .. }
        | SystemAction::ShortcutVerifyCitations { .. } => Err(ErrorCode::Usage.into()),
    }
}

fn citation_message(language: Language, id: &str, text: String) -> SystemActionResult {
    let message = crate::catalogue::say(language, id, &[]);
    SystemActionResult::CitationReview {
        review: CitationReview {
            rows: Vec::new(),
            copy: citation_copy(language, text, 0),
            message: Some(message.clone()),
            report: message,
            library: None,
        },
    }
}

/// A copied selection stays local regardless of online lookup or Shortcuts settings.
fn check_copied_citation(
    engine: &Engine,
    language: Language,
    text: String,
    cancel: &Cancellation,
) -> Result<SystemActionResult, EngineError> {
    if text.trim().is_empty() {
        return Ok(citation_message(language, "verify-empty-clipboard", text));
    }
    let input = crate::VerifyRequest::local_selection(text);
    let result = engine.verify(&input, cancel)?.value;
    if result.citations.len() > 1 {
        return Ok(citation_message(language, "verify-select-one", input.text));
    }
    let mut review = result.picker_review(language, None, input.text);
    for row in &mut review.rows {
        row.fix.clear();
    }
    Ok(SystemActionResult::CitationReview { review })
}

fn verify_citations(
    engine: &Engine,
    language: Language,
    text: String,
    settings: &Path,
    cancel: &Cancellation,
) -> Result<SystemActionResult, EngineError> {
    if text.trim().is_empty() {
        return Ok(citation_message(language, "verify-empty-clipboard", text));
    }
    let engine = engine.clone().with_online_settings(settings.to_path_buf());
    let input = crate::VerifyRequest {
        text,
        online: engine.online_actions_enabled(),
        // A person asked to check this text, so titles are searched too.
        search: engine.online_actions_enabled(),
        related: None,
    };
    let result = engine.verify(&input, cancel)?;
    Ok(SystemActionResult::CitationReview {
        review: result
            .value
            .picker_review(language, engine.default_add_library(), input.text),
    })
}

/// What only the Mac's Shortcuts actions send. The app itself never does.
fn for_shortcuts(action: &SystemAction) -> bool {
    matches!(
        action,
        SystemAction::Search { .. }
            | SystemAction::References { .. }
            | SystemAction::Cite { .. }
            | SystemAction::DocumentBibliography { .. }
            | SystemAction::Lookup { .. }
            | SystemAction::ShortcutVerifyCitations { .. }
    )
}

/// Names no library, and says the same of a reference that is gone.
fn not_for_shortcuts() -> EngineError {
    EngineError::because(ErrorCode::NotFound, ErrorReason::ShortcutsPermission)
}

/// What a shortcut has to work with: of the libraries Settings chose, those the
/// person turned on for Shortcuts, opened apart from the app's own. A file opened
/// for one session is never part of it.
pub(crate) fn shortcuts_engine(
    host: &Engine,
    saved: &settings::Settings,
    cancel: &Cancellation,
) -> Result<Engine, EngineError> {
    let chosen = saved
        .chosen()
        .ok_or_else(|| EngineError::because(ErrorCode::NotFound, ErrorReason::NoLibraryChosen))?;
    let profile = saved.device.zotero_profile.as_deref();
    host.open_granted(chosen, &saved.device.shortcuts_libraries, profile, cancel)
}

fn shortcut(
    action: SystemAction,
    language: Language,
    host: &Engine,
    saved: &settings::Settings,
    settings: &Path,
    cancel: &Cancellation,
) -> Result<SystemActionResult, EngineError> {
    let allowed = shortcuts_engine(host, saved, cancel);
    if let SystemAction::Lookup { identifier } = action {
        let text = shortcut_lookup(allowed, identifier, host, saved, settings, cancel)?;
        return Ok(SystemActionResult::Text { text });
    }
    let engine = allowed?;
    let snapshot = engine.snapshot()?;
    let citation = match action {
        SystemAction::Search { query } => {
            let hits = engine.search(&search_request(query, SEARCH_LIMIT), cancel)?.hits;
            return Ok(SystemActionResult::References {
                references: hits
                    .iter()
                    .filter_map(|hit| hit.item.object.as_record())
                    .map(|record| reference(record, language))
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
                    .map(|record| reference(record, language))
                    .collect(),
            });
        }
        SystemAction::Cite {
            ids,
            format,
            bibliography,
        } => {
            let items = selection(&snapshot, &ids)?;
            render(&engine, items, format.as_deref(), bibliography, saved, cancel)?
        }
        SystemAction::DocumentBibliography { path, style } => {
            let output = format(style.as_deref(), true, saved)?;
            let document = local_path(path)?;
            let own = engine.own_bibliography_engine(&document, cancel)?;
            if !own.failed.is_empty() {
                return Err(EngineError::because(
                    ErrorCode::BadInput,
                    ErrorReason::DocumentCitations,
                ));
            }
            let exported = own.engine.as_ref().unwrap_or(&engine).export_document(
                &ExportRequest {
                    output_locale: saved.portable.citation_locale.clone(),
                    document,
                    output,
                    destination: None,
                },
                cancel,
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
        SystemAction::ShortcutVerifyCitations { text } => {
            return verify_citations(&engine, language, text, settings, cancel);
        }
        _ => return Err(ErrorCode::Usage.into()),
    };
    Ok(SystemActionResult::Citation { citation })
}

/// Without a library to look in, an identifier can still be looked up online:
/// only what the shortcut was given is sent.
fn shortcut_lookup(
    allowed: Result<Engine, EngineError>,
    identifier: String,
    host: &Engine,
    saved: &settings::Settings,
    settings: &Path,
    cancel: &Cancellation,
) -> Result<String, EngineError> {
    let id = identifier::parse_lookup(&identifier).ok_or_else(crate::online::input)?;
    let (engine, refused) = match allowed {
        Ok(engine) => {
            match identifier_matches(&engine, &id, cancel)?.as_slice() {
                [item] => return Ok(render(&engine, vec![item.clone()], None, true, saved, cancel)?.text),
                [] => {}
                _ => return Err(ErrorCode::BadInput.into()),
            }
            (engine, None)
        }
        Err(error)
            if matches!(
                error.reason,
                Some(ErrorReason::ShortcutsPermission | ErrorReason::NoLibraryChosen)
            ) =>
        {
            (host.without_libraries()?, Some(error))
        }
        Err(error) => return Err(error),
    };
    let engine = engine.with_online_settings(settings.to_path_buf());
    if let Some(error) = refused.filter(|_| !engine.online_actions_enabled()) {
        return Err(error);
    }
    Ok(crate::online::lookup(
        &engine,
        crate::online::LookupRequest {
            related: None,
            identifier,
            pdf: None,
            cff: None,
            style: None,
        },
        cancel,
    )?
    .data
    .found
    .ok_or_else(crate::online::not_found)?
    .citation)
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
            engine
                .add_verified_citation(path, library, &identifier, &cancel)
                .inspect_err(|error| {
                    if error.kind() == ibis_core::contract::write::WriteProblem::ZoteroAuthorization {
                        let _ = crate::write::ask_zotero();
                    }
                })?;
            mark_added(&mut review, &identifier, language);
            return Ok(SystemReferenceChanged {
                completed: true,
                review: Some(*review),
            });
        }
        SystemReferenceChange::ReviewAiAddition { decision } => {
            engine()?.review_ai_addition(path, decision, &cancel)?;
        }
        SystemReferenceChange::AuthorizeZoteroAdds {} => crate::write::authorize_zotero()?,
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
    if let Some(file) = file {
        return engine.open_file_id(&local_path(file)?, cancel).map(|_| ());
    }
    engine.open_chosen(saved.chosen(), saved.device.zotero_profile.as_deref(), cancel)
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
                .ok_or_else(not_for_shortcuts)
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
        let search = search_request(format!("{}:{}", id.kind, id.value), 2);
        Ok(engine
            .search(&search, cancel)?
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
    let selected = match id {
        Some(id) => outputs::find(id).ok_or(ErrorCode::BadInput)?,
        None if bibliography => {
            return Ok(OutputSpec::Csl {
                style: outputs::document_style(saved),
            });
        }
        None => return Ok(crate::format::documents(saved).output),
    };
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
            items: items.into_iter().map(CitationItem::new).collect(),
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

fn desktop_row(item: &ibis_core::contract::SnapshotObject, language: Language) -> Option<DesktopRow> {
    let row = crate::picker::row(item, language, Default::default())?;
    Some(DesktopRow {
        id: row.id.opaque_reference(),
        title: row.title,
        authors: row.authors,
        year: row.year,
        full_byline: row.full_byline,
        kind: row.kind,
        item_type: row.item_type,
    })
}

fn desktop_enabled(saved: &settings::Settings) -> bool {
    !saved.device.spotlight_libraries.is_empty() && saved.portable.search_library() && saved.portable.library.is_some()
}

fn granted_libraries(engine: &Engine, grants: &BTreeSet<LibraryId>) -> Result<BTreeSet<LibraryId>, EngineError> {
    Ok(engine
        .libraries()?
        .libraries
        .into_iter()
        .filter(|library| grants.contains(&library.id) && library.refresh_error.is_none())
        .map(|library| library.id)
        .collect())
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
            source: saved.chosen().cloned(),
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
            let libraries = granted_libraries(&engine, &scope.grants)?;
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
    let open = |engine: Engine, saved: &settings::Settings, _: &LibraryId| {
        open(&engine, saved, None, &Cancellation::default())?;
        Ok(engine)
    };
    change_grant(library, enabled, owner, engine, open, |device| {
        &mut device.spotlight_libraries
    })?;
    Ok(SpotlightChangeResult { enabled })
}

/// A choice of its own: neither permission turns the other on or off.
pub(crate) fn change_shortcuts(
    request: ShortcutsChangeRequest,
    owner: &settings::Owner,
    engine: impl FnOnce() -> Result<Engine, EngineError>,
) -> Result<ShortcutsChangeResult, EngineError> {
    let ShortcutsChangeRequest { library, enabled } = request;
    // Opened as a shortcut will, so one no shortcut could open is not turned on.
    let open = |engine: Engine, saved: &settings::Settings, library: &LibraryId| {
        let mut saved = saved.clone();
        saved.device.shortcuts_libraries = BTreeSet::from([library.clone()]);
        shortcuts_engine(&engine, &saved, &Cancellation::default()).map_err(|error| match error.reason {
            // Its advice is to turn this on.
            Some(ErrorReason::ShortcutsPermission) => ErrorCode::NotFound.into(),
            _ => error,
        })
    };
    change_grant(library, enabled, owner, engine, open, |device| {
        &mut device.shortcuts_libraries
    })?;
    Ok(ShortcutsChangeResult { enabled })
}

fn change_grant(
    library: LibraryId,
    enabled: bool,
    owner: &settings::Owner,
    engine: impl FnOnce() -> Result<Engine, EngineError>,
    open: impl FnOnce(Engine, &settings::Settings, &LibraryId) -> Result<Engine, EngineError>,
    grants: fn(&mut settings::Device) -> &mut BTreeSet<LibraryId>,
) -> Result<(), EngineError> {
    let loaded = owner.read();
    let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
    if enabled {
        let engine = open(engine()?, saved, &library)?;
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
    owner
        .change(|current| {
            if enabled {
                if current.portable.library != source
                    || current.device.zotero_profile != profile
                    || !current.portable.search_library()
                {
                    return Err(settings::SettingsError::Changed);
                }
                let grants = grants(&mut current.device);
                if grants.len() >= GRANTS && !grants.contains(&library) {
                    return Err(settings::SettingsError::Invalid("too many permitted libraries".into()));
                }
                grants.insert(library);
            } else {
                grants(&mut current.device).remove(&library);
            }
            Ok(())
        })
        .map_err(|error| error.code())?;
    Ok(())
}

pub(crate) mod destinations {
    //! Setup is a single explicit turn. Return localized controls bound to the
    //! observed host, and recheck the control before acting on it.
    use ibis_core::contract::system_actions::*;
    use ibis_core::contract::{EngineError, ErrorCode, Language};
    use std::path::{Path, PathBuf};

    use crate::settings::Owner;
    use crate::settings::declaration::{Row, RowId, WritingApp, integration_row};

    include!(concat!(env!("OUT_DIR"), "/destinations.rs"));
    pub use destinations_word::{WordReport, WordState, WordStatus};

    trait Destination: Sync {
        fn id(&self) -> &'static str;
        fn row(&self) -> Row;
        fn setup(&self, request: IntegrationRequest, settings: &Owner) -> Result<IntegrationResult, EngineError>;
    }

    pub(crate) fn rows() -> impl Iterator<Item = Row> {
        DESTINATIONS.iter().rev().map(|module| module.row())
    }

    pub(crate) fn integration(request: IntegrationRequest, settings: &Owner) -> Result<IntegrationResult, EngineError> {
        use IntegrationAction::*;
        let id = match request.action {
            WordStatus {} | SetUpWord {} | RemoveWord {} => "word",
            LibreOfficeStatus {} | AddToLibreOffice {} => "libreoffice",
            GoogleDocsStatus {} | TurnOnGoogleDocs {} | DisconnectGoogleDocs {} => "google-docs",
            ObsidianStatus {} | SetUpVault { .. } | RemoveVault { .. } | UpdateVault { .. } => "obsidian",
        };
        DESTINATIONS
            .iter()
            .find(|module| module.id() == id)
            .ok_or(ErrorCode::BadInput)?
            .setup(request, settings)
    }

    fn button(language: Language, label: &str, action: IntegrationAction) -> IntegrationButton {
        IntegrationButton {
            label: crate::catalogue::say(language, label, &[]),
            action,
            progress: None,
            before: None,
            open: None,
        }
    }

    /// Host profiles live under the OS configuration root, independently of
    /// IBIS_CONFIG_DIR. Test processes use the supplied, isolated user home.
    pub(crate) fn host_config() -> Option<PathBuf> {
        #[cfg(windows)]
        {
            if crate::settings::test_profile() {
                return absolute_env("APPDATA");
            }
            use winsafe::{SHGetKnownFolderPath, co};
            SHGetKnownFolderPath(&co::KNOWNFOLDERID::RoamingAppData, co::KF::DEFAULT, None)
                .ok()
                .map(PathBuf::from)
        }
        #[cfg(target_os = "macos")]
        {
            std::env::home_dir().map(|p| p.join("Library/Application Support"))
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            absolute_env("XDG_CONFIG_HOME").or_else(|| std::env::home_dir().map(|p| p.join(".config")))
        }
    }

    pub(crate) fn absolute_env(name: &str) -> Option<PathBuf> {
        std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
    }
}
pub(crate) use destinations::integration;
pub use destinations::{WordReport, WordState, WordStatus};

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
            MaintenanceKind::Installation => "installation",
            MaintenanceKind::Word => "word",
            MaintenanceKind::LibreOffice => "libreoffice",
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
        let verb = if matches!(step.kind, MaintenanceKind::Cache) {
            "remove"
        } else {
            verb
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
    let system = if steps.iter().any(|step| step.kind == MaintenanceKind::Installation) {
        "user"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    };
    let (title, mut message, confirm) = match (action, applied) {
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
    if action == MaintenanceAction::Uninstall {
        message.push_str("\n\n");
        message.push_str(&say(None, "maintenance-remove-kept", &[]));
    }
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
    fn dropped_files_have_one_use_in_every_place() {
        use DropPlace::*;
        let folder = tempfile::tempdir().unwrap();
        // A folder of PDFs stays a folder, whatever its name ends in.
        let folder = folder.path().join("Papers.pdf");
        fs::create_dir(&folder).unwrap();
        let folder = folder.to_string_lossy().into_owned();
        let one = |path: &str| path.to_owned();
        let drop = |place, paths: &[&str]| dropped(Language::English, place, paths.iter().copied().map(one).collect());
        for name in ["Draft.txt", "Study.markdown"]
            .into_iter()
            .filter(|name| crate::abilities::file_checks().any(|ability| ability.accepts_file(Path::new(name))))
        {
            assert_eq!(drop(Window, &[name]), DroppedFiles::OpenDocument { path: one(name) });
        }
        for place in [Picker, Window, Library] {
            for name in ["Notes.QMD", "model.py", "model.rs"] {
                assert_eq!(drop(place, &[name]), DroppedFiles::OpenDocument { path: one(name) });
            }
            for refused in [&["A.docx", "B.docx"][..], &["photo.png"], &[]] {
                assert!(
                    matches!(drop(place, refused), DroppedFiles::Refused { .. }),
                    "{place:?} {refused:?}"
                );
            }
        }
        for place in [Picker, Window] {
            assert_eq!(
                drop(place, &["Book.PDF"]),
                DroppedFiles::LookUpPdf { path: one("Book.PDF") }
            );
        }
        for library in ["refs.biblatex", "refs.csv", folder.as_str()] {
            assert_eq!(
                drop(Picker, &[library]),
                DroppedFiles::OpenLibrary { path: one(library) }
            );
            assert!(matches!(drop(Window, &[library]), DroppedFiles::Refused { .. }));
        }
        for files in [
            &["refs.bib", "Book.pdf"][..],
            &["A.docx", "refs.bib"],
            &["Notes.txt"],
            &[&folder],
        ] {
            assert_eq!(
                drop(Library, files),
                DroppedFiles::Import {
                    paths: files.iter().copied().map(one).collect()
                }
            );
            let window = drop(Window, &files[..1]);
            if files[0] == "A.docx"
                || crate::abilities::file_checks().any(|ability| ability.accepts_file(Path::new(files[0])))
            {
                assert_eq!(window, DroppedFiles::OpenDocument { path: one(files[0]) });
            } else {
                assert!(matches!(window, DroppedFiles::Refused { .. }));
            }
        }
    }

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
            let directory = ibis_sources::real_path(root.path()).unwrap();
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

        fn listed(&self) -> SpotlightLibrary {
            let Ok(SystemActionResult::SpotlightLibraries { libraries }) =
                self.call(SystemAction::SpotlightLibraries {})
            else {
                panic!("expected libraries")
            };
            let [library] = <[_; 1]>::try_from(libraries).unwrap_or_else(|_| panic!("one library"));
            library
        }

        /// Lets Shortcuts use the library, or stops them.
        fn shortcuts(&self) -> impl Fn(bool) + '_ {
            let library = self.listed();
            assert!(!library.shortcuts);
            move |enabled| {
                let library = library.id.clone();
                let request = ShortcutsChangeRequest { library, enabled };
                let changed = change_shortcuts(request, &self.settings, test_engine).unwrap();
                assert_eq!(changed.enabled, enabled);
            }
        }

        fn grant(&self) -> impl Fn(bool) -> SpotlightChangeResult + '_ {
            let library = self.listed();
            assert!(!library.enabled);
            let id = library.id;
            move |enabled| {
                change_spotlight(
                    SpotlightChangeRequest {
                        library: id.clone(),
                        enabled,
                    },
                    &self.settings,
                    test_engine,
                )
                .unwrap()
            }
        }

        fn check_copied(&self, text: &str) -> CitationReview {
            let Ok(SystemActionResult::CitationReview { review }) =
                self.call(SystemAction::CheckCopiedCitation { text: text.into() })
            else {
                panic!("expected a review")
            };
            review
        }

        fn assert_copied_match(&self, text: &str, shown: &str) {
            let review = self.check_copied(text);
            assert_eq!(review.rows.len(), 1, "{}", review.report);
            assert_eq!(review.rows[0].citation, shown);
            assert!(
                matches!(review.rows[0].status, CitationReviewStatus::InLibrary),
                "{}",
                review.report
            );
        }

        fn call(&self, action: SystemAction) -> Result<SystemActionResult, EngineError> {
            self.call_with(None, action)
        }

        fn call_with(&self, file: Option<&Path>, action: SystemAction) -> Result<SystemActionResult, EngineError> {
            let request = SystemActionRequest {
                action,
                language: Language::English,
                file: file.map(|file| file.to_str().unwrap().to_owned()),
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
    fn a_copied_reference_can_wrap_across_lines_but_a_list_stays_separate() {
        let fixture = Library::new(REFERENCES);
        for text in [
            "Vale, A. (2026). Invented\nLanterns. doi:10.98765/invented",
            "Vale, A. (2026). Invented\r\nLanterns.",
        ] {
            fixture.assert_copied_match(text, &text.lines().collect::<Vec<_>>().join(" "));
        }
        for text in [
            "Vale, A. (2026). Invented Lanterns.\nFen, M. (2025). Invented Bridges.",
            "Vale, A. (2026). Invented Lanterns.\n(Fen, 2025)",
            "Vale, A. (2026). Invented Lanterns. doi:10.98765/invented\n10.98765/another",
        ] {
            let list = fixture.check_copied(text);
            assert!(
                list.rows.is_empty() && list.report.contains("Copy just one citation"),
                "{}",
                list.report
            );
        }
    }

    #[test]
    fn a_copied_citation_keeps_wrapped_names_years_and_organisation_titles() {
        let fixture = Library::new(
            r#"
@book{pair, title={Invented Bridges}, author={Vale, Ada and Fen, Mira}, year={2026}}
@book{group, title={Invented Lanterns}, author={{OpenAI}}, year={2026}}
"#,
        );
        for (text, shown) in [
            ("(Vale,\n2026)", "Vale, 2026"),
            ("Vale and\nFen (2026)", "Vale and Fen (2026)"),
            (
                "OpenAI (2026). Invented\nLanterns.",
                "OpenAI (2026). Invented Lanterns.",
            ),
        ] {
            fixture.assert_copied_match(text, shown);
        }
    }

    #[test]
    fn a_copied_reference_keeps_an_identifier_on_its_own_line() {
        let fixture = Library::new(REFERENCES);
        for text in [
            "Vale, A. (2026). Invented Lanterns.\ndoi:10.98765/invented",
            "Fen, M. (2025). Invented Bridges.\nISBN: 9780306406157",
        ] {
            fixture.assert_copied_match(text, &text.replace('\n', " "));
        }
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
        fixture.shortcuts()(true);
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
        let named = "---\nbibliography: chapter.bib\n---\nA citation [@lantern].\n";
        fs::write(&document, named).unwrap();
        assert_eq!(export().err().unwrap().reason, Some(ErrorReason::DocumentCitations));
        let own = "@book{lantern, title={The chapter's own lantern}, year={2020}}";
        fs::write(document.with_file_name("chapter.bib"), own).unwrap();
        // A file a document names is no way round the permission.
        assert_eq!(export().err().unwrap().reason, Some(ErrorReason::ShortcutsPermission));
        fs::write(&document, named.replace("chapter.bib", "invented.bib")).unwrap();
        let Ok(SystemActionResult::Citation { citation }) = export() else {
            panic!("expected the bibliography the document names")
        };
        assert!(citation.text.to_lowercase().contains("invented lanterns"));
        fs::write(document.clone(), "A missing reference [@missing].\n").unwrap();
        assert_eq!(export().err().unwrap().reason, Some(ErrorReason::DocumentCitations));
    }

    #[test]
    fn shortcuts_find_and_cite_references_only_while_their_library_is_granted() {
        let fixture = Library::new(REFERENCES);
        let other = fixture.library.with_file_name("other.bib");
        fs::write(&other, "@book{secret, title={Invented Secrets}, year={2026}}").unwrap();
        // The file a person opened in the app for this session changes nothing here.
        let ids = |file: Option<&Path>, action| match fixture.call_with(file, action) {
            Ok(SystemActionResult::References { references }) => {
                Ok(references.into_iter().map(|reference| reference.id).collect::<Vec<_>>())
            }
            Err(error) => Err(error.reason),
            _ => panic!("expected references"),
        };
        let search = |file: Option<&Path>, query: &str| ids(file, SystemAction::Search { query: query.into() });
        let saved = |file: Option<&Path>, id: &str| ids(file, SystemAction::References { ids: vec![id.into()] });
        let cite = |file: Option<&Path>, id: &str| {
            let action = SystemAction::Cite {
                ids: vec![id.into()],
                format: Some("pandoc".into()),
                bibliography: false,
            };
            match fixture.call_with(file, action) {
                Ok(SystemActionResult::Citation { citation }) => Ok(citation.text),
                Err(error) => Err(error.reason),
                _ => panic!("expected a citation"),
            }
        };
        let id = {
            let engine = test_engine().unwrap();
            engine.open_file_id(&fixture.library, &Cancellation::default()).unwrap();
            let snapshot = engine.snapshot().unwrap();
            let records = snapshot.objects().iter().filter_map(|item| item.object.as_record());
            let mut lanterns = records.filter(|record| record.summary().title.as_deref() == Some("Invented Lanterns"));
            lanterns.next().unwrap().id.opaque_reference()
        };
        let files = [None, Some(fixture.library.as_path()), Some(other.as_path())];
        let refused = Some(ErrorReason::ShortcutsPermission);
        let hidden = || {
            for file in files {
                for query in ["lanterns", "", id.as_str()] {
                    assert_eq!(search(file, query), Err(refused));
                }
                assert_eq!(saved(file, &id), Err(refused));
                assert_eq!(cite(file, &id), Err(refused));
            }
        };
        hidden();
        let grant = fixture.shortcuts();
        for _ in 0..2 {
            grant(true);
            for file in files {
                assert_eq!(search(file, "lanterns"), Ok(vec![id.clone()]));
                assert_eq!(search(file, "secrets"), Ok(Vec::new()));
                assert_eq!(saved(file, &id), Ok(vec![id.clone()]));
                assert_eq!(cite(file, "id:missing"), Err(refused));
                assert_eq!(cite(file, &id).as_deref(), Ok("[@lantern]"));
            }
            grant(false);
            hidden();
        }
    }

    #[test]
    fn an_engine_for_shortcuts_has_nothing_of_a_library_that_is_off() {
        let fixture = Library::new(REFERENCES);
        let other = fixture.library.with_file_name("other.bib");
        fs::write(&other, "@book{secret, title={Invented Secrets}, year={2026}}").unwrap();
        let cancel = Cancellation::default();
        let whole = test_engine().unwrap();
        let on = whole.open_file_id(&fixture.library, &cancel).unwrap();
        let off = whole.open_file_id(&other, &cancel).unwrap();
        let bib = |path: &Path| settings::LibrarySetting::Bibtex(path.to_owned());
        let granted = BTreeSet::from([on.clone()]);
        let engine = whole
            .open_granted(&bib(&fixture.library), &granted, None, &cancel)
            .unwrap();
        let listed = engine.libraries().unwrap().libraries;
        let open: Vec<_> = listed.into_iter().map(|open| open.id).collect();
        assert_eq!(open, std::slice::from_ref(&on));
        let snapshot = engine.snapshot().unwrap();
        assert!(snapshot.objects().iter().all(|item| item.object.id().library == on));
        let opaque = |library: &LibraryId| {
            let whole = whole.snapshot().unwrap();
            let mut items = whole.objects().iter().map(|item| item.object.id().clone());
            items.find(|item| item.library == *library).unwrap().opaque_reference()
        };
        assert!(selection(&snapshot, &[opaque(&on)]).is_ok());
        let refused = Some(ErrorReason::ShortcutsPermission);
        assert_eq!(
            selection(&snapshot, &[opaque(&on), opaque(&off)]).err().unwrap().reason,
            refused
        );
        // It can't be opened later either, and the engine the app uses still has both.
        assert_eq!(engine.open_file_id(&other, &cancel).err().unwrap().reason, refused);
        assert!(!engine.is_same(&whole));
        assert_eq!(whole.libraries().unwrap().libraries.len(), 2);

        let check = |engine: &Engine| {
            let text = "See [@lantern] and [@secret].".to_owned();
            let Ok(SystemActionResult::CitationReview { review }) =
                verify_citations(engine, Language::English, text, fixture.settings.path(), &cancel)
            else {
                panic!("expected a review")
            };
            let held = |row: &CitationReviewRow| matches!(row.status, CitationReviewStatus::InLibrary);
            assert!(engine.is_same(&whole) || !review.report.contains("Invented Secrets"));
            review.rows.iter().map(held).collect::<Vec<_>>()
        };
        assert_eq!(check(&whole), [true, true]);
        assert_eq!(check(&engine), [true, false]);

        // One that is off is refused by its name, before it is read or even found.
        let open = |path: &Path, granted: &BTreeSet<_>| {
            let engine = test_engine().unwrap();
            let opened = engine.open_granted(&bib(path), granted, None, &cancel);
            opened.err().unwrap().reason
        };
        assert_eq!(open(&fixture.library, &BTreeSet::new()), refused);
        fs::remove_file(&other).unwrap();
        assert_eq!(open(&other, &granted), refused);
        assert_eq!(open(&other, &BTreeSet::from([off])), Some(ErrorReason::MissingFile));
        let shared = settings::LibrarySetting::SharedBib("https://example.org/off.bib".parse().unwrap());
        let opened = whole.open_granted(&shared, &granted, None, &cancel);
        assert_eq!(opened.err().unwrap().reason, refused);
    }

    #[test]
    fn shortcuts_are_not_let_in_to_a_zotero_profile_without_an_account() {
        use crate::service::sources::tests::{invented_profiles, sign_in};
        let fixture = Library::new(REFERENCES);
        let home = crate::test_support::scratch().unwrap();
        let new = invented_profiles(home.path(), 0);
        let libraries = vec![ibis_core::zotero::Library::User];
        let chosen = settings::LibrarySetting::Zotero(settings::ZoteroLibraries::new(libraries).unwrap());
        let changed = fixture.settings.change(|saved| {
            saved.portable.library = Some(chosen);
            saved.device.zotero_profile = Some("Invented library".into());
            Ok::<_, settings::SettingsError>(())
        });
        assert!(changed.is_ok());
        let turn_on = || {
            let engine = new().unwrap();
            let loaded = fixture.settings.read();
            open(&engine, loaded.cites().ok().unwrap(), None, &Cancellation::default()).unwrap();
            let library = engine.libraries().unwrap().libraries[0].id.clone();
            let request = ShortcutsChangeRequest { library, enabled: true };
            let changed = change_shortcuts(request, &fixture.settings, &new);
            let granted = fixture
                .settings
                .read()
                .cites()
                .ok()
                .unwrap()
                .device
                .shortcuts_libraries
                .len();
            (
                changed.map(|changed| changed.enabled).map_err(|error| error.code),
                granted,
            )
        };
        assert_eq!(turn_on(), (Err(ErrorCode::NotFound), 0));
        sign_in(home.path(), "library", 4242);
        assert_eq!(turn_on(), (Ok(true), 1));
    }

    #[test]
    fn letting_the_system_search_titles_never_lets_a_shortcut_in() {
        let fixture = Library::new(REFERENCES);
        let document = fixture.library.with_extension("md");
        fs::write(&document, "A citation [@lantern].\n").unwrap();
        let shown = || {
            let query = "lanterns".into();
            let Ok(SystemActionResult::DesktopResults { rows }) = fixture.call(SystemAction::DesktopSearch { query })
            else {
                panic!("expected desktop results")
            };
            let page = SystemAction::SpotlightPage {
                offset: 0,
                revision: None,
            };
            let Ok(SystemActionResult::SpotlightPage { page }) = fixture.call(page) else {
                panic!("expected an index page")
            };
            assert_eq!(rows.is_empty(), page.entries.is_empty());
            rows.into_iter().next().map(|row| row.id)
        };
        let search = || {
            fixture.call(SystemAction::Search {
                query: "lanterns".into(),
            })
        };

        let (spotlight, shortcuts) = (fixture.grant(), fixture.shortcuts());
        spotlight(true);
        let id = shown().unwrap();
        let listed = fixture.listed();
        assert!(listed.enabled && !listed.shortcuts);
        // Settings saved when Spotlight had the only switch say no more than that.
        let saved = fs::read_to_string(fixture.settings.path()).unwrap();
        assert!(saved.contains("spotlight_libraries") && !saved.contains("shortcuts_libraries"));
        for action in [
            SystemAction::Search {
                query: "lanterns".into(),
            },
            SystemAction::References { ids: vec![id.clone()] },
            SystemAction::Cite {
                ids: vec![id],
                format: Some("pandoc".into()),
                bibliography: false,
            },
            SystemAction::DocumentBibliography {
                path: document.to_str().unwrap().into(),
                style: None,
            },
            SystemAction::Lookup {
                identifier: "10.98765/invented".into(),
            },
            SystemAction::ShortcutVerifyCitations {
                text: "Read [@lantern].".into(),
            },
        ] {
            assert!(for_shortcuts(&action));
            let refused = fixture.call(action).err().unwrap();
            assert_eq!(refused.reason, Some(ErrorReason::ShortcutsPermission));
        }

        shortcuts(true);
        assert!(search().is_ok());
        spotlight(false);
        assert!(search().is_ok());
        assert_eq!(shown(), None);
        let listed = fixture.listed();
        assert!(!listed.enabled && listed.shortcuts);
        spotlight(true);
        shortcuts(false);
        assert!(shown().is_some());
        assert!(search().is_err());
    }

    #[test]
    fn shortcuts_check_and_look_up_only_while_the_library_is_granted() {
        let fixture = Library::new(REFERENCES);
        let document = fixture.library.with_extension("md");
        fs::write(&document, "A citation [@lantern].\n").unwrap();
        let path = document.to_str().unwrap();
        let actions = || {
            [
                SystemAction::ShortcutVerifyCitations {
                    text: "Read [@lantern].".into(),
                },
                SystemAction::DocumentBibliography {
                    path: path.into(),
                    style: None,
                },
                SystemAction::Lookup {
                    identifier: "10.98765/invented".into(),
                },
            ]
        };
        let refused = |reason| {
            for action in actions() {
                assert_eq!(fixture.call(action).err().unwrap().reason, Some(reason));
            }
        };
        refused(ErrorReason::ShortcutsPermission);
        let grant = fixture.shortcuts();
        grant(true);
        for action in actions() {
            assert!(fixture.call(action).is_ok());
        }
        grant(false);
        refused(ErrorReason::ShortcutsPermission);
        // The app's own check needs no permission for Shortcuts.
        let own = SystemAction::VerifyCitations {
            text: "Read [@lantern].".into(),
        };
        let Ok(SystemActionResult::CitationReview { review }) = fixture.call(own) else {
            panic!("expected a review")
        };
        assert!(matches!(review.rows[0].status, CitationReviewStatus::InLibrary));
        fixture
            .settings
            .change(|saved| {
                saved.portable.library = None;
                Ok::<_, settings::SettingsError>(())
            })
            .unwrap();
        refused(ErrorReason::NoLibraryChosen);
    }

    #[test]
    fn identifier_lookup_prefers_local_matches_and_respects_the_online_switch() {
        let fixture = Library::new(REFERENCES);
        fixture.shortcuts()(true);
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
    fn desktop_search_and_activation_follow_the_current_grant_and_library() {
        let fixture = Library::new("@book{reef,title={Amber Reef},author={Vale, Ada},year={2026}}");
        let search = |query: &str| {
            let Ok(SystemActionResult::DesktopResults { rows }) =
                fixture.call(SystemAction::DesktopSearch { query: query.into() })
            else {
                panic!("expected desktop results")
            };
            rows
        };
        assert!(search("Amber").is_empty());
        let grant = fixture.grant();
        grant(true);
        assert!(search(" A ").is_empty());
        let hits = search("Amber");
        let [hit] = hits.as_slice() else {
            panic!("expected one hit")
        };
        assert_eq!(hit.title, "Amber Reef");
        let open = || fixture.call(SystemAction::SpotlightOpen { id: hit.id.clone() });
        assert!(matches!(open(), Ok(SystemActionResult::Text { text }) if text == hit.id));
        let picker = test_engine().unwrap();
        let cancel = Cancellation::default();
        picker.open_file_id(&fixture.library, &cancel).unwrap();
        let result =
            crate::picker::search(&picker, &hit.id, &[], Language::English, Default::default(), &cancel).unwrap();
        let row = &result.sections[0].rows[0];
        assert_eq!(row.id.opaque_reference(), hit.id);
        assert_eq!(row.title, hit.title);
        grant(false);
        assert!(search("Amber").is_empty());
        assert_eq!(open().err().unwrap().code, ErrorCode::NotFound);
        grant(true);
        fs::write(&fixture.library, "@book{other,title={Amber Reef}}").unwrap();
        assert_ne!(search("Amber")[0].id, hit.id);
        assert_eq!(open().err().unwrap().code, ErrorCode::NotFound);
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
        let grant = fixture.grant();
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

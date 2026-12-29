//! The engine function behind each row of the method table:
//! written by hand, routed by the table.
use super::{
    Cancellation, CheckRequest, CheckResult, CluesRequest, CluesResult, DispatchResult, Engine, EntryResult,
    ExportBibRequest, ExportBibResult, FieldsRequest, FieldsResult, FindInResult, FormatRequest, FormatResult,
    HighlightsResult, LibrariesResult, OutlineResult, PageImageResult, PagesRequest, PagesResult, PlacementRequest,
    PlacementResult, ProjectResult, QuoteResult, ReadResult, ReadingWeekResult, ReferenceSetRequest,
    ReferenceSetResult, Reply, SearchResult, ShareResult, Shown, StylesResult, TypedRequest, TypedResult, UploadResult,
    ZoteroLinkResult, error, health, plain_title, plan_placement,
};
use crate::Method;
use crate::outputs::OutputsResult;
use crate::request::*;
use ibis_core::contract::{CitationRequest, CitationResult, EngineError, ErrorCode, ExitCode};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) type Answer<T> = Result<DispatchResult<T>, EngineError>;
type Checked<T> = Answer<health::Checked<T>>;

pub(crate) fn libraries(engine: &Engine, request: LibrariesRequest, cancel: &Cancellation) -> Checked<LibrariesResult> {
    let mut web = None;
    let mut key_saved = None;
    let (profiles, groups) = match request {
        LibrariesRequest::List {} => (None, None),
        LibrariesRequest::OpenZotero {
            libraries,
            profile,
            reload,
        } => {
            engine.read_zotero(reload, libraries.as_deref(), profile.as_deref(), cancel)?;
            (None, None)
        }
        LibrariesRequest::ZoteroProfiles {} => (Some(engine.zotero_profiles().unwrap_or_default()), None),
        LibrariesRequest::ZoteroGroups {} => (None, Some(engine.zotero_groups()?)),
        LibrariesRequest::OpenFile { path } => {
            engine.open_file(&path, cancel)?;
            (None, None)
        }
        LibrariesRequest::OpenSource { name, library } => {
            engine.open_source(&name, library.as_deref(), cancel)?;
            (None, None)
        }
        LibrariesRequest::Reload { library } => {
            engine.reload_requested(library.as_ref(), cancel)?;
            (None, None)
        }
        LibrariesRequest::OpenZoteroWeb { libraries, reload } => {
            engine.open_zotero_web(libraries.as_deref(), reload, cancel)?;
            (None, None)
        }
        LibrariesRequest::ZoteroWebKey { key } => {
            web = Some(engine.save_zotero_web_key(&key, cancel)?);
            key_saved = Some(true);
            (None, None)
        }
        LibrariesRequest::ZoteroWebAccount {} => {
            key_saved = Some(engine.zotero_web_key_saved()?);
            if key_saved == Some(true) {
                web = Some(engine.zotero_web_account(cancel)?);
            }
            (None, None)
        }
        LibrariesRequest::ForgetZoteroWeb { libraries, key } => {
            engine.forget_zotero_web(&libraries, key)?;
            key_saved = Some(engine.zotero_web_key_saved()?);
            (None, None)
        }
    };
    let mut listed = engine.libraries_checked()?;
    listed.value.zotero_installed = profiles.is_some().then(ibis_sources::zotero_source::installed);
    listed.value.zotero_profiles = profiles;
    listed.value.zotero_groups = groups;
    listed.value.zotero_web = web;
    listed.value.zotero_web_key_saved = key_saved;
    cancel.check()?;
    // Listing what is wrong with each library is this answer's own work.
    let exit_code = ExitCode::from_check(listed.source_health.is_ok());
    checked(listed, exit_code)
}

pub(crate) fn search(engine: &Engine, request: SearchRequest, cancel: &Cancellation) -> Answer<SearchResult> {
    search_result(engine.search(&request, cancel)?)
}

pub(super) fn search_result(result: SearchResult) -> Answer<SearchResult> {
    let stale = result.source_health.is_stale();
    DispatchResult {
        // What nobody finds may be in an entry that could not be read.
        source_findings: stale || (result.hits.is_empty() && !result.source_health.is_ok()),
        data: result,
        exit_code: ExitCode::from_check(!stale),
        text: None,
    }
    .bounded()
}

pub(crate) fn show(engine: &Engine, request: ShowRequest, _: &Cancellation) -> Checked<Shown> {
    let found = engine.show_checked(&request)?;
    let shown = health::Checked {
        source_health: found.source_health,
        value: Shown {
            title: plain_title(&found.value),
            item: found.value,
        },
    };
    checked(shown, ExitCode::Ok)
}

pub(crate) fn zotero_link(
    engine: &Engine,
    request: ZoteroLinkRequest,
    cancel: &Cancellation,
) -> Checked<ZoteroLinkResult> {
    checked(engine.zotero_link(&request, cancel)?, ExitCode::Ok)
}

pub(crate) fn cite(engine: &Engine, request: CitationRequest, cancel: &Cancellation) -> Checked<CitationResult> {
    let checked = engine.prepare_citation(&request, cancel)?.into_checked();
    DispatchResult::citation(checked, request.items.len(), &request.output)
}

pub(crate) fn records(engine: &Engine, request: RecordsRequest, cancel: &Cancellation) -> Checked<CitationResult> {
    let count = request.items.as_ref().map_or(request.records.len(), Vec::len);
    // No library is read, so no library's health bears on it.
    DispatchResult::citation(
        health::Checked {
            value: engine.cite_records(&request, cancel)?,
            source_health: health::SourceHealth::of(std::iter::empty()),
        },
        count,
        &request.output,
    )
}

pub(crate) fn project(engine: &Engine, request: ProjectRequest, cancel: &Cancellation) -> Checked<ProjectResult> {
    let result = engine.project(&request, cancel)?;
    let exit_code = ExitCode::from_check(result.value.settled());
    checked(result, exit_code)
}

pub(crate) fn bib(
    engine: &Engine,
    request: BibRequest,
    cancel: &Cancellation,
) -> Answer<crate::write::bibtools::BibResult> {
    use crate::write::bibtools::BibResult;
    let data = engine.bib(&request, cancel)?;
    let exit_code = match &data {
        BibResult::Checked { findings } if !findings.is_empty() => ExitCode::Findings,
        BibResult::Preview(change) | BibResult::Applied(change) if !change.missing.is_empty() => ExitCode::Findings,
        BibResult::Refused { .. } => ExitCode::Findings,
        _ => ExitCode::Ok,
    };
    Ok(DispatchResult {
        data,
        exit_code,
        text: None,
        source_findings: false,
    })
}

pub(crate) fn check(engine: &Engine, request: CheckRequest, cancel: &Cancellation) -> Checked<CheckResult> {
    let result = engine.check_document(&request, cancel)?;
    let exit_code = ExitCode::from_check(result.value.settled());
    checked(result, exit_code)
}

pub(crate) fn format(engine: &Engine, request: FormatRequest, cancel: &Cancellation) -> Answer<FormatResult> {
    let data = engine.format_document(&request, cancel)?;
    Ok(DispatchResult {
        exit_code: match &data {
            FormatResult::Written(_) => ExitCode::Ok,
            FormatResult::Refused(_) => ExitCode::Findings,
        },
        text: Some(data.summary(ibis_core::contract::Language::English)),
        source_findings: false,
        data,
    })
}

pub(crate) fn correct_pages(engine: &Engine, request: PagesRequest, cancel: &Cancellation) -> Checked<PagesResult> {
    let result = engine.correct_pages(&request, cancel)?;
    let exit_code = match &result.value {
        PagesResult::Review(review) => {
            ExitCode::from_check(review.corrections.is_empty() && review.unresolved.is_empty())
        }
        PagesResult::Written(_) => ExitCode::Ok,
        PagesResult::Refused(_) => ExitCode::Findings,
    };
    let text = result.value.summary(crate::catalogue::language());
    Ok(DispatchResult {
        text: Some(text),
        ..checked(result, exit_code)?
    })
}

pub(crate) fn reference_set(
    engine: &Engine,
    request: ReferenceSetRequest,
    cancel: &Cancellation,
) -> Answer<ReferenceSetResult> {
    let data = engine.edit_reference_set(&request, cancel)?;
    let (id, key, exit_code) = match &data {
        ReferenceSetResult::ZoteroCollection { report } => {
            let language = crate::catalogue::language();
            let mut text = report.summary(language);
            if let Some(token) = &report.confirm {
                text.push_str(&format!("\n--confirm {}", token.as_str()));
            }
            if let Some(token) = report.undo() {
                text.push_str(&format!("\n--undo {}", token.as_str()));
            }
            return Ok(DispatchResult {
                text: Some(text),
                exit_code: ExitCode::from_check(!report.has_findings()),
                source_findings: false,
                data,
            });
        }
        ReferenceSetResult::ZoteroCollectionUndone {} => {
            return Ok(DispatchResult {
                text: crate::catalogue::text("collection-undone", None, &[]),
                exit_code: ExitCode::from_check(true),
                source_findings: false,
                data,
            });
        }
        ReferenceSetResult::Reviewed { review } => {
            let mut text = review.message(crate::catalogue::language());
            if let Some(token) = &review.confirm {
                text.push_str(&format!("\n--confirm {}", token.as_str()));
            }
            return Ok(DispatchResult {
                text: Some(text),
                exit_code: ExitCode::from_check(review.confirm.is_none()),
                source_findings: false,
                data,
            });
        }
        ReferenceSetResult::Unavailable {} => {
            return Ok(DispatchResult {
                text: crate::catalogue::text("revision-unavailable-now", None, &[]),
                exit_code: ExitCode::Findings,
                source_findings: false,
                data,
            });
        }
        ReferenceSetResult::Saved { keys } => ("cli-set-saved", keys.join(", "), ExitCode::Ok),
        ReferenceSetResult::Forgotten { key } => ("cli-set-forgotten", key.clone(), ExitCode::Ok),
        ReferenceSetResult::KeyChanged { key } => ("cli-set-key-changed", key.clone(), ExitCode::Findings),
    };
    Ok(DispatchResult {
        text: crate::catalogue::text(id, None, &[("key", &key)]),
        data,
        exit_code,
        source_findings: false,
    })
}

pub(crate) fn entry(engine: &Engine, request: EntryRequest, cancel: &Cancellation) -> Checked<EntryResult> {
    let result = engine.entry_checked(&request, cancel)?;
    let exit_code = match result.value {
        EntryResult::Entry { .. } => ExitCode::Ok,
        EntryResult::Refused { .. } => ExitCode::Findings,
    };
    checked(result, exit_code)
}

pub(crate) fn outline(engine: &Engine, request: OutlineRequest, cancel: &Cancellation) -> Checked<OutlineResult> {
    checked(engine.outline(&request, cancel)?, ExitCode::Ok)
}

pub(crate) fn reading_week(engine: &Engine, _: OutputsRequest, cancel: &Cancellation) -> Checked<ReadingWeekResult> {
    // A daemon may still have the papers it opened for an earlier command.
    // Check Zotero's revision even when the reference list itself is unchanged.
    if engine.state()?.libraries.values().any(|info| info.zotero.is_some()) {
        let prepared = engine.prepare_zotero_reload(false, None, None, cancel)?;
        engine.accept_zotero_reload(prepared)?;
    }
    checked(engine.reading_week(cancel)?, ExitCode::Ok)
}

pub(crate) fn highlights(
    engine: &Engine,
    request: HighlightsRequest,
    cancel: &Cancellation,
) -> Checked<HighlightsResult> {
    checked(engine.highlights(&request, cancel)?, ExitCode::Ok)
}

pub(crate) fn read(engine: &Engine, request: ReadRequest, cancel: &Cancellation) -> Checked<ReadResult> {
    checked(engine.read_attachment(&request, cancel)?, ExitCode::Ok)
}

pub(crate) fn find_in(engine: &Engine, request: FindInRequest, cancel: &Cancellation) -> Checked<FindInResult> {
    checked(engine.find_in(&request, cancel)?, ExitCode::Ok)
}

pub(crate) fn quote(engine: &Engine, request: QuoteRequest, cancel: &Cancellation) -> Checked<QuoteResult> {
    let mut result = checked(engine.quote(&request, cancel)?, ExitCode::Ok)?;
    result.text = Some(
        result
            .data
            .value
            .text
            .clone()
            .unwrap_or_else(|| format!("“{}”", result.data.value.quote)),
    );
    Ok(result)
}

pub(crate) fn page_image(
    engine: &Engine,
    request: PageImageRequest,
    cancel: &Cancellation,
) -> Checked<PageImageResult> {
    checked(engine.page_image(&request, cancel)?, ExitCode::Ok)
}

pub(crate) fn share(engine: &Engine, request: ShareRequest, cancel: &Cancellation) -> Checked<ShareResult> {
    let result = engine.share(&request, cancel)?;
    // A reference left out of a file it was asked for is a finding.
    let exit_code = ExitCode::from_check(result.value.complete());
    checked(result, exit_code)
}

pub(crate) fn upload(engine: &Engine, request: UploadRequest, cancel: &Cancellation) -> Checked<UploadResult> {
    let result = engine.upload(&request, cancel)?;
    let exit_code = ExitCode::from_check(result.value.ready);
    checked(result, exit_code)
}

pub(crate) fn export_bib(
    engine: &Engine,
    request: ExportBibRequest,
    cancel: &Cancellation,
) -> Checked<ExportBibResult> {
    let result = engine.export_bib(&request, cancel)?;
    let exit_code = ExitCode::from_check(result.value.complete());
    checked(result, exit_code)
}

pub(crate) fn placement(_: &Engine, request: PlacementRequest, cancel: &Cancellation) -> Answer<PlacementResult> {
    catalogue(plan_placement(request), cancel)
}

pub(crate) fn fields(engine: &Engine, request: FieldsRequest, cancel: &Cancellation) -> Answer<FieldsResult> {
    let result = engine.document_fields(&request, cancel)?;
    let exit_code = match result {
        FieldsResult::Refreshed(_) => ExitCode::Ok,
        FieldsResult::Refused(_) => ExitCode::Findings,
    };
    DispatchResult {
        data: result,
        exit_code,
        text: None,
        source_findings: false,
    }
    .bounded()
}

pub(crate) fn clues(engine: &Engine, request: CluesRequest, cancel: &Cancellation) -> Answer<CluesResult> {
    catalogue(engine.clues(request, cancel)?, cancel)
}

pub(crate) fn typed(engine: &Engine, request: TypedRequest, cancel: &Cancellation) -> Answer<TypedResult> {
    catalogue(engine.typed_citations(&request, cancel)?, cancel)
}

pub(crate) fn styles(engine: &Engine, request: StylesRequest, cancel: &Cancellation) -> Answer<StylesResult> {
    catalogue(engine.styles(&request)?, cancel)
}

pub(crate) fn outputs(_: &Engine, OutputsRequest {}: OutputsRequest, cancel: &Cancellation) -> Answer<OutputsResult> {
    catalogue(crate::outputs::list(), cancel)
}

/// One method's contract, as `schema` lists it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MethodSchema {
    pub method: Method,
    /// What an open library must offer for the method to have anything to work on.
    pub needs: crate::method::Needs,
    /// Whether answering may reach the network.
    pub network: crate::method::Network,
    /// The selections the picker's ⌘K list offers the method for.
    pub palette: Vec<crate::method::Selection>,
    /// The contract version these schemas describe.
    pub contract: u8,
    /// The JSON Schema of the method's parameters.
    #[schemars(with = "schemars::Schema")]
    pub params: Value,
    /// The JSON Schema of the method's result.
    #[schemars(with = "schemars::Schema")]
    pub result: Value,
}

pub(crate) fn schema(_: &Engine, request: SchemaRequest, cancel: &Cancellation) -> Answer<Vec<MethodSchema>> {
    let methods = request
        .method
        .map_or_else(|| Method::ALL.to_vec(), |method| vec![method])
        .into_iter()
        .filter(|method| method.offered())
        .collect::<Vec<_>>();
    let schemas = methods
        .into_iter()
        .map(|method| MethodSchema {
            method,
            needs: method.needs(),
            network: method.network(),
            palette: method.palette().to_vec(),
            contract: ibis_core::contract::CONTRACT_VERSION,
            params: method.params_schema(),
            result: method.result_schema(),
        })
        .collect();
    catalogue(schemas, cancel)
}

pub(crate) fn call(engine: &Engine, request: CallRequest, cancel: &Cancellation) -> Answer<Reply> {
    if request.method == Method::Call {
        return Err(error(ErrorCode::BadInput));
    }
    engine.reply(request.method, &request.params, cancel)
}

/// A result and its sources' health, as dispatch sends them. A broken entry
/// elsewhere in the library bears only on an answer that has findings itself.
fn checked<T: Serialize>(result: health::Checked<T>, exit_code: ExitCode) -> Checked<T> {
    let stale = result.source_health.is_stale();
    let exit_code = if stale && exit_code == ExitCode::Ok {
        ExitCode::Findings
    } else {
        exit_code
    };
    DispatchResult {
        source_findings: stale || (exit_code != ExitCode::Ok && !result.source_health.is_ok()),
        data: result,
        exit_code,
        text: None,
    }
    .bounded()
}

/// Styles, outputs and schemas read no library, so no library's health bears on them.
pub(super) fn catalogue<T: Serialize>(data: T, cancel: &Cancellation) -> Answer<T> {
    cancel.check()?;
    DispatchResult {
        data,
        exit_code: ExitCode::Ok,
        text: None,
        source_findings: false,
    }
    .bounded()
}

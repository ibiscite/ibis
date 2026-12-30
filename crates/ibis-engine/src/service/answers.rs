//! The engine function behind each row of the method table:
//! written by hand, routed by the table.
use super::{
    Cancellation, CheckRequest, CheckResult, CluesRequest, CluesResult, Engine, EntryResult, ExportBibRequest,
    ExportBibResult, FieldsRequest, FieldsResult, FindInResult, FormatRequest, FormatResult, HighlightsResult,
    LibrariesResult, OutlineResult, PageImageResult, PagesRequest, PagesResult, PlacementRequest, PlacementResult,
    ProjectResult, QuoteResult, ReadResult, ReferenceSetRequest, ReferenceSetResult, Reply, SearchResult, ShareResult,
    Shown, StylesResult, TypedRequest, TypedResult, ZoteroLinkResult, error, health, plain_title, plan_placement,
};
use crate::Method;
use crate::outputs::OutputsResult;
use crate::request::*;
use ibis_core::contract::ability::AbilityAnswer;
use ibis_core::contract::{CitationRequest, CitationResult, EngineError, ErrorCode, ExitCode};
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Serialize, Deserialize)]
pub struct DispatchResult<T = Value> {
    pub data: T,
    pub exit_code: ExitCode,
    /// Checked terminal content; record exports may report refused records beside it.
    pub text: Option<String>,
    pub source_findings: bool,
}
impl<T: Serialize> DispatchResult<T> {
    /// Every frontend shares the same serialized result budget.
    pub fn bounded(self) -> Result<Self, EngineError> {
        crate::wire::encode(&value(&self.data)?, crate::protocol::MAX_RESULT_BYTES)
            .map_err(|_| error(ErrorCode::ResourceLimit))?;
        Ok(self)
    }

    pub fn map_data<U>(self, map: impl FnOnce(T) -> U) -> DispatchResult<U> {
        DispatchResult {
            data: map(self.data),
            exit_code: self.exit_code,
            text: self.text,
            source_findings: self.source_findings,
        }
    }
    pub fn wire(self) -> Result<DispatchResult, EngineError> {
        let data = value(&self.data)?;
        Ok(self.map_data(|_| data))
    }
}

pub(crate) fn parameters<T: DeserializeOwned>(params: &Value) -> Result<T, EngineError> {
    let empty = json!({});
    T::deserialize(if params.is_null() { &empty } else { params }).map_err(|_| error(ErrorCode::BadInput))
}
fn value(value: impl Serialize) -> Result<Value, EngineError> {
    serde_json::to_value(value).map_err(|_| error(ErrorCode::Internal))
}
pub(super) fn ensure_budget(value: &impl Serialize) -> Result<(), EngineError> {
    crate::wire::serialized_size(value, crate::protocol::MAX_RESULT_BYTES)
        .map(|_| ())
        .map_err(|_| error(ErrorCode::ResourceLimit))
}

impl Engine {
    pub fn dispatch(
        &self,
        method: Method,
        params: &Value,
        cancel: &Cancellation,
    ) -> Result<DispatchResult, EngineError> {
        self.reply(method, params, cancel)?.wire()
    }

    pub fn reply(
        &self,
        method: Method,
        params: &Value,
        cancel: &Cancellation,
    ) -> Result<DispatchResult<Reply>, EngineError> {
        cancel.check()?;
        crate::protocol::validate_shape(params).map_err(|_| error(ErrorCode::BadInput))?;
        (method.row().route)(self, params, cancel)
    }

    /// Answers one method with typed values: what dispatch does once it has
    /// read the name and the parameters.
    pub fn call<M: crate::method::Row>(
        &self,
        params: M::Params,
        cancel: &Cancellation,
    ) -> Result<DispatchResult<M::Result>, EngineError> {
        cancel.check()?;
        if !M::METHOD.offered() {
            return Err(error(ErrorCode::Usage));
        }
        M::answer(self, params, cancel)
    }
}

pub(crate) type Answer<T> = Result<DispatchResult<T>, EngineError>;
type Checked<T> = Answer<health::Checked<T>>;

pub(crate) fn libraries(engine: &Engine, request: LibrariesRequest, cancel: &Cancellation) -> Checked<LibrariesResult> {
    use LibrariesRequest::*;
    let mut result = LibrariesResult::default();
    match request {
        List {} => {}
        OpenZotero {
            libraries,
            profile,
            reload,
        } => {
            engine.read_zotero(reload, libraries.as_deref(), profile.as_deref(), cancel)?;
        }
        ZoteroProfiles {} => result.zotero_profiles = Some(engine.zotero_profiles().unwrap_or_default()),
        ZoteroGroups {} => result.zotero_groups = Some(engine.zotero_groups()?),
        OpenFile { path } => engine.open_file(&path, cancel)?,
        OpenSource { name, library } => {
            engine.open_source(&name, library.as_deref(), cancel)?;
        }
        Reload { library } => engine.reload_requested(library.as_ref(), cancel)?,
        OpenZoteroWeb { libraries, reload } => engine.open_zotero_web(libraries.as_deref(), reload, cancel)?,
        ZoteroWebKey { key } => {
            result.zotero_web = Some(engine.save_zotero_web_key(&key, cancel)?);
            result.zotero_web_key_saved = Some(true);
        }
        ZoteroWebAccount {} => {
            let saved = engine.zotero_web_key_saved()?;
            result.zotero_web_key_saved = Some(saved);
            if saved {
                result.zotero_web = Some(engine.zotero_web_account(cancel)?);
            }
        }
        ForgetZoteroWeb { libraries, key } => {
            engine.forget_zotero_web(&libraries, key)?;
            result.zotero_web_key_saved = Some(engine.zotero_web_key_saved()?);
        }
    }
    let listed = engine.listing(result)?;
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
    let shown = engine.show_checked(&request)?.map(|item| Shown {
        title: plain_title(&item),
        item,
    });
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
        BibResult::Undone { claims, .. } if ibis_core::contract::write::Claim::none_back(claims) => ExitCode::Findings,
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
    use ReferenceSetResult::*;
    let key_text = |id, key: &str| crate::catalogue::text(id, None, &[("key", key)]);
    let (text, clean) = match &data {
        ZoteroCollection { report } => {
            let mut text = report.summary(crate::catalogue::language());
            if let Some(token) = &report.confirm {
                text.push_str(&format!("\n--confirm {}", token.as_str()));
            }
            if let Some(token) = report.undo() {
                text.push_str(&format!("\n--undo {}", token.as_str()));
            }
            (Some(text), !report.has_findings())
        }
        ZoteroCollectionUndone { claim } => (crate::catalogue::left(None, &[], std::slice::from_ref(claim)), true),
        Reviewed { review } => {
            let mut text = review.message(crate::catalogue::language());
            if let Some(token) = &review.confirm {
                text.push_str(&format!("\n--confirm {}", token.as_str()));
            }
            (Some(text), review.confirm.is_none())
        }
        Unavailable {} => (crate::catalogue::text("revision-unavailable-now", None, &[]), false),
        Saved { keys } => (key_text("cli-set-saved", &keys.join(", ")), true),
        Forgotten { key } => (key_text("cli-set-forgotten", key), true),
        KeyChanged { key } => (key_text("cli-set-key-changed", key), false),
    };
    Ok(DispatchResult {
        text,
        data,
        exit_code: ExitCode::from_check(clean),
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

pub(crate) fn ability(engine: &Engine, request: AbilityRequest, cancel: &Cancellation) -> Checked<AbilityAnswer> {
    let (shown, told) = engine.ability_told(&request, crate::catalogue::language(), cancel)?;
    let Some((text, found)) = told else {
        let ready = !matches!(&shown.value, AbilityAnswer::Send(send) if !send.ready);
        return checked(shown, ExitCode::from_check(ready));
    };
    let mut result = checked(shown, if found { ExitCode::Findings } else { ExitCode::Ok })?;
    result.text = Some(text);
    Ok(result)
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

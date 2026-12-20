//! Connection-scoped handles for the native preview window and Peek.
use super::contract::PreviewCatalogueWord;
use super::*;
use crate::{
    ShellMethod, catalogue,
    request::{ZoteroLinkRequest, ZoteroLinkTarget},
};
use ibis_core::contract::{
    CitationForm, CitationItem, CitationRequest, DEFAULT_STYLE, ErrorCode, ErrorReason, Locator, LocatorTerm,
    OutputSpec,
    picker::{PickerPdfPlaceRequest, PickerPrintedPage},
};
use ibis_sources::pdf::citable_label;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    io::Write,
    sync::OnceLock,
};

const SEARCH_PAGES: u32 = 2;
const LABEL_SEARCH_PAGES: u32 = 64;
const MAX_SELECTION_PAGES: u32 = 16;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
enum Target {
    Item {
        item: ItemSelector,
        attachment: Option<Fingerprint>,
    },
    Key {
        key: String,
    },
    File {
        path: PathBuf,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    target: Target,
    printed: Option<String>,
    library_file: Option<PathBuf>,
}

#[derive(Clone, Copy, Deserialize)]
struct Point {
    page: u32,
    x: i32,
    y: i32,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Mode {
    Text,
    Region,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Action {
    Cite,
    Copy,
    CopyWithCitation,
    CiteSelection,
    Share,
    Open,
    Zotero,
}

#[derive(Deserialize)]
struct Act {
    action: Action,
    page: Option<u32>,
    from_page: Option<u32>,
    selection: Option<u64>,
}

#[derive(Deserialize)]
struct PageRequest {
    page: u32,
}

#[derive(Deserialize)]
struct TileRequest {
    page: u32,
    scale: u32,
    clip: Option<PixelRect>,
    #[serde(default)]
    prefetch: bool,
}

#[derive(Deserialize)]
struct Find {
    query: String,
    #[serde(default)]
    from: u32,
}

#[derive(Deserialize)]
struct Select {
    from: Point,
    to: Point,
    mode: Mode,
}

#[derive(Deserialize)]
struct Place {
    page: u32,
    #[serde(default)]
    y: i32,
    printed: Option<String>,
}

enum ReplyTo {
    Open {
        title: String,
        requested: Option<String>,
        item: Option<ItemSelector>,
        library_file: Option<PathBuf>,
    },
    Page,
    Text,
    Tile,
    Outline,
    Find {
        query: String,
        end: u32,
    },
    Select(Select),
    Act(Act),
    ShareRegion,
}

struct Pending {
    job: PreviewJob,
    doc: u64,
    reply: ReplyTo,
}

#[derive(Default)]
struct View {
    info: Option<Arc<PreviewDocument>>,
    pages: BTreeMap<u32, PageInfo>,
    confirmed: BTreeMap<u32, String>,
    offset: Option<i32>,
    place: Option<PreviewPlace>,
    leases: BTreeMap<u64, TileLease>,
    selection: Option<Selection>,
    exports: VecDeque<tempfile::TempDir>,
}

struct Selection {
    id: u64,
    text: String,
    first: u32,
    last: u32,
    rects: Vec<Value>,
    region: Option<PreviewRect>,
}

#[derive(Default)]
pub(crate) struct Shell {
    session: Option<PreviewSession>,
    views: HashMap<u64, (PreviewView, View)>,
    pending: HashMap<u64, Pending>,
    remembered: HashMap<String, PreviewPlace>,
    next: u64,
}

pub(crate) struct Context<'a> {
    pub engine: &'a Engine,
    pub picker: Option<&'a mut crate::picker::PickerSession>,
    pub places: Option<crate::picker::PdfPlaces>,
    pub library: Option<crate::settings::LibrarySetting>,
    pub profile: Option<String>,
    pub output: Option<OutputSpec>,
    pub output_locale: Option<String>,
}

fn decode<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, EngineError> {
    serde_json::from_value(params).map_err(|_| ErrorCode::BadInput.into())
}

fn number(params: &Value, key: &str) -> Result<u64, EngineError> {
    params[key].as_u64().ok_or_else(|| ErrorCode::BadInput.into())
}

fn word(id: &str, args: &[(&str, &str)]) -> String {
    catalogue::text(id, None, args).unwrap_or_else(|| id.to_owned())
}

fn words() -> Vec<PreviewCatalogueWord> {
    const WORDS: &[&str] = &[
        "preview-window",
        "preview-open",
        "preview-open-window",
        "preview-recent",
        "preview-contents",
        "preview-pages",
        "preview-sidebar",
        "preview-back",
        "preview-forward",
        "preview-find",
        "preview-matches",
        "preview-previous-match",
        "preview-next-match",
        "preview-previous-page",
        "preview-next-page",
        "preview-find-count",
        "preview-match-count",
        "preview-no-matches",
        "preview-no-text",
        "preview-page-text",
        "preview-fit-width",
        "preview-actual-size",
        "preview-zoom-in",
        "preview-zoom-out",
        "preview-zoom-reset",
        "preview-go-to-page",
        "preview-cite",
        "preview-cite-page",
        "preview-cite-through-page",
        "preview-cite-selection",
        "preview-copy-selection",
        "preview-copy",
        "preview-copy-with-citation",
        "preview-share",
        "preview-open-in",
        "preview-open-original",
        "preview-open-zotero",
        "preview-save-as",
        "preview-try-again",
        "preview-retry",
        "preview-loading",
        "preview-page-loading",
        "preview-page-failed",
        "preview-page-thumbnail",
        "preview-print-page",
        "preview-enter-printed-page",
        "preview-use-printed-page",
        "preview-use-page",
        "preview-page-indicator",
        "preview-page-unknown",
        "preview-page-uncitable",
        "preview-page-duplicate",
        "preview-page-pdf-label",
        "preview-page-confirmed-label",
        "preview-error-no-pdf",
        "preview-error-missing",
        "preview-error-cloud",
        "preview-error-password",
        "preview-error-damaged",
        "preview-error-large",
        "preview-error-slow",
        "preview-error-unavailable",
        "preview-error-page",
        "preview-error-image",
        "preview-inferred",
        "preview-choose-file",
        "preview-copied",
        "preview-no-printed-page",
        "preview-go-to-pdf-page",
        "preview-shortcuts",
        "preview-zoom",
        "preview-pdf-page",
        "preview-printed-not-found",
        "reader-region",
    ];
    let args = [
        ("page", "{page}"),
        ("index", "{index}"),
        ("count", "{count}"),
        ("label", "{label}"),
        ("title", "{title}"),
    ];
    WORDS
        .iter()
        .map(|id| PreviewCatalogueWord {
            id: (*id).to_owned(),
            text: word(id, &args),
        })
        .collect()
}

fn unavailable() -> EngineError {
    ErrorCode::SourceUnavailable.into()
}

fn failure(error: PreviewError) -> &'static str {
    use RenderError as R;
    use TextAvailability as F;
    match error {
        PreviewError::NoPdf | PreviewError::File(F::NoFile | F::NotPdf) => "preview-error-no-pdf",
        PreviewError::File(F::Missing) => "preview-error-missing",
        PreviewError::File(F::CloudOnly | F::NotDownloaded | F::NotLocal) => "preview-error-cloud",
        PreviewError::File(F::Locked) | PreviewError::Renderer(R::Password) => "preview-error-password",
        PreviewError::File(F::Damaged) | PreviewError::Renderer(R::Damaged) => "preview-error-damaged",
        PreviewError::File(F::TooLarge) | PreviewError::Renderer(R::TooLarge) => "preview-error-large",
        PreviewError::File(F::TimedOut) | PreviewError::Renderer(R::Timeout) => "preview-error-slow",
        PreviewError::Renderer(R::Page) => "preview-error-page",
        PreviewError::Renderer(R::ImageTooLarge) => "preview-error-image",
        _ => "preview-error-unavailable",
    }
}

impl Shell {
    pub(crate) fn call(
        &mut self,
        method: ShellMethod,
        params: Value,
        mut cx: Context<'_>,
    ) -> Result<Value, EngineError> {
        match method {
            ShellMethod::PreviewOpen => return self.open(decode(params)?, &mut cx),
            ShellMethod::PreviewPoll => return self.poll(number(&params, "job")?, &mut cx),
            ShellMethod::PreviewCancel => {
                self.cancel(number(&params, "job")?);
                return Ok(json!({}));
            }
            ShellMethod::PreviewKeys => return Ok(json!({"shortcuts":crate::keys::preview_shortcuts()})),
            ShellMethod::PreviewWords => return Ok(json!({"words":words()})),
            _ => {}
        }
        let doc = number(&params, "doc")?;
        if method == ShellMethod::PreviewClose {
            self.close(doc);
            return Ok(json!({}));
        }
        let (_, view) = self.views.get_mut(&doc).ok_or(ErrorCode::NotFound)?;
        let info = view.info.as_ref().ok_or(ErrorCode::NotFound)?;
        let count = info.pages;
        let (work, reply) = match method {
            ShellMethod::PreviewPage => {
                let PageRequest { page } = decode(params)?;
                if let Some(info) = view.pages.get(&page) {
                    return Ok(view.page(info, count));
                }
                (PreviewWork::Page(page), ReplyTo::Page)
            }
            ShellMethod::PreviewOutline => (PreviewWork::Contents, ReplyTo::Outline),
            ShellMethod::PreviewText => {
                let PageRequest { page } = decode(params)?;
                (PreviewWork::Text(page), ReplyTo::Text)
            }
            ShellMethod::PreviewTile => {
                let TileRequest {
                    page,
                    scale,
                    clip,
                    prefetch,
                } = decode(params)?;
                (
                    PreviewWork::Tile {
                        tile: Tile { page, scale, clip },
                        prefetch,
                    },
                    ReplyTo::Tile,
                )
            }
            ShellMethod::PreviewRelease => {
                view.leases.remove(&number(&params, "lease")?);
                return Ok(json!({}));
            }
            ShellMethod::PreviewPlace => {
                let place: Place = decode(params)?;
                if !(1..=count).contains(&place.page) {
                    return Err(ErrorCode::BadInput.into());
                }
                if let Some(label) = place.printed.as_deref().and_then(citable_label) {
                    view.offset = crate::picker::pdf_places::learned_offset(place.page, &label).or(view.offset);
                    view.confirmed.insert(place.page, label);
                }
                let current = PreviewPlace {
                    page: place.page,
                    y: place.y.max(0),
                };
                view.place = Some(current);
                if self.remembered.len() >= 200 && !self.remembered.contains_key(info.source.identity.as_str()) {
                    self.remembered.clear();
                }
                self.remembered
                    .insert(info.source.identity.as_str().to_owned(), current);
                if let Some(places) = &cx.places {
                    let request = PickerPdfPlaceRequest {
                        key: info.source.identity.clone(),
                        page: place.page,
                        printed: place.printed.map(|label| PickerPrintedPage {
                            page: place.page,
                            label,
                        }),
                    };
                    let labeled = view
                        .pages
                        .get(&place.page)
                        .and_then(|p| p.label.as_deref())
                        .and_then(citable_label)
                        .is_some();
                    let _ = places.remember(&request, labeled);
                }
                return Ok(json!({}));
            }
            ShellMethod::PreviewFind => {
                let find: Find = decode(params)?;
                if find.query.trim().is_empty() || find.from >= count {
                    return Ok(json!({"hits":[],"searched_pages":find.from.min(count),"done":true}));
                }
                if find.query.len() > 512 {
                    return Err(ErrorCode::BadInput.into());
                }
                let query = find.query.trim().to_lowercase();
                let text = printed_query(&query).is_none();
                let batch = if text { SEARCH_PAGES } else { LABEL_SEARCH_PAGES };
                let end = count.min(find.from + batch);
                (
                    PreviewWork::Inspect {
                        start: find.from + 1,
                        end,
                        text,
                    },
                    ReplyTo::Find { query, end },
                )
            }
            ShellMethod::PreviewSelect => {
                let mut select: Select = decode(params)?;
                if (select.to.page, select.to.y, select.to.x) < (select.from.page, select.from.y, select.from.x) {
                    std::mem::swap(&mut select.from, &mut select.to);
                }
                let (start, end) = (select.from.page, select.to.page);
                if start == 0 || end > count || end - start >= MAX_SELECTION_PAGES {
                    return Err(ErrorCode::BadInput.into());
                }
                (
                    PreviewWork::Inspect {
                        start,
                        end,
                        text: matches!(select.mode, Mode::Text),
                    },
                    ReplyTo::Select(select),
                )
            }
            ShellMethod::PreviewAct => {
                let act: Act = decode(params)?;
                if matches!(act.action, Action::Share)
                    && let Some(selection) = act
                        .selection
                        .and_then(|id| view.selection.as_ref().filter(|s| s.id == id))
                    && let Some(region) = selection.region
                    && let Some(page) = view.pages.get(&selection.first)
                {
                    (
                        PreviewWork::Tile {
                            tile: region_tile(page, region),
                            prefetch: false,
                        },
                        ReplyTo::ShareRegion,
                    )
                } else {
                    if matches!(act.action, Action::Open | Action::Zotero | Action::Copy | Action::Share) {
                        return view.act(act, &mut cx);
                    }
                    let page = act.page.or_else(|| view.place.map(|p| p.page)).unwrap_or(1);
                    let first = act.from_page.unwrap_or(page).min(page);
                    let last = act.from_page.unwrap_or(page).max(page);
                    if act.selection.is_some() || view.pages.contains_key(&first) && view.pages.contains_key(&last) {
                        return view.act(act, &mut cx);
                    }
                    if first == 0 || last > count {
                        return Err(ErrorCode::BadInput.into());
                    }
                    (
                        PreviewWork::Inspect {
                            start: first,
                            end: last,
                            text: false,
                        },
                        ReplyTo::Act(act),
                    )
                }
            }
            _ => return Err(ErrorCode::Usage.into()),
        };
        self.start(doc, work, reply)
    }

    fn open(&mut self, open: Open, cx: &mut Context<'_>) -> Result<Value, EngineError> {
        static POOL: OnceLock<Option<PreviewPool>> = OnceLock::new();
        let Some(pool) = POOL.get_or_init(|| PreviewPool::new(std::env::current_exe().ok()?).ok()) else {
            return Err(unavailable());
        };
        let (target, title) = match open.target {
            Target::File { path } => {
                let title = path.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
                (PreviewTarget::File(path), title)
            }
            Target::Item { item, attachment } => (PreviewTarget::Item { item, attachment }, String::new()),
            Target::Key { key } => (
                PreviewTarget::Item {
                    item: ItemSelector::Key(key),
                    attachment: None,
                },
                String::new(),
            ),
        };
        let item = match &target {
            PreviewTarget::Item { item, .. } => Some(item.clone()),
            PreviewTarget::File(_) => None,
        };
        let library = if item.is_some() {
            open.library_file
                .map(crate::settings::LibrarySetting::Bibtex)
                .or(cx.library.take())
        } else {
            None
        };
        let library_file = match &library {
            Some(crate::settings::LibrarySetting::Bibtex(path)) => Some(path.clone()),
            _ => None,
        };
        let session = self.session.get_or_insert_with(|| pool.session(cx.engine));
        session.use_engine(cx.engine);
        let view = session.view().map_err(|_| unavailable())?;
        self.next += 1;
        let doc = self.next;
        self.views.insert(doc, (view, View::default()));
        let work = PreviewWork::OpenConfigured {
            target,
            printed: open.printed.clone(),
            library,
            profile: cx.profile.take(),
        };
        let result = self.start(
            doc,
            work,
            ReplyTo::Open {
                title,
                requested: open.printed,
                item,
                library_file,
            },
        );
        if result.is_err() {
            self.close(doc);
        }
        result
    }

    fn start(&mut self, doc: u64, work: PreviewWork, reply: ReplyTo) -> Result<Value, EngineError> {
        let (view, _) = self.views.get(&doc).ok_or(ErrorCode::NotFound)?;
        let job = self
            .session
            .as_mut()
            .ok_or_else(unavailable)?
            .start(*view, 1, work)
            .map_err(|_| unavailable())?;
        self.pending.insert(job.id, Pending { job, doc, reply });
        Ok(json!({"pending":job.id}))
    }

    fn cancel(&mut self, id: u64) {
        if let Some(pending) = self.pending.remove(&id) {
            if let Some(session) = &mut self.session {
                session.cancel(pending.job);
            }
            if matches!(pending.reply, ReplyTo::Open { .. }) {
                self.close(pending.doc);
            }
        }
    }

    fn close(&mut self, doc: u64) {
        if let Some((view, _)) = self.views.remove(&doc) {
            if let Some(session) = &mut self.session {
                session.close(view);
            }
            self.pending.retain(|_, pending| pending.doc != doc);
        }
    }

    fn poll(&mut self, id: u64, cx: &mut Context<'_>) -> Result<Value, EngineError> {
        let job = self.pending.get(&id).ok_or(ErrorCode::NotFound)?.job;
        let answer = self.session.as_mut().ok_or_else(unavailable)?.poll(job);
        if matches!(answer, Ok(None)) {
            return Ok(json!({"pending":id}));
        }
        let pending = self.pending.remove(&id).ok_or(ErrorCode::NotFound)?;
        let result = answer.and_then(|reply| reply.ok_or(PreviewError::Stale)?.result);
        let (_, view) = self.views.get_mut(&pending.doc).ok_or(ErrorCode::NotFound)?;
        if let Err(error) = result {
            let word = failure(error);
            return match pending.reply {
                ReplyTo::Open {
                    mut title,
                    item,
                    library_file,
                    ..
                } => {
                    let recovery_uri = item
                        .and_then(|item| {
                            if title.is_empty()
                                && let Ok(reference) =
                                    cx.engine.show(&crate::request::ShowRequest { item: item.clone() })
                                && let ibis_core::contract::LibraryObject::Record(record) = reference.object
                                && let Some(label) = record.csl.get("title").and_then(Value::as_str)
                            {
                                title = label.to_owned();
                            }
                            cx.engine
                                .zotero_link(
                                    &ZoteroLinkRequest {
                                        item,
                                        target: ZoteroLinkTarget::Reveal {},
                                    },
                                    &Cancellation::default(),
                                )
                                .ok()
                                .map(|reply| reply.value.uri)
                        })
                        .or_else(|| {
                            let path = library_file?;
                            (word == "preview-error-missing")
                                .then(|| url::Url::from_file_path(path).ok().map(String::from))
                                .flatten()
                        });
                    self.close(pending.doc);
                    Ok(
                        json!({"doc":0,"title":title,"pages":0,"open_at":{"page":1,"y":0},"error":word,"recovery_uri":recovery_uri}),
                    )
                }
                _ => Err(EngineError::because(
                    ErrorCode::SourceUnavailable,
                    match error {
                        PreviewError::Renderer(RenderError::Timeout) => ErrorReason::FileReadTimeout,
                        _ => ErrorReason::NoPdfText,
                    },
                )),
            };
        }
        let result = result.map_err(|_| unavailable())?;
        match (pending.reply, result) {
            (ReplyTo::Open { requested, .. }, PreviewResult::Opened(info)) => {
                let source = &info.source;
                let remembered = cx.places.as_ref().map(|places| places.place(&source.identity, false));
                view.offset = remembered.as_ref().and_then(|place| place.offset);
                let inferred = requested
                    .as_deref()
                    .and_then(|label| label.parse::<i32>().ok())
                    .zip(view.offset)
                    .and_then(|(label, offset)| u32::try_from(i64::from(label) - i64::from(offset)).ok())
                    .filter(|page| (1..=info.pages).contains(page));
                let remembered_place = self
                    .remembered
                    .get(source.identity.as_str())
                    .copied()
                    .or_else(|| {
                        remembered
                            .and_then(|place| place.page)
                            .map(|page| PreviewPlace { page, y: 0 })
                    })
                    .filter(|place| place.page <= info.pages);
                let at = info
                    .at
                    .or(inferred)
                    .map(|page| PreviewPlace { page, y: 0 })
                    .or(remembered_place)
                    .unwrap_or(PreviewPlace { page: 1, y: 0 });
                view.place = Some(at);
                if let Ok(first) = &info.first {
                    view.pages.insert(first.page, first.clone());
                }
                let reply = json!({
                    "doc":pending.doc,"identity":source.identity,"title":source.title.as_deref().unwrap_or(&word("preview-window",&[])),
                    "authors":source.authors,"year":source.year,"reference":source.reference,"pages":info.pages,
                    "first":info.first.as_ref().ok().map(|p| view.page(p, info.pages)), "open_at":at,
                    "requested_missing":requested.filter(|_| info.at.or(inferred).is_none())
                });
                view.info = Some(info);
                Ok(reply)
            }
            (ReplyTo::Page, PreviewResult::Page(info)) => {
                let count = view.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
                let result = view.page(&info, count);
                view.pages.insert(info.page, info);
                Ok(result)
            }
            (ReplyTo::Text, PreviewResult::Text(text)) => Ok(json!(text)),
            (ReplyTo::Tile, PreviewResult::Tile(tile)) => {
                // Leases are short-lived and independently released by a decoder.
                if view.leases.len() >= 32 {
                    return Err(ErrorCode::ResourceLimit.into());
                }
                let clip = tile.clip;
                let result = json!({"path":tile.path(),"x":clip.x,"y":clip.y,"width":clip.width,"height":clip.height,"lease":id});
                view.leases.insert(id, tile);
                Ok(result)
            }
            (ReplyTo::ShareRegion, PreviewResult::Tile(tile)) => view.export("bmp", |file| write_bitmap(file, &tile)),
            (ReplyTo::Outline, PreviewResult::Contents { entries, inferred }) => {
                Ok(json!({"entries":entries,"inferred":inferred}))
            }
            (ReplyTo::Find { query, end }, PreviewResult::Inspected(pages)) => {
                let count = view.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
                let mut hits = Vec::new();
                for (info, text) in pages {
                    find_page(&query, &info, text.as_ref(), view.label(&info).as_deref(), &mut hits);
                    view.pages.insert(info.page, info);
                }
                Ok(json!({"hits":hits,"searched_pages":end,"done":end == count}))
            }
            (ReplyTo::Select(select), PreviewResult::Inspected(pages)) => {
                let selection = select_pages(id, &select, &pages);
                view.pages.extend(pages.into_iter().map(|(page, _)| (page.page, page)));
                let (from, to, unknown) = view.range(selection.first, selection.last);
                let result = json!({"id":id,"text":selection.text,"rects_by_page":selection.rects,"from":from,"to":to,"unknown_page":unknown});
                view.selection = Some(selection);
                Ok(result)
            }
            (ReplyTo::Act(act), PreviewResult::Inspected(pages)) => {
                view.pages.extend(pages.into_iter().map(|(page, _)| (page.page, page)));
                view.act(act, cx)
            }
            _ => Err(ErrorCode::Internal.into()),
        }
    }
}

impl View {
    fn label(&self, info: &PageInfo) -> Option<String> {
        info.label
            .as_deref()
            .and_then(citable_label)
            .or_else(|| self.confirmed.get(&info.page).cloned())
            .or_else(|| {
                self.offset
                    .map(|offset| i64::from(info.page) + i64::from(offset))
                    .filter(|n| (1..=100_000).contains(n))
                    .map(|n| n.to_string())
            })
    }

    fn page(&self, info: &PageInfo, count: u32) -> Value {
        let label = self.label(info);
        let page = info.page.to_string();
        let count = count.to_string();
        let args = [("page", page.as_str()), ("count", count.as_str())];
        let mut indicator = if let Some(label) = &label {
            word("preview-page-indicator", &[args[0], args[1], ("label", label)])
        } else if let Some(label) = &info.label {
            word("preview-page-uncitable", &[args[0], args[1], ("label", label)])
        } else {
            word("preview-page-unknown", &args)
        };
        if let Some(other) = info.label.as_ref().and_then(|label| {
            self.pages
                .values()
                .find(|p| p.page != info.page && p.label.as_ref() == Some(label))
        }) {
            indicator.push_str(&word("preview-page-duplicate", &[("page", &other.page.to_string())]));
        }
        let description = if info.label.as_deref().and_then(citable_label).is_some() {
            word("preview-page-pdf-label", &[])
        } else if label.is_some() {
            word("preview-page-confirmed-label", &[])
        } else {
            String::new()
        };
        json!({"page":info.page,"width":info.width,"height":info.height,"rotation":info.rotation,
            "label":label,"indicator":indicator,"description":description})
    }

    fn range(&self, first: u32, last: u32) -> (Option<String>, Option<String>, Option<u32>) {
        let label = |page| self.pages.get(&page).and_then(|p| self.label(p));
        let from = label(first);
        let to = (last != first).then(|| label(last)).flatten();
        let unknown = if from.is_none() {
            Some(first)
        } else if last != first && to.is_none() {
            Some(last)
        } else {
            None
        };
        (from, to, unknown)
    }

    fn export(
        &mut self,
        extension: &str,
        save: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
    ) -> Result<Value, EngineError> {
        let directory = tempfile::Builder::new()
            .prefix("ibis-preview-export-")
            .tempdir()
            .map_err(|_| unavailable())?;
        let name = format!("Selection.{extension}");
        let path = directory.path().join(&name);
        let mut file = ibis_os::atomic_file::create_private(&path).map_err(|_| unavailable())?;
        save(&mut file).map_err(|_| unavailable())?;
        if self.exports.len() >= 8 {
            self.exports.pop_front();
        }
        self.exports.push_back(directory);
        Ok(json!({"kind":"file","path":path,"name":name}))
    }

    fn act(&mut self, act: Act, cx: &mut Context<'_>) -> Result<Value, EngineError> {
        let info = self.info.as_ref().ok_or(ErrorCode::NotFound)?;
        let page = act.page.or_else(|| self.place.map(|p| p.page)).unwrap_or(1);
        let selection = act
            .selection
            .map(|id| {
                self.selection
                    .as_ref()
                    .filter(|s| s.id == id)
                    .ok_or(ErrorCode::NotFound)
            })
            .transpose()?;
        match act.action {
            Action::Copy => return Ok(json!({"kind":"copy","text":selection.map(|s| &s.text)})),
            Action::Open | Action::Share => {
                if matches!(act.action, Action::Share)
                    && let Some(selection) = selection
                {
                    let text = selection.text.clone();
                    return if text.is_empty() {
                        Ok(json!({"kind":"none"}))
                    } else {
                        self.export("txt", |file| file.write_all(text.as_bytes()))
                    };
                }
                if matches!(act.action, Action::Share) {
                    check_snapshot(&info.source)?;
                }
                if let Ok(path) = std::fs::canonicalize(&info.source.path)
                    && let Ok(uri) = url::Url::from_file_path(&path)
                {
                    return Ok(if matches!(act.action, Action::Share) {
                        json!({"kind":"file","path":path,"name":path.file_name()})
                    } else {
                        json!({"kind":"uri","uri":uri.as_str()})
                    });
                }
                return Ok(json!({"kind":"none"}));
            }
            Action::Zotero => {
                let Some(item) = info.source.reference.clone() else {
                    return Ok(json!({"kind":"none"}));
                };
                return Ok(
                    match cx.engine.zotero_link(
                        &ZoteroLinkRequest {
                            item: ItemSelector::Id(item),
                            target: ZoteroLinkTarget::Reveal {},
                        },
                        &Cancellation::default(),
                    ) {
                        Ok(reply) => json!({"kind":"uri","uri":reply.value.uri}),
                        Err(_) => json!({"kind":"none"}),
                    },
                );
            }
            Action::Cite | Action::CiteSelection | Action::CopyWithCitation => {}
        }
        // A printed page can only complete a citation for a library reference.
        let Some(item) = info.source.reference.clone() else {
            return Ok(json!({"kind":"none"}));
        };
        let (first, last) = selection.map_or_else(
            || {
                let other = act.from_page.unwrap_or(page);
                (page.min(other), page.max(other))
            },
            |s| (s.first, s.last),
        );
        let (from, to, unknown) = self.range(first, last);
        if let Some(page) = unknown {
            return Ok(json!({"kind":"ask","page":page}));
        }
        let Some(from) = from else {
            return Err(ErrorCode::Internal.into());
        };
        let value = to.map_or_else(|| from.clone(), |to| format!("{from}–{to}"));
        let locator = Locator {
            term: LocatorTerm::Page,
            value,
        };
        check_snapshot(&info.source)?;
        if info.source.library_revision.as_ref() != Some(&cx.engine.reader_generation(&item.library)?) {
            return Err(EngineError::because(
                ErrorCode::SourceUnavailable,
                ErrorReason::FileReadTimeout,
            ));
        }
        if !matches!(act.action, Action::CopyWithCitation)
            && let Some(picker) = &mut cx.picker
        {
            picker.stage_preview(cx.engine, &item, locator.clone())?;
            return Ok(json!({"kind":"added"}));
        }
        let request = CitationRequest {
            strict: true,
            form: CitationForm::Normal,
            keep_order: false,
            output: cx.output.clone().unwrap_or_else(default_output),
            items: vec![CitationItem {
                item,
                locator: Some(locator),
                expected_cite: info.source.cite.clone(),
                form: None,
                prefix: Default::default(),
                suffix: Default::default(),
                suppress_author: false,
                annotation: None,
                expected_annotation_cite: None,
            }],
            input_language: None,
            output_locale: cx.output_locale.clone(),
        };
        let cite = cx.engine.cite(&request, &Cancellation::default())?;
        if let Some(selection) = selection.filter(|_| matches!(act.action, Action::CopyWithCitation)) {
            let quote = format!("“{}”", selection.text.trim());
            let text = format!("{quote} {}", cite.text);
            let html = cite.html.map(|citation| format!("{} {citation}", escape_html(&quote)));
            let rtf = cite.rtf.and_then(|citation| quote_rtf(&quote, &citation));
            return Ok(json!({"kind":"copy","text":text,"html":html,"rtf":rtf}));
        }
        Ok(json!({"kind":"copy","text":cite.text,"html":cite.html,"rtf":cite.rtf}))
    }
}

fn default_output() -> OutputSpec {
    OutputSpec::Csl {
        style: DEFAULT_STYLE.to_owned(),
    }
}

fn check_snapshot(source: &PreviewSource) -> Result<(), EngineError> {
    let same = ibis_sources::pdf::LocalPdf::open(&source.path, Arc::new(|| false))
        .is_ok_and(|pdf| Some(pdf.stamp()) == source.stamp);
    if same {
        Ok(())
    } else {
        Err(EngineError::because(
            ErrorCode::SourceUnavailable,
            ErrorReason::FileChanging,
        ))
    }
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\n', "<br>")
}

fn printed_query(query: &str) -> Option<&str> {
    query.strip_prefix("p. ").or_else(|| query.strip_prefix("page "))
}

fn find_page(query: &str, page: &PageInfo, words: Option<&PageText>, label: Option<&str>, hits: &mut Vec<Value>) {
    if let Some(printed) = printed_query(query) {
        if label.is_some_and(|label| label.eq_ignore_ascii_case(printed)) {
            hits.push(json!({"place":{"page":page.page,"y":0},"rects":[],"snippet":label}));
        }
        return;
    }
    let Some(words) = words else {
        return;
    };
    let mut folded = String::new();
    let mut mapping = Vec::new();
    for (index, character) in words.text.chars().enumerate() {
        for lower in character.to_lowercase() {
            mapping.extend(std::iter::repeat_n(index, lower.len_utf8()));
            folded.push(lower);
        }
    }
    let caption = ["fig ", "fig. ", "figure ", "table "].into_iter().find_map(|prefix| {
        query
            .strip_prefix(prefix)
            .map(|suffix| (prefix.starts_with("table"), suffix))
    });
    let mut push = |start: usize, end: usize, snippet: &str| {
        if hits.len() >= 500 || start >= end {
            return;
        }
        let rects = words
            .chars
            .get(mapping[start]..=mapping[end - 1])
            .unwrap_or_default()
            .iter()
            .filter_map(|c| c.rect)
            .reduce(PreviewRect::union)
            .into_iter()
            .collect::<Vec<_>>();
        let y = rects.first().map_or(0, |r| r.top);
        hits.push(json!({"place":{"page":page.page,"y":y}, "rects":rects, "snippet":snippet}));
    };
    if let Some((table, number)) = caption {
        let mut start = 0;
        for line in folded.split_inclusive('\n') {
            let trimmed = line.trim_start();
            let prefixes = if table {
                ["table ", "table ", "table "]
            } else {
                ["figure ", "fig. ", "fig "]
            };
            if let Some(rest) = prefixes.into_iter().find_map(|prefix| trimmed.strip_prefix(prefix))
                && let Some(after) = rest.strip_prefix(number)
                && !after.starts_with(char::is_alphanumeric)
            {
                push(start, start + line.len(), line.trim());
            }
            start += line.len();
        }
    } else {
        for (start, hit) in folded.match_indices(query) {
            push(start, start + hit.len(), hit);
        }
    }
}

fn select_pages(id: u64, select: &Select, pages: &[(PageInfo, Option<PageText>)]) -> Selection {
    let mut text = Vec::new();
    let mut rects = Vec::new();
    let mut region = None;
    for (page, words) in pages {
        let n = page.page;
        let start = (n == select.from.page).then_some(select.from);
        let end = (n == select.to.page).then_some(select.to);
        let selected = match select.mode {
            Mode::Region => vec![PreviewRect {
                left: select.from.x.min(select.to.x).clamp(0, page.width),
                top: start.map_or(0, |p| p.y).clamp(0, page.height),
                right: select.from.x.max(select.to.x).clamp(0, page.width),
                bottom: end.map_or(page.height, |p| p.y).clamp(0, page.height),
            }],
            Mode::Text => {
                let Some(words) = words else {
                    continue;
                };
                let near = |point: Point| {
                    words
                        .chars
                        .iter()
                        .enumerate()
                        .filter_map(|(index, c)| {
                            c.rect.map(|r| {
                                let dx = i64::from(point.x) - i64::from(r.left + (r.right - r.left) / 2);
                                let dy = i64::from(point.y) - i64::from(r.top + (r.bottom - r.top) / 2);
                                (index, dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)))
                            })
                        })
                        .min_by_key(|(_, distance)| *distance)
                        .map(|(index, _)| index)
                };
                let lo = start.and_then(near).unwrap_or(0);
                let hi = end.and_then(near).map_or(words.chars.len(), |index| index + 1);
                let (lo, hi) = (lo.min(hi), lo.max(hi));
                text.push(
                    words
                        .text
                        .chars()
                        .skip(lo)
                        .take(hi - lo)
                        .collect::<String>()
                        .trim()
                        .to_owned(),
                );
                words
                    .runs
                    .iter()
                    .filter_map(|run| {
                        let start = lo.max(run.start as usize);
                        let end = hi.min(run.end as usize);
                        (start < end)
                            .then(|| {
                                words.chars[start..end]
                                    .iter()
                                    .filter_map(|c| c.rect)
                                    .reduce(PreviewRect::union)
                            })
                            .flatten()
                    })
                    .collect()
            }
        };
        if matches!(select.mode, Mode::Region) && start.is_some() && end.is_some() {
            region = selected
                .first()
                .copied()
                .filter(|rect| rect.left < rect.right && rect.top < rect.bottom);
        }
        if !selected.is_empty() {
            rects.push(json!({"page":n,"rects":selected}));
        }
    }
    Selection {
        id,
        text: text.join("\n"),
        first: select.from.page,
        last: select.to.page,
        rects,
        region,
    }
}

/// Device pixels for the selected rectangle, at two pixels per point with an
/// upper bound matching the renderer's allocation budget.
fn region_tile(page: &PageInfo, rect: PreviewRect) -> Tile {
    let longest = rect
        .right
        .saturating_sub(rect.left)
        .max(rect.bottom.saturating_sub(rect.top)) as u32;
    let scale = (2_000_000_000 / longest.max(1)).clamp(1, 2_000);
    let px = |point: i32| (i64::from(point) * i64::from(scale) / 1_000_000) as u32;
    let width = ((i64::from(page.width) * i64::from(scale) + 500_000) / 1_000_000).max(1) as u32;
    let height = ((i64::from(page.height) * i64::from(scale) + 500_000) / 1_000_000).max(1) as u32;
    let x = px(rect.left).min(width - 1);
    let y = px(rect.top).min(height - 1);
    Tile {
        page: page.page,
        scale,
        clip: Some(PixelRect {
            x,
            y,
            width: (px(rect.right) - x).max(1),
            height: (px(rect.bottom) - y).max(1),
        }),
    }
}

fn write_bitmap(file: &mut std::fs::File, tile: &TileLease) -> std::io::Result<()> {
    let bytes = tile.clip.byte_len().ok_or(std::io::ErrorKind::InvalidData)? as u32;
    let width = tile.clip.width as i32;
    let height = -(tile.clip.height as i32);
    // A Windows DIB header with top-down BGRA, which is also readable by
    // Quick Look and GNOME's image viewer.
    file.write_all(b"BM")?;
    file.write_all(&(54 + bytes).to_le_bytes())?;
    file.write_all(&[0; 4])?;
    file.write_all(&54_u32.to_le_bytes())?;
    file.write_all(&40_u32.to_le_bytes())?;
    file.write_all(&width.to_le_bytes())?;
    file.write_all(&height.to_le_bytes())?;
    file.write_all(&1_u16.to_le_bytes())?;
    file.write_all(&32_u16.to_le_bytes())?;
    file.write_all(&0_u32.to_le_bytes())?;
    file.write_all(&bytes.to_le_bytes())?;
    file.write_all(&[0; 16])?;
    std::io::copy(&mut std::fs::File::open(tile.path())?, file)?;
    Ok(())
}

fn quote_rtf(quote: &str, citation: &str) -> Option<String> {
    use std::fmt::Write;
    let (header, body) = citation.split_once("\\f0\n")?;
    let mut result = format!("{header}\\f0\n");
    for unit in quote.encode_utf16() {
        match unit {
            10 => result.push_str("\\line "),
            32..=126 => {
                let character = char::from(unit as u8);
                if matches!(character, '{' | '}' | '\\') {
                    result.push('\\');
                }
                result.push(character);
            }
            _ => write!(result, "\\u{}?", unit as i16).ok()?,
        }
    }
    result.push(' ');
    result.push_str(body);
    Some(result)
}

#[test]
fn citing_a_standalone_pdf_does_not_ask_for_a_printed_page() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("invented.pdf");
    std::fs::write(&file, b"%PDF-invented").unwrap();
    let engine = Engine::new().unwrap();
    let (source, bytes) = engine
        .preview_snapshot(PreviewTarget::File(file), &Cancellation::default())
        .unwrap();
    let mut view = View {
        info: Some(Arc::new(PreviewDocument {
            source,
            revision: Fingerprint::of_bytes(&bytes),
            pages: 1,
            first: Err(RenderError::Page),
            at: None,
        })),
        ..View::default()
    };
    let mut cx = Context {
        engine: &engine,
        picker: None,
        places: None,
        library: None,
        profile: None,
        output: None,
        output_locale: None,
    };
    let cite = decode(json!({"action": "cite", "page": 1})).unwrap();
    assert_eq!(view.act(cite, &mut cx).unwrap(), json!({"kind": "none"}));
}

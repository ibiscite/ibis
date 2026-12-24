//! Connection-scoped handles for the native preview window and Peek.
pub(super) mod link;
use crate::picker::connection::{LibrarySession, Selection as LibrarySelection};

use super::contract::{
    PreviewActRequest as Act, PreviewAction as Action, PreviewAnchor, PreviewCatalogueWord, PreviewCommand,
    PreviewCommandNeeds, PreviewDocument as Opened, PreviewEffect as Effect, PreviewFindRequest as Find, PreviewGoTo,
    PreviewGoToRequest as GoToRequest, PreviewHighlight, PreviewHighlightChange, PreviewHighlightOwner,
    PreviewHighlights, PreviewHighlightsRequest, PreviewHit, PreviewHits, PreviewOpenRequest as Open, PreviewOutline,
    PreviewPageChoice, PreviewPageChoices, PreviewPageField, PreviewPageReply, PreviewPageRequest as PageRequest,
    PreviewPlaceRequest as Place, PreviewPoint as Point, PreviewRecovery, PreviewReply as Reply,
    PreviewSelectRequest as Select, PreviewSelection, PreviewSelectionMode as Mode, PreviewSelectionPage,
    PreviewTargetRequest as Target, PreviewTile, PreviewTileRequest as TileRequest,
};
use super::*;
use crate::picker::session::palette::Links;
use crate::{ShellMethod, catalogue, chosen};
use ibis_core::contract::{
    CitationForm, CitationItem, CitationRequest, DEFAULT_STYLE, ErrorCode, ErrorReason, Locator, LocatorTerm,
    OutputSpec,
    picker::{PickerPdfPlaceRequest, PickerPrintedPage},
};
use ibis_core::locator::read_field;
use ibis_sources::pdf::citable_label;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    sync::OnceLock,
};
use unicode_segmentation::UnicodeSegmentation as _;

const SEARCH_PAGES: u32 = 2;
const MAX_SELECTION_PAGES: u32 = 16;

enum ReplyTo {
    Open {
        title: String,
        requested: Option<String>,
        peek: Option<u64>,
        handoff: Option<Box<IssuedAnchor>>,
    },
    Page,
    Text,
    Tile,
    Outline,
    Find {
        query: String,
        end: u32,
    },
    GoTo(String),
    Select(Select),
    Act(Act),
    Link(Act),
    Change,
    Cite,
    ShareRegion,
    Print,
    ReadPage,
}

struct Pending {
    job: PreviewJob,
    doc: u64,
    reply: ReplyTo,
}

#[derive(Default)]
struct View {
    opening: u64,
    dialog: Option<Box<link::Dialog>>,
    link_turn: u64,
    links: LibrarySession,
    explicit: Option<Engine>,
    /// That engine stands in only until the picker's library has the reference.
    until_picked: bool,
    linked: Option<link::Binding>,
    info: Option<Arc<PreviewDocument>>,
    pages: BTreeMap<u32, PageInfo>,
    confirmed: BTreeMap<u32, String>,
    offset: Option<i32>,
    place: Option<PreviewPlace>,
    leases: BTreeMap<u64, TileLease>,
    selection: Option<Selection>,
    /// Takes back the last change to a highlight here, and its name.
    undo: Option<(marks::Change, &'static str)>,
    reading: Option<Reading>,
    /// Where the last citation began. Citing through a page starts here.
    cited_from: Option<u32>,
    /// A citation that waits for the reference chosen in the link dialog.
    after_link: Option<Act>,
    /// Pages as the window last heard of them.
    served: BTreeMap<u32, PreviewPageReply>,
    /// Whether a page may show another number than the window last heard.
    renumbered: bool,
    /// The pages each of the PDF's own labels is on.
    labeled: BTreeMap<String, BTreeSet<u32>>,
    print: Option<(u64, tempfile::TempPath)>,
    labels: Option<Vec<Option<String>>>,
    /// The number every page shows, once a printed page was asked for.
    shown: Option<Vec<Option<String>>>,
}

/// What a citation changes once it is made.
pub struct Made {
    start: Option<u32>,
    learned: Option<(u32, String)>,
}

struct Selection {
    id: u64,
    text: String,
    first: u32,
    last: u32,
    /// The printed pages it is on, as the window last heard of them.
    pages: String,
    rects: Vec<PreviewSelectionPage>,
    region: Option<PreviewRect>,
}

#[derive(Default)]
pub(crate) struct Shell {
    session: Option<PreviewSession>,
    views: HashMap<u64, (PreviewView, View)>,
    pending: BTreeMap<u64, Pending>,
    next: u64,
    ready: Arc<Mutex<Vec<u64>>>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    cancelled: Vec<u64>,
    last_peek: Option<IssuedAnchor>,
}

/// The place a Peek showed. Opening it in the Reader does not depend on the
/// picker staying as it was: its window may close or refresh meanwhile.
#[derive(Clone)]
struct IssuedAnchor {
    item: ItemRef,
    picker: u64,
    anchor: PreviewAnchor,
}

impl IssuedAnchor {
    fn issued(&self, item: &ItemRef, picker: u64, anchor: &PreviewAnchor) -> bool {
        &self.item == item && self.picker == picker && &self.anchor == anchor
    }
}

pub(crate) struct Context<'a> {
    pub settings: &'a std::path::Path,
    pub engine: &'a Engine,
    pub picker: Option<&'a mut crate::picker::PickerSession>,
    pub places: Option<crate::picker::PdfPlaces>,
    pub library: Option<crate::settings::LibrarySetting>,
    pub links: LibrarySession,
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

/// What the Reader's menu offers, wherever it opens. The shells draw it.
fn commands() -> Vec<PreviewCommand> {
    use PreviewCommandNeeds as Needs;
    [
        (Action::Copy, "preview-copy", Needs::Text, false),
        (
            Action::CopyWithCitation,
            "preview-copy-with-citation",
            Needs::Text,
            true,
        ),
        (Action::Cite, "preview-cite-selection", Needs::Selection, true),
        (Action::CiteThrough, "preview-cite-through-page", Needs::Page, true),
        (Action::Highlight, "preview-highlight", Needs::Selection, false),
        (Action::ReadPage, "preview-page-text", Needs::Page, false),
        (Action::Passages, "preview-passages", Needs::Page, false),
        (Action::Print, "preview-print", Needs::Page, false),
        (Action::Share, "preview-share", Needs::Page, false),
        (Action::Open, "preview-open-in", Needs::Page, false),
        (Action::Zotero, "preview-open-zotero", Needs::Zotero, false),
    ]
    .into_iter()
    .map(|(action, title, needs, cites)| PreviewCommand {
        action,
        title: crate::catalogue::text(title, None, &[]).unwrap_or_default(),
        needs,
        cites,
    })
    .collect()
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
        "preview-review-scan",
        "preview-highlight",
        "preview-note",
        "preview-passages",
        "preview-export-passages",
        "preview-empty-passages",
        "preview-recognized",
        "preview-error-print",
        "preview-error-scan",
        "preview-share",
        "preview-print",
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
        "preview-since-cited",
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
        "preview-shortcuts",
        "preview-zoom",
        "preview-pdf-page",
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
        PreviewError::Scan => "preview-error-scan",
        PreviewError::NoPdf | PreviewError::File(F::NoFile) => "preview-error-no-pdf",
        PreviewError::File(F::Missing) => "preview-error-missing",
        PreviewError::File(F::CloudOnly | F::NotDownloaded | F::NotLocal) => "preview-error-cloud",
        PreviewError::File(F::Locked) | PreviewError::Renderer(R::Password) => "preview-error-password",
        PreviewError::File(F::Damaged | F::NotPdf) | PreviewError::Renderer(R::Damaged) => "preview-error-damaged",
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
    ) -> Result<Reply, EngineError> {
        match method {
            ShellMethod::PreviewOpen => return self.open(decode(params)?, &mut cx),
            ShellMethod::PreviewCancel => {
                self.cancel(number(&params, "job")?);
                return Ok(Reply::Empty {});
            }
            ShellMethod::PreviewKeys => {
                return Ok(Reply::Keys {
                    shortcuts: crate::keys::preview_shortcuts(),
                    commands: commands(),
                });
            }
            ShellMethod::PreviewWords => return Ok(Reply::Words { words: words() }),
            _ => {}
        }
        let doc = number(&params, "doc")?;
        if method == ShellMethod::PreviewClose {
            self.close(doc);
            return Ok(Reply::Empty {});
        }
        let (_, view) = self.views.get_mut(&doc).ok_or(ErrorCode::NotFound)?;
        let info = &view.info.clone().ok_or(ErrorCode::NotFound)?;
        let count = info.pages;
        let (work, reply) = match method {
            ShellMethod::PreviewPage => {
                let PageRequest { page, .. } = decode(params)?;
                if view.pages.contains_key(&page) {
                    return view.serve(page, count).map(|value| Reply::Page { value });
                }
                (PreviewWork::Page(page), ReplyTo::Page)
            }
            ShellMethod::PreviewOutline => (PreviewWork::Contents, ReplyTo::Outline),
            ShellMethod::PreviewText => {
                let PageRequest { page, .. } = decode(params)?;
                (PreviewWork::Text(page), ReplyTo::Text)
            }
            ShellMethod::PreviewTile => {
                let TileRequest {
                    page,
                    scale,
                    clip,
                    prefetch,
                    ..
                } = decode(params)?;
                (
                    PreviewWork::Tile {
                        tile: Tile { page, scale, clip },
                        prefetch: prefetch.unwrap_or_default(),
                    },
                    ReplyTo::Tile,
                )
            }
            ShellMethod::PreviewRelease => {
                view.release(number(&params, "lease")?);
                return Ok(Reply::Empty {});
            }
            ShellMethod::PreviewPlace => {
                let place: Place = decode(params)?;
                if !(1..=count).contains(&place.page) {
                    return Err(ErrorCode::BadInput.into());
                }
                view.place = Some(PreviewPlace {
                    page: place.page,
                    y: place.y.unwrap_or_default().max(0),
                });
                view.remember(place.page, None, &mut cx);
                return Ok(Reply::Empty {});
            }
            ShellMethod::PreviewHighlights => {
                let request: PreviewHighlightsRequest = decode(params)?;
                return view
                    .highlights(request.change, &cx)
                    .map(|value| Reply::Highlights { value });
            }
            ShellMethod::PreviewFind => {
                let find: Find = decode(params)?;
                let from = find.from.unwrap_or_default();
                if find.query.trim().is_empty() || from >= count {
                    return Ok(Reply::Hits {
                        value: PreviewHits {
                            hits: vec![],
                            searched_pages: from.min(count),
                            done: true,
                        },
                    });
                }
                if find.query.len() > 512 {
                    return Err(ErrorCode::BadInput.into());
                }
                let query = find.query.trim().to_lowercase();
                let end = count.min(from + SEARCH_PAGES);
                (
                    PreviewWork::Inspect {
                        start: from + 1,
                        end,
                        text: true,
                    },
                    ReplyTo::Find { query, end },
                )
            }
            ShellMethod::PreviewGoTo => {
                let GoToRequest { printed, .. } = decode(params)?;
                let printed = printed.trim();
                if printed.is_empty() || printed.len() > 512 {
                    return Err(ErrorCode::BadInput.into());
                }
                if view.shown.is_some() {
                    return Ok(Reply::GoTo {
                        value: view.go_to(printed, count),
                    });
                }
                (PreviewWork::Shown, ReplyTo::GoTo(printed.to_owned()))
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
                        text: !matches!(select.mode, Mode::Region),
                    },
                    ReplyTo::Select(select),
                )
            }
            ShellMethod::PreviewLink => {
                if self
                    .pending
                    .values()
                    .any(|p| p.doc == doc && matches!(p.reply, ReplyTo::Change))
                {
                    return Err(links::changed());
                }
                let turn = view.command(decode(params)?, &cx)?;
                return self.dispatch(doc, turn, ReplyTo::Change, None);
            }
            ShellMethod::PreviewAct => {
                let mut act: Act = decode(params)?;
                if matches!(act.action, Action::Resume) {
                    act = info
                        .source
                        .reference
                        .as_ref()
                        .and_then(|_| view.after_link.take())
                        .ok_or(ErrorCode::NotFound)?;
                }
                if (act.review.is_some() || act.note.is_some()) && !matches!(act.action, Action::Highlight) {
                    return Err(ErrorCode::BadInput.into());
                }
                let citing = act.action.cites();
                if act.page.is_some_and(|page| !(1..=count).contains(&page)) {
                    return Err(ErrorCode::BadInput.into());
                }
                let restore_only = matches!(act.action, Action::RestoreLink);
                if restore_only
                    || matches!(act.action, Action::LinkReference)
                    || (info.source.reference.is_none() && citing)
                {
                    if info.source.selected.is_some() {
                        return Err(ErrorCode::BadInput.into());
                    }
                    if info.source.reference.is_some() {
                        return view.linked(doc);
                    }
                    view.authorize(cx.engine)?;
                    if view.dialog.is_some() {
                        return if restore_only {
                            Ok(Reply::Empty {})
                        } else {
                            view.after_link = citing.then_some(act);
                            view.link_reply(doc)
                        };
                    }
                    let work = view.link_work(info, cx.settings, restore_only);
                    return self.start(doc, work, ReplyTo::Link(act));
                }
                if matches!(act.action, Action::ReadPage | Action::Print) {
                    view.authorize(cx.engine)?;
                    if act.selection.is_some() {
                        return Err(ErrorCode::BadInput.into());
                    }
                }
                if matches!(act.action, Action::Print) {
                    let mut pages = act.print_pages;
                    if let Some(pages) = &mut pages {
                        if pages.is_empty()
                            || pages.len() > count as usize
                            || pages.iter().any(|n| !(1..=count).contains(n))
                        {
                            return Err(ErrorCode::BadInput.into());
                        }
                        pages.sort_unstable();
                        pages.dedup();
                    }
                    if view.print.is_some() {
                        return Err(ErrorCode::ResourceLimit.into());
                    }
                    (PreviewWork::Print(pages), ReplyTo::Print)
                } else if matches!(act.action, Action::ReadPage) {
                    let page = act
                        .page
                        .filter(|n| (1..=count).contains(n))
                        .ok_or(ErrorCode::BadInput)?;
                    return self.start(doc, PreviewWork::ReadPage(page), ReplyTo::ReadPage);
                } else if matches!(act.action, Action::Share)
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
                } else if (citing || matches!(act.action, Action::Highlight)) && view.labels.is_none() {
                    (PreviewWork::Labels(count), ReplyTo::Act(act))
                } else {
                    let turn = view.action(act, &mut cx)?;
                    return self.dispatch(doc, turn, ReplyTo::Cite, None);
                }
            }
            _ => return Err(ErrorCode::Usage.into()),
        };
        self.start(doc, work, reply)
    }

    fn open(&mut self, mut open: Open, cx: &mut Context<'_>) -> Result<Reply, EngineError> {
        static POOL: OnceLock<Option<PreviewPool>> = OnceLock::new();
        let Some(pool) = POOL.get_or_init(|| PreviewPool::new(std::env::current_exe().ok()?).ok()) else {
            return Err(unavailable());
        };
        let (target, title) = match open.target {
            // Only a file the person picked comes this way; a reference's own
            // file is asked for by its item and is never followed.
            Target::File { path } => {
                let path = PathBuf::from(path);
                let title = path.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
                (PreviewTarget::File(chosen::file(&path)?.into()), title)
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
        // The Library can have given the reference its PDF since the picker read it.
        // A peek stays with what the picker shows.
        if item.is_some() && open.peek.is_none() {
            let _ = cx.engine.refresh_committed(cx.settings);
        }
        let (printed, quote, handoff) = match (open.peek, open.handoff) {
            (Some(revision), handoff) => {
                let Some(ItemSelector::Id(id)) = &item else {
                    return Err(ErrorCode::BadInput.into());
                };
                if let Some(anchor) = handoff {
                    let peek = self.last_peek.as_ref().filter(|p| p.issued(id, revision, &anchor));
                    (None, None, Some(Box::new(peek.ok_or(ErrorCode::BadInput)?.clone())))
                } else {
                    let picker = cx.picker.as_ref().ok_or(ErrorCode::BadInput)?;
                    let (printed, quote) = picker.peek_location(revision, id)?;
                    (printed, quote, None)
                }
            }
            (None, Some(_)) => return Err(ErrorCode::BadInput.into()),
            (None, None) => (open.printed, None, None),
        };
        // The picker's own rows stay in the library it shows, whichever file
        // that was read from. Only another library is opened for the Reader.
        let from_picker = cx.picker.is_some()
            && match &item {
                Some(ItemSelector::Id(id)) => cx.engine.snapshot()?.resolve_record(id).is_some(),
                _ => false,
            };
        if from_picker {
            open.library_file = None;
        }
        // A reference added since the picker read its library is only in the saved one.
        let added_since = cx.picker.is_some()
            && !from_picker
            && open.peek.is_none()
            && open.library_file.is_none()
            && matches!(item, Some(ItemSelector::Id(_)));
        let mut view = View::default();
        if item.is_none() {
            view.links = std::mem::take(&mut cx.links);
            if let Some(file) = open.library_file.take() {
                view.links.selection = Some(LibrarySelection::file(file.into()));
            }
        } else if added_since || open.peek.is_none() && open.library_file.is_some() {
            view.explicit = Some(cx.engine.isolated()?);
            view.until_picked = added_since;
        }
        let view_kind = crate::LibraryView::app(open.library_file.is_some());
        let library = if item.is_some() && open.peek.is_none() {
            open.library_file
                .map(PathBuf::from)
                .map(crate::settings::LibrarySetting::Bibtex)
                .or(cx.library.take())
        } else {
            None
        };
        // A new Reader connection can have a saved Library but no linked
        // source. Peek already has the picker snapshot and must keep it.
        let load_saved =
            added_since || open.peek.is_none() && cx.picker.is_none() && matches!(item, Some(ItemSelector::Id(_)));
        let session = self.session.get_or_insert_with(|| pool.session(cx.engine));
        session.use_engine(view.explicit.as_ref().unwrap_or(cx.engine));
        let handle = session.view().map_err(|_| unavailable())?;
        self.next += 1;
        let doc = self.next;
        self.views.insert(doc, (handle, view));
        let work = PreviewWork::OpenConfigured {
            target,
            printed: printed.clone(),
            quote,
            library: (library.is_some() || load_saved).then(|| (cx.settings.to_owned(), library, view_kind)),
            profile: cx.profile.take(),
        };
        let result = self.start(
            doc,
            work,
            ReplyTo::Open {
                title,
                requested: printed,
                peek: open.peek,
                handoff,
            },
        );
        if result.is_err() {
            self.close(doc);
        }
        result
    }

    // A continuation keeps the original job number on the wire.
    fn dispatch(
        &mut self,
        doc: u64,
        turn: link::Turn,
        reply: ReplyTo,
        continuation: Option<u64>,
    ) -> Result<Reply, EngineError> {
        match turn {
            link::Turn::Ready(reply) => {
                let (_, view) = self.views.get_mut(&doc).ok_or(ErrorCode::NotFound)?;
                Ok(view.relabel(reply))
            }
            link::Turn::Work(task) => self.resume(doc, PreviewWork::Link(task), reply, continuation),
        }
    }

    /// Starts work that answers an earlier request under its own number.
    fn resume(
        &mut self,
        doc: u64,
        work: PreviewWork,
        reply: ReplyTo,
        continuation: Option<u64>,
    ) -> Result<Reply, EngineError> {
        let started = self.start(doc, work, reply)?;
        if let (Some(id), Reply::Started { job }) = (continuation, &started) {
            let pending = self.pending.remove(job).ok_or_else(unavailable)?;
            self.pending.insert(id, pending);
            return Ok(Reply::Started { job: id });
        }
        Ok(started)
    }

    fn start(&mut self, doc: u64, work: PreviewWork, reply: ReplyTo) -> Result<Reply, EngineError> {
        let (view, _) = self.views.get(&doc).ok_or(ErrorCode::NotFound)?;
        let ready = self.ready.clone();
        let wake = self.wake.clone().ok_or(ErrorCode::BadInput)?;
        let session = self.session.as_mut().ok_or_else(unavailable)?;
        // Join the worker, but keep completion and cancellation per request.
        let running = self
            .pending
            .values()
            .find(|p| p.doc == doc && matches!(p.reply, ReplyTo::Link(_)) && session.pending(p.job));
        let (id, job) = if matches!(reply, ReplyTo::Link(_))
            && let Some(p) = running
        {
            if matches!(&work, PreviewWork::Link(job) if job.restore_only()) {
                return Ok(Reply::Empty {});
            }
            if self.pending.len() >= jobs::MAX_JOBS {
                return Err(ErrorCode::ResourceLimit.into());
            }
            (session.next_id().map_err(|_| unavailable())?, p.job)
        } else {
            let job = session
                .start_notifying(*view, 1, work, move |id| {
                    ready.recover_lock().push(id);
                    wake();
                })
                .map_err(|_| unavailable())?;
            (job.id, job)
        };
        self.pending.insert(id, Pending { job, doc, reply });
        Ok(Reply::Started { job: id })
    }

    fn cancel(&mut self, id: u64) {
        if let Some(pending) = self.pending.remove(&id) {
            self.cancelled.push(id);
            if !self.pending.values().any(|p| p.job == pending.job)
                && let Some(session) = &mut self.session
            {
                session.cancel(pending.job);
            }
            if matches!(pending.reply, ReplyTo::Open { .. }) {
                self.close(pending.doc);
            }
        } else if let Some(doc) = self
            .views
            .iter()
            .find_map(|(doc, (_, view))| (view.opening == id && id != 0).then_some(*doc))
        {
            self.close(doc);
        } else {
            for (_, view) in self.views.values_mut() {
                if view.release(id) {
                    break;
                }
            }
        }
    }

    fn close(&mut self, doc: u64) {
        if let Some((view, _)) = self.views.remove(&doc) {
            if let Some(session) = &mut self.session {
                session.close(view);
            }
            self.pending.retain(|id, pending| {
                if pending.doc == doc {
                    self.cancelled.push(*id);
                    false
                } else {
                    true
                }
            });
        }
    }

    pub(crate) fn subscribe(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.wake = Some(wake);
    }

    pub(crate) fn ready(&mut self) -> Vec<u64> {
        let mut jobs = std::mem::take(&mut self.cancelled);
        for worker in std::mem::take(&mut *self.ready.recover_lock()) {
            jobs.extend(
                self.pending
                    .iter()
                    .filter_map(|(&id, p)| (p.job.id == worker).then_some(id)),
            );
        }
        jobs
    }

    pub(crate) fn finish(&mut self, id: u64, cx: &mut Context<'_>) -> Result<Reply, EngineError> {
        let Some(pending) = self.pending.remove(&id) else {
            return Ok(Reply::Cancelled {});
        };
        let session = self.session.as_mut().ok_or_else(unavailable)?;
        let mut tried = Tried::default();
        let result = if matches!(pending.reply, ReplyTo::Link(_)) && !session.pending(pending.job) {
            Ok(PreviewResult::NoLink)
        } else {
            session.finish(pending.job).and_then(|reply| {
                tried = reply.tried;
                reply.result
            })
        };
        if let (ReplyTo::Open { peek, handoff, .. }, Ok(PreviewResult::Opened(info))) = (&pending.reply, &result) {
            let source = &info.source;
            // A Peek still beside the picker belongs to the row it shows now.
            if handoff.is_none()
                && peek.is_some_and(|revision| {
                    !source
                        .reference
                        .as_ref()
                        .zip(cx.picker.as_ref())
                        .is_some_and(|(item, picker)| picker.peek_location(revision, item).is_ok())
                })
            {
                self.close(pending.doc);
                return Ok(Reply::Cancelled {});
            }
        }
        let (_, view) = self.views.get_mut(&pending.doc).ok_or(ErrorCode::NotFound)?;
        if let Err(error) = result {
            let word = failure(error);
            return match pending.reply {
                ReplyTo::Open { title, .. } => {
                    self.close(pending.doc);
                    Ok(Reply::Failure {
                        title: tried.title.take().unwrap_or(title),
                        message: self::word(word, &[]),
                        no_pdf: word == "preview-error-no-pdf",
                        recovery: recovery(tried, word),
                        retry: matches!(word, "preview-error-slow" | "preview-error-unavailable"),
                    })
                }
                _ => Ok(Reply::Failure {
                    title: String::new(),
                    message: self::word(word, &[]),
                    no_pdf: false,
                    recovery: None,
                    retry: false,
                }),
            };
        }
        let result = result.map_err(|_| unavailable())?;
        match (pending.reply, result) {
            (
                ReplyTo::Open {
                    requested,
                    peek,
                    handoff,
                    ..
                },
                PreviewResult::Opened(info),
            ) => {
                let source = &info.source;
                let remembered = cx
                    .places
                    .as_ref()
                    .and_then(|places| places.reader_place(&source.place_key(), &info.revision));
                view.offset = remembered.and_then(|(_, offset)| offset);
                if let Some(labels) = info.shown.clone() {
                    view.show(labels);
                }
                let (named, choose) = match requested.filter(|_| info.at.is_none()) {
                    Some(printed) => match view.go_to(&printed, info.pages) {
                        PreviewGoTo::Page { page } => (Some(page), None),
                        PreviewGoTo::Choose { value } => (None, Some(value)),
                    },
                    None => (info.at, None),
                };
                let remembered_place = remembered
                    .map(|(place, _)| place)
                    .filter(|place| (1..=info.pages).contains(&place.page));
                let at = named
                    .map(|page| PreviewPlace { page, y: 0 })
                    .or(remembered_place)
                    .unwrap_or(PreviewPlace { page: 1, y: 0 });
                let expanded = handoff.is_some();
                let handoff = handoff.filter(|peek| peek.anchor.revision == info.revision);
                let anchor = handoff.map(|peek| peek.anchor).unwrap_or_else(|| PreviewAnchor {
                    revision: info.revision.clone(),
                    place: info.hit.as_ref().map_or(at, |hit| hit.place),
                    quote: info.hit.as_ref().map(|hit| hit.snippet.clone()),
                    hit: info.hit.clone(),
                });
                if let (Some(picker), Some(item)) = (peek.filter(|_| !expanded), &source.reference) {
                    self.last_peek = Some(IssuedAnchor {
                        item: item.clone(),
                        picker,
                        anchor: anchor.clone(),
                    });
                }
                view.place = Some(anchor.place);
                if let Ok(first) = &info.first {
                    view.keep(first.clone());
                }
                let zotero = source
                    .reference
                    .clone()
                    .and_then(|id| {
                        Links::reveal(
                            view.explicit.as_ref().unwrap_or(cx.engine),
                            &id,
                            &Cancellation::default(),
                        )
                    })
                    .is_some();
                let reply = Reply::Open {
                    value: Box::new(Opened {
                        doc: pending.doc,
                        identity: source.identity.clone(),
                        handle_key: source.handle_key(&info.revision, view.links.key().as_ref()),
                        title: source.title.clone().unwrap_or_else(|| word("preview-window", &[])),
                        authors: source.authors.clone(),
                        year: source.year.clone(),
                        reference: source.reference.clone(),
                        link_label: source.reference.is_none().then(|| word("preview-link", &[])),
                        // Cite starts the link proposal for a loose PDF.
                        cite_enabled: true,
                        pages: info.pages,
                        first: info
                            .first
                            .as_ref()
                            .ok()
                            .and_then(|p| view.serve(p.page, info.pages).ok()),
                        anchor,
                        peek_open_label: peek.map(|_| word("preview-open-window", &[])),
                        zotero,
                        choose,
                    }),
                };
                view.opening = id;
                view.info = Some(info);
                Ok(reply)
            }
            (ReplyTo::Page, PreviewResult::Page(info)) => {
                let count = view.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
                let page = info.page;
                view.keep(info);
                view.serve(page, count).map(|value| Reply::Page { value })
            }
            (ReplyTo::Text, PreviewResult::Text(text)) => Ok(Reply::Text { value: text }),
            (ReplyTo::Tile, PreviewResult::Tile(tile)) => {
                // Leases are short-lived and independently released by a decoder.
                if view.leases.len() >= 32 {
                    return Err(ErrorCode::ResourceLimit.into());
                }
                let clip = tile.clip;
                let result = Reply::Tile {
                    value: PreviewTile {
                        path: tile.path().to_str().ok_or_else(unavailable)?.into(),
                        x: clip.x,
                        y: clip.y,
                        width: clip.width,
                        height: clip.height,
                        lease: id,
                    },
                };
                view.leases.insert(id, tile);
                Ok(result)
            }
            (ReplyTo::ShareRegion, PreviewResult::Tile(tile)) => view.export("bmp", |file| write_bitmap(file, &tile)),
            (ReplyTo::Outline, PreviewResult::Contents { entries, inferred }) => Ok(Reply::Outline {
                value: PreviewOutline { entries, inferred },
            }),
            (ReplyTo::Find { query, end }, PreviewResult::Inspected(pages)) => {
                let count = view.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
                let mut hits = Vec::new();
                for (info, text) in pages {
                    if let Some(text) = text.as_ref() {
                        find_page(&query, info.page, text, &mut hits);
                    }
                    view.keep(info);
                }
                Ok(Reply::Hits {
                    value: PreviewHits {
                        hits,
                        searched_pages: end,
                        done: end == count,
                    },
                })
            }
            (ReplyTo::Select(select), PreviewResult::Inspected(pages)) => {
                let mut selection = select_pages(id, &select, &pages);
                for (page, _) in pages {
                    view.keep(page);
                }
                if matches!(select.mode, Mode::Word | Mode::Line) && selection.rects.is_empty() {
                    view.selection = None;
                    return Ok(Reply::Empty {});
                }
                selection.pages = view.range(selection.first, selection.last).unwrap_or_default();
                let result = Reply::Selection {
                    value: PreviewSelection {
                        id,
                        text: selection.text.clone(),
                        rects_by_page: selection.rects.clone(),
                        pages: selection.pages.clone(),
                    },
                };
                view.selection = Some(selection);
                Ok(result)
            }
            (ReplyTo::ReadPage, PreviewResult::Reading(page, words, scan)) => {
                view.authorize(cx.engine)?;
                let scanned = words.is_none();
                let text = words.as_ref().map(|w| w.text.clone()).unwrap_or(scan);
                view.keep(page.clone());
                view.reading = Some(Reading { id, page, words });
                Ok(effect(Effect::Review { id, text, scanned }))
            }
            (ReplyTo::Print, PreviewResult::Print(file)) => {
                view.authorize(cx.engine)?;
                if view.print.is_some() {
                    return Err(ErrorCode::ResourceLimit.into());
                }
                let path = file.to_str().ok_or_else(unavailable)?.into();
                view.print = Some((id, file));
                Ok(effect(Effect::Print { path, lease: id }))
            }
            (ReplyTo::Cite, PreviewResult::Cited(reply, made)) => {
                view.cited(made, cx);
                Ok(view.relabel(*reply))
            }
            (ReplyTo::Cite, PreviewResult::NoLink) => Err(view.unlink()),
            (ReplyTo::Change, result) => view.finish_link(pending.doc, cx, result),
            (ReplyTo::Link(act), result) => {
                let reply = view.finish_link(pending.doc, cx, result)?;
                // Only the last waiter presents the dialog.
                if matches!(reply, Reply::Link { .. }) && self.pending.values().any(|p| p.job == pending.job) {
                    return Ok(Reply::Cancelled {});
                }
                if matches!(reply, Reply::Link { .. }) {
                    view.after_link = act.action.cites().then_some(act);
                    return Ok(reply);
                }
                if matches!(reply, Reply::Empty {}) && !matches!(act.action, Action::RestoreLink) {
                    // Restore skipped the library and PDF because there was no saved link.
                    let task = view.task(
                        view.info.as_ref().ok_or(ErrorCode::NotFound)?,
                        cx.settings,
                        link::Operation::Prepare { restore_only: false },
                    );
                    return self.dispatch(pending.doc, link::Turn::Work(task), ReplyTo::Link(act), Some(id));
                }
                if matches!(reply, Reply::Linked { .. }) && act.action.cites() {
                    if view.labels.is_none() {
                        let pages = view.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
                        return self.resume(pending.doc, PreviewWork::Labels(pages), ReplyTo::Act(act), Some(id));
                    }
                    let turn = view.action(act, cx)?;
                    return self.dispatch(pending.doc, turn, ReplyTo::Cite, Some(id));
                }
                Ok(reply)
            }
            (ReplyTo::GoTo(printed), PreviewResult::Shown(labels)) => {
                let count = view.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
                view.show(labels);
                Ok(Reply::GoTo {
                    value: view.go_to(&printed, count),
                })
            }
            (ReplyTo::Act(act), PreviewResult::Labels(labels)) => {
                view.labels = Some(labels);
                view.renumbered = true;
                let turn = view.action(act, cx)?;
                self.dispatch(pending.doc, turn, ReplyTo::Cite, Some(id))
            }
            _ => Err(ErrorCode::Internal.into()),
        }
    }
}

struct Reading {
    id: u64,
    page: PageInfo,
    words: Option<PageText>,
}

impl Reading {
    fn mark(&self, range: &contract::PreviewReview) -> Result<(String, Vec<PreviewSelectionPage>), EngineError> {
        let text = match (&self.words, &range.correction) {
            (Some(words), None) => &words.text,
            (None, Some(correction)) if correction.len() <= 256 * 1024 => correction,
            _ => return Err(ErrorCode::BadInput.into()),
        };
        let mut units = 0;
        let mut start = None;
        let mut end = None;
        for (index, c) in text.chars().chain(std::iter::once('\0')).enumerate() {
            if units == range.start {
                start = Some(index);
            }
            if units == range.end {
                end = Some(index);
                break;
            }
            units += c.len_utf16() as u32;
        }
        let (lo, hi) = start.zip(end).filter(|(a, b)| a < b).ok_or(ErrorCode::BadInput)?;
        let quote = text.chars().skip(lo).take(hi - lo).collect::<String>();
        let rects = if let Some(words) = &self.words {
            text_rects(words, lo, hi)
        } else {
            // The OCR helper returns a page, never inferred glyph positions.
            vec![PreviewRect {
                left: 0,
                top: 0,
                right: self.page.width,
                bottom: self.page.height,
            }]
        };
        Ok((
            quote,
            vec![PreviewSelectionPage {
                page: self.page.page,
                rects,
            }],
        ))
    }
}

impl PreviewSource {
    fn handle_key(&self, revision: &Fingerprint, link_source: Option<&Fingerprint>) -> Fingerprint {
        // The apps keep an open window whose key is the same. So the key holds all a citation from
        // it depends on: the PDF, its reference, and what the reference says. The rest of the
        // library may change. The file stamp checked by check_snapshot counts even for
        // byte-identical replacements.
        let stamp = self.stamp.map(|stamp| stamp.fingerprint());
        if self.selected.is_some() {
            return Fingerprint::of_bytes(
                format!(
                    "{}:{}:{}:{}:{}:{}",
                    self.identity.as_str(),
                    revision.as_str(),
                    stamp.as_ref().map_or("", Fingerprint::as_str),
                    self.cite.as_ref().map_or("", Fingerprint::as_str),
                    self.reference.as_ref().map_or("", |item| item.library.as_str()),
                    self.reference.as_ref().map_or("", |item| item.key.as_str()),
                )
                .as_bytes(),
            );
        }
        let key = format!(
            "{}:{}:{}:{}",
            self.identity.as_str(),
            revision.as_str(),
            stamp.as_ref().map_or("", Fingerprint::as_str),
            link_source.map_or("", Fingerprint::as_str),
        );
        Fingerprint::of_bytes(key.as_bytes())
    }
}

impl View {
    /// The open PDF, still the file that was opened and still its reference's.
    fn authorize(&self, engine: &Engine) -> Result<Arc<PreviewDocument>, EngineError> {
        let doc = self.info.as_ref().ok_or(ErrorCode::NotFound)?;
        check_snapshot(&doc.source)?;
        doc.current(self.explicit.as_ref().unwrap_or(engine))
    }

    /// What is done with a PDF uses what its reference says now.
    fn catch_up(&mut self, cx: &Context<'_>) {
        let reference = self.info.as_ref().and_then(|doc| doc.source.reference.as_ref());
        if self.until_picked
            && let (Some(reference), Ok(library)) = (reference, cx.engine.snapshot())
            && library.resolve_record(reference).is_some()
        {
            (self.explicit, self.until_picked) = (None, false);
        }
        // A library opened for this window alone has no one else to follow its file.
        if let Some(own) = &self.explicit {
            own.read_changed_files(&Cancellation::default());
        }
        let engine = self.explicit.as_ref().unwrap_or(cx.engine);
        // Another window can have deleted the reference from Ibis's own library.
        let _ = engine.refresh_committed(cx.settings);
        if let Some(doc) = &self.info
            && let Ok(now) = doc.current(engine)
        {
            self.info = Some(now);
        }
    }

    fn passage_action(&mut self, act: Act, cx: &Context<'_>) -> Result<Reply, EngineError> {
        self.authorize(cx.engine)?;
        let doc = &self.info.clone().ok_or(ErrorCode::NotFound)?;
        let mark = if matches!(act.action, Action::Highlight) {
            let id = act.selection.ok_or(ErrorCode::BadInput)?;
            let (quote, pages, scanned) = if let Some(range) = act.review {
                let reading = self
                    .reading
                    .as_ref()
                    .filter(|r| r.id == id)
                    .ok_or(ErrorCode::NotFound)?;
                let (quote, pages) = reading.mark(&range)?;
                (quote, pages, reading.words.is_none())
            } else {
                let selected = self
                    .selection
                    .as_ref()
                    .filter(|s| s.id == id)
                    .ok_or(ErrorCode::NotFound)?;
                (selected.text.clone(), selected.rects.clone(), false)
            };
            let first = pages.first().ok_or(ErrorCode::BadInput)?.page;
            let last = pages.last().ok_or(ErrorCode::BadInput)?.page;
            let printed = self.range(first, last);
            let mark = marks::Mark {
                quote,
                note: act.note.unwrap_or_default(),
                scanned,
            };
            Some(marks::Change::Add {
                mark,
                anchor: marks::Anchor { pages, printed },
            })
        } else {
            None
        };
        let paper = marks::Paper::of(doc);
        if let Some(mark) = mark
            && let Some(back) = marks::change(cx.settings, &paper, mark)?
        {
            self.undo = Some((back, "preview-undo-highlight"));
        }
        let list = self.listed(marks::read(cx.settings, &paper)?, doc.pages);
        let mut pages = Vec::new();
        let mut text = String::new();
        for mark in list.highlights {
            let title = mark.page.unwrap_or_else(|| word("preview-highlight-unplaced", &[]));
            text.push_str(&format!("## {title}\n\n"));
            if mark.scanned {
                text.push_str(&format!("*{}*\n\n", word("preview-recognized", &[])));
            }
            for line in mark.quote.lines() {
                text.push_str(&format!("> {}\n", markdown(line)));
            }
            if !mark.note.is_empty() {
                text.push_str(&format!("\n{}\n", markdown(&mark.note)));
            }
            text.push('\n');
            pages.extend(mark.places);
        }
        if matches!(act.action, Action::ExportPassages) && !text.is_empty() {
            return self.export("md", |file| file.write_all(text.as_bytes()));
        }
        if text.is_empty() {
            text = word("preview-empty-passages", &[]);
        }
        Ok(effect(Effect::Passages { pages, text }))
    }

    fn highlights(
        &mut self,
        change: Option<PreviewHighlightChange>,
        cx: &Context<'_>,
    ) -> Result<PreviewHighlights, EngineError> {
        use PreviewHighlightChange as Wire;
        self.catch_up(cx);
        let doc = &self.info.clone().ok_or(ErrorCode::NotFound)?;
        let paper = marks::Paper::of(doc);
        match change {
            None => {}
            Some(Wire::Undo {}) => {
                let (back, _) = self.undo.clone().ok_or(ErrorCode::NotFound)?;
                marks::change(cx.settings, &paper, back)?;
                self.undo = None;
            }
            Some(change) => {
                let (change, name) = match change {
                    Wire::EditNote { id, note, seen } => {
                        (marks::Change::Note { id, note, seen }, "preview-undo-highlight-note")
                    }
                    Wire::Delete { id, seen } => (marks::Change::Delete { id, seen }, "preview-undo-highlight-delete"),
                    Wire::Undo {} => return Err(ErrorCode::Internal.into()),
                };
                if let Some(back) = marks::change(cx.settings, &paper, change)? {
                    self.undo = Some((back, name));
                }
            }
        }
        Ok(self.listed(marks::read(cx.settings, &paper)?, doc.pages))
    }

    fn listed(&self, found: Vec<marks::Highlight>, count: u32) -> PreviewHighlights {
        let row = |found: marks::Highlight| {
            let places = found
                .anchor
                .as_ref()
                .map_or_else(Vec::new, |anchor| anchor.pages.clone());
            let page = found.anchor.map(|anchor| {
                let (first, last) = (places[0].page, places[places.len() - 1].page);
                let index = if first == last {
                    first.to_string()
                } else {
                    format!("{first}–{last}")
                };
                // What the page shows now, or what it showed when it was marked.
                match self.range(first, last).or(anchor.printed) {
                    Some(printed) => word(
                        "reader-indicator",
                        &[("printed", &printed), ("index", &index), ("count", &count.to_string())],
                    ),
                    None => word("preview-pdf-page", &[("page", &index)]),
                }
            });
            PreviewHighlight {
                id: found.id,
                owner: PreviewHighlightOwner::Ibis,
                quote: found.mark.quote,
                note: found.mark.note,
                scanned: found.mark.scanned,
                page,
                places,
            }
        };
        PreviewHighlights {
            highlights: found.into_iter().map(row).collect(),
            undo: self.undo.as_ref().map(|(_, name)| word(name, &[])),
        }
    }

    fn release(&mut self, id: u64) -> bool {
        if self.print.as_ref().is_some_and(|(lease, _)| *lease == id) {
            self.print = None;
            return true;
        }
        self.leases.remove(&id).is_some()
    }

    /// The number printed on `page`: from the PDF, else as a person read it,
    /// else counted from a page a person read. What a page shows is what citing it writes.
    fn label(&self, page: u32) -> Option<String> {
        let own = self.own_label(page);
        let listed = match &self.labels {
            Some(labels) => labels.get((page - 1) as usize).cloned().flatten(),
            None => own.and_then(citable_label),
        };
        listed.or_else(|| self.confirmed.get(&page).cloned()).or_else(|| {
            // Counting would guess in a PDF that numbers its own pages.
            if own.is_some() || self.labels.as_ref().is_some_and(|labels| !labels.is_empty()) {
                return None;
            }
            self.offset
                .map(|offset| i64::from(page) + i64::from(offset))
                .filter(|n| (1..=100_000).contains(n))
                .map(|n| n.to_string())
        })
    }

    /// The label the PDF itself gives `page`, whether or not a citation can carry it.
    fn own_label(&self, page: u32) -> Option<&str> {
        let listed = || self.shown.as_ref()?.get((page - 1) as usize)?.as_deref();
        self.pages
            .get(&page)
            .and_then(|info| info.label.as_deref())
            .or_else(listed)
    }

    /// Where a printed page number leads. A label on several pages names none
    /// for a citation, but a person can still choose among them.
    fn go_to(&self, printed: &str, count: u32) -> PreviewGoTo {
        let printed = printed.trim();
        let wanted = printed.to_lowercase();
        // What the pages show, and the numbers a person gave or that count from them.
        let mut pages: BTreeSet<u32> = pages_shown(self.shown.as_deref().unwrap_or_default(), printed).collect();
        pages.extend((1..=count).filter(|page| self.label(*page).is_some_and(|label| label.to_lowercase() == wanted)));
        let mut pages: Vec<u32> = pages.into_iter().collect();
        let message = match pages[..] {
            [page] => return PreviewGoTo::Page { page },
            [] => {
                pages.extend(printed.parse().ok().filter(|page| (1..=count).contains(page)));
                word("preview-no-printed-page", &[("page", printed)])
            }
            _ => word("preview-several-printed-pages", &[("page", printed)]),
        };
        let choices = pages.into_iter().map(|page| PreviewPageChoice {
            page,
            label: word("preview-go-to-pdf-page", &[("page", &page.to_string())]),
        });
        let value = PreviewPageChoices {
            message,
            choices: choices.collect(),
        };
        PreviewGoTo::Choose { value }
    }

    /// Keeps a page that was read. A label it shares changes how those pages show.
    fn keep(&mut self, info: PageInfo) {
        if let Some(label) = &info.label {
            self.share(info.page, label);
        }
        self.pages.insert(info.page, info);
    }

    fn share(&mut self, page: u32, label: &str) {
        let pages = self.labeled.entry(label.to_owned()).or_default();
        self.renumbered |= pages.insert(page) && pages.len() > 1;
    }

    /// Keeps the number every page shows.
    fn show(&mut self, labels: Vec<Option<String>>) {
        for (page, label) in (1..).zip(&labels) {
            if let Some(label) = label {
                self.share(page, label);
            }
        }
        self.shown = Some(labels);
    }

    /// Answers with a page, and keeps what the window now shows for it.
    fn serve(&mut self, page: u32, count: u32) -> Result<PreviewPageReply, EngineError> {
        let info = self.pages.get(&page).ok_or(ErrorCode::NotFound)?;
        let reply = self.page(info, count);
        self.served.insert(page, reply.clone());
        Ok(reply)
    }

    fn page(&self, info: &PageInfo, count: u32) -> PreviewPageReply {
        let label = self.label(info.page);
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
        let also = info.label.as_ref().and_then(|label| self.labeled.get(label));
        if let Some(other) = also.and_then(|pages| pages.iter().find(|other| **other != info.page)) {
            indicator.push_str(&word("preview-page-duplicate", &[("page", &other.to_string())]));
        }
        let description = match &label {
            None => String::new(),
            Some(label) if info.label.as_deref().and_then(citable_label).as_ref() == Some(label) => {
                word("preview-page-pdf-label", &[])
            }
            Some(_) => word("preview-page-confirmed-label", &[]),
        };
        PreviewPageReply {
            page: info.page,
            width: info.width,
            height: info.height,
            rotation: info.rotation,
            label,
            through: self
                .cited_from
                .filter(|start| *start != info.page)
                .and_then(|start| self.range(start, info.page)),
            indicator,
            description,
        }
    }

    /// Keeps the place on this device, and the number a person read off `page`.
    fn remember(&mut self, page: u32, printed: Option<String>, cx: &mut Context<'_>) {
        if let Some(label) = &printed {
            self.offset = crate::picker::pdf_places::learned_offset(page, label).or(self.offset);
            self.confirmed.insert(page, label.clone());
            self.renumbered = true;
        }
        let (Some(info), Some(places)) = (&self.info, &cx.places) else {
            return;
        };
        let request = PickerPdfPlaceRequest {
            key: info.source.place_key(),
            page,
            printed: printed.map(|label| PickerPrintedPage { page, label }),
        };
        let labeled = self
            .pages
            .get(&page)
            .and_then(|p| p.label.as_deref())
            .and_then(citable_label)
            .is_some();
        let current = self.place.unwrap_or(PreviewPlace { page, y: 0 });
        if places
            .remember_reader(&request, labeled, &info.revision, current)
            .is_ok()
            && let Some(picker) = cx.picker.as_mut()
        {
            picker.forget_file_pages();
        }
    }

    /// The number a citation of `page` gives it. The PDF's own number stays.
    fn learned(&self, page: u32, pages: &Locator) -> Option<String> {
        let own = self.labels.as_ref().map_or_else(
            || self.own_label(page).and_then(citable_label),
            |labels| labels.get((page - 1) as usize).cloned().flatten(),
        );
        citable_label(pages.value.trim())
            .filter(|label| own.is_none() && pages.term == LocatorTerm::Page && !spans(label))
            .filter(|label| self.label(page).as_ref() != Some(label))
    }

    /// Only a citation that was made changes a number, or is one to cite through from.
    fn cited(&mut self, made: Made, cx: &mut Context<'_>) {
        if let Some((page, label)) = made.learned {
            self.remember(page, Some(label), cx);
        }
        // Nothing continues from a page without a number.
        if let Some(start) = made.start {
            self.renumbered = true;
            self.cited_from = self.label(start).is_some().then_some(start);
        }
    }

    /// Sends every page the window shows with an old number or range, whatever changed it.
    fn relabel(&mut self, mut reply: Reply) -> Reply {
        let pages = self
            .selection
            .as_ref()
            .map(|s| self.range(s.first, s.last).unwrap_or_default());
        if let (Reply::Effect { selected, .. }, Some(selection), Some(pages)) = (&mut reply, &mut self.selection, pages)
            && selection.pages != pages
        {
            selection.pages.clone_from(&pages);
            *selected = Some(pages);
        }
        if let Reply::Effect { relabeled, .. } = &mut reply
            && std::mem::take(&mut self.renumbered)
            && let Some(count) = self.info.as_ref().map(|info| info.pages)
        {
            for (page, then) in &self.served {
                let now = self.pages.get(page).map(|info| self.page(info, count));
                relabeled.extend(now.filter(|now| now != then));
            }
            self.served
                .extend(relabeled.iter().map(|page| (page.page, page.clone())));
        }
        reply
    }

    /// The printed pages from one page through another, in either order.
    fn range(&self, one: u32, other: u32) -> Option<String> {
        self.range_with(one, other, None)
    }

    fn range_with(&self, one: u32, other: u32, learned: Option<&(u32, String)>) -> Option<String> {
        let label = |page| match learned {
            Some((known, label)) if *known == page => Some(label.clone()),
            _ => self.label(page),
        };
        let first = label(one.min(other))?;
        if one == other {
            return Some(first);
        }
        Some(format!("{first}–{}", label(one.max(other))?))
    }

    fn export(
        &self,
        extension: &str,
        save: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
    ) -> Result<Reply, EngineError> {
        let name = if extension == "md" {
            format!("{}.md", word("preview-passages", &[]))
        } else {
            format!("Selection.{extension}")
        };
        let path = crate::service::reading::stage_export(&name, save)?;
        Ok(effect(Effect::File {
            path: path.to_str().ok_or_else(unavailable)?.into(),
            name,
        }))
    }

    /// The link no longer holds, so the next Cite asks.
    fn unlink(&mut self) -> EngineError {
        self.linked = None;
        if let Some(info) = &mut self.info {
            Arc::make_mut(info).source.reference = None;
        }
        links::changed()
    }

    #[cfg(test)]
    fn act(&mut self, act: Act, cx: &mut Context<'_>) -> Result<Reply, EngineError> {
        match self.action(act, cx)? {
            link::Turn::Ready(reply) => Ok(reply),
            link::Turn::Work(task) => {
                match task.run(cx.engine, &Cancellation::default(), Instant::now() + OPEN_TIME, || None)? {
                    PreviewResult::Cited(reply, _) => Ok(*reply),
                    PreviewResult::NoLink => Err(self.unlink()),
                    _ => unreachable!(),
                }
            }
        }
    }

    fn action(&mut self, act: Act, cx: &mut Context<'_>) -> Result<link::Turn, EngineError> {
        self.catch_up(cx);
        let ready = |reply| Ok(link::Turn::Ready(reply));
        let page = act.page.or_else(|| self.place.map(|p| p.page)).unwrap_or(1);
        let info = self.info.as_ref().ok_or(ErrorCode::NotFound)?;
        let engine = self.explicit.as_ref().unwrap_or(cx.engine);
        if matches!(
            act.action,
            Action::Highlight | Action::Passages | Action::ExportPassages
        ) {
            return self.passage_action(act, cx).map(link::Turn::Ready);
        }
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
            Action::RestoreLink
            | Action::LinkReference
            | Action::Resume
            | Action::Print
            | Action::ReadPage
            | Action::Highlight
            | Action::Passages
            | Action::ExportPassages => {
                return Err(ErrorCode::BadInput.into());
            }
            Action::Copy => {
                return ready(effect(Effect::Copy {
                    text: selection.ok_or(ErrorCode::BadInput)?.text.clone(),
                    html: None,
                    rtf: None,
                }));
            }
            Action::Open | Action::Share => {
                if matches!(act.action, Action::Share)
                    && let Some(selection) = selection
                {
                    let text = selection.text.clone();
                    return if text.is_empty() {
                        ready(effect(Effect::None {}))
                    } else {
                        self.export("txt", |file| file.write_all(text.as_bytes()))
                            .map(link::Turn::Ready)
                    };
                }
                if matches!(act.action, Action::Share) {
                    let path = crate::service::reading::stage_share(engine, &info.source, &info.revision)?;
                    return ready(effect(Effect::File {
                        name: path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .ok_or_else(unavailable)?
                            .into(),
                        path: path.to_str().ok_or_else(unavailable)?.into(),
                    }));
                }
                if let Ok(path) = std::fs::canonicalize(&info.source.path)
                    && let Ok(uri) = url::Url::from_file_path(&path)
                {
                    return ready(effect(Effect::Uri { uri: uri.into() }));
                }
                return ready(effect(Effect::None {}));
            }
            Action::Zotero => {
                let uri = match &self.linked {
                    Some(binding) => binding.zotero.clone(),
                    None => info
                        .source
                        .reference
                        .clone()
                        .and_then(|id| Links::reveal(engine, &id, &Cancellation::default())),
                };
                return ready(effect(uri.map_or(Effect::None {}, |uri| Effect::Uri { uri })));
            }
            Action::Cite | Action::CiteThrough | Action::CopyWithCitation => {}
        }
        let item = info.source.reference.clone().ok_or(ErrorCode::BadInput)?;
        let (first, last) = selection.map_or((page, page), |selection| (selection.first, selection.last));
        let quotes = matches!(act.action, Action::CopyWithCitation);
        let typed = act.pages.as_ref().and_then(PreviewPageField::typed);
        let typed = match typed.filter(|typed| !typed.is_empty()) {
            None => typed.map(|_| None),
            Some(typed) => match read_field(LocatorTerm::Page, typed) {
                // A quotation is found again by its page, not by a chapter.
                Ok(pages) if !quotes || pages.term == LocatorTerm::Page => Some(Some(pages)),
                _ => return ready(refused("preview-page-not-citable")),
            },
        };
        let learned = typed
            .iter()
            .flatten()
            .filter(|_| first == last)
            .find_map(|pages| Some((first, self.learned(first, pages)?)));
        let printed = |pages: String| Locator {
            term: LocatorTerm::Page,
            value: pages,
        };
        // Each further "through" keeps the start, so 2 through 5 and then 8
        // is 2 through 8. With nothing cited yet, this page is the start.
        let (start, locator) = if matches!(act.action, Action::CiteThrough) {
            let from = self.cited_from.unwrap_or(page);
            (from, self.range_with(from, page, learned.as_ref()).map(printed))
        } else {
            let known = || self.range(first, last).map(printed);
            (first, typed.clone().unwrap_or_else(known))
        };
        // Only a person can say that a citation has no page, and a quotation needs one.
        let alone = matches!(act.action, Action::Cite) && matches!(typed, Some(None));
        if locator.is_none() && !alone {
            return ready(refused("reader-printed-tip"));
        }
        self.authorize(cx.engine)?;
        let made = Made {
            start: (!quotes).then_some(start),
            learned,
        };
        if self.explicit.is_none()
            && info.source.selected.is_some()
            && !quotes
            && let Some(picker) = &mut cx.picker
        {
            picker.stage_preview(cx.engine, &item, locator)?;
            self.cited(made, cx);
            return ready(effect(Effect::Added {}));
        }
        let request = CitationRequest {
            strict: true,
            form: CitationForm::Normal,
            keep_order: false,
            output: cx.output.clone().unwrap_or_else(default_output),
            items: vec![CitationItem {
                item,
                locator,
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
        let quote = selection.filter(|_| quotes).map(|s| format!("“{}”", s.text.trim()));
        if info.source.selected.is_none() {
            let binding = self.linked.clone().ok_or_else(links::changed)?;
            return Ok(link::Turn::Work(self.task(
                info,
                cx.settings,
                link::Operation::Cite(Box::new(request), quote, binding, made),
            )));
        }
        let reply = copy_citation(engine, &request, quote, &Cancellation::default())?;
        self.cited(made, cx);
        Ok(link::Turn::Ready(reply))
    }
}

fn copy_citation(
    engine: &Engine,
    request: &CitationRequest,
    quote: Option<String>,
    cancel: &Cancellation,
) -> Result<Reply, EngineError> {
    let cite = engine.cite(request, cancel)?;
    if let Some(quote) = quote {
        let text = format!("{quote} {}", cite.text);
        let html = cite.html.map(|citation| format!("{} {citation}", escape_html(&quote)));
        let rtf = cite.rtf.and_then(|citation| quote_rtf(&quote, &citation));
        return Ok(effect(Effect::Copy { text, html, rtf }));
    }
    Ok(effect(Effect::Copy {
        text: cite.text,
        html: cite.html,
        rtf: cite.rtf,
    }))
}

/// Whether a typed number is several pages: `12-15` and `xii-xv`, not `A-3`.
fn spans(label: &str) -> bool {
    let kind = |side: &str| side.chars().next().map(char::is_numeric);
    label
        .split_once('-')
        .is_some_and(|(from, to)| kind(from).is_some() && kind(from) == kind(to))
}

/// The page field needs another value.
fn refused(problem: &str) -> Reply {
    effect(Effect::Page {
        problem: word(problem, &[]),
    })
}

fn effect(value: Effect) -> Reply {
    Reply::Effect {
        value,
        relabeled: Vec::new(),
        selected: None,
    }
}

fn default_output() -> OutputSpec {
    OutputSpec::Csl {
        style: DEFAULT_STYLE.to_owned(),
    }
}

/// What opens instead of the PDF that was tried: Zotero, which keeps its own
/// files; the PDF in the person's own app; or, for one that is not there, the
/// reference's web page or the library file that names it.
fn recovery(tried: Tried, error: &str) -> Option<PreviewRecovery> {
    let link = |label, uri: Option<String>| {
        uri.map(|uri| PreviewRecovery {
            label: word(label, &[]),
            uri,
        })
    };
    let file = |label, path: Option<PathBuf>| link(label, Some(url::Url::from_file_path(path?).ok()?.into()));
    link("preview-open-zotero", tried.zotero).or_else(|| match error {
        "preview-error-no-pdf" => None,
        "preview-error-missing" => {
            link("picker-row-open-link", tried.web).or_else(|| file("preview-open-library-file", tried.library_file))
        }
        _ => file("preview-open-elsewhere", tried.file),
    })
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

fn markdown(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\n', "<br>")
}

pub(super) fn quote_hit(page: u32, text: &PageText, quote: &str) -> Option<PreviewHit> {
    let quote = quote.trim();
    if quote.is_empty() {
        return None;
    }
    let start = text.text.find(quote)?;
    let first = text.text[..start].chars().count();
    let rects = text_rects(text, first, first + quote.chars().count());
    let y = rects.first()?.top;
    Some(PreviewHit {
        place: PreviewPlace { page, y },
        rects,
        snippet: quote.into(),
    })
}

/// Keep disjoint lines in PDFium's reading order, including rotated columns.
fn text_rects(words: &PageText, lo: usize, hi: usize) -> Vec<PreviewRect> {
    let bounds = |start: usize, end: usize| {
        words
            .chars
            .get(start..end)?
            .iter()
            .filter_map(|c| c.rect)
            .reduce(PreviewRect::union)
    };
    if words.runs.is_empty() {
        return bounds(lo, hi).into_iter().collect();
    }
    words
        .runs
        .iter()
        .filter_map(|run| bounds(lo.max(run.start as usize), hi.min(run.end as usize)))
        .collect()
}

fn find_page(query: &str, page: u32, words: &PageText, hits: &mut Vec<PreviewHit>) {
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
        let rects = text_rects(words, mapping[start], mapping[end - 1] + 1);
        let y = rects.first().map_or(0, |r| r.top);
        hits.push(PreviewHit {
            place: PreviewPlace { page, y },
            rects,
            snippet: snippet.into(),
        });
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

/// Whether a click at this point means this character, not the blank paper around it.
fn beside(rect: PreviewRect, point: Point) -> bool {
    let reach = (rect.bottom - rect.top) / 2;
    (rect.left - reach..=rect.right + reach).contains(&point.x)
        && (rect.top - reach..=rect.bottom + reach).contains(&point.y)
}

/// The character, word or line around one character, as a half-open range of characters.
fn unit(text: &str, mode: Mode, index: usize) -> (usize, usize) {
    let around = |pieces: &mut dyn Iterator<Item = &str>| {
        let mut start = 0;
        for piece in pieces {
            let end = start + piece.chars().count();
            if index < end {
                return (start, end);
            }
            start = end;
        }
        (index, index + 1)
    };
    match mode {
        Mode::Word => around(&mut text.split_word_bounds()),
        Mode::Line => around(&mut text.split_inclusive('\n')),
        Mode::Text | Mode::Region => (index, index + 1),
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
            Mode::Text | Mode::Word | Mode::Line => {
                let Some(words) = words else {
                    continue;
                };
                let clicked = !matches!(select.mode, Mode::Text);
                let near = |point: Point| {
                    words
                        .chars
                        .iter()
                        .zip(words.text.chars())
                        .enumerate()
                        .filter_map(|(index, (c, character))| {
                            let rect = c
                                .rect
                                .filter(|r| !clicked || (!character.is_whitespace() && beside(*r, point)));
                            rect.map(|r| {
                                let dx = i64::from(point.x) - i64::from(r.left + (r.right - r.left) / 2);
                                let dy = i64::from(point.y) - i64::from(r.top + (r.bottom - r.top) / 2);
                                (index, dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)))
                            })
                        })
                        .min_by_key(|(_, distance)| *distance)
                        .map(|(index, _)| index)
                };
                let index = |point: Option<Point>, edge: usize| match point {
                    Some(point) => near(point).or((!clicked).then_some(edge)),
                    None => Some(edge),
                };
                let (Some(first), Some(last)) = (index(start, 0), index(end, words.chars.len().saturating_sub(1)))
                else {
                    continue;
                };
                let (lo, hi) = (first.min(last), first.max(last));
                let (lo, hi) = (
                    unit(&words.text, select.mode, lo).0,
                    unit(&words.text, select.mode, hi).1,
                );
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
                text_rects(words, lo, hi)
            }
        };
        if matches!(select.mode, Mode::Region) && start.is_some() && end.is_some() {
            region = selected
                .first()
                .copied()
                .filter(|rect| rect.left < rect.right && rect.top < rect.bottom);
        }
        if !selected.is_empty() {
            rects.push(PreviewSelectionPage {
                page: n,
                rects: selected,
            });
        }
    }
    Selection {
        id,
        text: text.join("\n"),
        first: select.from.page,
        last: select.to.page,
        pages: String::new(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::LibraryId;
    use serde_json::json;

    #[test]
    fn reader_handle_key_tracks_the_authorized_snapshot() {
        let root = crate::test_support::scratch().unwrap();
        let file = root.path().join("atlas.pdf");
        std::fs::write(&file, b"%PDF-invented").unwrap();
        let (mut source, revision, _) = Engine::new()
            .unwrap()
            .preview_snapshot(PreviewTarget::File(file), &Cancellation::default())
            .unwrap();
        source.reference = Some(ItemRef {
            library: LibraryId::digest(b"invented"),
            key: "atlas".into(),
        });
        source.selected = Some(Fingerprint::of_bytes(b"attachment"));
        source.library_revision = Some(Fingerprint::of_bytes(b"first"));
        let key = source.handle_key(&revision, None);
        source.title = Some("Atlas".into());
        assert_eq!(key, source.handle_key(&revision, None));
        assert_ne!(key, source.handle_key(&Fingerprint::of_bytes(b"new bytes"), None));
        // The library can change elsewhere while the PDF stays open.
        source.library_revision = Some(Fingerprint::of_bytes(b"second"));
        assert_eq!(key, source.handle_key(&revision, None));
        let said = source.cite.replace(Fingerprint::of_bytes(b"corrected"));
        assert_ne!(key, source.handle_key(&revision, None));
        source.cite = said;
        source.reference.as_mut().unwrap().key = "map".into();
        assert_ne!(key, source.handle_key(&revision, None));
        source.reference.as_mut().unwrap().key = "atlas".into();
        let stamp = source.stamp.take();
        assert_ne!(key, source.handle_key(&revision, None));
        source.stamp = stamp;
        source.identity = Fingerprint::of_bytes(b"other attachment");
        assert_ne!(key, source.handle_key(&revision, None));
    }

    #[test]
    fn text_find_treats_page_prefix_as_document_text() {
        let rect = PreviewRect {
            left: 12_000,
            top: 32_000,
            right: 90_000,
            bottom: 44_000,
        };
        let text = PageText {
            text: "See page 17".into(),
            chars: vec![
                PreviewChar {
                    rect: Some(rect),
                    font_size: 12000
                };
                11
            ],
            runs: vec![],
        };
        let mut hits = Vec::new();
        find_page("page 17", 2, &text, &mut hits);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].place, PreviewPlace { page: 2, y: rect.top });
        assert_eq!(hits[0].rects, [rect]);
    }

    #[test]
    fn reading_and_scan_review_save_only_selected_text_on_the_authorized_revision() {
        let root = crate::test_support::scratch().unwrap();
        let engine = Engine::new().unwrap();
        let settings = root.path().join("settings.json");
        let mut cx = Context {
            engine: &engine,
            settings: &settings,
            picker: None,
            places: None,
            library: None,
            links: Default::default(),
            profile: None,
            output: None,
            output_locale: None,
        };
        let path = root.path().join("invented.pdf");
        let bytes = b"%PDF-1.7\ninvented";
        std::fs::write(&path, bytes).unwrap();
        let open = |path: &std::path::Path| {
            let (source, revision, _) = engine
                .preview_snapshot(PreviewTarget::File(path.into()), &Cancellation::default())
                .unwrap();
            View {
                info: Some(Arc::new(PreviewDocument {
                    source,
                    revision,
                    pages: 10_000,
                    first: Err(RenderError::Page),
                    at: None,
                    hit: None,
                    shown: None,
                })),
                ..View::default()
            }
        };
        let mut view = open(&path);
        let last = PageInfo {
            page: 10000,
            width: 600_000,
            height: 800_000,
            rotation: 0,
            label: Some("xiv".into()),
        };
        let rect = PreviewRect {
            left: 25,
            top: 32,
            right: 80,
            bottom: 60,
        };
        let words = PageText {
            text: "a🦆z".into(),
            chars: [None, Some(rect), None]
                .map(|rect| PreviewChar { rect, font_size: 12 })
                .into(),
            runs: vec![],
        };
        view.reading = Some(Reading {
            id: 22,
            page: last.clone(),
            words: Some(words),
        });
        let mut labels = vec![None; 10000];
        labels[9999] = last.label.clone();
        view.labels = Some(labels);
        let highlight = |id, end, correction: Option<&str>| {
            decode(serde_json::json!({"doc":1,"action":"highlight","selection":id,"note":"[local](file:///bad)","review":{"start":1,"end":end,"correction":correction}})).unwrap()
        };
        for bad in [
            highlight(21, 3, None),
            highlight(22, 2, None),
            highlight(22, 3, Some("fake")),
        ] {
            assert!(view.act(bad, &mut cx).is_err());
        }
        for _ in 0..2 {
            let Reply::Effect {
                value: Effect::Passages { pages, text },
                ..
            } = view.act(highlight(22, 3, None), &mut cx).unwrap()
            else {
                panic!()
            };
            assert_eq!(pages.len(), 1, "the same words marked twice are one highlight");
            assert_eq!(pages[0].rects, [rect]);
            assert!(text.contains("xiv") && text.contains("10000") && text.contains("> 🦆"));
            assert!(!text.contains("](file:"));
        }
        view.reading = Some(Reading {
            id: 23,
            page: last,
            words: None,
        });
        assert!(view.act(highlight(23, 3, None), &mut cx).is_err());
        view.act(highlight(23, 5, Some(" proof")), &mut cx).unwrap();
        let mut other = open(&path);
        let request = |action| decode(serde_json::json!({"doc":1,"action":action})).unwrap();
        let Reply::Effect {
            value: Effect::File { path: md, .. },
            ..
        } = other.act(request("export-passages"), &mut cx).unwrap()
        else {
            panic!()
        };
        let text = std::fs::read_to_string(md).unwrap();
        assert!(text.contains("proo") && text.contains("🦆") && !text.contains("invented.pdf"));
        let list = |view: &mut View, change: Option<Value>, cx: &Context<'_>| {
            let change = change.map(|change| serde_json::from_value(change).unwrap());
            view.highlights(change, cx)
        };
        let quotes = |list: &PreviewHighlights| list.highlights.iter().map(|h| h.quote.clone()).collect::<Vec<_>>();
        // The same PDF moved elsewhere shows the same highlights.
        let twin = root.path().join("twin.pdf");
        std::fs::write(&twin, bytes).unwrap();
        let mut moved = open(&twin);
        let all = list(&mut moved, None, &cx).unwrap();
        assert_eq!((quotes(&all).len(), all.undo.as_deref()), (2, None));

        let id = &all.highlights[0].id;
        let edited = json!({"kind":"edit-note","id":id,"note":"Kept","seen":all.highlights[0].note});
        let shown = list(&mut moved, Some(edited), &cx).unwrap();
        assert_eq!(shown.highlights[0].note, "Kept");
        assert_eq!(shown.undo.as_deref(), Some("Undo Edit Note"));
        let shown = list(&mut moved, Some(json!({"kind":"undo"})), &cx).unwrap();
        assert_eq!((shown.highlights, shown.undo), (all.highlights.clone(), None));
        let deleted = json!({"kind":"delete","id":id,"seen":all.highlights[0].note});
        let shown = list(&mut moved, Some(deleted.clone()), &cx).unwrap();
        assert_eq!(quotes(&shown).len(), 1);
        // Another window can have deleted it first.
        assert_eq!(
            list(&mut view, Some(deleted), &cx).unwrap_err().code,
            ErrorCode::NotFound
        );
        let shown = list(&mut moved, Some(json!({"kind":"undo"})), &cx).unwrap();
        assert_eq!(shown.highlights, all.highlights);
        assert!(list(&mut moved, Some(json!({"kind":"undo"})), &cx).is_err());

        // A changed PDF says what was marked in it, and draws nothing.
        std::fs::write(&path, b"%PDF-replaced").unwrap();
        assert!(view.authorize(&engine).is_err());
        let mut replaced = open(&path);
        let unplaced = list(&mut replaced, None, &cx).unwrap().highlights;
        assert_eq!(unplaced.len(), 2);
        assert!(unplaced.iter().all(|h| h.places.is_empty() && h.page.is_none()));
        let Reply::Effect {
            value: Effect::Passages { pages, text },
            ..
        } = replaced.act(request("passages"), &mut cx).unwrap()
        else {
            panic!()
        };
        assert!(pages.is_empty() && text.contains("another version") && text.contains("🦆"));
    }

    #[test]
    fn a_library_passage_and_the_reader_cite_the_printed_label_after_reopen() {
        let root = crate::test_support::scratch().unwrap();
        let settings = root.path().join("settings.json");
        let bib = root.path().join("voyage.bib");
        std::fs::write(
            &bib,
            "@book{tide,title={Wind},author={Vale, Ada},year={2026},file={:sea.pdf:PDF}}",
        )
        .unwrap();
        let pdf = root.path().join("sea.pdf");
        std::fs::write(&pdf, b"%PDF-1.7\ninvented").unwrap();
        let cancel = Cancellation::default();
        let open = || {
            let engine = Engine::new()
                .unwrap()
                .without_file_watches()
                .with_online_settings(settings.clone());
            engine.open_file_id(&bib, &cancel).unwrap();
            engine
        };
        let engine = open();
        let target = PreviewTarget::Item {
            item: ItemSelector::Key("tide".into()),
            attachment: None,
        };
        let (source, revision, _) = engine.preview_snapshot(target, &cancel).unwrap();
        let mut view = View {
            info: Some(Arc::new(PreviewDocument {
                source,
                revision,
                pages: 3,
                first: Err(RenderError::Page),
                at: None,
                hit: None,
                shown: None,
            })),
            labels: Some(vec![None, None, Some("xiv".into())]),
            selection: Some(Selection {
                id: 4,
                text: "North wind".into(),
                first: 3,
                last: 3,
                region: None,
                pages: String::new(),
                rects: vec![PreviewSelectionPage {
                    page: 3,
                    rects: vec![PreviewRect {
                        left: 1,
                        top: 10,
                        right: 50,
                        bottom: 90,
                    }],
                }],
            }),
            ..View::default()
        };
        let mut cx = Context {
            engine: &engine,
            settings: &settings,
            picker: None,
            places: None,
            library: None,
            links: Default::default(),
            profile: None,
            output: None,
            output_locale: None,
        };
        let act = |name, page| decode(serde_json::json!({"doc":1,"action":name,"page":page})).unwrap();
        assert!(matches!(
            view.act(act("cite", 2), &mut cx).unwrap(),
            Reply::Effect {
                value: Effect::Page { .. },
                ..
            }
        ));
        let Reply::Effect {
            value: Effect::Copy { text, .. },
            ..
        } = view.act(act("cite", 3), &mut cx).unwrap()
        else {
            panic!()
        };
        assert!(text.contains("xiv"), "{text}");
        let highlight =
            decode(serde_json::json!({"doc":1,"action":"highlight","selection":4,"note":"Check wind"})).unwrap();
        view.act(highlight, &mut cx).unwrap();
        let list = || {
            open()
                .highlights(
                    &crate::request::HighlightsRequest {
                        item: ItemSelector::Key("tide".into()),
                        style: None,
                        from: None,
                    },
                    &cancel,
                )
                .unwrap()
                .value
                .highlights
        };
        let marks = list();
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].comment.as_deref(), Some("Check wind"));
        assert!(
            marks[0]
                .citation
                .as_deref()
                .is_some_and(|s| s.contains("North wind") && s.contains("xiv"))
        );
        std::fs::write(pdf, b"%PDF-replaced edition").unwrap();
        // Still theirs, but on no page of this one.
        let marks = list();
        assert_eq!(marks[0].text.as_deref(), Some("North wind"));
        assert!(marks[0].page.is_none() && marks[0].citation.is_none());
    }

    #[test]
    fn an_open_reader_goes_on_citing_while_its_library_changes() {
        let root = crate::test_support::scratch().unwrap();
        let settings = root.path().join("settings.json");
        let bib = root.path().join("voyage.bib");
        std::fs::write(root.path().join("sea.pdf"), b"%PDF-1.7\ninvented").unwrap();
        let choose = |path: &std::path::Path, entries: &str| {
            std::fs::write(path, entries).unwrap();
            let source = crate::settings::LibrarySetting::Bibtex(path.to_owned());
            std::fs::write(&settings, json!({"library":source}).to_string()).unwrap();
            let view = crate::LibraryView::App;
            // The picker reads a chosen library into a new engine.
            let engine = Engine::new().unwrap().without_file_watches();
            engine
                .open_chosen(&settings, Some(&source), None, view, &Cancellation::default())
                .unwrap();
            engine
        };
        let tide = |title: &str, file: &str| {
            format!("@book{{tide,title={{{title}}},author={{Vale, Ada}},year={{2026}},file={{{file}}}}}\n")
        };
        let engine = choose(&bib, &tide("Wind", ":sea.pdf:PDF"));
        let target = PreviewTarget::Item {
            item: ItemSelector::Key("tide".into()),
            attachment: None,
        };
        let (source, revision, _) = engine.preview_snapshot(target, &Cancellation::default()).unwrap();
        let mut view = View {
            info: Some(Arc::new(PreviewDocument {
                source,
                revision,
                pages: 3,
                first: Err(RenderError::Page),
                at: None,
                hit: None,
                shown: None,
            })),
            labels: Some(vec![None, None, Some("xiv".into())]),
            ..View::default()
        };
        let mut cite = |engine: Engine| {
            let mut cx = Context {
                engine: &engine,
                settings: &settings,
                picker: None,
                places: None,
                library: None,
                links: Default::default(),
                profile: None,
                output: crate::outputs::find("chicago-notes-bibliography").map(|found| found.output.clone()),
                output_locale: None,
            };
            let act = decode(json!({"doc":1,"action":"cite","page":3})).unwrap();
            view.act(act, &mut cx).map(|reply| match reply {
                Reply::Effect {
                    value: Effect::Copy { text, .. },
                    ..
                } => text,
                _ => panic!(),
            })
        };
        assert!(cite(engine).unwrap().contains("Wind"));
        // Another reference comes and the PDF gets a neighbor.
        let files = ":notes.pdf:PDF;:sea.pdf:PDF";
        let other = "@book{lamp,title={Lamp},author={Marlowe, Neri},year={2011}}";
        let engine = choose(&bib, &(tide("Wind", files) + other));
        assert!(cite(engine).unwrap().contains("Wind"));
        // A corrected title is cited without opening the PDF again.
        let engine = choose(&bib, &tide("North Wind", files));
        assert!(cite(engine).unwrap().contains("North Wind"));
        // Another library is chosen, and then this one again.
        let engine = choose(&root.path().join("other.bib"), other);
        assert!(cite(engine).unwrap().contains("North Wind"));
        let engine = choose(&bib, &tide("North Wind", files));
        assert!(cite(engine).unwrap().contains("North Wind"));
        // Another of its PDFs can't be reached, which says nothing about this one.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("far.pdf", root.path().join("far.pdf")).unwrap();
            let engine = choose(&bib, &tide("North Wind", ":far.pdf:PDF;:sea.pdf:PDF"));
            assert!(cite(engine).unwrap().contains("North Wind"));
            let engine = choose(&bib, &tide("North Wind", ":far.pdf:PDF;:notes.pdf:PDF"));
            assert_eq!(cite(engine).unwrap_err().reason, Some(ErrorReason::FileChanging));
            // Another file of its name took its place, in a folder that can't be reached.
            std::os::unix::fs::symlink("new", root.path().join("new")).unwrap();
            let engine = choose(&bib, &tide("North Wind", ":new/sea.pdf:PDF"));
            assert_eq!(cite(engine).unwrap_err().reason, Some(ErrorReason::FileChanging));
        }
        // The entry no longer has this PDF, so its pages say nothing here.
        let engine = choose(&bib, &tide("North Wind", ":notes.pdf:PDF"));
        assert_eq!(cite(engine).unwrap_err().reason, Some(ErrorReason::FileChanging));
    }

    #[test]
    fn print_lease_is_only_the_frozen_pdf_and_drops_on_release_or_cancel() {
        let cancel = Cancellation::default();
        let bytes = vec![42; 131_073];
        let PreviewResult::Print(file) = stage_print(&bytes, &cancel).unwrap() else {
            panic!()
        };
        let path = file.to_path_buf();
        let mut view = View {
            print: Some((8, file)),
            ..View::default()
        };
        assert!(!view.release(9));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(view.release(8));
        assert!(!path.exists());
        cancel.cancel();
        assert!(stage_print(&bytes, &cancel).is_err());
    }

    #[test]
    fn selecting_across_columns_keeps_both_ends_and_disjoint_geometry() {
        let page = PageInfo {
            page: 9,
            width: 600_000,
            height: 800_000,
            rotation: 90,
            label: Some("ix".into()),
        };
        let rect = |left, top| PreviewRect {
            left,
            top,
            right: left + 100,
            bottom: top + 100,
        };
        let a = rect(10, 700_000);
        let b = rect(350_000, 20);
        let text = PageText {
            text: "αβ".into(),
            chars: [a, b]
                .map(|r| PreviewChar {
                    rect: Some(r),
                    font_size: 12000,
                })
                .into(),
            runs: vec![
                PreviewRun {
                    start: 0,
                    end: 1,
                    rect: a,
                },
                PreviewRun {
                    start: 1,
                    end: 2,
                    rect: b,
                },
            ],
        };
        let point = |r: PreviewRect| Point {
            page: 9,
            x: r.left,
            y: r.top,
        };
        let select = Select {
            doc: 1,
            from: point(b),
            to: point(a),
            mode: Mode::Text,
        };
        let hit = quote_hit(9, &text, "αβ").unwrap();
        let selected = select_pages(1, &select, &[(page, Some(text))]);
        assert_eq!(selected.text, "αβ");
        assert_eq!(selected.rects[0].rects, [a, b]);
        assert_eq!(hit.rects, [a, b]);
    }

    #[test]
    fn a_click_selects_the_word_or_line_under_it_and_nothing_on_blank_paper() {
        let page = PageInfo {
            page: 1,
            width: 600_000,
            height: 800_000,
            rotation: 0,
            label: None,
        };
        // Ten points a character, one line under the other.
        let content = "It isn't pier 35.\nÉté clair";
        let (mut left, mut top) = (0, 0);
        let chars = content
            .chars()
            .map(|c| {
                if c == '\n' {
                    (left, top) = (0, 20_000);
                    return PreviewChar {
                        rect: None,
                        font_size: 12000,
                    };
                }
                left += 10_000;
                PreviewChar {
                    rect: Some(PreviewRect {
                        left: left - 10_000,
                        top,
                        right: left,
                        bottom: top + 12_000,
                    }),
                    font_size: 12000,
                }
            })
            .collect();
        let pages = [(
            page,
            Some(PageText {
                text: content.into(),
                chars,
                runs: vec![],
            }),
        )];
        let select = |mode, (x1, y1), (x2, y2)| {
            let select = Select {
                doc: 1,
                from: Point { page: 1, x: x1, y: y1 },
                to: Point { page: 1, x: x2, y: y2 },
                mode,
            };
            select_pages(1, &select, &pages)
        };
        let click = |mode, at| select(mode, at, at).text;
        assert_eq!(click(Mode::Word, (55_000, 6_000)), "isn't");
        assert_eq!(click(Mode::Word, (105_000, 6_000)), "pier");
        assert_eq!(click(Mode::Word, (5_000, 26_000)), "Été");
        assert_eq!(click(Mode::Line, (105_000, 6_000)), "It isn't pier 35.");
        assert_eq!(
            select(Mode::Word, (105_000, 6_000), (55_000, 26_000)).text,
            "pier 35.\nÉté clair"
        );
        // A click on the space means the nearest word, and the margin means none.
        assert_eq!(click(Mode::Word, (24_000, 6_000)), "It");
        assert!(select(Mode::Word, (400_000, 6_000), (400_000, 6_000)).rects.is_empty());
        assert!(
            select(Mode::Line, (400_000, 400_000), (400_000, 400_000))
                .rects
                .is_empty()
        );
    }

    #[test]
    fn handoff_keeps_visible_coordinates_and_refuses_a_replayed_or_modified_hit() {
        let rect = PreviewRect {
            left: 700_000,
            top: 35_000,
            right: 719_000,
            bottom: 44_000,
        };
        let text = PageText {
            text: "éΩ".into(),
            chars: [None, Some(rect)]
                .map(|rect| PreviewChar { rect, font_size: 12000 })
                .into(),
            runs: vec![],
        };
        let hit = quote_hit(5, &text, "Ω").unwrap();
        assert_eq!(hit.rects, [rect]);
        assert_eq!(hit.place, PreviewPlace { page: 5, y: rect.top });
        let item = ItemRef {
            library: LibraryId::digest(b"invented"),
            key: "A".into(),
        };
        let pdf = Fingerprint::of_bytes(b"pdf");
        let mut anchor = PreviewAnchor {
            revision: pdf.clone(),
            place: hit.place,
            hit: Some(hit),
            quote: Some("Ω".into()),
        };
        let issued = IssuedAnchor {
            item: item.clone(),
            picker: 8,
            anchor: anchor.clone(),
        };
        assert!(issued.issued(&item, 8, &anchor));
        assert!(!issued.issued(&item, 9, &anchor));
        anchor.place.page = 2;
        assert!(!issued.issued(&item, 8, &anchor));
    }

    #[test]
    fn closing_or_cancelling_after_delivery_releases_the_last_tile_lease() {
        let mut cache = cache::Cache::new(8).unwrap();
        let revision = Fingerprint::of_bytes(b"invented");
        let clip = PixelRect {
            x: 0,
            y: 0,
            width: 1,
            height: 2,
        };
        let pool = PreviewPool::new("unused".into()).unwrap();
        let mut session = pool.session(&Engine::new().unwrap());
        for close in [false, true] {
            let key = cache::Key {
                revision: revision.clone(),
                renderer: "invented",
                tile: Tile {
                    page: 5,
                    scale: 1000,
                    clip: Some(clip),
                },
                rotation: 90,
            };
            let lease = cache.put(key, clip, &[1; 8]).unwrap();
            let file = lease.path().to_owned();
            cache.release(&revision);
            let mut shell = Shell::default();
            let mut view = View::default();
            view.leases.insert(17, lease);
            shell.views.insert(3, (session.view().unwrap(), view));
            assert!(file.exists());
            if close {
                shell.close(3);
            } else {
                shell.cancel(17);
            }
            assert!(!file.exists());
        }
    }
}

//! Connection-scoped handles for the native preview window and Peek.
pub(super) mod link;
use crate::picker::connection::{LibrarySession, Selection as LibrarySelection};

use super::contract::{
    PreviewActRequest as Act, PreviewAction as Action, PreviewAnchor, PreviewCatalogueWord, PreviewCommand,
    PreviewCommandNeeds, PreviewDocument as Opened, PreviewEffect as Effect, PreviewFindRequest as Find, PreviewGoTo,
    PreviewGoToRequest as GoToRequest, PreviewHighlight, PreviewHighlights, PreviewHit, PreviewHits,
    PreviewNext as Next, PreviewOpenRequest as Open, PreviewOutline, PreviewPageChoice, PreviewPageChoices,
    PreviewPageField, PreviewPageReply, PreviewPageRequest as PageRequest, PreviewPlaceRequest as Place,
    PreviewPoint as Point, PreviewRecovery, PreviewReply as Reply, PreviewSelectRequest as Select, PreviewSelection,
    PreviewSelectionMode as Mode, PreviewSelectionPage, PreviewTargetRequest as Target, PreviewTile,
    PreviewTileRequest as TileRequest, PreviewWords,
};
use super::*;
use crate::picker::session::palette::Links;
use crate::{ShellMethod, catalogue, chosen};
use ibis_core::contract::{
    CitationForm, CitationItem, CitationRequest, ErrorCode, ErrorReason, Locator, LocatorTerm, OutputSpec,
    picker::{PickerPdfPlaceRequest, PickerPrintedPage, PickerReaderPage},
};
use ibis_core::locator::read_field;
use ibis_core::search::{PageWords, Said};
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
    Highlights,
    Find {
        query: String,
        from: u32,
        end: u32,
        recognize: bool,
    },
    GoTo(String),
    Select(Select),
    Act(Act),
    Link(Act),
    Change,
    Cite(Action, Option<u64>),
    ShareRegion(u64),
    Print,
    ReadPage(u32),
}

struct Pending {
    job: PreviewJob,
    doc: u64,
    reply: ReplyTo,
    attempt: Option<u64>,
    selection: Option<(u64, Fingerprint)>,
}

#[derive(Default)]
struct FindProgress {
    coverage: crate::service::reading::SearchCoverage,
    // Only the preceding searchable page of the same query and snapshot.
    // Its geometry lets a hit spanning batches open on its first page.
    previous: Option<PageText>,
    // Native Find appends each batch and F3 follows that order. Stream exact
    // hits immediately, then offer the closest wording after the last page.
    approximate: Vec<PreviewHit>,
}

/// The pages of this document that are images, as far as Find has met them.
#[derive(Default)]
struct ScannedPages {
    /// Whether this computer can read them.
    readable: bool,
    waiting: BTreeSet<u32>,
    /// Kept, so that the next search finds their words at once.
    read: BTreeMap<u32, String>,
    /// Those with no words anyone could read. They are named, and not offered again.
    failed: BTreeSet<u32>,
}

impl ScannedPages {
    /// The last page of a batch that starts after `from`. A page to recognize
    /// goes alone, so the search shows how far it is and can stop in between.
    fn batch(&self, from: u32, limit: u32) -> (u32, bool) {
        match self.waiting.range(from + 1..=limit).next() {
            Some(&page) if page == from + 1 => (page, true),
            Some(&page) => (page - 1, false),
            None => (limit, false),
        }
    }

    fn known(&self, page: u32) -> Option<PageText> {
        self.read.get(&page).cloned().map(jobs::recognized)
    }

    /// What a page Find could not search turned out to be.
    fn unsearchable(&mut self, page: u32, recognize: bool) {
        if recognize && self.waiting.remove(&page) {
            self.failed.insert(page);
        } else if !self.failed.contains(&page) {
            self.waiting.insert(page);
        }
    }

    fn offer(&self) -> Option<String> {
        let waiting = self.waiting.len();
        (self.readable && waiting > 0).then(|| {
            catalogue::counted("preview-find-read-scans", &[], &[("count", waiting)])
                .unwrap_or_else(|| word("preview-page-text", &[]))
        })
    }

    fn reading(&self) -> Option<String> {
        let read = self.read.len() + self.failed.len();
        (!self.waiting.is_empty()).then(|| {
            word(
                "preview-find-reading-scans",
                &[
                    ("page", &(read + 1).to_string()),
                    ("count", &(read + self.waiting.len()).to_string()),
                ],
            )
        })
    }
}

#[derive(Default)]
struct View {
    opening: u64,
    find: Option<(String, FindProgress)>,
    scans: ScannedPages,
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
    unplaced: Option<u32>,
    // A matched excerpt is only a navigation aid, even if the Reader
    // finds the exact words of that excerpt on a single page.
    similar: bool,
    /// Opened from a saved evidence row.
    evidence: bool,
    place_confirmed: bool,
    leases: BTreeMap<u64, TileLease>,
    selection: Option<Selection>,
    /// An unfinished, empty or refused read is not a clear.
    selection_unresolved: bool,
    /// Where the last citation began. Citing through a page starts here.
    cited_from: Option<u32>,
    /// Destination shown on the pages served to the reader.
    adds_to_picker: bool,
    /// A citation that waits for the reference chosen in the link dialog.
    after_link: Option<Act>,
    /// The action that asked for a printed page, independent of live citation previews.
    after_page: Option<Act>,
    /// A late label or link lookup must not replace a newer question.
    attempt: u64,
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
    /// Only a subscribed, native connection to the shared daemon can claim.
    pub(crate) quote_owner: Option<Arc<crate::settings::Owner>>,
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
    attachment: Option<Fingerprint>,
    picker: u64,
    anchor: PreviewAnchor,
    sought: Option<Sought>,
    similar: bool,
}

impl PreviewTarget {
    /// Both kinds of passage select a PDF. Only the picker's late suggestions
    /// require the reader to confirm a page before citing it.
    fn locate_passage(
        &mut self,
        suggested: Option<Passage>,
        exact: impl FnOnce() -> Option<Passage>,
    ) -> (Option<Passage>, bool) {
        let similar = suggested.is_some();
        let passage = suggested.or_else(exact);
        if let Self::Item { attachment, .. } = self
            && let Some((id, _)) = passage.as_ref().and_then(|p| p.source.as_ref())
        {
            *attachment = Some(id.clone());
        }
        (passage, similar)
    }
}

impl IssuedAnchor {
    fn handoff(
        &self,
        target: &mut PreviewTarget,
        picker: u64,
        anchor: &PreviewAnchor,
    ) -> Result<Box<Self>, EngineError> {
        let PreviewTarget::Item {
            item: ItemSelector::Id(item),
            attachment,
        } = target
        else {
            return Err(ErrorCode::BadInput.into());
        };
        if !self.issued(item, picker, anchor) {
            return Err(ErrorCode::BadInput.into());
        }
        attachment.clone_from(&self.attachment);
        Ok(Box::new(self.clone()))
    }

    fn issued(&self, item: &ItemRef, picker: u64, anchor: &PreviewAnchor) -> bool {
        &self.item == item && self.picker == picker && &self.anchor == anchor
    }
}

pub(crate) struct Context<'a> {
    pub settings: &'a std::path::Path,
    pub engine: &'a Engine,
    pub picker: Option<&'a mut crate::picker::PickerSession>,
    pub places: Option<crate::picker::PdfPlaces>,
    /// The library Settings choose.
    pub library: Option<crate::settings::LibrarySetting>,
    /// Whether `engine` has read it.
    pub loaded: bool,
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
        (Action::StartComparison, "preview-start-comparison", Needs::Text, true),
        (Action::AddToComparison, "preview-add-to-comparison", Needs::Text, true),
        (Action::CiteSelection, "preview-cite-selection", Needs::Selection, true),
        (Action::Add, "key-add-to-citation", Needs::Picker, true),
        (Action::UseOriginal, "preview-use-original", Needs::Text, false),
        (
            Action::CompareTranslation,
            "preview-compare-translation",
            Needs::Text,
            false,
        ),
        (Action::CiteThrough, "preview-cite-through-page", Needs::Page, true),
        (Action::ReadPage, "preview-page-text", Needs::Page, false),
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
        "preview-two-languages",
        "preview-original-ready",
        "preview-original-needed",
        "preview-different-pdf",
        "preview-show-original",
        "preview-show-translation",
        "preview-open",
        "preview-recent",
        "preview-contents",
        "preview-pages",
        "preview-sidebar",
        "preview-back",
        "preview-forward",
        "preview-find",
        "preview-find-hint",
        "preview-highlights",
        "preview-matches",
        "preview-previous-match",
        "preview-next-match",
        "preview-previous-page",
        "preview-next-page",
        "preview-find-incomplete",
        "preview-find-count",
        "preview-match-count",
        "preview-no-matches",
        "preview-no-text",
        "preview-page-text",
        "preview-reading",
        "preview-fit-width",
        "preview-actual-size",
        "preview-zoom-in",
        "preview-zoom-out",
        "preview-zoom-reset",
        "preview-go-to-page",
        "preview-cite",
        "preview-unlinked",
        "preview-cite-page",
        "preview-cite-through-page",
        "preview-cite-selection",
        "preview-copy-selection",
        "preview-copy",
        "preview-copy-with-citation",
        "preview-review-scan",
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
        "reader-selection",
        "reader-page-of",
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

/// The library, the PDF or the page no longer has the one passage a row names.
fn unmatched(error: &PreviewError) -> bool {
    match error {
        PreviewError::Stale => true,
        PreviewError::Source(error) => error.code == ErrorCode::NotFound && error.reason.is_none(),
        _ => false,
    }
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
                let custom = crate::settings::load(cx.settings).settings.portable.keys_here();
                return Ok(Reply::Keys {
                    shortcuts: crate::keys::preview_shortcuts(&custom, crate::SYSTEM),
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
                    return view.serve(page, count, &cx).map(|value| Reply::Page { value });
                }
                (PreviewWork::Page(page), ReplyTo::Page)
            }
            ShellMethod::PreviewOutline => (PreviewWork::Contents, ReplyTo::Outline),
            // Zotero can be slow to answer, so this never waits in line with typing.
            ShellMethod::PreviewHighlights => {
                let source = Box::new(info.source.clone());
                return self.start(doc, PreviewWork::Highlights(source), ReplyTo::Highlights);
            }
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
                view.after_page.take_if(|act| act.page != Some(place.page));
                // A page-only report cannot confirm a move within the guessed page.
                let guess = view
                    .place
                    .filter(|old| view.similar && !view.place_confirmed && old.page == place.page);
                let current = PreviewPlace {
                    page: place.page,
                    y: place.y.or_else(|| guess.map(|old| old.y)).unwrap_or_default().max(0),
                };
                // Closing the Reader echoes its initial position even without a move.
                if view.place != Some(current) {
                    view.place_confirmed = true;
                }
                view.place = Some(current);
                view.remember(place.page, None, &mut cx);
                self.cancel_reading(doc, Some(place.page));
                return Ok(Reply::Empty {});
            }
            ShellMethod::PreviewFind => {
                let find: Find = decode(params)?;
                let from = find.from.unwrap_or_default();
                let query = find.query.trim().to_owned();
                if query.is_empty() || quotation(&query).is_some_and(str::is_empty) || from >= count {
                    view.find = None;
                    return Ok(Reply::Hits {
                        value: PreviewHits {
                            review: false,
                            incomplete: None,
                            hits: vec![],
                            searched_pages: from.min(count),
                            notice: None,
                            scans: None,
                            reading: None,
                            done: true,
                        },
                    });
                }
                if quotation(&query).map_or(query.len() > 512, |quote| quote.chars().count() > 1024) {
                    return Err(ErrorCode::BadInput.into());
                }
                view.scans.readable = cx.engine.pdf_reader().is_some_and(|reader| reader.recognizes_pages());
                let limit = count.min(from + SEARCH_PAGES);
                let (end, scan) = if find.recognize && view.scans.readable {
                    view.scans.batch(from, limit)
                } else {
                    (limit, false)
                };
                (
                    PreviewWork::Inspect {
                        start: from + 1,
                        end,
                        text: true,
                        scans: if scan { Scans::All } else { Scans::Leave },
                    },
                    ReplyTo::Find {
                        query,
                        from,
                        end,
                        recognize: find.recognize,
                    },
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
                view.new_attempt();
                view.selection = None;
                view.selection_unresolved = true;
                self.cancel_selection(doc);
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
                        scans: if !matches!(select.mode, Mode::Region) && end - start > 1 {
                            Scans::Inside
                        } else {
                            Scans::Leave
                        },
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
                if (act.preview == Some(true) || act.revision.is_some())
                    && (!matches!(act.action, Action::Cite | Action::Add) || info.source.reference.is_none())
                {
                    return Err(ErrorCode::BadInput.into());
                }
                if matches!(act.action, Action::Resume) {
                    // Answering the page field and closing the link sheet are distinct continuations.
                    if act.pages.is_some() {
                        let mut pending = view.after_page.take().ok_or(ErrorCode::NotFound)?;
                        if act.page != pending.page || act.selection != view.selection.as_ref().map(|s| s.id) {
                            return Err(ErrorCode::NotFound.into());
                        }
                        pending.pages = act.pages;
                        act = pending;
                    } else {
                        act = info
                            .source
                            .reference
                            .as_ref()
                            .and_then(|_| view.after_link.take())
                            .ok_or(ErrorCode::NotFound)?;
                    }
                } else if act.preview != Some(true)
                    && !matches!(act.action, Action::UseOriginal | Action::CompareTranslation)
                {
                    view.new_attempt();
                    // Edits on another page cannot answer a question about this passage.
                    if (act.action == Action::CiteSelection || act.action.quotes())
                        && let (Some(page), Some(selection)) = (act.page, &view.selection)
                        && !(selection.first..=selection.last).contains(&page)
                    {
                        act.pages = None;
                    }
                }
                if let Some(id) = act.selection {
                    view.require_selection(id)?;
                } else if view.missing_selection(act.action) {
                    return Ok(failed_action("pdf-selection-required"));
                }
                if matches!(act.action, Action::ClearSelection) {
                    view.selection = None;
                    view.selection_unresolved = false;
                    self.cancel_selection(doc);
                    return Ok(Reply::Empty {});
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
                    self.cancel_reading(doc, None);
                    return self.start(doc, PreviewWork::ReadPage(page), ReplyTo::ReadPage(page));
                } else if matches!(act.action, Action::Share)
                    && let Some(selection) = act
                        .selection
                        .and_then(|id| view.selection.as_ref().filter(|s| s.id == id))
                    && let Some(region) = selection.region
                    && let Some(page) = view.pages.get(&selection.first)
                {
                    view.authorize(cx.engine)?;
                    (
                        PreviewWork::Tile {
                            tile: region_tile(page, region),
                            prefetch: false,
                        },
                        ReplyTo::ShareRegion(selection.id),
                    )
                } else if citing && view.labels.is_none() {
                    (PreviewWork::Labels(count), ReplyTo::Act(act))
                } else {
                    let reply = ReplyTo::Cite(act.action, act.selection);
                    let turn = view.action(act, &mut cx)?;
                    return self.dispatch(doc, turn, reply, None);
                }
            }
            _ => return Err(ErrorCode::Usage.into()),
        };
        self.start(doc, work, reply)
    }

    fn open(&mut self, mut open: Open, cx: &mut Context<'_>) -> Result<Reply, EngineError> {
        static POOL: OnceLock<Option<PreviewPool>> = OnceLock::new();
        evidence::sweep(cx.settings);
        let Some(pool) = POOL.get_or_init(|| PreviewPool::new(std::env::current_exe().ok()?).ok()) else {
            return Err(unavailable());
        };
        let (mut target, title) = match open.target {
            // Only a file the person picked comes this way; a reference's own
            // file is asked for by its item and is never followed.
            Target::File { path } => {
                let path = PathBuf::from(path);
                let title = path.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
                (PreviewTarget::File(chosen::file(&path)?.into()), title)
            }
            Target::Quote { offer } => {
                if open.peek.is_some()
                    || open.handoff.is_some()
                    || open.library_file.is_some()
                    || open.words.is_some()
                    || open.printed.is_some()
                {
                    return Err(ErrorCode::BadInput.into());
                }
                if evidence::is_ticket(&offer) {
                    let (row, library_file) = evidence::claim(cx.settings, &offer)?;
                    let view = View {
                        // A visible picker may still be showing an earlier library
                        // revision. Reopen the chosen source without changing that picker.
                        explicit: Some(cx.engine.isolated()?),
                        evidence: true,
                        ..View::default()
                    };
                    let library = library_file
                        .map(PathBuf::from)
                        .map(crate::settings::LibrarySetting::Bibtex)
                        .or_else(|| cx.library.take());
                    let work = PreviewWork::OpenEvidence {
                        row,
                        library,
                        profile: cx.profile.take(),
                    };
                    let reply = ReplyTo::Open {
                        title: String::new(),
                        requested: None,
                        peek: None,
                        handoff: None,
                    };
                    return self.begin_open(pool, cx.engine, view, work, reply);
                }
                let owner = self.quote_owner.clone().ok_or(ErrorCode::NotFound)?;
                return owner.quotes.recover_lock().claim(&owner, &offer, |engine, location| {
                    let view = View {
                        explicit: Some(engine),
                        ..View::default()
                    };
                    self.begin_open(
                        pool,
                        cx.engine,
                        view,
                        PreviewWork::OpenLocation(location),
                        ReplyTo::Open {
                            title: String::new(),
                            requested: None,
                            peek: None,
                            handoff: None,
                        },
                    )
                });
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
        let (printed, quote, words, handoff) = match (open.peek, open.handoff) {
            (Some(revision), handoff) => {
                let Some(ItemSelector::Id(id)) = &item else {
                    return Err(ErrorCode::BadInput.into());
                };
                if let Some(anchor) = handoff {
                    let peek = self.last_peek.as_ref().ok_or(ErrorCode::BadInput)?;
                    (None, None, None, Some(peek.handoff(&mut target, revision, &anchor)?))
                } else {
                    let picker = cx.picker.as_ref().ok_or(ErrorCode::BadInput)?;
                    let at = picker.peek_location(revision, id)?;
                    (at.printed, at.quote, at.words, None)
                }
            }
            (None, Some(_)) => return Err(ErrorCode::BadInput.into()),
            (None, None) => (open.printed, None, open.words, None),
        };
        let (passage, similar) = match (&item, words) {
            (Some(ItemSelector::Id(id)), Some(words)) => {
                let shown = cx.picker.as_ref().and_then(|picker| picker.shown_passage(id, &words));
                target.locate_passage(shown, || cx.engine.passage(&words, id))
            }
            _ => (None, false),
        };
        let known = match &item {
            Some(ItemSelector::Id(id)) => Some(cx.engine.snapshot()?.get(id).is_some()),
            _ => None,
        };
        // The picker's own rows stay in the library it shows, whichever file
        // that was read from. Only another library is opened for the Reader.
        if cx.picker.is_some() && known == Some(true) {
            open.library_file = None;
        }
        // A reference can have been added since that library was read.
        let added_since = cx.loaded && known == Some(false) && open.peek.is_none() && open.library_file.is_none();
        let mut view = View {
            similar: similar || handoff.as_ref().is_some_and(|peek| peek.similar),
            ..View::default()
        };
        if item.is_none() {
            view.links = std::mem::take(&mut cx.links);
            if let Some(file) = open.library_file.take() {
                view.links.selection = Some(LibrarySelection::file(file.into()));
            }
        } else if added_since || open.peek.is_none() && open.library_file.is_some() {
            view.explicit = Some(cx.engine.isolated()?);
            view.until_picked = added_since;
        }
        // Peek already has the picker snapshot and must keep it.
        let library = if item.is_some() && open.peek.is_none() {
            open.library_file
                .map(PathBuf::from)
                .map(crate::settings::LibrarySetting::Bibtex)
                .or(cx.library.take().filter(|_| added_since || !cx.loaded))
        } else {
            None
        };
        let work = PreviewWork::OpenConfigured {
            target,
            printed: printed.clone(),
            quote,
            passage,
            library,
            profile: cx.profile.take(),
        };
        self.begin_open(
            pool,
            cx.engine,
            view,
            work,
            ReplyTo::Open {
                title,
                requested: printed,
                peek: open.peek,
                handoff,
            },
        )
    }

    fn begin_open(
        &mut self,
        pool: &PreviewPool,
        engine: &Engine,
        view: View,
        work: PreviewWork,
        reply: ReplyTo,
    ) -> Result<Reply, EngineError> {
        let session = self.session.get_or_insert_with(|| pool.session(engine));
        session.use_engine(view.explicit.as_ref().unwrap_or(engine));
        let handle = session.view().map_err(|_| unavailable())?;
        self.next += 1;
        let doc = self.next;
        self.views.insert(doc, (handle, view));
        let result = self.start(doc, work, reply);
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
        if let (Some(id), Reply::Started { job, .. }) = (continuation, &started) {
            let pending = self.pending.remove(job).ok_or_else(unavailable)?;
            self.pending.insert(id, pending);
            return Ok(Reply::Started {
                job: id,
                wait_seconds: None,
            });
        }
        Ok(started)
    }

    fn start(&mut self, doc: u64, work: PreviewWork, reply: ReplyTo) -> Result<Reply, EngineError> {
        let (view, state) = self.views.get(&doc).ok_or(ErrorCode::NotFound)?;
        let attempt = match &reply {
            ReplyTo::Cite(action, _) if action.quotes() => Some(state.attempt),
            ReplyTo::Act(act) | ReplyTo::Link(act) if act.action.cites() && act.preview != Some(true) => {
                Some(state.attempt)
            }
            _ => None,
        };
        let selected = match &reply {
            ReplyTo::ShareRegion(id) => Some(*id),
            ReplyTo::Act(act) | ReplyTo::Link(act) => act.selection,
            ReplyTo::Cite(_, id) => *id,
            _ => None,
        };
        let selection = if let Some(id) = selected {
            state.require_selection(id)?;
            Some((id, state.info.as_ref().ok_or(ErrorCode::NotFound)?.revision.clone()))
        } else {
            None
        };
        let ready = self.ready.clone();
        let wake = self.wake.clone().ok_or(ErrorCode::BadInput)?;
        let session = self.session.as_mut().ok_or_else(unavailable)?;
        // Join the worker, but keep completion and cancellation per request.
        let running = self
            .pending
            .values()
            .find(|p| p.doc == doc && matches!(p.reply, ReplyTo::Link(_)) && session.pending(p.job));
        let wait_seconds = jobs::wait_seconds(&work);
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
        self.pending.insert(
            id,
            Pending {
                job,
                doc,
                reply,
                attempt,
                selection,
            },
        );
        Ok(Reply::Started { job: id, wait_seconds })
    }

    fn cancel_selection(&mut self, doc: u64) {
        if let Some((&id, _)) = self
            .pending
            .iter()
            .find(|(_, pending)| pending.doc == doc && matches!(pending.reply, ReplyTo::Select(_)))
        {
            self.cancel(id);
        }
    }

    fn cancel_reading(&mut self, doc: u64, keep_page: Option<u32>) {
        if let Some((&id, _)) = self.pending.iter().find(|(_, pending)| {
            pending.doc == doc && matches!(pending.reply, ReplyTo::ReadPage(page) if Some(page) != keep_page)
        }) {
            self.cancel(id);
        }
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
        let mut result = if matches!(pending.reply, ReplyTo::Link(_)) && !session.pending(pending.job) {
            Ok(PreviewResult::NoLink)
        } else {
            session.finish(pending.job).and_then(|reply| {
                tried = reply.tried;
                reply.result
            })
        };
        // A scan that takes too long is named at the end. The search goes on with the next page.
        if let ReplyTo::Find {
            from,
            end,
            recognize: true,
            ..
        } = pending.reply
            && matches!(result, Err(PreviewError::Renderer(RenderError::Timeout)))
            && self
                .views
                .get(&pending.doc)
                .is_some_and(|(_, view)| view.scans.batch(from, end) == (end, true))
        {
            result = Ok(PreviewResult::Inspected(Vec::new()));
        }
        if let (ReplyTo::Open { peek, handoff, .. }, Ok(PreviewResult::Opened(info))) = (&pending.reply, &result) {
            let source = &info.source;
            if handoff.as_ref().is_some_and(|p| p.anchor.revision != info.revision) {
                result = Err(PreviewError::Stale);
            } else if handoff.is_none()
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
        if let Some((selection, revision)) = pending.selection {
            view.require_selection(selection)?;
            if view.authorize(cx.engine)?.revision != revision {
                return Err(crate::service::reading::pdf_changed());
            }
        } else if let ReplyTo::Act(Act { action, .. }) | ReplyTo::Link(Act { action, .. }) | ReplyTo::Cite(action, _) =
            &pending.reply
            && view.missing_selection(*action)
        {
            return Ok(failed_action("pdf-selection-required"));
        }
        if pending.attempt.is_some_and(|attempt| attempt != view.attempt) {
            return Ok(Reply::Cancelled {});
        }
        if let Err(error) = result {
            let word = match (&pending.reply, error) {
                (ReplyTo::ReadPage(_), PreviewError::Renderer(RenderError::Timeout)) => "preview-reading-slow",
                (ReplyTo::Open { .. }, error) if view.evidence && unmatched(&error) => "preview-error-evidence",
                (_, error) => failure(error),
            };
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
                _ => Ok(failed_action(word)),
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
                let (named, choose) = match requested.filter(|_| info.at.is_none() && info.hit.is_none()) {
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
                let (anchor, sought) = handoff.map(|peek| (peek.anchor, peek.sought)).unwrap_or_else(|| {
                    let anchor = PreviewAnchor {
                        revision: info.revision.clone(),
                        place: info.hit.as_ref().map_or(at, |hit| hit.place),
                        // What a search found is not a quotation someone kept.
                        quote: info
                            .hit
                            .as_ref()
                            .filter(|hit| info.sought.is_none() && hit.rects.is_empty())
                            .map(|hit| hit.snippet.clone()),
                        hit: info.hit.clone(),
                    };
                    (anchor, info.sought)
                });
                if let (Some(picker), Some(item)) = (peek.filter(|_| !expanded), &source.reference) {
                    self.last_peek = Some(IssuedAnchor {
                        item: item.clone(),
                        attachment: source.selected.clone(),
                        picker,
                        anchor: anchor.clone(),
                        sought,
                        similar: view.similar,
                    });
                }
                view.place = Some(anchor.place);
                // A window opened from Peek already says so beside its page field.
                view.unplaced = sought
                    .filter(|sought| sought.pages == 0 && !expanded)
                    .map(|_| anchor.place.page);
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
                view.info = Some(info.clone());
                let reply = Reply::Open {
                    value: Box::new(Opened {
                        doc: pending.doc,
                        identity: source.identity.clone(),
                        // An open window goes to the found words with this document, not its own.
                        handle_key: match sought {
                            Some(_) => Fingerprint::of_bytes(format!("sought {}", pending.doc).as_bytes()),
                            None => source.handle_key(&info.revision, view.links.key().as_ref()),
                        },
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
                            .and_then(|p| view.serve(p.page, info.pages, cx).ok()),
                        anchor,
                        peek_open_label: peek.map(|_| word("preview-open", &[])),
                        zotero,
                        choose,
                        passage: if view.similar {
                            Some(word("preview-similar-passage", &[]))
                        } else {
                            sought.and_then(passage_notice)
                        },
                    }),
                };
                view.opening = id;
                Ok(reply)
            }
            (ReplyTo::Page, PreviewResult::Page(info)) => {
                let count = view.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
                let page = info.page;
                view.keep(info);
                view.serve(page, count, cx).map(|value| Reply::Page { value })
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
            (ReplyTo::ShareRegion(_), PreviewResult::Tile(tile)) => {
                view.export("bmp", |file| write_bitmap(file, &tile))
            }
            (ReplyTo::Outline, PreviewResult::Contents { entries, inferred }) => Ok(Reply::Outline {
                value: PreviewOutline { entries, inferred },
            }),
            (ReplyTo::Highlights, PreviewResult::Highlights(found)) => {
                let highlights = found.into_iter().map(highlight).collect();
                Ok(Reply::Highlights {
                    value: PreviewHighlights { highlights },
                })
            }
            (
                ReplyTo::Find {
                    query,
                    from,
                    end,
                    recognize,
                },
                PreviewResult::Inspected(pages),
            ) => {
                let count = view.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
                Ok(Reply::Hits {
                    value: view.find_batch(query, from, end, count, recognize, pages),
                })
            }
            (ReplyTo::Select(select), PreviewResult::Inspected(pages)) => {
                view.authorize(cx.engine)?;
                Ok(view.selected(id, &select, pages))
            }
            (ReplyTo::ReadPage(_), PreviewResult::Reading(page, words, scan)) => {
                view.authorize(cx.engine)?;
                let scanned = words.is_none();
                let text = words.as_ref().map(|w| w.text.clone()).unwrap_or(scan);
                view.keep(page);
                Ok(effect(Effect::PageText { text, scanned }))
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
            (ReplyTo::Cite(..), PreviewResult::Cited(reply, made)) => {
                if !matches!(*reply, Reply::Citation { .. }) {
                    view.cited(made, cx);
                }
                Ok(view.relabel(*reply))
            }
            (ReplyTo::Cite(..), PreviewResult::NoLink) => Err(view.unlink()),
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
                    let reply = ReplyTo::Cite(act.action, act.selection);
                    let turn = view.action(act, cx)?;
                    return self.dispatch(pending.doc, turn, reply, Some(id));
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
                let reply = ReplyTo::Cite(act.action, act.selection);
                let turn = view.action(act, cx)?;
                self.dispatch(pending.doc, turn, reply, Some(id))
            }
            _ => Err(ErrorCode::Internal.into()),
        }
    }
}

impl Engine {
    /// Resolve the exact attachment in the picker's library. A cached window
    /// can outlive both a replacement PDF and a reassignment of its reference.
    pub(crate) fn matches_reader_page(&self, reader: &PickerReaderPage, cancel: &Cancellation) -> bool {
        let target = PreviewTarget::Item {
            item: ItemSelector::Id(reader.item.clone()),
            attachment: Some(reader.attachment.clone()),
        };
        self.preview_snapshot(target, &cancel.within(Duration::from_secs(3)))
            .is_ok_and(|(source, revision, _)| {
                source
                    .reader_page(&revision, reader.page, reader.printed.as_deref())
                    .as_ref()
                    == Some(reader)
            })
    }
}

impl PreviewSource {
    pub(crate) fn reader_page(
        &self,
        revision: &Fingerprint,
        page: u32,
        printed: Option<&str>,
    ) -> Option<PickerReaderPage> {
        let attachment = self.selected.clone()?;
        // Use the actual document key even for a search that opened a fresh window.
        let key = self.handle_key(revision, None);
        let binding = serde_json::to_vec(&(key, page, printed)).ok()?;
        Some(PickerReaderPage {
            item: self.reference.clone()?,
            attachment,
            page,
            printed: printed.map(str::to_owned),
            snapshot: Fingerprint::of_bytes(&binding),
        })
    }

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
    fn new_attempt(&mut self) {
        self.attempt += 1;
        self.after_page = None;
        self.after_link = None;
    }

    fn missing_selection(&self, action: Action) -> bool {
        (self.selection.is_some() || self.selection_unresolved)
            && (action.quotes()
                || matches!(
                    action,
                    Action::Copy | Action::Cite | Action::Add | Action::CiteSelection | Action::Share
                ))
    }

    fn require_selection(&self, id: u64) -> Result<&Selection, EngineError> {
        self.selection
            .as_ref()
            .filter(|s| s.id == id)
            .ok_or_else(|| ErrorCode::NotFound.into())
    }

    /// The open PDF, still the file that was opened and still its reference's.
    fn authorize(&self, engine: &Engine) -> Result<Arc<PreviewDocument>, EngineError> {
        let doc = self.info.as_ref().ok_or(ErrorCode::NotFound)?;
        check_snapshot(&doc.source)?;
        doc.current(self.explicit.as_ref().unwrap_or(engine))
    }

    fn update_destination(&mut self, cx: &Context<'_>) {
        let reference = self.info.as_ref().and_then(|doc| doc.source.reference.as_ref());
        if self.until_picked
            && let (Some(reference), Ok(library)) = (reference, cx.engine.snapshot())
            && library.get(reference).is_some()
        {
            (self.explicit, self.until_picked) = (None, false);
        }
        self.adds_to_picker = cx.picker.is_some()
            && self.explicit.is_none()
            && self.info.as_ref().is_some_and(|doc| doc.source.selected.is_some());
    }

    /// What is done with a PDF uses what its reference says now.
    fn catch_up(&mut self, cx: &Context<'_>) {
        self.update_destination(cx);
        // A library opened for this window alone has no one else to follow its file.
        if let Some(own) = &self.explicit {
            own.read_changed_files(&Cancellation::default());
        }
        let engine = self.explicit.as_ref().unwrap_or(cx.engine);
        if let Some(doc) = &self.info
            && let Ok(now) = doc.current(engine)
        {
            self.info = Some(now);
        }
    }

    fn release(&mut self, id: u64) -> bool {
        if self.print.as_ref().is_some_and(|(lease, _)| *lease == id) {
            self.print = None;
            return true;
        }
        self.leases.remove(&id).is_some()
    }

    /// Only numbers printed here or supplied for this exact page can enter a citation.
    fn label(&self, page: u32) -> Option<String> {
        let own = self.own_label(page);
        let listed = match &self.labels {
            Some(labels) => labels.get((page - 1) as usize).cloned().flatten(),
            None => own.and_then(citable_label),
        };
        listed.or_else(|| self.confirmed.get(&page).cloned())
    }

    /// An offset can help navigate, but skipped or unnumbered leaves make it unsafe to cite.
    fn navigation_label(&self, page: u32) -> Option<String> {
        self.label(page).or_else(|| {
            // Counting would guess in a PDF that numbers its own pages.
            if self.own_label(page).is_some() || self.labels.as_ref().is_some_and(|labels| !labels.is_empty()) {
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
        pages.extend((1..=count).filter(|page| {
            self.navigation_label(*page)
                .is_some_and(|label| label.to_lowercase() == wanted)
        }));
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

    fn selected(&mut self, id: u64, select: &Select, pages: Vec<(PageInfo, Option<PageText>)>) -> Reply {
        self.selection = None;
        self.selection_unresolved = true;
        let result = select_pages(id, select, &pages);
        for (page, _) in pages {
            self.keep(page);
        }
        let mut selection = match result {
            Ok(selection) => selection,
            Err(gap) => {
                let (page, key) = match gap {
                    Gap::Failed(page) => (page, "preview-selection-gap"),
                    Gap::NoText(page) => (page, "preview-selection-no-text"),
                };
                let label = self.label(page).unwrap_or_else(|| page.to_string());
                return Reply::Failure {
                    title: String::new(),
                    message: word(key, &[("page", &label)]),
                    no_pdf: false,
                    recovery: None,
                    retry: false,
                };
            }
        };
        if selection.rects.is_empty() && selection.text.is_empty() {
            return failed_action("pdf-selection-required");
        }
        selection.pages = self.range(selection.first, selection.last).unwrap_or_default();
        let value = PreviewSelection {
            id,
            text: selection.text.clone(),
            rects_by_page: selection.rects.clone(),
            pages: selection.pages.clone(),
        };
        if !selection.text.trim().is_empty() {
            self.place_confirmed = true;
        }
        self.selection = Some(selection);
        self.selection_unresolved = false;
        Reply::Selection { value }
    }

    fn find_batch(
        &mut self,
        query: String,
        from: u32,
        end: u32,
        count: u32,
        recognize: bool,
        pages: Vec<(PageInfo, Option<PageText>)>,
    ) -> PreviewHits {
        let mut hits = Vec::new();
        let mut incomplete = None;
        let quotation = quotation(&query);
        let folded = quotation.is_none().then(|| PageWords::query(&query));
        let mut progress = self
            .find
            .take()
            .filter(|(last, progress)| last == &query && progress.coverage.pages == from)
            .map(|(_, progress)| progress)
            .unwrap_or_default();
        let coverage = &mut progress.coverage;
        // Inspect returns pages in order, omitting failed metadata. Count each
        // omission in its own slot so later page numbers stay right.
        let mut pages = pages.into_iter().peekable();
        for n in from + 1..=end {
            let Some((info, mut text)) = pages.next_if(|(info, _)| info.page == n) else {
                progress.previous = None;
                if self.scans.waiting.contains(&n) {
                    self.scans.unsearchable(n, recognize);
                }
                coverage.searchable(None, n, count, None);
                incomplete = Some(word("preview-find-incomplete", &[]));
                continue;
            };
            text = self.scans.known(n).or(text);
            let searchable = coverage.searchable(
                text.as_ref().map(|words| words.text.as_str()),
                n,
                count,
                info.label.as_deref(),
            );
            if searchable && self.scans.waiting.remove(&n) {
                self.scans
                    .read
                    .extend(text.as_ref().map(|words| (n, words.text.clone())));
            } else if !searchable && text.is_some() {
                self.scans.unsearchable(n, recognize);
            }
            if searchable {
                if let Some(original) = quotation {
                    let prior = progress.previous.as_ref().zip(self.pages.get(&(n - 1)));
                    if let Some(current) = &text
                        && let Some(reason) =
                            find_quotation(original, prior, (&info, current), &mut hits, &mut progress.approximate)
                    {
                        incomplete = Some(word(reason, &[]));
                    }
                    progress.previous = text;
                } else if let (Some(folded), Some(text)) = (&folded, &text) {
                    let first = hits.len();
                    find_page(folded, info.page, text, &mut hits);
                    if hits.len() > first {
                        let mark = self.page(&info, count).short;
                        for hit in &mut hits[first..] {
                            hit.snippet = format!("{mark} · {}", hit.snippet);
                        }
                    }
                }
            } else {
                progress.previous = None;
                let key = if count == 1 && text.is_some() {
                    "preview-no-text"
                } else {
                    "preview-find-incomplete"
                };
                incomplete = Some(word(key, &[]));
            }
            self.keep(info);
        }
        if end == count {
            hits.append(&mut progress.approximate);
        }
        coverage.matched |= !hits.is_empty() || !progress.approximate.is_empty();
        let notice = if coverage.pages != end {
            Some(word("preview-find-incomplete", &[]))
        } else if end == count {
            coverage.notice().or_else(|| {
                (!coverage.matched && quotation.is_some_and(|q| !q.is_empty())).then(|| word("quote-missing", &[]))
            })
        } else {
            self.find = Some((query, progress));
            None
        };
        PreviewHits {
            review: folded.is_none(),
            incomplete,
            hits,
            notice,
            scans: self.scans.offer().filter(|_| end == count),
            reading: self.scans.reading().filter(|_| recognize && end < count),
            searched_pages: end,
            done: end == count,
        }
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
    fn serve(&mut self, page: u32, count: u32, cx: &Context<'_>) -> Result<PreviewPageReply, EngineError> {
        self.update_destination(cx);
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
            cite_label: cite_label(self.adds_to_picker),
            adds: self.adds_to_picker,
            reader: self
                .info
                .as_ref()
                .and_then(|doc| doc.source.reader_page(&doc.revision, info.page, label.as_deref()))
                .map(Box::new),
            page: info.page,
            width: info.width,
            height: info.height,
            rotation: info.rotation,
            short: label.clone().unwrap_or_else(|| word("preview-pdf-page", &args[..1])),
            label,
            through: self
                .cited_from
                .filter(|start| *start != info.page)
                .and_then(|start| self.range(start, info.page))
                .map(|label| word("preview-cite-range", &[("label", &label)])),
            indicator,
            description,
        }
    }

    /// Keeps the place on this device, and the number a person read off `page`.
    fn remember(&mut self, page: u32, printed: Option<String>, cx: &mut Context<'_>) {
        if self.similar && !self.place_confirmed {
            return;
        }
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
        self.unplaced = None;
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
        let name = format!("Selection.{extension}");
        staged_file(crate::service::reading::stage_export(&name, save))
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

    fn ask_page(&mut self, act: &Act, page: u32, problem: &str) -> Reply {
        if act.preview != Some(true) {
            self.after_page = Some(Act {
                page: Some(page),
                ..act.clone()
            });
        }
        let selected = self.selection.as_ref().filter(|s| {
            (act.action == Action::CiteSelection || act.action.quotes()) && !(s.first..=s.last).contains(&page)
        });
        Reply::Effect {
            value: Effect::Page {
                problem: word(problem, &[]),
            },
            relabeled: Vec::new(),
            selected: selected.map(|s| s.pages.clone()),
        }
    }

    // Never use the page in view, the edited citation field or a page from the other PDF.
    fn parallel(&self, doc: &PreviewDocument, selected: &Selection, action: Action) -> Reply {
        let role = if action == Action::UseOriginal {
            "preview-original"
        } else {
            "preview-translation"
        };
        let file = doc.source.path.file_name().map(|name| name.to_string_lossy());
        let mut source = Vec::new();
        for part in [
            doc.source.title.as_deref(),
            doc.source.authors.as_deref(),
            doc.source.year.as_deref(),
            file.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !part.trim().is_empty() && !source.contains(&part) {
                source.push(part);
            }
        }
        let pages = if selected.last == selected.first {
            selected.first.to_string()
        } else {
            format!("{}–{}", selected.first, selected.last)
        };
        let count = doc.pages.to_string();
        let page = match self.range(selected.first, selected.last) {
            Some(label) => word(
                "preview-page-indicator",
                &[("label", &label), ("page", &pages), ("count", &count)],
            ),
            None => word("preview-pdf-page", &[("page", &pages)]),
        };
        source.push(&page);
        let rects = selected.rects.iter().find(|p| p.page == selected.first);
        Reply::Parallel {
            value: contract::PreviewParallelPassage {
                revision: doc.revision.clone(),
                place: before(selected.first, rects.map_or(&[], |p| &p.rects)),
                source: format!("{} · {}", word(role, &[]), source.join(" · ")),
                text: selected.text.clone(),
            },
        }
    }

    fn action(&mut self, act: Act, cx: &mut Context<'_>) -> Result<link::Turn, EngineError> {
        self.catch_up(cx);
        let ready = |reply| Ok(link::Turn::Ready(reply));
        if act.selection.is_none() && self.missing_selection(act.action) {
            return ready(failed_action("pdf-selection-required"));
        }
        let page = act.page.or_else(|| self.place.map(|p| p.page)).unwrap_or(1);
        let info = self.info.as_ref().ok_or(ErrorCode::NotFound)?;
        let engine = self.explicit.as_ref().unwrap_or(cx.engine);
        let selection = act
            .selection
            .map(|id| self.require_selection(id))
            .transpose()?
            // Return cites what is in view. A passage left behind has its own command.
            .filter(|s| !matches!(act.action, Action::Cite | Action::Add) || (s.first..=s.last).contains(&page));
        if selection.is_some() && matches!(act.action, Action::Copy | Action::Share) {
            self.authorize(cx.engine)?;
        }
        match act.action {
            Action::ClearSelection
            | Action::RestoreLink
            | Action::LinkReference
            | Action::Resume
            | Action::Print
            | Action::ReadPage => {
                return Err(ErrorCode::BadInput.into());
            }
            Action::UseOriginal | Action::CompareTranslation => {
                let Some(selected) = selection.filter(|s| !s.text.trim().is_empty()) else {
                    return ready(failed_action("pdf-selection-required"));
                };
                let current = self.authorize(cx.engine)?;
                if act.action == Action::CompareTranslation {
                    let Some(original) = act.original else {
                        return ready(failed_action("preview-original-needed"));
                    };
                    if original == current.revision {
                        return ready(failed_action("preview-different-pdf"));
                    }
                }
                return ready(self.parallel(&current, selected, act.action));
            }
            Action::Copy => {
                return ready(effect(Effect::Copy {
                    text: selection.ok_or(ErrorCode::BadInput)?.text.clone(),
                    html: None,
                    rtf: None,
                    notice: None,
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
                    let copy = crate::service::reading::stage_share(engine, &info.source, &info.revision);
                    return staged_file(copy).map(link::Turn::Ready);
                }
                return ready(match std::fs::canonicalize(&info.source.path) {
                    Ok(path) => match url::Url::from_file_path(path) {
                        Ok(uri) => effect(Effect::Uri { uri: uri.into() }),
                        Err(_) => failed_action("preview-error-unavailable"),
                    },
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        failed_action("preview-error-missing")
                    }
                    Err(_) => failed_action("preview-error-unavailable"),
                });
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
            Action::Cite
            | Action::Add
            | Action::CiteSelection
            | Action::CiteThrough
            | Action::CopyWithCitation
            | Action::StartComparison
            | Action::AddToComparison => {}
        }
        let item = info.source.reference.clone().ok_or(ErrorCode::BadInput)?;
        let (first, last) = selection.map_or((page, page), |selection| (selection.first, selection.last));
        let quotes = act.action.quotes();
        let typed = act.pages.as_ref().and_then(PreviewPageField::typed);
        let typed = match typed.filter(|typed| !typed.is_empty()) {
            None => typed.map(|_| None),
            Some(typed) => match read_field(LocatorTerm::Page, typed) {
                // A quotation is found again by its page, not by a chapter.
                Ok(pages) if !quotes || pages.term == LocatorTerm::Page => Some(Some(pages)),
                _ => return ready(self.ask_page(&act, page, "preview-page-not-citable")),
            },
        };
        // A rectangle, the auto-filled page field and a repeated press
        // are not confirmation of a passage. CiteThrough uses the current
        // page rather than the bounds of a text selection.
        if self.similar
            && (matches!(act.action, Action::CiteThrough)
                || (selection.is_none_or(|s| s.text.trim().is_empty())
                    && !matches!(
                        (&act.action, &typed),
                        (Action::Cite | Action::Add | Action::CiteSelection, Some(None))
                    )))
        {
            return ready(self.ask_page(&act, page, "preview-similar-passage"));
        }
        if typed.is_none() && selection.is_none() && self.unplaced == Some(page) {
            return ready(self.ask_page(&act, page, "preview-passage-unplaced"));
        }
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
        let alone =
            matches!(act.action, Action::Cite | Action::Add | Action::CiteSelection) && matches!(typed, Some(None));
        if locator.is_none() && !alone {
            return ready(self.ask_page(&act, page, "reader-printed-tip"));
        }
        self.authorize(cx.engine)?;
        let notice = typed
            .as_ref()
            .and_then(Option::as_ref)
            .filter(|pages| {
                pages.term == LocatorTerm::Page && (selection.is_some() || self.unplaced.is_some() || quotes)
            })
            .filter(|pages| self.unplaced == Some(page) || self.range(first, last).as_ref() != Some(&pages.value))
            .map(|_| word("preview-unverified", &[]));
        let made = Made {
            start: (!quotes).then_some(start),
            learned,
        };
        let next = if act.action == Action::Add {
            Next::Search
        } else {
            Next::Deliver
        };
        if self.adds_to_picker
            && !quotes
            && let Some(picker) = &mut cx.picker
        {
            if act.preview == Some(true) || act.revision.is_some() {
                let (request, text) = picker.preview_citation(cx.engine, &item, locator.clone())?;
                if let Some(reply) = proposal(&act, &request, &text, true)? {
                    return ready(reply);
                }
            }
            picker.stage_preview(cx.engine, &item, locator, next)?;
            self.cited(made, cx);
            return ready(effect(Effect::Added { next, notice }));
        }
        // The picker closed after the window offered to add to it.
        if act.action == Action::Add {
            return Err(ErrorCode::Cancelled.into());
        }
        let request = CitationRequest {
            // Library-wide warnings do not decide whether this reference rendered.
            strict: false,
            form: CitationForm::Normal,
            keep_order: false,
            output: if comparison::takes(act.action) {
                comparison::output()
            } else {
                cx.output.clone().unwrap_or_else(crate::outputs::usual)
            },
            items: vec![CitationItem {
                locator,
                expected_cite: info.source.cite.clone(),
                ..CitationItem::new(item)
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
                link::Operation::Cite(Box::new(request), quote, binding, made, notice, Box::new(act)),
            )));
        }
        let reply = copy_citation(engine, &request, quote, notice, &act, &Cancellation::default())?;
        if !matches!(reply, Reply::Citation { .. }) {
            self.cited(made, cx);
        }
        Ok(link::Turn::Ready(reply))
    }
}

fn cite_label(adds: bool) -> String {
    word(
        if adds {
            "preview-cite"
        } else {
            "picker-native-copy-citation"
        },
        &[],
    )
}

fn proposal(act: &Act, request: &CitationRequest, text: &str, adds: bool) -> Result<Option<Reply>, EngineError> {
    if act.preview != Some(true) && act.revision.is_none() {
        return Ok(None);
    }
    let bytes = serde_json::to_vec(&(act.doc, act.page, act.selection, adds, request, text))
        .map_err(|_| ErrorCode::Internal)?;
    let revision = Fingerprint::of_bytes(&bytes).as_str().to_owned();
    Ok(
        (act.preview == Some(true) || act.revision.as_ref() != Some(&revision)).then(|| Reply::Citation {
            label: cite_label(adds),
            revision,
            text: text.to_owned(),
        }),
    )
}

fn copy_citation(
    engine: &Engine,
    request: &CitationRequest,
    quote: Option<String>,
    notice: Option<String>,
    act: &Act,
    cancel: &Cancellation,
) -> Result<Reply, EngineError> {
    use ibis_core::contract::{CitationError, ItemOutcome, LossField};
    let cite = engine.cite(request, cancel)?;
    if let [ItemOutcome::Refused { error, .. }] = cite.outcomes.as_slice() {
        return Err(EngineError::citation(*error));
    }
    cite.copy_content(1).ok_or(ErrorCode::BadInput)?;
    if cite.losses.iter().any(|loss| loss.field == LossField::Locator) {
        return Err(EngineError::citation(CitationError::UnsupportedOutput));
    }
    if let Some(reply) = proposal(act, request, &cite.text, false)? {
        return Ok(reply);
    }
    if quote.is_none() && comparison::takes(act.action) {
        return Err(ErrorCode::BadInput.into());
    }
    if let Some(quote) = quote {
        if comparison::takes(act.action) {
            let (text, copied) = comparison::with(act.action, &quote, &cite.text);
            let notice = notice.into_iter().chain([copied]).collect::<Vec<_>>().join(" ");
            return Ok(effect(Effect::Copy {
                text,
                html: None,
                rtf: None,
                notice: Some(notice),
            }));
        }
        let text = format!("{quote} {}", cite.text);
        let html = cite.html.map(|citation| format!("{} {citation}", escape_html(&quote)));
        let rtf = cite.rtf.and_then(|citation| quote_rtf(&quote, &citation));
        return Ok(effect(Effect::Copy {
            text,
            html,
            rtf,
            notice,
        }));
    }
    Ok(effect(Effect::Copy {
        notice,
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

fn staged_file(result: Result<PathBuf, EngineError>) -> Result<Reply, EngineError> {
    let path = match result {
        Ok(path) => path,
        Err(error) if error.reason == Some(ErrorReason::DestinationUnwritable) => {
            return Ok(failed_action("preview-error-share-space"));
        }
        Err(error) => return Err(error),
    };
    Ok(effect(Effect::File {
        name: path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(unavailable)?
            .into(),
        path: path.to_str().ok_or_else(unavailable)?.into(),
    }))
}

fn failed_action(key: &str) -> Reply {
    Reply::Failure {
        title: String::new(),
        message: word(key, &[]),
        no_pdf: false,
        recovery: None,
        retry: false,
    }
}

fn effect(value: Effect) -> Reply {
    Reply::Effect {
        value,
        relabeled: Vec::new(),
        selected: None,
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
        Err(crate::service::reading::pdf_changed())
    }
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\n', "<br>")
}

/// Where to open a page to read these words: an inch above them, in thousandths
/// of a point, so the lines before them are in view.
fn before(page: u32, words: &[PreviewRect]) -> PreviewPlace {
    PreviewPlace {
        page,
        y: words.first().map_or(0, |line| line.top.saturating_sub(72_000).max(0)),
    }
}

pub(super) fn quote_hit(page: u32, text: &PageText, quote: &str, require_unique: bool) -> Option<PreviewHit> {
    let (range, snippet) = if require_unique {
        (PageWords::quote_on_pdf(&text.text, quote)?, quote.to_owned())
    } else {
        let words = PageWords::new(&text.text);
        let hit = words.matches(&PageWords::query(quote)).next()?;
        (hit.chars, hit.quote)
    };
    let rects = text_rects(text, range.start, range.end);
    rects.first()?;
    Some(PreviewHit {
        place: before(page, &rects),
        rects,
        snippet,
        sentence: None,
    })
}

/// Where a search's words are on a page, to mark them there.
pub(super) fn passage_hit(page: u32, text: &PageText, passage: &Passage) -> Option<PreviewHit> {
    let place = passage.place(&text.text)?;
    let rects: Vec<_> = place
        .found
        .iter()
        .flat_map(|found| text_rects(text, found.start, found.end))
        .collect();
    let snippet = |range: &std::ops::Range<usize>| PageWords::selection(&text.text, range.clone());
    let words = sentence(&text.text, &place.found, &passage.mentions(&text.text));
    Some(PreviewHit {
        place: before(page, &rects),
        rects,
        snippet: place.found.iter().map(snippet).collect::<Vec<String>>().join(" … "),
        sentence: Some(words).filter(|words| !words.is_empty()),
    })
}

/// The most characters of one sentence to show, and how many of them come before the found words
/// when it is longer.
const SENTENCE: usize = 240;
const LEAD: usize = 80;

/// Words that end with a full stop in the middle of a sentence, as papers use them.
const SHORT: [&str; 16] = [
    "al", "ca", "cf", "ch", "dr", "ed", "eq", "eqs", "fig", "figs", "no", "pp", "prof", "st", "vol", "vs",
];

/// Where the sentences of a page are. "Vale et al. The", "Fig. 3A" and "J. Marsh" end none.
fn sentences(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut sentences: Vec<std::ops::Range<usize>> = Vec::new();
    for (start, piece) in text.split_sentence_bound_indices() {
        let end = start + piece.trim_end().len();
        match sentences.last_mut() {
            Some(last) if goes_on(&text[last.clone()]) && !text[last.end..start].contains('\n') => last.end = end,
            _ => sentences.push(start..end),
        }
    }
    sentences
}

fn goes_on(piece: &str) -> bool {
    let Some(word) = piece
        .strip_suffix('.')
        .and_then(|piece| piece.rsplit(|c: char| !c.is_alphabetic()).next())
    else {
        return false;
    };
    // "e.g. Norway" and "i.e. Norway"
    let latin = ["e.g.", "i.e."].iter().any(|short| piece.ends_with(short));
    let mut letters = word.chars();
    let initial = letters.next().is_some_and(char::is_uppercase) && letters.next().is_none();
    latin || initial || SHORT.contains(&word.to_lowercase().as_str())
}

/// The sentences the found words are in, as they read, with every searched word in them marked. Two
/// at the most; a long one is cut between words.
fn sentence(raw: &str, found: &[std::ops::Range<usize>], mentions: &[std::ops::Range<usize>]) -> Vec<PreviewWords> {
    let page = PageWords::new(raw);
    let text = page.text.as_str();
    let bytes = |chars: &[std::ops::Range<usize>]| -> Vec<std::ops::Range<usize>> {
        let places = chars.iter().map(|chars| page.bytes(chars));
        places.filter(|at| !at.is_empty()).collect()
    };
    let (found, mentions) = (bytes(found), bytes(mentions));
    let back = |from: usize, count: usize| text[..from].char_indices().rev().nth(count).map_or(0, |(at, _)| at);
    let ahead = |from: usize, count: usize| {
        text[from..]
            .char_indices()
            .nth(count)
            .map_or(text.len(), |(at, _)| from + at)
    };
    let mut words: Vec<PreviewWords> = Vec::new();
    let mut add = |text: &str, found: bool| match words.last_mut() {
        _ if text.is_empty() => (),
        Some(last) if last.found == found => last.text.push_str(&text.replace('\n', " ")),
        _ => words.push(PreviewWords {
            text: text.replace('\n', " "),
            found,
        }),
    };
    let mut shown = 0;
    for whole in sentences(text) {
        let inside: Vec<_> = found
            .iter()
            .map(|at| at.start.max(whole.start)..at.end.min(whole.end))
            .filter(|at| at.start < at.end)
            .collect();
        let Some(first) = inside.first().cloned() else { continue };
        if shown == 2 {
            break;
        }
        let long = text[whole.clone()].chars().count() > SENTENCE;
        let mut cut = whole.clone();
        if long {
            let lead = back(first.start, LEAD).max(whole.start);
            if lead > whole.start {
                cut.start = text[lead..first.start]
                    .find(' ')
                    .map_or(first.start, |at| lead + at + 1);
            }
            let end = ahead(cut.start, SENTENCE).min(whole.end);
            if end < whole.end {
                cut.end = text[first.end.min(end)..end]
                    .rfind(' ')
                    .map_or(end, |at| first.end.min(end) + at);
            }
        }
        if shown > 0 {
            add(" ", false);
        }
        if cut.start > whole.start {
            add("… ", false);
        }
        let mut at = cut.start;
        let mut marks = inside;
        marks.extend(mentions.iter().cloned());
        marks.sort_by_key(|mark| mark.start);
        for found in marks
            .iter()
            .filter(|found| found.end <= cut.end && found.start >= cut.start)
        {
            if found.end <= at {
                continue;
            }
            add(&text[at.min(found.start)..found.start], false);
            add(&text[found.start.max(at)..found.end], true);
            at = found.end.max(at);
        }
        add(&text[at..cut.end], false);
        if cut.end < whole.end {
            add(" …", false);
        }
        shown += 1;
    }
    words
}

/// The sentence that a search found a reference by.
pub(crate) fn said(said: &Said) -> Vec<PreviewWords> {
    sentence(&said.text, &said.place.found, &said.mentions)
}

/// The first sentence of an abstract.
pub(crate) fn opening(text: &str) -> Option<String> {
    let text = ibis_core::model::reading_text(text);
    let heading = "abstract";
    let body = match text.get(..heading.len()) {
        Some(first) if first.eq_ignore_ascii_case(heading) => text[heading.len()..]
            .strip_prefix(|c: char| !c.is_alphanumeric())
            .map_or(&text[..], str::trim_start),
        _ => &text[..],
    };
    // Enough for one sentence: the rest of a long abstract is not read.
    let start = body
        .char_indices()
        .nth(4 * SENTENCE)
        .map_or(body, |(end, _)| &body[..end]);
    let first = start
        .split(char::is_whitespace)
        .next()
        .filter(|word| !word.is_empty())?;
    let words = sentence(start, std::slice::from_ref(&(0..first.chars().count())), &[]);
    Some(words.into_iter().map(|words| words.text).collect()).filter(|text: &String| !text.is_empty())
}

/// What to say about the page a search's words opened. Nothing when it is the only one.
fn passage_notice(sought: Sought) -> Option<String> {
    Some(match sought {
        Sought { pages: 0, .. } => word("preview-passage-missing", &[]),
        Sought { whole: false, .. } => word("preview-passage-partly", &[]),
        Sought { pages: 1, .. } => return None,
        Sought { pages, .. } => word("preview-passage-several", &[("count", &pages.to_string())]),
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

/// Enter review mode from the opening mark so typing a quotation never
/// jumps the Reader to a partial match.
fn quotation(query: &str) -> Option<&str> {
    let (open, close) = [('"', '"'), ('“', '”'), ('«', '»')]
        .into_iter()
        .find(|(open, _)| query.starts_with(*open))?;
    let words = query.strip_prefix(open)?;
    Some(words.strip_suffix(close).unwrap_or(words).trim())
}

/// Report any limit that kept candidates out of the sidebar.
fn find_quotation(
    original: &str,
    previous: Option<(&PageText, &PageInfo)>,
    (info, text): (&PageInfo, &PageText),
    hits: &mut Vec<PreviewHit>,
    approximate: &mut Vec<PreviewHit>,
) -> Option<&'static str> {
    const LIMIT: usize = 100;
    let Ok(candidates) = crate::service::reading::quotation_hits(
        original,
        previous.map(|(text, info)| (text.text.as_str(), info.label.as_deref())),
        (&text.text, info.label.as_deref()),
        LIMIT + 1,
        || Ok::<(), std::convert::Infallible>(()),
    );
    let mut limited = (candidates.len() > LIMIT).then_some("preview-quote-limited");
    for candidate in candidates.into_iter().take(LIMIT) {
        // Bound retained geometry across a whole book, without displacing
        // any exact hit on a later page.
        if !candidate.exact && approximate.len() >= LIMIT {
            limited = Some("preview-find-incomplete");
            continue;
        }
        let (start, page) = previous.filter(|_| candidate.across).unwrap_or((text, info));
        let rects = text_rects(start, candidate.chars.start, candidate.chars.end);
        let label = if candidate.exact {
            "quote-exact"
        } else {
            "quote-approximate"
        };
        let number = page.page.to_string();
        let mark = if candidate.across {
            word(
                "preview-quote-across",
                &[("page", &number), ("next", &info.page.to_string())],
            )
        } else {
            word("preview-pdf-page", &[("page", &number)])
        };
        let output = if candidate.exact { &mut *hits } else { &mut *approximate };
        output.push(PreviewHit {
            place: before(page.page, &rects),
            rects,
            snippet: format!("{mark} · {} · {}", word(label, &[]), candidate.context),
            sentence: None,
        });
    }
    limited
}

fn find_page(query: &str, page: u32, words: &PageText, hits: &mut Vec<PreviewHit>) {
    let reading = PageWords::new(&words.text);
    let prefixes = ["fig ", "fig. ", "figure "];
    let number = prefixes
        .iter()
        .find_map(|prefix| query.strip_prefix(prefix))
        .filter(|n| {
            let digits = n.strip_prefix(|c: char| c.is_ascii_alphabetic()).unwrap_or(n);
            !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()) || ibis_core::locator::is_roman(n)
        });
    let aliases = number
        .into_iter()
        .flat_map(|n| prefixes.map(|p| format!("{p}{n}")))
        .filter(|q| q != query);
    let first = hits.len();
    for q in std::iter::once(query.to_owned()).chain(aliases) {
        for hit in reading.matches(&q) {
            if hits.len() >= 500 {
                return;
            }
            if q != query
                && (reading.text[..hit.bytes.start].ends_with(char::is_alphanumeric)
                    || reading.text[hit.bytes.end..].starts_with(char::is_alphanumeric))
            {
                continue;
            }
            let rects = text_rects(words, hit.chars.start, hit.chars.end);
            hits.push(PreviewHit {
                place: before(page, &rects),
                rects,
                snippet: hit.quote,
                sentence: None,
            });
        }
    }
    if number.is_some() {
        hits[first..].sort_by_key(|h| h.place.y);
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

#[derive(Debug)]
enum Gap {
    Failed(u32),
    NoText(u32),
}

fn select_pages(id: u64, select: &Select, pages: &[(PageInfo, Option<PageText>)]) -> Result<Selection, Gap> {
    let mut text = Vec::new();
    let mut rects = Vec::new();
    let mut region = None;
    // Inspect has finished. A missing entry means the page itself failed.
    let mut pages = pages.iter();
    for n in select.from.page..=select.to.page {
        let (page, words) = pages.next().filter(|(page, _)| page.page == n).ok_or(Gap::Failed(n))?;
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
                let words = words.as_ref().ok_or(Gap::Failed(n))?;
                let inside = start.is_none() && end.is_none();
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
                                let (x, y) = glyph_center(r);
                                let dx = i64::from(point.x) - i64::from(x);
                                let dy = i64::from(point.y) - i64::from(y);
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
                let (Some(first), Some(last)) = (
                    index(start, 0),
                    index(end, words.text.chars().count().saturating_sub(1)),
                ) else {
                    continue;
                };
                let (mut lo, mut hi) = (first.min(last), first.max(last));
                // Over a page break, the number printed on the page is no part
                // of what it says.
                let (above, below) = crate::service::reading::printed_number(&words.text, page.label.as_deref());
                if start.is_none() {
                    lo = lo.max(above);
                }
                if end.is_none() {
                    hi = hi.min(below.saturating_sub(1));
                }
                if (start.is_none() || end.is_none()) && (lo > hi || below == 0) {
                    if inside {
                        return Err(Gap::NoText(n));
                    }
                    continue;
                }
                let (lo, hi) = (
                    unit(&words.text, select.mode, lo).0,
                    unit(&words.text, select.mode, hi).1,
                );
                let part = PageWords::selection(&words.text, lo..hi);
                if inside
                    && (!crate::service::reading::page_body(&words.text, page.label.as_deref())
                        || !ibis_sources::reading::has_searchable_text(&part))
                {
                    return Err(Gap::NoText(n));
                }
                if part.is_empty() {
                    continue;
                }
                text.push((n, part));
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
    // Recognized words need no boxes. Regions use the drag itself.
    Ok(Selection {
        id,
        first: text.first().map_or(select.from.page, |part| part.0),
        last: text.last().map_or(select.to.page, |part| part.0),
        text: text.into_iter().map(|(_, part)| part).collect::<Vec<_>>().join("\n"),
        pages: String::new(),
        rects,
        region,
    })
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

/// One highlight as the list shows it: its words, then its page and note.
fn highlight(
    (mark, places): (ibis_sources::zotero_local::ItemAnnotation, Vec<PreviewSelectionPage>),
) -> PreviewHighlight {
    let said = |text: String| Some(text).filter(|text| !text.trim().is_empty());
    let mut lines = [said(PageWords::new(&mark.text).text), said(mark.comment)]
        .into_iter()
        .flatten();
    let title = lines.next();
    let page = mark
        .page_label
        .map(|page| word("word-pane-printed-page", &[("page", &page)]));
    let detail: Vec<_> = page.into_iter().chain(lines).collect();
    PreviewHighlight {
        id: mark.key,
        title: title.unwrap_or_else(|| word("preview-highlight-area", &[])),
        detail: (!detail.is_empty()).then(|| detail.join(" · ")),
        color: mark.color,
        place: places.first().map(|first| PreviewPlace {
            page: first.page,
            y: first.rects.iter().map(|rect| rect.top).min().unwrap_or(0),
        }),
        places,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::{ErrorReason, LibraryId};
    use serde_json::json;

    #[test]
    fn a_highlight_reads_as_its_words_then_its_page_and_note() {
        let rect = |top| PreviewRect {
            left: 0,
            top,
            right: 10,
            bottom: top + 5,
        };
        let places = vec![PreviewSelectionPage {
            page: 3,
            rects: vec![rect(90), rect(40)],
        }];
        let row = |text: &str, comment: &str, page: Option<&str>, places| {
            let row = highlight((
                ibis_sources::zotero_local::ItemAnnotation {
                    key: "A".into(),
                    attachment: "B".into(),
                    kind: ibis_sources::zotero_local::AnnotationKind::Highlight,
                    text: text.into(),
                    comment: comment.into(),
                    page_label: page.map(Into::into),
                    color: None,
                    places: vec![],
                },
                places,
            ));
            let detail = row.detail.as_deref().map(catalogue::unmarked);
            (row.title, detail, row.place)
        };
        let (title, detail, place) = row("Reeds slow the tide", "Check this", Some("417"), places);
        assert_eq!(
            (title.as_str(), detail.as_deref()),
            ("Reeds slow the tide", Some("p. 417 · Check this"))
        );
        assert_eq!(place, Some(PreviewPlace { page: 3, y: 40 }));
        let (title, detail, place) = row("", "Only a note", None, vec![]);
        assert_eq!((title.as_str(), detail, place), ("Only a note", None, None));
        assert_eq!(row(" ", "", None, vec![]).0, "Marked Area");
    }

    #[test]
    fn peek_page_keeps_the_explanation_out_of_the_label() {
        let info = PageInfo {
            page: 3,
            width: 600,
            height: 800,
            rotation: 0,
            label: None,
        };
        let reply = View::default().page(&info, 9);
        assert_eq!(reply.cite_label, "Copy Citation");
        assert_eq!(reply.short, "PDF page 3");
        assert_ne!(reply.indicator, "PDF page 3");

        let mut view = View::default();
        view.confirmed.insert(3, "iv".into());
        assert_eq!(view.page(&info, 9).short, "iv");
        let (_root, attached, _) = reader_with_printed_pages();
        let page = attached.page(&info, 3);
        let reader = page.reader.unwrap();
        assert_eq!(reader.page, info.page);
        assert_eq!(reader.printed, page.label);
        assert_eq!(reader.printed.as_deref(), Some("43"));
    }

    #[test]
    fn open_pdf_names_the_file_type() {
        assert_eq!(word("preview-open", &[]), "Open PDF");
        assert_eq!(word("preview-recent", &[]), "Open PDF…");
    }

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
        // A link from a loose file cannot be re-resolved as a library attachment.
        assert!(source.reader_page(&revision, 1, Some("iv")).is_none());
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
    fn failed_page_metadata_counts_in_every_find_batch() {
        for failed in [1, 2] {
            let mut view = View::default();
            for page in 1..=2 {
                let info = PageInfo {
                    page,
                    width: 600,
                    height: 800,
                    rotation: 0,
                    label: None,
                };
                let text = PageText {
                    text: "A searchable page about the tide.".into(),
                    chars: vec![],
                    runs: vec![],
                };
                let pages = if page == failed {
                    vec![]
                } else {
                    vec![(info, Some(text))]
                };
                let hits = view.find_batch("lantern".into(), page - 1, page, 2, false, pages);
                assert_eq!(hits.done, page == 2);
                assert_eq!(
                    hits.notice,
                    hits.done
                        .then(|| format!("No matches. Couldn’t search PDF page {failed}"))
                );
            }
        }
    }

    #[test]
    fn find_marks_both_halves_of_a_broken_word() {
        let first = PreviewRect {
            left: 1,
            top: 2,
            right: 3,
            bottom: 4,
        };
        let last = PreviewRect {
            top: 5,
            bottom: 7,
            ..first
        };
        for split in ["\u{2}", "\u{fffe}", "\u{ad}", "-\r\n  "] {
            let head = format!("É well-known represen{split}");
            let end = head.chars().count() as u32;
            let words = PageText {
                text: format!("{head}tative"),
                chars: (0..end + 6)
                    .map(|i| PreviewChar {
                        rect: Some(if i < end { first } else { last }),
                        font_size: 12,
                    })
                    .collect(),
                runs: vec![
                    PreviewRun {
                        start: 0,
                        end,
                        rect: first,
                    },
                    PreviewRun {
                        start: end,
                        end: end + 6,
                        rect: last,
                    },
                ],
            };
            for query in [
                "representative",
                "represen-tative",
                "repre-sentative",
                "well-known",
                "wellknown",
            ] {
                let mut hits = Vec::new();
                find_page(query, 1, &words, &mut hits);
                assert_eq!(hits.len(), usize::from(query != "wellknown"));
                if query.starts_with("rep") {
                    assert_eq!(hits[0].rects, [first, last]);
                }
            }
        }
    }

    const WORDS: &str = include_str!("../../../../fixtures/page-words.txt");

    fn printed(text: &str) -> PageText {
        let mut page = PageText {
            text: text.into(),
            chars: vec![],
            runs: vec![],
        };
        for (n, line) in text.split_inclusive('\n').enumerate() {
            let start = page.chars.len() as u32;
            let rect = PreviewRect {
                left: 10,
                right: 100,
                top: n as i32 * 1000,
                bottom: n as i32 * 1000 + 100,
            };
            page.chars.extend(line.chars().zip(0..).map(|(_, left)| PreviewChar {
                rect: Some(PreviewRect {
                    left: left * 200,
                    right: left * 200 + 100,
                    ..rect
                }),
                font_size: 12000,
            }));
            page.runs.push(PreviewRun {
                start,
                end: page.chars.len() as u32,
                rect,
            });
        }
        page
    }

    fn sheet(page: u32, content: &str) -> (PageInfo, Option<PageText>) {
        (
            PageInfo {
                page,
                width: 600_000,
                height: 800_000,
                rotation: 0,
                label: Some((page + 10).to_string()),
            },
            Some(printed(content)),
        )
    }

    #[test]
    fn a_selection_never_leaves_the_window_across_a_gap() {
        let drag = Select {
            doc: 1,
            from: Point { page: 1, x: 0, y: 0 },
            to: Point { page: 3, x: 4000, y: 0 },
            mode: Mode::Text,
        };
        let mut view = View::default();
        let pages = || vec![sheet(1, "The tide"), sheet(2, "will turn"), sheet(3, "at dawn.")];
        for missing in [None, Some(""), Some("   "), Some("12")] {
            let Reply::Selection { value } = view.selected(1, &drag, pages()) else {
                panic!()
            };
            assert_eq!(value.text, "The tide\nwill turn\nat dawn.");
            assert_eq!(value.pages, "11–13");
            let mut gap = pages();
            gap[1].1 = missing.map(printed);
            let Reply::Failure { message, .. } = view.selected(2, &drag, gap) else {
                panic!()
            };
            let why = if missing.is_none() {
                "Ibis can’t read text on page 12."
            } else {
                "Page 12 has no text to read."
            };
            assert_eq!(message, format!("{why} Select text on one side of that page."));
            assert!(view.selection.is_none());
        }
        let mut gap = pages();
        gap.remove(1);
        assert!(matches!(view.selected(3, &drag, gap), Reply::Failure { .. }));
        for (middle, usable) in [
            ("12", false),
            ("– 12 –", false),
            ("12 34", true),
            ("in 1204", true),
            ("−12", true),
            ("(12)", true),
        ] {
            let mut book = pages();
            book[1] = sheet(2, middle);
            book[1].0.label = None;
            assert_eq!(
                matches!(view.selected(4, &drag, book), Reply::Selection { .. }),
                usable,
                "{middle}"
            );
        }
        // Recognition gives words without boxes for a whole page.
        let mut recognized = pages();
        for character in &mut recognized[1].1.as_mut().unwrap().chars {
            character.rect = None;
        }
        let Reply::Selection { value } = view.selected(4, &drag, recognized) else {
            panic!()
        };
        assert_eq!(value.text, "The tide\nwill turn\nat dawn.");
        assert_eq!(value.pages, "11–13");
    }

    #[test]
    fn quoted_find_offers_context_without_moving_or_selecting_even_when_the_words_changed() {
        let mut view = View {
            place: Some(PreviewPlace { page: 1, y: 0 }),
            ..Default::default()
        };
        let query = "“The ships reached port”";
        let first = view.find_batch(query.into(), 0, 1, 2, false, vec![sheet(1, "The boats reached port.")]);
        assert!(first.review && !first.done);
        assert!(
            first.hits.is_empty(),
            "F3 must not take an approximate hit before later exact matches"
        );
        let second = view.find_batch(
            query.into(),
            1,
            2,
            2,
            false,
            vec![sheet(2, "East. The ships reached port. West. The ships reached port.")],
        );
        assert!(second.done && second.review && second.notice.is_none());
        assert_eq!(second.hits.len(), 3);
        assert_eq!(second.hits[2].place.page, 1);
        assert!(second.hits[2].snippet.contains("Approximate"));
        assert!(second.hits[2].snippet.contains("The boats reached port"));
        assert!(
            second.hits[..2]
                .iter()
                .all(|hit| hit.snippet.contains("Exact") && hit.place.page == 2)
        );
        assert_ne!(second.hits[0].snippet, second.hits[1].snippet);
        assert!(second.hits[0].rects != second.hits[1].rects);
        assert_eq!(view.place.unwrap().page, 1);
        assert!(view.selection.is_none());
        let near = view.find_batch(query.into(), 0, 1, 1, false, vec![sheet(1, "The boats reached port.")]);
        assert!(near.notice.is_none() && near.hits.len() == 1);
        assert!(near.hits[0].snippet.contains("Approximate"));
        view.find_batch(query.into(), 0, 1, 2, false, vec![sheet(1, "The boats reached port.")]);
        let missing = view.find_batch(query.into(), 0, 1, 1, false, vec![sheet(1, "No sign of land.")]);
        assert!(missing.hits.is_empty());
        assert_eq!(missing.notice, Some(word("quote-missing", &[])));
        let unread = view.find_batch(query.into(), 0, 1, 1, false, vec![]);
        assert_ne!(unread.notice, missing.notice);
    }

    #[test]
    fn a_quotation_can_cross_a_find_batch_but_not_a_gap_or_a_query_change() {
        let query = "“The ships reached port”";
        let mut view = View::default();
        let first = sheet(2, "12\nÉté. The ships\n");
        let expected = text_rects(first.1.as_ref().unwrap(), 8, 17);
        let batch = view.find_batch(query.into(), 0, 2, 3, false, vec![sheet(1, "Preface"), first]);
        assert!(batch.hits.is_empty());
        let last = view.find_batch(query.into(), 2, 3, 3, false, vec![sheet(3, "13\nreached port.")]);
        assert!(last.review && last.done && last.notice.is_none());
        assert_eq!(last.hits.len(), 1);
        let hit = &last.hits[0];
        assert!(hit.snippet.contains("PDF pages 2–3") && hit.snippet.contains("Exact"));
        assert_eq!(hit.place.page, 2);
        assert_eq!(hit.rects, expected);
        assert!(!hit.rects.is_empty());
        let gap = view.find_batch(
            query.into(),
            0,
            3,
            3,
            false,
            vec![sheet(1, "The ships"), sheet(3, "reached port.")],
        );
        assert!(gap.hits.is_empty() && gap.notice.is_some());
        view.find_batch("“another query”".into(), 0, 1, 2, false, vec![sheet(1, "The ships")]);
        let changed = view.find_batch(query.into(), 1, 2, 2, false, vec![sheet(2, "reached port.")]);
        assert!(changed.hits.is_empty());
        assert_eq!(changed.notice, Some(word("preview-find-incomplete", &[])));
    }

    #[test]
    fn find_keeps_the_hits_and_names_both_a_scan_and_a_failed_page() {
        for query in ["tide", "moon"] {
            let mut view = View::default();
            let first = view.find_batch(query.into(), 0, 2, 4, false, vec![sheet(1, "Tide"), sheet(2, "")]);
            assert!(first.notice.is_none());
            let last = view.find_batch(query.into(), 2, 4, 4, false, vec![sheet(4, "Low tide")]);
            let notice = "Couldn’t search 2 PDF pages (2–3)";
            if query == "tide" {
                assert_eq!((first.hits.len(), last.hits.len()), (1, 1));
                assert_eq!(last.notice.as_deref(), Some(notice));
            } else {
                assert!(first.hits.is_empty() && last.hits.is_empty());
                assert_eq!(last.notice.unwrap(), format!("No matches. {notice}"));
            }
        }
    }

    #[test]
    fn find_reads_scanned_pages_on_request_and_remembers_their_words() {
        let mut view = View::default();
        view.scans.readable = true;
        let scan = |page, text: &str| (sheet(page, "").0, Some(jobs::recognized(text.into())));
        let first = view.find_batch("tide".into(), 0, 2, 4, false, vec![sheet(1, "Tide"), sheet(2, "")]);
        assert!(first.scans.is_none());
        let last = view.find_batch("tide".into(), 2, 4, 4, false, vec![sheet(3, ""), sheet(4, "Moon")]);
        assert_eq!(last.scans.as_deref(), Some("Read 2 Scanned Pages"));

        // Again from the first page. Each scan is a batch of its own.
        assert_eq!(view.scans.batch(0, 2), (1, false));
        let first = view.find_batch("tide".into(), 0, 1, 4, true, vec![sheet(1, "Tide")]);
        assert_eq!(first.reading.as_deref(), Some("Reading scanned page 1 of 2…"));
        assert_eq!(view.scans.batch(1, 3), (2, true));
        let read = view.find_batch("tide".into(), 1, 2, 4, true, vec![scan(2, "The low tide")]);
        assert_eq!((read.hits.len(), read.hits[0].place.page), (1, 2));
        assert_eq!(read.reading.as_deref(), Some("Reading scanned page 2 of 2…"));
        // The third page took too long: it is named, and not offered again.
        assert_eq!(view.scans.batch(2, 4), (3, true));
        view.find_batch("tide".into(), 2, 3, 4, true, vec![]);
        let last = view.find_batch("tide".into(), 3, 4, 4, true, vec![sheet(4, "Moon")]);
        assert!(last.done && last.scans.is_none() && last.reading.is_none());
        assert_eq!(last.notice.as_deref(), Some("Couldn’t search PDF page 3"));

        // The next search needs no recognition for the page already read.
        let again = view.find_batch("low".into(), 0, 2, 4, false, vec![sheet(1, "Tide"), sheet(2, "")]);
        assert_eq!(again.hits.len(), 1);
        let last = view.find_batch("low".into(), 2, 4, 4, false, vec![sheet(3, ""), sheet(4, "Moon")]);
        assert!(last.scans.is_none());
        assert_eq!(last.notice.as_deref(), Some("Couldn’t search PDF page 3"));
    }

    #[test]
    fn wrapped_find_marks_both_lines() {
        let (a, b) = WORDS.trim().split_once("\n\n").unwrap();
        for (page, query) in [
            (a, "cold season"),
            (a, "well-known problem"),
            (a, "wellknown problem"),
            (b, "representative"),
            (b, "climate change"),
            ("中文\n文字", "中文文字"),
        ] {
            let mut hits = vec![];
            find_page(query, 1, &printed(page), &mut hits);
            assert_eq!(hits.len(), 1, "{query}");
            assert_eq!(hits[0].rects.len(), 2);
        }
    }

    #[test]
    fn captions_also_find_prose() {
        for (page, query, count) in [
            (WORDS, "table salt", 1),
            ("Fig. IV here\nSee Figure IV", "figure iv", 2),
            ("Fig. A3 here", "figure a3", 1),
            ("Fig. salt here", "figure salt", 0),
            ("Fig. civil here", "figure civil", 0),
        ] {
            let mut hits = vec![];
            find_page(query, 1, &printed(page), &mut hits);
            assert_eq!(hits.len(), count, "{query}");
        }
    }

    #[test]
    fn copy_and_highlight_agree() {
        let page = PageInfo {
            page: 1,
            width: 600000,
            height: 800000,
            rotation: 0,
            label: None,
        };
        let point = |y| Point { page: 1, x: 10, y };
        let select = Select {
            doc: 1,
            from: point(0),
            to: Point { x: 1000, ..point(3000) },
            mode: Mode::Text,
        };
        let text = printed("well\u{2}\nknown repre\u{2}sentative\n\nﬁ\u{fffe}sh!");
        let selected = select_pages(1, &select, &[(page, Some(text.clone()))]).unwrap();
        assert_eq!(selected.text, "well-known representative\n\nfish!");
        assert!(quote_hit(1, &text, &selected.text, false).is_some());
    }

    #[test]
    fn text_find_treats_page_prefix_as_document_text() {
        let text = printed("See page 17");
        let rect = text_rects(&text, 4, 11)[0];
        let mut hits = Vec::new();
        find_page("page 17", 2, &text, &mut hits);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].place, PreviewPlace { page: 2, y: 0 });
        assert_eq!(hits[0].rects, [rect]);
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
                sought: None,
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
        let mut picker = crate::picker::PickerSession::default();
        let mut cx = Context {
            engine: &engine,
            settings: &settings,
            picker: Some(&mut picker),
            places: None,
            library: None,
            links: Default::default(),
            profile: None,
            output: None,
            output_locale: None,
            loaded: true,
        };
        view.keep(PageInfo {
            page: 3,
            width: 600,
            height: 800,
            rotation: 0,
            label: Some("xiv".into()),
        });
        assert_eq!(view.serve(3, 3, &cx).unwrap().cite_label, "Cite");
        cx.picker = None;
        assert_eq!(view.serve(3, 3, &cx).unwrap().cite_label, "Copy Citation");
        let mut ask = Act::new(1, Action::Cite);
        ask.page = Some(3);
        ask.selection = Some(4);
        ask.preview = Some(true);
        let Reply::Citation {
            revision, text: shown, ..
        } = view.act(ask.clone(), &mut cx).unwrap()
        else {
            panic!("expected a proposed citation");
        };
        assert!(shown.contains("xiv"));
        assert_eq!(view.cited_from, None);
        ask.preview = None;
        ask.revision = Some(revision);
        ask.pages = Some(PreviewPageField {
            text: String::new(),
            filled: Some("xiv".into()),
        });
        let Reply::Citation { text, .. } = view.act(ask.clone(), &mut cx).unwrap() else {
            panic!("a stale proposal must not copy");
        };
        assert!(!text.contains("xiv"));
        assert_eq!(view.cited_from, None);
        ask.pages = None;
        let Reply::Effect {
            value: Effect::Copy { text, .. },
            ..
        } = view.act(ask, &mut cx).unwrap()
        else {
            panic!("expected the reviewed citation");
        };
        assert_eq!(text, shown);
        // On page 2 the field cites that page, but Cite Selection still cites the passage on page 3.
        let act = |name| decode(serde_json::json!({"doc":1,"action":name,"page":2,"selection":4})).unwrap();
        assert!(matches!(
            view.act(act("cite"), &mut cx).unwrap(),
            Reply::Effect {
                value: Effect::Page { .. },
                ..
            }
        ));
        view.confirmed.insert(2, "xiii".into());
        for (action, expected) in [("cite", "xiii"), ("cite-selection", "xiv")] {
            let mut request = act(action);
            request.preview = Some(true);
            let Reply::Citation {
                revision,
                text: proposed,
                ..
            } = view.act(request.clone(), &mut cx).unwrap()
            else {
                panic!("expected a proposed citation");
            };
            assert!(proposed.contains(expected), "{proposed}");
            request.preview = None;
            request.revision = Some(revision);
            let Reply::Effect {
                value: Effect::Copy { text, .. },
                ..
            } = view.act(request, &mut cx).unwrap()
            else {
                panic!()
            };
            assert_eq!(text, proposed);
        }

        // The previous selection and the refused drag must both be unusable.
        let drag = Select {
            doc: 1,
            from: Point { page: 1, x: 0, y: 0 },
            to: Point { page: 3, x: 4000, y: 0 },
            mode: Mode::Text,
        };
        let gap = vec![sheet(1, "North"), sheet(2, ""), sheet(3, "wind")];
        assert!(matches!(view.selected(5, &drag, gap), Reply::Failure { .. }));
        for action in [Action::Copy, Action::CopyWithCitation, Action::Cite, Action::Share] {
            assert!(matches!(
                view.act(Act::new(1, action), &mut cx),
                Ok(Reply::Failure { .. })
            ));
            for id in [4, 5] {
                let mut request = Act::new(1, action);
                request.selection = Some(id);
                assert!(matches!(view.act(request, &mut cx), Err(error) if error.code == ErrorCode::NotFound));
            }
        }
        let word = Select {
            to: drag.from,
            mode: Mode::Word,
            ..drag
        };
        assert!(matches!(
            view.selected(6, &word, vec![sheet(1, "")]),
            Reply::Failure { .. }
        ));
        assert!(matches!(
            view.act(Act::new(1, Action::Share), &mut cx),
            Ok(Reply::Failure { .. })
        ));
    }

    fn reader_with_printed_pages() -> (tempfile::TempDir, View, impl Fn(&mut View, Value) -> Reply) {
        let (root, view, run) = reader_pdf(b"%PDF-1.7\ninvented");
        (root, view, move |view: &mut View, act| run(view, act).unwrap())
    }

    fn reader_pdf(
        bytes: &[u8],
    ) -> (
        tempfile::TempDir,
        View,
        impl Fn(&mut View, Value) -> Result<Reply, EngineError> + use<>,
    ) {
        let (root, view, engine) = open_reader(bytes);
        let settings = root.path().join("settings.json");
        let run = move |view: &mut View, act: Value| press_in(view, &engine, &settings, None, act);
        (root, view, run)
    }

    fn press_in(
        view: &mut View,
        engine: &Engine,
        settings: &std::path::Path,
        picker: Option<&mut crate::picker::PickerSession>,
        act: Value,
    ) -> Result<Reply, EngineError> {
        let mut cx = Context {
            engine,
            settings,
            picker,
            places: None,
            library: None,
            links: Default::default(),
            profile: None,
            output: crate::outputs::find("chicago-notes-bibliography").map(|found| found.output.clone()),
            output_locale: None,
            loaded: true,
        };
        view.act(decode(act).unwrap(), &mut cx)
    }

    fn open_reader(bytes: &[u8]) -> (tempfile::TempDir, View, Engine) {
        let root = crate::test_support::scratch().unwrap();
        let bib = root.path().join("voyage.bib");
        std::fs::write(root.path().join("sea.pdf"), bytes).unwrap();
        std::fs::write(
            &bib,
            "@book{tide,title={Wind},author={Vale, Ada},year={2026},file={:sea.pdf:PDF}}",
        )
        .unwrap();
        let cancel = Cancellation::default();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file_id(&bib, &cancel).unwrap();
        let target = PreviewTarget::Item {
            item: ItemSelector::Key("tide".into()),
            attachment: None,
        };
        let (source, revision, _) = engine.preview_snapshot(target, &cancel).unwrap();
        let view = View {
            info: Some(Arc::new(PreviewDocument {
                source,
                revision,
                pages: 3,
                first: Err(RenderError::Page),
                at: None,
                hit: None,
                sought: Some(Sought { pages: 0, whole: true }),
                shown: None,
            })),
            labels: Some(vec![Some("41".into()), Some("42".into()), Some("43".into())]),
            unplaced: Some(1),
            ..View::default()
        };
        (root, view, engine)
    }

    #[test]
    fn return_cites_the_page_through_the_picker_and_shift_return_goes_back_to_search() {
        use crate::picker::tests::{act, session};
        let (root, mut view, engine) = open_reader(b"%PDF-1.7\ninvented");
        view.unplaced = None;
        let settings = root.path().join("settings.json");
        let mut picker = session(&engine, "pandoc");
        act(&mut picker, &engine, json!({"intent":"type","query":"wind"}));
        let mut press = |picker: &mut crate::picker::PickerSession, action: &str, page: u32| {
            let act = json!({"doc":1,"action":action,"page":page});
            match press_in(&mut view, &engine, &settings, Some(picker), act).unwrap() {
                Reply::Effect {
                    value: Effect::Added { next, notice: None },
                    ..
                } => next,
                _ => panic!("the picker takes {action}"),
            }
        };
        assert_eq!(press(&mut picker, "add", 1), Next::Search);
        let state = act(&mut picker, &engine, json!({"intent":"preview"}));
        assert_eq!((state.query.as_str(), state.citation.len()), ("", 1));
        assert!(state.query_set, "the picker empties its search field too");
        assert!(!act(&mut picker, &engine, json!({"intent":"preview"})).query_set);
        // Through starts at the page that was added, and Return in the picker delivers it.
        assert_eq!(press(&mut picker, "cite-through", 2), Next::Deliver);
        let cited = |picker: &mut crate::picker::PickerSession| {
            let shown = act(picker, &engine, json!({"intent":"preview"})).revision;
            let state = act(
                picker,
                &engine,
                json!({"intent":"enter","shown":shown,"run_action":true}),
            );
            assert!(state.deliver.is_some(), "Return in the picker delivers it");
            state.screen.preview.unwrap().text
        };
        assert_eq!(cited(&mut picker), "[@tide, pp. 41-42]");
        act(&mut picker, &engine, json!({"intent":"type","query":"wind"}));
        assert_eq!(press(&mut picker, "cite", 3), Next::Deliver);
        assert_eq!(cited(&mut picker), "[@tide, p. 43]");
        // Without a picker there is nothing to add to, and nothing is copied instead.
        let act = json!({"doc":1,"action":"add","page":1});
        assert!(press_in(&mut view, &engine, &settings, None, act).is_err());
    }

    #[test]
    fn two_languages_uses_each_live_selection_and_its_own_pages() {
        let (root, mut original, read) = reader_pdf(b"%PDF-1.7\nEnglish");
        let (_other, mut translation, compare) = reader_pdf(b"%PDF-1.7\nFrench");
        let select = |view: &mut View, page, text| {
            let drag = Select {
                doc: 1,
                mode: Mode::Text,
                from: Point { page, x: 0, y: 0 },
                to: Point { page, x: 4000, y: 0 },
            };
            assert!(matches!(
                view.selected(7, &drag, vec![sheet(page, text)]),
                Reply::Selection { .. }
            ));
        };
        select(&mut original, 3, "High tide");
        select(&mut translation, 1, "Marée haute");
        let line = &mut original.selection.as_mut().unwrap().rects[0].rects[0];
        line.top = 180_000;
        line.bottom = 192_000;
        let pin = json!({"doc":1,"action":"use-original","page":2,"selection":7});
        let Reply::Parallel { value: first } = read(&mut original, pin.clone()).unwrap() else {
            panic!()
        };
        assert_eq!((first.text.as_str(), first.place.page), ("High tide", 3));
        assert_eq!(first.place.y, 108_000);
        for detail in ["Wind", "sea.pdf", "43", "PDF page 3"] {
            assert!(first.source.contains(detail), "{}", first.source);
        }
        let mut ask = json!({"doc":1,"action":"compare-translation","page":2,"selection":7,"pages":{"text":"99"}});
        assert!(matches!(
            compare(&mut translation, ask.clone()),
            Ok(Reply::Failure { .. })
        ));
        ask["original"] = json!(first.revision);
        // Two handles or two copies of the same bytes cannot be the two sides.
        assert!(matches!(read(&mut original, ask.clone()), Ok(Reply::Failure { .. })));
        let Reply::Parallel { value: second } = compare(&mut translation, ask.clone()).unwrap() else {
            panic!()
        };
        assert_eq!((second.text.as_str(), second.place.page), ("Marée haute", 1));
        assert!(second.source.contains("41") && second.source.contains("PDF page 1"));
        assert!(!second.source.contains("99"));
        assert_eq!(translation.cited_from, None);
        // The user replaced the selection, then the local file changed.
        translation.selection.as_mut().unwrap().id = 8;
        assert!(compare(&mut translation, ask).is_err());
        std::fs::write(root.path().join("sea.pdf"), b"%PDF-1.7\nChanged edition").unwrap();
        assert!(read(&mut original, pin).is_err());
    }

    #[test]
    fn two_languages_requires_words_in_both_pdfs() {
        let (_root, mut view, run) = reader_with_printed_pages();
        let drag = Select {
            doc: 1,
            mode: Mode::Region,
            from: Point { page: 1, x: 10, y: 10 },
            to: Point {
                page: 1,
                x: 4000,
                y: 4000,
            },
        };
        assert!(matches!(
            view.selected(7, &drag, vec![sheet(1, "Not selected")]),
            Reply::Selection { .. }
        ));
        for action in ["use-original", "compare-translation"] {
            assert!(matches!(
                run(&mut view, json!({"doc":1,"action":action,"selection":7})),
                Reply::Failure { .. }
            ));
        }
    }

    #[test]
    fn a_page_number_alone_cannot_bridge_a_gap_in_a_selection() {
        let (_root, mut view, _) = reader_with_printed_pages();
        let select = Select {
            doc: 1,
            mode: Mode::Text,
            from: Point { page: 1, x: 0, y: 0 },
            to: Point { page: 3, x: 4000, y: 0 },
        };
        let page = |page| PageInfo {
            page,
            width: 5000,
            height: 5000,
            rotation: 0,
            label: None,
        };
        for middle in [None, Some(None), Some(Some(printed(""))), Some(Some(printed("42")))] {
            let mut pages = vec![(page(1), Some(printed("North")))];
            if let Some(words) = middle {
                pages.push((
                    PageInfo {
                        label: Some("42".into()),
                        ..page(2)
                    },
                    words,
                ));
            }
            pages.push((page(3), Some(printed("wind"))));
            assert!(matches!(view.selected(7, &select, pages), Reply::Failure { .. }));
            assert!(view.selection.is_none());
        }
    }

    #[test]
    fn peek_without_a_printed_number_needs_the_same_correction_at_preview_and_copy() {
        let (_root, mut view, run) = reader_with_printed_pages();
        view.labels = Some(vec![None; 3]);
        for preview in [true, false] {
            let ask = json!({"doc":1,"action":"cite","page":2,"preview":preview});
            assert!(
                matches!(run(&mut view, ask), Reply::Effect { value: Effect::Page { problem }, .. }
                if problem == word("reader-printed-tip", &[]))
            );
        }
    }

    #[test]
    fn a_page_shown_without_the_found_words_is_cited_only_once_the_person_names_it() {
        let (_root, mut view, run) = reader_with_printed_pages();
        let act = |view: &mut View, act: Value| match run(view, act) {
            Reply::Effect {
                value: Effect::Copy { text, .. },
                ..
            } => Ok(text),
            Reply::Effect {
                value: Effect::Page { problem },
                ..
            } => Err(problem),
            _ => panic!(),
        };
        view.similar = true;
        let choose = Err(word("preview-similar-passage", &[]));
        for action in ["cite", "cite-through", "copy-with-citation"] {
            let press = json!({"doc":1,"action":action,"page":1,"pages":{"text":"41","filled":"41"}});
            assert_eq!(act(&mut view, press.clone()), choose);
            assert_eq!(act(&mut view, press), choose);
        }
        view.selection = Some(Selection {
            id: 5,
            text: "The tide".into(),
            first: 2,
            last: 2,
            pages: "42".into(),
            rects: vec![],
            region: None,
        });
        assert!(
            act(
                &mut view,
                json!({"doc":1,"action":"cite-selection","page":1,"selection":5})
            )
            .unwrap()
            .contains("42")
        );
        // A page-only action is refused while the previous selection is live.
        assert!(view.missing_selection(Action::Cite));
        view.selection = None;
        view.similar = false;
        view.unplaced = Some(1);
        let asked = Err(word("preview-passage-unplaced", &[]));
        for action in ["cite", "cite-through"] {
            assert_eq!(act(&mut view, json!({"doc":1,"action":action,"page":1})), asked);
        }
        // Another page is one the person went to.
        assert!(
            act(&mut view, json!({"doc":1,"action":"cite","page":2}))
                .unwrap()
                .contains("42")
        );
        view.unplaced = Some(1);
        let named = json!({"doc":1,"action":"cite","page":1,"pages":{"text":"40"}});
        assert!(act(&mut view, named).unwrap().contains("40"));
        // Refreshing the proposal cannot confirm a page. Retyping the same number can.
        view.unplaced = Some(1);
        let mut shown = json!({"doc":1,"action":"cite","page":1,"pages":{"text":"41","filled":"41"}});
        assert_eq!(act(&mut view, shown.clone()), asked);
        shown["preview"] = json!(true);
        assert_eq!(act(&mut view, shown), asked);
        let mut confirmed = json!({"doc":1,"action":"cite","page":1,"preview":true,"pages":{"text":"41","filled":""}});
        let Reply::Citation { text, revision, .. } = run(&mut view, confirmed.clone()) else {
            panic!()
        };
        confirmed["preview"] = json!(false);
        confirmed["revision"] = json!(revision);
        assert_eq!(act(&mut view, confirmed).unwrap(), text);
        assert!(
            act(&mut view, json!({"doc":1,"action":"cite","page":1}))
                .unwrap()
                .contains("41")
        );
    }

    #[test]
    fn the_sentence_with_the_found_words_reads_as_one() {
        let places = |raw: &str, words: &[&str]| -> Vec<_> {
            let place = |word: &&str| {
                let at = raw[..raw.find(word).unwrap()].chars().count();
                at..at + word.chars().count()
            };
            words.iter().map(place).collect()
        };
        let read = |words: Vec<PreviewWords>| -> String {
            let read = |words: PreviewWords| {
                if words.found {
                    format!("[{}]", words.text)
                } else {
                    words.text
                }
            };
            words.into_iter().map(read).collect()
        };
        let shown = |raw: &str, words: &[&str]| read(sentence(raw, &places(raw, words), &[]));
        // Lines and a divided word join, and only its own sentence is shown.
        assert_eq!(
            shown(
                "It was calm. The tidal chan-\nnels moved after a storm. We left.",
                &["tidal", "storm"]
            ),
            "The [tidal] channels moved after a [storm]."
        );
        // Words apart on the page bring their own sentences.
        assert_eq!(
            shown(
                "Reeds held the bank. Nothing moved. Storms cut the shore.",
                &["Reeds", "shore"]
            ),
            "[Reeds] held the bank. Storms cut the [shore]."
        );
        // A word that another field explains is marked there, but brings no sentence of its own.
        let page = "Reeds held the bank after storms. Later storms cut the shore.";
        assert_eq!(
            read(sentence(
                page,
                &places(page, &["bank"]),
                &places(page, &["storms", "shore"])
            )),
            "Reeds held the [bank] after [storms]."
        );
        // A page without punctuation is cut between words.
        let long = format!("{}tidal {}", "word ".repeat(80), "more ".repeat(80));
        let cut = shown(&long, &["tidal"]);
        assert!(
            cut.starts_with("… word ") && cut.contains(" [tidal] more ") && cut.ends_with("more …"),
            "{cut}"
        );
        assert!(cut.chars().count() < SENTENCE + 10, "{cut}");
        assert_eq!(shown("Größe der Flut. Ende.", &["Flut"]), "Größe der [Flut].");
        // A shortened word ends no sentence.
        assert_eq!(
            shown(
                "We agree. Vale et al. The banks in Fig. 3A held, as J. Marsh wrote. Then ice.",
                &["banks"]
            ),
            "Vale et al. The [banks] in Fig. 3A held, as J. Marsh wrote."
        );
        assert_eq!(
            shown(
                "It rained. Readers by a west window (e.g. Norway; Vale et al. 2016) read for lon-\nger. Dusk came.",
                &["west window", "lon"]
            ),
            "Readers by a [west window] (e.g. Norway; Vale et al. 2016) read for [lon]ger."
        );
    }

    #[test]
    fn only_a_place_that_may_not_be_the_one_is_remarked_on() {
        let notice = |pages, whole| passage_notice(Sought { pages, whole });
        assert_eq!(notice(1, true), None);
        assert_eq!(notice(0, true), Some(word("preview-passage-missing", &[])));
        assert_eq!(notice(0, false), notice(0, true));
        assert_eq!(notice(1, false), Some(word("preview-passage-partly", &[])));
        assert!(notice(3, true).unwrap().contains('3'));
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
            // The picker reads a chosen library into a new engine.
            let engine = Engine::new().unwrap().without_file_watches();
            engine
                .open_chosen(Some(&source), None, &Cancellation::default())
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
                sought: None,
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
                loaded: true,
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
        // Another library is chosen, which does not have it, and then this one again.
        let engine = choose(&root.path().join("other.bib"), other);
        assert_eq!(cite(engine).unwrap_err().reason, Some(ErrorReason::ReferenceGone));
        let engine = choose(&bib, &tide("North Wind", files));
        assert!(cite(engine).unwrap().contains("North Wind"));
        // Another of its PDFs can't be reached, which says nothing about this one.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("far.pdf", root.path().join("far.pdf")).unwrap();
            let engine = choose(&bib, &tide("North Wind", ":far.pdf:PDF;:sea.pdf:PDF"));
            assert!(cite(engine).unwrap().contains("North Wind"));
            let engine = choose(&bib, &tide("North Wind", ":far.pdf:PDF;:notes.pdf:PDF"));
            assert_eq!(cite(engine).unwrap_err().reason, Some(ErrorReason::PdfChanged));
            // Another file of its name took its place, in a folder that can't be reached.
            std::os::unix::fs::symlink("new", root.path().join("new")).unwrap();
            let engine = choose(&bib, &tide("North Wind", ":new/sea.pdf:PDF"));
            assert_eq!(cite(engine).unwrap_err().reason, Some(ErrorReason::PdfChanged));
        }
        // The entry no longer has this PDF, so its pages say nothing here.
        let engine = choose(&bib, &tide("North Wind", ":notes.pdf:PDF"));
        assert_eq!(cite(engine).unwrap_err().reason, Some(ErrorReason::PdfChanged));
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
        let hit = quote_hit(9, &text, "αβ", false).unwrap();
        let selected = select_pages(1, &select, &[(page, Some(text))]).unwrap();
        assert_eq!(selected.text, "αβ");
        assert_eq!(selected.rects[0].rects, [a, b]);
        assert_eq!(hit.rects, [a, b]);
    }

    #[test]
    fn verified_quotes_count_expanded_letters_but_highlight_whole_pdf_characters() {
        let hit = |content: &str, quote: &str| {
            let text = PageText {
                text: content.into(),
                chars: content
                    .chars()
                    .enumerate()
                    .map(|(n, _)| PreviewChar {
                        rect: Some(PreviewRect {
                            left: n as i32 * 1000,
                            top: 0,
                            right: n as i32 * 1000 + 1000,
                            bottom: 1000,
                        }),
                        font_size: 12000,
                    })
                    .collect(),
                runs: vec![],
            };
            quote_hit(1, &text, quote, true)
        };
        assert!(hit("ﬁ f", "f").is_none());
        assert!(hit("ﬁ", "i").is_none());
        let fish = hit("a ﬁsh", "fish").unwrap();
        assert_eq!((fish.rects[0].left, fish.rects[0].right), (2000, 5000));
        assert!(hit("1990\u{2}1995", "1990- 1995").is_some());
    }

    #[test]
    fn a_quotation_over_two_pages_leaves_out_the_printed_page_number() {
        let page = |number: u32, label: &str, content: &str| {
            let rect = |n: usize| PreviewRect {
                left: n as i32 * 1_000,
                top: 0,
                right: n as i32 * 1_000 + 1_000,
                bottom: 1_000,
            };
            let info = PageInfo {
                page: number,
                width: 600_000,
                height: 800_000,
                rotation: 0,
                label: Some(label.into()),
            };
            let chars = (content.chars().enumerate())
                .map(|(n, _)| PreviewChar {
                    rect: Some(rect(n)),
                    font_size: 12000,
                })
                .collect();
            let text = PageText {
                text: content.into(),
                chars,
                runs: vec![],
            };
            (info, Some(text))
        };
        let point = |page, n: i32| Point {
            page,
            x: n * 1_000 + 500,
            y: 500,
        };
        let select = Select {
            doc: 1,
            from: point(1, 0),
            to: point(2, 14),
            mode: Mode::Text,
        };
        let selection = |first: &str, second: &str| {
            select_pages(1, &select, &[page(1, "387", first), page(2, "388", second)]).unwrap()
        };
        let read = |first: &str, second: &str| selection(first, second).text;
        assert_eq!(
            read("The tide\r\n– 387 –\r\n", "388\r\nturned late."),
            "The tide\nturned lat"
        );
        // Nothing of a page that holds only its number.
        let only = selection("387", "388 nights\r\nmore");
        assert_eq!((only.text.as_str(), only.first, only.last), ("388 nights mor", 2, 2));
        // One sign or brackets may be the text's own.
        assert_eq!(
            read("The change was\r\n−387", "388\r\nper cent late."),
            "The change was −387\nper cent l"
        );
        assert_eq!(
            read("As in\r\n(387)", "388\r\nit turned late."),
            "As in (387)\nit turned"
        );
        // A number that isn't the page's own stays.
        assert_eq!(
            read("The tide of\r\n1204", "nights was the one"),
            "The tide of 1204\nnights was the"
        );
    }

    #[test]
    fn transcript_offsets_pick_the_same_letters_on_the_pdf() {
        let (info, words) = sheet(1, "ABCD");
        let mut words = words.unwrap();
        // Adjacent letters share an edge, so a corner would tie with the previous letter.
        for c in &mut words.chars {
            let rect = c.rect.as_mut().unwrap();
            rect.right = rect.left + 200;
        }
        for (range, expected) in [(1..3, "BC"), (2..3, "C")] {
            let chosen = TranscriptSelection::new(&words, range).unwrap();
            let point = |(x, y)| Point { page: 1, x, y };
            let request = Select {
                doc: 1,
                from: point(chosen.from),
                to: point(chosen.to),
                mode: Mode::Text,
            };
            let selected = select_pages(1, &request, &[(info.clone(), Some(words.clone()))]).unwrap();
            assert_eq!(chosen.text, expected);
            assert_eq!(selected.text, expected);
        }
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
            select_pages(1, &select, &pages).unwrap()
        };
        let click = |mode, at| select(mode, at, at).text;
        assert_eq!(click(Mode::Word, (55_000, 6_000)), "isn't");
        assert_eq!(click(Mode::Word, (105_000, 6_000)), "pier");
        assert_eq!(click(Mode::Word, (5_000, 26_000)), "Été");
        assert_eq!(click(Mode::Line, (105_000, 6_000)), "It isn't pier 35.");
        assert_eq!(
            select(Mode::Word, (105_000, 6_000), (55_000, 26_000)).text,
            "pier 35. Été clair"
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
    fn expanding_a_passage_keeps_the_second_pdf() {
        let root = crate::test_support::scratch().unwrap();
        let bib = root.path().join("two.bib");
        std::fs::write(&bib, "@book{two,title={Two},file={:main.pdf:PDF;:other.pdf:PDF}}").unwrap();
        std::fs::write(root.path().join("main.pdf"), b"%PDF-1.7\nfirst").unwrap();
        std::fs::write(root.path().join("other.pdf"), b"%PDF-1.7\nother").unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        let cancel = Cancellation::default();
        engine.open_file_id(&bib, &cancel).unwrap();
        let target = |attachment| PreviewTarget::Item {
            item: ItemSelector::Key("two".into()),
            attachment,
        };
        let (main, _, _) = engine.preview_snapshot(target(None), &cancel).unwrap();
        let item = main.reference.unwrap();
        let index = ibis_core::search::SnapshotIndex::new(engine.snapshot().unwrap());
        let mut content = ibis_core::search::SearchContent::default();
        let sentence = "Nesting gulls shelter from winter storms.";
        for (name, pages) in [
            ("main.pdf", &["Gulls nest here."][..]),
            ("other.pdf", &["Title", "Preface", sentence][..]),
        ] {
            let path = main.path.with_file_name(name);
            let key = Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes());
            content.add_pdf(item.clone(), key.as_str(), pages, Some(1), None);
        }
        for approximate in [false, true] {
            let mut peek = PreviewTarget::Item {
                item: ItemSelector::Id(item.clone()),
                attachment: None,
            };
            let suggested = approximate.then(|| {
                let mut passage = Passage::sentence(sentence).unwrap();
                passage.source = Some((main.attachments[1].id.clone(), Some(3)));
                passage
            });
            let (passage, similar) =
                peek.locate_passage(suggested, || index.passage(sentence, &item, &content, &|| false));
            assert_eq!(similar, approximate);
            let passage = passage.unwrap();
            assert_eq!(passage.source, Some((main.attachments[1].id.clone(), Some(3))));
            let (source, revision, _) = engine.preview_snapshot(peek, &cancel).unwrap();
            assert_eq!(source.identity, main.attachments[1].id);
            let text = PageText {
                text: sentence.into(),
                chars: vec![],
                runs: vec![],
            };
            let hit = passage_hit(passage.source.as_ref().unwrap().1.unwrap(), &text, &passage).unwrap();
            let issued = IssuedAnchor {
                item: item.clone(),
                picker: 8,
                attachment: source.selected,
                anchor: PreviewAnchor {
                    revision,
                    place: hit.place,
                    hit: Some(hit),
                    quote: None,
                },
                sought: None,
                similar,
            };
            let mut reader = PreviewTarget::Item {
                item: ItemSelector::Id(item.clone()),
                attachment: None,
            };
            let expanded = issued.handoff(&mut reader, 8, &issued.anchor).unwrap();
            assert_eq!(expanded.similar, approximate);
            assert_eq!(expanded.anchor.hit.unwrap().place.page, 3);
            let (opened, revision, _) = engine.preview_snapshot(reader, &cancel).unwrap();
            assert_eq!(opened.identity, source.identity);
            assert_eq!(revision, issued.anchor.revision);
        }
    }

    #[test]
    fn handoff_keeps_visible_coordinates_and_refuses_a_replayed_or_modified_hit() {
        let rect = PreviewRect {
            left: 700_000,
            top: 135_000,
            right: 719_000,
            bottom: 144_000,
        };
        let text = PageText {
            text: "éΩ".into(),
            chars: [None, Some(rect)]
                .map(|rect| PreviewChar { rect, font_size: 12000 })
                .into(),
            runs: vec![],
        };
        let hit = quote_hit(5, &text, "Ω", false).unwrap();
        assert_eq!(hit.rects, [rect]);
        // An inch above the word, so the lines before it are in view.
        assert_eq!(hit.place, PreviewPlace { page: 5, y: 63_000 });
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
            attachment: None,
            anchor: anchor.clone(),
            sought: None,
            similar: true,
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

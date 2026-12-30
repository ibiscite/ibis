//! Connection-scoped handles for the native preview window and Peek.
mod action;
mod complete;
mod find;
pub(super) mod link;
mod open;
mod pages;
mod screen;
mod selection;
#[cfg(test)]
mod tests;
mod text;
use crate::picker::connection::{LibrarySession, Selection as LibrarySelection};
use action::*;
use contract::{PreviewButton, PreviewInput as Input, PreviewScreen};
use screen::{Event, Search};
use selection::*;
use text::*;
pub(crate) use text::{opening, said};
pub(super) use text::{passage_hit, quote_hit};

use super::contract::{
    PreviewActRequest as Act, PreviewAction as Action, PreviewAnchor, PreviewCatalogueWord, PreviewDocument as Opened,
    PreviewEffect as Effect, PreviewFindRequest as Find, PreviewGoTo, PreviewGoToRequest as GoToRequest,
    PreviewHighlight, PreviewHighlights, PreviewHit, PreviewHits, PreviewNext as Next, PreviewOpenRequest as Open,
    PreviewOutline, PreviewPageChoice, PreviewPageChoices, PreviewPageReply, PreviewPageRequest as PageRequest,
    PreviewPlaceRequest as Place, PreviewPoint as Point, PreviewRecovery, PreviewReply as Reply,
    PreviewSelectRequest as Select, PreviewSelection, PreviewSelectionMode as Mode, PreviewSelectionPage,
    PreviewTargetRequest as Target, PreviewTile, PreviewTileRequest as TileRequest, PreviewWords,
};
use super::*;
use crate::picker::links::Links;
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
    Find(u64, u32, bool),
    GoTo(String),
    Select(Select),
    Act(Act),
    Link(Act),
    Change,
    Cite,
    ShareRegion(u64),
    Print,
    ReadPage,
}

impl ReplyTo {
    fn page_bound(&self) -> bool {
        matches!(self, Self::ReadPage | Self::Select(_) | Self::GoTo(_))
    }
}

struct Pending {
    job: PreviewJob,
    doc: u64,
    reply: ReplyTo,
    attempt: Option<u64>,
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
struct Screen {
    number: u64,
    back: Vec<PreviewPlace>,
    forward: Vec<PreviewPlace>,
    zoom: Option<u32>,
    edit: Option<String>,
    search: Search,
    highlights: Vec<PreviewHighlight>,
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
    picker_opening: Option<u64>,
    /// Whether Zotero can show the reference.
    in_zotero: bool,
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
    labels: Option<Vec<Option<String>>>,
    /// The number every page shows, once a printed page was asked for.
    shown: Option<Vec<Option<String>>>,
}

/// What a citation changes once it is made.
pub struct Made {
    comparison: Option<(Action, String)>,
    start: Option<u32>,
    learned: Option<(u32, String)>,
}

struct Selection {
    id: u64,
    text: String,
    first: u32,
    last: u32,
    rects: Vec<PreviewSelectionPage>,
    region: Option<PreviewRect>,
}

#[derive(Default)]
pub(crate) struct Readers {
    /// Only a subscribed, native connection to the shared daemon can claim.
    pub(crate) quote_owner: Option<Arc<crate::settings::Owner>>,
    session: Option<PreviewSession>,
    views: HashMap<u64, (PreviewView, Screen)>,
    // A print dialog can outlive the view. Release belongs to the connection.
    prints: HashMap<u64, (u64, ibis_os::scratch::Scratch)>,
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
    pub picker: Option<&'a mut crate::picker::citing::Session>,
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

fn words() -> Vec<PreviewCatalogueWord> {
    let args = [
        ("page", "{page}"),
        ("index", "{index}"),
        ("count", "{count}"),
        ("label", "{label}"),
        ("title", "{title}"),
    ];
    catalogue::source(ibis_core::contract::Language::English)
        .lines()
        .filter_map(|line| line.split_once(" = ").map(|(id, _)| id))
        .filter(|id| id.starts_with("preview-") || id.starts_with("reader-"))
        .map(|id| PreviewCatalogueWord {
            id: id.to_owned(),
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
        PreviewError::Source(error) if error.code == ErrorCode::NotFound && error.reason.is_none() => {
            "preview-error-no-reference"
        }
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

impl Readers {
    fn update(&mut self, doc: u64, event: Event<'_>, cx: &mut Context<'_>) -> Result<Reply, EngineError> {
        let (_, s) = self.views.get_mut(&doc).ok_or(ErrorCode::NotFound)?;
        let before = s.place;
        let reply = s.step(doc, event)?;
        if let Some(p) = s.place.filter(|p| Some(*p) != before) {
            s.remember(p.page, None, cx);
            if before.map(|p| p.page) != Some(p.page) {
                self.cancel_where(doc, ReplyTo::page_bound);
            }
        }
        Ok(reply)
    }

    fn release(&mut self, doc: u64, id: u64) {
        if self.prints.get(&doc).is_some_and(|(lease, _)| *lease == id) {
            self.prints.remove(&doc);
        } else if let Some((_, view)) = self.views.get_mut(&doc) {
            view.leases.remove(&id);
        }
    }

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
                });
            }
            ShellMethod::PreviewWords => return Ok(Reply::Words { words: words() }),
            _ => {}
        }
        let doc = number(&params, "doc")?;
        if method == ShellMethod::PreviewRelease {
            self.release(doc, number(&params, "lease")?);
            return Ok(Reply::Empty {});
        }
        if method == ShellMethod::PreviewClose {
            self.close(doc);
            return Ok(Reply::Empty {});
        }
        let (_, view) = self.views.get_mut(&doc).ok_or(ErrorCode::NotFound)?;
        let info = &view.info.clone().ok_or(ErrorCode::NotFound)?;
        let count = info.pages;
        let inspect = |start, end, text, scans| PreviewWork::Inspect {
            start,
            end,
            text,
            scans,
        };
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
                let r: TileRequest = decode(params)?;
                let tile = Tile {
                    page: r.page,
                    scale: r.scale,
                    clip: r.clip,
                };
                let prefetch = r.prefetch.unwrap_or_default();
                (PreviewWork::Tile { tile, prefetch }, ReplyTo::Tile)
            }
            ShellMethod::PreviewPlace => {
                let input = decode::<Place>(params)?.input;
                view.update_destination(&cx);
                return self.update(doc, Event::Input(input), &mut cx);
            }
            ShellMethod::PreviewFind => {
                let question = decode::<Find>(params)?.question;
                let search = &view.search;
                if search.more != Some(question) {
                    return Ok(Reply::Cancelled {});
                }
                let from = search.from;
                let recognize = search.recognize;
                view.scans.readable = cx.engine.pdf_reader().is_some_and(|reader| reader.recognizes_pages());
                let limit = count.min(from + SEARCH_PAGES);
                let (end, scan) = if recognize && view.scans.readable {
                    view.scans.batch(from, limit)
                } else {
                    (limit, false)
                };
                let scans = if scan { Scans::All } else { Scans::Leave };
                (inspect(from + 1, end, true, scans), ReplyTo::Find(question, end, scan))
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
                let (a, b) = (select.from, select.to);
                let text = !matches!(select.mode, Mode::Region);
                let tiny = a.x.abs_diff(b.x).saturating_add(a.y.abs_diff(b.y)) < 3000;
                let clear = select.expected.is_none()
                    && a.page == b.page
                    && tiny
                    && matches!(select.mode, Mode::Text | Mode::Region);
                self.cancel_where(doc, |a| matches!(a, ReplyTo::Select(_)));
                self.update(doc, Event::Gesture(!clear), &mut cx)?;
                if clear {
                    return Ok(Reply::Empty {});
                }
                if (a.page, a.y, a.x) > (b.page, b.y, b.x) {
                    (select.from, select.to) = (b, a);
                }
                let (start, end) = (select.from.page, select.to.page);
                if start == 0 || end > count || end - start >= MAX_SELECTION_PAGES {
                    return Err(ErrorCode::BadInput.into());
                }
                let scans = if text && end - start > 1 {
                    Scans::Inside
                } else {
                    Scans::Leave
                };
                (inspect(start, end, text, scans), ReplyTo::Select(select))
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
                use Action::*;
                let result = view.step(doc, Event::Press(&mut act))?;
                if !matches!(result, Reply::Empty {}) {
                    return Ok(result);
                }
                if act.action == ClearSelection {
                    self.cancel_where(doc, |a| matches!(a, ReplyTo::Select(_)));
                    return self.update(doc, Event::Gesture(false), &mut cx);
                }
                let citing = act.action.cites();
                let restore_only = act.action == RestoreLink;
                if matches!(act.action, RestoreLink | LinkReference) || (info.source.reference.is_none() && citing) {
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
                if matches!(act.action, ReadPage | Print) {
                    view.authorize(cx.engine)?;
                }
                if act.action == Print {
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
                    if self.prints.contains_key(&doc) {
                        return Err(ErrorCode::ResourceLimit.into());
                    }
                    (PreviewWork::Print(pages), ReplyTo::Print)
                } else if act.action == ReadPage {
                    let page = act.page.ok_or(ErrorCode::BadInput)?;
                    self.cancel_where(doc, |a| matches!(a, ReplyTo::ReadPage));
                    return self.start(doc, PreviewWork::ReadPage(page), ReplyTo::ReadPage);
                } else if act.action == Share
                    && let Some(selection) = &view.selection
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
                    let reply = ReplyTo::Cite;
                    let turn = view.action(act, &mut cx)?;
                    return self.dispatch(doc, turn, reply, None);
                }
            }
            _ => return Err(ErrorCode::Usage.into()),
        };
        self.start(doc, work, reply)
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
                    .is_some_and(|bound| {
                        bound.item == reader.item
                            && bound.attachment == reader.attachment
                            && bound.snapshot == reader.snapshot
                    })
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
            typed: None,
        })
    }

    fn handle_key(&self, revision: &Fingerprint, link_source: Option<&Fingerprint>) -> Fingerprint {
        // The apps keep an open window whose key is the same. So the key holds all a citation from
        // it depends on: the PDF, its reference, and what the reference says. The rest of the
        // library may change. The file stamp checked by check_snapshot counts even for
        // byte-identical replacements.
        let stamp = self.stamp.map(|stamp| stamp.fingerprint());
        let citation = self.selected.as_ref().map(|_| (&self.cite, &self.reference));
        let library = self.selected.is_none().then_some(link_source);
        let key = (&self.identity, revision, stamp, citation, library);
        Fingerprint::of_bytes(serde_json::json!(key).to_string().as_bytes())
    }
}

impl Screen {
    fn new_attempt(&mut self) {
        self.attempt += 1;
        if self.after_page.take().is_some() {
            self.edit = None;
        }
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
        check_snapshot(doc)?;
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
}

fn failed_action(key: &str) -> Reply {
    problem(word(key, &[]))
}

fn problem(message: String) -> Reply {
    Reply::Failure {
        title: String::new(),
        message,
        no_pdf: false,
        recovery: None,
        retry: false,
    }
}

fn effect(value: Effect) -> Reply {
    Reply::Effect {
        value,
        relabeled: Vec::new(),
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

fn check_snapshot(doc: &PreviewDocument) -> Result<(), EngineError> {
    let read = ibis_sources::pdf::PdfReader::attachment_snapshot(&doc.source.path, Arc::new(|| false));
    if read.is_ok_and(|(stamp, bytes)| Some(stamp) == doc.source.stamp && Fingerprint::of_bytes(&bytes) == doc.revision)
    {
        Ok(())
    } else {
        Err(crate::service::reading::pdf_changed())
    }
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

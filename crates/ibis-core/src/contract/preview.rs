//! Native Preview replies use one-based physical pages and visible, cropped,
//! rotated coordinates in thousandths of a point from the top left.
use super::{Fingerprint, ItemRef, picker::PickerKeyChord};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPreviewPlace")]
pub struct PreviewPlace {
    pub page: u32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPreviewRect")]
pub struct PreviewRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PreviewRect {
    pub fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub fn valid(self) -> bool {
        0 <= self.left
            && self.left < self.right
            && self.right <= 100_000_000
            && 0 <= self.top
            && self.top < self.bottom
            && self.bottom <= 100_000_000
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderBookmark")]
pub struct Bookmark {
    pub title: String,
    pub level: u32,
    pub place: PreviewPlace,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPageText")]
pub struct PageText {
    pub text: String,
    /// Same order as Unicode scalars in text. Generated whitespace and
    /// line breaks need not have drawable geometry.
    pub chars: Vec<PreviewChar>,
    pub runs: Vec<PreviewRun>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPreviewChar")]
pub struct PreviewChar {
    pub rect: Option<PreviewRect>,
    pub font_size: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PdfRenderPreviewRun")]
pub struct PreviewRun {
    /// Half-open Unicode scalar offsets into PageText, never byte offsets.
    pub start: u32,
    pub end: u32,
    pub rect: PreviewRect,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireCatalogueWord")]
pub struct PreviewCatalogueWord {
    pub id: String,
    pub text: String,
}

/// What a key does in the Reader. A Reader key and a picker key may be the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ReaderCommand {
    OpenPreview,
    Find,
    NextMatch,
    PreviousMatch,
    GoToPage,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    CitePage,
    AddPage,
    CiteThroughPage,
    Sidebar,
    Print,
    Back,
    Forward,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireShortcut")]
pub struct PreviewShortcut {
    pub id: String,
    pub title: String,
    pub key: PickerKeyChord,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "PreviewWireAction")]
pub enum PreviewAction {
    RestoreLink,
    LinkReference,
    /// This page, or the selection when it is on this page. Return does it.
    Cite,
    /// The same, added beside the picker's other references instead of delivered.
    Add,
    /// The selection, wherever the page in view is.
    CiteSelection,
    /// From the page cited last through this one.
    CiteThrough,
    /// Goes on with the citation that waited for a linked reference.
    Resume,
    Copy,
    CopyWithCitation,
    /// A new list of passages in Markdown, starting with this one.
    StartComparison,
    /// The passage added to that list, and the whole list copied.
    AddToComparison,
    UseOriginal,
    CompareTranslation,
    Share,
    Print,
    ReadPage,
    Open,
    Zotero,
    /// Discard the passage, including a read that has not finished.
    ClearSelection,
}

impl PreviewAction {
    /// Whether it ends in a citation, which needs a linked reference.
    pub fn cites(self) -> bool {
        matches!(self, Self::Cite | Self::Add | Self::CiteSelection | Self::CiteThrough) || self.quotes()
    }

    /// Whether it copies the selected words with their citation.
    pub fn quotes(self) -> bool {
        matches!(
            self,
            Self::CopyWithCitation | Self::StartComparison | Self::AddToComparison
        )
    }
}

/// One live text selection, checked by the connection that owns its PDF.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireParallelPassage")]
pub struct PreviewParallelPassage {
    pub revision: Fingerprint,
    pub place: PreviewPlace,
    pub source: String,
    pub text: String,
}

/// The button beside a PDF Ibis cannot show: what it opens, in words that say so.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireRecovery")]
pub struct PreviewRecovery {
    pub label: String,
    pub uri: String,
}

/// One row of the Reader's command menu, in the order every system shows it.
/// The engine lists only what this PDF offers now, and the newest list counts.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireCommand")]
pub struct PreviewCommand {
    pub action: PreviewAction,
    pub title: String,
    /// It can be pressed while one of these is selected. A row that never works
    /// without a passage stands apart from those for the whole PDF.
    pub with: Vec<PreviewPassage>,
}

impl PreviewCommand {
    pub fn allows(&self, passage: PreviewPassage) -> bool {
        self.with.contains(&passage)
    }

    /// Whether it acts on the passage, not on the page or the PDF.
    pub fn for_passage(&self) -> bool {
        !self.allows(PreviewPassage::None)
    }
}

/// What is selected in the page. A selection still being made or read counts as made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "PreviewWirePassage")]
pub enum PreviewPassage {
    None,
    /// Part of a page without words.
    Area,
    Text,
    /// Marked, but Ibis could not read it.
    Refused,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWirePageReply")]
pub struct PreviewPageReply {
    /// The main action for this document and the current picker session.
    pub cite_label: String,
    pub menu: Vec<PreviewCommand>,
    /// Only attached PDFs can be resolved again in the picker's library.
    pub reader: Option<Box<super::picker::PickerReaderPage>>,
    pub page: u32,
    pub width: i32,
    pub height: i32,
    pub rotation: u16,
    pub label: Option<String>,
    /// From where the last citation began through this page.
    pub through: Option<String>,
    pub short: String,
    pub indicator: String,
    pub description: String,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireHit")]
pub struct PreviewHit {
    pub place: PreviewPlace,
    pub rects: Vec<PreviewRect>,
    pub snippet: String,
    /// The sentence a search's words are in, for Peek to show above the page.
    pub sentence: Option<Vec<PreviewWords>>,
}

/// Words of a sentence, and whether the search found them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireWords")]
pub struct PreviewWords {
    pub text: String,
    pub found: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "PreviewWireSelectionPage")]
pub struct PreviewSelectionPage {
    pub page: u32,
    pub rects: Vec<PreviewRect>,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireAnchor")]
pub struct PreviewAnchor {
    pub revision: Fingerprint,
    pub place: PreviewPlace,
    pub hit: Option<PreviewHit>,
    pub quote: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireDocument")]
pub struct PreviewDocument {
    pub doc: u64,
    pub identity: Fingerprint,
    /// Equal when an existing Reader can keep using its document on the same connection.
    pub handle_key: Fingerprint,
    pub title: String,
    pub authors: Option<String>,
    pub year: Option<String>,
    pub reference: Option<ItemRef>,
    pub link_label: Option<String>,
    pub pages: u32,
    pub first: Option<PreviewPageReply>,
    /// What to show when the requested printed page is not one page.
    pub choose: Option<PreviewPageChoices>,
    /// What to say when this may not be the page with the words the search found.
    pub passage: Option<String>,
    pub anchor: PreviewAnchor,
    pub peek_open_label: Option<String>,
    pub menu: Vec<PreviewCommand>,
}

/// Where the number printed on a page leads.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(rename = "PreviewWireGoTo")]
pub enum PreviewGoTo {
    Page { page: u32 },
    Choose { value: PreviewPageChoices },
}

/// No page or several pages have the number asked for. A window shows the
/// message and one button for each choice, if there are any.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWirePageChoices")]
pub struct PreviewPageChoices {
    pub message: String,
    pub choices: Vec<PreviewPageChoice>,
}

#[derive(Clone, PartialEq, Eq, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWirePageChoice")]
pub struct PreviewPageChoice {
    pub page: u32,
    pub label: String,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireTile")]
pub struct PreviewTile {
    pub path: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub lease: u64,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireOutline")]
pub struct PreviewOutline {
    pub entries: Vec<Bookmark>,
    pub inferred: bool,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireHits")]
pub struct PreviewHits {
    /// Show quotation candidates for the reader to choose. Never jump to the first.
    pub review: bool,
    /// Why this part of the search could not inspect every page.
    pub incomplete: Option<String>,
    pub hits: Vec<PreviewHit>,
    pub searched_pages: u32,
    /// Pages left out of the search, even when there are matches.
    pub notice: Option<String>,
    /// The button beside the notice that reads the scanned pages and searches them too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scans: Option<String>,
    /// What to say while the scanned pages are read, such as “Reading scanned page 2 of 5…”.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<String>,
    pub done: bool,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireSelection")]
pub struct PreviewSelection {
    pub id: u64,
    pub text: String,
    pub rects_by_page: Vec<PreviewSelectionPage>,
    /// The printed pages it is on. Empty when one has no number.
    pub pages: String,
}

/// What the window does once the picker has its citation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "PreviewWireNext")]
pub enum PreviewNext {
    /// Close the window and press Return in the picker, once it shows this citation.
    Deliver,
    /// Go back to the picker's search, for the next reference.
    Search,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(rename = "PreviewWireEffect")]
pub enum PreviewEffect {
    Copy {
        text: String,
        html: Option<String>,
        rtf: Option<String>,
        notice: Option<String>,
    },
    /// The picker has the citation.
    Added {
        next: PreviewNext,
        notice: Option<String>,
    },
    Print {
        path: String,
        lease: u64,
    },
    /// The page's words, to read and copy. Recognized ones come from a scan.
    PageText {
        text: String,
        scanned: bool,
    },
    File {
        path: String,
        name: String,
    },
    Uri {
        uri: String,
    },
    /// The page field needs another value before this can be cited.
    Page {
        problem: String,
    },
    None {},
}

/// What was marked in an open PDF where its reference is kept, in reading
/// order. Ibis shows it and never changes it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireHighlights")]
pub struct PreviewHighlights {
    pub highlights: Vec<PreviewHighlight>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireHighlight")]
pub struct PreviewHighlight {
    pub id: String,
    /// The marked words, or the note where no words are marked.
    pub title: String,
    /// The page as people read it, and the note on marked words.
    pub detail: Option<String>,
    /// The color it has in Zotero, as `#rrggbb`.
    pub color: Option<String>,
    /// Where to draw it. Empty while Ibis doesn't know the place.
    pub places: Vec<PreviewSelectionPage>,
    /// Where a press on it in the list goes.
    pub place: Option<PreviewPlace>,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireLinkRow")]
pub struct PreviewLinkRow {
    pub title: String,
    pub byline: String,
    pub source: String,
    pub reason: Option<String>,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireLinkDialog")]
pub struct PreviewLinkDialog {
    pub doc: u64,
    pub turn: u64,
    pub title: String,
    pub search_label: String,
    pub query: String,
    pub count_label: String,
    pub rows: Vec<PreviewLinkRow>,
    pub chosen: Option<u32>,
    pub empty: Option<String>,
    pub notice: Option<String>,
    pub create_label: String,
    pub create_enabled: bool,
    pub create_selected: bool,
    pub confirm_label: String,
    pub confirm_enabled: bool,
    pub cancel_label: String,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(rename = "PreviewWireReply")]
pub enum PreviewReply {
    Screen { value: Box<PreviewScreen> },
    Started {
        job: u64,
        /// Extra time for a slow action, including delivery of the final reply.
        #[serde(skip_serializing_if = "Option::is_none")]
        wait_seconds: Option<u64>,
    },
    Cancelled {},
    Empty {},
    Failure {
        /// What went wrong, in the person's language.
        message: String,
        /// The reference has no PDF at all.
        no_pdf: bool,
        title: String,
        recovery: Option<PreviewRecovery>,
        retry: bool,
    },
    Link {
        value: Box<PreviewLinkDialog>,
    },
    Linked {
        doc: u64,
        reference: ItemRef,
        title: String,
        authors: Option<String>,
        year: Option<String>,
        menu: Vec<PreviewCommand>,
        /// A citation waited for this link. `resume` goes on with it.
        resume: bool,
    },
    Open {
        value: Box<PreviewDocument>,
    },
    Page {
        value: PreviewPageReply,
    },
    Tile {
        value: PreviewTile,
    },
    Outline {
        value: PreviewOutline,
    },
    Hits {
        value: PreviewHits,
    },
    GoTo {
        value: PreviewGoTo,
    },
    Text {
        value: PageText,
    },
    Highlights {
        value: PreviewHighlights,
    },
    Selection {
        value: PreviewSelection,
    },
    Parallel {
        value: PreviewParallelPassage,
    },
    /// Also returned instead of delivery when the visible proposal has changed.
    Citation {
        label: String,
        revision: String,
        text: String,
    },
    Effect {
        value: PreviewEffect,
        /// Every page already sent whose printed number an answer changed.
        relabeled: Vec<PreviewPageReply>,
        /// The printed pages of the selection, when they changed.
        selected: Option<String>,
        /// The menu, when the answer changed it.
        menu: Option<Vec<PreviewCommand>>,
    },
    Keys {
        shortcuts: Vec<PreviewShortcut>,
    },
    Words {
        words: Vec<PreviewCatalogueWord>,
    },
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(rename = "PreviewWireInput")]
pub enum PreviewInput {
    Show {},
    Scroll { place: PreviewPlace },
    Jump { screen: u64, place: PreviewPlace },
    Back { screen: u64 },
    Forward { screen: u64 },
    Find { query: String, anchored: bool },
    Match { screen: u64, index: u32 },
    Next { screen: u64 },
    Previous { screen: u64 },
    Scans { screen: u64 },
    Zoom { factor: Option<u32> },
    Larger { screen: u64, factor: u32 },
    Smaller { screen: u64, factor: u32 },
    Field { screen: u64, text: String },
    Dismiss { screen: u64 },
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireButton")]
pub struct PreviewButton {
    pub action: PreviewAction,
    pub title: String,
    pub enabled: bool,
    pub separator: bool,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PreviewWireScreen")]
pub struct PreviewScreen {
    pub doc: u64,
    pub number: u64,
    pub place: PreviewPlace,
    pub back: bool,
    pub forward: bool,
    pub zoom: Option<u32>,
    pub search: u64,
    pub more: Option<u64>,
    pub active: Option<u32>,
    pub matches: String,
    pub has_hits: bool,
    pub scans: Option<String>,
    pub show_matches: bool,
    pub review: bool,
    pub selection: Option<PreviewSelection>,
    pub buttons: Vec<PreviewButton>,
    pub can_cite: bool,
    pub quote: bool,
    pub through: Option<String>,
    pub field: String,
    pub submit: PreviewAction,
    pub reader: Option<Box<super::picker::PickerReaderPage>>,
}

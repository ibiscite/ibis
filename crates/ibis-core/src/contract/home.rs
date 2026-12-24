//! The Ibis window's local shell contract. A job belongs to the connection
//! that starts it. Scoped job events carry progress and the final result.

use super::change::ChangeSet;
use super::{Fingerprint, ItemRef, Language, Place};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HomeSection {
    Library,
    ThisDocument,
    Cited,
    AddedByAi,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeReadRequest {
    pub language: Language,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeModel {
    pub sections: Vec<HomeSectionRow>,
    pub pack_defaults: HomePackOptions,
    /// The Cited menu. A manuscript supplies its own filenames after checking.
    pub exports: Vec<HomeExport>,
    pub styles: Vec<super::settings::SettingsCatalogueOption>,
    pub document_extensions: Vec<String>,
    pub library_import_extensions: Vec<String>,
    pub words: HomeWords,
    /// Synced cloud folders on this computer. A pack saved in one can be
    /// shared as a link by that service, from the system share menu.
    pub cloud_folders: Vec<HomeCloudFolder>,
}

/// A folder a cloud service keeps in sync, found where its app puts it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HomeCloudFolder {
    pub service: CloudService,
    /// The service's name, with the account's folder suffix when one
    /// service has two.
    pub name: String,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CloudService {
    IcloudDrive,
    Dropbox,
    GoogleDrive,
    Onedrive,
    Box,
    Other,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeSectionRow {
    pub section: HomeSection,
    pub title: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeWords {
    pub choose_document: String,
    pub drop_document: String,
    pub finish_document: String,
    pub export_references: String,
    pub export_text: String,
    pub export_rich_text: String,
    pub save_bibliography: String,
    pub citation_style: String,
    pub default_style: String,
    pub search_styles: String,
    pub review_pack: String,
    pub change_selection: String,
    pub continue_without_files: String,
    pub open_with: String,
    pub pack_numbered: String,
    pub pack_format: String,
    pub pack_folder: String,
    pub share_pack: String,
    pub open_upload: String,
    pub upload_unknown: String,
    pub open_document: String,
    pub reveal_file: String,
    pub file_copied: String,
    pub copy_pack: String,
    /// The menu title for saving the pack in a cloud folder to share a link.
    pub share_link: String,
    /// What a link from a cloud folder means for privacy.
    pub share_link_help: String,
    pub list_copied: String,
    pub include_reference_files: String,
    pub copy_hint_text: String,
    pub copy_hint_files: String,
    pub edit_pack: String,
    pub pack_zip: String,
    pub recopy: String,
    pub open_reference: String,
    pub refresh: String,
    pub current_draft: String,
    pub chosen_references: String,
    pub choose_references: String,
    pub include_pdfs: String,
    pub save_pack: String,
    pub start_references: String,
    pub review_intake: String,
    pub choose_folder: String,
    pub paste_to_add: String,
    pub reference_input: String,
    pub add_reference: String,
    /// The history list's filter: everything, or what was cited since Ibis opened.
    pub history: String,
    pub history_all: String,
    pub history_since_opening: String,
    pub references_filename: String,
    pub cancel: String,
    /// The sidebar's headings: the documents opened here, then the library's lists.
    pub documents: String,
    pub library: String,
    /// The document view's sections, in order.
    pub needs_attention: String,
    pub citations: String,
    pub bibliography: String,
    pub copy_bibliography: String,
    pub share: String,
    pub no_citations: String,
    /// Review Changes: one view for every change to a library file.
    pub review_changes: String,
    pub show_diff: String,
    pub change_added: String,
    pub change_removed: String,
    pub change_changed: String,
    pub change_moved: String,
    pub applied: String,
    pub undo: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeStartRequest {
    pub language: Language,
    /// The same session-only file override the picker can open.
    pub library_file: Option<String>,
    pub work: HomeWork,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeJobRequest {
    pub id: u64,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum HomeWork {
    ChooseDocument {
        path: String,
    },
    /// Select the document, then check its citations offline. The job publishes
    /// the selection in `opened_document` and returns the usual check report.
    OpenDocument {
        path: String,
    },
    CheckDocument {
        path: String,
    },
    CheckDocumentLocal {
        path: String,
    },
    ExportDocument {
        path: String,
        format: HomeExportFormat,
        destination: String,
        style: Option<String>,
    },
    FinishDocument {
        path: String,
        destination: String,
        style: Option<String>,
    },
    Cited {},
    CitedSinceOpening {},
    CopyCitation {
        items: Vec<ItemRef>,
        app: Option<String>,
    },
    ReviewBibliography {
        items: Vec<ItemRef>,
        style: Option<String>,
    },
    OpenReference {
        item: ItemRef,
    },
    ExportReferences {
        items: Vec<ItemRef>,
        format: HomeExportFormat,
        destination: String,
        style: Option<String>,
    },
    /// Prepare a new, self-contained copy for review and native handoff.
    Share {
        source: HomePackSource,
        options: HomePackOptions,
    },
    /// Release this exact staged copy, without reading its sources again.
    AcknowledgePack {
        revision: u64,
    },
    /// Consume one confirmation from the last review on this connection.
    Upload {
        confirmation: String,
    },
    /// Carry out one offered `HomeTarget::Run`.
    Offered {
        offer: HomeOffer,
    },
    StartReferences {
        destination: String,
    },
    /// Check every DOI and ISBN of the open library, ask ORCID for fuller
    /// names and Unpaywall for free copies, as far as each is switched on.
    CheckLibrary {},
    LibraryChange {
        change: HomeLibraryChange,
    },
    /// Undo a report's manuscript change, then check the document again offline.
    UndoRename {
        path: String,
        token: super::Fingerprint,
    },
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HomeExportFormat {
    Bibtex,
    Ris,
    CslJson,
    Csv,
    CitationCff,
    ReadingListHtml,
    ReadingListMarkdown,
    ReadingListText,
}

/// Nothing in the review authorizes a different pack, account or service.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeUploadOffer {
    pub destination: String,
    pub label: String,
    pub review: String,
    /// Absent when the review explains why this action is unavailable.
    pub confirmation: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "source", rename_all = "kebab-case", deny_unknown_fields)]
pub enum HomePackSource {
    Draft { items: Vec<ItemRef> },
    Document { path: String },
    Selection { items: Vec<ItemRef> },
}

/// Every new invocation starts with a ZIP containing only the reading list.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomePackOptions {
    pub pdfs: bool,
    pub reference_files: bool,
    pub style: Option<String>,
    pub folder: bool,
    pub numbered: bool,
}

/// The artifact in temporary storage is also the one handed to the OS.
/// A later job must never replace it while a recipient can still read it.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomePack {
    pub acknowledge: Option<u64>,
    pub handoff: Option<HomeHandoff>,
    pub filename: String,
    pub summary: String,
    pub titles: Vec<String>,
    pub files: Vec<String>,
    pub exclusions: Vec<String>,
}

/// Only returned once the review permits handing the pack to a recipient.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeHandoff {
    pub filename: String,
    pub uploads: Vec<HomeUploadOffer>,
    pub path: String,
    /// Copy as a formatted list only when no extra files were requested.
    pub text: Option<String>,
    pub html: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeJobState {
    pub id: u64,
    /// A phase, the cancelling message, or what stopped the job.
    pub status: String,
    pub running: bool,
    pub cancellable: bool,
    /// The selection accepted by OpenDocument. Available during the check
    /// and retained even if the check fails or is cancelled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_document: Option<HomeDocument>,
    pub result: Option<HomeResult>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum HomeResult {
    Pack {
        pack: HomePack,
    },
    Document {
        document: HomeDocument,
    },
    Report {
        report: HomeReport,
    },
    Cited {
        groups: Vec<HomeCitedGroup>,
        scopes: Vec<HomeCitedScope>,
        message: String,
    },
    Copied {
        text: String,
        html: Option<String>,
        rtf: Option<String>,
        message: String,
    },
    Bibliography {
        text: String,
        html: Option<String>,
        rtf: Option<String>,
    },
    Open {
        uri: String,
    },
    /// The reference has a PDF on this computer: the Reader opens it.
    Read {
        item: ItemRef,
    },
    Library {
        path: String,
        message: String,
    },
    Intake {
        review: IntakeReview,
    },
    RecordProblems {
        form: Box<RecordForm>,
    },
    LibraryChanged {
        message: String,
        item: Option<ItemRef>,
        /// Takes back this change. The Library's own Undo is for the newest
        /// one, which another window may have made since.
        undo: Option<HomeLibraryUndo>,
    },
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeBrowseRequest {
    /// Choose every match, up to 1,000: the rows and the revision pairs are then of all of them, from one reading.
    pub select_all: Option<bool>,
    pub language: Language,
    pub query: HomeLibraryQuery,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeLibraryQuery {
    pub offset: usize,
    pub source: Option<String>,
    pub year: Option<String>,
    pub query: String,
    pub trash: bool,
    pub collection: Option<String>,
    pub saved_search: Option<String>,
    pub selected: Option<ItemRef>,
    pub sort: Option<HomeLibrarySort>,
    pub pdf: Option<HomeLibraryPdf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HomeLibrarySort {
    DateAdded,
    Title,
    Author,
    Year,
    Relevance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HomeLibraryPdf {
    With,
    Without,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeLibrarySource {
    pub id: String,
    pub name: String,
    pub problem: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeLibraryItem {
    pub item: ItemRef,
    pub revision: Fingerprint,
}

/// The change Undo takes back. Sending its name means a newer change is never
/// taken back in its place.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryUndo {
    pub change: Fingerprint,
    pub label: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryView {
    pub years: Vec<String>,
    pub sources: Vec<HomeLibrarySource>,
    pub total: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<HomeLibraryUndo>,
    pub selection: Vec<HomeLibraryItem>,
    pub can_select_all: bool,
    pub can_add: bool,
    pub sort: HomeLibrarySort,
    pub query: HomeLibraryQuery,
    pub rows: Vec<HomeLibraryRow>,
    pub selected: Option<HomeLibraryRow>,
    pub collections: Vec<HomeLibraryChoice>,
    pub saved_searches: Vec<HomeLibraryChoice>,
    pub matches: String,
    pub words: HomeLibraryWords,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryRow {
    pub can_open: bool,
    pub key: String,
    pub venue: String,
    pub sources: Vec<String>,
    pub item: ItemRef,
    pub revision: Fingerprint,
    pub title: String,
    pub author: String,
    pub year: String,
    /// What tells this reference from another of its title, on one line.
    pub told_apart: String,
    pub details: Vec<RecordProperty>,
    pub has_pdf: bool,
    pub pdf_actions: Vec<LibraryPdfAction>,
    pub collections: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryChoice {
    pub revision: Option<Fingerprint>,
    pub id: String,
    pub title: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryWords {
    pub filter: String,
    pub add_menu: String,
    pub venue: String,
    pub source: String,
    pub files: String,
    pub merge: String,
    pub keep: String,
    pub preview: String,
    pub open: String,
    pub export: String,
    pub share: String,
    pub clear_filters: String,
    pub select_all: String,
    pub remove_from_collection: String,
    pub rename_collection: String,
    pub delete_collection: String,
    pub delete_permanently: String,
    pub confirm_delete: String,
    pub apply_venue: String,

    pub search: String,
    pub add: String,
    pub save: String,
    pub edit: String,
    pub title: String,
    pub author: String,
    pub year: String,
    pub cite: String,
    pub trash: String,
    pub move_to_trash: String,
    pub restore: String,
    pub collections: String,
    pub new_collection: String,
    pub add_to_collection: String,
    pub saved_searches: String,
    pub save_search: String,
    pub name: String,
    pub all: String,
    pub sort: String,
    pub date_added: String,
    pub relevance: String,
    pub with_pdf: String,
    pub without_pdf: String,
    pub import_files: String,
    pub back: String,
    pub cancel: String,
    pub documents: String,
    pub empty: String,
    pub pdf: String,
    pub refresh: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeRecordRequest {
    pub language: Language,
    pub item: Option<ItemRef>,
    pub draft: Option<RecordDraft>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordDraft {
    pub original: Option<HomeLibraryItem>,
    pub item_type: String,
    pub people: Vec<RecordPerson>,
    pub values: Vec<RecordValue>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordValue {
    pub id: String,
    pub value: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RecordRole {
    Author,
    Editor,
    Translator,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordPerson {
    /// Index in the original list, independent of the current order and role.
    pub origin: Option<usize>,
    pub role: RecordRole,
    pub name: RecordName,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum RecordName {
    Person { family: String, given: String },
    Organization { name: String },
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RecordControl {
    Line,
    Multiline,
    Date,
    Web,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct RecordField {
    pub id: String,
    pub label: String,
    pub value: String,
    pub control: RecordControl,
    pub visible: bool,
    pub problem: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct RecordProperty {
    pub label: String,
    pub value: String,
    pub link: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct RecordTypeChoice {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct RecordRoleChoice {
    pub role: RecordRole,
    pub label: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct RecordCreator {
    pub person: RecordPerson,
    pub problem: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct RecordForm {
    pub original: Option<HomeLibraryItem>,
    pub item_type: String,
    pub types: Vec<RecordTypeChoice>,
    pub roles: Vec<RecordRoleChoice>,
    pub people: Vec<RecordCreator>,
    pub fields: Vec<RecordField>,
    pub kept: Option<String>,
    pub problem: Option<String>,
    pub words: RecordWords,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct RecordWords {
    pub kind: String,
    pub people: String,
    pub details: String,
    pub longer: String,
    pub person: String,
    pub organization: String,
    pub role: String,
    pub family: String,
    pub given: String,
    pub name: String,
    pub add_person: String,
    pub remove: String,
    pub up: String,
    pub down: String,
    pub save: String,
    pub cancel: String,
    pub heading: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum HomeLibraryChange {
    Save {
        draft: RecordDraft,
    },
    Trash {
        items: Vec<HomeLibraryItem>,
    },
    Restore {
        items: Vec<HomeLibraryItem>,
    },
    DeletePermanently {
        items: Vec<HomeLibraryItem>,
        confirmed: bool,
    },
    SetVenue {
        items: Vec<HomeLibraryItem>,
        venue: String,
    },
    Merge {
        keep: HomeLibraryItem,
        retire: HomeLibraryItem,
    },
    Undo {
        change: Fingerprint,
    },
    CreateCollection {
        name: String,
    },
    RenameCollection {
        collection: String,
        revision: Fingerprint,
        name: String,
    },
    DeleteCollection {
        collection: String,
        revision: Fingerprint,
    },
    AddToCollection {
        items: Vec<HomeLibraryItem>,
        collection: String,
    },
    RemoveFromCollection {
        items: Vec<HomeLibraryItem>,
        collection: String,
    },
    SaveSearch {
        name: String,
        query: HomeLibraryQuery,
    },
    PreferPdf {
        file: HomeLibraryItem,
    },
    UnlinkPdf {
        file: HomeLibraryItem,
    },
    ReadIntake {
        target: Option<HomeLibraryItem>,
        paths: Vec<String>,
        text: String,
    },
    /// Read the same inputs again, now asking online services about what only
    /// a PDF or a search could name. The picks stay as they are.
    LookUpIntake {
        revision: u64,
        picks: Vec<IntakePick>,
    },
    SaveIntake {
        revision: u64,
        picks: Vec<IntakePick>,
    },
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct LibraryPdfAction {
    pub label: String,
    pub target: HomeLibraryItem,
    pub operation: LibraryPdfOperation,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LibraryPdfOperation {
    Choose,
    Prefer,
    Unlink,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct IntakeReview {
    pub revision: u64,
    pub rows: Vec<IntakeRow>,
    pub message: Option<String>,
    /// Names the button that looks more up online. Nothing found in a PDF and
    /// no pasted prose is sent before the person presses it.
    pub look_up: Option<String>,
    pub save: String,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum IntakeState {
    /// Can be saved, and starts ticked.
    Selected,
    /// Can be saved, and starts unticked.
    Available,
    Unreadable,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct IntakeRow {
    pub title: String,
    pub state: IntakeState,
    pub reason: String,
    pub details: Vec<RecordProperty>,
    pub choices: Vec<IntakeOption>,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum IntakeChoice {
    Fill,
    Both,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct IntakeOption {
    pub choice: IntakeChoice,
    pub label: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IntakePick {
    pub index: usize,
    pub choice: Option<IntakeChoice>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeOverviewRequest {
    pub language: Language,
    /// The library the window works on, when the shell chose one.
    pub library_file: Option<String>,
    /// Asked because of `read_again_ms`, so nothing is read anew.
    #[serde(default)]
    pub again: bool,
}

/// A source problem leaves the overview visible without actionable rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryOverview {
    /// The name people know it by, such as “Zotero” or a file's name.
    pub name: String,
    /// What kind of source it is, such as “Zotero library”.
    pub kind: String,
    /// The file, for a library read from one.
    pub path: Option<String>,
    /// That file again when Ibis can change it: a `.bib` it could read.
    pub bibliography: Option<String>,
    /// Such as “1,204 references”; none while it cannot be read.
    pub references: Option<String>,
    /// Such as “Checked 3 days ago” or “Not checked yet”.
    pub checked: String,
    /// Why it cannot be read now, or that none is chosen.
    pub problem: Option<String>,
    pub actions: Vec<HomeAction>,
    /// The library is still being read and this says what was last known.
    /// Ask with `again` after this many milliseconds.
    pub read_again_ms: Option<u32>,
    /// What `home/browse` answers may have changed since the last overview.
    pub rows_changed: bool,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeDocument {
    pub actions: Vec<HomeAction>,
    pub path: String,
    pub name: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeSave {
    pub basename: String,
    pub extension: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeExport {
    pub format: HomeExportFormat,
    pub label: String,
    pub file: HomeSave,
}

/// Only a successful check has these controls, including a clean check.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeReview {
    pub primary: ReviewAction,
    /// One step per finding, in the same order as the report.
    pub evidence: Vec<ReviewEvidence>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReviewEvidence {
    pub previous: Option<ReviewLink>,
    pub next: Option<ReviewLink>,
    pub primary: ReviewAction,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReviewLink {
    pub index: usize,
    pub label: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReviewAction {
    pub kind: ReviewKind,
    pub label: String,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewKind {
    ReviewNext,
    Finding,
    Recheck,
    Bibliography,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeDocumentTools {
    /// Offered independently of the export menu and the finished copy.
    pub pack: Option<HomePackSource>,
    pub review: HomeReview,
    pub path: String,
    pub summary: String,
    /// Bibliography in first-citation order.
    pub items: Vec<ItemRef>,
    pub exports: Vec<HomeExport>,
    pub finish: Option<HomeSave>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeReport {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<HomeAction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Box<HomeDocumentTools>>,
    pub message: String,
    pub findings: Vec<HomeFinding>,
    pub files: Vec<String>,
    pub saved: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_append: Option<Box<super::picker::ProjectAppendUndo>>,
    /// A checked document's citations, in document order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub citations: Vec<HomeCitation>,
    /// What a check left out, such as the online lookups when they are off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A library check's corrections to its file: show this change for review
    /// as soon as the report is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixes: Option<HomeOffer>,
    /// Review all proposed additions to the same file together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch: Option<Box<HomeAction>>,
    /// A page the work made online, such as an upload's draft, to open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The manuscript change this work made, with its undo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<Box<HomeUndo>>,
}

/// One citation as the document writes it, where it is, and the references
/// it names that the library has.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeCitation {
    pub text: String,
    /// Such as “Paragraph 12” or “Line 40”.
    pub place: String,
    pub items: Vec<ItemRef>,
    /// The titles of the references it names that the library has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub works: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeFinding {
    pub kind: HomeFindingKind,
    pub text: String,
    pub place: Option<Place>,
    /// Where the finding is, in the document's own unit, such as “Paragraph 5”.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// Absent for informational findings. Never infer navigation from text.
    pub action: Option<HomeAction>,
}

/// Only eligible commands are projected, in display order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HomeAction {
    pub target: HomeTarget,
    pub label_id: String,
    pub label: String,
    pub help: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<HomeLineChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<HomeBatch>,
}

/// How an app carries out an action. What the action is stays in the engine,
/// so a new fix is a new `Run` or `Change` and needs no app code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "command", rename_all = "kebab-case")]
pub enum HomeTarget {
    CheckDocument {
        path: String,
    },
    CheckLibrary {},
    OpenDocument {
        path: String,
    },
    Reveal {
        path: String,
    },
    OpenLink {
        url: String,
    },
    /// Start `HomeWork::Offered`, then draw its report or open its address.
    Run {
        offer: HomeOffer,
        /// The report's other actions end when this starts, so clear it.
        clears_report: bool,
    },
    /// Show a change to a bibliography for review, by `bib/run`.
    Change {
        offer: HomeOffer,
        /// The document to check again once the change is made or undone.
        /// Without one, the library is read again.
        recheck: Option<String>,
    },
}

/// One action the engine remembers from the report or overview it sent.
/// Send it back as it came; a newer report ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeOffer {
    pub revision: u64,
    pub number: usize,
}

/// The one line an action changes, as it is and as it will be.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HomeLineChange {
    pub before: String,
    pub after: String,
}

/// The file a batch changes, and what it changes there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HomeBatch {
    pub path: String,
    pub name: String,
    /// Such as the keys it adds.
    pub entries: String,
}

/// `bib/run`: change a bibliography as a report or the overview offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum HomeChange {
    /// Only shown until `apply` holds the confirmation of the change shown.
    Offered {
        offer: HomeOffer,
        #[serde(default)]
        apply: Option<Fingerprint>,
    },
    /// Restore the file as it was before the change `token` names.
    Undo { path: String, token: Fingerprint },
}

/// The reply carries the request for the next step, so no app builds one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum HomeChangeResult {
    /// Send `apply` to make exactly this change.
    Preview {
        changes: ChangeSet,
        apply: HomeChange,
    },
    /// Send `undo` to take it back while the file is as the change left it.
    Applied {
        changes: ChangeSet,
        undo: Option<HomeChange>,
    },
    Undone {},
    /// Nothing was written, and why.
    Refused {
        message: String,
    },
}

/// A manuscript change the report's work made, and its one undo: send
/// `HomeWork::UndoRename` with `path` and `token` while the file is unchanged.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeUndo {
    pub path: String,
    pub token: super::Fingerprint,
    /// What changed, such as “draft.tex now cites lantern2026.”
    pub text: String,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HomeFindingKind {
    Citation,
    Document,
    Quote,
    Link,
    Retraction,
    Identifier,
    Name,
    FreeCopy,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeCitedScope {
    pub title: String,
    pub items: Vec<ItemRef>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeCitedGroup {
    pub app: Option<String>,
    pub title: String,
    pub references: Vec<HomeReference>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeReference {
    pub item: ItemRef,
    pub title: String,
}

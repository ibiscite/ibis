//! The Ibis window's local shell contract. A job belongs to the connection
//! that starts it. Scoped job events carry progress and the final result.

use super::change::ChangeSet;
use super::{Fingerprint, ItemRef, Language, LibraryId, Place};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HomeSection {
    Library,
    ThisDocument,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeReadRequest {
    pub language: Language,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeModel {
    pub share: HomeShareModel,
    pub sections: Vec<HomeSectionRow>,
    pub pack_defaults: HomePackOptions,
    /// How chosen references can be saved. A manuscript supplies its own filenames after checking.
    pub exports: Vec<HomeExport>,
    pub styles: Vec<super::settings::SettingsCatalogueOption>,
    pub document_extensions: Vec<String>,
    pub library_import_extensions: Vec<String>,
    pub words: HomeWords,
    /// Synced cloud folders on this computer. A pack saved in one can be
    /// shared as a link by that service, from the system share menu.
    pub cloud_folders: Vec<HomeCloudFolder>,
}

/// What a key does in the Ibis window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HomeCommand {
    FindReferences,
    NewReference,
    ShowDetails,
    RefreshLibrary,
    SelectAll,
    UndoChange,
    PasteReferences,
    /// The first key shows the first page of the sidebar, the second the next.
    ShowPage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HomeShortcut {
    pub command: HomeCommand,
    /// Empty when the person took the key away.
    pub keys: Vec<super::picker::PickerKeyChord>,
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

/// Save one file the Share sheet has ready.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeSaveShareRequest {
    pub language: Language,
    pub library_file: Option<String>,
    /// The ready file or folder, as the sheet was given it.
    pub path: String,
    /// Without a destination, check the review before a native handoff.
    pub destination: Option<String>,
    /// The system asked, and the person chose to replace the file there.
    pub replace: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeSaveShareResult {
    /// Why nothing was saved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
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
    /// Check the document again as it was last checked: online only when that
    /// was `CheckDocument`. For every check a change or Check Again asks for.
    RecheckDocument {
        path: String,
    },
    CompareReply {
        path: String,
        reply: String,
    },
    /// The local check for the Mac's Shortcuts, with only the libraries granted to it.
    CheckDocumentForShortcut {
        path: String,
    },
    ExportDocument {
        path: String,
        format: HomeExportFormat,
        destination: String,
        style: Option<String>,
        /// The system asked, and the person chose to replace the file there.
        replace: bool,
    },
    FinishDocument {
        path: String,
        destination: String,
        style: Option<String>,
        /// The system asked, and the person chose to replace the file there.
        replace: bool,
    },
    CopyCitation {
        items: Vec<ItemRef>,
        app: Option<String>,
    },
    ReviewBibliography {
        view: Option<HomeLibraryQuery>,
        items: Vec<ItemRef>,
        style: Option<String>,
    },
    OpenReference {
        item: ItemRef,
    },
    ExportReferences {
        view: Option<HomeLibraryQuery>,
        items: Vec<ItemRef>,
        format: HomeExportFormat,
        destination: String,
        style: Option<String>,
        /// The system asked, and the person chose to replace the file there.
        replace: bool,
    },
    /// Fill the Share sheet: the preview, and the same rendering ready to copy or save. A later
    /// choice replaces one that is still being prepared.
    PrepareShare {
        source: HomePackSource,
        choice: HomeShareChoice,
    },
    /// Hand over what `HomeShare::acknowledge` withheld, without the references its exclusions name.
    AcknowledgeShare {
        revision: u64,
    },
    // Share and AcknowledgePack go when every window draws PrepareShare.
    Share {
        source: HomePackSource,
        options: HomePackOptions,
    },
    AcknowledgePack {
        revision: u64,
    },
    /// Consume one confirmation from the last review on this connection.
    Upload {
        confirmation: String,
    },
    /// Save the reviewed library version to a new reference set.
    SaveRevision {
        offer: HomeOffer,
        destination: String,
    },
    /// Carry out one offered `HomeTarget::Run`.
    Offered {
        offer: HomeOffer,
    },
    /// Carry out the offer of a report's `HomeForm`, with one value for each field.
    Answered {
        offer: HomeOffer,
        values: Vec<RecordValue>,
    },
    /// Check every DOI and ISBN of the open library, ask ORCID for fuller
    /// names and Unpaywall for free copies, as far as each is switched on.
    CheckLibrary {},
    /// Write a copy of the manuscript with the page corrections the person ticked in
    /// a report's `HomeCorrections`. The manuscript itself never changes.
    SaveCorrections {
        offer: HomeOffer,
        /// The `id` of each ticked row.
        chosen: Vec<String>,
        destination: String,
        /// The system asked, and the person chose to replace the file there.
        replace: bool,
    },
    /// Reopen the selected local Zotero libraries on a cancellable worker.
    ReadingWeek {},
    LibraryChange {
        change: HomeLibraryChange,
    },
    /// Undo a report's manuscript change, then check the document again offline.
    UndoRename {
        path: String,
        token: super::Fingerprint,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HomeShareAs {
    Bibliography,
    Citation,
    Links,
    ReferenceFile,
    Pack,
}

/// What the person chose in the sheet. The answer gives it back with the gaps filled in.
#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct HomeShareChoice {
    /// None starts with the bibliography.
    pub way: Option<HomeShareAs>,
    pub style: Option<String>,
    /// None is the last file format shared.
    pub format: Option<HomeExportFormat>,
    pub folder: bool,
    pub numbered: bool,
    pub pdfs: bool,
    pub reference_files: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HomeShareMain {
    Copy,
    Save,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeShareWay {
    pub way: HomeShareAs,
    pub label: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeShareFile {
    pub label: String,
    pub filename: String,
    pub path: String,
}

#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct HomeShareHandoff {
    pub text: Option<String>,
    pub html: Option<String>,
    /// `text`, `html` and `rtf` go on the clipboard together.
    pub rtf: Option<String>,
    /// For Save As, already written: copy the chosen one to where the person says. The first is the default.
    pub files: Vec<HomeShareFile>,
    pub uploads: Vec<HomeUploadOffer>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeShare {
    /// Such as “3 selected references”.
    pub scope: String,
    pub choice: HomeShareChoice,
    pub ways: Vec<HomeShareWay>,
    /// Only for a reference file.
    pub formats: Vec<HomeExport>,
    pub has_style: bool,
    /// The first entries, as the output has them.
    pub preview: Vec<String>,
    /// Such as “and 9 more”.
    pub more: Option<String>,
    /// The file’s kind and size.
    pub detail: Option<String>,
    /// What is left out. `handoff` waits until the person agrees with `acknowledge`.
    pub exclusions: Vec<String>,
    pub acknowledge: Option<u64>,
    /// The sheet's one main button.
    pub main: HomeShareMain,
    pub can_copy: bool,
    pub handoff: Option<HomeShareHandoff>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeShareModel {
    pub words: HomeShareWords,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeShareWords {
    pub title: String,
    pub as_label: String,
    pub style: String,
    pub file_format: String,
    pub copy: String,
    pub save_as: String,
    pub open_with: String,
    pub share: String,
    pub cancel: String,
    pub copied: String,
    pub pdfs: String,
    pub reference_files: String,
    pub numbered: String,
    pub folder: String,
    pub continue_without: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
    /// A document whose citations a report on screen lists. Sharing stops if they are no longer the same.
    CheckedDocument {
        path: String,
    },
    /// The whole list the last `home/browse` with this query showed, rows not loaded included.
    Shown {
        query: HomeLibraryQuery,
    },
    /// What the picker holds. Empty is the saved draft.
    Draft {
        items: Vec<ItemRef>,
    },
    /// A document no one was shown a list for: it is read as it stands.
    Document {
        path: String,
    },
    Selection {
        items: Vec<ItemRef>,
    },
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
    ReadingWeek {
        week: HomeReadingWeek,
    },
    Share {
        share: HomeShare,
    },
    Pack {
        pack: HomePack,
    },
    Document {
        document: HomeDocument,
    },
    Report {
        report: HomeReport,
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
    Merge {
        review: Box<HomeMergeView>,
    },
    Intake {
        review: IntakeReview,
    },
    RecordProblems {
        form: Box<RecordForm>,
    },
    LibraryChanged {
        problem: bool,
        message: String,
        /// Empty when the selection should stay as it was.
        items: Vec<ItemRef>,
        /// Takes back this change. The Library's own Undo is for the newest
        /// one, which another window may have made since.
        undo: Option<HomeLibraryUndo>,
    },
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeBrowseRequest {
    pub selection: Option<Vec<ItemRef>>,
    /// Choose every match, up to 1,000: the rows are then all of them, from one reading.
    pub select_all: Option<bool>,
    pub language: Language,
    pub query: HomeLibraryQuery,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeLibraryQuery {
    /// Set by Browse. Whole-list actions must echo the revision they displayed.
    pub revision: Option<u64>,
    pub offset: usize,
    pub source: Option<String>,
    pub year: Option<String>,
    /// One of [`HomeLibraryView::lists`]. None is every reference.
    pub list: Option<HomeLibraryListId>,
    pub query: String,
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
    /// The latest citation first. Only for a list of cited references.
    LastCited,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeLibrarySortRow {
    pub sort: HomeLibrarySort,
    pub title: String,
}

/// A part of the library to show alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "list", rename_all = "kebab-case", deny_unknown_fields)]
pub enum HomeLibraryListId {
    /// Everything cited lately.
    Cited {},
    CitedSinceOpening {},
    /// What was cited into one document, or one app when it names none.
    CitedIn {
        place: super::Fingerprint,
    },
    /// What an AI app added and nobody has looked at yet.
    AddedByAi {},
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryList {
    pub id: HomeLibraryListId,
    pub title: String,
    pub count: usize,
    /// Copy a citation from this list as this app takes it: [`HomeWork::CopyCitation`].
    pub app: Option<String>,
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

/// The change Undo takes back. Sending its name means a newer change is never
/// taken back in its place.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryUndo {
    pub change: Fingerprint,
    pub label: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryView {
    pub scope: String,
    /// Replace %n with the size of the live selection.
    pub selection_label: String,
    pub years: Vec<String>,
    pub sources: Vec<HomeLibrarySource>,
    /// The Show filter's choices after All, in order.
    pub lists: Vec<HomeLibraryList>,
    /// The Sort choices that mean something for what is shown, in order.
    pub sorts: Vec<HomeLibrarySortRow>,
    /// A line above the rows, such as where the rest of a list is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Keeps everything the shown AI list holds that Ibis could check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_all: Option<super::system_actions::AiAdditionDecision>,
    pub total: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<HomeLibraryUndo>,
    pub selection: Vec<ItemRef>,
    pub positions: Vec<usize>,
    pub can_select_all: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
    /// New references can be added where this library is kept.
    pub can_add: bool,
    /// Whether Ibis knows which references have a PDF, so they can be told apart.
    pub knows_pdfs: bool,
    pub sort: HomeLibrarySort,
    pub query: HomeLibraryQuery,
    pub rows: Vec<HomeLibraryRow>,
    pub selected: Option<HomeLibraryRow>,
    pub matches: String,
    pub words: HomeLibraryWords,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryRow {
    pub metadata: String,
    pub can_open: bool,
    pub key: String,
    pub show_key: bool,
    pub item: ItemRef,
    pub title: String,
    pub author: String,
    pub year: String,
    pub details: Vec<RecordProperty>,
    pub has_pdf: bool,
    /// Where to change it: the reference in Zotero, or its library file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<HomeAction>,
    /// A PDF on this computer can be attached: `HomeLibraryChange::AttachPdf`.
    /// Only a `.bib` that Ibis writes; Zotero keeps its own PDFs.
    pub can_attach: bool,
    /// An AI app added it and nobody has looked at it yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_review: Option<HomeLibraryReview>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryReview {
    /// What Keep and Remove send in an `AiAdditionDecision`.
    pub id: String,
    /// Which app added it, and whether Ibis could check it.
    pub detail: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct HomeLibraryWords {
    pub filter: String,
    /// The filter that shows a list of its own.
    pub show: String,
    pub add_menu: String,
    pub source: String,
    pub files: String,
    pub clear_filters: String,
    pub select_all: String,
    pub search: String,
    pub title: String,
    pub year: String,
    pub cite: String,
    pub all: String,
    pub sort: String,
    pub with_pdf: String,
    pub without_pdf: String,
    pub import_files: String,
    pub back: String,
    pub pdf: String,
    pub attach_pdf: String,
    /// Opens and closes one reference's details.
    pub details: String,
    /// Shows again what the last Check Library found.
    pub check_results: String,
    /// Available only with a local Zotero library.
    pub reading_week: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeReadingWeek {
    pub title: String,
    pub filter: String,
    pub empty: String,
    pub notice: Option<String>,
    pub marks: Vec<HomeReadingMark>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeReadingMark {
    pub reference: String,
    pub text: String,
    pub comment: Option<String>,
    pub uri: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HomeRecordRequest {
    pub language: Language,
    pub draft: Option<RecordDraft>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordDraft {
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
    pub item_type: String,
    pub types: Vec<RecordTypeChoice>,
    pub roles: Vec<RecordRoleChoice>,
    pub people: Vec<RecordCreator>,
    pub fields: Vec<RecordField>,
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

/// A revision names this exact selection and preview on this connection.
/// A new answer replaces it, even when just one tick changed.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeMergeView {
    pub details_label: String,
    pub revision: u64,
    pub heading: String,
    pub message: Option<String>,
    pub lines: Vec<HomeMergeLine>,
    pub clashes: Vec<HomeMergeClash>,
    pub only_yours: Vec<String>,
    pub formatting: Option<String>,
    pub notes: Vec<String>,
    pub choose_text: Option<String>,
    pub text_extensions: Vec<String>,
    pub back: Option<String>,
    pub places: Vec<HomeMergePlace>,
    pub apply: String,
    pub can_apply: bool,
    pub cancel: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeMergeLine {
    /// None for a field. An empty list is a closed disclosure.
    pub details: Option<Vec<String>>,
    pub id: usize,
    pub kind: HomeMergeKind,
    pub label: String,
    pub taken: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HomeMergeKind {
    New,
    Added,
    Different,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeMergeClash {
    pub heading: String,
    pub ours: String,
    pub theirs: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeMergePlace {
    pub location: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum HomeLibraryChange {
    /// Add the reference typed in the form.
    Save {
        library: Option<LibraryId>,
        draft: RecordDraft,
    },
    Undo {
        change: Fingerprint,
    },
    /// Name this PDF in the reference's `.bib` entry. The PDF stays where it is.
    AttachPdf {
        item: ItemRef,
        /// What its row showed when the person chose Attach PDF: its key can be
        /// another work's by the time they have chosen the file.
        title: String,
        author: String,
        year: String,
        path: String,
    },
    /// The Library accepts both lists to compare and files to import.
    DropFiles {
        paths: Vec<String>,
    },
    ReadMerge {
        path: String,
    },
    MergeDetails {
        revision: u64,
        id: usize,
    },
    ToggleMerge {
        revision: u64,
        id: usize,
    },
    /// Choose their text. None returns to the bibliography alone.
    PreviewMergeText {
        revision: u64,
        path: Option<String>,
    },
    ApplyMerge {
        revision: u64,
    },
    ReadIntake {
        paths: Vec<String>,
        text: String,
    },
    /// Read the same inputs again, now asking online services about what only
    /// a PDF or a search could name. The picks stay as they are.
    LookUpIntake {
        /// Local drafts in review order. Never used for lookup.
        titles: Vec<String>,
        revision: u64,
        picks: Vec<usize>,
    },
    ReviewTitles {
        revision: u64,
        picks: Vec<usize>,
        titles: Vec<String>,
    },
    SaveIntake {
        revision: u64,
        /// The ticked rows, by their place.
        picks: Vec<usize>,
    },
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct IntakeReview {
    pub limit: usize,
    pub limit_message: String,
    /// Replace %n with the sum of the ticked weights.
    pub save_count: String,
    pub incoming: String,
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
    /// Cannot be saved: it is there already, or Ibis could not read it.
    Blocked,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct IntakeRow {
    pub draft: String,
    /// Only the first row of a group carries its heading.
    pub heading: String,
    pub weight: usize,
    pub comparison: Vec<RecordProperty>,
    pub existing: Option<ItemRef>,
    pub title_prompt: Option<String>,
    pub title: String,
    pub state: IntakeState,
    pub reason: String,
    pub details: Vec<RecordProperty>,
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
    pub destination: Option<LibraryId>,
    /// The name people know it by, such as “Zotero” or a file's name.
    pub name: String,
    /// What kind of source it is, such as “Zotero library”.
    pub kind: String,
    /// The file, for a library read from one.
    pub path: Option<String>,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
    /// What to fill in before the report's work can start. Draw it below the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<Box<HomeForm>>,
    /// Page corrections to choose from. Draw them below the message, none ticked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrections: Option<Box<HomeCorrections>>,
    pub findings: Vec<HomeFinding>,
    pub files: Vec<String>,
    pub saved: Option<String>,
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

/// A few fields and the button that sends them as `HomeWork::Answered`. When a
/// value can't be used, the next report has the form again with its problem.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeForm {
    pub offer: HomeOffer,
    pub fields: Vec<RecordField>,
    pub submit: String,
    pub help: String,
}

/// Rows to tick one by one, and the button that saves the ticked ones in a new
/// file as `HomeWork::SaveCorrections`. It has no way to tick every row at once.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeCorrections {
    pub offer: HomeOffer,
    pub title: String,
    pub rows: Vec<HomeCorrection>,
    /// The label of the save button, which works once a row is ticked.
    pub save: String,
    pub help: String,
    pub file: HomeSave,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeCorrection {
    pub id: String,
    /// The quotation that was found on the new page.
    pub text: String,
    /// Where the citation is, such as “Line 12”.
    pub location: String,
    pub line: HomeLineChange,
}

/// One citation as the document writes it, where it is, and the references
/// it names that the library has.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomeCitation {
    pub text: String,
    /// Such as “Paragraph 12” or “Line 40”.
    pub place: String,
    pub items: Vec<ItemRef>,
    /// Saved revision details for this citation in the explicitly selected set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revisions: Vec<String>,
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
    CompareReply {
        path: String,
        extensions: Vec<String>,
    },
    CopyReply {
        text: String,
        message: String,
    },
    CheckLibrary {},
    /// Choose one file for ReadMerge.
    Merge {
        extensions: Vec<String>,
    },
    OpenDocument {
        path: String,
    },
    Reveal {
        path: String,
    },
    OpenLink {
        url: String,
    },
    /// Ask for a new file, then send `HomeWork::SaveRevision`.
    SaveRevision {
        offer: HomeOffer,
        file: HomeSave,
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
    Preview { changes: ChangeSet, apply: HomeChange },
    /// Send `undo` to take it back while the file is as the change left it.
    Applied {
        changes: ChangeSet,
        undo: Option<HomeChange>,
    },
    Undone {
        /// What stays all the same, such as the PDFs it saved.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    /// Nothing was written, and why.
    Refused { message: String },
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
    Duplicate,
    /// A newer work that shares references with the document. Nothing is wrong with it.
    NewWork,
}

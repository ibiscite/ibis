//! The method registry shared by typed engine calls and headless front ends.
use crate::IndexProgress;
use crate::health::Checked;
use crate::online::{self, *};
use crate::outputs::OutputsResult;
use crate::preview::contract::*;
use crate::request::*;
use crate::service::preflight::{self, ImportPreflightRequest};
use crate::service::reading::{IndexReceipt, index_answer, index_status_answer};
use crate::service::verification::{self, Verification, VerifyRequest};
use crate::service::{
    Cancellation, CheckRequest, CheckResult, CluesRequest, CluesResult, DispatchResult, Engine, EntryResult,
    ExportBibRequest, ExportBibResult, FieldsRequest, FieldsResult, FindInResult, FormatRequest, FormatResult,
    HighlightsResult, LibrariesResult, OutlineResult, PageImageResult, ProjectResult, QuoteResult, ReadResult,
    ReferenceSetRequest, ReferenceSetResult, Reply, SearchResult, ShareResult, StylesResult, ZoteroLinkResult, answers,
    parameters,
};
use ibis_core::contract::diagnostics::{DiagnosticsReport, DiagnosticsRequest};
use ibis_core::contract::home::*;
use ibis_core::contract::picker::*;
use ibis_core::contract::settings::*;
use ibis_core::contract::system_actions::*;
use ibis_core::contract::{CitationRequest, CitationResult, EngineError, ErrorCode, FormDetails, SnapshotObject};
use ibis_sources::SourceCapability;
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

impl Method {
    pub fn parse(name: &str) -> Result<Self, ErrorCode> {
        Self::ALL
            .into_iter()
            .find(|method| method.as_str() == name)
            .ok_or(ErrorCode::Usage)
    }
    /// The method's catalogue line.
    pub fn docs(self) -> &'static str {
        self.row().docs
    }
    pub fn needs(self) -> Needs {
        self.row().needs
    }
    pub fn network(self) -> Network {
        self.row().network
    }
    pub fn params_schema(self) -> Value {
        (self.row().params)()
    }
    pub fn result_schema(self) -> Value {
        (self.row().result)()
    }
    pub fn palette(self) -> &'static [Selection] {
        self.row().palette
    }
    fn has(self, fact: Fact) -> bool {
        self.row().facts.contains(&fact)
    }
    /// Whether a front end that reads the app's settings opens the app's libraries by default.
    pub fn reads_app(self) -> bool {
        self.has(Fact::ReadsApp)
    }
    /// Whether the method reads attachment text, so the front end opens the text index.
    pub fn reads_attachment_text(self) -> bool {
        self.has(Fact::AttachmentText)
    }
    /// Whether asking the daemon twice is safe: a read, or a write of the same bytes.
    pub fn repeatable(self) -> bool {
        self.has(Fact::Repeatable)
    }
    /// Whether the Word pane may call it: nothing that writes files or settings.
    pub fn word_pane(self) -> bool {
        self.has(Fact::WordPane)
    }
}

/// What an open library must offer for a method to have anything to work on.
/// This is what the library can do, never whether the person allowed it:
/// a front end adds that (decision 0055) before it offers the method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Needs {
    /// Works with no library open.
    Nothing,
    /// Bibliographic records.
    Records,
    /// Attachments whose text can be read.
    AttachmentText,
    /// Each record's original entry as its file wrote it.
    OriginalEntries,
    /// Whatever the method it calls needs.
    AsCalled,
}
impl Needs {
    /// The capability a library declares for this, if there is one to check.
    pub fn capability(self) -> Option<SourceCapability> {
        match self {
            Self::Records => Some(SourceCapability::BibliographicRecords),
            Self::AttachmentText => Some(SourceCapability::AttachmentText),
            Self::OriginalEntries => Some(SourceCapability::OriginalEntries),
            Self::Nothing | Self::AsCalled => None,
        }
    }
}

/// Whether answering a method may reach the network, and where (decision 0008).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Network {
    /// Never.
    Offline,
    /// Only on explicit request, while Online actions is enabled.
    OptIn,
    /// As the method it calls does.
    AsCalled,
}

/// One fact about a method that front ends read instead of keeping a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fact {
    /// Opens the app's libraries by default when run from a command line that follows the app's settings.
    ReadsApp,
    /// Reads attachment text, so the front end opens the text index.
    AttachmentText,
    /// Safe to send again after a lost reply.
    Repeatable,
    /// The Word pane may call it.
    WordPane,
}

/// A selection ⌘K can offer a method for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Selection {
    /// One reference.
    Query,
    Reference,
    /// Several references.
    References,
    /// One attachment of a reference.
    Attachment,
}

/// One public method, declared once in the `rows!` table (decision 0057): its wire
/// name, typed parameters and result, one catalogue line, and the engine
/// function that answers it. Routing and schemas are derived from the row;
/// the handler stays hand-written.
pub trait Row {
    const METHOD: Method;
    /// The wire name.
    const NAME: &'static str;
    /// One catalogue line.
    const DOCS: &'static str;
    /// What an open library must offer for this method to have anything to work on.
    const NEEDS: Needs;
    /// Whether answering may reach the network, and where.
    const NETWORK: Network;
    /// The selections ⌘K offers this method for; empty when it is not a ⌘K verb.
    const PALETTE: &'static [Selection];
    /// What else the front ends need to know about this method.
    const FACTS: &'static [Fact];
    type Params: DeserializeOwned + JsonSchema;
    type Result: Serialize + JsonSchema;
    fn answer(
        engine: &Engine,
        params: Self::Params,
        cancel: &Cancellation,
    ) -> Result<DispatchResult<Self::Result>, EngineError>;
    /// The result as native callers hold it beside other methods' results.
    fn reply(result: Self::Result) -> Reply;
    /// The parameters a request means when it leaves them out.
    fn omitted() -> Value {
        Value::Object(serde_json::Map::new())
    }
}

/// What dispatch and the schemas read from a row, without its types.
#[derive(Clone, Copy)]
pub(crate) struct Entry {
    pub docs: &'static str,
    pub needs: Needs,
    pub network: Network,
    pub palette: &'static [Selection],
    pub facts: &'static [Fact],
    pub params: fn() -> Value,
    pub result: fn() -> Value,
    pub route: fn(&Engine, &Value, &Cancellation) -> Result<DispatchResult<Reply>, EngineError>,
}
impl Entry {
    const fn of<M: Row>() -> Self {
        Self {
            docs: M::DOCS,
            needs: M::NEEDS,
            network: M::NETWORK,
            palette: M::PALETTE,
            facts: M::FACTS,
            params: || schema_for!(M::Params).into(),
            result: || schema_for!(M::Result).into(),
            route: |engine, params, cancel| {
                let params = if params.is_null() { &M::omitted() } else { params };
                Ok(engine.call::<M>(parameters(params)?, cancel)?.map_data(M::reply))
            },
        }
    }
}

/// Each public row: docs, then `Type "wire-name": Params => Result { … }` with
/// its handler, how its result sits in `Reply`, what it needs, whether it goes
/// online, its ⌘K selections and, where leaving the parameters out means
/// something other than `{}`, `omitted`. `Method` keeps the rows' order,
/// which the schemas follow.
///
/// Each shell row: docs, then `Type "wire-name": Params => Result` and its
/// [`Turn`]. Shell rows answer only a handshaken native shell's connection;
/// they are never CLI commands or public methods.
macro_rules! rows {
    (
        public {$(
            $(#[doc = $doc:literal])+
            $variant:ident $name:literal: $params:ty => $result:ty {
                deadline: $public_deadline:ident,
                answer: $handler:path,
                reply: $reply:expr,
                needs: $needs:ident,
                network: $network:ident,
                palette: [$($palette:ident),*],
                facts: [$($fact:ident),*],
                $(omitted: $omitted:tt,)?
            }
        )*}
        shell {$(
            $(#[doc = $shell_doc:literal])+
            $shell:ident $shell_name:literal: $shell_params:ty => $shell_result:ty { turn: $turn:ident, deadline: $deadline:ident }
        )*}
    ) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        pub enum Method {
            $(#[serde(rename = $name)] $variant,)*
        }
        impl Method {
            pub const ALL: [Self; [$($name),*].len()] = [$(Self::$variant),*];
            /// Function items have distinct types, even for identical signatures.
            /// Check their identities before generation, including re-exported aliases.
            pub fn handler_id(self) -> std::any::TypeId {
                match self {
                    $(Self::$variant => std::any::Any::type_id(&$handler),)*
                }
            }
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }
            pub const fn deadline(self) -> Deadline {
                match self {
                    $(Self::$variant => Deadline::$public_deadline,)*
                }
            }
            pub(crate) const fn row(self) -> Entry {
                match self {
                    $(Self::$variant => Entry::of::<methods::$variant>(),)*
                }
            }
        }
        /// One type per method, for typed calls: `engine.call::<methods::Styles>(…)`.
        pub mod methods {
            use super::*;
            $(
                $(#[doc = $doc])+
                pub struct $variant;
                impl Row for $variant {
                    const METHOD: Method = Method::$variant;
                    const NAME: &'static str = $name;
                    const DOCS: &'static str = concat!($($doc),+);
                    const NEEDS: Needs = Needs::$needs;
                    const NETWORK: Network = Network::$network;
                    const PALETTE: &'static [Selection] = &[$(Selection::$palette),*];
                    const FACTS: &'static [Fact] = &[$(Fact::$fact),*];
                    type Params = $params;
                    type Result = $result;
                    fn answer(
                        engine: &Engine,
                        params: Self::Params,
                        cancel: &Cancellation,
                    ) -> Result<DispatchResult<Self::Result>, EngineError> {
                        $handler(engine, params, cancel)
                    }
                    fn reply(result: Self::Result) -> Reply {
                        ($reply)(result)
                    }
                    $(fn omitted() -> Value {
                        serde_json::json!($omitted)
                    })?
                }
            )*
        }

        /// A method only a handshaken native shell may call.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum ShellMethod {
            $($shell,)*
        }
        impl ShellMethod {
            pub const ALL: [Self; [$($shell_name),*].len()] = [$(Self::$shell),*];
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$shell => $shell_name,)*
                }
            }
            pub fn parse(name: &str) -> Option<Self> {
                Self::ALL.into_iter().find(|method| method.as_str() == name)
            }
            /// The method's catalogue line.
            pub fn docs(self) -> &'static str {
                match self {
                    $(Self::$shell => concat!($($shell_doc),+),)*
                }
            }
            pub const fn deadline(self) -> Deadline {
                match self {
                    $(Self::$shell => Deadline::$deadline,)*
                }
            }
            pub const fn turn(self) -> Turn {
                match self {
                    $(Self::$shell => Turn::$turn,)*
                }
            }
            /// Each method's wire name, turn, catalogue line and its request, reply and
            /// refusal schemas, for the shells' generated bindings.
            pub fn schemas() -> Value {
                Value::Array(vec![$(serde_json::json!({
                    "method": $shell_name,
                    "turn": Turn::$turn,
                    "deadline": Deadline::$deadline,
                    "deadline_ms": Deadline::$deadline.millis(),
                    "ack": (Turn::$turn == Turn::Held).then(|| schema_for!(DeliveryAck)),
                    "docs": concat!($($shell_doc),+).trim(),
                    "params": schema_for!(<shell_methods::$shell as ShellRow>::Params),
                    "result": schema_for!(<shell_methods::$shell as ShellRow>::Result),
                    "error": schema_for!(ShellError),
                })),*])
            }
        }
        /// One type per shell method, for typed dispatch and decoding.
        pub mod shell_methods {
            use super::*;
            $(
                $(#[doc = $shell_doc])+
                pub struct $shell;
                impl ShellRow for $shell {
                    const METHOD: ShellMethod = ShellMethod::$shell;
                    type Params = $shell_params;
                    type Result = $shell_result;
                }
            )*
        }
    };
}

rows! {
    public {
        /// The libraries Ibis has open and their health; also opens one, reads them again or asks Zotero about its own.
        Libraries "libraries": LibrariesRequest => Checked<LibrariesResult> {
            deadline: Startup,
            answer: answers::libraries,
            reply: Reply::Libraries,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [ReadsApp],
            omitted: {"action": "list"},
        }
        /// References that match some words, best first, across the open libraries.
        Search "search": SearchRequest => SearchResult {
            deadline: Read,
            answer: answers::search,
            reply: |result| Reply::Search(Box::new(result)),
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp, Repeatable],
        }
        /// One reference, by id or citation key, with what its library holds for it.
        Show "show": ShowRequest => Checked<SnapshotObject> {
            deadline: Read,
            answer: answers::show,
            reply: |result| Reply::Show(Box::new(result)),
            needs: Records,
            network: Offline,
            palette: [Reference],
            facts: [ReadsApp, Repeatable],
        }
        /// A link to show a reference or open its PDF in Zotero.
        ZoteroLink "zotero-link": ZoteroLinkRequest => Checked<ZoteroLinkResult> {
            deadline: Read,
            answer: answers::zotero_link,
            reply: Reply::ZoteroLink,
            needs: Records,
            network: Offline,
            palette: [],
            facts: [Repeatable],
        }
        /// A citation or bibliography of references from the open libraries, in a style or a key format.
        Cite "cite": CitationRequest => Checked<CitationResult> {
            deadline: Read,
            answer: answers::cite,
            reply: |result| Reply::Citation(Box::new(result)),
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp, Repeatable],
        }
        /// Look up or import one reference from an identifier, software package, web URL, legal citation, text, or a local PDF.
        Lookup "lookup": LookupRequest => LookupResult {
            deadline: Read,
            answer: online::lookup,
            reply: Reply::Lookup,
            needs: Nothing,
            network: OptIn,
            palette: [Query],
            facts: [WordPane],
        }
        /// Preview a reference for BibTeX or Zotero, and save it after confirmation.
        AddLookup "add": AddRequest => Added {
            deadline: Change,
            answer: online::add,
            reply: Reply::Added,
            needs: Nothing,
            network: OptIn,
            palette: [],
            facts: [],
        }
        /// Undo an unchanged addition to BibTeX or Zotero.
        UndoLookup "undo": UndoRequest => Undone {
            deadline: Change,
            answer: online::undo,
            reply: Reply::Undone,
            needs: Nothing,
            network: OptIn,
            palette: [],
            facts: [],
        }
        /// Check a DOI, library or manuscript for updates listed by Crossref.
        RetractionCheck "retraction-check": CheckOnlineRequest => RetractionResult {
            deadline: Read,
            answer: online::retraction,
            reply: Reply::Retractions,
            needs: Nothing,
            network: OptIn,
            palette: [Query, Reference],
            facts: [],
        }
        /// Check links for availability and follow public web redirects.
        DeadLinkCheck "dead-link-check": CheckOnlineRequest => LinkResult {
            deadline: Read,
            answer: online::dead_link,
            reply: Reply::Links,
            needs: Nothing,
            network: OptIn,
            palette: [Query, Reference],
            facts: [],
        }
        /// Find a Wayback snapshot, or explicitly ask Wayback to save the link.
        ArchiveLink "archive-link": ArchiveRequest => ArchiveResult {
            deadline: Change,
            answer: online::archive,
            reply: Reply::Archive,
            needs: Nothing,
            network: OptIn,
            palette: [Query, Reference],
            facts: [],
        }
        /// Where Unpaywall finds a free copy of a DOI, library or manuscript's works.
        OpenAccess "open-access": CheckOnlineRequest => OpenAccessResult {
            deadline: Read,
            answer: online::open_access,
            reply: Reply::OpenAccess,
            needs: Nothing,
            network: OptIn,
            palette: [Query, Reference],
            facts: [],
        }
        /// Check every DOI and ISBN of a library or .bib file and suggest fixes, without writing them.
        CheckIdentifiers "check-identifiers": CheckOnlineRequest => Suggestions {
            deadline: Read,
            answer: online::identifiers,
            reply: Reply::Changes,
            needs: Nothing,
            network: OptIn,
            palette: [],
            facts: [],
        }
        /// Suggest fuller author names from ORCID for a library or .bib file, without writing them.
        SuggestNames "suggest-names": CheckOnlineRequest => Suggestions {
            deadline: Read,
            answer: online::names,
            reply: Reply::Changes,
            needs: Nothing,
            network: OptIn,
            palette: [],
            facts: [],
        }
        /// A citation or export of CSL-JSON records sent with the request, without a library.
        Records "records": RecordsRequest => Checked<CitationResult> {
            deadline: Read,
            answer: answers::records,
            reply: |result| Reply::Citation(Box::new(result)),
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [Repeatable, WordPane],
        }
        /// Check keys, append missing references or undo an append in one project's own `.bib`.
        Project "project": ProjectRequest => Checked<ProjectResult> {
            deadline: Change,
            answer: answers::project,
            reply: Reply::Project,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [],
        }
        /// Check a `.bib` file, or fix, replace, merge, add to or extract it with every change shown first and one exact undo.
        Bib "bib": BibRequest => crate::write::bibtools::BibResult {
            deadline: Change,
            answer: answers::bib,
            reply: |result| Reply::Bib(Box::new(result)),
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [],
        }
        /// A brief's table of authorities: its cases, statutes, rules and other authorities, with the lines that cite them.
        Authorities "authorities": crate::authorities::AuthoritiesRequest => crate::authorities::Authorities {
            deadline: Read,
            answer: crate::authorities::answer,
            reply: Reply::Authorities,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [],
        }
        /// The clinical trial registration numbers a manuscript gives, each checked against its registry's number format.
        Trials "trials": crate::trials::TrialsRequest => crate::trials::Trials {
            deadline: Read,
            answer: crate::trials::answer,
            reply: Reply::Trials,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [],
        }
        /// A manuscript's citations checked against the open libraries, a reference set and, when asked, the quoted sources.
        Check "check": CheckRequest => Checked<CheckResult> {
            deadline: Read,
            answer: answers::check,
            reply: Reply::Check,
            needs: Records,
            network: Offline,
            palette: [],
            facts: [],
        }
        /// Verify citations or a reference list, against the library and, when asked, online services.
        Verify "verify": VerifyRequest => Checked<Verification> {
            deadline: Read,
            answer: verification::answer,
            reply: Reply::Verify,
            needs: Records,
            network: OptIn,
            palette: [],
            facts: [ReadsApp],
        }
        /// Preview which entries a BibTeX, RIS or EndNote XML file can supply.
        ImportPreflight "import-preview": ImportPreflightRequest => preflight::ImportPreflight {
            deadline: Read,
            answer: preflight::answer,
            reply: Reply::ImportPreflight,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [],
        }
        /// Write a static Word or OpenDocument copy with its citations and bibliography formatted in a CSL style.
        Format "format": FormatRequest => FormatResult {
            deadline: Read,
            answer: answers::format,
            reply: Reply::Format,
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp],
        }
        /// Save references and mint missing keys in a project's CSL-JSON reference set, or forget a former key.
        ReferenceSet "reference-set": ReferenceSetRequest => ReferenceSetResult {
            deadline: Read,
            answer: answers::reference_set,
            reply: Reply::ReferenceSet,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [],
        }
        /// One reference's original BibTeX entry, with what it needs to stand alone.
        Entry "entry": EntryRequest => Checked<EntryResult> {
            deadline: Read,
            answer: answers::entry,
            reply: Reply::Entry,
            needs: OriginalEntries,
            network: Offline,
            palette: [Reference],
            facts: [ReadsApp, Repeatable],
        }
        /// A reference's attachments: what each is and whether its text can be read.
        Outline "attachments": OutlineRequest => Checked<OutlineResult> {
            deadline: Read,
            answer: answers::outline,
            reply: Reply::Outline,
            needs: Records,
            network: Offline,
            palette: [Reference],
            facts: [ReadsApp, Repeatable, AttachmentText, WordPane],
        }
        /// The text of an attachment `attachments` listed, a few pages at a time.
        Read "read": ReadRequest => Checked<ReadResult> {
            deadline: Read,
            answer: answers::read,
            reply: Reply::Read,
            needs: AttachmentText,
            network: Offline,
            palette: [Attachment],
            facts: [ReadsApp, Repeatable, AttachmentText, WordPane],
        }
        /// Short passages of an attachment that hold some words, with their pages.
        FindIn "find": FindInRequest => Checked<FindInResult> {
            deadline: Read,
            answer: answers::find_in,
            reply: Reply::FindIn,
            needs: AttachmentText,
            network: Offline,
            palette: [Attachment],
            facts: [ReadsApp, Repeatable, AttachmentText, WordPane],
        }
        /// Queue the local PDFs of a reference for background text indexing.
        IndexPdfs "index": OutlineRequest => IndexReceipt {
            deadline: Change,
            answer: index_answer,
            reply: Reply::PdfIndex,
            needs: AttachmentText,
            network: Offline,
            palette: [],
            facts: [ReadsApp, AttachmentText],
        }
        /// Get progress of the PDF text index on this computer.
        IndexStatus "index-status": OutputsRequest => IndexProgress {
            deadline: Read,
            answer: index_status_answer,
            reply: Reply::IndexStatus,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [],
        }
        /// Words from a PDF, their page, and text ready to paste with a citation when the printed page is known.
        Quote "quote": QuoteRequest => Checked<QuoteResult> {
            deadline: Read,
            answer: answers::quote,
            reply: Reply::Quote,
            needs: AttachmentText,
            network: Offline,
            palette: [Attachment],
            facts: [ReadsApp, Repeatable, AttachmentText, WordPane],
        }
        /// The person's highlights, underlines and notes on a Zotero reference's attachments, each with its page and a citation ready to paste.
        Highlights "highlights": HighlightsRequest => Checked<HighlightsResult> {
            deadline: Read,
            answer: answers::highlights,
            reply: Reply::Highlights,
            needs: AttachmentText,
            network: Offline,
            palette: [Reference],
            facts: [ReadsApp, Repeatable, AttachmentText, WordPane],
        }
        /// One page of a PDF attachment `attachments` listed, drawn as a PNG in base64.
        PageImage "page-image": PageImageRequest => Checked<PageImageResult> {
            deadline: Read,
            answer: answers::page_image,
            reply: Reply::PageImage,
            needs: AttachmentText,
            network: Offline,
            palette: [],
            facts: [ReadsApp, AttachmentText, WordPane],
        }
        /// A pack of references to hand to someone: a reading list, a `.bib` and, when asked, their PDFs.
        Share "pack": ShareRequest => Checked<ShareResult> {
            deadline: Change,
            answer: answers::share,
            reply: |result| Reply::Share(Box::new(result)),
            needs: Records,
            network: Offline,
            palette: [Reference, References],
            facts: [ReadsApp],
        }
        /// One `.bib` kept in step with chosen references, for Overleaf's Git or Dropbox sync: sorted by key, the same bytes every run, replaced atomically only when it changes.
        ExportBib "export-bib": ExportBibRequest => Checked<ExportBibResult> {
            deadline: Change,
            answer: answers::export_bib,
            reply: Reply::ExportBib,
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp, Repeatable],
        }
        /// A Word or LibreOffice document's citation fields, in Zotero's format: what to write in each to insert, change or refresh its citations and bibliography.
        Fields "fields": FieldsRequest => FieldsResult {
            deadline: Change,
            answer: answers::fields,
            reply: Reply::Fields,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [WordPane],
        }
        /// Ranked local references for typed document clues, with each reference's locator.
        Clues "clues": CluesRequest => CluesResult {
            deadline: Read,
            answer: answers::clues,
            reply: Reply::Clues,
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp, Repeatable, WordPane],
        }
        /// A page of the CSL styles Ibis carries: the curated ones first, then the rest by id.
        Styles "styles": StylesRequest => StylesResult {
            deadline: Read,
            answer: answers::styles,
            reply: Reply::Styles,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [Repeatable, WordPane],
        }
        /// The citation formats and record exports, with what each can do.
        Outputs "outputs": OutputsRequest => OutputsResult {
            deadline: Read,
            answer: answers::outputs,
            reply: Reply::Outputs,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [Repeatable],
        }
        /// The parameter and result schemas of one method, or of every one.
        Schema "schema": SchemaRequest => Vec<answers::MethodSchema> {
            deadline: Read,
            answer: answers::schema,
            reply: Reply::Schema,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [Repeatable],
        }
        /// Any other method by name, with its parameters.
        Call "call": CallRequest => Reply {
            deadline: Change,
            answer: answers::call,
            reply: std::convert::identity,
            needs: AsCalled,
            network: AsCalled,
            palette: [],
            facts: [],
        }
    }
    shell {
        /// The shell's interface language, sent first on each new connection.
        Hello "picker/hello": PickerHelloRequest => PickerHelloResult { turn: Read, deadline: Startup }
        /// The paste policy for an app, read before the system captures it.
        CapturePolicy "picker/capture-policy": PickerCapturePolicyRequest => PasteChoice { turn: Read, deadline: Read }
        /// Open the picker for a destination, or open it again after a reconnect.
        Open "library/open": PickerOpenRequest => PickerOpenResult { turn: Read, deadline: Startup }
        /// Wait on a separate connection for an editor to open or leave the picker.
        EditorWait "picker/editor-wait": PickerEditorWaitRequest => PickerEditorWaitResult { turn: Read, deadline: Watch }
        /// Wait for the setup library list to change.
        LibraryWatch "library/watch": WatchRequest => LibraryWatchResult { turn: Read, deadline: Watch }
        /// Open the practice, apart from any library.
        PracticeOpen "picker/practice-open": PickerPracticeOpenRequest => PickerPracticeResult { turn: Read, deadline: Read }
        /// The practice's typing, moves and completion.
        Practice "picker/practice": PickerPracticeRequest => PickerPracticeResult { turn: Change, deadline: Change }
        /// One intent to the picker session.
        Act "picker/act": PickerIntent => PickerState { turn: Change, deadline: Change }
        /// The session again, with the format scope its destination has now.
        Format "picker/format": PickerFormatRequest => PickerState { turn: Read, deadline: Read }
        /// Filter the picker catalogue for the current destination.
        FormatMenu "picker/format-menu": PickerFormatMenuRequest => PickerFormatMenu { turn: Read, deadline: Read }
        /// Display the current citation in a format being considered.
        FormatPreview "picker/format-preview": PickerFormatPreviewRequest => PickerFormatPreviewResult { turn: Read, deadline: Read }
        /// Explain and compare the current format and a useful alternative.
        WhyFormat "picker/why-format": PickerWhyFormatRequest => PickerWhyFormat { turn: Read, deadline: Read }
        /// Render one visible reference independently of the citation to deliver.
        Peek "picker/peek": PickerPeekRequest => PickerPeek { turn: Read, deadline: Read }
        /// Read the native drag representations for a row or the whole citation on this revision.
        Drag "picker/drag": PickerDragRequest => PickerDragResult { turn: Read, deadline: Read }
        /// Open a PDF preview, optionally at a printed page.
        PreviewOpen "preview/open": PreviewOpenRequest => PreviewReply { turn: Change, deadline: Read }
        /// Read one physical page’s dimensions and printed label.
        PreviewPage "preview/page": PreviewPageRequest => PreviewReply { turn: Change, deadline: Read }
        /// Read the document contents.
        PreviewOutline "preview/outline": PreviewDocRequest => PreviewReply { turn: Change, deadline: Read }
        /// Request a pixel tile and lease its cache entry.
        PreviewTile "preview/tile": PreviewTileRequest => PreviewReply { turn: Change, deadline: Read }
        /// Release a tile after the shell decodes it.
        PreviewRelease "preview/release": PreviewReleaseRequest => PreviewReply { turn: Change, deadline: Read }
        /// Read selectable text and its geometry.
        PreviewText "preview/text": PreviewPageRequest => PreviewReply { turn: Change, deadline: Read }
        /// Find matches in the next batch of pages.
        PreviewFind "preview/find": PreviewFindRequest => PreviewReply { turn: Change, deadline: Read }
        /// Select text or a region between two page points.
        PreviewSelect "preview/select": PreviewSelectRequest => PreviewReply { turn: Change, deadline: Read }
        /// Cite, copy or open the current page or selection.
        PreviewAct "preview/act": PreviewActRequest => PreviewReply { turn: Change, deadline: Read }
        /// Remember the current place or confirm a printed label.
        PreviewPlace "preview/place": PreviewPlaceRequest => PreviewReply { turn: Change, deadline: Read }
        /// Close a preview and cancel its work.
        PreviewClose "preview/close": PreviewDocRequest => PreviewReply { turn: Change, deadline: Read }
        /// Take the result of a pending preview job.
        PreviewPoll "preview/poll": PreviewJobRequest => PreviewReply { turn: Change, deadline: Read }
        /// Cancel a pending preview job.
        PreviewCancel "preview/cancel": PreviewJobRequest => PreviewReply { turn: Change, deadline: Read }
        /// Read the preview shortcuts for this desktop.
        PreviewKeys "preview/keys": PreviewCatalogueRequest => PreviewReply { turn: Change, deadline: Read }
        /// Read the preview’s catalogue words.
        PreviewWords "preview/words": PreviewCatalogueRequest => PreviewReply { turn: Change, deadline: Read }
        /// Remember the page read in a previewed PDF and learn its printed page numbers.
        PdfPlace "picker/pdf-place": PickerPdfPlaceRequest => PickerPdfPlace { turn: Change, deadline: Change }
        /// Remember or forget the format for the captured destination.
        ChangeFormat "picker/change-format": PickerChangeFormatRequest => PickerState { turn: Change, deadline: Change }
        /// The citation forms of one reference in a preview.
        Forms "picker/forms": PickerFormsRequest => FormDetails { turn: Read, deadline: Read }
        /// Copy or paste the previewed citation; held open until the shell's native write ends.
        Deliver "picker/deliver": PickerDeliverRequest => PickerDeliverResult { turn: Held, deadline: Delivery }
        /// The receipt for the native effect, in the picker's words.
        DeliveryReceipt "picker/delivery-receipt": PickerDeliveryReceiptRequest => ibis_core::contract::picker::DeliveryReceipt { turn: Change, deadline: HeldWrite }
        /// Check, tidy, merge, add to or extract a .bib file: each write is previewed as one change set, applied when confirmed and undone exactly.
        Bib "bib/run": crate::request::BibRequest => crate::write::bibtools::BibResult { turn: Change, deadline: Change }
        /// Undo the latest unchanged append to a saved project's bibliography.
        ProjectUndo "picker/project-undo": ProjectUndoRequest => ProjectUndoResult { turn: Change, deadline: Change }
        /// The settings, or the libraries Ibis can find.
        SettingsRead "settings/read": SettingsReadRequest => SettingsResult { turn: Read, deadline: Read }
        /// Wait for new settings.
        SettingsWatch "settings/watch": WatchRequest => SettingsWatchResult { turn: Read, deadline: Watch }
        /// Change one setting or the library.
        SettingsChange "settings/change": SettingsChangeRequest => SettingsResult { turn: Change, deadline: Change }
        /// Observe local AI app connections and prepare manual setup.
        SettingsAi "settings/ai": SettingsAiRequest => SettingsAiResult { turn: Read, deadline: Read }
        /// Change one AI app connection against the revision shown.
        SettingsAiChange "settings/ai-change": SettingsAiChangeRequest => SettingsAiResult { turn: Change, deadline: Change }
        /// References, formatted citations and metadata for desktop system actions.
        SystemAction "system/action": SystemActionRequest => SystemActionResult { turn: Read, deadline: Read }
        /// Wait for the first page of AI additions to change.
        AiAdditionsWatch "system/ai-additions-watch": WatchRequest => AiAdditionsWatchResult { turn: Read, deadline: Watch }
        /// Apply a reference action the person chose in the desktop shell.
        SystemReferenceChange "system/reference-change": ibis_core::contract::system_actions::SystemReferenceChange => SystemReferenceChanged { turn: Change, deadline: Change }
        /// Grant or revoke local system indexing of a saved library.
        SpotlightChange "system/spotlight-change": SpotlightChangeRequest => SpotlightChangeResult { turn: Change, deadline: Change }
        /// Read or change a writing integration and return its localized controls.
        Integration "system/integration": IntegrationRequest => IntegrationResult { turn: Change, deadline: Install }
        /// Uninstall or repair what Ibis added to other apps: the plan, then that plan carried out.
        Maintenance "system/maintenance": MaintenanceRequest => MaintenanceResult { turn: Change, deadline: Install }
        /// Settings rows matching typed words, ranked the same on every system.
        SettingsSearch "settings/search": crate::settings::declaration::SearchRequest => crate::settings::declaration::SearchResult { turn: Read, deadline: Read }
        /// Draw one Settings detail using the actions and words owned by the engine.
        SettingsDetail "settings/detail": SettingsDetailRequest => crate::settings::detail::SettingsDetailResult { turn: Read, deadline: Read }
        /// The settings file, made if missing, and a note when Ibis cannot use it.
        SettingsFile "settings/file": SettingsFileRequest => ibis_core::contract::settings::SettingsFile { turn: Read, deadline: Read }
        /// Windows and Linux updates: check, download and put a newer build in place.
        Updates "app/updates": ibis_core::contract::settings::UpdatesRequest => ibis_core::contract::settings::UpdatesResult { turn: Change, deadline: Install }
        /// Format, locale and local Zotero profile choices for Settings.
        SettingsCatalogue "settings/catalogue": SettingsCatalogueRequest => SettingsCatalogueResult { turn: Read, deadline: Read }
        /// The bundled project licence and individual third-party licences.
        SettingsLicences "settings/licences": SettingsLicencesRequest => SettingsLicencesResult { turn: Read, deadline: Read }
        /// Import portable settings from a file chosen by the person.
        SettingsImport "settings/import": SettingsBackupRequest => SettingsBackupResult { turn: Change, deadline: Change }
        /// Export portable settings to a file chosen by the person.
        SettingsExport "settings/export": SettingsBackupRequest => SettingsBackupResult { turn: Change, deadline: Change }
        /// Cite a public DOI from Welcome using the person's online setting.
        WelcomeLookup "welcome/lookup": WelcomeLookupRequest => WelcomeLookupResult { turn: Read, deadline: Read }
        /// The diagnostics report, with the shell's own facts.
        Diagnostics "diagnostics/report": DiagnosticsRequest => DiagnosticsReport { turn: Read, deadline: Read }
        /// The public page for reporting a problem or suggesting an idea, filled with the version and system.
        Feedback "app/feedback": ibis_core::contract::diagnostics::FeedbackRequest => ibis_core::contract::diagnostics::FeedbackLink { turn: Read, deadline: Read }
        /// The window's sections, supported files and controls.
        HomeModel "home/model": HomeReadRequest => ibis_core::contract::home::HomeModel { turn: Read, deadline: Read }
        /// The Library page the window starts on with no document.
        HomeOverview "home/overview": ibis_core::contract::home::HomeOverviewRequest => ibis_core::contract::home::HomeLibraryOverview { turn: Read, deadline: Read }
        /// The number of proposals waiting for approval.
        /// Start a window job on this connection.
        HomeStart "home/start": HomeStartRequest => HomeJobState { turn: Change, deadline: Change }
        /// Read progress or the final result on the connection that started a job.
        HomePoll "home/poll": HomeJobRequest => HomeJobState { turn: Change, deadline: Change }
        /// Stop the running job at its next cancellation point.
        HomeCancel "home/cancel": HomeJobRequest => HomeJobState { turn: Change, deadline: Change }
    }
}

/// A single elapsed-time budget for the request and its reply. A held
/// delivery has a second budget from Held through the receipt reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Deadline {
    Startup,
    Read,
    Change,
    Delivery,
    HeldWrite,
    Watch,
    Install,
}

impl Deadline {
    pub const fn millis(self) -> u64 {
        match self {
            // A successor can arrive just before a grant, then wait for Word.
            Self::Startup => Self::Delivery.millis() + Self::HeldWrite.millis() + 8_000,
            Self::Read => 10_000,
            Self::Change => 20_000,
            Self::Delivery => ibis_core::destination::PASTE_DEADLINE_MS + 500,
            Self::HeldWrite => 30_000,
            Self::Watch => 30_000,
            Self::Install => 30 * 60_000,
        }
    }

    pub const fn duration(self) -> std::time::Duration {
        std::time::Duration::from_millis(self.millis())
    }
}

/// How a shell method's turn runs, and whether a shell may send it again
/// after a reconnect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Turn {
    /// Reads, or opens again: safe to send again after a reconnect.
    Read,
    /// Changes the session or settings: sent once, never again.
    Change,
    /// A delivery, held open from its grant until the shell acknowledges its
    /// native write; sent once, never again.
    Held,
}

/// Request and reply types for one shell method.
pub trait ShellRow {
    const METHOD: ShellMethod;
    type Params: DeserializeOwned + JsonSchema;
    type Result: DeserializeOwned + Serialize + JsonSchema;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_method_answers_to_its_name_and_has_a_catalogue_line() {
        for method in Method::ALL {
            assert_eq!(Method::parse(method.as_str()), Ok(method));
            assert_eq!(serde_json::to_value(method).unwrap(), method.as_str());
            assert!(
                !method.docs().trim().is_empty(),
                "{} needs a catalogue line",
                method.as_str()
            );
            let row = method.row();
            for (part, schema) in [("params", (row.params)()), ("result", (row.result)())] {
                let typed = ["type", "$ref", "anyOf", "oneOf", "allOf", "properties", "enum", "const"]
                    .iter()
                    .any(|keyword| schema.get(keyword).is_some());
                assert!(typed, "{} has an untyped {part} schema", method.as_str());
            }
        }
        assert_eq!(Method::parse("nothing"), Err(ErrorCode::Usage));
    }

    #[test]
    fn every_shell_method_answers_to_its_name_and_says_how_its_turn_runs() {
        let Value::Array(rows) = ShellMethod::schemas() else {
            panic!("the shell schemas are a list")
        };
        assert_eq!(rows.len(), ShellMethod::ALL.len());
        for (method, row) in ShellMethod::ALL.into_iter().zip(rows) {
            assert_eq!(ShellMethod::parse(method.as_str()), Some(method));
            assert_eq!(row["method"], method.as_str());
            assert_eq!(row["deadline"], serde_json::to_value(method.deadline()).unwrap());
            assert_eq!(row["deadline_ms"], method.deadline().millis());
            assert_eq!(row["turn"], serde_json::to_value(method.turn()).unwrap());
            assert!(
                !method.docs().trim().is_empty(),
                "{} needs a catalogue line",
                method.as_str()
            );
            // A shell method is never a public one.
            assert!(Method::parse(method.as_str()).is_err(), "{}", method.as_str());
        }
        // Only a delivery is held open for the shell's acknowledgement.
        let held: Vec<_> = ShellMethod::ALL
            .into_iter()
            .filter(|method| method.turn() == Turn::Held)
            .collect();
        assert_eq!(held, [ShellMethod::Deliver]);
    }

    #[test]
    fn the_facts_agree_with_what_a_method_needs() {
        for method in Method::ALL {
            // Whatever reads attachment text needs a library that offers it, or lists attachments.
            if method.needs() == Needs::AttachmentText {
                assert!(method.reads_attachment_text(), "{}", method.as_str());
            }
            // A write never repeats unless it writes the same bytes: only these rows may.
            assert!(
                !method.repeatable() || method.network() == Network::Offline,
                "{}",
                method.as_str()
            );
        }
        assert!(Method::Entry.reads_app() && Method::Clues.reads_app());
    }

    #[test]
    fn a_typed_row_names_its_method() {
        fn check<M: Row>() {
            assert_eq!(M::METHOD.as_str(), M::NAME);
            assert_eq!(M::METHOD.docs(), M::DOCS);
        }
        check::<methods::Libraries>();
        check::<methods::FindIn>();
        check::<methods::Quote>();
        check::<methods::Highlights>();
        check::<methods::Call>();
    }

    #[test]
    fn only_a_delegating_row_goes_online_as_called_and_verbs_act_on_records() {
        for method in Method::ALL {
            let delegates = method == Method::Call;
            assert_eq!(method.network() == Network::AsCalled, delegates, "{}", method.as_str());
            assert_eq!(method.needs() == Needs::AsCalled, delegates, "{}", method.as_str());
            // Every row that can go online is recorded in PRIVACY.md (decision 0008).
            use Method::*;
            assert_eq!(
                method.network() == Network::OptIn,
                matches!(
                    method,
                    Lookup
                        | AddLookup
                        | UndoLookup
                        | RetractionCheck
                        | DeadLinkCheck
                        | ArchiveLink
                        | OpenAccess
                        | CheckIdentifiers
                        | SuggestNames
                        | Verify
                ),
                "{}",
                method.as_str()
            );
            // A ⌘K verb acts on what is selected, so it needs a library's records or text.
            if !method.palette().is_empty() && !method.palette().contains(&Selection::Query) {
                assert!(method.needs().capability().is_some(), "{}", method.as_str());
            }
        }
    }
}

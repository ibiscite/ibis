//! The method registry shared by typed engine calls and headless front ends.
use crate::IndexProgress;
use crate::actions::{ActionSpec, AgentAccess, Route};
use crate::health::Checked;
use crate::online::{self, *};
use crate::outputs::OutputsResult;
use crate::preview::contract::*;
use crate::request::*;
use crate::resting::Resting;
use crate::service::preflight::{self, ImportPreflightRequest};
use crate::service::reading::{IndexReceipt, index_answer, index_status_answer};
use crate::service::verification::{self, Verification, VerifyRequest};
use crate::service::{
    Cancellation, CheckRequest, CheckResult, CluesRequest, CluesResult, DispatchResult, Engine, EntryResult,
    ExportBibRequest, ExportBibResult, FieldsRequest, FieldsResult, FindInResult, FormatRequest, FormatResult,
    HighlightsResult, LibrariesResult, OutlineResult, PageImageResult, PagesRequest, PagesResult, PlacementRequest,
    PlacementResult, ProjectResult, QuoteResult, ReadResult, ReadingWeekResult, ReferenceSetRequest,
    ReferenceSetResult, Reply, SearchResult, ShareResult, Shown, StylesResult, TypedRequest, TypedResult, UploadResult,
    ZoteroLinkResult, answers, parameters,
};
use ibis_core::contract::diagnostics::{DiagnosticsReport, DiagnosticsRequest};
use ibis_core::contract::events::{ChangeSnapshot, Subscribe};
use ibis_core::contract::home::*;
use ibis_core::contract::picker::*;
use ibis_core::contract::settings::*;
use ibis_core::contract::system_actions::*;
use ibis_core::contract::{CitationRequest, CitationResult, EngineError, ErrorCode, FormDetails};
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
    /// `call` returns the inner method's answer and uses its deadline.
    pub fn requested(self, params: &Value) -> Self {
        if self == Self::Call
            && let Some(name) = params["method"].as_str()
            && let Ok(method) = Self::parse(name)
        {
            return method;
        }
        self
    }
    /// Whether it can be called, or belongs to a part that rests.
    pub fn offered(self) -> bool {
        self.row().rests.is_none_or(crate::resting::offered)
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
/// a front end adds that before it offers the method.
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

/// Whether answering a method may reach the network, and where.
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

/// One public method, declared once in the `rows!` table: its wire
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
    /// The part it belongs to, if that rests until after the first release.
    const RESTS: Option<Resting> = None;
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
    pub rests: Option<Resting>,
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
            rests: M::RESTS,
            params: || schema_for!(M::Params).into(),
            result: || schema_for!(M::Result).into(),
            route: |engine, params, cancel| {
                let params = if params.is_null() { &M::omitted() } else { params };
                Ok(engine.call::<M>(parameters(params)?, cancel)?.map_data(M::reply))
            },
        }
    }
}

/// An `action` gives a product command its ID. The wire name is also its serialized ID. Protocol
/// operations (handshake, watches, acknowledgements, cancellation and generic
/// dispatch) have no action and cannot be invoked through an action ID.
///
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
                $(action: $action:ident, $(agent: $agent:ident,)?)?
                deadline: $public_deadline:ident,
                answer: $handler:path,
                reply: $reply:expr,
                needs: $needs:ident,
                network: $network:ident,
                palette: [$($palette:ident),*],
                facts: [$($fact:ident),*],
                $(omitted: $omitted:tt,)?
                $(rests: $rests:ident,)?
            }
        )*}
        shell {$(
            $(#[doc = $shell_doc:literal])+
            $shell:ident $shell_name:literal: $shell_params:ty => $shell_result:ty {
                $(action: $shell_action:ident,)?
                turn: $turn:ident, deadline: $deadline:ident
            }
        )*}
    ) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        pub enum ActionId {
            $($(#[serde(rename = $name)] $action,)?)*
            $($(#[serde(rename = $shell_name)] $shell_action,)?)*
        }
        impl ActionId {
            pub const ALL: &'static [Self] = &[
                $($(Self::$action,)?)*
                $($(Self::$shell_action,)?)*
            ];
            pub const fn spec(self) -> ActionSpec {
                match self {
                    $($(Self::$action => ActionSpec {
                        route: Route::Public(Method::$variant),
                        agent: rows!(@agent $($agent)?),
                    },)?)*
                    $($(Self::$shell_action => ActionSpec {
                        route: Route::Shell(ShellMethod::$shell),
                        agent: None,
                    },)?)*
                }
            }
        }

        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        pub enum Method {
            $(#[serde(rename = $name)] $variant,)*
        }
        impl Method {
            pub const ALL: [Self; [$($name),*].len()] = [$(Self::$variant),*];
            pub const fn action(self) -> Option<ActionId> {
                match self {
                    $($(Self::$variant => Some(ActionId::$action),)?)*
                    _ => None,
                }
            }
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
            /// Read exactly the result type declared by the requested method.
            pub fn decode_reply(self, data: Value) -> Result<Reply, EngineError> {
                match self {
                    $(Self::$variant => rows!(@decode $variant, data),)*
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
                    $(const RESTS: Option<Resting> = Some(Resting::$rests);)?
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
            pub const fn action(self) -> Option<ActionId> {
                match self {
                    $($(Self::$shell => Some(ActionId::$shell_action),)?)*
                    _ => None,
                }
            }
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
            /// Dispatch a captured wire turn through the same types as a live request.
            pub fn visit<V: ShellVisitor>(self, visitor: V) -> V::Output {
                match self {
                    $(Self::$shell => visitor.visit::<shell_methods::$shell>(),)*
                }
            }
            pub fn params_schema(self) -> Value {
                match self {
                    $(Self::$shell => schema_for!(<shell_methods::$shell as ShellRow>::Params).into(),)*
                }
            }
            pub fn result_schema(self) -> Value {
                match self {
                    $(Self::$shell => schema_for!(<shell_methods::$shell as ShellRow>::Result).into(),)*
                }
            }
            /// Each method's wire name, turn, catalogue line and its request, reply and
            /// refusal schemas, for the shells' generated bindings.
            pub fn schemas() -> Value {
                Value::Array(vec![$(serde_json::json!({
                    "method": $shell_name,
                    "rust": stringify!($shell),
                    "action": Self::$shell.action(),
                    "turn": Turn::$turn,
                    "deadline": Deadline::$deadline,
                    "deadline_ms": Deadline::$deadline.millis(),
                    "minimum": (Self::$shell == Self::DeliveryReceipt).then(crate::picker::delivery::minimum),
                    "held_failure": (Self::$shell == Self::DeliveryReceipt).then_some("wordInsertFailed"),
                    "ack": (Turn::$turn == Turn::Held).then(|| schema_for!(DeliveryAck)),
                    "docs": concat!($($shell_doc),+).trim(),
                    "params": Self::$shell.params_schema(),
                    "result": Self::$shell.result_schema(),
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
    (@agent) => { None };
    (@agent $access:ident) => { Some(AgentAccess::$access) };
    (@decode Call, $data:ident) => { Err(ErrorCode::Internal.into()) };
    (@decode $variant:ident, $data:ident) => {
        serde_json::from_value($data)
            .map(methods::$variant::reply)
            .map_err(|_| EngineError::new(ErrorCode::Internal))
    };
}

rows! {
    public {
        /// The libraries Ibis has open and their health; also opens one, reads them again or asks Zotero about its own.
        Libraries "libraries": LibrariesRequest => Checked<LibrariesResult> {
            action: Libraries,
            agent: Search,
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
            action: Search,
            agent: Search,
            deadline: Read,
            answer: answers::search,
            reply: |result| Reply::Search(Box::new(result)),
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp, Repeatable],
        }
        /// One reference, by id or citation key, with what its library holds for it.
        Show "show": ShowRequest => Checked<Shown> {
            action: Show,
            agent: Search,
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
            action: ZoteroLink,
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
            action: Cite,
            agent: Search,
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
            action: Lookup,
            agent: Online,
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
            action: AddLookup,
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
            action: UndoLookup,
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
            action: RetractionCheck,
            agent: Online,
            deadline: Document,
            answer: online::retraction,
            reply: Reply::Retractions,
            needs: Nothing,
            network: OptIn,
            palette: [Query, Reference],
            facts: [],
        }
        /// Check links for availability and follow public web redirects.
        DeadLinkCheck "dead-link-check": CheckOnlineRequest => LinkResult {
            action: DeadLinkCheck,
            agent: Online,
            deadline: Document,
            answer: online::dead_link,
            reply: Reply::Links,
            needs: Nothing,
            network: OptIn,
            palette: [Query, Reference],
            facts: [],
            rests: LinkChecks,
        }
        /// Find a Wayback snapshot, or explicitly ask Wayback to save the link.
        ArchiveLink "archive-link": ArchiveRequest => ArchiveResult {
            action: ArchiveLink,
            agent: Online,
            deadline: Change,
            answer: online::archive,
            reply: Reply::Archive,
            needs: Nothing,
            network: OptIn,
            palette: [Query, Reference],
            facts: [],
            rests: LinkChecks,
        }
        /// Works published since a date that share references with a draft, the largest overlap first.
        NewWorks "new-works": NewWorksRequest => NewWorksResult {
            action: NewWorks,
            deadline: Document,
            answer: online::new_works,
            reply: Reply::NewWorks,
            needs: Records,
            network: OptIn,
            palette: [],
            facts: [ReadsApp],
        }
        /// Where Unpaywall finds a free copy of a DOI, library or manuscript's works.
        OpenAccess "open-access": CheckOnlineRequest => OpenAccessResult {
            action: OpenAccess,
            agent: Online,
            deadline: Document,
            answer: online::open_access,
            reply: Reply::OpenAccess,
            needs: Nothing,
            network: OptIn,
            palette: [Query, Reference],
            facts: [],
        }
        /// Check every DOI and ISBN of a library or .bib file and suggest fixes, without writing them.
        CheckIdentifiers "check-identifiers": CheckIdentifiersRequest => Suggestions {
            action: CheckIdentifiers,
            agent: Online,
            deadline: Document,
            answer: online::identifiers,
            reply: Reply::Changes,
            needs: Nothing,
            network: OptIn,
            palette: [],
            facts: [],
        }
        /// Suggest fuller author names from ORCID for a library or .bib file, without writing them.
        SuggestNames "suggest-names": CheckOnlineRequest => Suggestions {
            action: SuggestNames,
            agent: Online,
            deadline: Document,
            answer: online::names,
            reply: Reply::Changes,
            needs: Nothing,
            network: OptIn,
            palette: [],
            facts: [],
        }
        /// A citation or export of CSL-JSON records sent with the request, without a library.
        Records "records": RecordsRequest => Checked<CitationResult> {
            action: Records,
            agent: Search,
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
            action: Project,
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
            action: Bib,
            agent: Search,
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
            action: Authorities,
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
            action: Trials,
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
            action: Check,
            agent: Search,
            deadline: Read,
            answer: answers::check,
            reply: Reply::Check,
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp],
        }
        /// Verify citations or a reference list, against the library and, when asked, online services.
        Verify "verify": VerifyRequest => Checked<Verification> {
            action: Verify,
            agent: Search,
            deadline: Verification,
            answer: verification::answer,
            reply: Reply::Verify,
            needs: Records,
            network: OptIn,
            palette: [],
            facts: [ReadsApp],
        }
        /// Preview which entries a BibTeX, RIS or EndNote XML file can supply.
        ImportPreflight "import-preview": ImportPreflightRequest => preflight::ImportPreflight {
            action: ImportPreflight,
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
            action: Format,
            deadline: Read,
            answer: answers::format,
            reply: Reply::Format,
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp],
        }
        /// Find the new pages of quotations whose source was replaced, and write the ones you choose in a copy of the manuscript.
        CorrectPages "correct-pages": PagesRequest => Checked<PagesResult> {
            action: CorrectPages,
            deadline: Verification,
            answer: answers::correct_pages,
            reply: Reply::CorrectPages,
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp],
        }
        /// Edit a project's CSL-JSON reference set or review and create a Zotero collection from a manuscript.
        ReferenceSet "reference-set": ReferenceSetRequest => ReferenceSetResult {
            action: ReferenceSet,
            deadline: Change,
            answer: answers::reference_set,
            reply: Reply::ReferenceSet,
            needs: Nothing,
            network: OptIn,
            palette: [],
            facts: [],
        }
        /// One reference's original BibTeX entry, with what it needs to stand alone.
        Entry "entry": EntryRequest => Checked<EntryResult> {
            action: Entry,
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
            action: Outline,
            agent: Attachments,
            deadline: Read,
            answer: answers::outline,
            reply: Reply::Outline,
            needs: Records,
            network: Offline,
            palette: [Reference],
            facts: [ReadsApp, Repeatable, WordPane],
        }
        /// The text of an attachment `attachments` listed, a few pages at a time.
        Read "read": ReadRequest => Checked<ReadResult> {
            action: Read,
            agent: Attachments,
            deadline: Read,
            answer: answers::read,
            reply: Reply::Read,
            needs: AttachmentText,
            network: Offline,
            palette: [Attachment],
            facts: [ReadsApp, Repeatable, WordPane],
        }
        /// Short passages of an attachment that hold some words, with their pages.
        FindIn "find": FindInRequest => Checked<FindInResult> {
            action: FindIn,
            agent: Attachments,
            deadline: Read,
            answer: answers::find_in,
            reply: Reply::FindIn,
            needs: AttachmentText,
            network: Offline,
            palette: [Attachment],
            facts: [ReadsApp, Repeatable, WordPane],
        }
        /// Queue the local PDFs of a reference for background text indexing.
        IndexPdfs "index": OutlineRequest => IndexReceipt {
            action: IndexPdfs,
            agent: Attachments,
            deadline: Change,
            answer: index_answer,
            reply: Reply::PdfIndex,
            needs: AttachmentText,
            network: Offline,
            palette: [],
            facts: [ReadsApp],
        }
        /// Get progress of the PDF text index on this computer.
        IndexStatus "index-status": OutputsRequest => IndexProgress {
            action: IndexStatus,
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
            action: Quote,
            agent: Attachments,
            deadline: Read,
            answer: answers::quote,
            reply: Reply::Quote,
            needs: AttachmentText,
            network: Offline,
            palette: [Attachment],
            facts: [ReadsApp, Repeatable, WordPane],
        }
        /// The person's highlights, underlines and notes on a reference's attachments in Zotero, each with its page and a citation ready to paste.
        Highlights "highlights": HighlightsRequest => Checked<HighlightsResult> {
            action: Highlights,
            agent: Highlights,
            deadline: Read,
            answer: answers::highlights,
            reply: Reply::Highlights,
            needs: AttachmentText,
            network: Offline,
            palette: [Reference],
            facts: [ReadsApp, Repeatable, WordPane],
        }
        /// Show up to 100 PDF highlights and underlines added in the last seven days across local Zotero libraries, with comments and links back to each mark.
        ReadingWeek "reading-week": OutputsRequest => Checked<ReadingWeekResult> {
            action: ReadingWeek,
            deadline: Inventory,
            answer: answers::reading_week,
            reply: Reply::ReadingWeek,
            needs: AttachmentText,
            network: Offline,
            palette: [],
            facts: [ReadsApp, Repeatable],
        }
        /// One page of a PDF attachment `attachments` listed, drawn as a PNG in base64.
        PageImage "page-image": PageImageRequest => Checked<PageImageResult> {
            action: PageImage,
            agent: Attachments,
            // Verify the attachment before starting the platform renderer, which has its own read deadline.
            deadline: Change,
            answer: answers::page_image,
            reply: Reply::PageImage,
            needs: AttachmentText,
            network: Offline,
            palette: [],
            facts: [ReadsApp, Repeatable, WordPane],
        }
        /// A pack of references to hand to someone: a reading list, a `.bib` and, when asked, their PDFs.
        Share "pack": ShareRequest => Checked<ShareResult> {
            action: Share,
            deadline: Change,
            answer: answers::share,
            reply: |result| Reply::Share(Box::new(result)),
            needs: Records,
            network: Offline,
            palette: [Reference, References],
            facts: [ReadsApp],
        }
        /// Preview a pack as Zenodo or GitHub would receive it. It sends nothing: `ibis upload` asks a person at a terminal first.
        Upload "upload": UploadRequest => Checked<UploadResult> {
            deadline: Document,
            answer: answers::upload,
            reply: |result| Reply::Upload(Box::new(result)),
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp],
            rests: Uploads,
        }
        /// One `.bib` kept in step with chosen references, for Overleaf's Git or Dropbox sync: sorted by key, the same bytes every run, replaced atomically only when it changes.
        ExportBib "export-bib": ExportBibRequest => Checked<ExportBibResult> {
            action: ExportBib,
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
            action: Fields,
            deadline: Document,
            answer: answers::fields,
            reply: Reply::Fields,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [WordPane],
        }
        /// Where a new citation or bibliography goes: the steps an editor carries out from what it measured.
        Placement "placement": PlacementRequest => PlacementResult {
            action: Placement,
            deadline: Read,
            answer: answers::placement,
            reply: Reply::Placement,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [Repeatable, WordPane],
        }
        /// Ranked local references for typed document clues, with each reference's locator.
        Clues "clues": CluesRequest => CluesResult {
            action: Clues,
            deadline: Read,
            answer: answers::clues,
            reply: Reply::Clues,
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp, Repeatable, WordPane],
        }
        /// The author-and-year citations a document has as plain text, each settled by the document's own reference list.
        Typed "typed-citations": TypedRequest => TypedResult {
            action: Typed,
            deadline: Read,
            answer: answers::typed,
            reply: Reply::Typed,
            needs: Records,
            network: Offline,
            palette: [],
            facts: [ReadsApp, Repeatable, WordPane],
        }
        /// A page of the CSL styles Ibis carries: the curated ones first, then the rest by id.
        Styles "styles": StylesRequest => StylesResult {
            action: Styles,
            agent: Search,
            deadline: Read,
            answer: answers::styles,
            reply: Reply::Styles,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [Repeatable, WordPane],
        }
        /// What a writing app follows from your choices in Ibis: its citations' format, style, language, history, libraries and where a new reference goes.
        Choices "choices": ChoicesRequest => crate::service::Choices {
            deadline: Read,
            answer: crate::service::choices::choices,
            reply: Reply::Choices,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [ReadsApp, Repeatable],
        }
        /// The citation formats and record exports, with what each can do.
        Outputs "outputs": OutputsRequest => OutputsResult {
            action: Outputs,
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
        /// Take a fresh snapshot and follow changes on this connection.
        ChangesSubscribe "changes/subscribe": Subscribe => ChangeSnapshot { turn: Read, deadline: Read }
        /// The paste policy for an app, read before the system captures it.
        CapturePolicy "picker/capture-policy": PickerCapturePolicyRequest => PasteChoice { turn: Read, deadline: Read }
        /// Open the picker for a destination, or open it again after a reconnect.
        Open "library/open": PickerOpenRequest => PickerOpenResult { action: Open, turn: Read, deadline: Startup }
        /// Wait for the setup library list to change.
        LibraryWatch "library/watch": WatchRequest => LibraryWatchResult { turn: Read, deadline: Watch }
        /// Open the practice, apart from any library.
        PracticeOpen "picker/practice-open": PickerPracticeOpenRequest => PickerPracticeResult { action: PracticeOpen, turn: Read, deadline: Read }
        /// The practice's typing, moves and completion.
        Practice "picker/practice": PickerPracticeRequest => PickerPracticeResult { action: Practice, turn: Change, deadline: Change }
        /// The practice sheet's citations and reference list in one output.
        PracticePaper "picker/practice-paper": PickerPracticePaperRequest => PickerPracticePaper { action: PracticePaper, turn: Read, deadline: Read }
        /// One intent to the picker session.
        Act "picker/act": PickerIntent => PickerState { turn: Change, deadline: Change }
        /// The session again, with the format scope its destination has now.
        Format "picker/format": PickerFormatRequest => PickerState { action: PickerFormat, turn: Read, deadline: Read }
        /// Filter the picker catalogue for the current destination.
        FormatMenu "picker/format-menu": PickerFormatMenuRequest => PickerFormatMenu { action: FormatMenu, turn: Read, deadline: Read }
        /// Display the current citation in a format being considered.
        FormatPreview "picker/format-preview": PickerFormatPreviewRequest => PickerFormatPreviewResult { action: FormatPreview, turn: Read, deadline: Read }
        /// Explain and compare the current format and a useful alternative.
        WhyFormat "picker/why-format": PickerWhyFormatRequest => PickerWhyFormat { action: WhyFormat, turn: Read, deadline: Read }
        /// Render one visible reference independently of the citation to deliver.
        Peek "picker/peek": PickerPeekRequest => PickerPeek { action: Peek, turn: Read, deadline: Read }
        /// Where the picker opens, without covering the sentence being written.
        Place "picker/place": PickerPlaceRequest => PickerPlace { turn: Read, deadline: Read }
        /// Read the native drag representations for a row or the whole citation on this revision.
        Drag "picker/drag": PickerDragRequest => PickerDragResult { action: Drag, turn: Read, deadline: Read }
        /// Open a PDF preview, optionally at a printed page.
        PreviewOpen "preview/open": PreviewOpenRequest => PreviewReply { action: PreviewOpen, turn: Change, deadline: Read }
        /// Read one physical page’s dimensions and printed label.
        PreviewPage "preview/page": PreviewPageRequest => PreviewReply { action: PreviewPage, turn: Change, deadline: Read }
        /// Read the document contents.
        PreviewOutline "preview/outline": PreviewDocRequest => PreviewReply { action: PreviewOutline, turn: Change, deadline: Read }
        /// Request a pixel tile and lease its cache entry.
        PreviewTile "preview/tile": PreviewTileRequest => PreviewReply { turn: Change, deadline: Read }
        /// Release a tile after the shell decodes it.
        PreviewRelease "preview/release": PreviewReleaseRequest => PreviewReply { turn: Change, deadline: Read }
        /// Read selectable text and its geometry.
        PreviewText "preview/text": PreviewPageRequest => PreviewReply { action: PreviewText, turn: Change, deadline: Read }
        /// Find matches in the next batch of pages.
        PreviewFind "preview/find": PreviewFindRequest => PreviewReply { action: PreviewFind, turn: Change, deadline: Read }
        /// Find where a printed page number leads.
        PreviewGoTo "preview/go-to": PreviewGoToRequest => PreviewReply { action: PreviewGoTo, turn: Change, deadline: Read }
        /// Select text or a region between two page points.
        PreviewSelect "preview/select": PreviewSelectRequest => PreviewReply { action: PreviewSelect, turn: Change, deadline: Read }
        /// Cite, copy or open the current page or selection.
        PreviewAct "preview/act": PreviewActRequest => PreviewReply { action: PreviewAct, turn: Change, deadline: Read }
        /// Review or confirm the reference for a loose PDF.
        PreviewLink "preview/link": PreviewLinkRequest => PreviewReply { turn: Change, deadline: Read }
        /// Remember the current place or confirm a printed label.
        PreviewPlace "preview/place": PreviewPlaceRequest => PreviewReply { action: PreviewPlace, turn: Change, deadline: Read }
        /// Read what was marked in the open PDF where its reference is kept.
        PreviewHighlights "preview/highlights": PreviewDocRequest => PreviewReply { action: PreviewHighlights, turn: Change, deadline: Read }
        /// Close a preview and cancel its work.
        PreviewClose "preview/close": PreviewDocRequest => PreviewReply { action: PreviewClose, turn: Change, deadline: Read }
        /// Cancel a pending preview job.
        PreviewCancel "preview/cancel": PreviewJobRequest => PreviewReply { turn: Change, deadline: Read }
        /// Read the preview shortcuts for this desktop.
        PreviewKeys "preview/keys": PreviewCatalogueRequest => PreviewReply { turn: Change, deadline: Read }
        /// Read the preview’s catalogue words.
        PreviewWords "preview/words": PreviewCatalogueRequest => PreviewReply { turn: Change, deadline: Read }
        /// Remember or forget the format for the captured destination.
        ChangeFormat "picker/change-format": PickerChangeFormatRequest => PickerState { action: ChangeFormat, turn: Change, deadline: Change }
        /// The citation forms of one reference in a preview.
        Forms "picker/forms": PickerFormsRequest => FormDetails { action: Forms, turn: Read, deadline: Read }
        /// Copy or paste the previewed citation; held open until the shell's native write ends.
        Deliver "picker/deliver": PickerDeliverRequest => PickerDeliverResult { action: Deliver, turn: Held, deadline: Delivery }
        /// Ask the open app's picker for one citation for a Google document.
        Pick "picker/pick": PickerPickRequest => PickerPickResult { turn: Change, deadline: Read }
        /// Reconcile one operation after a lost reply, without repeating it.
        WriteLookup "write/lookup": ibis_core::contract::write::WriteLookup => ibis_core::contract::write::WriteResolution { turn: Read, deadline: Read }
        /// The receipt for the native effect, in the picker's words.
        DeliveryReceipt "picker/delivery-receipt": PickerDeliveryReceiptRequest => ibis_core::contract::picker::DeliveryReceipt { turn: Change, deadline: HeldWrite }
        /// Change a .bib file as a report or the overview offers: shown as one change set, applied when confirmed and undone exactly.
        Bib "bib/run": HomeChange => HomeChangeResult { action: RunBib, turn: Change, deadline: Change }
        /// Undo the latest unchanged append to a saved project's bibliography.
        ProjectUndo "picker/project-undo": ProjectUndoRequest => ProjectUndoResult { action: ProjectUndo, turn: Change, deadline: Change }
        /// Add what a project's bibliography is missing after all.
        ProjectDecide "picker/project-decide": ProjectDecideRequest => ProjectDecideResult { action: ProjectDecide, turn: Change, deadline: Change }
        /// The settings, or the libraries Ibis can find.
        SettingsRead "settings/read": SettingsReadRequest => SettingsResult { action: SettingsRead, turn: Read, deadline: Read }
        /// Wait for new settings.
        SettingsWatch "settings/watch": WatchRequest => SettingsWatchResult { turn: Read, deadline: Watch }
        /// Change one setting or the library.
        SettingsChange "settings/change": SettingsChangeRequest => SettingsResult { action: SettingsChange, turn: Change, deadline: Change }
        /// Observe local AI app connections and prepare manual setup.
        SettingsAi "settings/ai": SettingsAiRequest => SettingsAiResult { action: SettingsAi, turn: Read, deadline: Read }
        /// Change one AI app connection against the revision shown.
        SettingsAiChange "settings/ai-change": SettingsAiChangeRequest => SettingsAiResult { action: SettingsAiChange, turn: Change, deadline: Change }
        /// References, formatted citations and metadata for desktop system actions.
        SystemAction "system/action": SystemActionRequest => SystemActionResult { action: SystemAction, turn: Read, deadline: Verification }
        /// Apply a reference action the person chose in the desktop shell.
        SystemReferenceChange "system/reference-change": ibis_core::contract::system_actions::SystemReferenceChange => SystemReferenceChanged { action: SystemReferenceChange, turn: Change, deadline: Change }
        /// Grant or revoke local system indexing of a saved library.
        SpotlightChange "system/spotlight-change": SpotlightChangeRequest => SpotlightChangeResult { action: SpotlightChange, turn: Change, deadline: Change }
        /// Let the Mac's Shortcuts use a saved library, or stop them.
        ShortcutsChange "system/shortcuts-change": ShortcutsChangeRequest => ShortcutsChangeResult { action: ShortcutsChange, turn: Change, deadline: Change }
        /// Read or change a writing integration and return its localized controls.
        Integration "system/integration": IntegrationRequest => IntegrationResult { action: Integration, turn: Change, deadline: Install }
        /// Uninstall or repair what Ibis added to other apps: the plan, then that plan carried out.
        Maintenance "system/maintenance": MaintenanceRequest => MaintenanceResult { action: Maintenance, turn: Change, deadline: Install }
        /// Settings rows matching typed words, ranked the same on every system.
        SettingsSearch "settings/search": crate::settings::declaration::SearchRequest => crate::settings::declaration::SearchResult { action: SettingsSearch, turn: Read, deadline: Read }
        /// Draw one Settings detail using the actions and words owned by the engine.
        SettingsDetail "settings/detail": SettingsDetailRequest => crate::settings::detail::SettingsDetailResult { action: SettingsDetail, turn: Read, deadline: Read }
        /// The settings file, made if missing, and a note when Ibis cannot use it.
        SettingsFile "settings/file": SettingsFileRequest => ibis_core::contract::settings::SettingsFile { action: SettingsFile, turn: Read, deadline: Read }
        /// Desktop update policy, checks and verified downloads.
        Updates "app/updates": ibis_core::contract::settings::UpdatesRequest => ibis_core::contract::settings::UpdatesResult { action: Updates, turn: Change, deadline: Install }
        /// Format, locale and local Zotero profile choices for Settings.
        SettingsCatalogue "settings/catalogue": SettingsCatalogueRequest => SettingsCatalogueResult { turn: Read, deadline: Read }
        /// The bundled project licence and individual third-party licences.
        SettingsLicences "settings/licences": SettingsLicencesRequest => SettingsLicencesResult { action: SettingsLicences, turn: Read, deadline: Read }
        /// Import portable settings from a file chosen by the person.
        SettingsImport "settings/import": SettingsBackupRequest => SettingsBackupResult { action: SettingsImport, turn: Change, deadline: Change }
        /// Export portable settings to a file chosen by the person.
        SettingsExport "settings/export": SettingsBackupRequest => SettingsBackupResult { action: SettingsExport, turn: Change, deadline: Change }
        /// Advance the introduction without changing any settings.
        WelcomeStep "welcome/step": WelcomeRequest => WelcomeResult { turn: Read, deadline: Read }
        /// Cite a public DOI from Welcome using the person's online setting.
        WelcomeLookup "welcome/lookup": WelcomeLookupRequest => WelcomeLookupResult { action: WelcomeLookup, turn: Read, deadline: Read }
        /// The diagnostics report, with the shell's own facts.
        Diagnostics "diagnostics/report": DiagnosticsRequest => DiagnosticsReport { action: Diagnostics, turn: Read, deadline: Read }
        /// The public page for reporting a problem or suggesting an idea, filled with the version and system.
        Feedback "app/feedback": ibis_core::contract::diagnostics::FeedbackRequest => ibis_core::contract::diagnostics::FeedbackLink { action: Feedback, turn: Read, deadline: Read }
        /// The window's sections, supported files and controls.
        HomeModel "home/model": HomeReadRequest => ibis_core::contract::home::HomeModel { action: HomeModel, turn: Read, deadline: Read }
        /// Describe a new, saved or in-progress Library reference.
        HomeRecord "home/record": ibis_core::contract::home::HomeRecordRequest => ibis_core::contract::home::RecordForm { action: HomeRecord, turn: Read, deadline: Read }
        /// Browse committed local references and resolve the selected item.
        HomeBrowse "home/browse": ibis_core::contract::home::HomeBrowseRequest => ibis_core::contract::home::HomeLibraryView { action: HomeBrowse, turn: Read, deadline: Read }
        /// The Library page the window starts on with no document.
        HomeOverview "home/overview": ibis_core::contract::home::HomeOverviewRequest => ibis_core::contract::home::HomeLibraryOverview { action: HomeOverview, turn: Read, deadline: Read }

        /// Recheck a staged handoff, including a document's attachments, and save a file if asked.
        HomeSaveShare "home/save-share": ibis_core::contract::home::HomeSaveShareRequest => ibis_core::contract::home::HomeSaveShareResult { action: HomeSaveShare, turn: Change, deadline: Document }
        /// Start a window job on this connection.
        HomeStart "home/start": HomeStartRequest => HomeJobState { action: HomeStart, turn: Change, deadline: Change }
        /// Cancel a window job on the connection that started it.
        HomeCancel "home/cancel": HomeJobRequest => HomeJobState { turn: Change, deadline: Change }
    }
}

/// A single elapsed-time budget for the request and its reply. A held
/// delivery has a second budget from Held through the receipt reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Deadline {
    Verification,
    Inventory,
    Startup,
    Read,
    Change,
    /// How long a citation may take from Return to the app. It is a paste only
    /// early in that time, and a copy after.
    Delivery,
    /// How long the app may then take to say what it did, while the engine holds
    /// its locks.
    Ack,
    HeldWrite,
    Watch,
    Document,
    Install,
}

impl Deadline {
    pub const fn millis(self) -> u64 {
        match self {
            // A successor can arrive just before a grant, then wait for Word.
            Self::Startup => Self::Delivery.millis() + Self::Ack.millis() + Self::HeldWrite.millis() + 8_000,
            Self::Read => 10_000,
            Self::Verification => 60_000,
            // The background read has separate budgets for attachments and annotations.
            Self::Inventory => 90_000,
            Self::Change => 20_000,
            Self::Delivery => 10_000,
            Self::Ack => ibis_core::destination::PASTE_DEADLINE_MS + 500,
            // One more citation can renumber a whole paper in Word.
            Self::HeldWrite => 3 * 60_000,
            Self::Watch => 30_000,
            // The formatter itself stops a document that stands still, and each
            // online lookup of a library has its own limit.
            Self::Document => 15 * 60_000,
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

pub trait ShellVisitor {
    type Output;
    fn visit<M: ShellRow>(self) -> Self::Output;
}

/// Request and reply types for one shell method.
pub trait ShellRow {
    const METHOD: ShellMethod;
    type Params: DeserializeOwned + Serialize + JsonSchema;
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
            assert_eq!(row["rust"], format!("{method:?}"));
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
    fn only_a_delegating_row_goes_online_as_called_and_verbs_act_on_records() {
        for method in Method::ALL {
            let delegates = method == Method::Call;
            assert_eq!(method.network() == Network::AsCalled, delegates, "{}", method.as_str());
            assert_eq!(method.needs() == Needs::AsCalled, delegates, "{}", method.as_str());
            // Every row that can go online is recorded in PRIVACY.md.
            use Method::*;
            assert_eq!(
                method.network() == Network::OptIn,
                matches!(
                    method,
                    Lookup
                        | AddLookup
                        | ReferenceSet
                        | UndoLookup
                        | RetractionCheck
                        | DeadLinkCheck
                        | ArchiveLink
                        | NewWorks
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

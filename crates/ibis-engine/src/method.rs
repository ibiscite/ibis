//! The method registry shared by typed engine calls and headless front ends.
use crate::IndexProgress;
use crate::actions::{ActionSpec, AgentAccess, CheckInput, Route};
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
    PlacementResult, ProjectResult, QuoteResult, ReadResult, ReferenceSetRequest, ReferenceSetResult, SearchResult,
    ShareResult, Shown, StylesResult, TypedRequest, TypedResult, ZoteroLinkResult, answers, parameters,
};
use crate::settings;
use ibis_core::contract::ability::AbilityAnswer;
use ibis_core::contract::diagnostics::{DiagnosticsReport, DiagnosticsRequest};
use ibis_core::contract::events::{Subscribe, Subscribed};
use ibis_core::contract::home::*;
use ibis_core::contract::picker::*;
use ibis_core::contract::picking::{PickerDone, PickerHeard, PickerPress, PickerTyped};
use ibis_core::contract::settings::*;
use ibis_core::contract::system_actions::*;
use ibis_core::contract::{CitationRequest, CitationResult, EngineError, ErrorCode};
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
    /// Whether an answer that never came leaves everything as it was.
    pub fn changes_nothing(self) -> bool {
        self.repeatable() || self.has(Fact::OnlyReads)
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
    /// Changes nothing, though asking a service again is not free.
    OnlyReads,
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
                $(reply: $reply:ident $($boxed:ident)?,)?
                $(reuse: $reuse:ident,)?
                $(command: $command:tt,)?
                $(tool: $tool:tt,)?
                $(scope: $scope:ident $service:ident $rank:literal $option:literal,)?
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
        /// Public answers carry only the result. Only the requested method can read it.
        #[derive(Debug, Serialize, JsonSchema)]
        #[serde(untagged)]
        pub enum Reply {
            $($( $reply(rows!(@type $result $(, $boxed)?)), )?)*
        }

        /// Let the CLI bind its own adapters without pulling clap or MCP into the engine.
        #[macro_export]
        macro_rules! ibis_frontends {
            ($visit:ident) => {
                $visit! { $( $variant [$($command)?] [$($tool)?] )* }
            };
        }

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
            /// The names and display order of the choices under check --online.
            pub fn online_options() -> impl Iterator<Item=(&'static str,Self)> {
                let mut options = [$($(($rank,$option,Self::$variant),)?)*];
                options.sort_by_key(|&(order,_,_)|order);
                options.into_iter().map(|(_,name,method)|(name,method))
            }
            pub const fn online_check(self) -> Option<(CheckInput,Option<OnlineService>)> {
                match self {
                    $($(Self::$variant => Some((CheckInput::$scope, rows!(@service $service))),)?)*
                    _ => None,
                }
            }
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
                        rows!(@make result $($reply)? $($reuse)?)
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
                    "news": (Self::$shell == Self::ChangesSubscribe).then(|| schema_for!(ibis_core::contract::events::Event)),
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
    (@type $ty:ty, Box) => { Box<$ty> };
    (@type $ty:ty) => { $ty };
    (@make $value:ident $name:ident) => { Reply::$name($value.into()) };
    (@make $value:ident) => { $value };
    (@service Many) => { None };
    (@service $name:ident) => { Some(OnlineService::$name) };
    (@agent) => { None };
    (@agent $access:ident) => { Some(AgentAccess::$access) };
    (@decode Call, $data:ident) => { Err(ErrorCode::Internal.into()) };
    (@decode $variant:ident, $data:ident) => {
        serde_json::from_value($data)
            .map(methods::$variant::reply)
            .map_err(|_| EngineError::new(ErrorCode::Internal))
    };
}

ibis_link::with_shell_rows! {rows
    public {
        /// The libraries Ibis has open and their health; also opens one, reads them again or asks Zotero about its own.
        Libraries "libraries": LibrariesRequest => Checked<LibrariesResult> {
            action: Libraries,
            agent: Search,
            deadline: Startup,
            answer: answers::libraries,
            reply: Libraries,
            command: (styles::declare_libraries, list),
            tool: { 4, "libraries", "List open libraries", Some(libraries),
                description: "List the open libraries: each one's id, whether references can be added to it, and what is wrong in it, entry by entry. Call it when a search misses something the user expects. Also names the projects whose bibliography takes additions.",
                input: || json!({"type": "object", "properties": {}, "additionalProperties": false}),
                output: libraries_output,
            },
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
            reply: Search Box,
            command: (search::declare_search, search::search),
            tool: { 1, "search", "Search references", Some(search),
                description: "Find references by typing anything known about them, including creators, titles, dates, journals, collections or identifiers. Every citation needs a ref from here. Entries in closest_passages are guesses to read, never sources or pages to cite as fact. Never pass near_page as a locator.",
                input: search_input,
                output: search_output,
            },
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
            reply: Show Box,
            command: (show::declare_show, show::show),
            tool: { 2, "show", "Show a reference", Some(show),
                description: "Read a reference's fields (pages, publisher, identifiers) by ref. Not needed before citing.",
                input: show_input,
                output: show_output,
            },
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
            reply: ZoteroLink,
            command: (show::declare_show, show::show),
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
            reply: Citation Box,
            command: (cite::declare_cite, cite::cite),
            tool: { 3, "cite", "Format a citation", Some(cite),
                description: "mcp-cite-description",
                input: cite_input,
                output: cite_output,
            },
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
            reply: Lookup,
            command: (online::declare_lookup, online::lookup),
            tool: { 17, "lookup", "Look up a reference", None,
                description: "Look up an identifier, public URL or search phrase, or read a pasted citation or reference. A search phrase answers with `choices`: ask the person which work they mean.",
                input: online::lookup_input,
            },
            needs: Nothing,
            network: OptIn,
            palette: [Query],
            facts: [OnlyReads, WordPane],
        }
        /// Preview a reference for BibTeX or Zotero, and save it after confirmation.
        AddLookup "add": AddRequest => Added {
            action: AddLookup,
            // A large PDF can take this long to reach zotero.org.
            deadline: Install,
            answer: online::add,
            reply: Added,
            command: (online::declare_add_lookup, online::add_lookup),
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
            reply: Undone,
            command: (online::declare_undo_lookup, online::undo_lookup),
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
            reply: Retractions,
            command: (hidden, documents::retraction_check),
            tool: { 18, "retraction_check", "Check Crossref for updates", None,
                description: "Check Crossref for retractions, corrections and expressions of concern: one DOI, a manuscript or .bib file, or a library.",
                input: online::doi_input,
            },
            scope: Identifier Crossref 2 "retractions",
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
            reply: Links,
            command: (hidden, documents::retraction_check),
            tool: { 19, "dead_link_check", "Check web links", None,
                description: "Check that web links still open and follow their redirects: one link, a manuscript or .bib file, or a library.",
                input: online::link_input,
            },
            scope: Url Websites 3 "links",
            needs: Nothing,
            network: OptIn,
            palette: [Query, Reference],
            facts: [],
            rests: LinkChecks,
        }
        /// Bring along the papers a paragraph copied from another text cites, and settle keys that mean two papers.
        Carry "carry": crate::write::carry::CarryRequest => crate::write::carry::CarryResult {
            action: Carry,
            deadline: Change,
            answer: crate::write::carry::answer,
            reply: Carry,
            command: (plain, Some("Lines that cite something and read the same in both texts were copied. The papers they cite are\n\
             added to the .bib the document names, and a key that names another paper there is changed in the\n\
             copied lines alone. Without --confirm nothing is written.\n\n\
             Example:\n  ibis carry chapter2.md --from chapter1.md"), [
                ("document","document","DOCUMENT",File,false,"The LaTeX, Markdown or Typst text the paragraph was pasted into",None,None),
                ("from","from","FILE",File,true,"The text it was copied from",None,None),
                ("confirm","confirm","TOKEN",Text,true,"",None,None)
            ]),
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [],
        }
        /// Where Unpaywall finds a free copy of a DOI, library or manuscript's works.
        OpenAccess "open-access": CheckOnlineRequest => OpenAccessResult {
            action: OpenAccess,
            agent: Online,
            deadline: Document,
            answer: online::open_access,
            reply: OpenAccess,
            command: (hidden, documents::retraction_check),
            tool: { 20, "open_access", "Find a free copy with Unpaywall", None,
                description: "Find a free, legal copy with Unpaywall for one DOI, or for the works of a manuscript, .bib file or library.",
                input: online::doi_input,
            },
            scope: Identifier Unpaywall 4 "open-access",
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
            reply: Changes,
            command: (hidden, documents::retraction_check),
            tool: { 21, "check_identifiers", "Check DOIs and ISBNs", None,
                description: "Check every DOI and ISBN of a library or .bib file, and suggest fixes without writing them.",
                input: online::records_input,
            },
            scope: Library Many 1 "identifiers",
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
            reuse: Changes,
            command: (hidden, documents::retraction_check),
            tool: { 22, "suggest_names", "Suggest author names from ORCID", None,
                description: "Suggest fuller author names from ORCID for a library or .bib file, without writing them.",
                input: online::records_input,
            },
            scope: Library Orcid 5 "names",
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
            reuse: Citation,
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [Repeatable, WordPane],
        }
        /// Check keys against one project's own `.bib`.
        Project "project": ProjectRequest => Checked<ProjectResult> {
            action: Project,
            deadline: Change,
            answer: answers::project,
            reply: Project,
            command: (documents::declare_project, documents::project),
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
            reply: Bib Box,
            command: (bib::declare_bib, bib::bib),
            tool: { 6, "bib_check", "Check a .bib file", Some(checking::check_bib),
                description: "Check a saved .bib file without changing it: duplicate keys, DOIs or titles, missing required fields, damaged entries, capitals a style would lowercase, bytes that are not UTF-8 and keys off the file's pattern. The user fixes them with ibis bib fix.",
                input: checking::bib_input,
                output: checking::bib_output,
            },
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
            reply: Authorities,
            command: (plain, Some("Reads full case citations, Id., short forms such as Vale, 512 U.S. at 106, supra, U.S.C. and\n\
         C.F.R. sections, federal rules and the Constitution. Cases are listed alphabetically, then\n\
         statutes, rules, regulations and constitutional provisions, each with the lines (paragraphs\n\
         in Word) that cite it; five or more read passim. A short form Ibis cannot trace to one full\n\
         citation is listed apart and exits 1; nothing is guessed.\n\n\
         With --to, a Word brief is copied with Word's own table of authorities fields: an entry after\n\
         each traced citation, as Word's Mark Citation writes it, and the table where a paragraph\n\
         reads [table of authorities]. Update the fields in Word (select all, F9) for page numbers.\n\n\
         Examples:\n  \
         ibis authorities brief.md\n  \
         ibis authorities brief.docx --to brief-marked.docx"), [
                ("document","document","BRIEF",File,false,"",None,None),
                ("output","to","NEW_DOCX",Output,true,"Write a copy of a Word brief with Word's table of authorities fields",None,None)
            ]),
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
            reply: Trials,
            command: (plain, Some("Reads registration numbers with their registry's prefix: ClinicalTrials.gov (NCT), ISRCTN,\n\
         ANZCTR (ACTRN), DRKS, UMIN, jRCT, PACTR, CTRI, ChiCTR, KCT, EU CT numbers, and EudraCT\n\
         numbers where the text names EudraCT. A number whose registry has a fixed length and that\n\
         has another is named and exits 1. ICMJE asks for the number in the abstract and at the\n\
         trial's first mention.\n\n\
         Example:\n  \
         ibis trials manuscript.docx"), [
                ("document","document","MANUSCRIPT",File,false,"",None,None)
            ]),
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
            reply: Check,
            command: (documents::declare_check, documents::check),
            tool: { 5, "check", "Check a manuscript's citations", Some(checking::check),
                description: "Check the citations in a manuscript's text against the user's library and, with set, a reference set: each key no library holds, damaged citation or changed record, at its line and column.",
                input: checking::check_input,
                output: checking::check_output,
            },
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
            reply: Verify,
            command: (documents::declare_verify, documents::verify),
            tool: { 8, "verify", "Check citations", None,
                description: "Check citations, a reference list or your own answer's references before relying on them: each is matched against the user's library, then with online against DOI registries (and with search, by title on Crossref and OpenAlex), and every matched DOI is checked for retractions. Not found means no source Ibis may ask knows it, not that it is fake. A row with problems needs review. Never adds a reference.",
            },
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
            reply: ImportPreflight,
            command: (plain, None, [
                ("file","input","FILE",File,false,"The BibTeX, RIS or EndNote XML file to check",None,None)
            ]),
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
            reply: Format,
            command: (plain, None, [
                ("document","document","DOCX_OR_ODT",File,false,"The original document with citation markers",None,None),
                ("output","to","NEW_FILE",Output,true,"A new file of the same document type",None,None),
                ("style","style","STYLE",Text,true,"The CSL style to apply",Some("apa"),None),
                ("output_locale","locale","LOCALE",Text,true,"Override the style's output locale",None,None)
            ]),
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
            reply: CorrectPages,
            command: (plain, Some("Attach the replacement as the reference's only version first. Run without --apply to review.\n\
             Only a quotation beside its citation can be matched, and only a PDF with printed page labels \
             gives a page.\n\
             Citations in text boxes, and live ones changed by hand, are only listed.\n\
             Keep the copy beside the original: its links to other files are not changed. Included files are \
             not reviewed."), [
                ("document","document","DOCUMENT",File,false,"The manuscript that cites the replaced source; it is never changed",None,None),
                ("apply","apply","ID",List,true,"Make this correction from the review; repeat it for each one you checked",None,Some("to")),
                ("output","to","NEW_FILE",Output,true,"A new file of the same kind for the corrected copy",None,Some("apply"))
            ]),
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
            reply: ReferenceSet,
            command: (documents::declare_reference_set, documents::reference_set),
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
            reply: Entry,
            command: (reading::declare_entry, reading::entry),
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
            reply: Outline,
            command: (reading::declare_outline, show::show),
            tool: { 9, "attachments", "List a reference's attachments", Some(reading::outline),
                description: "List a reference's attachments by ref, with the ids read, find and quote take and whether their text can be read.",
                input: show_input,
                output: reading::outline_output,
            },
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
            reply: Read,
            command: (reading::declare_read, reading::read),
            tool: { 10, "read", "Read attachment text", Some(reading::read),
                description: "Read up to 5 pages or 32 KiB of an attachment's text. Cite a page only from cite_page; when it is null, ask the user.",
                input: reading::read_input,
                output: reading::read_output,
            },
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
            reply: FindIn,
            command: (reading::declare_find_in, reading::read),
            tool: { 11, "find", "Find words in an attachment", Some(reading::find_in),
                description: "Find a phrase by id from attachments. Up to 10 passages match the words, which alone do not prove a claim. Pass quote and pdf_page (one-based) to quote. pdf_page_index is zero-based. Cite only a verified cite_page.",
                input: reading::find_in_input,
                output: reading::find_in_output,
            },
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
            reply: PdfIndex,
            command: (reading::declare_outline, show::show),
            tool: { 12, "index_pdfs", "Queue PDF indexing", Some(reading::index_pdfs),
                description: "Prepare the local PDFs of a reference in the background, including scan recognition where available. Use attachments later to check which files are readable.",
                input: show_input,
                output: reading::index_output,
            },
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
            reply: IndexStatus,
            command: (bare, empty),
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
            reply: Quote,
            command: (reading::declare_quote, reading::quote),
            tool: { 13, "quote", "Quote a PDF with a citation", Some(reading::quote),
                description: "Verify words on a PDF page. Check the context with read using the returned attachment and pdf_page as both first_page and last_page. When cite_page is null, ask the user for the printed page and pass it as page. Never cite pdf_page.",
                input: reading::quote_input,
                output: reading::quote_output,
            },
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
            reply: Highlights,
            command: (reading::declare_highlights, show::show),
            tool: { 16, "highlights", "List the user's highlights", Some(reading::highlights),
                description: "List the highlights, underlines and notes the user made on a reference's PDFs in Zotero, in reading order, 100 at a time. Each marked passage comes with its page and a citation ready to paste. Use next as from to go on.",
                input: reading::highlights_input,
                output: reading::highlights_output,
            },
            needs: AttachmentText,
            network: Offline,
            palette: [Reference],
            facts: [ReadsApp, Repeatable, WordPane],
        }
        /// Run one of Ibis's abilities by its name. Each is also a command of its own.
        Ability "ability": AbilityRequest => Checked<AbilityAnswer> {
            action: Ability,
            deadline: Document,
            answer: answers::ability,
            reply: Ability,
            command: (hidden, abilities::run),
            needs: Records,
            network: OptIn,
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
            reply: PageImage,
            command: (reading::declare_page_image, reading::page_image),
            tool: { 14, "page_image", "See a PDF page", Some(reading::page_image),
                description: "See one page of a PDF attachment as an image, to read figures, tables, equations or scanned pages that text misses. pdf_page counts from the start of the file; it is not the printed page.",
                input: reading::page_image_input,
                output: reading::page_image_output,
            },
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
            reply: Share Box,
            command: (share::declare_share, share::share),
            needs: Records,
            network: Offline,
            palette: [Reference, References],
            facts: [ReadsApp],
        }
        /// One `.bib` kept in step with chosen references, for Overleaf's Git or Dropbox sync: sorted by key, the same bytes every run, replaced atomically only when it changes.
        ExportBib "export-bib": ExportBibRequest => Checked<ExportBibResult> {
            action: ExportBib,
            deadline: Change,
            answer: answers::export_bib,
            reply: ExportBib,
            command: (hidden, bib::export_bib),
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
            reply: Fields,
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
            reply: Placement,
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
            reply: Clues,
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
            reply: Typed,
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
            reply: Styles,
            command: (styles::declare_styles, styles::styles),
            tool: { 7, "styles", "Find citation styles", Some(styles),
                description: "Find CSL style ids by journal or style name. With no query, also lists the locales cite accepts.",
            },
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [Repeatable, WordPane],
        }
        /// What a writing app follows from your choices in Ibis: its citations' format, style, language, history, libraries and where a new reference goes.
        Choices "choices": ChoicesRequest => crate::service::Choices {
            deadline: Read,
            answer: crate::service::choices::choices,
            reply: Choices,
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
            reply: Outputs,
            command: (styles::declare_outputs, empty),
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [Repeatable],
        }
        /// The parameter and result schemas of one method, or of every one.
        Schema "schema": SchemaRequest => Vec<answers::MethodSchema> {
            deadline: Read,
            answer: answers::schema,
            reply: Schema,
            command: (developer::declare_schema, developer::schema),
            needs: Nothing,
            network: Offline,
            palette: [],
            facts: [Repeatable],
        }
        /// Any other method by name, with its parameters.
        Call "call": CallRequest => Reply {
            deadline: Change,
            answer: answers::call,
            command: (developer::declare_call, developer::call),
            needs: AsCalled,
            network: AsCalled,
            palette: [],
            facts: [],
        }
    }
}

pub use ibis_link::Deadline;

/// How a shell method's turn runs, and whether a shell may send it again
/// after a reconnect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Turn {
    /// Reads, or opens again: safe to send again after a reconnect.
    Read,
    /// Changes the session or settings: sent once, never again.
    Change,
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

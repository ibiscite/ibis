//! Method parameters. File locations are headless/native input only and never
//! appear in method results or diagnostics; the app exposes a narrower surface.
use crate::Method;
use ibis_core::contract::{CitationForm, Fingerprint, ItemRef, Language, LibraryId, Locator, OutputSpec, RichText};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// Every action is a struct, even with no fields: serde refuses unknown fields
/// only in those, and an argument nothing reads must be refused, not ignored.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum LibrariesRequest {
    List {},
    /// Read Zotero. `libraries` replaces the chosen libraries (at first the
    /// personal library only); omitted, the current choice is read again.
    OpenZotero {
        #[serde(default)]
        #[schemars(length(min = 1, max = 32))]
        libraries: Option<Vec<ZoteroLibrary>>,
        /// The Zotero profile to read while Zotero is closed, by the name
        /// `zotero-profiles` gives; never a location. Omitted, a computer with
        /// one profile reads it and one with several is refused.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
        /// Read everything again, not only what changed.
        #[serde(default)]
        reload: bool,
    },
    /// The Zotero profiles on this computer, by name; reads no library.
    ZoteroProfiles {},
    /// The Zotero group libraries known now, by name: asked of Zotero while
    /// it runs, otherwise those its closed copy listed when last read.
    ZoteroGroups {},
    OpenFile {
        path: PathBuf,
    },
    /// Read a library through a built-in or explicitly configured source adapter.
    /// `Reload` reads it again and keeps the last good read on failure.
    OpenSource {
        #[schemars(length(min = 1, max = 32), regex(pattern = r"^[a-z][a-z0-9-]*$"))]
        name: String,
        /// The library in the adapter's own terms, as the person named it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(length(min = 1, max = 4096))]
        library: Option<String>,
    },
    Reload {
        #[serde(default)]
        library: Option<LibraryId>,
    },
    /// Read zotero.org libraries with the saved API key. `libraries` replaces
    /// the open ones; omitted, the open ones are synced again. Kept copies open
    /// at once; a sync runs when one is due or `reload` asks for one.
    OpenZoteroWeb {
        #[serde(default)]
        #[schemars(length(min = 1, max = 32))]
        libraries: Option<Vec<ibis_core::zotero::WebLibrary>>,
        #[serde(default)]
        reload: bool,
    },
    /// Check a zotero.org API key with zotero.org, then save it in this
    /// computer's password store. Answers the libraries it reads.
    ZoteroWebKey {
        #[schemars(length(min = 1, max = 64))]
        key: String,
    },
    /// The libraries the saved zotero.org key reads, asked of zotero.org.
    ZoteroWebAccount {},
    /// Remove the saved zotero.org key, and the kept copies of `libraries`.
    /// Zotero and zotero.org are not changed.
    ForgetZoteroWeb {
        #[serde(default)]
        libraries: Vec<ibis_core::zotero::WebLibrary>,
        #[serde(default)]
        key: bool,
    },
}
impl Default for LibrariesRequest {
    fn default() -> Self {
        Self::List {}
    }
}
pub use ibis_core::zotero::Library as ZoteroLibrary;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    pub query: String,
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: usize,
    /// Omitted searches every loaded library; an empty list searches none.
    #[serde(default)]
    pub libraries: Option<Vec<LibraryId>>,
    /// Match a Zotero tag by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// Match a Zotero collection by name, key, or library ID and key separated by a slash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// Optional display text for a native or Word results row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<Language>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<SearchContext>,
    /// Read a locator typed at the end of the query (`smith p 45`) and search
    /// for the rest; the result says what was read so it can be undone.
    #[serde(default)]
    pub interpret_locator: bool,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchContext {
    #[serde(default)]
    pub app: Option<ibis_core::destination::AppId>,
    /// Opaque refs already cited in an open Word document.
    #[serde(default)]
    pub cited: Vec<String>,
}

fn default_limit() -> usize {
    10
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "by", content = "value", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ItemSelector {
    Id(ItemRef),
    Key(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowRequest {
    pub item: ItemSelector,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ZoteroLinkRequest {
    pub item: ItemSelector,
    pub target: ZoteroLinkTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ZoteroLinkTarget {
    /// Open the reference's PDF at a printed page, as in the picker.
    Printed {
        printed: String,
    },
    Reveal {},
    Pdf {
        /// The key of the PDF attachment. Omit when the reference has one PDF.
        attachment: Option<String>,
        /// The file's own page, counting from 1.
        page: Option<std::num::NonZeroU32>,
    },
}

/// Human key arguments are resolved against one engine snapshot, never by a frontend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeyCitationRequest {
    #[serde(default)]
    pub strict: bool,
    pub keys: Vec<KeyItem>,
    pub output: OutputSpec,
    #[serde(default)]
    pub form: CitationForm,
    /// Keep the keys' order where a style would sort them. Key syntaxes always keep it.
    #[serde(default)]
    pub keep_order: bool,
    #[serde(default)]
    pub output_locale: Option<String>,
}

/// CSL-JSON records sent with the request, cited or exported without a
/// library: nothing is opened, read or remembered. A record that is not valid
/// CSL-JSON, or two with one `id`, refuse the whole request rather than leave
/// a record out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordsRequest {
    /// Refuse losses, refusals and source field warnings in the supplied records.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strict: bool,
    /// CSL-JSON items, each with an `id` and a `type`. A `citation-key` is what
    /// key outputs write; a record without one formats but has no key.
    #[schemars(length(min = 1, max = 1000))]
    pub records: Vec<Value>,
    pub output: OutputSpec,
    #[serde(default)]
    pub form: CitationForm,
    #[serde(default)]
    pub output_locale: Option<String>,
    /// The records to cite, by `id`, in order, with what goes with each.
    /// Omitted, every record is cited in the order sent.
    #[serde(default)]
    pub items: Option<Vec<RecordItem>>,
}

/// One record to cite, by its `id` (a number id as its digits).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordItem {
    pub id: String,
    #[serde(default)]
    pub locator: Option<Locator>,
    #[serde(default)]
    pub prefix: RichText,
    #[serde(default)]
    pub suffix: RichText,
    #[serde(default)]
    pub suppress_author: bool,
}

/// Exact keys to check in one project's own `.bib`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectRequest {
    pub path: PathBuf,
    pub keys: Vec<String>,
}

/// Shells return the line id. The command accepts its readable name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MergeChoice {
    Id(usize),
    Name(String),
}

/// Check a `.bib` file, or change it. A change is only shown until `apply`
/// sends back its `confirm`; once made, `undo` restores the earlier bytes
/// while the file is as the change left it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum BibRequest {
    /// Duplicates, missing fields, damage, capitals a style would lose,
    /// bytes that are not UTF-8 and keys off the file's pattern.
    Check { path: PathBuf },
    /// Tidy the file in place.
    Fix {
        path: PathBuf,
        /// Rename every key that does not follow this pattern.
        #[serde(default)]
        keys: Option<KeyPattern>,
        /// Manuscripts to report which renamed keys they cite; never changed.
        #[serde(default)]
        documents: Vec<PathBuf>,
        /// Give each journal the spelling the file uses most.
        #[serde(default)]
        journals: bool,
        /// Put capitals a style would lowercase in braces.
        #[serde(default)]
        capitals: bool,
        /// Sort entries by key.
        #[serde(default)]
        sort: bool,
        /// Rename each attached file in the file's folder after its
        /// reference, `Lee 2026 - An Invented Atlas.pdf`, and point the entry
        /// at it. Not with `keys`.
        #[serde(default)]
        files: bool,
        /// Ask Unpaywall for a free PDF of each entry with a DOI and no file
        /// on this computer, save it beside the file and attach it. The
        /// PDFs are downloaded only when the change is applied. Not with
        /// `keys` or `files`.
        #[serde(default)]
        pdfs: bool,
        /// New field values for entries by key, as an online review suggests
        /// them: DOIs, ISBNs, links and fuller names.
        #[serde(default)]
        set: Vec<EntryFields>,
        /// Give each entry without a citation key one in the file's own
        /// pattern. Until then it is left out of the library. Not with `keys`.
        #[serde(default)]
        missing_keys: bool,
        #[serde(default)]
        apply: Option<Fingerprint>,
    },
    /// Find a regular expression in the named fields' values and replace it;
    /// `$1` names a group.
    Replace {
        path: PathBuf,
        find: String,
        replace: String,
        #[schemars(length(min = 1))]
        fields: Vec<String>,
        #[serde(default)]
        apply: Option<Fingerprint>,
    },
    /// Review new works and fields, keeping existing values unless chosen.
    Merge {
        path: PathBuf,
        other: PathBuf,
        /// A new key or our key and the field to take, joined by a colon.
        #[serde(default)]
        take: Vec<MergeChoice>,
        /// Leave these lines out even when selected by default.
        #[serde(default)]
        leave: Vec<MergeChoice>,
        /// The inputs the person saw before changing the selection.
        #[serde(default)]
        revision: Option<Fingerprint>,
        /// Also write the citation changes in the supplied texts on apply.
        #[serde(default)]
        change_text: bool,
        /// The other writer's texts to check for keys that clash.
        #[serde(default)]
        documents: Vec<PathBuf>,
        #[serde(default)]
        apply: Option<Fingerprint>,
    },
    /// Add references from the open libraries under the keys a manuscript
    /// already cites, so a missing citation resolves without editing the
    /// manuscript. Existing entries are never changed; a key the file
    /// already has is refused.
    Add {
        path: PathBuf,
        #[schemars(length(min = 1))]
        entries: Vec<CitedAs>,
        #[serde(default)]
        apply: Option<Fingerprint>,
    },
    /// Write a `.bib` of only the entries a manuscript cites, sorted by key.
    Extract {
        path: PathBuf,
        document: PathBuf,
        to: PathBuf,
        #[serde(default)]
        apply: Option<Fingerprint>,
    },
    /// Restore the file as it was before the change `token` names.
    Undo { path: PathBuf, token: Fingerprint },
    /// End a merge that stopped halfway and holds this file, and leave every
    /// file as it is.
    Keep { path: PathBuf },
}

/// A library reference to write under the key a manuscript cites it by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CitedAs {
    /// The key as the manuscript cites it.
    pub key: String,
    pub item: ItemSelector,
}

pub use ibis_core::contract::change::{EntryFields, PersonName};

/// How a key is made from the first author's family name, the year and the
/// title, for an invented reference by Vale (2024), “Paper lanterns”.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KeyPattern {
    /// `vale2024paper`
    #[default]
    AuthorYearWord,
    /// `vale2024Paper`
    AuthorYearTitle,
    /// `valePaperLanterns2024`
    AuthorTitleYear,
    /// `vale2024`
    AuthorYear,
    /// `vale:2024`
    AuthorColonYear,
}

/// One reference's original BibTeX entry, with what it needs to stand alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryRequest {
    pub item: ItemSelector,
}

/// A reference's attachments: what each is and whether its text can be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutlineRequest {
    pub item: ItemSelector,
}

/// Zotero highlights and notes on a reference's attachments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HighlightsRequest {
    pub item: ItemSelector,
    /// The CSL style for each highlight's citation. Omitted uses APA.
    #[serde(default)]
    pub style: Option<String>,
    /// Where to start, as `next` in an earlier answer gave it. Omitted, the first.
    #[serde(default)]
    pub from: Option<u32>,
}

/// The text of an attachment `attachments` listed: at most five pages or 32 KiB,
/// each page marked. `next` in the answer gives the arguments that go on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadRequest {
    /// An attachment id from `attachments`.
    pub attachment: String,
    /// The first page, from 1; only when pages are known. Omitted, page 1.
    #[serde(default)]
    pub first_page: Option<u32>,
    /// The last page, at most four after the first.
    #[serde(default)]
    pub last_page: Option<u32>,
    /// Where to start within the first page, or within the text when pages
    /// are not known: a byte offset a `next` gave.
    #[serde(default)]
    pub offset: Option<usize>,
}

/// Short passages of an attachment that hold some words, with their pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindInRequest {
    /// An attachment id from `attachments`.
    pub attachment: String,
    /// Words to find in this order, ignoring case and line breaks.
    pub query: String,
    /// Compare a saved quotation with this edition, including approximate wording for review.
    #[serde(default)]
    pub quotation: bool,
}

/// Copyable quotation and citation from one reference's PDF attachment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuoteRequest {
    /// The attachment id from `attachments`. It identifies both the reference and the PDF.
    pub attachment: String,
    /// The words to quote, or `quote` from a `find` passage.
    #[schemars(length(min = 1, max = 1024))]
    pub quote: String,
    /// The physical PDF page, from 1, to choose a match when it occurs more than once.
    #[schemars(range(min = 1))]
    pub pdf_page: Option<u32>,
    /// A printed page supplied by the reader when the PDF's label is unknown.
    pub page: Option<String>,
    /// The next physical page, when the words run onto it from `pdf_page`.
    #[schemars(range(min = 2))]
    pub last_pdf_page: Option<u32>,
    /// The printed page of `last_pdf_page`, supplied by the reader when its label is unknown.
    pub last_page: Option<String>,
    /// The CSL style for the citation. Omitted uses APA.
    pub style: Option<String>,
    /// The citation fingerprint of a reference already selected by the caller.
    pub expected_cite: Option<Fingerprint>,
}

/// One page of a PDF attachment `attachments` listed, drawn as a PNG.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageImageRequest {
    /// An attachment id from `attachments`.
    pub attachment: String,
    /// The file's own page number, from 1.
    #[schemars(range(min = 1))]
    pub pdf_page: u32,
    /// The image's width in pixels, brought within 200 to 1600. Omitted, 800.
    #[serde(default)]
    pub width: Option<u32>,
}

/// A pack of references to hand to someone (#1953): a reading list page,
/// a `.bib` file and, when asked, the references' PDFs. The pack metadata
/// passes the share-safe filter. Attached PDFs are copied as they are,
/// including anything inside them. Without a destination the answer previews
/// the pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShareRequest {
    /// The references, in order; a repeated one is packed once. Omit with `document`.
    #[serde(default)]
    #[schemars(length(min = 1, max = 1000))]
    pub items: Vec<ItemSelector>,
    /// An absolute manuscript path. Use the keys it cites, in first-citation order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<PathBuf>,
    /// The CSL style the reading list is written in; omitted, APA.
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub output_locale: Option<String>,
    /// Add each reference's attached files, PDFs and any other type: those
    /// inside its library's folder or Zotero's folders, and elsewhere only
    /// when the person allows it. Links to files are never followed.
    #[serde(default)]
    pub pdfs: bool,
    /// Add the reference files a reference manager imports: `.bib`, RIS,
    /// CSL-JSON and CSV. Off, the pack is the reading list and any PDFs.
    #[serde(default = "crate::request::yes")]
    pub reference_files: bool,
    /// Make a source pack: add Sources.csv with what the last online checks
    /// found (Crossref updates, link status, Wayback snapshots and their
    /// dates), and fill a missing access date from the last check that found
    /// the link working. Reads only what is kept on this computer.
    #[serde(default)]
    pub sources: bool,
    /// Number the reading list and start each attached file's name with
    /// its reference's number there, so `03 Lee 2026 - Atlas.pdf` is the
    /// third reading.
    #[serde(default)]
    pub numbered: bool,
    /// Write a plain folder rather than one zip file.
    #[serde(default)]
    pub folder: bool,
    /// The zip file or folder to create, as an absolute path in a folder
    /// that exists. Nothing already there is ever replaced. Omitted, nothing
    /// is written.
    #[serde(default)]
    pub destination: Option<PathBuf>,
    /// The dialect of the pack's `.bib`. Omitted, the project's: biblatex
    /// when the manuscript or a library the references come from uses it,
    /// else classic BibTeX.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialect: Option<ibis_core::syntax::BibDialect>,
}

/// A pack and where it would go. A request never sends it: only a person can say yes, in the app or at a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SendRequest {
    /// The pack, as `pack` takes it. Its `destination` stays empty.
    pub pack: ShareRequest,
    /// The account's name, as `accounts` lists it.
    pub to: String,
}

/// A page of the style list: the curated styles first, then the rest by id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StylesRequest {
    /// Words from a style's title or id; every word must match.
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default = "default_styles_limit")]
    #[schemars(range(min = 1, max = 20_000))]
    pub limit: usize,
    #[serde(default)]
    pub offset: usize,
}
impl Default for StylesRequest {
    fn default() -> Self {
        Self {
            query: None,
            limit: default_styles_limit(),
            offset: 0,
        }
    }
}
fn default_styles_limit() -> usize {
    100
}

/// The `outputs` method takes no parameters.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutputsRequest {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AbilityRequest {
    /// The ability's name, such as its command.
    pub id: String,
    /// A saved project's name, or the path of a `.bib`, for an ability that takes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The references, for an ability that takes them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ItemSelector>,
    /// The document's absolute path, for an ability that reads one. It is never sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<PathBuf>,
    /// The DOI, private quotation and (on the command line) confirmation.
    /// Never accepted over the wire or serialized into a request.
    #[serde(skip)]
    pub(crate) quotation: Option<Box<crate::abilities::Quotation>>,
    /// A local file offered beside the document, kept behind the window’s offer.
    #[serde(skip)]
    pub(crate) second: Option<PathBuf>,
    /// The public address to check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Explicit permission to publish a copy if none exists.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub publish: bool,
    /// What the ability asks for, by name, such as `grant` for `grant-report`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub answers: std::collections::BTreeMap<String, String>,
    /// The `yes` of the change that was shown. Without it, a change is only shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yes: Option<ibis_core::contract::Fingerprint>,
    /// The pack, for an ability that sends one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<Box<SendRequest>>,
}

impl AbilityRequest {
    pub fn link(ability: &crate::abilities::Ability, url: String) -> Self {
        Self {
            url: Some(url),
            ..Self::of(ability.id)
        }
    }

    pub fn of(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            project: None,
            items: Vec::new(),
            document: None,
            quotation: None,
            second: None,
            url: None,
            publish: false,
            answers: Default::default(),
            yes: None,
            send: None,
        }
    }
}

/// What the `choices` method answers for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChoicesRequest {
    /// The app that asks, by the identifier this system gives it.
    #[serde(default)]
    pub app: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SchemaRequest {
    #[serde(default)]
    pub method: Option<Method>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CallRequest {
    pub method: Method,
    #[serde(default)]
    pub params: Value,
}

/// One citation key with the options typed after it, as the picker would add them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeyItem {
    pub key: String,
    #[serde(default)]
    pub locator: Option<Locator>,
    #[serde(default)]
    pub prefix: RichText,
    #[serde(default)]
    pub suffix: RichText,
    #[serde(default)]
    pub suppress_author: bool,
}
impl From<String> for KeyItem {
    fn from(key: String) -> Self {
        Self { key, ..Self::default() }
    }
}
impl From<&str> for KeyItem {
    fn from(key: &str) -> Self {
        key.to_owned().into()
    }
}

pub(crate) fn yes() -> bool {
    true
}

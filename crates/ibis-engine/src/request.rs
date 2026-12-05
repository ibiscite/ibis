//! Method parameters. File locations are headless/native input only and never
//! appear in method results or diagnostics; the app exposes a narrower surface.
use crate::Method;
use ibis_core::contract::{CitationForm, Fingerprint, ItemRef, LibraryId, Locator, OutputSpec, RichText};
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
    /// Read a locator typed at the end of the query (`smith p 45`) and search
    /// for the rest; the result says what was read so it can be undone.
    #[serde(default)]
    pub interpret_locator: bool,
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

/// Exact keys to look for in one project `.bib`, which stays out of the search
/// libraries. Reading it never writes to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectRequest {
    pub path: PathBuf,
    pub keys: Vec<String>,
}

/// One reference's original BibTeX entry, with what it needs to stand alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryRequest {
    pub item: ItemSelector,
}

/// A reference's attachments: what each is and whether its text can be read
/// (decision 0055).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutlineRequest {
    pub item: ItemSelector,
}

/// The text of an attachment `outline` listed: at most five pages or 32 KiB,
/// each page marked. `next` in the answer gives the arguments that go on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadRequest {
    /// An attachment id from `outline`.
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
    /// An attachment id from `outline`.
    pub attachment: String,
    /// Words to find in this order, ignoring case and line breaks.
    pub query: String,
}

/// Copyable quotation and citation from one reference's PDF attachment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuoteRequest {
    /// The attachment id from `outline`. It identifies both the reference and the PDF.
    pub attachment: String,
    /// The words to quote, or `quote` from a `find-in` passage.
    #[schemars(length(min = 1, max = 1024))]
    pub quote: String,
    /// The physical PDF page, from 1, to choose a match when it occurs more than once.
    #[schemars(range(min = 1))]
    pub pdf_page: Option<u32>,
    /// A printed page supplied by the reader when the PDF's label is unknown.
    pub page: Option<String>,
    /// The CSL style for the citation. Omitted uses APA.
    pub style: Option<String>,
    /// The citation fingerprint of a reference already selected by the caller.
    pub expected_cite: Option<Fingerprint>,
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
    /// Add each reference's PDFs, only those inside its library's folder or
    /// Zotero's storage.
    #[serde(default)]
    pub pdfs: bool,
    /// Write a plain folder rather than one zip file.
    #[serde(default)]
    pub folder: bool,
    /// The zip file or folder to create, as an absolute path in a folder
    /// that exists. Nothing already there is ever replaced. Omitted, nothing
    /// is written.
    #[serde(default)]
    pub destination: Option<PathBuf>,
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

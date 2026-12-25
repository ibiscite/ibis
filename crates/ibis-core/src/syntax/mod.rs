//! Key outputs over the shared citation contract. No front end resolves keys,
//! chooses a fallback form, or constructs clipboard text.

use std::collections::HashMap;

use crate::citable::{CitableFields, FieldProjection};
use crate::citation::{self, ItemSupport};
use crate::contract::*;

mod bibtex;
pub(crate) mod escape;
pub mod manuscript;
pub mod marker;
pub(crate) mod read;
mod render;
pub mod scannable;

/// What one selection may cite.
pub const MAX_CITATION_ITEMS: usize = 1_000;
/// What one document may cite.
pub const MAX_DOCUMENT_ITEMS: usize = 20_000;
pub const MAX_CITATION_BYTES: usize = 1024 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;

/// Which fields and text a `.bib` file is written with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BibDialect {
    /// Classic BibTeX, which natbib, BibTeX styles and pdfLaTeX read:
    /// `journal`, `year`, and maths, Greek and accents as TeX.
    Bibtex,
    /// biblatex for Biber: `journaltitle`, `date` and Unicode text.
    Biblatex,
}

impl BibDialect {
    /// The dialect a `bibtex` output names in its `command`, when it names one.
    pub fn of(output: &OutputSpec) -> Option<Self> {
        match output {
            OutputSpec::Key { syntax, command } if syntax == "bibtex" => match command.as_deref() {
                Some("bibtex") => Some(Self::Bibtex),
                Some("biblatex") => Some(Self::Biblatex),
                _ => None,
            },
            _ => None,
        }
    }

    /// The `bibtex` output written in this dialect.
    pub fn output(self) -> OutputSpec {
        OutputSpec::Key {
            syntax: "bibtex".into(),
            command: Some(
                match self {
                    Self::Bibtex => "bibtex",
                    Self::Biblatex => "biblatex",
                }
                .into(),
            ),
        }
    }
}

/// One `.bib` entry under `key` in `dialect`, by the same writer as every
/// BibTeX export. `None` when `key` is not a usable key.
pub fn bib_entry(dialect: BibDialect, key: &str, fields: &CitableFields) -> Option<String> {
    let mut out = Vec::new();
    bibtex::write_entry(&mut out, key, fields, dialect == BibDialect::Bibtex).ok()?;
    String::from_utf8(out).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldSupport {
    Native,
    /// Text is retained outside the citation rather than as a native field.
    Flattened,
    Unsupported,
    SingleItem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Escaping {
    Pandoc,
    Latex,
    Context,
    Typst,
    BareKeys,
    Json,
    Bibtex,
    Ris,
    /// Ibis's CSV template, RFC 4180 quoting.
    Csv,
    /// CITATION.cff: every value is written as a JSON string (a YAML scalar).
    Cff,
    DoiLinks,
    /// Org mode has no escape character: text that Org would read as markup is
    /// not carried, with a typed loss.
    Org,
    Myst,
    MultiMarkdown,
    AsciiDoc,
    Html,
    Liquid,
    /// A wiki page link: keys that would break the link are refused.
    WikiLink,
    CaywJson,
    /// Zotero's scannable markers: `syntax::scannable` checks their text itself.
    Scannable,
}

/// This table drives validation and field losses, rather than merely describing
/// the implementation. `SingleItem` never silently degrades a multi-item form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxCapabilities {
    /// The output's one stable id, as settings store it and `--format` takes it.
    pub id: &'static str,
    /// Its one name, in every front end.
    pub name: &'static str,
    /// What it writes for one reference whose key is `key`.
    pub example: Option<&'static str>,
    pub syntax: &'static str,
    pub command: Option<&'static str>,
    /// The command of the same syntax that writes the narrative form, when
    /// this command has none: a citation whose every reference is narrative
    /// is written with it.
    pub narrative: Option<&'static str>,
    /// It shares each reference's bibliographic metadata.
    pub exports_records: bool,
    /// It names Zotero items rather than citation keys, so it writes only
    /// references the engine read from Zotero (`syntax::scannable`).
    pub zotero_items: bool,
    pub forms: &'static [CitationForm],
    pub single_item_forms: &'static [CitationForm],
    pub locator: FieldSupport,
    /// Prefix placement depends on the citation form as well as the syntax.
    pub prefix: &'static [(CitationForm, FieldSupport)],
    pub suffix: FieldSupport,
    pub rich_text: FieldSupport,
    pub author_suppression: FieldSupport,
    pub escaping: Escaping,
}

impl SyntaxCapabilities {
    /// The output this entry writes, as a request names it.
    pub fn output(&self) -> OutputSpec {
        OutputSpec::Key {
            syntax: self.syntax.into(),
            command: self.command.map(str::to_owned),
        }
    }
    /// The forms one reference can be cited in, including a narrative form
    /// written by the sibling command.
    pub fn citable_forms(&self) -> Vec<CitationForm> {
        CitationForm::ALL
            .into_iter()
            .filter(|form| self.forms.contains(form) || *form == Narrative && self.narrative.is_some())
            .collect()
    }
    fn prefix_support(&self, form: CitationForm) -> FieldSupport {
        self.prefix
            .iter()
            .find_map(|(candidate, support)| (*candidate == form).then_some(*support))
            .unwrap_or(FieldSupport::Unsupported)
    }
}

use CitationForm::{Narrative, Normal, YearOnly};
use FieldSupport::{Flattened, Native, SingleItem, Unsupported};

pub const CAPABILITIES: [SyntaxCapabilities; 25] = [
    SyntaxCapabilities {
        id: "pandoc",
        name: "Pandoc",
        example: Some("[@key]"),
        syntax: "pandoc",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal, Narrative, YearOnly],
        single_item_forms: &[Narrative],
        locator: Native,
        prefix: &[(Normal, Native), (Narrative, Flattened), (YearOnly, Native)],
        suffix: Native,
        rich_text: Native,
        author_suppression: Native,
        escaping: Escaping::Pandoc,
    },
    // Better BibTeX's `format=pandoc`: no brackets when nothing needs them.
    SyntaxCapabilities {
        id: "pandoc-bare",
        name: "Pandoc without brackets",
        example: Some("@key"),
        syntax: "pandoc",
        command: Some("bare"),
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal, Narrative, YearOnly],
        single_item_forms: &[Narrative],
        locator: Native,
        prefix: &[(Normal, Native), (Narrative, Flattened), (YearOnly, Native)],
        suffix: Native,
        rich_text: Native,
        author_suppression: Native,
        escaping: Escaping::Pandoc,
    },
    SyntaxCapabilities {
        id: "autocite",
        name: "BibLaTeX \\autocite",
        example: Some("\\autocite{key}"),
        syntax: "biblatex",
        command: Some("autocite"),
        narrative: Some("textcite"),
        exports_records: false,
        zotero_items: false,
        forms: &[Normal, YearOnly],
        single_item_forms: &[YearOnly],
        locator: Native,
        prefix: &[(Normal, Native), (YearOnly, Native)],
        suffix: Native,
        rich_text: Native,
        author_suppression: SingleItem,
        escaping: Escaping::Latex,
    },
    SyntaxCapabilities {
        id: "parencite",
        name: "BibLaTeX \\parencite",
        example: Some("\\parencite{key}"),
        syntax: "biblatex",
        command: Some("parencite"),
        narrative: Some("textcite"),
        exports_records: false,
        zotero_items: false,
        forms: &[Normal, YearOnly],
        single_item_forms: &[YearOnly],
        locator: Native,
        prefix: &[(Normal, Native), (YearOnly, Native)],
        suffix: Native,
        rich_text: Native,
        author_suppression: SingleItem,
        escaping: Escaping::Latex,
    },
    SyntaxCapabilities {
        id: "textcite",
        name: "BibLaTeX \\textcite",
        example: Some("\\textcite{key}"),
        syntax: "biblatex",
        command: Some("textcite"),
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal, Narrative],
        single_item_forms: &[],
        locator: Native,
        prefix: &[(Normal, Native), (Narrative, Native)],
        suffix: Native,
        rich_text: Native,
        author_suppression: Unsupported,
        escaping: Escaping::Latex,
    },
    SyntaxCapabilities {
        id: "natbib",
        name: "natbib",
        example: Some("\\citep{key}"),
        syntax: "natbib",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal, Narrative, CitationForm::AuthorOnly, YearOnly],
        single_item_forms: &[Narrative, CitationForm::AuthorOnly, YearOnly],
        locator: SingleItem,
        prefix: &[
            (Normal, SingleItem),
            (Narrative, Flattened),
            (CitationForm::AuthorOnly, Flattened),
            (YearOnly, SingleItem),
        ],
        suffix: SingleItem,
        rich_text: Native,
        author_suppression: SingleItem,
        escaping: Escaping::Latex,
    },
    SyntaxCapabilities {
        id: "cite",
        name: "LaTeX \\cite",
        example: Some("\\cite{key}"),
        syntax: "latex",
        command: Some("cite"),
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Native,
        prefix: &[(Normal, Flattened)],
        suffix: Native,
        rich_text: Native,
        author_suppression: Unsupported,
        escaping: Escaping::Latex,
    },
    SyntaxCapabilities {
        id: "context",
        name: "ConTeXt",
        example: Some("\\cite[key]"),
        syntax: "context",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal, CitationForm::AuthorOnly, YearOnly, CitationForm::Full],
        single_item_forms: &[],
        // ConTeXt sorts a citation's keys, and its texts follow the sorted order.
        locator: SingleItem,
        prefix: &[
            (Normal, SingleItem),
            (CitationForm::AuthorOnly, SingleItem),
            (YearOnly, SingleItem),
            (CitationForm::Full, SingleItem),
        ],
        suffix: SingleItem,
        rich_text: Flattened,
        author_suppression: Unsupported,
        escaping: Escaping::Context,
    },
    SyntaxCapabilities {
        id: "typst",
        name: "Typst",
        example: Some("@key"),
        syntax: "typst",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[
            Normal,
            Narrative,
            CitationForm::AuthorOnly,
            YearOnly,
            CitationForm::Full,
        ],
        single_item_forms: &[],
        locator: Native,
        prefix: &[
            (Normal, Flattened),
            (Narrative, Flattened),
            (CitationForm::AuthorOnly, Flattened),
            (YearOnly, Flattened),
            (CitationForm::Full, Flattened),
        ],
        suffix: Native,
        rich_text: Native,
        author_suppression: Native,
        escaping: Escaping::Typst,
    },
    SyntaxCapabilities {
        id: "org-cite",
        name: "Org mode",
        example: Some("[cite:@key]"),
        syntax: "org-cite",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal, Narrative, CitationForm::AuthorOnly, YearOnly],
        single_item_forms: &[Narrative, CitationForm::AuthorOnly, YearOnly],
        locator: Native,
        prefix: &[
            (Normal, Native),
            (Narrative, Native),
            (CitationForm::AuthorOnly, Native),
            (YearOnly, Native),
        ],
        suffix: Native,
        rich_text: Flattened,
        author_suppression: SingleItem,
        escaping: Escaping::Org,
    },
    SyntaxCapabilities {
        id: "myst",
        name: "MyST",
        example: Some("{cite:p}`key`"),
        syntax: "myst",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal, Narrative],
        single_item_forms: &[],
        locator: Unsupported,
        prefix: &[(Normal, Unsupported), (Narrative, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::Myst,
    },
    SyntaxCapabilities {
        id: "multi-markdown",
        name: "MultiMarkdown",
        example: Some("[#key][]"),
        syntax: "multi-markdown",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Native,
        prefix: &[(Normal, Unsupported)],
        suffix: Native,
        rich_text: Flattened,
        author_suppression: Unsupported,
        escaping: Escaping::MultiMarkdown,
    },
    SyntaxCapabilities {
        id: "ascii-doc",
        name: "AsciiDoc",
        example: Some("cite:[key]"),
        syntax: "ascii-doc",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Native,
        prefix: &[(Normal, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::AsciiDoc,
    },
    SyntaxCapabilities {
        id: "jupyter",
        name: "Jupyter",
        example: Some("<cite data-cite=\"key\">key</cite>"),
        syntax: "jupyter",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Unsupported,
        prefix: &[(Normal, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::Html,
    },
    SyntaxCapabilities {
        id: "jekyll-scholar",
        name: "Jekyll Scholar",
        example: Some("{% cite key %}"),
        syntax: "jekyll-scholar",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: SingleItem,
        prefix: &[(Normal, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::Liquid,
    },
    SyntaxCapabilities {
        id: "wiki-link",
        name: "Wiki link",
        example: Some("[[@key]]"),
        syntax: "wiki-link",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Unsupported,
        prefix: &[(Normal, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::WikiLink,
    },
    SyntaxCapabilities {
        id: "cayw-json",
        name: "CAYW JSON",
        example: Some(r#"[{"citationKey":"key"}]"#),
        syntax: "cayw-json",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Native,
        prefix: &[(Normal, Native)],
        suffix: Native,
        rich_text: Flattened,
        author_suppression: Native,
        escaping: Escaping::CaywJson,
    },
    SyntaxCapabilities {
        id: "keys",
        name: "Keys only",
        example: Some("key"),
        syntax: "keys",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Unsupported,
        prefix: &[(Normal, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::BareKeys,
    },
    SyntaxCapabilities {
        id: "csl-json",
        name: "CSL-JSON",
        example: None,
        syntax: "csl-json",
        command: None,
        narrative: None,
        exports_records: true,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Unsupported,
        prefix: &[(Normal, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::Json,
    },
    SyntaxCapabilities {
        id: "bibtex",
        name: "BibTeX",
        example: None,
        syntax: "bibtex",
        command: None,
        narrative: None,
        exports_records: true,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Unsupported,
        prefix: &[(Normal, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::Bibtex,
    },
    SyntaxCapabilities {
        id: "ris",
        name: "RIS",
        example: None,
        syntax: "ris",
        command: None,
        narrative: None,
        exports_records: true,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Unsupported,
        prefix: &[(Normal, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::Ris,
    },
    SyntaxCapabilities {
        id: "csv",
        name: "CSV",
        example: None,
        syntax: "csv",
        command: None,
        narrative: None,
        exports_records: true,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Unsupported,
        prefix: &[(Normal, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::Csv,
    },
    SyntaxCapabilities {
        id: "citation-cff",
        name: "CITATION.cff",
        example: None,
        syntax: "citation-cff",
        command: None,
        narrative: None,
        exports_records: true,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Unsupported,
        prefix: &[(Normal, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::Cff,
    },
    SyntaxCapabilities {
        id: "doi-links",
        name: "DOI links",
        example: None,
        syntax: "doi-links",
        command: None,
        narrative: None,
        exports_records: true,
        zotero_items: false,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Unsupported,
        prefix: &[(Normal, Unsupported)],
        suffix: Unsupported,
        rich_text: Unsupported,
        author_suppression: Unsupported,
        escaping: Escaping::DoiLinks,
    },
    // Markers for Zotero's RTF and ODF Scan; tests cover the markers, not what
    // either scan makes of them. They name Zotero items, so `syntax::scannable`
    // writes them, not the key path.
    SyntaxCapabilities {
        id: "scannable-cite",
        name: "Zotero RTF/ODF Scan",
        example: Some("{ | Example, 2026 | | | zu:0:ABCD2345 }"),
        syntax: "scannable-cite",
        command: None,
        narrative: None,
        exports_records: false,
        zotero_items: true,
        forms: &[Normal],
        single_item_forms: &[],
        locator: Native,
        prefix: &[(Normal, Native)],
        suffix: Native,
        rich_text: Native,
        author_suppression: Native,
        escaping: Escaping::Scannable,
    },
];

pub fn capabilities(output: &OutputSpec) -> Result<&'static SyntaxCapabilities, CitationError> {
    let OutputSpec::Key { syntax, command } = output else {
        return Err(CitationError::UnsupportedOutput);
    };
    let command = match (syntax.as_str(), command.as_deref()) {
        ("biblatex", None) => Some("autocite"),
        ("latex", None) => Some("cite"),
        // The dialect a .bib is written in; one output either way.
        ("bibtex", Some("bibtex" | "biblatex")) => None,
        (_, command) => command,
    };
    CAPABILITIES
        .iter()
        .find(|entry| entry.syntax == syntax && entry.command == command)
        .ok_or(CitationError::UnsupportedOutput)
}

struct Pick<'a> {
    index: usize,
    item: &'a CitationItem,
    record: &'a Record,
    key: &'a str,
    form: CitationForm,
    suppress: bool,
    doi_link: Option<crate::citable::DoiLink>,
    ris: Option<String>,
}

/// The immutable snapshot is the complete resolution boundary. Engine callers
/// choose their newest snapshot atomically before invoking this pure method.
pub fn cite(snapshot: &Snapshot, request: &CitationRequest) -> Result<CitationResult, CitationError> {
    let project_fields: FieldProjection = match &request.output {
        OutputSpec::Key { syntax, .. } if syntax == "csv" => CitableFields::for_csv,
        _ => CitableFields::new,
    };
    cite_with_fields(snapshot, request, project_fields)
}

/// Render a key output with a caller's projection for exported metadata.
pub fn cite_with_fields(
    snapshot: &Snapshot,
    request: &CitationRequest,
    project_fields: FieldProjection,
) -> Result<CitationResult, CitationError> {
    let mut caps = capabilities(&request.output)?;
    // Markers name Zotero items, which only the engine can vouch for.
    if caps.zotero_items {
        return Err(CitationError::UnsupportedOutput);
    }
    // Narrative is its own command in some syntaxes (BibLaTeX's `\textcite`):
    // a citation that is narrative throughout is written with that command.
    if let Some(command) = caps.narrative
        && request
            .items
            .iter()
            .all(|item| item.form.unwrap_or(request.form) == Narrative)
    {
        caps = CAPABILITIES
            .iter()
            .find(|entry| entry.syntax == caps.syntax && entry.command == Some(command))
            .ok_or(CitationError::UnsupportedOutput)?;
    }
    let checked = citation::check(snapshot, None, request, |item| {
        let form = item.form.unwrap_or(request.form);
        ItemSupport {
            details: false,
            locator: item.locator.as_ref().is_none_or(|locator| {
                escape::locator_fits(caps.escaping, locator)
                    && !(caps.escaping == Escaping::Pandoc
                        && item.suffix.iter().any(|run| !run.text.trim().is_empty())
                        && locator.value.contains(['{', '}', '[', ']', '\\']))
            }),
            form: caps.forms.contains(&form)
                && (request.items.len() == 1 || !caps.single_item_forms.contains(&form))
                && !(item.suppress_author && matches!(form, Narrative | CitationForm::AuthorOnly | CitationForm::Full))
                // Natbib's numerical mode silently discards author-only postnotes.
                && !(caps.syntax == "natbib" && form == CitationForm::AuthorOnly
                    && (item.locator.is_some() || item.suffix.iter().any(|run| !run.text.trim().is_empty()))),
        }
    })?;
    let owners = key_owners(snapshot, caps);
    let mut outcomes = Vec::with_capacity(request.items.len());
    let mut picks = Vec::with_capacity(request.items.len());
    let mut losses = Vec::new();
    let mut warnings = Vec::new();
    let mut key_bytes = 0_usize;
    let mut link_bytes = 0_usize;
    let mut ris_bytes = 0_usize;
    let mut linked = std::collections::HashSet::new();
    // CSL-JSON keeps each record's source `id`, and two records from different
    // libraries can share one; an export naming both would be unreadable.
    let mut exported = HashMap::<String, &ItemRef>::new();
    for (index, item) in request.items.iter().enumerate() {
        if caps.exports_records
            && let Ok(record) = checked[index]
        {
            let project = if caps.syntax == "ris" {
                CitableFields::for_shared_file
            } else {
                project_fields
            };
            losses.extend(project(record.csl.to_map()).losses(index));
        }
        match checked[index].and_then(|record| resolve(record, item, request.form, caps, &owners, project_fields)) {
            Err(error) => outcomes.push(ItemOutcome::Refused { item: index, error }),
            Ok((record, key, form, mut doi_link)) => {
                let ris = if caps.syntax == "ris" && !linked.contains(&record.id) {
                    let fields = crate::citable::CitableFields::for_shared_file(record.csl.to_map());
                    let ris = match crate::ris::record(&fields) {
                        Ok(ris) => {
                            if ris.date_shortened {
                                losses.push(Loss { item: Some(index), field: LossField::PublicationDate, reason: LossReason::Flattened });
                            }
                            ris.text
                        }
                        Err(crate::ris::ExportError::AmbiguousName) => {
                            outcomes.push(ItemOutcome::Refused {
                                item: index,
                                error: CitationError::RisName,
                            });
                            continue;
                        }
                    };
                    linked.insert(&record.id);
                    ris_bytes = ris_bytes.saturating_add(ris.len());
                    if ris_bytes > MAX_OUTPUT_BYTES {
                        return Err(CitationError::OutputTooLarge);
                    }
                    Some(ris)
                } else {
                    None
                };
                if let Some(link) = &doi_link {
                    if linked.insert(&record.id) {
                        link_bytes += link.as_str().len() + usize::from(link_bytes != 0);
                    } else {
                        doi_link = None;
                    }
                }
                if link_bytes > MAX_OUTPUT_BYTES {
                    return Err(CitationError::OutputTooLarge);
                }
                warnings.extend(record.warnings.iter().map(|code| CitationWarning {
                    item: index,
                    code: *code,
                }));
                // A MyST role and a ConTeXt `\cite` apply one form to every key they contain.
                if matches!(caps.syntax, "myst" | "context")
                    && picks.first().is_some_and(|first: &Pick<'_>| first.form != form)
                {
                    outcomes.push(ItemOutcome::Refused {
                        item: index,
                        error: CitationError::UnsupportedForm,
                    });
                    continue;
                }
                key_bytes = key_bytes.saturating_add(key.len());
                if key_bytes > MAX_CITATION_BYTES {
                    return Err(CitationError::InvalidKey);
                }
                let supports = |support| support == Native || support == SingleItem && request.items.len() == 1;
                let prefix = if escape::carries(caps.escaping, &item.prefix, false) {
                    caps.prefix_support(form)
                } else {
                    Unsupported
                };
                let suffix = if escape::carries(caps.escaping, &item.suffix, true) {
                    caps.suffix
                } else {
                    Unsupported
                };
                if caps.rich_text == Flattened
                    && [(&item.prefix, prefix), (&item.suffix, suffix)]
                        .into_iter()
                        .any(|(runs, support)| {
                            supports(support)
                                && runs
                                    .iter()
                                    .any(|run| run.italic || run.bold || run.script != Script::Normal)
                        })
                {
                    losses.push(Loss {
                        item: Some(index),
                        field: LossField::RichText,
                        reason: LossReason::Flattened,
                    });
                }
                for (field, present, support) in [
                    (LossField::Locator, item.locator.is_some(), caps.locator),
                    (LossField::Prefix, !item.prefix.is_empty(), prefix),
                    (LossField::Suffix, !item.suffix.is_empty(), suffix),
                    (
                        LossField::AuthorSuppression,
                        item.suppress_author,
                        caps.author_suppression,
                    ),
                ] {
                    if present && !supports(support) {
                        losses.push(Loss {
                            item: Some(index),
                            field,
                            reason: if support == Flattened {
                                LossReason::Flattened
                            } else {
                                LossReason::Unsupported
                            },
                        });
                    }
                }
                if caps.escaping == Escaping::Pandoc
                    && item
                        .prefix
                        .iter()
                        .chain(&item.suffix)
                        .any(|run| run.script != Script::Normal && run.text.chars().any(char::is_whitespace))
                {
                    losses.push(Loss {
                        item: Some(index),
                        field: LossField::RichText,
                        reason: LossReason::Flattened,
                    });
                }
                // An export's id is its key, so two records with one key
                // could not both be read back.
                if caps.syntax == "csl-json" && *exported.entry(key.to_owned()).or_insert(&record.id) != &record.id {
                    outcomes.push(ItemOutcome::Refused {
                        item: index,
                        error: CitationError::AmbiguousKey,
                    });
                    continue;
                }
                picks.push(Pick {
                    index,
                    item,
                    record,
                    key,
                    form,
                    suppress: item.suppress_author && supports(caps.author_suppression) || form == YearOnly,
                    doi_link,
                    ris,
                });
                outcomes.push(ItemOutcome::Rendered { item: index });
            }
        }
    }
    // Without a named dialect a .bib is classic BibTeX; the engine names one
    // from the project before it cites.
    let dialect = BibDialect::of(&request.output).unwrap_or(BibDialect::Bibtex);
    let display = render::display(caps, &picks, request.items.len(), project_fields, dialect)?;
    let text = render::flatten(&display);
    if text.len() > MAX_OUTPUT_BYTES {
        return Err(CitationError::OutputTooLarge);
    }
    Ok(CitationResult::new(text, None, None, display, outcomes, losses, vec![]).with_warnings(warnings))
}

fn owner_key<'a>(key: &'a str, caps: &SyntaxCapabilities) -> std::borrow::Cow<'a, str> {
    if caps.syntax == "bibtex" {
        std::borrow::Cow::Owned(key.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(key)
    }
}

fn key_owners<'a>(
    snapshot: &'a Snapshot,
    caps: &SyntaxCapabilities,
) -> HashMap<std::borrow::Cow<'a, str>, Option<&'a Record>> {
    let mut owners: HashMap<_, Option<&Record>> = HashMap::new();
    for object in snapshot.objects() {
        if let LibraryObject::Record(record) = &object.object {
            // Record files contain current keys; manuscript markers use library aliases too.
            let aliases = if caps.exports_records {
                &[]
            } else {
                record.aliases.as_slice()
            };
            for key in record
                .citation_keys
                .iter()
                .map(|key| key.value.as_str())
                .chain(aliases.iter().map(String::as_str))
            {
                owners
                    .entry(owner_key(key, caps))
                    .and_modify(|owner| {
                        if owner.is_some_and(|owner| {
                            owner.id != record.id && (caps.exports_records || !owner.same_work_as(record, key))
                        }) {
                            *owner = None;
                        }
                    })
                    .or_insert(Some(record));
            }
        }
    }
    owners
}

fn resolve<'a>(
    record: &'a Record,
    item: &CitationItem,
    default_form: CitationForm,
    caps: &SyntaxCapabilities,
    owners: &HashMap<std::borrow::Cow<'_, str>, Option<&Record>>,
    project_fields: FieldProjection,
) -> Result<(&'a Record, &'a str, CitationForm, Option<crate::citable::DoiLink>), CitationError> {
    let form = item.form.unwrap_or(default_form);
    let mut doi_link = None;
    let key = if caps.syntax == "doi-links" {
        // DOI links identify the work without needing a citation key.
        doi_link = Some(
            project_fields(record.csl.to_map())
                .doi()
                .cloned()
                .ok_or(CitationError::MissingDoi)?,
        );
        record.id.key.as_str()
    } else if caps.syntax == "ris" {
        ""
    } else if caps.syntax == "csv" {
        if crate::csv::record(&project_fields(record.csl.to_map())).is_none() {
            return Err(CitationError::UnsupportedOutput);
        }
        ""
    } else if caps.syntax == "citation-cff" {
        if !crate::cff::writable(&project_fields(record.csl.to_map())) {
            return Err(CitationError::UnsupportedOutput);
        }
        ""
    } else {
        let key = record
            .citation_key()
            .map_err(|error| match error {
                ModelError::ConflictingCitationKeys => CitationError::ConflictingKey,
                _ => CitationError::InvalidKey,
            })?
            .ok_or(CitationError::MissingKey)?;
        if !matches!(owners.get(&*owner_key(key, caps)), Some(Some(_))) {
            return Err(CitationError::AmbiguousKey);
        }
        if key.is_empty()
            || key.len() > 64 * 1024
            || key
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || matches!(c, ',' | '{' | '}'))
            || caps.syntax == "bibtex" && !bibtex::valid_key(key)
            || caps.escaping == Escaping::Latex && key.contains(['%', '#', '\\', '~', '^', '$', '&'])
            || !escape::key_fits(caps.escaping, key)
        {
            return Err(CitationError::InvalidKey);
        }
        key
    };
    if item
        .prefix
        .iter()
        .chain(&item.suffix)
        .any(|run| run.text.chars().any(char::is_control))
    {
        return Err(CitationError::InvalidRichText);
    }
    Ok((record, key, form, doi_link))
}

//! Every output Ibis writes, each with one id and one name in every front end:
//! key citations, text templates, and the common styles of the bundled catalogue. The command line's `--format`,
//! MCP's `format`, the app's format menu and its settings all read this list;
//! none keeps its own.
use ibis_core::contract::{CitationForm, EngineError, ErrorCode, ErrorReason, OutputSpec};
use ibis_core::syntax::CAPABILITIES;
use ibis_core::template::{MAX_TEMPLATE_BYTES, Template};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::LazyLock;

/// What a citation is written in when nothing names an output: one style
/// for the command line, MCP and the picker, defined in the contract.
pub use ibis_core::contract::DEFAULT_STYLE;
/// The key syntax an app Ibis does not list takes.
pub const UNLISTED_APP_KEYS: &str = "pandoc";
pub(crate) const READING_LIST: &str = "reading-list";

/// One output, as the `outputs` method lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OutputInfo {
    /// Stable: settings store it, `--format` and MCP's `format` take it, and
    /// `{"kind":"preset","name":ID}` names it in a request.
    pub id: String,
    /// The one name every front end shows, short enough for "APA · Word".
    pub name: String,
    /// A style's full title, shown only as the quiet detail beside the name;
    /// none when it is the name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// What it writes for one invented reference: the key `key`, or for a
    /// style an article by A. García (2021).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    /// The output a request names for it.
    pub output: OutputSpec,
    /// The forms one reference can be cited in.
    pub forms: Vec<CitationForm>,
    /// It shares reference metadata rather than a citation; private fields
    /// never leave, and agents are not offered it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exports_records: bool,
    /// It writes reference entries, never in-text citations: a numbered
    /// style cannot number one citation alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub entries: bool,
    /// It names Zotero items, so it writes only references read from Zotero
    /// and refuses any other (markers for the RTF/ODF Scan add-on).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub zotero_items: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OutputsResult {
    /// The key outputs first, then the common styles, most used first.
    pub outputs: Vec<OutputInfo>,
    /// The id used when nothing names an output.
    pub default: String,
}

/// What each common style writes for the invented article in
/// [`OutputInfo::example`]; checked against the formatter by
/// `tests/outputs.rs`. A style missing here has no example.
const STYLE_EXAMPLES: [(&str, &str); 13] = [
    ("apa", "(García, 2021)"),
    ("chicago-author-date", "(García 2021)"),
    (
        "chicago-notes-bibliography",
        "Ana García, “Synthetic Sleep Study,” Journal of Tests 4 (2021).",
    ),
    ("modern-language-association", "(García)"),
    ("harvard-cite-them-right", "(García, 2021)"),
    (
        "ieee",
        "A. García, “Synthetic sleep study,” Journal of Tests, vol. 4, 2021.",
    ),
    (
        "vancouver-nlm",
        "García A. Synthetic sleep study. Journal of Tests. 2021;4.",
    ),
    (
        "nature",
        "García, A. Synthetic sleep study. Journal of Tests 4, (2021).",
    ),
    (
        "american-medical-association",
        "García A. Synthetic sleep study. Journal of Tests. 2021;4.",
    ),
    (
        "american-chemical-society",
        "García, A. Synthetic Sleep Study. Journal of Tests 2021, 4.",
    ),
    (
        "china-national-standard-gb-t-7714-2025-numeric",
        "García A. Synthetic sleep study[J]. Journal of Tests，2021，4.",
    ),
    ("china-national-standard-gb-t-7714-2025-author-date", "（García，2021）"),
    (
        "china-national-standard-gb-t-7714-2025-note",
        "García A. Synthetic sleep study[J]. Journal of Tests，2021，4.",
    ),
];

const BUILT_INS: &[(&str, &str, &str)] = &[
    (
        "markdown-link",
        include_str!("templates/markdown-link.txt"),
        "[Synthetic sleep study](https://example.org/study)",
    ),
    ("url", include_str!("templates/url.txt"), "https://example.org/study"),
    (
        "wikipedia",
        include_str!("templates/wikipedia.txt"),
        "{{cite journal |last1=García |first1=Ana |title=Synthetic sleep study |journal=Journal of Tests |date=2021 |volume=4 |url=https://example.org/study}}",
    ),
    (
        "wikipedia-cite-q",
        include_str!("templates/wikipedia-cite-q.txt"),
        "{{Cite Q|Q999900001}}",
    ),
    (
        "wikipedia-ref",
        include_str!("templates/wikipedia-ref.txt"),
        "<ref name=\"García2021\">{{cite journal |last1=García |first1=Ana |title=Synthetic sleep study |journal=Journal of Tests |date=2021 |volume=4 |url=https://example.org/study}}</ref>",
    ),
    (
        "wikipedia-sfn",
        include_str!("templates/wikipedia-sfn.txt"),
        "{{sfn|García|2021}}",
    ),
    (
        "developer",
        include_str!("templates/developer.txt"),
        "Synthetic sleep study, Ana García (2021) <https://example.org/study>",
    ),
];

static TEMPLATES: LazyLock<BTreeMap<String, Template>> = LazyLock::new(|| {
    let mut templates: BTreeMap<_, _> = BUILT_INS
        .iter()
        .filter_map(|(id, source, _)| Some(((*id).into(), Template::parse(source)?)))
        .collect();
    let Some(config) = crate::identity::config_dir() else {
        return templates;
    };
    let Ok(entries) = std::fs::read_dir(config.join("com.ibiscite.ibis/templates")) else {
        return templates;
    };
    for entry in entries.take(256).flatten() {
        let path = entry.path();
        let Some(id) = path.file_stem().and_then(|id| id.to_str()) else {
            continue;
        };
        if path.extension().and_then(|ext| ext.to_str()) != Some("txt")
            || !ibis_sources::adapter::valid_name(id)
            || templates.contains_key(id)
            || CAPABILITIES.iter().any(|caps| caps.id == id)
            || ibis_csl::curated().is_ok_and(|styles| styles.iter().any(|style| style.id() == id))
            || !entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else { continue };
        let mut text = String::new();
        if file
            .take(MAX_TEMPLATE_BYTES as u64 + 1)
            .read_to_string(&mut text)
            .is_ok()
            && let Some(template) = Template::parse(&text)
        {
            templates.insert(id.into(), template);
        }
    }
    templates
});

static OUTPUTS: LazyLock<Vec<OutputInfo>> = LazyLock::new(|| {
    let keys = CAPABILITIES.iter().map(|caps| OutputInfo {
        id: caps.id.to_owned(),
        name: caps.name.to_owned(),
        description: None,
        example: caps.example.map(str::to_owned),
        output: caps.output(),
        forms: caps.citable_forms(),
        exports_records: caps.exports_records,
        entries: false,
        zotero_items: caps.zotero_items,
    });
    // A style the bundle cannot describe is left out rather than listed
    // with forms it may not have; the key outputs never depend on it.
    let curated = ibis_csl::curated().unwrap_or_default();
    let ids: Vec<_> = curated.iter().map(|style| style.id()).collect();
    let described = ibis_csl::describe_styles(&ids);
    let styles = curated.iter().zip(described).filter_map(|(style, described)| {
        let id = style.id();
        let (forms, entries) = described?;
        Some(OutputInfo {
            id: id.to_owned(),
            name: style.name().to_owned(),
            // A title that is the name again ("IEEE") adds nothing.
            description: (style.title() != style.name()).then(|| style.title().to_owned()),
            example: STYLE_EXAMPLES
                .iter()
                .find(|(listed, _)| *listed == id)
                .map(|(_, example)| (*example).to_owned()),
            output: OutputSpec::Csl { style: id.to_owned() },
            forms,
            exports_records: false,
            entries,
            zotero_items: false,
        })
    });
    let templates = TEMPLATES.iter().map(|(id, template)| OutputInfo {
        id: id.clone(),
        name: template.name.clone(),
        description: None,
        example: BUILT_INS
            .iter()
            .find(|(builtin, ..)| *builtin == id)
            .map(|(_, _, example)| (*example).into()),
        output: OutputSpec::Template { name: id.clone() },
        forms: vec![CitationForm::Normal],
        exports_records: false,
        entries: false,
        zotero_items: false,
    });
    let reading_list = OutputInfo {
        id: READING_LIST.into(),
        name: crate::catalogue::text("app-share-page-title", None, &[]).unwrap_or_else(|| READING_LIST.into()),
        description: None,
        example: None,
        output: OutputSpec::Preset {
            name: READING_LIST.into(),
        },
        forms: vec![CitationForm::Normal],
        exports_records: true,
        entries: false,
        zotero_items: false,
    };
    keys.chain(templates).chain(styles).chain([reading_list]).collect()
});

/// Every output, the key outputs first.
pub fn outputs() -> &'static [OutputInfo] {
    &OUTPUTS
}

/// Each output's id and name, in the order of [`outputs`], without reading
/// any style's rules. Listing the forms of the common styles unpacks most of
/// the catalogue, so a command line that only checks `--format` uses this.
pub fn choices() -> Vec<(String, String)> {
    let keys = CAPABILITIES
        .iter()
        .map(|caps| (caps.id.to_owned(), caps.name.to_owned()));
    let templates = TEMPLATES
        .iter()
        .map(|(id, template)| (id.clone(), template.name.clone()));
    let curated = ibis_csl::curated().unwrap_or_default();
    let styles = curated
        .iter()
        .map(|style| (style.id().to_owned(), style.name().to_owned()));
    let reading_list = (
        READING_LIST.to_owned(),
        crate::catalogue::text("app-share-page-title", None, &[]).unwrap_or_else(|| READING_LIST.into()),
    );
    keys.chain(templates).chain(styles).chain([reading_list]).collect()
}

/// Bundled entries and the person's installed CSL styles.
pub fn offered() -> impl Iterator<Item = Cow<'static, OutputInfo>> {
    outputs()
        .iter()
        .map(Cow::Borrowed)
        .chain(installed_styles().into_iter().map(Cow::Owned))
}

/// An installed style's file identity is for storage, never a display name.
pub fn is_custom_style(id: &str) -> bool {
    crate::settings::custom_styles::valid(id)
}

/// The installed styles for the document style menu.
pub fn installed_styles() -> Vec<OutputInfo> {
    crate::settings::custom_styles::list()
}

/// The list as the `outputs` method returns it.
pub fn list() -> OutputsResult {
    OutputsResult {
        outputs: offered().map(Cow::into_owned).collect(),
        default: DEFAULT_STYLE.to_owned(),
    }
}

/// The output with this id.
pub fn find(id: &str) -> Option<Cow<'static, OutputInfo>> {
    outputs()
        .iter()
        .find(|output| output.id == id)
        .map(Cow::Borrowed)
        .or_else(|| crate::settings::custom_styles::info(id).map(Cow::Owned))
        .or_else(|| {
            let title = ibis_csl::style_title(id).ok()?;
            let style = ibis_csl::ResolvedOutput::new(id, None).ok()?;
            Some(Cow::Owned(OutputInfo {
                id: id.into(),
                name: title.into(),
                description: None,
                example: None,
                output: OutputSpec::Csl { style: id.into() },
                forms: style.forms(),
                exports_records: false,
                entries: style.writes_entries(),
                zotero_items: false,
            }))
        })
}

/// Search results are metadata only. Load a style's rules when it is chosen.
pub(crate) fn search_styles(query: &str) -> impl Iterator<Item = ibis_csl::StyleEntry> {
    (!query.trim().is_empty())
        .then(|| ibis_csl::styles(query, 60, 0).ok())
        .flatten()
        .into_iter()
        .flat_map(|page| page.styles)
}

/// Only an absent preference asks for the default. Keep an unavailable
/// choice out of the catalogue, but carry its id to the formatter so the
/// request is refused instead of silently changing the citation.
pub fn or_default(id: Option<&str>) -> Cow<'static, OutputInfo> {
    let id = id.unwrap_or(DEFAULT_STYLE);
    find(id).unwrap_or_else(|| {
        Cow::Owned(OutputInfo {
            id: id.into(),
            name: id.into(),
            description: None,
            example: None,
            output: OutputSpec::Csl { style: id.into() },
            forms: Vec::new(),
            exports_records: false,
            entries: false,
            zotero_items: false,
        })
    })
}

/// A key syntax or template is not a document style. An unavailable
/// document style still names the one the person chose.
pub fn document_style(saved: &crate::settings::Settings) -> String {
    match crate::format::documents(saved).output {
        OutputSpec::Csl { style } => style,
        _ => DEFAULT_STYLE.into(),
    }
}

/// What Ibis cites in until the person chooses something.
pub(crate) fn usual() -> OutputSpec {
    OutputSpec::Csl {
        style: ibis_core::contract::DEFAULT_STYLE.to_owned(),
    }
}

/// The entry that writes `output`, so a front end can say its name.
pub fn named(output: &OutputSpec) -> Option<Cow<'static, OutputInfo>> {
    let output = resolve(output).ok()?;
    if let OutputSpec::Csl { style } = &output {
        return find(style);
    }
    let caps = ibis_core::syntax::capabilities(&output).ok();
    outputs()
        .iter()
        .find(|entry| match caps {
            Some(caps) => entry.id == caps.id,
            None => entry.output == output,
        })
        .map(Cow::Borrowed)
}

/// The output a request means: a preset becomes its entry's own output, and
/// any other output is already one.
pub fn resolve(output: &OutputSpec) -> Result<OutputSpec, EngineError> {
    match output {
        OutputSpec::Preset { name } => find(name)
            .map(|entry| entry.output.clone())
            .ok_or_else(|| EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownOutput)),
        OutputSpec::Template { name } if !TEMPLATES.contains_key(name) => {
            Err(EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownOutput))
        }
        output => Ok(output.clone()),
    }
}

/// Resolution is shared by all clients, previews, examples and re-citing.
pub(crate) struct ResolvedRequest {
    pub request: ibis_core::contract::CitationRequest,
    pub formatted: Option<ibis_csl::ResolvedOutput>,
}
pub(crate) fn resolve_request(request: &ibis_core::contract::CitationRequest) -> Result<ResolvedRequest, EngineError> {
    let output = resolve(&request.output)?;
    // Language tags are data, not processor options or operating-system defaults.
    for language in [request.input_language.as_deref(), request.output_locale.as_deref()]
        .into_iter()
        .flatten()
    {
        if language.is_empty()
            || language.len() > 63
            || !language.split('-').enumerate().all(|(index, part)| {
                !part.is_empty()
                    && part.len() <= 8
                    && part
                        .bytes()
                        .all(|byte| byte.is_ascii_alphabetic() || index > 0 && byte.is_ascii_digit())
            })
        {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownLocale));
        }
    }
    let reading_list = matches!(&output, OutputSpec::Preset { name } if name == READING_LIST);
    let formatted_style = match &output {
        OutputSpec::Csl { style } => Some(style.as_str()),
        OutputSpec::Preset { .. } if reading_list => Some(DEFAULT_STYLE),
        OutputSpec::Key { .. } => {
            ibis_core::syntax::capabilities(&output)
                .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownOutput))?;
            None
        }
        OutputSpec::Template { .. } => None,
        OutputSpec::Preset { .. } => return Err(ErrorCode::Internal.into()),
    };
    let formatted = formatted_style
        .map(|style| {
            crate::settings::custom_styles::resolve(style, request.output_locale.as_deref())
                .map_err(crate::service::formatting::formatter_error)
        })
        .transpose()?;
    let form = if reading_list {
        CitationForm::BibliographyOnly
    } else {
        request.form
    };
    Ok(ResolvedRequest {
        request: ibis_core::contract::CitationRequest {
            output,
            form,
            ..request.clone()
        },
        formatted,
    })
}

pub(crate) fn template(id: &str) -> Option<&'static Template> {
    TEMPLATES.get(id)
}

/// Up to `limit` bundled style ids whose title or id holds every word of
/// `query`, most useful first: the styles to suggest for a name that is none.
pub fn close_styles(query: &str, limit: usize) -> Vec<String> {
    ibis_csl::styles(query, limit, 0)
        .map(|page| page.styles.into_iter().map(|entry| entry.id).collect())
        .unwrap_or_default()
}

//! The pinned CSL styles and locales. One compressed bundle sits in the binary
//! and only what a request names is unpacked, so the bundle costs disk, not
//! memory. `scripts/csl-bundle.mjs` writes it; a test checks every file's hash.
use crate::FormatError;
use schemars::JsonSchema;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::{Arc, LazyLock, Mutex};

const BUNDLE: &[u8] = include_bytes!("../vendor/csl-bundle.bin");
const MAGIC: &[u8] = b"IBISCSL1";
/// The largest frame this format writes. The bundle is trusted; a bad build
/// still fails as `Runtime` instead of allocating what a corrupt header asks for.
const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "UpstreamRelease")]
pub struct Release {
    pub repo: String,
    pub tag: String,
    pub commit: String,
}

#[derive(Deserialize)]
struct Releases {
    styles: Release,
    locales: Release,
}

#[derive(Deserialize)]
struct Header {
    releases: Releases,
    blocks: Vec<(usize, usize, usize)>,
    locales: Vec<LocaleRow>,
    primary: BTreeMap<String, String>,
    renames: BTreeMap<String, String>,
    curated: Vec<Curated>,
}

/// A common style: its id, the style's full title, and its one short name.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Curated(pub String, pub String, pub String);
impl Curated {
    pub fn id(&self) -> &str {
        &self.0
    }
    /// The full title, as the style list shows it.
    pub fn title(&self) -> &str {
        &self.1
    }
    /// The short name every front end shows.
    pub fn name(&self) -> &str {
        &self.2
    }
}

#[derive(Deserialize)]
struct LocaleRow(String, String, String, usize, usize, usize);

#[derive(Deserialize)]
struct StyleRow {
    id: String,
    title: String,
    updated: String,
    parent: Option<String>,
    locale: Option<String>,
    format: Option<String>,
    fields: Vec<String>,
    #[cfg_attr(not(test), expect(dead_code, reason = "only the bundle's own test reads every file"))]
    block: usize,
    #[cfg_attr(not(test), expect(dead_code, reason = "only the bundle's own test reads every file"))]
    offset: usize,
    #[cfg_attr(not(test), expect(dead_code, reason = "only the bundle's own test reads every file"))]
    length: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "StyleInfo")]
pub struct StyleEntry {
    pub id: String,
    pub title: String,
    /// The style's own last-changed date: its only version marker.
    pub updated: String,
    /// One of the styles offered first.
    pub curated: bool,
    /// The independent style whose rules this one uses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The language this style is written in unless a request names another.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_locale: Option<String>,
    /// CSL's citation format, such as `author-date`, `numeric` or `note`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "LocaleInfo")]
pub struct LocaleEntry {
    pub tag: String,
    pub native: String,
    pub english: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "StylesResult")]
pub struct StylePage {
    pub styles: Vec<StyleEntry>,
    /// How many styles match the request, beyond this page.
    pub total: usize,
    /// Every language a style can be written in.
    pub locales: Vec<LocaleEntry>,
    /// Styles change only with an Ibis release; these say which release.
    pub styles_release: Release,
    pub locales_release: Release,
}

/// A style ready for the processor: its own identity, and the rules to run.
#[derive(Debug, Clone)]
pub(crate) struct Resolved {
    /// The id asked for, after renames.
    pub id: String,
    /// The independent style whose XML this is.
    pub rules: String,
    pub xml: Arc<str>,
    pub traits: crate::input::StyleTraits,
    /// A dependent style's own default language, which replaces its parent's.
    pub forced_locale: Option<String>,
    /// What the output uses unless the request names a language.
    pub language: String,
    /// Its titles are written in sentence case, with capitalized subtitles.
    pub sentence_titles: bool,
    /// Author only, year only and narrative were checked against Zotero for
    /// these rules; elsewhere they are refused until each style's output is verified.
    pub verified_forms: bool,
}

static HEADER: LazyLock<Result<Header, FormatError>> = LazyLock::new(|| {
    let (header, _, _) = sections()?;
    serde_json::from_slice(&unpack(header)?).map_err(|_| FormatError::Runtime)
});
static SEARCH_ROWS: LazyLock<Result<Vec<StyleRow>, FormatError>> = LazyLock::new(rows);
/// One warm style: a preview typed repeatedly never unpacks it twice.
static LAST: Mutex<Option<Arc<Resolved>>> = Mutex::new(None);

fn header() -> Result<&'static Header, FormatError> {
    HEADER.as_ref().map_err(|error| *error)
}

type Frames = (&'static [u8], &'static [u8], &'static [u8]);

fn sections() -> Result<Frames, FormatError> {
    let tail = BUNDLE.strip_prefix(MAGIC).ok_or(FormatError::Runtime)?;
    let (lengths, tail) = tail.split_at_checked(8).ok_or(FormatError::Runtime)?;
    let length = |range: std::ops::Range<usize>| {
        lengths
            .get(range)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes)
            .map(|length| length as usize)
            .ok_or(FormatError::Runtime)
    };
    let (header, tail) = tail.split_at_checked(length(0..4)?).ok_or(FormatError::Runtime)?;
    let (rows, blocks) = tail.split_at_checked(length(4..8)?).ok_or(FormatError::Runtime)?;
    Ok((header, rows, blocks))
}

fn unpack(frame: &[u8]) -> Result<Vec<u8>, FormatError> {
    let decoder = ruzstd::decoding::StreamingDecoder::new(frame).map_err(|_| FormatError::Runtime)?;
    let mut bytes = Vec::new();
    decoder
        .take(MAX_FRAME_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| FormatError::Runtime)?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(FormatError::Runtime);
    }
    Ok(bytes)
}

fn file(block: usize, offset: usize, length: usize) -> Result<String, FormatError> {
    file_in(block, offset, length, &mut None)
}

/// The block unpacked last, kept so the next style in it needs no unpacking.
/// Only one is kept: each is about a megabyte.
type Unpacked = Option<(usize, Vec<u8>)>;

fn file_in(block: usize, offset: usize, length: usize, unpacked: &mut Unpacked) -> Result<String, FormatError> {
    let bytes = match unpacked {
        Some((kept, bytes)) if *kept == block => bytes,
        _ => {
            *unpacked = None;
            let (_, _, blocks) = sections()?;
            let &(start, compressed, _) = header()?.blocks.get(block).ok_or(FormatError::Runtime)?;
            let frame = blocks
                .get(start..start.saturating_add(compressed))
                .ok_or(FormatError::Runtime)?;
            &mut unpacked.insert((block, unpack(frame)?)).1
        }
    };
    let end = offset.checked_add(length).ok_or(FormatError::Runtime)?;
    let bytes = bytes.get(offset..end).ok_or(FormatError::Runtime)?;
    String::from_utf8(bytes.to_vec()).map_err(|_| FormatError::Runtime)
}

fn rows() -> Result<Vec<StyleRow>, FormatError> {
    let (_, rows, _) = sections()?;
    serde_json::from_slice(&unpack(rows)?).map_err(|_| FormatError::Runtime)
}

/// The style's current id. A name typed by a person ("APA", "Chicago author date") is
/// read as the id it spells: lower case, with hyphens for spaces.
fn renamed(id: &str) -> Result<String, FormatError> {
    let renames = &header()?.renames;
    let spelled = id
        .trim()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    Ok(renames
        .get(id)
        .or_else(|| renames.get(&spelled))
        .cloned()
        .unwrap_or(spelled))
}

/// Zotero's list of styles that capitalize the first word of subtitles, read
/// from its `style.js`, for a style or its parent.
fn sentence_titles(id: &str) -> bool {
    let named = |name: &str| id == name || id.strip_prefix(name).is_some_and(|rest| rest.starts_with('-'));
    named("apa") || named("academy-of-management") || id.starts_with("freshwater-science")
}

/// What finding one style needs: borrowed, and skipping titles, so a lookup
/// costs about a megabyte instead of a copy of the whole list.
#[derive(Deserialize)]
struct Lookup<'a>(
    #[serde(borrow)] &'a str,
    IgnoredAny,
    IgnoredAny,
    #[serde(borrow)] Option<&'a str>,
    #[serde(borrow)] Option<&'a str>,
    IgnoredAny,
    IgnoredAny,
    usize,
    usize,
    usize,
);

/// A style by id, following its rename and its parent. Unknown is `UnsupportedStyle`.
pub(crate) fn resolve(id: &str) -> Result<Arc<Resolved>, FormatError> {
    let id = renamed(id)?;
    {
        let last = LAST.lock().map_err(|_| FormatError::Runtime)?;
        if let Some(style) = last.as_ref().filter(|style| style.id == id) {
            return Ok(style.clone());
        }
    }
    let resolved = Arc::new(with_rows(|rows| build(&id, rows, &mut None))??);
    *LAST.lock().map_err(|_| FormatError::Runtime)? = Some(resolved.clone());
    Ok(resolved)
}

/// Several styles from one read of the catalogue, which each lookup would
/// otherwise unpack again: the list of curated styles at startup.
pub(crate) fn resolve_all(ids: &[&str]) -> Result<Vec<Result<Resolved, FormatError>>, FormatError> {
    with_rows(|rows| {
        // Styles in the same block, together, so each block is unpacked once.
        let mut order: Vec<_> = (0..ids.len()).collect();
        order.sort_by_key(|&index| block_of(ids[index], rows));
        let mut unpacked = None;
        let mut resolved: Vec<_> = order
            .into_iter()
            .map(|index| {
                (
                    index,
                    renamed(ids[index]).and_then(|id| build(&id, rows, &mut unpacked)),
                )
            })
            .collect();
        resolved.sort_by_key(|(index, _)| *index);
        resolved.into_iter().map(|(_, style)| style).collect()
    })
}

fn block_of(id: &str, rows: &[Lookup<'_>]) -> Option<usize> {
    let row = |id: &str| {
        rows.binary_search_by(|row| row.0.cmp(id))
            .ok()
            .map(|index| &rows[index])
    };
    let own = row(&renamed(id).ok()?)?;
    Some(own.3.map_or(Some(own), row)?.7)
}

fn with_rows<T>(read: impl FnOnce(&[Lookup<'_>]) -> T) -> Result<T, FormatError> {
    let (_, rows, _) = sections()?;
    let bytes = unpack(rows)?;
    let rows: Vec<Lookup<'_>> = serde_json::from_slice(&bytes).map_err(|_| FormatError::Runtime)?;
    Ok(read(&rows))
}

fn build(id: &str, rows: &[Lookup<'_>], unpacked: &mut Unpacked) -> Result<Resolved, FormatError> {
    let row = |id: &str| {
        rows.binary_search_by(|row| row.0.cmp(id))
            .map(|index| &rows[index])
            .map_err(|_| FormatError::UnsupportedStyle)
    };
    let own = row(id)?;
    let rules = own.3.map_or(Ok(own), row)?;
    let xml: Arc<str> = retrieved_with_its_date(file_in(rules.7, rules.8, rules.9, unpacked)?).into();
    let forced_locale = own.3.and(own.4).map(str::to_owned);
    let sentence_titles = sentence_titles(own.0) || sentence_titles(rules.0);
    Ok(Resolved {
        id: own.0.to_owned(),
        rules: rules.0.to_owned(),
        traits: crate::input::style_traits(&xml),
        // A style may name a bare language ("fr"); report the dialect it means.
        language: forced_locale
            .as_deref()
            .or(rules.4)
            .map_or(Ok("en-US"), locale_tag)
            .unwrap_or("en-US")
            .to_owned(),
        forced_locale,
        sentence_titles,
        verified_forms: crate::STYLES.iter().any(|(id, _)| *id == rules.0),
        xml,
    })
}

/// APA's style file and the ten made from it write "Retrieved" before the
/// address of an undated page even when no date accessed is known. APA 7 (9.16)
/// writes the word only with that date. Here the word joins the date's group, so
/// the processor leaves out both together. The bundled files stay as published.
fn retrieved_with_its_date(xml: String) -> String {
    const WORD: &str = r#"<text term="retrieved" text-case="capitalize-first"/>"#;
    const DATE: [&str; 4] = [
        r#"<group delimiter=", ">"#,
        r#"<date form="text" variable="accessed"/>"#,
        r#"<text term="from"/>"#,
        "</group>",
    ];
    let Some(start) = xml.find(WORD) else { return xml };
    let mut end = start + WORD.len();
    for part in DATE {
        let rest = xml[end..].trim_start();
        if !rest.starts_with(part) {
            return xml;
        }
        end = xml.len() - rest.len() + part.len();
    }
    format!(
        "{}<group delimiter=\" \">{}</group>{}",
        &xml[..start],
        &xml[start..end],
        &xml[end..]
    )
}

/// The bundled tag a request's language means: exact, or a language's main
/// dialect (`de` is `de-DE`). Anything else is refused, not approximated.
pub(crate) fn locale_tag(tag: &str) -> Result<&'static str, FormatError> {
    let header = header()?;
    let tag = header.primary.get(tag).map_or(tag, String::as_str);
    header
        .locales
        .iter()
        .find(|locale| locale.0 == tag)
        .map(|locale| locale.0.as_str())
        .ok_or(FormatError::InvalidLocale)
}

/// A locale file for the processor, or `None` if no such language is bundled.
/// The processor also asks for shortened tags of the language it runs in
/// (`sr-Latn` for `sr-Latn-RS`): those name the one bundled dialect they start,
/// or the language's main dialect.
pub(crate) fn locale_xml(tag: &str) -> Result<Option<String>, FormatError> {
    let header = header()?;
    let prefixed: Vec<_> = header
        .locales
        .iter()
        // The processor upper-cases the second subtag: it asks for `sr-CYRL`.
        .filter(|locale| {
            locale.0.len() > tag.len()
                && locale.0.as_bytes()[tag.len()] == b'-'
                && locale
                    .0
                    .get(..tag.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(tag))
        })
        .collect();
    let tag = match (locale_tag(tag), prefixed.as_slice()) {
        (Ok(tag), _) => tag,
        (Err(_), [only]) => only.0.as_str(),
        (Err(_), _) => match tag.split('-').next().map(locale_tag) {
            Some(Ok(main)) => main,
            _ => return Ok(None),
        },
    };
    let row = header.locales.iter().find(|locale| locale.0 == tag);
    row.map(|locale| file(locale.3, locale.4, locale.5)).transpose()
}

/// The common styles, most used first.
pub fn curated() -> Result<&'static [Curated], FormatError> {
    Ok(&header()?.curated)
}

/// The title for a bundled style id without loading its CSL rules.
pub fn style_title(id: &str) -> Result<&'static str, FormatError> {
    let rows = SEARCH_ROWS.as_ref().map_err(|error| *error)?;
    rows.binary_search_by(|row| row.id.as_str().cmp(id))
        .map(|index| rows[index].title.as_str())
        .map_err(|_| FormatError::UnsupportedStyle)
}

pub fn locales() -> Result<Vec<LocaleEntry>, FormatError> {
    Ok(header()?
        .locales
        .iter()
        .map(|locale| LocaleEntry {
            tag: locale.0.clone(),
            native: locale.1.clone(),
            english: locale.2.clone(),
        })
        .collect())
}

/// Styles matching every word, most useful first, then by id. An empty query
/// gives the curated styles, then the rest.
pub fn styles(query: &str, limit: usize, offset: usize) -> Result<StylePage, FormatError> {
    let header = header()?;
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let curated: BTreeMap<&str, (usize, &str)> = header
        .curated
        .iter()
        .enumerate()
        .map(|(rank, style)| (style.id(), (rank, style.title())))
        .collect();
    let phrase = words.join(" ");
    let mut found: Vec<_> = SEARCH_ROWS
        .as_ref()
        .map_err(|error| *error)?
        .iter()
        .filter_map(|row| {
            let id = row.id.to_lowercase();
            let title = curated
                .get(row.id.as_str())
                .map_or(row.title.as_str(), |(_, title)| title);
            let title = title.to_lowercase();
            let original = row.title.to_lowercase();
            words
                .iter()
                .all(|word| id.contains(word) || title.contains(word) || original.contains(word))
                .then(|| {
                    let rank = match curated.get(row.id.as_str()) {
                        Some((rank, _)) => *rank,
                        None if !words.is_empty() && (id == phrase || title == phrase) => usize::MAX - 3,
                        None if !words.is_empty() && (id.starts_with(&phrase) || title.starts_with(&phrase)) => {
                            usize::MAX - 2
                        }
                        None if row.parent.is_none() => usize::MAX - 1,
                        None => usize::MAX,
                    };
                    (rank, row)
                })
        })
        .collect();
    found.sort_by(|(left_rank, left), (right_rank, right)| left_rank.cmp(right_rank).then(left.id.cmp(&right.id)));
    let total = found.len();
    let styles = found
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|(_, row)| {
            let curated_title = curated.get(row.id.as_str()).map(|(_, title)| (*title).to_owned());
            StyleEntry {
                curated: curated_title.is_some(),
                title: curated_title.unwrap_or_else(|| row.title.clone()),
                id: row.id.clone(),
                updated: row.updated.clone(),
                parent: row.parent.clone(),
                default_locale: row.locale.clone(),
                format: row.format.clone(),
                fields: row.fields.clone(),
            }
        })
        .collect();
    Ok(StylePage {
        styles,
        total,
        locales: locales()?,
        styles_release: header.releases.styles.clone(),
        locales_release: header.releases.locales.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conformance::{check_pin, hex};
    use std::{fs, path::Path};

    // Every style and locale in the binary is exactly the upstream file the manifest
    // names, at the pinned release, and the manifest names nothing else.
    #[test]
    fn the_bundle_matches_its_manifest_file_by_file() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor");
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join("csl-bundle.json")).unwrap()).unwrap();
        let bundle = fs::read(dir.join("csl-bundle.bin")).unwrap();
        assert_eq!(bundle.len() as u64, manifest["bundle"]["bytes"].as_u64().unwrap());
        assert_eq!(hex(&bundle), manifest["bundle"]["sha256"].as_str().unwrap());
        let pins: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        for source in ["styles", "locales"] {
            assert_eq!(manifest["releases"][source], pins["sources"][source], "{source}");
            assert!(!pins["sources"][source]["tag"].as_str().unwrap().is_empty());
        }
        let page = styles("", 1, 0).unwrap();
        assert_eq!(
            page.styles_release.commit,
            pins["sources"]["styles"]["commit"].as_str().unwrap()
        );

        // Keep only the file locations and paths so we can unpack each block once.
        let mut files = Vec::new();
        for row in SEARCH_ROWS.as_ref().unwrap() {
            let folder = if row.parent.is_some() { "dependent/" } else { "" };
            let path = format!("styles/{folder}{}.csl", row.id);
            files.push((row.block, row.offset, row.length, path));
        }
        for locale in &header().unwrap().locales {
            let path = format!("locales/locales-{}.xml", locale.0);
            files.push((locale.3, locale.4, locale.5, path));
        }
        files.sort_unstable_by_key(|file| file.0);

        let mut hashes = BTreeMap::new();
        let mut unpacked = None;
        for (block, offset, length, path) in files {
            let text = file_in(block, offset, length, &mut unpacked).unwrap();
            assert!(
                hashes.insert(path.clone(), hex(text.as_bytes())).is_none(),
                "duplicate {path}"
            );
        }
        check_pin(&manifest["files"], &hashes);
        check_pin(&manifest["primary"], &header().unwrap().primary);
        check_pin(&manifest["renames"], &header().unwrap().renames);
    }

    #[test]
    fn a_dependent_style_runs_its_parents_rules_in_its_own_language() {
        // An invented id can't name a real journal's rule, so find one in the data.
        let german = rows()
            .unwrap()
            .into_iter()
            .find(|row| row.parent.is_some() && row.locale.as_deref().is_some_and(|locale| locale.starts_with("de")))
            .unwrap();
        let resolved = resolve(&german.id).unwrap();
        assert_eq!(Some(&resolved.rules), german.parent.as_ref());
        assert_eq!(Some(resolved.language.as_str()), german.locale.as_deref());
        assert_eq!(resolved.forced_locale, german.locale);
        assert!(resolved.xml.contains("<citation"));
    }

    #[test]
    fn a_style_name_as_a_person_types_it_finds_its_id() {
        assert_eq!(resolve("APA").unwrap().id, "apa");
        assert_eq!(resolve(" Chicago author date ").unwrap().id, "chicago-author-date");
    }

    #[test]
    fn styles_read_together_match_each_read_alone() {
        let (old, _) = header().unwrap().renames.iter().next().unwrap();
        let mut ids: Vec<_> = curated().unwrap().iter().map(Curated::id).collect();
        ids.extend([old.as_str(), "invented-style"]);
        let together = resolve_all(&ids).unwrap();
        for (id, together) in ids.iter().zip(together) {
            let alone = resolve(id);
            assert_eq!(together.as_ref().err(), alone.as_ref().err(), "{id}");
            if let (Ok(together), Ok(alone)) = (together, alone) {
                assert_eq!(together.id, alone.id);
                assert_eq!(together.rules, alone.rules);
                assert_eq!(together.xml, alone.xml);
                assert_eq!(together.language, alone.language);
            }
        }
    }

    #[test]
    fn a_language_is_a_bundled_tag_or_its_main_dialect_never_a_guess() {
        assert_eq!(locale_tag("de-AT"), Ok("de-AT"));
        assert_eq!(locale_tag("de"), Ok("de-DE"));
        assert_eq!(locale_tag("en"), Ok("en-US"));
        assert_eq!(locale_tag("xx-INVENTED"), Err(FormatError::InvalidLocale));
        assert!(locale_xml("fr-FR").unwrap().unwrap().contains("xml:lang=\"fr-FR\""));
        assert_eq!(locale_xml("xx-INVENTED"), Ok(None));
    }

    #[test]
    fn listing_puts_curated_styles_first_and_finds_by_title_or_id() {
        let page = styles("", 3, 0).unwrap();
        assert!(page.total > 10_000);
        assert_eq!(page.styles[0].id, "apa");
        assert!(page.styles.iter().all(|style| style.curated));
        assert!(page.locales.iter().any(|locale| locale.tag == "zh-CN"));
        let found = styles("7714 2025", 10, 0).unwrap();
        assert_eq!(found.total, 3);
        assert!(found.styles.iter().all(|style| style.curated));
        assert_eq!(
            styles("", 2, 1).unwrap().styles[0].id,
            styles("", 3, 0).unwrap().styles[1].id
        );
        assert_eq!(styles("invented-nothing-here", 10, 0).unwrap().total, 0);
    }

    #[test]
    fn a_style_without_fields_still_writes_every_required_member() {
        let bare = StyleEntry {
            id: "invented-style".into(),
            title: "Invented".into(),
            updated: "2026-01-01".into(),
            curated: false,
            parent: None,
            default_locale: None,
            format: None,
            fields: Vec::new(),
        };
        let written = serde_json::to_value(&bare).unwrap();
        let schema = serde_json::to_value(schemars::schema_for!(StyleEntry)).unwrap();
        for name in schema["required"].as_array().unwrap() {
            assert!(
                written.get(name.as_str().unwrap()).is_some(),
                "{name} is required but not written"
            );
        }
    }
}

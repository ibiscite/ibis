//! Converts a parsed BibLaTeX entry into a [`Record`], preserving meaning:
//! protected capitalization, italics, truncated author lists, organizations,
//! date ranges and uncertainty, and proper language tags.

use super::Problem;
use crate::WarningCause;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use biblatex::{Chunk, ChunksExt, DateValue, EditorType, Entry, PermissiveType, RetrievalError};

use super::resolve::{BACKSLASH, ESCAPE, HYPHEN, LEFT_BRACE, NARROW_NBSPACE, NBSPACE, RIGHT_BRACE};
use ibis_core::contract::{CitationKey, CitationKeySource, ItemRef, LibraryId, Record};
use ibis_core::model::{Issued, Name, OTHERS, PartialDate};
use serde_json::{Value, json};

/// Convert one entry. Problems that do not prevent loading are pushed to `problems`.
pub(crate) fn convert(
    source: &LibraryId,
    kind: &str,
    entry: &Entry,
    own_fields: &HashMap<String, String>,
    problems: &mut Vec<Problem>,
) -> Record {
    // TeX commands that are not understood are kept as written and reported.
    let unknown = RefCell::new(BTreeSet::new());
    // A field containing a TeX command that is not understood is kept exactly
    // as written (from the source text), so nothing is silently changed.
    // Raw values still carry the literal-symbol encoding. It is decoded exactly
    // once: by `clean` for plain fields, by `render` for rich ones.
    let raw_text = |field: &str| own_fields.get(field).map(|v| clean(v));
    let raw_encoded = |field: &str| {
        own_fields
            .get(field)
            .map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "))
    };
    let text = |field: &'static str| {
        entry
            .get(field)
            .map(|c| {
                let mut found = false;
                let plain = clean(&strip_tex(&c.format_verbatim(), &mut found));
                if !found {
                    plain
                } else {
                    unknown.borrow_mut().insert(field);
                    raw_text(field).unwrap_or(plain)
                }
            })
            .filter(|s| !s.is_empty())
    };
    let field_pieces = |field: &'static str| -> Option<Vec<Piece>> {
        let mut found = false;
        let pieces = pieces_from_chunks(entry.get(field)?.iter().map(|c| &c.v), &mut found);
        if !found {
            return Some(pieces);
        }
        unknown.borrow_mut().insert(field);
        Some(vec![Piece::Text(raw_encoded(field).unwrap_or_default())])
    };
    let rich = |main: &'static str, sub: &[(&'static str, &str)]| -> Option<Vec<Piece>> {
        let mut pieces = field_pieces(main)?;
        for (field, separator) in sub {
            if let Some(more) = field_pieces(field) {
                pieces.push(Piece::Text((*separator).to_string()));
                pieces.extend(more);
            }
        }
        Some(pieces)
    };

    let language = language_tag(entry, problems);
    let title = rich("title", &[("subtitle", ": "), ("titleaddon", ". ")]).map(|pieces| render(&pieces));
    let short_title = rich("shorttitle", &[])
        .map(|pieces| render(&pieces))
        .filter(|s| !s.is_empty());
    // `booktitle` names the containing book only for parts of a book or of
    // proceedings; on a whole book or proceedings volume it repeats the title.
    let subtype = entry
        .get("entrysubtype")
        .map(|c| c.format_verbatim().to_ascii_lowercase());
    let item_type = match (kind, subtype.as_deref()) {
        ("article", Some("newspaper")) => "article-newspaper",
        ("article", Some("magazine")) => "article-magazine",
        ("misc", Some("webpage")) => "webpage",
        ("online" | "misc", Some("post-weblog")) => "post-weblog",
        ("online" | "misc", Some("post")) => "post",
        ("video" | "audio" | "misc", Some("broadcast")) => "broadcast",
        ("misc", Some("motion_picture")) => "motion_picture",
        ("misc", Some("song")) => "song",
        ("misc", Some("legal_case")) => "legal_case",
        ("misc", Some("legislation")) => "legislation",
        ("legislation" | "misc", Some("bill")) => "bill",
        _ => csl_type(kind),
    };
    let containers: &[(&str, &str, &str)] = if matches!(item_type, "chapter" | "paper-conference") {
        &[
            ("booktitle", "booksubtitle", "booktitleaddon"),
            ("journaltitle", "journalsubtitle", "journaltitleaddon"),
            ("journal", "journalsubtitle", "journaltitleaddon"),
        ]
    } else {
        &[
            ("journaltitle", "journalsubtitle", "journaltitleaddon"),
            ("journal", "journalsubtitle", "journaltitleaddon"),
        ]
    };
    let mut container_title = containers
        .iter()
        .find_map(|(main, sub, addon)| rich(main, &[(sub, ": "), (addon, ". ")]))
        .map(|pieces| render(&pieces))
        .filter(|s| !s.is_empty());

    // A volume of a multi-volume work: the whole work's title (`maintitle`)
    // is the CSL title of a book, or the container of a part, and the
    // volume's own title becomes `volume-title`.
    let main_title = rich("maintitle", &[("mainsubtitle", ": "), ("maintitleaddon", ". ")]);
    let mut title = title;
    let mut volume_title = None;
    if let Some(main) = main_title {
        if matches!(item_type, "chapter" | "paper-conference") {
            volume_title = container_title.take();
            container_title = Some(render(&main)).filter(|s| !s.is_empty());
        } else {
            volume_title = title.take();
            title = Some(render(&main));
        }
    }

    let authors = match entry.author() {
        Ok(people) => names(people, own_fields.get("author").map(String::as_str)),
        Err(RetrievalError::Missing(_)) => Vec::new(),
        Err(_) => {
            problems.push(Problem::new(WarningCause::Names, Some("author")));
            Vec::new()
        }
    };
    // Editors by role. BibLaTeX roles without a CSL equivalent are exported
    // as general contributors, and the loss of detail is reported.
    let mut other_names: BTreeMap<String, Vec<Name>> = BTreeMap::new();
    let mut editors = Vec::new();
    match entry.editors() {
        Ok(groups) => {
            for (people, role) in groups {
                let converted = names(people, None);
                let csl_role = match &role {
                    EditorType::Editor => {
                        editors.extend(converted);
                        continue;
                    }
                    EditorType::Compiler => "compiler",
                    EditorType::Director => "director",
                    EditorType::Organizer => "organizer",
                    EditorType::Collaborator => "contributor",
                    _ => {
                        // The editor groups do not retain their original field names.
                        problems.push(Problem::new(WarningCause::Role, None));
                        "contributor"
                    }
                };
                other_names.entry(csl_role.to_string()).or_default().extend(converted);
            }
        }
        Err(_) => problems.push(Problem::new(WarningCause::Names, None)),
    }
    let roles = [
        ("translator", "translator"),
        ("director", "director"),
        ("host", "host"),
        ("bookauthor", "container-author"),
        ("annotator", "contributor"),
        ("commentator", "contributor"),
        ("introduction", "contributor"),
        ("foreword", "contributor"),
        ("afterword", "contributor"),
    ];
    for (field, csl_role) in roles {
        match entry.get_as::<Vec<biblatex::Person>>(field) {
            Ok(people) => {
                if csl_role == "contributor" {
                    problems.push(Problem::new(WarningCause::Role, Some(field)));
                }
                other_names
                    .entry(csl_role.to_string())
                    .or_default()
                    .extend(names(people, own_fields.get(field).map(String::as_str)));
            }
            Err(RetrievalError::Missing(_)) => {}
            Err(_) => problems.push(Problem::new(WarningCause::Names, Some(field))),
        }
    }

    let mut variables = BTreeMap::new();
    let mut set = |csl: &str, fields: &[&'static str]| {
        if let Some(value) = fields.iter().find_map(|f| text(f)) {
            variables.insert(csl.to_string(), value);
        }
    };
    set("volume", &["volume"]);
    if kind == "article" {
        set("issue", &["number", "issue"]);
    } else if entry.get("series").is_some() && !matches!(kind, "report" | "techreport") {
        // In a book series, `number` is the volume's number within the series.
        set("collection-number", &["number"]);
        set("issue", &["issue"]);
    } else {
        set("number", &["number"]);
        set("issue", &["issue"]);
    }
    set("page", &["pages"]);
    set("publisher", &["publisher", "institution", "school", "organization"]);
    set("publisher-place", &["location", "address"]);
    set("edition", &["edition"]);
    set("version", &["version"]);
    set("source", &["librarycatalog"]);
    set("collection-title", &["series"]);
    set("genre", &["type"]);
    set("note", &["note"]);
    set("event-title", &["eventtitle"]);
    set("section", &["section"]);
    set("authority", &["authority"]);
    set("jurisdiction", &["jurisdiction"]);
    set("medium", &["medium"]);
    set("dimensions", &["duration"]);
    for field in ["isbn", "issn", "pmid", "pmcid"] {
        if let Some(value) = own_fields
            .get(field)
            .map(|value| decode_identifier(value))
            .filter(|s| !s.is_empty())
        {
            variables.insert(field.to_ascii_uppercase(), value);
        }
    }
    // A repeated or unreadable field cannot identify the work unambiguously.
    if let Some(id) = own_fields.get("wikidata")
        && !problems.iter().any(|problem| problem.field == Some("wikidata"))
    {
        if let Some(id) = ibis_core::identifier::wikidata_qid(id) {
            variables.insert("wikidata".into(), id.into());
        } else {
            problems.push(Problem::new(WarningCause::Value, Some("wikidata")));
        }
    }
    // BibLaTeX keeps arXiv and PubMed IDs in `eprint`. A PubMed ID is the CSL
    // `PMID`; an arXiv ID has no CSL variable and is kept for search only.
    let mut eprints = Vec::new();
    let eprint_type = text("eprinttype")
        .or_else(|| text("archiveprefix"))
        .map(|t| t.to_lowercase());
    if let (Some(eprint_type), Some(eprint)) = (eprint_type, text("eprint")) {
        match eprint_type.as_str() {
            "arxiv" => {
                let id = match eprint.get(..6) {
                    Some(prefix) if prefix.eq_ignore_ascii_case("arxiv:") => eprint[6..].trim(),
                    _ => eprint.as_str(),
                };
                eprints.push(format!("arXiv:{id}"));
            }
            "pubmed" => {
                variables.entry("PMID".to_string()).or_insert(eprint);
            }
            _ => {}
        }
    }
    if let Some(short_title) = short_title {
        variables.insert("title-short".to_string(), short_title);
    }
    if let Some(volume_title) = volume_title {
        variables.insert("volume-title".to_string(), volume_title);
    }
    let genre = variables.get("genre").map(String::as_str).or(match kind {
        "phdthesis" => Some("phdthesis"),
        "mastersthesis" => Some("mathesis"),
        "techreport" => Some("techreport"),
        _ => None,
    });
    if let Some(readable) = genre.and_then(readable_genre) {
        variables.insert("genre".to_string(), readable.to_string());
    }

    let issued = date_value(entry, "date", problems, || entry.date());
    let dates = other_dates(entry, problems);
    // Identifiers and URLs share one limited verbatim decoder over resolved
    // text, before any parser can consume a backslash or apply typography.
    let doi = own_fields.get("doi").map(|doi| decode_identifier(doi));
    if doi.as_deref().is_some_and(|doi| doi.contains('\\')) {
        problems.push(Problem::new(WarningCause::Identifier, Some("doi")));
    }
    // `howpublished` holds either a link or, as Zotero and pandoc read it,
    // who published the work.
    let published_at = own_fields.get("howpublished").and_then(|raw| {
        command_url(raw).or_else(|| {
            let raw = raw.trim();
            (raw.starts_with("https://") || raw.starts_with("http://"))
                .then_some(raw)
                .filter(|raw| !raw.contains(char::is_whitespace))
        })
    });
    let url = own_fields
        .get("url")
        .map(|url| decode_identifier(url))
        .filter(|url| !url.is_empty())
        .or_else(|| published_at.map(decode_identifier));
    if published_at.is_none()
        && !variables.contains_key("publisher")
        && let Some(publisher) = text("howpublished")
    {
        variables.insert("publisher".to_string(), publisher);
    }
    let abstract_text = text("abstract");
    let short_journal = text("shortjournal").or_else(|| text("journalabbreviation"));
    let keywords: Vec<String> = text("keywords")
        .map(|k| {
            k.split([',', ';'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let unknown = unknown.into_inner();
    if !unknown.is_empty() {
        // Keep one finding per entry, naming the first affected field.
        let field = unknown.first().copied();
        problems.push(Problem::new(WarningCause::TexCommand, field));
    }

    let mut csl: BTreeMap<String, Value> = variables
        .into_iter()
        .map(|(key, value)| (key, Value::String(value)))
        .collect();
    csl.insert("type".into(), json!(item_type));
    csl.insert("id".into(), json!(entry.key));
    csl.insert("citation-key".into(), json!(entry.key));
    for (key, value) in [
        ("title", title),
        ("container-title", container_title),
        ("container-title-short", short_journal),
        ("DOI", doi),
        ("URL", url),
        ("abstract", abstract_text),
        ("language", language),
    ] {
        if let Some(value) = value {
            csl.insert(key.into(), Value::String(value));
        }
    }
    for (role, people) in [("author".to_owned(), authors), ("editor".to_owned(), editors)]
        .into_iter()
        .chain(other_names)
    {
        if !people.is_empty() {
            // A fresh vector: collecting in place would keep the larger `Name`
            // allocation behind every list, several times what the values need.
            let mut list = Vec::with_capacity(people.len());
            list.extend(people.into_iter().map(name_json));
            csl.insert(role, Value::Array(list));
        }
    }
    for (role, date) in issued.map(|date| ("issued".to_owned(), date)).into_iter().chain(dates) {
        csl.insert(role, date);
    }
    if !keywords.is_empty() {
        csl.insert("keyword".into(), json!(keywords.join(", ")));
    }
    if crate::urls::remove_private_urls(&mut csl) {
        problems.push(Problem::new(WarningCause::Link, Some("url")));
    }
    // Search-only preprint identifiers never become guessed CSL variables.
    Record {
        // BibDesk writes date-added, JabRef creationdate (and timestamp in
        // older versions). The first field that holds a valid date wins; a
        // malformed one is skipped, never guessed.
        added_at: ["date-added", "creationdate", "timestamp", "dateadded"]
            .into_iter()
            .find_map(|field| raw_text(field).and_then(|date| ibis_core::contract::added_date(&date))),
        id: ItemRef {
            library: source.clone(),
            key: format!("record:{}", entry.key),
        },
        csl: csl.into(),
        citation_keys: vec![CitationKey {
            value: entry.key.clone(),
            source: CitationKeySource::Bibtex,
        }],
        aliases: vec![],
        warnings: vec![],
        identifiers: eprints
            .iter()
            .filter_map(|id| ibis_core::identifier::parse_asked(id))
            .collect(),
        parent_missing: false,
    }
}

fn name_json(name: Name) -> Value {
    let mut result = serde_json::Map::new();
    for (key, value) in [
        ("family", name.family),
        ("given", name.given),
        ("dropping-particle", name.dropping_particle),
        ("non-dropping-particle", name.non_dropping_particle),
        ("suffix", name.suffix),
        ("literal", name.literal),
    ] {
        if let Some(value) = value {
            result.insert(key.into(), Value::String(value));
        }
    }
    Value::Object(result)
}
fn date_json(date: Issued) -> Value {
    let parts = |date: PartialDate| {
        let mut result = vec![date.year];
        if let Some(month) = date.month {
            result.push(i32::from(month));
            if let Some(day) = date.day {
                result.push(i32::from(day));
            }
        }
        result
    };
    let mut dates = vec![parts(date.start)];
    if let Some(end) = date.end {
        dates.push(parts(end));
    }
    let mut result = json!({"date-parts":dates});
    if date.circa {
        result["circa"] = json!(true);
    }
    result
}
use crate::days_in_month;

// ---------- Names ----------

/// Convert parsed people, using the raw field to recognize names written in
/// braces (organizations) and the "and others" marker.
fn names(people: Vec<biblatex::Person>, raw: Option<&str>) -> Vec<Name> {
    let braced = raw.map(braced_names).unwrap_or_default();
    people
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let given = clean(&p.given_name);
            let family = clean(&p.name);
            if family == OTHERS && given.is_empty() && p.prefix.is_empty() {
                return Name::literal(OTHERS);
            }
            let is_braced = braced.get(i).copied().unwrap_or(false);
            if is_braced || (raw.is_none() && given.is_empty() && family.contains(' ')) {
                return Name::literal(&family);
            }
            let some = |s: String| (!s.is_empty()).then_some(s);
            // A lowercase von-part stays with the surname ("van der Berg"), as
            // Zotero and Better BibTeX import it; only an explicit BibLaTeX
            // `useprefix=false` makes it a particle that drops.
            let particle = some(clean(&p.prefix));
            let (dropping_particle, non_dropping_particle) = if p.use_prefix == Some(false) {
                (particle, None)
            } else {
                (None, particle)
            };
            Name {
                family: some(family),
                given: some(given),
                dropping_particle,
                non_dropping_particle,
                suffix: some(clean(&p.suffix)),
                ..Name::default()
            }
        })
        .collect()
}

/// For each name in an `a and b and c` list, whether it is wholly in braces.
fn braced_names(raw: &str) -> Vec<bool> {
    let mut result = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b' ' | b'\t' | b'\n' if depth == 0 => {
                let rest = &raw[i..];
                let trimmed = rest.trim_start();
                let t = trimmed.as_bytes();
                // Byte comparison: "and" is ASCII, so this never splits a character.
                if t.len() >= 4 && t[..3].eq_ignore_ascii_case(b"and") && t[3].is_ascii_whitespace() {
                    result.push(wholly_braced(&raw[start..i]));
                    start = i + (rest.len() - trimmed.len()) + 4;
                    i = start;
                    continue;
                }
                // Do not rescan the same whitespace suffix at every byte.
                i += rest.len() - trimmed.len();
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    result.push(wholly_braced(&raw[start..]));
    result
}

fn wholly_braced(name: &str) -> bool {
    let name = name.trim();
    if !(name.starts_with('{') && name.ends_with('}')) {
        return false;
    }
    let mut depth = 0usize;
    for (i, c) in name.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 && i != name.len() - 1 {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}

// ---------- Dates ----------

/// Further CSL date variables: access date, original date, event date.
fn other_dates(entry: &Entry, problems: &mut Vec<Problem>) -> BTreeMap<String, Value> {
    let sources = [
        ("accessed", date_value(entry, "urldate", problems, || entry.url_date())),
        (
            "original-date",
            date_value(entry, "origdate", problems, || entry.orig_date()),
        ),
        (
            "event-date",
            date_value(entry, "eventdate", problems, || entry.event_date()),
        ),
    ];
    sources
        .into_iter()
        .filter_map(|(csl, value)| value.map(|d| (csl.to_string(), d)))
        .collect()
}

fn date_value(
    entry: &Entry,
    field: &str,
    problems: &mut Vec<Problem>,
    read: impl FnOnce() -> Result<PermissiveType<biblatex::Date>, RetrievalError>,
) -> Option<Value> {
    let year_field = format!("{}year", field.strip_suffix("date")?);
    let raw = entry
        .get(field)
        .or_else(|| entry.get(&year_field))
        .map(|chunks| clean(&chunks.format_verbatim()));
    if let Some(raw) = raw.filter(|raw| {
        ibis_core::citable::literal_date(raw)
            || raw.starts_with(char::is_alphabetic)
            || (!raw.is_empty() && !raw.chars().any(char::is_numeric))
            || (entry.get(field).is_none() && unconsumed_year_text(raw))
    }) {
        return Some(json!({"literal": raw}));
    }
    numeric_date_value(entry, field, problems, read).map(date_json)
}

// biblatex's separate-year parser does not require EOF after its optional
// era. Keep unconsumed source text, while leaving malformed numeric values
// (including a spaced sign and non-decimal numerals) to the existing guards.
fn unconsumed_year_text(raw: &str) -> bool {
    let text = raw.trim().trim_start_matches(['+', '-']);
    if text.starts_with(char::is_whitespace) {
        return false;
    }
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let rest = text[digits..].trim();
    digits > 0 && !rest.is_empty() && !matches!(rest, "AD" | "BC" | "BCE" | "CE")
}

fn numeric_date_value(
    entry: &Entry,
    field: &str,
    problems: &mut Vec<Problem>,
    read: impl FnOnce() -> Result<PermissiveType<biblatex::Date>, RetrievalError>,
) -> Option<Issued> {
    let guarded = entry
        .get(field)
        .filter(|chunks| unsafe_date_value(&chunks.format_verbatim()))
        .map(|chunks| PermissiveType::Chunks(chunks.to_vec()))
        .or_else(|| {
            if entry.get(field).is_some() {
                return None;
            }
            let prefix = field.strip_suffix("date")?;
            let year_field = format!("{prefix}year");
            let year = entry.get(&year_field)?;
            let raw_year = year.format_verbatim();
            if raw_year
                .trim_start()
                .strip_prefix(['+', '-'])
                .is_some_and(|rest| rest.starts_with(char::is_whitespace))
            {
                problems.push(Problem::new(WarningCause::Date, Some(&year_field)));
                return Some(PermissiveType::Chunks(year.to_vec()));
            }
            let month_field = format!("{prefix}month");
            let month = entry.get(&month_field)?.format_verbatim();
            if !unsafe_date_parts(&month, entry.get(&format!("{prefix}day")).is_some()) {
                return None;
            }
            problems.push(Problem::new(WarningCause::Date, Some(&month_field)));
            // The separate-year parser preserves signs, short years and eras;
            // the explicit-date fallback below has different syntax and semantics.
            Some(
                biblatex::Date::parse_three_fields(year, None, None)
                    .map(PermissiveType::Typed)
                    .unwrap_or_else(|_| PermissiveType::Chunks(year.to_vec())),
            )
        });
    let value = match guarded {
        Some(value) => Ok(value),
        None => read(),
    };
    match value {
        Ok(PermissiveType::Typed(date)) => {
            let to_partial = |d: biblatex::Datetime| PartialDate {
                // biblatex reads ISO 8601's astronomical years (0 is 1 BC);
                // CSL, like Zotero and citeproc-js, has no year zero.
                year: if d.year <= 0 { d.year - 1 } else { d.year },
                // The parser counts months and days from zero; CSL counts from one.
                month: d.month.map(|m| m + 1),
                day: d.day.map(|day| day + 1),
            };
            let (start, end) = match date.value {
                DateValue::At(d) => (to_partial(d), None),
                DateValue::Between(a, b) => (to_partial(a), Some(to_partial(b))),
                DateValue::Before(d) | DateValue::After(d) => {
                    problems.push(Problem::new(WarningCause::Date, Some(field)));
                    (to_partial(d), None)
                }
            };
            if date.uncertain {
                problems.push(Problem::new(WarningCause::Date, Some(field)));
            }
            Some(Issued {
                start,
                end,
                circa: date.approximate,
            })
        }
        Ok(PermissiveType::Chunks(chunks)) => {
            let raw = chunks.format_verbatim();
            match lenient_date(&raw) {
                Some((date, complete)) => {
                    if !complete {
                        problems.push(Problem::new(WarningCause::Date, Some(field)));
                    }
                    Some(Issued {
                        start: date,
                        end: None,
                        circa: false,
                    })
                }
                None => {
                    problems.push(Problem::new(WarningCause::Date, Some(field)));
                    None
                }
            }
        }
        Err(RetrievalError::Missing(_)) => None,
        Err(_) => {
            problems.push(Problem::new(WarningCause::Date, Some(field)));
            None
        }
    }
}

/// Guard biblatex 0.12's unchecked integer parsing and X-range subtraction.
/// Unsafe values use the warned fallback; other dates still go upstream.
fn unsafe_date_value(raw: &str) -> bool {
    // Non-decimal numerals can satisfy upstream's Unicode numeric predicate
    // and byte-length check, but its subsequent ASCII integer unwrap panics.
    if raw.chars().any(|c| c.is_numeric() && !c.is_ascii_digit()) {
        return true;
    }
    if !raw.contains(['x', 'X']) {
        return false;
    }
    let text = raw.trim_start();
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 4 {
        return true;
    }
    let rest = text[digits..].trim_start();
    digits == 4
        && rest.starts_with('-')
        && rest
            .trim_start_matches('-')
            .trim_start()
            .bytes()
            .take_while(u8::is_ascii_digit)
            .eq(*b"00")
}

/// Validate only the unchecked numeric boundaries of biblatex 0.12's
/// separate-parts parser. Month names and all safe syntax still go upstream.
fn unsafe_date_parts(raw_month: &str, has_day: bool) -> bool {
    let month = raw_month.trim_start();
    // Upstream uses Unicode numeric characters, then parses as an ASCII u8.
    let digits: usize = month.chars().take_while(|c| c.is_numeric()).map(char::len_utf8).sum();
    let numeric_month = if digits > 0 {
        if !(1..=2).contains(&digits) {
            return true;
        }
        match month[..digits].parse::<u8>() {
            Ok(1..=12) => true,
            _ => return true,
        }
    } else {
        false
    };
    if has_day {
        return false;
    }
    let rest = &month[digits..];
    let rest = if numeric_month {
        rest
    } else {
        rest.trim_start_matches(|c: char| c.is_ascii_alphabetic())
    };
    let day = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '-');
    if day.len() == rest.len() {
        return false;
    }
    let digits = day.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && day[..digits].parse::<u8>().is_err()
}

/// Read as much of `YYYY[-MM[-DD]]` as is valid. Returns the date and
/// whether the whole text was a valid date.
fn lenient_date(text: &str) -> Option<(PartialDate, bool)> {
    let text = text.trim();
    let year_digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    if year_digits.len() != 4 {
        return None;
    }
    let year: i32 = year_digits.parse().ok()?;
    let mut date = PartialDate::year(year);
    let mut parts = text[4..].split('-').skip(1);
    let rest_is_date = text[4..].chars().all(|c| c.is_ascii_digit() || c == '-');
    let month = parts
        .next()
        .and_then(|m| m.parse::<u8>().ok())
        .filter(|m| (1..=12).contains(m));
    let day_text = parts.next();
    if let Some(m) = month {
        date.month = Some(m);
        if let Some(d) = day_text.and_then(|d| d.parse::<u8>().ok())
            && d >= 1
            && d <= days_in_month(year, m)
        {
            date.day = Some(d);
        }
    }
    let expected = 1 + usize::from(date.month.is_some()) + usize::from(date.day.is_some());
    let given = text.split('-').filter(|s| !s.is_empty()).count();
    Some((date, rest_is_date && expected == given))
}

// ---------- Language ----------

/// BCP 47 tag from `langid`, its `hyphenation` alias, or `language`.
/// Unknown names are reported and become `und`, never implicit English.
fn language_tag(entry: &Entry, problems: &mut Vec<Problem>) -> Option<String> {
    let (field, raw) = ["langid", "hyphenation", "language"].into_iter().find_map(|field| {
        let value = clean(&entry.get(field)?.format_verbatim());
        (!value.is_empty()).then_some((field, value))
    })?;
    let lower = raw.to_ascii_lowercase();
    if let Some(tag) = babel_to_bcp47(&lower) {
        return Some(tag.to_string());
    }
    let looks_like_tag = {
        let mut parts = raw.split('-');
        let primary = parts.next().unwrap_or_default();
        (2..=3).contains(&primary.len())
            && primary.chars().all(|c| c.is_ascii_alphabetic())
            && parts.all(|p| (2..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()))
    };
    if looks_like_tag {
        return Some(raw);
    }
    problems.push(Problem::new(WarningCause::Language, Some(field)));
    Some("und".into())
}

fn babel_to_bcp47(name: &str) -> Option<&'static str> {
    Some(match name {
        "american" | "usenglish" | "english" => "en-US",
        "british" | "ukenglish" => "en-GB",
        "australian" => "en-AU",
        "canadian" => "en-CA",
        "newzealand" => "en-NZ",
        "german" | "ngerman" | "deutsch" => "de-DE",
        "austrian" | "naustrian" => "de-AT",
        "swissgerman" | "nswissgerman" => "de-CH",
        "french" | "francais" => "fr-FR",
        "acadian" | "canadien" => "fr-CA",
        "spanish" => "es-ES",
        "mexican" => "es-MX",
        "italian" => "it-IT",
        "portuguese" | "portuges" => "pt-PT",
        "brazil" | "brazilian" => "pt-BR",
        "dutch" => "nl-NL",
        "danish" => "da-DK",
        "swedish" => "sv-SE",
        "norwegian" | "norsk" | "bokmal" => "nb-NO",
        "nynorsk" => "nn-NO",
        "finnish" => "fi-FI",
        "icelandic" => "is-IS",
        "polish" => "pl-PL",
        "czech" => "cs-CZ",
        "slovak" => "sk-SK",
        "slovene" | "slovenian" => "sl-SI",
        "croatian" => "hr-HR",
        "serbian" => "sr-RS",
        "bulgarian" => "bg-BG",
        "russian" => "ru-RU",
        "ukrainian" => "uk-UA",
        "greek" => "el-GR",
        "turkish" => "tr-TR",
        "hungarian" | "magyar" => "hu-HU",
        "romanian" => "ro-RO",
        "catalan" => "ca-AD",
        "basque" => "eu",
        "galician" => "gl",
        "estonian" => "et-EE",
        "latvian" => "lv-LV",
        "lithuanian" => "lt-LT",
        "hebrew" => "he-IL",
        "arabic" => "ar",
        "persian" | "farsi" => "fa-IR",
        "hindi" => "hi-IN",
        "bengali" => "bn-IN",
        "chinese" => "zh-CN",
        "japanese" => "ja-JP",
        "korean" => "ko-KR",
        "vietnamese" => "vi-VN",
        "thai" => "th-TH",
        "indonesian" | "bahasa" => "id-ID",
        "malay" => "ms-MY",
        "latin" => "la",
        "afrikaans" => "af-ZA",
        "welsh" => "cy-GB",
        "irish" => "ga-IE",
        _ => return None,
    })
}

// ---------- Titles: TeX to CSL rich text, retaining stored case ----------

#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Text(String),
    Tag(&'static str),
    /// An HTML tag standing in the file itself. Markup only as one of a pair.
    Written(&'static str),
}

/// Turn parser chunks into text pieces and markup tags. Braced (verbatim)
/// and math chunks retain their case inside a `nocase` span.
fn pieces_from_chunks<'a>(chunks: impl Iterator<Item = &'a Chunk>, unknown: &mut bool) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut chunks = chunks.peekable();
    while let Some(chunk) = chunks.next() {
        match chunk {
            Chunk::Normal(s) => tex_pieces(s, &mut pieces, unknown),
            // Without a letter there is no case to keep, as in the second dash of `-{-}`.
            Chunk::Verbatim(s) if !s.contains(char::is_alphabetic) => tex_pieces(s, &mut pieces, unknown),
            Chunk::Verbatim(s) => {
                // A braced first letter, such as `{\"U}ber` or `{B}ayesian`,
                // protects the word it starts. Protecting the letter alone
                // would make the rest a new word, which title case would
                // capitalize as "ÜBer".
                let rest = match chunks.peek() {
                    Some(Chunk::Normal(next)) if single_letter(s) => {
                        let end = next
                            .char_indices()
                            .find(|(_, c)| !c.is_alphabetic())
                            .map_or(next.len(), |(at, _)| at);
                        chunks.next();
                        Some((&next[..end], &next[end..]))
                    }
                    _ => None,
                };
                pieces.push(Piece::Tag("<span class=\"nocase\">"));
                tex_pieces(s, &mut pieces, unknown);
                if let Some((word, _)) = rest {
                    tex_pieces(word, &mut pieces, unknown);
                }
                pieces.push(Piece::Tag("</span>"));
                if let Some((_, after)) = rest {
                    tex_pieces(after, &mut pieces, unknown);
                }
            }
            Chunk::Math(s) => math_pieces(s, &mut pieces, unknown),
        }
    }
    paired(pieces)
}

/// Publishers' entries carry italics and small figures as HTML. A whole pair of
/// such tags is markup; a lone or empty one stays the text it is.
fn paired(mut pieces: Vec<Piece>) -> Vec<Piece> {
    let mut open: Vec<usize> = Vec::new();
    for at in 0..pieces.len() {
        let (Piece::Tag(tag) | Piece::Written(tag)) = pieces[at] else {
            continue;
        };
        if !tag.starts_with("</") {
            open.push(at);
            continue;
        }
        let closes = |piece: &Piece| {
            matches!(piece, Piece::Tag(start) | Piece::Written(start)
                if start[1..].starts_with(&tag[2..tag.len() - 1]))
        };
        if matches!(pieces[at], Piece::Tag(_)) {
            // TeX groups are whole, so what is still open inside one stays text.
            if let Some(level) = open
                .iter()
                .rposition(|&start| matches!(pieces[start], Piece::Tag(_)) && closes(&pieces[start]))
            {
                open.truncate(level);
            }
        } else if let Some(&start) = open.last()
            && let Piece::Written(begin) = pieces[start]
            && closes(&pieces[start])
            && start + 1 < at
        {
            open.pop();
            pieces[start] = Piece::Tag(begin);
            pieces[at] = Piece::Tag(tag);
        }
    }
    for piece in &mut pieces {
        if let Piece::Written(tag) = piece {
            *piece = Piece::Text((*tag).to_owned());
        }
    }
    pieces
}

/// The HTML tag `text` starts with, of those a title can carry.
fn written_tag(text: &str) -> Option<&'static str> {
    ["<i>", "</i>", "<b>", "</b>", "<sub>", "</sub>", "<sup>", "</sup>"]
        .into_iter()
        .find(|tag| text.starts_with(tag))
}

/// Whether braced text is one letter, perhaps with combining accents.
fn single_letter(text: &str) -> bool {
    let mut letters = text.chars().filter(|c| !matches!(c, '\u{0300}'..='\u{036F}'));
    letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none()
}

/// Math: symbols as in text, plus `^`/`_` as superscript and subscript.
/// Protect the whole chunk so subtitle processing cannot change its operators
/// or variable names, including text surrounding superscripts and subscripts.
fn math_pieces(math: &str, out: &mut Vec<Piece>, unknown: &mut bool) {
    out.push(Piece::Tag("<span class=\"nocase\">"));
    let mut rest = math;
    let mut plain = String::new();
    while let Some(pos) = rest.find(['^', '_']) {
        plain.push_str(&rest[..pos]);
        let (open, close) = if rest[pos..].starts_with('^') {
            ("<sup>", "</sup>")
        } else {
            ("<sub>", "</sub>")
        };
        let after = &rest[pos + 1..];
        let (script, remainder) = if let Some(inner) = after.strip_prefix('{') {
            let mut depth = 1usize;
            let end = inner
                .char_indices()
                .find(|(_, c)| {
                    match c {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    depth == 0
                })
                .map_or(inner.len(), |(i, _)| i);
            (&inner[..end], inner.get(end + 1..).unwrap_or(""))
        } else if let Some(command) = after.strip_prefix('\\') {
            let len = 1 + command
                .chars()
                .take_while(char::is_ascii_alphabetic)
                .map(char::len_utf8)
                .sum::<usize>();
            (&after[..len], &after[len..])
        } else {
            let len = after.chars().next().map_or(0, char::len_utf8);
            (&after[..len], &after[len..])
        };
        tex_pieces(&std::mem::take(&mut plain), out, unknown);
        out.push(Piece::Tag(open));
        tex_pieces(script, out, unknown);
        out.push(Piece::Tag(close));
        rest = remainder;
    }
    plain.push_str(rest);
    tex_pieces(&plain, out, unknown);
    out.push(Piece::Tag("</span>"));
}

/// Commands whose argument is shown as-is.
const TRANSPARENT: [&str; 16] = [
    "ensuremath",
    "mathrm",
    "mathit",
    "mathbf",
    "mathsf",
    "mathtt",
    "mathcal",
    "mathnormal",
    "text",
    "textrm",
    "textup",
    "textnormal",
    "mbox",
    "hbox",
    "url",
    "nolinkurl",
];

/// Formatting commands that take an argument, and their CSL tags.
fn formatting(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "emph" | "textit" | "textsl" | "mkbibemph" | "mkbibitalic" => ("<i>", "</i>"),
        "textbf" | "mkbibbold" => ("<b>", "</b>"),
        "textsc" => ("<span style=\"font-variant:small-caps;\">", "</span>"),
        "textsuperscript" | "mkbibsuperscript" => ("<sup>", "</sup>"),
        "textsubscript" | "mkbibsubscript" => ("<sub>", "</sub>"),
        _ => return None,
    })
}

/// Old-style declarations such as `{\em text}` that apply to the rest of a group.
fn declaration(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "em" | "it" | "itshape" | "sl" | "slshape" => ("<i>", "</i>"),
        "bf" | "bfseries" => ("<b>", "</b>"),
        "sc" | "scshape" => ("<span style=\"font-variant:small-caps;\">", "</span>"),
        _ => return None,
    })
}

/// Unicode for common text and math symbol commands.
fn tex_symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ϵ",
        "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "vartheta" => "ϑ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "varpi" => "ϖ",
        "rho" => "ρ",
        "varrho" => "ϱ",
        "sigma" => "σ",
        "varsigma" => "ς",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "ϕ",
        "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "times" => "×",
        "pm" => "±",
        "mp" => "∓",
        "cdot" => "·",
        "div" => "÷",
        "le" | "leq" => "≤",
        "ge" | "geq" => "≥",
        "ne" | "neq" => "≠",
        "approx" => "≈",
        "sim" => "∼",
        "simeq" => "≃",
        "equiv" => "≡",
        "propto" => "∝",
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "sum" => "∑",
        "prod" => "∏",
        "int" => "∫",
        "sqrt" => "√",
        "to" | "rightarrow" => "→",
        "leftarrow" => "←",
        "Rightarrow" => "⇒",
        "Leftarrow" => "⇐",
        "leftrightarrow" => "↔",
        "Leftrightarrow" => "⇔",
        "uparrow" => "↑",
        "downarrow" => "↓",
        "in" => "∈",
        "notin" => "∉",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "cup" => "∪",
        "cap" => "∩",
        "forall" => "∀",
        "exists" => "∃",
        "emptyset" | "varnothing" => "∅",
        "circ" => "∘",
        "prime" => "′",
        "ell" => "ℓ",
        "hbar" => "ℏ",
        "degree" | "textdegree" => "°",
        "ldots" | "dots" | "textellipsis" => "…",
        "textendash" => "–",
        "textemdash" => "—",
        "textquoteleft" => "‘",
        "textquoteright" => "’",
        "textquotedblleft" => "“",
        "textquotedblright" => "”",
        "lq" | "grq" => "‘",
        "rq" => "’",
        "glqq" | "quotedblbase" | "textquotestraightdblbase" => "„",
        "grqq" => "“",
        "glq" | "quotesinglbase" | "textquotestraightbase" => "‚",
        "guillemotleft" | "flqq" => "«",
        "guillemotright" | "frqq" => "»",
        "guilsinglleft" | "flq" => "‹",
        "guilsinglright" | "frq" => "›",
        "textquotedbl" | "dq" => "\"",
        "S" | "textsection" => "§",
        "P" | "textparagraph" => "¶",
        "copyright" | "textcopyright" => "©",
        "textregistered" => "®",
        "texttrademark" => "™",
        "euro" | "texteuro" => "€",
        "pounds" | "textsterling" => "£",
        "yen" | "textyen" => "¥",
        "textmu" | "micro" => "µ",
        "dag" | "textdagger" => "†",
        "ddag" | "textdaggerdbl" => "‡",
        "textbullet" => "•",
        "ae" => "æ",
        "AE" => "Æ",
        "oe" => "œ",
        "OE" => "Œ",
        "o" => "ø",
        "O" => "Ø",
        "aa" => "å",
        "AA" => "Å",
        "ss" => "ß",
        "l" => "ł",
        "L" => "Ł",
        "i" => "ı",
        "LaTeX" => "LaTeX",
        "TeX" => "TeX",
        "BibTeX" => "BibTeX",
        "textbackslash" => "\\",
        "textasciitilde" => "~",
        "textasciicircum" => "^",
        "textunderscore" => "_",
        "nobreakspace" => "\u{E005}",
        _ => return None,
    })
}

/// Translate TeX in a field: formatting commands and declarations become CSL
/// tags, symbol commands become Unicode, wrapper commands keep their
/// argument, and anything else is kept as written and sets `unknown`.
fn tex_pieces(text: &str, out: &mut Vec<Piece>, unknown: &mut bool) {
    let mut buf = String::new();
    let mut chars = text.char_indices().peekable();
    // Open brace groups; index 0 is the whole text.
    let mut groups: Vec<Group> = vec![Group::default()];
    let flush = |buf: &mut String, out: &mut Vec<Piece>| {
        if !buf.is_empty() {
            out.push(Piece::Text(std::mem::take(buf)));
        }
    };
    while let Some((i, c)) = chars.next() {
        if let Some(tag) = written_tag(&text[i..]) {
            flush(&mut buf, out);
            out.push(Piece::Written(tag));
            chars.by_ref().take(tag.len() - 1).for_each(drop);
            continue;
        }
        match c {
            ESCAPE => {
                buf.push(c);
                buf.extend(chars.next().map(|(_, c)| c));
            }
            '~' => buf.push(NBSPACE),
            '`' if chars.peek().is_some_and(|(_, c)| *c == '`') => {
                chars.next();
                buf.push('“');
            }
            '\'' if chars.peek().is_some_and(|(_, c)| *c == '\'') => {
                chars.next();
                buf.push('”');
            }
            '`' => buf.push('‘'),
            '\\' => {
                let name: String = text[i + 1..].chars().take_while(char::is_ascii_alphabetic).collect();
                if name.is_empty() {
                    // Control symbols: spacing commands and escaped characters.
                    match chars.next().map(|(_, s)| s) {
                        Some(',' | ';' | ':' | ' ' | '~' | '\\') => buf.push(' '),
                        Some('!' | '-' | '/') | None => {}
                        Some(other) => buf.push(other),
                    }
                    continue;
                }
                for _ in 0..name.chars().count() {
                    chars.next();
                }
                if let Some(symbol) = tex_symbol(&name) {
                    buf.push_str(symbol);
                    // `\alpha{}` or `\alpha ` ends the command name.
                    let mut ahead = chars.clone();
                    if ahead.next().is_some_and(|(_, c)| c == '{') && ahead.next().is_some_and(|(_, c)| c == '}') {
                        chars.next();
                        chars.next();
                    } else if chars.peek().is_some_and(|(_, c)| *c == ' ') {
                        chars.next();
                    }
                    continue;
                }
                if let Some((open, close)) = declaration(&name) {
                    flush(&mut buf, out);
                    out.push(Piece::Tag(open));
                    if let Some(group) = groups.last_mut() {
                        group.closes.push(close);
                    }
                    if chars.peek().is_some_and(|(_, c)| *c == ' ') {
                        chars.next();
                    }
                    continue;
                }
                let mut skipped_space = false;
                while chars.peek().is_some_and(|(_, c)| c.is_whitespace()) {
                    chars.next();
                    skipped_space = true;
                }
                let has_argument = chars.peek().is_some_and(|(_, c)| *c == '{');
                if has_argument {
                    chars.next();
                    let mut group = Group::default();
                    if let Some((open, close)) = formatting(&name) {
                        flush(&mut buf, out);
                        out.push(Piece::Tag(open));
                        group.closes.push(close);
                    } else if !TRANSPARENT.contains(&name.as_str()) {
                        // Unknown command: keep it, and its argument, as written.
                        buf.push('\\');
                        buf.push_str(&name);
                        buf.push('{');
                        group.literal = true;
                        *unknown = true;
                    }
                    groups.push(group);
                } else {
                    // Unknown command without an argument: keep it visible.
                    *unknown = true;
                    buf.push('\\');
                    buf.push_str(&name);
                    if skipped_space {
                        buf.push(' ');
                    }
                }
            }
            '{' => groups.push(Group::default()),
            '}' => {
                if groups.len() > 1
                    && let Some(group) = groups.pop()
                {
                    if group.literal {
                        buf.push('}');
                        // A brace group right after is the command's next argument.
                        if chars.peek().is_some_and(|(_, c)| *c == '{') {
                            chars.next();
                            buf.push('{');
                            groups.push(Group {
                                literal: true,
                                ..Group::default()
                            });
                            continue;
                        }
                    }
                    if !group.closes.is_empty() {
                        flush(&mut buf, out);
                        out.extend(group.closes.into_iter().rev().map(Piece::Tag));
                    }
                }
            }
            _ => buf.push(c),
        }
    }
    flush(&mut buf, out);
    for group in groups.into_iter().rev() {
        out.extend(group.closes.into_iter().rev().map(Piece::Tag));
    }
}

/// An open brace group while translating TeX.
#[derive(Default)]
struct Group {
    /// CSL tags to close when the group ends.
    closes: Vec<&'static str>,
    /// The group is the argument of an unknown command kept as written.
    literal: bool,
}

/// Render pieces as CSL rich text, escaping markup characters in text.
fn render(pieces: &[Piece]) -> String {
    let mut out = String::new();
    for piece in pieces {
        match piece {
            Piece::Text(text) => {
                for c in text.chars() {
                    match c {
                        '&' => out.push_str("&amp;"),
                        '<' => out.push_str("&lt;"),
                        '>' => out.push_str("&gt;"),
                        c => out.push(c),
                    }
                }
            }
            Piece::Tag(tag) | Piece::Written(tag) => out.push_str(tag),
        }
    }
    let out = out.replace("<span class=\"nocase\"></span>", "");
    clean(&out)
}

// ---------- Small helpers ----------

/// Identifiers are verbatim, with a small set of exporter escapes. Never run
/// general TeX typography or commands over a path (notably `--` and `~`).
fn decode_identifier(value: &str) -> String {
    // Use the same literal-symbol decoder as ordinary fields, once, without
    // running general TeX typography over an identifier or URL.
    let protected = super::resolve::protect_backslashes(value);
    let value = protected.as_ref();
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            ESCAPE => {
                out.push(ch);
                out.extend(chars.next());
            }
            '\\' if chars
                .peek()
                .is_some_and(|ch| matches!(ch, '\\' | '_' | '%' | '&' | '#' | '$' | '~' | ':')) =>
            {
                out.extend(chars.next())
            }
            _ => out.push(ch),
        }
    }
    clean(&out)
}

/// Read only a whole, recognized wrapper, never guess an address from prose.
fn command_url(value: &str) -> Option<&str> {
    fn group(value: &str) -> Option<(&str, &str)> {
        let value = value.trim_start().strip_prefix('{')?;
        let mut depth = 1usize;
        for (index, ch) in value.char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return Some((&value[..index], &value[index + 1..]));
            }
        }
        None
    }
    let value = value.trim();
    let (rest, href) = value
        .strip_prefix("\\url")
        .map(|s| (s, false))
        .or_else(|| value.strip_prefix("\\href").map(|s| (s, true)))?;
    let (url, rest) = group(rest)?;
    let rest = if href { group(rest)?.1 } else { rest };
    rest.trim().is_empty().then_some(url)
}

/// Plain text of a field: TeX symbols decoded, formatting removed.
fn strip_tex(text: &str, unknown: &mut bool) -> String {
    let mut pieces = Vec::new();
    tex_pieces(text, &mut pieces, unknown);
    pieces
        .into_iter()
        .filter_map(|p| match p {
            Piece::Text(text) => Some(text),
            Piece::Written(tag) => Some(tag.to_owned()),
            Piece::Tag(_) => None,
        })
        .collect()
}

/// Collapse internal whitespace (BibTeX values often span lines) and turn
/// literal-symbol placeholders back into literal braces and backslashes.
fn clean(s: &str) -> String {
    let words = s.split_whitespace();
    // Size the result without retaining tokens or an intermediate joined
    // string. In particular, whitespace-heavy fields must not retain s.len().
    let capacity = words
        .clone()
        .map(|word| word.len() + 1)
        .sum::<usize>()
        .saturating_sub(1);
    let mut out = String::with_capacity(capacity);
    for (i, word) in words.enumerate() {
        if i != 0 {
            out.push(' ');
        }
        if !word.contains([
            ESCAPE,
            LEFT_BRACE,
            RIGHT_BRACE,
            BACKSLASH,
            HYPHEN,
            NBSPACE,
            NARROW_NBSPACE,
        ]) {
            out.push_str(word);
            continue;
        }
        let mut chars = word.chars();
        while let Some(c) = chars.next() {
            match c {
                ESCAPE => out.extend(chars.next()),
                LEFT_BRACE => out.push('{'),
                RIGHT_BRACE => out.push('}'),
                BACKSLASH => out.push('\\'),
                HYPHEN => out.push('-'),
                NBSPACE => out.push('\u{a0}'),
                NARROW_NBSPACE => out.push('\u{202f}'),
                c => out.push(c),
            }
        }
    }
    out
}

/// English text for the BibLaTeX type keys that describe theses and reports.
fn readable_genre(key: &str) -> Option<&'static str> {
    Some(match key.to_ascii_lowercase().as_str() {
        "phdthesis" => "PhD thesis",
        "mathesis" | "mastersthesis" => "Master's thesis",
        "candthesis" => "Candidate thesis",
        "techreport" => "Technical report",
        "resreport" => "Research report",
        "software" => "Computer software",
        "datacd" => "CD-ROM",
        "audiocd" => "Audio CD",
        _ => return None,
    })
}

/// Map a BibTeX/BibLaTeX entry type to the closest CSL item type.
pub fn csl_type(kind: &str) -> &'static str {
    match kind {
        "article" => "article-journal",
        "book" | "mvbook" | "proceedings" | "mvproceedings" | "collection" | "mvcollection" | "booklet" | "manual" => {
            "book"
        }
        "inbook" | "incollection" | "bookinbook" | "suppbook" | "suppcollection" => "chapter",
        "inproceedings" | "conference" => "paper-conference",
        "thesis" | "phdthesis" | "mastersthesis" => "thesis",
        "report" | "techreport" => "report",
        "online" | "www" | "electronic" => "webpage",
        "video" | "movie" => "motion_picture",
        "audio" | "music" => "song",
        "jurisdiction" => "legal_case",
        "legislation" => "legislation",
        "dataset" => "dataset",
        "software" => "software",
        "patent" => "patent",
        "unpublished" => "manuscript",
        _ => "document",
    }
}

/// Decode literal symbols while retaining internal whitespace in paths/keys.
pub(super) fn literal_value(encoded: &str) -> String {
    let mut text = String::new();
    let mut chars = encoded.trim().chars();
    while let Some(c) = chars.next() {
        match c {
            ESCAPE => text.extend(chars.next()),
            LEFT_BRACE => text.push('{'),
            RIGHT_BRACE => text.push('}'),
            BACKSLASH => text.push('\\'),
            c => text.push(c),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(chunks: &[Chunk]) -> String {
        let pieces = pieces_from_chunks(chunks.iter(), &mut false);
        render(&pieces)
    }

    #[test]
    fn markup_characters_in_titles_are_escaped() {
        assert_eq!(
            title(&[Chunk::Normal("Less <Than> & More".into())]),
            "Less &lt;Than&gt; &amp; More"
        );
    }

    #[test]
    fn whole_html_tags_in_titles_are_markup() {
        for (source, read) in [
            (
                "Notes on <i>Larus</i>, H<sub>2</sub>O and <i>E</i>",
                "Notes on <i>Larus</i>, H<sub>2</sub>O and <i>E</i>",
            ),
            ("<b>A <i>b</i></b>", "<b>A <i>b</i></b>"),
            ("If x <i> y", "If x &lt;i&gt; y"),
            ("<i></i> and <a>b</a>", "&lt;i&gt;&lt;/i&gt; and &lt;a&gt;b&lt;/a&gt;"),
            // `\textless{}i\textgreater{}`: written on purpose as characters, not as a tag.
            ("A \u{E002}<i\u{E002}>b\u{E002}</i\u{E002}>", "A &lt;i&gt;b&lt;/i&gt;"),
            ("A &lt;i&gt;b&lt;/i&gt;", "A &amp;lt;i&amp;gt;b&amp;lt;/i&amp;gt;"),
        ] {
            assert_eq!(title(&[Chunk::Normal(source.into())]), read);
        }
    }
}

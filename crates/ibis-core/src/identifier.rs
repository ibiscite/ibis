//! Recognition, identity and public links for pasted identifiers.

mod location;
mod recording;
pub use location::{BrowserPage, pdf_page_link, text_link};
pub use recording::{recording_link, shared_recording_link};

use crate::citable::PublicUrl;
use crate::scan::Work;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// A recognized identifier in canonical form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Identifier {
    pub kind: String,
    pub value: String,
}

impl Identifier {
    pub fn new(kind: &str, value: String) -> Self {
        Self {
            kind: kind.into(),
            value,
        }
    }

    /// The work this names, as the library knows it: an arXiv number without
    /// the version that was asked for.
    pub fn of_work(&self) -> Self {
        let work = (self.kind == "arxiv").then(|| arxiv_id(&self.value)).flatten();
        Self::new(&self.kind, work.unwrap_or_else(|| self.value.clone()))
    }

    /// The arXiv number `text` gives with its version, when it is this work's.
    pub fn version_in(&self, text: &str) -> Option<String> {
        let asked = parse_asked(text).filter(|asked| asked.of_work() == *self)?;
        Some(asked.value)
    }

    /// A public resolver address, constructed without contacting the resolver.
    pub fn public_link(&self) -> Option<String> {
        let scheme = SCHEMES.iter().find(|scheme| scheme.name == self.kind)?;
        let value = scheme.read(&self.value, true)?;
        let link = match scheme.name {
            "url" => value,
            "doi" => doi_link(&value),
            _ => scheme.link.replace("{id}", &value),
        };
        Some(link)
    }
}

struct Scheme {
    name: &'static str,
    prefixes: &'static [&'static str],
    hosts: &'static [&'static str],
    bare: bool,
    fields: &'static [&'static str],
    normalize: fn(&str) -> Option<String>,
    link: &'static str,
}

/// The one for arXiv.
const ARXIV: &Scheme = &SCHEMES[2];

const SCHEMES: &[Scheme] = &[
    Scheme {
        name: "doi",
        prefixes: &["doi"],
        hosts: &["doi.org/", "dx.doi.org/"],
        bare: true,
        fields: &["DOI"],
        normalize: doi,
        link: "https://doi.org/{id}",
    },
    Scheme {
        name: "isbn",
        prefixes: &["isbn-13", "isbn-10", "isbn"],
        hosts: &["openlibrary.org/isbn/"],
        bare: true,
        fields: &["ISBN"],
        normalize: isbn,
        link: "https://openlibrary.org/isbn/{id}",
    },
    Scheme {
        name: "arxiv",
        prefixes: &["arxiv"],
        hosts: &["arxiv.org/abs/", "arxiv.org/pdf/", "arxiv.org/html/"],
        bare: true,
        fields: &[],
        normalize: arxiv_id,
        link: "https://arxiv.org/abs/{id}",
    },
    Scheme {
        name: "pmid",
        prefixes: &["pmid"],
        hosts: &["pubmed.ncbi.nlm.nih.gov/", "ncbi.nlm.nih.gov/pubmed/"],
        bare: false,
        fields: &["PMID"],
        normalize: digits,
        link: "https://pubmed.ncbi.nlm.nih.gov/{id}/",
    },
    Scheme {
        name: "pmcid",
        prefixes: &["pmcid"],
        hosts: &["pmc.ncbi.nlm.nih.gov/articles/", "ncbi.nlm.nih.gov/pmc/articles/"],
        bare: true,
        fields: &["PMCID"],
        normalize: pmcid,
        link: "https://pmc.ncbi.nlm.nih.gov/articles/{id}/",
    },
    Scheme {
        name: "rfc",
        prefixes: &["rfc"],
        hosts: &[
            "rfc-editor.org/rfc/rfc",
            "rfc-editor.org/info/rfc",
            "datatracker.ietf.org/doc/html/rfc",
            "datatracker.ietf.org/doc/rfc",
        ],
        bare: false,
        fields: &[],
        normalize: digits,
        link: "https://www.rfc-editor.org/rfc/rfc{id}.html",
    },
    Scheme {
        name: "patent",
        prefixes: &["patent"],
        hosts: &["patents.google.com/patent/"],
        bare: true,
        fields: &[],
        normalize: patent,
        link: "https://worldwide.espacenet.com/patent/search?q=pn%3D{id}",
    },
    Scheme {
        name: "url",
        prefixes: &[],
        hosts: &[],
        bare: false,
        fields: &["URL"],
        normalize: public_url,
        link: "{id}",
    },
];

impl Scheme {
    fn prefix<'a>(&self, text: &'a str) -> Option<&'a str> {
        self.prefixes.iter().find_map(|prefix| {
            let rest = strip_prefix_ci(text, prefix)?;
            match rest.as_bytes().first()? {
                b':' => Some(rest[1..].trim()),
                b' ' | b'\t' | b'-' => Some(rest.trim_start_matches([' ', '\t', '-'])),
                b'0'..=b'9' if matches!(self.name, "rfc" | "isbn") => Some(rest),
                _ => None,
            }
        })
    }

    fn read(&self, text: &str, field: bool) -> Option<String> {
        self.read_as(text, field, self.normalize)
    }

    fn read_as(&self, text: &str, field: bool, normalize: fn(&str) -> Option<String>) -> Option<String> {
        let text = text.trim();
        if self.name == "url" {
            return (field
                || ["https://", "http://", "www."]
                    .iter()
                    .any(|p| strip_prefix_ci(text, p).is_some()))
            .then(|| public_url(text))
            .flatten();
        }
        if self.name == "patent"
            && let Some(value) = strip_link(text, &["worldwide.espacenet.com/patent/search?q=pn%3D"])
        {
            return patent(&percent_decode(link_path(value)));
        }
        if let Some(path) = strip_link(text, self.hosts) {
            if self.name == "doi" {
                let path = path.split('#').next()?;
                let (path, query) = path.split_once('?').unwrap_or((path, ""));
                if doi_parameters(query).next().is_some() {
                    return None;
                }
                return linked_doi(path);
            }
            let decoded = percent_decode(link_path(path));
            let path = decoded.as_ref();
            let path = match self.name {
                "arxiv" => path.trim_end_matches(".pdf"),
                "rfc" => path.trim_end_matches(".html").trim_end_matches(".txt"),
                "patent" => path.split('/').next()?,
                _ => path,
            };
            return normalize(path);
        }
        if let Some(value) = self.prefix(text) {
            if self.name == "doi" {
                return self.read(value, true);
            }
            return normalize(value);
        }
        let bare = self.bare && (self.name != "pmcid" || strip_prefix_ci(text, "PMC").is_some());
        (field || bare).then(|| normalize(text)).flatten()
    }
}

/// The identifier a complete search query names.
pub fn parse_query(query: &str) -> Option<Identifier> {
    let query = query.trim();
    if query.len() > MAX_QUERY_LEN {
        return None;
    }
    let text = trim_wrapping(query);
    SCHEMES.iter().find_map(|scheme| {
        // A URL can end in punctuation that belongs to its path or query.
        let candidate = if scheme.name == "url" && !query.starts_with(['(', '[', '<', '{']) {
            query
        } else {
            text
        };
        scheme
            .read(candidate, false)
            .map(|value| Identifier::new(scheme.name, value))
    })
}

/// Open the complete input, keeping an explicitly requested preprint version.
/// A bare number can name a PMID here, without changing ordinary library searches.
pub fn open_link(query: &str) -> Option<String> {
    let query = query.trim();
    let id = if query.bytes().all(|b| b.is_ascii_digit()) {
        parse_asked(query)?
    } else {
        parse_query(query)?
    };
    if id.kind == "arxiv" {
        // A www host with a seven-digit path can resemble archive.subject/YYMMNNN.
        if strip_prefix_ci(query, "www.").is_some() && strip_link(query, ARXIV.hosts).is_none() {
            return public_url(query);
        }
        return Some(ARXIV.link.replace("{id}", &id.version_in(query)?));
    }
    id.public_link()
}

pub(crate) fn is_bare_isbn(query: &str) -> bool {
    isbn(trim_wrapping(query.trim())).is_some()
}

/// The DOI named by a complete input. Resolver query and fragment parameters
/// belong to the URL, while encoded delimiters remain part of the DOI.
pub fn public_doi(text: &str) -> Option<String> {
    parse_query(text).filter(|id| id.kind == "doi").map(|id| id.value)
}

/// A canonical Wikidata item id, as returned by Wikibase and stored on a work.
pub fn wikidata_qid(id: &str) -> Option<&str> {
    let digits = id.strip_prefix('Q')?;
    (!digits.starts_with('0') && digits.parse::<u64>().is_ok() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then_some(id)
}

/// The identifiers accepted by an explicit online lookup, as the library knows
/// them. In this context an unprefixed number can name a PMID.
pub fn parse_lookup(text: &str) -> Option<Identifier> {
    lookup_as(text, arxiv_id)
}

/// [`parse_lookup`] for asking online: an arXiv number keeps the version it
/// names, so that no other version answers for it.
pub fn parse_asked(text: &str) -> Option<Identifier> {
    lookup_as(text, arxiv_version)
}

fn lookup_as(text: &str, arxiv: fn(&str) -> Option<String>) -> Option<Identifier> {
    let text = text.trim();
    if text.len() > MAX_QUERY_LEN {
        return None;
    }
    let text = trim_wrapping(text);
    SCHEMES
        .iter()
        .find_map(|scheme| {
            matches!(scheme.name, "doi" | "isbn" | "pmid" | "arxiv")
                .then(|| {
                    let normalize = if scheme.name == "arxiv" {
                        arxiv
                    } else {
                        scheme.normalize
                    };
                    scheme.read_as(text, scheme.name == "pmid", normalize)
                })
                .flatten()
                .map(|value| Identifier::new(scheme.name, value))
        })
        .or_else(|| publisher_doi(text).map(|doi| Identifier::new("doi", doi)))
}

fn doi_parameters(query: &str) -> impl Iterator<Item = &str> {
    query.split('&').filter_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        percent_decode(key).eq_ignore_ascii_case("doi").then_some(value)
    })
}

fn linked_doi(value: &str) -> Option<String> {
    let value = percent_decode(value);
    if value.len() > MAX_QUERY_LEN || value.match_indices("/10.").any(|(at, _)| valid_doi(&value[at + 1..])) {
        return None;
    }
    doi(&value)
}

/// Extract a DOI from a publisher's URL without visiting the publisher or
/// forwarding any other part of the URL.
fn publisher_doi(text: &str) -> Option<String> {
    let public = PublicUrl::new(text)?;
    let url = url::Url::parse(public.as_str()).ok()?;
    if !matches!(url.scheme(), "https" | "http") || url.host_str() == Some("web.archive.org") {
        return None;
    }
    let path = percent_decode(url.path());
    let mut parameters = doi_parameters(url.query().unwrap_or_default());
    let parameter = parameters.next();
    if let Some((_, suffix)) = path.split_once("/10.") {
        // A publisher can append a page name or private path to a DOI.
        let suffix = ["/abstract", "/full", "/pdf", "/epdf", "/fulltext"]
            .into_iter()
            .find_map(|end| suffix.strip_suffix(end))
            .unwrap_or(suffix);
        if parameter.is_some() || suffix.split_once('/')?.1.contains('/') {
            return None;
        }
        return public_doi(&format!("10.{suffix}"));
    }
    // Publisher parameters carry identifiers, so a literal + is data.
    if parameters.next().is_some() {
        return None;
    }
    linked_doi(parameter?)
}

const ARXIV_DOI_PREFIX: &str = "10.48550/arxiv.";

/// The equivalent DOI of a canonical arXiv ID.
pub fn arxiv_doi(id: &str) -> String {
    format!("{ARXIV_DOI_PREFIX}{id}")
}

/// The repository identifier of an arXiv DOI.
pub fn arxiv_from_doi(doi: &str) -> Option<String> {
    arxiv_id(strip_prefix_ci(doi, ARXIV_DOI_PREFIX)?)
}

/// The arXiv number a lookup asks for, with the version it names, whether as
/// itself or as an arXiv DOI.
pub fn arxiv_asked(id: &Identifier) -> Option<String> {
    match id.kind.as_str() {
        "arxiv" => arxiv_version(&id.value),
        "doi" => arxiv_version(strip_prefix_ci(&id.value, ARXIV_DOI_PREFIX)?),
        _ => None,
    }
}

/// A specific version, whether written as an arXiv number or its DOI.
pub fn arxiv_version_asked(id: &Identifier) -> Option<String> {
    let asked = arxiv_asked(id)?;
    (arxiv_id(&asked)? != asked).then_some(asked)
}

/// A version identifies the requested draft only when the DOI names that work.
/// A journal article can carry an arXiv link to its preprint as well.
pub fn version_of_doi(version: &str, doi: &str) -> bool {
    arxiv_from_doi(doi).is_some_and(|work| Some(work) == arxiv_id(version))
}

/// Explicit arXiv markings on a page. Bare numbers in running text are
/// easily confused with dates, section numbers and other references.
pub fn arxiv_ids_in(text: &str) -> impl Iterator<Item = String> + '_ {
    let words = words(text);
    (0..words.len()).filter_map(move |at| marked_at(&words, at, ARXIV, 2))
}

/// Every identifier written in running text and marked as one, each once: DOIs
/// first, then the others in order. The same reading for all who check a
/// reference, so none they could look up is passed over.
pub fn identifiers_in(text: &str) -> Vec<Identifier> {
    let mut found: Vec<_> = (dois_in(text).into_iter())
        .map(|doi| Identifier::new("doi", doi))
        .collect();
    let words = words(text);
    for at in 0..words.len() {
        for scheme in SCHEMES.iter().filter(|scheme| !matches!(scheme.name, "doi" | "url")) {
            let longest = if scheme.name == "isbn" { 6 } else { 2 };
            if let Some(value) = marked_at(&words, at, scheme, longest) {
                let id = Identifier::new(scheme.name, value);
                if !found.contains(&id) {
                    found.push(id);
                }
            }
        }
    }
    found
}

fn words(text: &str) -> Vec<&str> {
    text.split_whitespace()
        .map(|word| word.trim_start_matches(['(', '[', '<', '{']))
        .collect()
}

/// The identifier of `scheme` whose mark starts at `words[at]`: its name, its
/// address, or for arXiv the `abs/` that bibliographies of computer science give.
fn marked_at(words: &[&str], at: usize, scheme: &Scheme, longest: usize) -> Option<String> {
    let word = words[at];
    let named = |name: &&str| strip_prefix_ci(word, name).is_some();
    if word.len() > MAX_QUERY_LEN
        || !(scheme.prefixes.iter().any(named)
            || strip_link(word, scheme.hosts).is_some()
            || scheme.name == "arxiv" && named(&"abs/")
            || scheme.name == "pmcid" && named(&"PMC"))
    {
        return None;
    }
    let normalize = if scheme.name == "arxiv" {
        arxiv_version
    } else {
        scheme.normalize
    };
    (1..=longest.min(words.len() - at)).find_map(|count| {
        let text = words[at..at + count].join(" ");
        let text = trim_wrapping(&text);
        let text = text.strip_prefix("abs/").unwrap_or(text);
        scheme.read_as(text, false, normalize)
    })
}

/// Longer pasted text is searched as words, never as an identifier.
const MAX_QUERY_LEN: usize = 512;

/// The most DOIs [`dois_in`] reports for one text. A caller that needs every
/// DOI of a text treats a result this long as incomplete.
pub const MAX_DOIS_FOUND: usize = 32;

/// Each DOI written in running text, canonical, in order: bare (`10.…/…`),
/// after `doi:` or inside a web address. A DOI is one word, so it ends at
/// white space, and sentence punctuation after it is not part of it. Each
/// word is read once and gives at most one DOI. Stops after [`MAX_DOIS_FOUND`].
pub fn dois_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for word in text.split_whitespace() {
        if !word.contains("10.") && !word.contains('%') {
            continue;
        }
        let link = word.trim_start_matches(['(', '[', '<', '{', '"', '\'', '“', '‘']);
        let link = strip_prefix_ci(link, "url:").unwrap_or(link);
        // Markdown links and HTML attributes can wrap an address without a scheme.
        let link = match link.split_once("//") {
            Some((before, _)) if before.ends_with(['(', '[', '<', '=', '"', '\'']) => &link[before.len()..],
            _ => link,
        };
        let relative = link.starts_with("//");
        let scheme = link.split_once("://").map(|(head, _)| head);
        let authority = link.split(['/', '?', '#']).next().unwrap_or_default();
        if authority.contains('@') {
            continue;
        }
        let host = authority.split(':').next().unwrap_or_default();
        let domain = host
            .trim_end_matches('.')
            .rsplit_once('.')
            .is_some_and(|(_, last)| last.starts_with(char::is_alphabetic));
        let value = if relative || scheme.is_some() || domain {
            if link.len() > 8192 {
                continue;
            }
            let link = trim_wrapping(link.trim_end_matches(['"', '\'', '”', '’']));
            let link = match scheme {
                _ if relative => Cow::Owned(format!("https:{link}")),
                Some(head) => Cow::Borrowed(&link[head.rfind([':', '(', '[', '<']).map_or(0, |at| at + 1)..]),
                None => Cow::Owned(format!("https://{link}")),
            };
            SCHEMES[0].read(&link, false).or_else(|| publisher_doi(&link))
        } else {
            // The suffix of a bare DOI can contain '?' and '#'. Never lift
            // one out of an unrecognised address or its parameters.
            let candidate = strip_prefix_ci(link, "doi:").unwrap_or(link);
            if candidate.len() > MAX_QUERY_LEN {
                continue;
            }
            doi(trim_wrapping(candidate))
        };
        if let Some(value) = value {
            found.push(value);
            if found.len() == MAX_DOIS_FOUND {
                break;
            }
        }
    }
    found
}

/// Read a complete identifier at the start of a pasted list, before citation
/// punctuation is considered. The returned label omits surrounding punctuation.
pub(crate) fn parse_token<'a>(text: &'a str, work: &mut Work<'_>) -> Option<(&'a str, Identifier, &'a str)> {
    // Never search the entire remaining paste for a word boundary. Identifiers
    // already have a fixed bound; oversized words are handled by the outer scan.
    let mut bound = text.len().min(MAX_QUERY_LEN + 1);
    while !text.is_char_boundary(bound) {
        bound -= 1;
    }
    let head = &text[..bound];
    let end = work.find(head, char::is_whitespace).unwrap_or(head.len());
    if !work.spend(end) {
        return None;
    }
    if (end < head.len() || bound == text.len())
        && let Some(value) = parse_query(&text[..end])
    {
        return Some((trim_wrapping(&text[..end]), value, &text[end..]));
    }
    // Strict identifiers such as PMID stop at a separator. The complete DOI
    // attempt above always wins if punctuation belongs to its suffix.
    if let Some(end) = text[..end].find([',', ';'])
        && work.spend(end)
        && let Some(value) = parse_query(&text[..end])
    {
        return Some((trim_wrapping(&text[..end]), value, &text[end..]));
    }
    if end > MAX_QUERY_LEN || end == head.len() && bound < text.len() {
        return None;
    }
    let prefix = text[..end].trim_end_matches(':');
    let scheme = SCHEMES.iter().find(|scheme| {
        scheme.prefixes.iter().any(|p| prefix.eq_ignore_ascii_case(p))
            || scheme.name == "isbn" && matches!(prefix, "978" | "979")
            || scheme.name == "patent" && patent_country(prefix)
    })?;
    let multi_part = matches!(scheme.name, "isbn" | "patent");
    let spaced_doi = scheme.name == "doi";
    let mut best = None;

    for end in head
        .char_indices()
        .filter_map(|(i, c)| (c.is_whitespace() || !spaced_doi && matches!(c, ',' | ';')).then_some(i))
        .chain([head.len()])
    {
        if end > MAX_QUERY_LEN {
            break;
        }
        if !work.spend(end) {
            return None;
        }
        if let Some(value) = parse_query(&text[..end]) {
            best = Some((trim_wrapping(&text[..end]), value, &text[end..]));
            if !multi_part {
                break;
            }
        } else if best.is_some()
            && !text[prefix.len()..end]
                .trim_start_matches(':')
                .chars()
                .all(|c| c.is_ascii_digit() || c.is_whitespace() || matches!(c, '-' | '/'))
        {
            break;
        }
    }
    best
}

/// Drop sentence punctuation and unbalanced brackets around a pasted
/// identifier, keeping brackets that belong to it, as in `10.1000/abc(1)`.
fn trim_wrapping(mut q: &str) -> &str {
    loop {
        let before = q;
        q = q.trim_end_matches(['.', ',', ';', ':']).trim();
        for (open, close) in [('(', ')'), ('[', ']'), ('<', '>'), ('{', '}')] {
            if q.starts_with(open) {
                q = &q[open.len_utf8()..];
            }
            if q.ends_with(close) && q.matches(open).count() < q.matches(close).count() {
                q = &q[..q.len() - close.len_utf8()];
            }
        }
        if q == before {
            return q;
        }
    }
}

fn with_equivalents(mut ids: Vec<Identifier>) -> Vec<Identifier> {
    let equivalents = ids
        .iter()
        .filter_map(|id| match id.kind.as_str() {
            "arxiv" => Some(Identifier::new("doi", arxiv_doi(&id.value))),
            "doi" => arxiv_from_doi(&id.value).map(|v| Identifier::new("arxiv", v)),
            "patent" => {
                let kind = id.value.get(2..)?.find(|c: char| c.is_ascii_alphabetic())?;
                Some(Identifier::new("patent", id.value[..kind + 2].into()))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    ids.extend(equivalents);
    let order = |id: &Identifier| SCHEMES.iter().position(|scheme| scheme.name == id.kind);
    ids.sort_by(|a, b| order(a).cmp(&order(b)).then_with(|| a.value.cmp(&b.value)));
    ids.dedup();
    ids
}

/// The record's work DOI: its DOI field, or else a DOI its URL names.
pub fn record_doi(record: &crate::contract::Record) -> Option<String> {
    csl_doi(&record.csl)
}

pub fn csl_doi(csl: &crate::contract::Csl) -> Option<String> {
    let field = |name| csl.get(name).and_then(serde_json::Value::as_str);
    field("DOI")
        .and_then(|doi| SCHEMES[0].read(doi, true))
        .or_else(|| public_doi(field("URL")?))
}

/// Normalised CSL fields and source-neutral search-only identifiers.
pub fn of_record(record: &crate::contract::Record) -> Vec<Identifier> {
    let mut ids = Vec::new();
    for id in &record.identifiers {
        if id.value.len() <= MAX_QUERY_LEN
            && let Some(scheme) = SCHEMES.iter().find(|scheme| scheme.name == id.kind)
            && let Some(value) = scheme.read(&id.value, true)
        {
            ids.push(Identifier::new(scheme.name, value));
        }
    }
    for (field, value) in record.csl.entries() {
        let crate::contract::CslRef::Json(value) = value else {
            continue;
        };
        let Some(value) = value.as_str() else { continue };
        let mut add = |scheme: &Scheme, text, explicit| {
            if let Some(value) = scheme.read(text, explicit) {
                ids.push(Identifier::new(scheme.name, value));
                true
            } else {
                false
            }
        };
        for scheme in SCHEMES {
            if scheme.fields.contains(&field) {
                if scheme.name == "isbn" {
                    for part in value.split([',', ';']) {
                        if !add(scheme, part, true) {
                            for word in part.split_whitespace() {
                                add(scheme, word, true);
                            }
                        }
                    }
                } else {
                    add(scheme, value, true);
                }
            } else if field == "URL" {
                // Resolver links can also be found by their bare identifier.
                add(scheme, value, false);
            } else if matches!(field, "number" | "archive_location" | "note") {
                for line in value.lines().map(str::trim) {
                    if scheme.prefix(line).is_some()
                        || scheme.name == "pmcid" && strip_prefix_ci(line, "PMC").is_some()
                        || scheme.name == "patent" && field == "number"
                    {
                        add(scheme, line, false);
                    }
                }
            }
        }
    }
    with_equivalents(ids)
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

fn strip_link<'a>(text: &'a str, hosts: &[&str]) -> Option<&'a str> {
    let rest = ["https://", "http://", ""]
        .iter()
        .find_map(|s| strip_prefix_ci(text, s))?;
    let rest = strip_prefix_ci(rest, "www.").unwrap_or(rest);
    hosts.iter().find_map(|h| strip_prefix_ci(rest, h))
}

/// The path of a link, without a query string or fragment.
fn link_path(path: &str) -> &str {
    path.split(['?', '#']).next().unwrap_or(path).trim_end_matches('/')
}

/// Decode `%XX` escapes that a copied link may contain.
pub fn percent_decode(text: &str) -> Cow<'_, str> {
    percent_decode_str(text).decode_utf8().unwrap_or(Cow::Borrowed(text))
}

pub(crate) fn public_url(value: &str) -> Option<String> {
    PublicUrl::new(value)?;
    let url = match value.split_once("://") {
        Some(_) => url::Url::parse(value),
        None => url::Url::parse(&format!("https://{value}")),
    }
    .ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    PublicUrl::new(url.as_str())?;
    Some(url.into())
}

fn pmcid(value: &str) -> Option<String> {
    Some(format!(
        "PMC{}",
        digits(strip_prefix_ci(value, "PMC").unwrap_or(value))?
    ))
}

fn patent_country(text: &str) -> bool {
    ["US", "EP", "WO"]
        .iter()
        .any(|country| text.eq_ignore_ascii_case(country))
}

fn patent(text: &str) -> Option<String> {
    let country = text.get(..2)?;
    if !patent_country(country) {
        return None;
    }
    let rest = &text[2..];
    let rest = rest.trim_start_matches([' ', '-']);
    let (number, kind) = rest.split_at(
        rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, ' ' | '-' | '/')))
            .unwrap_or(rest.len()),
    );
    let number: String = number.chars().filter(char::is_ascii_digit).collect();
    let kind = kind.trim();
    if !(5..=13).contains(&number.len())
        || !(kind.is_empty()
            || kind.len() <= 2
                && kind.as_bytes()[0].is_ascii_alphabetic()
                && kind.as_bytes()[1..].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    Some(format!(
        "{}{number}{}",
        country.to_ascii_uppercase(),
        kind.to_ascii_uppercase()
    ))
}

/// A DOI body with the same validation for matching and for printed links.
fn doi(body: &str) -> Option<String> {
    valid_doi(body).then(|| body.to_lowercase())
}

fn valid_doi(body: &str) -> bool {
    let Some((prefix, suffix)) = body.split_once('/') else {
        return false;
    };
    let Some(registrant) = prefix.strip_prefix("10.") else {
        return false;
    };
    let Some(decoded) = crate::citable::text::decode_for_privacy(suffix) else {
        return false;
    };
    // The registrant itself needs four digits. Subdivisions cannot turn
    // an IPv4 address such as 10.0.0.1 into a DOI prefix.
    body.len() <= 64 * 1024
        && registrant.split('.').next().is_some_and(|first| first.len() >= 4)
        && registrant
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
        && !decoded
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
        && !decoded.split('/').any(|segment| matches!(segment, "" | "." | ".."))
        && !crate::citable::points_to_device(&decoded)
}

/// Projected DOI data keeps case and literal percent sequences for export.
pub(crate) fn doi_body(mut value: &str) -> Option<&str> {
    let scheme = &SCHEMES[0];
    value = value.trim();
    while let Some(body) = strip_link(value, scheme.hosts).or_else(|| scheme.prefix(value)) {
        value = body.trim();
    }
    valid_doi(value).then_some(value)
}

pub(crate) fn doi_link(value: &str) -> String {
    const ESCAPES: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~')
        .remove(b'/');
    SCHEMES[0]
        .link
        .replace("{id}", &utf8_percent_encode(value, ESCAPES).to_string())
}

/// New-style `2101.00001v2` or old-style `hep-th/9901001`, version dropped.
fn arxiv_id(text: &str) -> Option<String> {
    arxiv_parts(text).map(|(id, _)| id)
}

fn arxiv_version(text: &str) -> Option<String> {
    arxiv_parts(text).map(|(id, version)| id + &version)
}

/// An arXiv number and the version after it, such as `v2`, or nothing.
fn arxiv_parts(text: &str) -> Option<(String, String)> {
    let id = text.to_lowercase();
    let (id, version) = match id.rsplit_once('v') {
        Some((base, version)) if !version.is_empty() && version.chars().all(|c| c.is_ascii_digit()) => {
            (base.to_string(), format!("v{version}"))
        }
        _ => (id, String::new()),
    };
    let new_style = id.split_once('.').is_some_and(|(month, number)| {
        month.len() == 4
            && month.chars().all(|c| c.is_ascii_digit())
            && (4..=5).contains(&number.len())
            && number.chars().all(|c| c.is_ascii_digit())
    });
    if new_style {
        return Some((id, version));
    }
    // Old style: `archive/YYMMNNN`; a subject class such as `math.AG/…` is
    // not part of the identifier.
    let (archive, number) = id.split_once('/')?;
    let archive = archive.split('.').next().unwrap_or(archive);
    let valid = !archive.is_empty()
        && archive.chars().all(|c| c.is_ascii_lowercase() || c == '-')
        && number.len() == 7
        && number.chars().all(|c| c.is_ascii_digit());
    valid.then(|| (format!("{archive}/{number}"), version))
}

fn digits(text: &str) -> Option<String> {
    let valid = (1..=9).contains(&text.len()) && text.chars().all(|c| c.is_ascii_digit());
    valid
        .then(|| text.trim_start_matches('0').to_string())
        .filter(|d| !d.is_empty())
}

/// An ISBN-10 or ISBN-13 with a valid check digit, as 13 digits.
/// A valid ISBN-10 or ISBN-13, as ISBN-13 digits; None when its checksum fails.
pub fn isbn13(text: &str) -> Option<String> {
    isbn(text)
}

fn isbn(text: &str) -> Option<String> {
    let body = text.trim();
    if body
        .chars()
        .any(|c| !(c.is_ascii_digit() || matches!(c, '-' | ' ' | 'x' | 'X')))
    {
        return None;
    }
    let chars: Vec<char> = body.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    let value = |c: &char| {
        if matches!(c, 'x' | 'X') {
            10
        } else {
            c.to_digit(10).unwrap_or(0)
        }
    };
    match chars.len() {
        10 if chars[..9].iter().all(char::is_ascii_digit) => {
            let sum: u32 = chars.iter().enumerate().map(|(i, c)| (10 - i as u32) * value(c)).sum();
            if !sum.is_multiple_of(11) {
                return None;
            }
            let mut digits: String = "978".chars().chain(chars[..9].iter().copied()).collect();
            let check = (10 - isbn13_sum(&digits) % 10) % 10;
            digits.push(char::from_digit(check, 10)?);
            Some(digits)
        }
        13 if chars.iter().all(char::is_ascii_digit) && body.chars().filter(char::is_ascii_digit).count() == 13 => {
            let digits: String = chars.iter().collect();
            (matches!(&digits[..3], "978" | "979")
                && (isbn13_sum(&digits[..12]) + value(&chars[12])).is_multiple_of(10))
            .then_some(digits)
        }
        _ => None,
    }
}

fn isbn13_sum(digits: &str) -> u32 {
    digits
        .chars()
        .filter_map(|c| c.to_digit(10))
        .enumerate()
        .map(|(i, d)| if i % 2 == 0 { d } else { 3 * d })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_one_address_cannot_choose_between_dois() {
        let mut accepted = Vec::new();
        for link in [
            "https://DOI.ORG/10.5555/lamp?doi=10.5555/other",
            "doi.org/10.5555/lamp%2F10.5555%2Fother",
            "https://press.example/?doi=10.5555%2Flamp%2F10.5555%2Fother",
            "https://press.example/10.5555/lamp?d%6Fi=10.5555/other",
            "https://reader:quiet@press.example/10.5555/lamp",
            "https://reader:quiet@doi.org/10.5555/lamp",
            "reader:quiet@press.example:8443/10.5555/lamp?token=quiet",
        ] {
            if parse_asked(link).is_some() || !dois_in(link).is_empty() {
                accepted.push(link);
            }
        }
        assert!(accepted.is_empty(), "{accepted:?}");
    }

    #[test]
    fn review_brackets_and_address_boundaries() {
        let bare = "10.5555/(sici)1234<12:3>2.0;2-#";
        let wrapped = format!("[{bare}]");
        let links = [
            "(https://DOI.ORG/10.5555%2Flamp?note=quiet)",
            "[https://PRESS.example/?doi=10.5555%2Flamp&user=quiet]",
            "<10.5555/lamp>",
        ];
        for link in links {
            assert_eq!(parse_asked(link), parse_asked("10.5555/lamp"), "{link}");
        }
        assert_eq!(parse_asked(&wrapped), parse_asked(bare));
    }

    #[test]
    fn a_private_ipv4_address_is_not_a_dotted_doi_registrant() {
        for address in [
            "10.0.0.1/10.5555/beacon?token=quiet",
            "10.123.45.67/view?doi=10.5555/beacon&token=quiet",
        ] {
            assert_eq!(public_doi(address), None);
            assert_eq!(parse_asked(address), None);
            assert!(dois_in(address).is_empty());
        }
        for doi in ["10.5555.1/beacon", "10.5555.12.3/beacon?part#two"] {
            assert_eq!(public_doi(doi).as_deref(), Some(doi));
            assert_eq!(parse_asked(doi), Some(Identifier::new("doi", doi.into())));
            assert_eq!(dois_in(doi), [doi]);
        }
    }

    #[test]
    fn review_page_scan_keeps_the_doi_without_query_text() {
        let long = format!("https://press.example/10.5555/lamp?{}", "x".repeat(600));
        for link in [
            "PRESS.example:8443/10.5555/lamp?token=quiet",
            "//press.example/10.5555/lamp?token=quiet#memo",
            "//doi.org/10.5555/lamp?next=https://press.example",
            "[Paper](//press.example/10.5555/lamp?token=quiet)",
            r#"href="//press.example/10.5555/lamp?token=quiet""#,
            "URL:press.example/10.5555/lamp?token=quiet",
            "press.example./10.5555/lamp#quiet",
            "See:https://press.example/10.5555/lamp?token=quiet",
            "https://PRESS.example/?doi=10.5555%2Flamp&token=quiet",
            &long,
        ] {
            assert_eq!(dois_in(&format!("Paper ({link}). More.")), ["10.5555/lamp"], "{link}");
        }
        for doi in ["10.5555/a/b", "10.5555/(sici)1234<12:3>2.0;2-#", "10.5555/a?b#c"] {
            assert_eq!(dois_in(&format!("See [{doi}].")), [doi]);
        }
        assert_eq!(dois_in("See 10.5555/prime' here"), ["10.5555/prime'"]);
        for host in ["localhost", "127.0.0.1", "192.0.2.1"] {
            assert!(dois_in(&format!("{host}/10.5555/lamp?token=quiet")).is_empty());
            assert!(dois_in(&format!("{host}/?doi=10.5555/lamp&token=quiet")).is_empty());
        }
    }

    #[test]
    fn chosen_doi_stops_at_the_address_boundary() {
        let bare = "10.5555/(sici)1234<12:3>2.0;2-#?a%25";
        assert_eq!(dois_in(&format!("[{bare}]")), [bare]);
        for address in [
            "https://press.example/10.5555/lamp?token=quiet#memo",
            "(https://press.example/10.5555/lamp#memo)",
            "press.example/10.5555/lamp#memo",
            "[https://doi.org/10.5555/lamp?session=1]",
            "https://press.example/10.5555%2Flamp?ref=10.5555/other",
        ] {
            assert_eq!(dois_in(address), ["10.5555/lamp"], "{address}");
        }
        assert_eq!(
            dois_in("https://press.example/10.5555/a%23%3F%252B?quiet"),
            ["10.5555/a#?%2b"]
        );
        assert!(dois_in("https://press.example/?next=10.5555/private").is_empty());
    }

    #[test]
    fn chosen_publisher_paths_must_end_at_one_doi() {
        for tail in ["/privatepass", "%2Fprivatepass", "/10.5555/other", "?doi=10.5555/other"] {
            let link = format!("https://press.example/10.5555/lamp{tail}");
            assert_eq!(parse_asked(&link), None);
            assert!(dois_in(&link).is_empty());
        }
        assert_eq!(public_doi("10.5555/a/b").as_deref(), Some("10.5555/a/b"));
    }

    #[test]
    fn dois_in_running_text_are_found_whole_and_in_order() {
        let text = "Invented Tides, vol. 3. doi:10.5555/Tides.2031 Received 2030.\n\
                    See https://doi.org/10.5555/Second (ref. 12), and 10.5555/third.\n\
                    Not a DOI: v10.5555/x, 210.5555/y, 10.55/z, 10.5555/";
        assert_eq!(dois_in(text), ["10.5555/tides.2031", "10.5555/second", "10.5555/third"]);
        assert!(dois_in(&"10.5555/a ".repeat(100)).len() == MAX_DOIS_FOUND);
        // A long prefix does not hide a DOI that is itself within bounds.
        let long = format!("10.5555/a doi:10.5555/{}", "b".repeat(501));
        assert_eq!(dois_in(&long).len(), 2);
        // Long words of rejected prefixes are read once each.
        assert!(dois_in(&"x10.".repeat(16_384)).is_empty());
        assert!(dois_in("").is_empty());
    }

    #[test]
    fn resolver_paths_and_publisher_parameters_decode_once_without_form_rules() {
        for (link, expected) in [
            ("https://arxiv.org/pdf/hep-th%2F9901001v2.pdf", "hep-th/9901001"),
            ("https://pubmed.ncbi.nlm.nih.gov/%31001/", "PMID:1001"),
            ("https://openlibrary.org/isbn/978%2D0-0000-0042-2", "9780000000422"),
            ("https://doi.org/10.5555%2FA+%2B%23%3F%252B?other=x", "10.5555/a++#?%2b"),
        ] {
            assert_eq!(parse_query(link), parse_query(expected), "{link}");
            assert_eq!(parse_lookup(link), parse_query(expected), "{link}");
        }
        for link in [
            "https://press.example/article/10.5555%2Fa+%2B%252B/full",
            "https://press.example/search?d%6Fi=10.5555%2Fa+%2B%252B&other=x",
        ] {
            assert_eq!(parse_lookup(link), parse_query("10.5555/a++%2b"), "{link}");
        }
        assert_eq!(
            dois_in("See https://doi.org/10.5555%2FA%2BB?session=x"),
            ["10.5555/a+b"]
        );
        assert_eq!(percent_decode("a+%zz%2B%"), "a+%zz+%");
        assert_eq!(percent_decode("%2B%ff"), "%2B%ff");
    }

    proptest::proptest! {
        #[test]
        fn a_doi_resolver_round_trip_preserves_suffix_data(suffix in "[a-z0-9+?#δ]{1,40}") {
            let id = Identifier::new("doi", format!("10.5555/{suffix}"));
            let link = id.public_link().unwrap();
            proptest::prop_assert_eq!(parse_query(&link), Some(id));
        }
    }

    #[test]
    fn queries_in_common_written_forms_are_recognized() {
        let doi = Some(Identifier::new("doi", "10.1000/xyz.123".into()));
        for q in [
            "10.1000/XYZ.123",
            "doi:10.1000/xyz.123",
            "https://doi.org/10.1000/xyz.123",
            "http://dx.doi.org/10.1000/xyz.123.",
            " DOI:10.1000/xyz.123 ",
        ] {
            assert_eq!(parse_query(q), doi, "{q}");
        }
        let arxiv = Some(Identifier::new("arxiv", "2101.00001".into()));
        for q in [
            "2101.00001",
            "arXiv:2101.00001v3",
            "https://arxiv.org/abs/2101.00001v2",
            "arxiv.org/pdf/2101.00001.pdf",
        ] {
            assert_eq!(parse_query(q), arxiv, "{q}");
        }
        let old_style = Some(Identifier::new("arxiv", "hep-th/9901001".into()));
        for q in [
            "arXiv:hep-th/9901001",
            "hep-th/9901001",
            "hep-th/9901001v2",
            "https://arxiv.org/abs/hep-th/9901001",
        ] {
            assert_eq!(parse_query(q), old_style, "{q}");
        }
        assert_eq!(
            parse_query("math.AG/0501001"),
            Some(Identifier::new("arxiv", "math/0501001".into()))
        );
        let pmid = Some(Identifier::new("pmid", "12345678".into()));
        for q in [
            "PMID:12345678",
            "pmid 12345678",
            "https://pubmed.ncbi.nlm.nih.gov/12345678/",
        ] {
            assert_eq!(parse_query(q), pmid, "{q}");
        }
        let isbn = Some(Identifier::new("isbn", "9780306406157".into()));
        for q in [
            "978-0-306-40615-7",
            "0-306-40615-2",
            "ISBN 0306406152",
            "isbn:978 0 306 40615 7",
        ] {
            assert_eq!(parse_query(q), isbn, "{q}");
        }
    }

    #[test]
    fn ordinary_search_words_are_not_identifiers() {
        for q in [
            "",
            "2021",
            "12345678",
            "smith2020",
            "sleep memory",
            "10.5",
            "10.1000/",
            "1.2",
            "978-0-306-40615-8",
            "0-306-40615-3",
            "9790306406157x",
            "2101.001",
            "pmid:",
            "pmid:abc",
            "doi:10.1000/a b",
            "and/or",
            "hep-th/99",
            "hep-th/99010012",
            "input/output",
        ] {
            assert_eq!(parse_query(q), None, "{q:?}");
        }
    }

    #[test]
    fn hostile_text_never_panics() {
        for q in [
            "ü",
            "doi:",
            "https://",
            "arxiv:",
            "isbnü",
            "10.ü/ü",
            "pmid:٣٣",
            "x".repeat(10_000).as_str(),
        ] {
            let _ = parse_query(q);
        }
    }
}

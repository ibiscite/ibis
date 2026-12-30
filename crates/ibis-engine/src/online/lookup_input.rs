//! Classify a single reference before deciding what, if anything, goes online.
use super::{
    LookupRequest, catalogue_search, find, grant::Grant, http, input, legal, lookup_arxiv, lookup_crossref,
    lookup_open_library, lookup_openalex, lookup_pubmed, lookup_websites, lookup_wikidata, normalize_record, path,
    place, software,
};
use crate::service::{reading::Said, verification};
use crate::{Cancellation, Engine, catalogue};
use ibis_core::citable::PublicUrl;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, Language, LibraryObject, Record};
use ibis_core::identifier::{
    Identifier, arxiv_asked, arxiv_doi, arxiv_from_doi, of_record, parse_asked, parse_lookup, parse_query,
};
use ibis_sources::pdf::PdfReader;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_INPUT: usize = 256 * 1024;
/// The most characters of what leaves that a line shows.
const MAX_SHOWN: usize = 300;

pub(crate) fn accepts_text(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}').trim();
    if let Some(query) = requested_search(text) {
        return query.is_ok();
    }
    text.len() <= MAX_INPUT
        && (pasted_format(text).is_some()
            || !place::is(text)
                && (software::parse(text).is_some()
                    || lookup_wikidata::parse(text).is_some()
                    || parse_lookup(text).is_some()
                    || web_address(text).is_some()
                    || search_text(text)
                    || verification::is_reference(text)))
}

/// What a lookup may read of a text. A search's own collections, tags and keys never leave;
/// a pasted entry is read here, so it stays whole.
pub(crate) fn outgoing(text: &str) -> String {
    use ibis_core::search::query::public_words;
    let text = text.trim_start_matches('\u{feff}').trim();
    if pasted_format(text).is_some() {
        text.to_owned()
    } else if let Some(number) = grant_query(text) {
        if text.len() > MAX_INPUT || number.contains(['\r', '\n']) {
            return "grant:".to_owned();
        }
        // A year or a title filter is not part of the award number. Drop
        // library filters, but keep other field prefixes for Grant to reject.
        let words = ibis_core::search::query::split(number, char::is_whitespace)
            .filter(|token| !token.is_empty() && !public_words(token).is_empty())
            .collect::<Vec<_>>();
        format!("grant:{}", words.join(" "))
    } else if let Some((source, words)) = prefix(text) {
        if text.len() > MAX_INPUT
            || text.as_bytes().get(source.id().len()) != Some(&b':')
            || words.contains(['\r', '\n'])
        {
            return format!("{}:", source.id());
        }
        // Strip the prefix before filtering, including in "dnb:in:Private".
        let words = public_words(words);
        format!("{}: {}", source.id(), words.trim())
    } else {
        let words = public_words(text);
        // Removing a filter must never manufacture a catalogue or grant request.
        if grant_query(words.trim()).is_some() {
            return "grant:".to_owned();
        }
        if let Some((source, _)) = prefix(words.trim()) {
            return format!("{}:", source.id());
        }
        words.trim().to_owned()
    }
}

/// A grant search can return several works. Never import its query as a title.
pub(crate) fn grant_query(text: &str) -> Option<&str> {
    // “Grant: A Biography” is a title, including when pasted into Add.
    text.strip_prefix("grant:")
}

pub(super) fn prefix(text: &str) -> Option<(catalogue_search::Source, &str)> {
    let (name, words) = text.split_once(':')?;
    // “Canada: A History” and “Lab: A Memoir” are ordinary titles.
    if ["canada", "lab"]
        .into_iter()
        .any(|id| name.trim_end().eq_ignore_ascii_case(id) && name != id)
    {
        return None;
    }
    let source = catalogue_search::SOURCES
        .into_iter()
        .find(|source| name.trim_end().eq_ignore_ascii_case(source.id()))?;
    Some((source, words))
}

/// Check for an explicit prefix before stripping any private filters.
pub(super) fn requested_search(text: &str) -> Option<Result<(catalogue_search::Source, String), EngineError>> {
    prefix(text.trim_start_matches('\u{feff}').trim())?;
    Some(explicit_search(&outgoing(text))?.map(|(source, words)| (source, words.to_owned())))
}

/// Reserve the prefix even when its search is invalid. Only Method::Lookup
/// may execute it, after the picker has disclosed these same words.
fn explicit_search(text: &str) -> Option<Result<(catalogue_search::Source, &str), EngineError>> {
    let (source, words) = prefix(text)?;
    let words = words.trim();
    if words.starts_with(':')
        || words.contains("://")
        || !words.chars().any(char::is_alphanumeric)
        || prefix(words).is_some()
        || grant_query(words).is_some()
    {
        return Some(Err(input()));
    }
    Some(catalogue_search::Source::validate(words, find::OFFERED).map(|()| (source, words)))
}

type Lookup<'a> = dyn FnOnce(&Engine, &str, &Cancellation) -> Result<Found, EngineError> + 'a;
/// A local record, a single request, or an ordered list of alternatives.
enum Route<'a> {
    Query {
        query: String,
        to: Vec<To>,
        review: bool,
        read: Box<Lookup<'a>>,
    },
    Records(Vec<Step>),
    /// Read on this computer: a pasted entry or a legal citation.
    Here(Value),
}

impl<'a> Route<'a> {
    /// `None` when only a search could find it.
    fn of(text: &str) -> Option<Result<Self, EngineError>> {
        // Never interpret a catalogue search as a single identifier or a
        // reference to recover automatically during library intake.
        if prefix(text).is_some() {
            return Some(Err(input()));
        }
        if let Some(format) = pasted_format(text) {
            return Some(pasted(format, text).map(Self::Here));
        }
        if place::is(text) {
            return Some(Err(path()));
        }
        if let Some(value) = grant_query(text) {
            return Some(Grant::parse(value).map(|grant| Self::Query {
                query: grant.filter(),
                to: vec![To::Host("api.crossref.org".into())],
                review: true,
                read: Box::new(move |engine, _, cancel| {
                    let found = grant.works(&engine.online_http(cancel)?)?;
                    match (found.choices.is_empty(), found.complete) {
                        (false, _) => Ok(Found::Grants(found.choices)),
                        (true, true) => Err(super::not_found()),
                        (true, false) => Err(EngineError::new(ErrorCode::ResourceLimit)),
                    }
                }),
            }));
        }
        if let Some(route) = catalogue(text) {
            return Some(route);
        }
        // Before identifiers and links: a Zenodo DOI or a GitHub link names software.
        if let Some(package) = software::parse(text) {
            let mut to: Vec<_> = package.hosts.iter().map(|host| To::Host((*host).into())).collect();
            if package.hosts == super::lookup_zenodo::SOURCE.hosts {
                to.extend(doi_sources());
            }
            return Some(Ok(Self::Records(vec![Step {
                query: package.name,
                to,
                read: package.read,
            }])));
        }
        if let Some(digits) = lookup_openalex::id(text) {
            return Some(Ok(Self::Query {
                query: format!("W{digits}"),
                to: vec![To::Service(lookup_openalex::SOURCE.id)],
                review: false,
                read: Box::new(|engine, id, cancel| {
                    let (record, pdf) = lookup_openalex::by_id(&engine.online_http(cancel)?, &id[1..])?;
                    Ok(Found::Named(record, pdf))
                }),
            }));
        }
        if let Some(id) = lookup_wikidata::parse(text) {
            return Some(Ok(Step::one(&lookup_wikidata::SOURCE, id, lookup_wikidata::record)));
        }
        if let Some(identifier) = parse_asked(text) {
            return Some(Ok(Self::Records(steps(&identifier))));
        }
        if let Some(legal) = legal::parse(text) {
            return Some(legal.map(Self::Here));
        }
        web_address(text).map(|page| {
            Ok(Self::Query {
                query: page.split('#').next().unwrap_or_default().to_owned(),
                to: lookup_websites::hosts(&page).into_iter().map(To::Host).collect(),
                review: true,
                read: Box::new(move |engine, _, cancel| {
                    lookup_websites::record(engine, &page, cancel).map(|record| Found::Named(record, None))
                }),
            })
        })
    }

    fn words(text: &str, line: Option<&'a str>) -> Result<Self, EngineError> {
        if let Some(reference) = line.and_then(verification::pasted_reference) {
            let (query, to) = if reference.ids.is_empty() {
                let to = super::providers::searchers()
                    .map(|(s, _)| To::Service(s.id()))
                    .chain([To::ReturnedDoi])
                    .chain(doi_sources())
                    .chain([To::Service(lookup_arxiv::SOURCE.id)])
                    .collect();
                (reference.query()?, to)
            } else {
                disclose(reference.ids.iter().flat_map(steps).collect()).ok_or_else(input)?
            };
            return Ok(Self::Query {
                query,
                to,
                review: true,
                read: Box::new(move |engine, query, cancel| reference.read(engine, query, cancel)),
            });
        }
        if line.is_none() && verification::is_list_of_references(text) {
            return Err(input());
        }
        searchable(text)?;
        let text = text.to_owned();
        Ok(Self::Query {
            query: find::asked(&text).join(" "),
            to: vec![To::Service(lookup_openalex::SOURCE.id)],
            review: true,
            read: Box::new(move |engine, query, cancel| {
                let asked: Vec<_> = query.split_whitespace().collect();
                let works = lookup_openalex::having(&engine.online_http(cancel)?, &asked)?;
                find::best(&text, works).map(Found::Offered)
            }),
        })
    }

    fn disclosure(self) -> Option<(String, Vec<To>)> {
        match self {
            Self::Query { query, to, .. } => Some((query, to)),
            Self::Records(steps) => disclose(steps),
            Self::Here(_) => None,
        }
    }

    fn read(self, engine: &Engine, cancel: &Cancellation) -> Result<Found, EngineError> {
        let record = match self {
            Self::Here(record) => record,
            Self::Query { query, read, .. } => return read(engine, &query, cancel),
            Self::Records(steps) => run(&engine.online_http(cancel)?, steps, cancel)?,
        };
        Ok(Found::Named(record, None))
    }
}

/// The same snapshot supplies both the visible destination and the press token.
pub(crate) struct Disclosure {
    query: String,
    to: Vec<To>,
}

impl Disclosure {
    pub(crate) fn identifier(id: &Identifier) -> Self {
        let (query, to) = disclose(steps(id)).unwrap_or_default();
        Self { query, to }
    }

    pub(crate) fn new(engine: &Engine, text: &str) -> Option<Self> {
        let (query, mut to) = leaves(text)?;
        if let Some((source, _)) = prefix(text.trim_start_matches('\u{feff}').trim())
            && let Some(config) = source.destination(engine).ok()?
        {
            to = vec![To::Configured(source.id(), config.label())];
        }
        Some(Self { query, to })
    }

    pub(crate) fn token(&self) -> String {
        consent(&self.query, &self.to)
    }

    pub(crate) fn say(&self, language: Language, id: &str, more: &[(&str, &str)]) -> String {
        let mut names = Vec::new();
        let mut search = None;
        for to in &self.to {
            let name = match to {
                To::Service(name) => catalogue::say(language, &format!("settings-online-service-{name}"), &[]),
                To::Host(host) | To::Configured(_, host) => host.clone(),
                To::ReturnedDoi => {
                    search = Some(names.join(", "));
                    names.clear();
                    continue;
                }
            };
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let mut to = names.join(", ");
        if let Some(services) = search {
            to = catalogue::say(
                language,
                "picker-returned-doi",
                &[("services", &services), ("registries", &to)],
            );
        }
        // A window cuts a very long address without a word, so the line says how much more goes.
        let length = self.query.chars().count();
        let query = if length > MAX_SHOWN {
            let start: String = self.query.chars().take(MAX_SHOWN).collect();
            let count = (length - MAX_SHOWN).to_string();
            catalogue::say(
                language,
                "picker-online-longer",
                &[("start", &start), ("count", &count)],
            )
        } else {
            self.query.clone()
        };
        let mut values = vec![("query", &*query), ("to", &*to)];
        values.extend(more);
        catalogue::say(language, id, &values)
    }
}

pub(super) fn catalogue_consent(search: &catalogue_search::Search, words: &str) -> String {
    let id = search.service().id();
    let to = search
        .configured_label()
        .map_or(To::Service(id), |label| To::Configured(id, label));
    consent(words, &[to])
}

fn consent(query: &str, to: &[To]) -> String {
    json!([query, to]).to_string()
}

pub(super) fn leaves(text: &str) -> Option<(String, Vec<To>)> {
    let text = outgoing(text);
    // A pasted entry can be long, and this is asked for every screen.
    if text.is_empty() || text.len() > MAX_INPUT || pasted_format(&text).is_some() {
        return None;
    }
    if let Some(search) = explicit_search(&text) {
        let (search, words) = search.ok()?;
        return Some((words.to_owned(), vec![To::Service(search.id())]));
    }
    if let Some(route) = Route::of(&text) {
        return route.ok()?.disclosure();
    }
    let line = verification::joined_reference(&text);
    Route::words(&text, line.as_deref()).ok()?.disclosure()
}

/// Who gets what a lookup sends.
#[derive(serde::Serialize)]
pub(super) enum To {
    /// A service by its name in Settings.
    Service(&'static str),
    Host(String),
    Configured(&'static str, String),
    /// Subsequent destinations receive a search result, never the typed title.
    ReturnedDoi,
}

fn doi_sources() -> impl Iterator<Item = To> {
    let hosts = lookup_crossref::SOURCE
        .hosts
        .iter()
        .map(|host| To::Host((*host).into()));
    lookup_crossref::DOI_SOURCES
        .into_iter()
        .map(|source| To::Service(source.id))
        .chain(hosts)
}

/// Each fallback carries the exact argument its reader receives.
type Reader = fn(&http::Http, &str) -> Result<Value, EngineError>;
struct Step {
    query: String,
    to: Vec<To>,
    read: Reader,
}

impl Step {
    fn service(source: &super::Catalogue, query: String, read: Reader) -> Self {
        Self {
            query,
            to: vec![To::Service(source.id)],
            read,
        }
    }

    fn one(source: &super::Catalogue, query: String, read: Reader) -> Route<'static> {
        Route::Records(vec![Self::service(source, query, read)])
    }

    fn doi(query: String) -> Self {
        Self {
            query,
            to: doi_sources().collect(),
            read: lookup_crossref::doi_record,
        }
    }
}

fn steps(id: &Identifier) -> Vec<Step> {
    if let Some(asked) = arxiv_asked(id) {
        let doi = arxiv_doi(&asked);
        let latest = arxiv_from_doi(&doi).as_ref() == Some(&asked);
        let mut steps = vec![Step::service(&lookup_arxiv::SOURCE, asked, lookup_arxiv::record)];
        if latest {
            steps.push(Step::doi(doi));
        }
        return steps;
    }
    let value = || id.value.clone();
    match id.kind.as_str() {
        "doi" => vec![Step::doi(value())],
        "isbn" => vec![
            Step::service(&lookup_open_library::SOURCE, value(), lookup_open_library::record),
            Step::service(&lookup_crossref::SOURCE, value(), lookup_crossref::isbn_record),
        ],
        "pmid" => vec![Step::service(&lookup_pubmed::SOURCE, value(), lookup_pubmed::record)],
        _ => Vec::new(),
    }
}

fn disclose(steps: Vec<Step>) -> Option<(String, Vec<To>)> {
    let mut queries = Vec::new();
    let mut to = Vec::new();
    for step in steps {
        if !queries.contains(&step.query) {
            queries.push(step.query);
        }
        to.extend(step.to);
    }
    (!queries.is_empty()).then(|| (queries.join(", "), to))
}

fn run(http: &http::Http, steps: Vec<Step>, cancel: &Cancellation) -> Result<Value, EngineError> {
    let mut last = None;
    for step in steps {
        cancel.check()?;
        match (step.read)(http, &step.query) {
            Ok(record) => return Ok(record),
            Err(error) if error.code == ErrorCode::NotFound && last.is_some() => {}
            Err(error) => last = Some(error),
        }
    }
    Err(last.unwrap_or_else(input))
}

/// The message `id` with what a lookup of `text` sends and who gets it. `None` when
/// nothing leaves.
pub(crate) fn say_sent(language: Language, id: &str, text: &str, more: &[(&str, &str)]) -> Option<String> {
    let (query, to) = leaves(text)?;
    Some(Disclosure { query, to }.say(language, id, more))
}

/// Only ordinary searches can be tried one word at a time.
pub(crate) fn by_word(text: &str) -> bool {
    let text = outgoing(text);
    pasted_format(&text).is_none() && Route::of(&text).is_none() && !verification::is_reference(&text)
}

/// Whether a lookup of `text` is one the picker offers as its own row: about one work, and
/// from a service that is on. A pasted reference keeps the full review.
pub(crate) fn offers_row(engine: &Engine, text: &str) -> bool {
    let text = outgoing(text);
    let route = Route::of(&text);
    if route.is_none() && verification::is_reference(&text) {
        return false;
    }
    let Some(Disclosure { to, .. }) = Disclosure::new(engine, &text) else {
        return false;
    };
    let first = match to.first() {
        Some(To::Host(_)) if grant_query(&text).is_some() => Some(super::OnlineService::Crossref),
        // Opening a pasted address is separate from checking a library’s links.
        Some(To::Host(_)) => return true,
        Some(To::ReturnedDoi) => return false,
        Some(To::Service(name) | To::Configured(name, _)) => super::OnlineService::ALL
            .into_iter()
            .find(|service| service.id() == *name),
        None => None,
    };
    // With online actions off, the next press asks for consent.
    first.is_some_and(|service| {
        crate::resting::service_offered(service)
            && !engine.settings_path().is_some_and(|path| {
                crate::settings::load(path).cites().is_ok_and(|settings| {
                    settings.portable.online_actions() && !settings.portable.online_service(service)
                })
            })
    })
}

/// Whether a lookup of `text` waits until the person has seen what it sends. An
/// identifier such as a DOI goes at once: asking about it is what they did. A page's
/// address and an award search both wait for the exact request to be shown.
pub(crate) fn shows_first(text: &str) -> bool {
    leaves(text).is_some()
        && !matches!(Route::of(&outgoing(text)), Some(Ok(route)) if !matches!(route, Route::Query { review: true, .. }))
}

fn searchable(text: &str) -> Result<(), EngineError> {
    place::may_leave(text)?;
    if unknown_prefix(text) {
        return Err(EngineError::because(
            ErrorCode::BadInput,
            ErrorReason::OnlineUnknownPrefix,
        ));
    }
    if !search_text(text) || legal::is_bare(text) {
        return Err(input());
    }
    Ok(())
}

pub(crate) fn identifier_title(title: &str) -> bool {
    let title = title.trim();
    parse_lookup(title).is_some() || http::link(title).is_ok()
}

// A supplied page keeps its exact path and fragment. Bare identifiers without
// a metadata catalogue use their public resolver instead of a title search.
pub(crate) fn web_address(text: &str) -> Option<String> {
    if http::link(text).is_ok() {
        return Some(PublicUrl::new(text)?.as_str().to_owned());
    }
    parse_query(text)?.public_link()
}

pub(crate) fn pasted_format(text: &str) -> Option<&'static str> {
    match text.as_bytes().first() {
        // JSON only: `[3] Fen, R. (2025)...` is a numbered reference.
        Some(b'{' | b'[') if serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok() => Some("reference.csljson"),
        Some(b'%') if text.starts_with("%0") => Some("reference.enw"),
        Some(b'@' | b'%') => Some("reference.bib"),
        _ if text
            .lines()
            .next()
            .is_some_and(|line| line.starts_with("TY ") || line.starts_with("TY\t")) =>
        {
            Some("reference.ris")
        }
        _ => None,
    }
}

fn search_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 512
        && text.chars().any(char::is_alphabetic)
        && !text.contains("://")
        && !text.starts_with(['>', ':'])
        && !text.starts_with("www.")
        && !text.chars().any(|c| c.is_control() && !c.is_whitespace())
        && !["doi:", "isbn:", "pmid:", "arxiv:", "wikidata:"].iter().any(|prefix| {
            text.get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        })
}

/// An identifier of a kind nothing here answers for, such as `gem:lamp`. As a
/// search it would find an unrelated work that has the word somewhere.
fn unknown_prefix(text: &str) -> bool {
    text.split_once(':').is_some_and(|(kind, value)| {
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
        !kind.is_empty() && kind.chars().all(plain) && !value.is_empty() && !value.contains(char::is_whitespace)
    })
}

/// A file, identifier or explicit catalogue request. `None` for a search by words.
pub(crate) fn routed(
    engine: &Engine,
    request: &LookupRequest,
    cancel: &Cancellation,
) -> Result<Option<Found>, EngineError> {
    let text = &*outgoing(&request.identifier);
    if let Some(cff) = &request.cff {
        if !text.is_empty() || request.pdf.is_some() {
            return Err(input());
        }
        return software::cff_file(cff).map(|record| Some(Found::Named(record, None)));
    }
    if let Some(pdf) = &request.pdf {
        if !text.is_empty() {
            return Err(input());
        }
        engine.check_online_actions(cancel)?;
        return from_pdf(engine, pdf, cancel).map(|record| Some(Found::Named(record, None)));
    }
    if text.len() > MAX_INPUT {
        return Err(EngineError::new(ErrorCode::ResourceLimit));
    }
    let Some(route) = Route::of(text) else {
        return Ok(None);
    };
    cancel.check()?;
    route?.read(engine, cancel).map(Some)
}

/// What a lookup found: the one work an identifier or a whole reference names, or
/// the works a search by words or an award offers for a person to choose from.
pub(crate) enum Found {
    Named(Value, Option<String>),
    Offered(Vec<find::Work>),
    Grants(Vec<super::LookupChoice>),
}

pub(crate) fn look_up(engine: &Engine, request: &LookupRequest, cancel: &Cancellation) -> Result<Found, EngineError> {
    if let Some(found) = routed(engine, request, cancel)? {
        return Ok(found);
    }
    let text = &*outgoing(&request.identifier);
    let line = verification::joined_reference(text);
    Route::words(text, line.as_deref())?.read(engine, cancel)
}

/// Classify registry URLs before generic web pages and DOI-bearing publisher
/// links. Invalid IDs on a known path must not fall through to another service.
fn catalogue(text: &str) -> Option<Result<Route<'static>, EngineError>> {
    let url = http::link(text).ok();
    let decoded;
    let id = if let Some(url) = &url {
        let path = url.path().trim_end_matches('/');
        let (prefix, value) = match url.host_str()? {
            "clinicaltrials.gov" | "www.clinicaltrials.gov" => (
                "NCT",
                path.strip_prefix("/study/")
                    .or_else(|| path.strip_prefix("/ct2/show/"))?,
            ),
            "www.isrctn.com" | "isrctn.com" => ("ISRCTN", path.strip_prefix('/')?),
            "pmc.ncbi.nlm.nih.gov" => ("PMC", path.strip_prefix("/articles/")?.split('/').next()?),
            "www.federalregister.gov" | "federalregister.gov" => ("FR Doc. ", path.strip_prefix("/d/")?),
            _ => return None,
        };
        let value = ibis_core::identifier::percent_decode(value);
        if url.port().is_some() || (prefix != "FR Doc. " && !value.to_ascii_uppercase().starts_with(prefix)) {
            return Some(Err(input()));
        }
        decoded = if prefix == "FR Doc. " {
            format!("{prefix}{value}")
        } else {
            value.into_owned()
        };
        decoded.as_str()
    } else {
        text
    };
    if let Some(trial) = crate::trials::lookup_id(id) {
        use super::medical::trial as study;
        use crate::trials::Registry::{ClinicalTrialsGov, Isrctn};
        return Some(trial.and_then(|(registry, q)| {
            Ok(match registry {
                Isrctn => Step::one(&lookup_crossref::SOURCE, q, |h, q| study(h, Isrctn, q)),
                ClinicalTrialsGov => Step::one(&super::lookup_clinical_trials::SOURCE, q, |h, q| {
                    study(h, ClinicalTrialsGov, q)
                }),
                _ => return Err(input()),
            })
        }));
    }
    if let Some(number) = id.strip_prefix("FR Doc. ").or_else(|| id.strip_prefix("fr:")) {
        return Some(Ok(Step::one(
            &super::lookup_federal_register::SOURCE,
            number.into(),
            legal::federal_register,
        )));
    }
    if id.get(..3).is_some_and(|start| start.eq_ignore_ascii_case("PMC")) {
        let pmc = ibis_core::identifier::parse_query(id).filter(|id| id.kind == "pmcid");
        let summary: Reader = |h, q| lookup_pubmed::summary(h, "pmc", &q[3..]);
        return Some(
            pmc.map(|id| Step::one(&lookup_pubmed::SOURCE, id.value, summary))
                .ok_or_else(input),
        );
    }
    (url.is_some() || id.starts_with("FR Doc.")).then(|| Err(input()))
}

/// Local parsing only, after the end of a complete pasted entry.
pub(crate) fn pasted_record(text: &str) -> Option<Value> {
    let text = text.trim();
    let format = pasted_format(text)?;
    match format {
        "reference.bib"
            if text.starts_with('@')
                && text.contains('=')
                && text.ends_with(['}', ')'])
                && text.matches('{').count() == text.matches('}').count() => {}
        "reference.ris" if text.lines().last()?.trim_start().starts_with("ER") => (),
        "reference.csljson" => (),
        _ => return None,
    }
    let data = pasted(format, text).ok()?;
    let title = data.get("title")?.as_str()?.trim();
    (!title.is_empty()).then_some(data)
}

fn pasted(format: &str, text: &str) -> Result<Value, EngineError> {
    let text = if format.ends_with("csljson") {
        let parsed: Value = serde_json::from_str(text).map_err(|_| input())?;
        let mut record = match parsed {
            Value::Object(record) => record,
            Value::Array(mut records) if records.len() == 1 => {
                let Some(Value::Object(record)) = records.pop() else {
                    return Err(input());
                };
                record
            }
            _ => return Err(input()),
        };
        record.entry("id").or_insert_with(|| json!("pasted-reference"));
        serde_json::to_string(&[record]).map_err(|_| input())?
    } else {
        text.to_owned()
    };
    let library = ibis_sources::load_text(super::lookup_library(), format, &text).map_err(|_| input())?;
    let [item] = library.snapshot.objects() else {
        return Err(input());
    };
    if library.cut_short || !library.duplicate_keys.is_empty() || !library.damaged_keys.is_empty() {
        return Err(input());
    }
    let LibraryObject::Record(record) = &item.object else {
        return Err(input());
    };
    let mut data = serde_json::to_value(&record.csl).map_err(|_| input())?;
    let arxiv = of_record(record).into_iter().find(|id| id.kind == "arxiv");
    let id = if let Some(arxiv) = arxiv {
        let version = crate::write::record_version(record).and_then(|number| arxiv.version_in(&number));
        data["number"] = json!(format!("arXiv:{}", version.as_ref().unwrap_or(&arxiv.value)));
        // A preprint can carry the DOI of its published version. Keep it.
        if data["DOI"].is_null() {
            data["DOI"] = json!(arxiv_doi(&arxiv.value));
        }
        "pasted-reference"
    } else {
        record.citation_key().ok().flatten().unwrap_or("pasted-reference")
    };
    normalize_record(data, id).map_err(|_| input())
}

pub(super) fn pdf_error() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::OnlinePdf)
}

pub(super) fn local_pdf(path: &Path) -> Result<PathBuf, EngineError> {
    let path = path.to_owned();
    ibis_sources::inspect_io(move || ibis_sources::real_path(&path))
        .and_then(Result::ok)
        .ok_or_else(pdf_error)
}

fn from_pdf(engine: &Engine, path: &Path, cancel: &Cancellation) -> Result<Value, EngineError> {
    let local = local_pdf_reference(engine, path, cancel)?;
    if let Some(id) = local.lookup {
        match id.read(engine, cancel) {
            Ok(record) => return Ok(record),
            Err(error) if error.code == ErrorCode::Cancelled => return Err(error),
            Err(_) => {}
        }
    }
    Ok(local.record)
}

pub(crate) fn pdf_identifier(details: &ibis_sources::pdf::PdfDetails) -> Option<Identifier> {
    let stated = if let Some(number) = &details.arxiv
        && details
            .doi
            .as_ref()
            .is_none_or(|doi| ibis_core::identifier::version_of_doi(number, doi))
    {
        Identifier::new("arxiv", number.clone())
    } else {
        Identifier::new("doi", details.doi.clone()?)
    };
    // If this same work has a version on the page, use the printed lookup
    // below. It checks the title and cannot fall back to the latest draft.
    if let Some(printed) = &details.page_arxiv
        && let Some(work) = arxiv_asked(&stated)
        && *printed != work
        && Identifier::new("arxiv", printed.clone()).of_work().value == work
    {
        return None;
    }
    Some(stated)
}

pub(crate) struct PdfLookup {
    pub id: Identifier,
    printed: Option<crate::write::Identity>,
}

impl PdfLookup {
    pub(crate) fn read(&self, engine: &Engine, cancel: &Cancellation) -> Result<Value, EngineError> {
        let record = super::lookup_record(engine, &self.id, cancel)?;
        if let Some(paper) = &self.printed
            && !paper.matches(&crate::write::Identity::read(|field| record.get(field), vec![]))
        {
            return Err(super::not_found());
        }
        Ok(record)
    }
}

pub(crate) fn pdf_draft(
    details: Option<&ibis_sources::pdf::PdfDetails>,
    path: &Path,
) -> serde_json::Map<String, Value> {
    let mut fields = details
        .map(crate::write::pdf_fields)
        .unwrap_or_else(|| serde_json::Map::from_iter([("type".into(), json!("document"))]));
    let title = path
        .file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty());
    fields.entry("title").or_insert_with(|| {
        json!(title.map(str::to_owned).unwrap_or_else(|| crate::catalogue::say(
            crate::catalogue::language(),
            "picker-native-untitled",
            &[]
        )))
    });
    if let Some(arxiv) = details.and_then(|d| d.arxiv.as_ref()) {
        fields.insert("type".into(), json!("article"));
        fields.insert("number".into(), json!(format!("arXiv:{arxiv}")));
    }
    fields
}

pub(crate) struct LocalPdfReference {
    pub record: Value,
    pub existing: Option<Record>,
    /// The existing reference has this very PDF already.
    pub attached: bool,
    pub lookup: Option<PdfLookup>,
}

pub(crate) fn local_pdf_reference(
    engine: &Engine,
    path: &Path,
    cancel: &Cancellation,
) -> Result<LocalPdfReference, EngineError> {
    let path = local_pdf(path)?;
    let stop = cancel.clone();
    let reader = engine.pdf_reader().ok_or_else(pdf_error)?;
    let details = reader.details(&path, Arc::new(move || stop.is_cancelled()));
    cancel.check()?;
    let details = details.map_err(|_| pdf_error())?;
    let fields = pdf_draft(Some(&details), &path);
    let said = Said::new(Some(&details));
    let hash = std::cell::OnceCell::new();
    let bytes = || {
        let read = || {
            let stop = cancel.clone();
            let bytes = PdfReader::attachment_bytes(&path, Arc::new(move || stop.is_cancelled())).ok()?;
            Some(Fingerprint::of_bytes(&bytes))
        };
        hash.get_or_init(read).clone()
    };
    let told = match (engine.settings_path(), bytes()) {
        (Some(settings), Some(bytes)) => crate::preview::told(engine, settings, &path, &bytes)?,
        _ => None,
    };
    let (item, attached) = match told {
        // Ibis was told whose it is. That puts no file in the reference.
        Some(Ok(row)) => {
            let item = row.object.id().clone();
            let owners = engine.pdf_owners(&path, bytes, None, cancel)?;
            let attached = owners.hold(&item);
            (Some(item), attached)
        }
        Some(Err(_)) => (None, false),
        None => {
            let owners = engine.pdf_owners(&path, bytes, Some(&said), cancel)?;
            // Adding refuses a likely one by the same rule, so it is offered as the one to cite.
            let likely = || (owners.all.len() == 1).then(|| &owners.all[0].item);
            let item = owners.certain().or_else(likely).cloned();
            let attached = item.as_ref().is_some_and(|item| owners.hold(item));
            (item, attached)
        }
    };
    let snapshot = engine.snapshot()?;
    let existing = item.and_then(|item| snapshot.get(&item)?.object.as_record().cloned());
    let lookup = if existing.is_some() {
        None
    } else if let Some(id) = pdf_identifier(&details) {
        Some(PdfLookup { id, printed: None })
    } else if details.title.is_none() {
        None
    } else {
        // A page can name a cited paper. Compare the PDF's own title, never its file name.
        let id = details
            .page_doi
            .map(|doi| Identifier::new("doi", doi))
            .or_else(|| details.page_arxiv.map(|number| Identifier::new("arxiv", number)));
        id.map(|id| PdfLookup {
            id,
            printed: Some(said.0),
        })
    };
    let record = if let Some(found) = &existing
        && found
            .csl
            .get("title")
            .and_then(Value::as_str)
            .is_some_and(|title| !title.is_empty())
    {
        Value::Object(found.csl.to_map())
    } else {
        Value::Object(fields)
    };
    let record = normalize_record(record, "pdf-reference").map_err(|_| pdf_error())?;
    Ok(LocalPdfReference {
        record,
        existing,
        attached,
        lookup,
    })
}

impl http::Http {
    pub(crate) fn identified(&self, id: Identifier, cancel: &Cancellation) -> Result<Value, EngineError> {
        run(self, steps(&id), cancel)
    }
}

#[cfg(test)]
#[test]
fn a_path_is_never_sent_whichever_system_it_is_from() {
    let engine = Engine::new().unwrap();
    let ask = |text: &str| {
        let request = LookupRequest {
            related: None,
            identifier: text.into(),
            pdf: None,
            cff: None,
            style: None,
        };
        // Online actions are off, so whatever is about to be sent says that instead.
        look_up(&engine, &request, &Cancellation::default()).err().unwrap()
    };
    for path in [
        r"C:\Users\ada\thesis\CITATION.cff",
        r"c:\Users\ada\secret plan.pdf",
        "C:/Users/ada/CITATION.cff",
        r#""C:\Users\ada\secret plan.pdf""#,
        r"\\server\ada\secret plan",
        "//server/ada/secret plan",
        "/home/ada/secret plan",
        "/home/ada/10.1234/secret.pdf",
        "'/Users/ada/secret plan.pdf'",
        "~/secret plan",
        r"~\secret plan",
        "~ada/secret plan",
        "./secret plan",
        "../ada/secret plan",
        "file:///home/ada/secret%20plan.pdf",
        "file:///home/ada/10.1234/secret.pdf",
        "FILE://server/ada/secret.pdf",
        "<file:///C:/Users/ada/secret.pdf>",
        "file:/home/ada/secret.pdf",
        "project/CITATION.cff",
        "CITATION.cff",
        "my thesis/secret plan.pdf",
        r"thesis\refs.bib",
        r"thesis\Ada\private.txt",
        "Vale, A. (2020). C:/Users/ada/secret plan. Invented Press.",
        r"open C:\Users\ada\secret now",
        "open /home/ada/secret now",
        "open file:///home/ada/secret now",
        "secret plan\n/home/ada/secret plan",
        "secret.pdf",
        "secret plan.PDF",
        "\"secret plan.docx\"",
        "refs.bib",
    ] {
        assert_eq!(ask(path), super::path(), "{path}");
    }
    for asked in [
        "Invented lanterns",
        "TCP/IP and other lanterns",
        "Lanterns and/or tides, 1931/32",
        "A history of the .bib and .pdf file",
        "10.1234/secret.pdf",
        "Vale, A. (2020). Lanterns. doi:10.1234/secret.pdf",
        "Invented lanterns, vol. 2.",
        "https://example.org/home/ada/lanterns.pdf",
        "C: a language for lanterns",
    ] {
        assert_eq!(ask(asked), super::off(), "{asked}");
        assert!(accepts_text(asked), "{asked}");
    }
}

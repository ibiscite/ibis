//! Read-only catalogue requests. The caller owns disclosure, consent and transport.
//! A response only offers choices, even when the server found exactly one work.
mod configuration;
mod sru;

use configuration::CKAN_SEARCH;
pub(crate) use configuration::{LAB, validate_endpoint};
pub use configuration::{LabCatalogue, Standard};

use super::{
    EngineError, LookupChoice, LookupResult, OnlineService, input, lookup_websites::date, normalize_record, not_found,
    service,
};
use ibis_core::identifier::public_doi;
use serde_json::{Value, json};
use url::Url;

#[derive(Clone, Copy)]
enum Protocol {
    Sru {
        version: &'static str,
        index: &'static str,
        schema: &'static str,
    },
    Ckan,
}

/// A known service description. These are not network grants.
#[derive(Clone, Copy)]
pub struct Source {
    pub(super) service: OnlineService,
    name: &'static str,
    endpoint: &'static str,
    protocol: Protocol,
}

// Each SRU endpoint's operation=explain advertises its own index and Dublin Core schema.
pub const DNB: Source = Source {
    service: OnlineService::Dnb,
    name: "Deutsche Nationalbibliothek",
    endpoint: "https://services.dnb.de/sru/dnb",
    protocol: Protocol::Sru {
        version: "1.1",
        index: "dnb.woe",
        schema: "oai_dc",
    },
};
pub const BNF: Source = Source {
    service: OnlineService::Bnf,
    name: "Bibliothèque nationale de France",
    endpoint: "https://catalogue.bnf.fr/api/SRU",
    protocol: Protocol::Sru {
        version: "1.2",
        index: "bib.anywhere",
        schema: "dublincore",
    },
};
// https://slsp.ch/en/metadata/ — the Swiss Library Service Platform, not Helveticat.
pub const SWISSCOVERY: Source = Source {
    service: OnlineService::Swisscovery,
    name: "swisscovery (Swiss Library Service Platform)",
    endpoint: "https://swisscovery.slsp.ch/view/sru/41SLSP_NETWORK",
    protocol: Protocol::Sru {
        version: "1.2",
        index: "alma.all_for_ui",
        schema: "dc",
    },
};
// https://open.canada.ca/en/access-our-application-programming-interface-api
pub const CANADA: Source = Source {
    service: OnlineService::Canada,
    name: "Government of Canada Open Government Portal",
    endpoint: "https://open.canada.ca/data/en/api/3/action/package_search",
    protocol: Protocol::Ckan,
};

pub const SOURCES: [Source; 5] = [DNB, BNF, SWISSCOVERY, CANADA, LAB];

pub struct Search {
    source: Source,
    configuration: Option<LabCatalogue>,
    url: Url,
    limit: usize,
}

impl Source {
    pub fn id(self) -> &'static str {
        self.service.id()
    }

    pub fn name(self) -> &'static str {
        self.name
    }

    /// Search literal text. Never accept raw CQL, Solr syntax or additional URL parameters.
    pub fn search(self, text: &str, limit: usize) -> Result<Search, EngineError> {
        self.search_at(text, limit, None)
    }

    pub(super) fn validate(text: &str, limit: usize) -> Result<(), EngineError> {
        if !(1..=super::find::OFFERED).contains(&limit)
            || text.len() > 512
            || text.trim().is_empty()
            || text.chars().any(char::is_control)
        {
            return Err(input());
        }
        super::may_leave(text)
    }

    pub(super) fn search_at(
        mut self,
        text: &str,
        limit: usize,
        configuration: Option<LabCatalogue>,
    ) -> Result<Search, EngineError> {
        Self::validate(text, limit)?;
        let endpoint = match &configuration {
            Some(config) => {
                if config.standard == Standard::Ckan {
                    self.protocol = Protocol::Ckan;
                }
                &config.address
            }
            None => self.endpoint,
        };
        let mut url = Url::parse(endpoint).map_err(|_| service())?;
        let mut term = String::from("\"");
        for c in text.trim().chars() {
            if matches!(c, '\\' | '"') || matches!(self.protocol, Protocol::Sru { .. }) && matches!(c, '*' | '?' | '^')
            {
                term.push('\\');
            }
            term.push(c);
        }
        term.push('"');
        match self.protocol {
            Protocol::Sru { version, index, schema } => {
                url.query_pairs_mut()
                    .append_pair("version", version)
                    .append_pair("operation", "searchRetrieve")
                    .append_pair("query", &format!("{index} all {term}"))
                    .append_pair("recordSchema", schema)
                    .append_pair("recordPacking", "xml")
                    .append_pair("maximumRecords", &limit.to_string());
                // SRU uses percent-encoded spaces, not form-style plus signs.
                url.set_query(url.query().map(|q| q.replace('+', "%20")).as_deref());
            }
            Protocol::Ckan => {
                let mut query = url.query_pairs_mut();
                query.append_pair("q", &term);
                if self.service == OnlineService::Canada {
                    query.append_pair("fq", "dataset_type:dataset");
                }
                query.append_pair("rows", &limit.to_string());
            }
        }
        Ok(Search {
            source: self,
            configuration,
            url,
            limit,
        })
    }
}

type Records = Vec<(String, Value)>;

impl Search {
    pub(super) fn service(&self) -> OnlineService {
        self.source.service
    }

    pub(super) fn configured_label(&self) -> Option<String> {
        self.configuration.as_ref().map(LabCatalogue::label)
    }

    /// Compare the whole saved destination again at the network boundary.
    pub(super) fn check_destination(&self, device: &crate::settings::Device) -> Result<bool, EngineError> {
        if self.source.configured(device)? != self.configuration {
            return Err(input());
        }
        Ok(self.configuration.is_some())
    }

    pub fn url(&self) -> &Url {
        &self.url
    }

    pub fn accept(&self) -> &'static str {
        match self.source.protocol {
            Protocol::Sru { .. } => "application/xml, text/xml",
            Protocol::Ckan => super::JSON,
        }
    }

    /// Map a successful GET body. Supply the actual retrieval day (YYYY-MM-DD)
    /// so a BnF attribution stays with the chosen citation.
    pub fn read(&self, body: &[u8], retrieved_on: &str) -> Result<LookupResult, EngineError> {
        if body.len() as u64 > super::http::MAX_BODY {
            return Err(service());
        }
        if retrieved_on.len() != 10 || ibis_core::contract::added_date(retrieved_on).is_none() {
            return Err(input());
        }
        let accessed = date(retrieved_on).ok_or_else(input)?;
        let (count, records) = match self.source.protocol {
            Protocol::Sru { .. } => sru::read(body, self.limit, self.url.host_str().ok_or_else(service)?)?,
            Protocol::Ckan => {
                let endpoint = self
                    .configuration
                    .as_ref()
                    .map_or(self.source.endpoint, |config| &config.address);
                ckan(
                    body,
                    self.limit,
                    endpoint.strip_suffix(CKAN_SEARCH).ok_or_else(service)?,
                )?
            }
        };
        if count == 0 {
            return Err(not_found());
        }
        let mut choices = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (key, mut item) in records {
            if key.len() > 512 || key.chars().any(char::is_control) {
                continue;
            }
            let id = match &self.configuration {
                Some(config) => format!("{}:{}:{key}", self.source.id(), config.address),
                None => format!("{}:{key}", self.source.id()),
            };
            item["source"] = json!(
                self.configuration
                    .as_ref()
                    .map_or(self.source.name, |config| &config.name)
            );
            item["accessed"] = accessed.clone();
            if let Ok(record) = normalize_record(item, &id)
                && seen.insert(id)
            {
                choices.push(LookupChoice {
                    record,
                    grants: Vec::new(),
                    open_pdf: None,
                });
            }
        }
        if choices.is_empty() {
            return Err(service());
        }
        Ok(LookupResult {
            choices,
            found: None,
            related: None,
        })
    }
}

/// Select the exact catalogue ID from the displayed response, without another search.
pub fn select<'a>(result: &'a LookupResult, id: &str) -> Result<&'a Value, EngineError> {
    if id.trim().is_empty() || result.found.is_some() || result.related.is_some() {
        return Err(input());
    }
    let mut matches = result
        .choices
        .iter()
        .map(|c| &c.record)
        .filter(|record| record["id"] == id);
    let record = matches.next().ok_or_else(input)?;
    if matches.next().is_some() {
        return Err(input());
    }
    Ok(record)
}

fn ckan(body: &[u8], limit: usize, base: &str) -> Result<(u64, Records), EngineError> {
    let reply: Value = serde_json::from_slice(body).map_err(|_| service())?;
    if reply["success"] != true {
        return Err(service());
    }
    let result = &reply["result"];
    let count = result["count"].as_u64().ok_or_else(service)?;
    let packages = result["results"].as_array().ok_or_else(service)?;
    if count < packages.len() as u64 {
        return Err(service());
    }
    Ok((
        count,
        packages
            .iter()
            .take(limit)
            .filter_map(|package| dataset(package, base))
            .collect(),
    ))
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn title(value: &Value) -> Option<&str> {
    let translated = &value["title_translated"];
    text(&translated["en"])
        .or_else(|| text(&translated["fr"]))
        .or_else(|| text(&value["title"]))
}

// https://github.com/open-data/ckanext-canada/tree/master/ckanext/canada/schemas
fn dataset(package: &Value, base: &str) -> Option<(String, Value)> {
    let id = text(&package["id"])?;
    if !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        || text(&package["type"]).is_some_and(|t| t != "dataset")
    {
        return None;
    }
    let mut record = json!({
        "type":"dataset", "title":title(package)?,
        "URL":format!("{base}/dataset/{id}")
    });
    if let Some(publisher) = title(&package["organization"]) {
        record["publisher"] = json!(publisher);
    }
    if let Some(creator) = text(&package["creator"]).or_else(|| text(&package["author"])) {
        record["author"] = json!([{"literal":creator}]);
    }
    // CKAN's metadata timestamps date the catalogue entry, not the dataset.
    // Only an explicit publication date can supply the citation's issued date.
    let issued = text(&package["date_published"])
        .or_else(|| text(&package["issued"]))
        .or_else(|| {
            let extras = package["extras"].as_array()?;
            text(&extras.iter().find(|extra| extra["key"] == "issued")?["value"])
        });
    if let Some(issued) = issued.and_then(date) {
        record["issued"] = issued;
    }
    if let Some(doi) = text(&package["digital_object_identifier"]).and_then(public_doi) {
        record["DOI"] = json!(doi);
    }
    Some((id.to_owned(), record))
}

#[cfg(test)]
mod tests;

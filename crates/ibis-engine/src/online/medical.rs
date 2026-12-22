//! Registry records for a single requested identifier. Manuscript scans never call this module.
use super::{Http, JSON, metadata, normalize_record, not_found, service};
use crate::trials::Registry;
use ibis_core::contract::EngineError;
use serde_json::{Value, json};

pub(super) fn trial(http: &Http, registry: Registry, id: &str) -> Result<Value, EngineError> {
    let mut item = match registry {
        Registry::ClinicalTrialsGov => {
            // A whole study with results passes the reply limit.
            let url = http.endpoint(&format!(
                "https://clinicaltrials.gov/api/v2/studies/{id}?fields=NCTId%7CBriefTitle%7COfficialTitle%7COrgFullName%7CStudyFirstPostDate"
            ))?;
            let study = metadata(http, &url, JSON)?;
            let protocol = &study["protocolSection"];
            let fields = &protocol["identificationModule"];
            if fields["nctId"] != id {
                return Err(not_found());
            }
            let title = fields["briefTitle"]
                .as_str()
                .or_else(|| fields["officialTitle"].as_str())
                .ok_or_else(service)?;
            let mut item = json!({
                "type":"dataset", "title":title, "publisher":"ClinicalTrials.gov",
                "URL":format!("https://clinicaltrials.gov/study/{id}")
            });
            if let Some(org) = fields["organization"]["fullName"].as_str() {
                item["author"] = json!([{"literal":org}]);
            }
            if let Some(date) = protocol["statusModule"]["studyFirstPostDateStruct"]["date"]
                .as_str()
                .and_then(super::lookup_websites::date)
            {
                item["issued"] = date;
            }
            item
        }
        Registry::Isrctn => {
            // Use the registry's DOI and require the deposited DOI back. Generic
            // DOI resolution accepts aliases, which cannot confirm a trial ID.
            let doi = format!("10.1186/{id}");
            let url = http.endpoint(&format!("https://api.crossref.org/works/{doi}"))?;
            let mut record = metadata(http, &url, JSON)?["message"].take();
            if !record["DOI"]
                .as_str()
                .is_some_and(|actual| actual.eq_ignore_ascii_case(&doi))
            {
                return Err(not_found());
            }
            record["type"] = json!("dataset");
            record["URL"] = json!(format!("https://www.isrctn.com/{id}"));
            record
        }
        _ => return Err(super::input()),
    };
    item["number"] = json!(id);
    normalize_record(item, id)
}

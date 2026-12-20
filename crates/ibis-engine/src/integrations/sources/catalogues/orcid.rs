use super::*;

pub(super) const SOURCE: Catalogue = Catalogue::service(ID, OnlineService::Orcid, &["pub.orcid.org"]);

/// ORCID's people for a DOI, as (given names, family name).
pub(super) fn names(http: &Http, doi: &str) -> Result<Vec<(String, String)>, EngineError> {
    let mut endpoint = http.endpoint("https://pub.orcid.org/v3.0/expanded-search/")?;
    endpoint
        .query_pairs_mut()
        .append_pair("q", &format!("doi-self:\"{doi}\""))
        .append_pair("rows", "50");
    Ok(project(&metadata(http, &endpoint, JSON)?))
}

fn project(body: &Value) -> Vec<(String, String)> {
    array(&body["expanded-result"])
        .filter_map(|person| {
            Some((
                person["given-names"].as_str()?.trim().to_owned(),
                person["family-names"].as_str()?.trim().to_owned(),
            ))
        })
        .filter(|(given, family)| !given.is_empty() && !family.is_empty())
        .collect()
}

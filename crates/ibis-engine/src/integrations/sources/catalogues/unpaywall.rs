use super::*;

pub(super) const SOURCE: Catalogue = Catalogue::service(ID, OnlineService::Unpaywall, &["api.unpaywall.org"]);

pub(super) fn check(http: &Http, email: &str, doi: String) -> OpenAccessCheck {
    let mut check = OpenAccessCheck {
        doi,
        status: OpenAccessStatus::CouldNotCheck,
        open_access: None,
    };
    let Ok(mut endpoint) = http.endpoint("https://api.unpaywall.org/v2/") else {
        return check;
    };
    if doi_path(&mut endpoint, &check.doi).is_err() {
        return check;
    }
    endpoint.query_pairs_mut().append_pair("email", email);
    match super::metadata(http, &endpoint, JSON) {
        Ok(body) => {
            let best = &body["best_oa_location"];
            let location = if best["url_for_pdf"].is_string() {
                best
            } else {
                super::array(&body["oa_locations"])
                    .find(|location| location["url_for_pdf"].is_string())
                    .unwrap_or(best)
            };
            let text = |value: &Value| value.as_str().map(str::to_owned);
            check.status = OpenAccessStatus::Found;
            check.open_access = Some(OpenAccess {
                is_oa: body["is_oa"].as_bool().unwrap_or_default(),
                status: text(&body["oa_status"]),
                url: text(&location["url"]),
                pdf_url: text(&location["url_for_pdf"]),
                license: text(&location["license"]),
                version: text(&location["version"]),
            });
        }
        Err(error) if error.code == ErrorCode::NotFound => check.status = OpenAccessStatus::NotFound,
        Err(_) => {}
    }
    check
}

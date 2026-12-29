use super::*;

/// `later-citing` came out in 2020 and lists `later-withdrawn`, withdrawn in 2018.
pub(super) fn reply(path: &str) -> Option<String> {
    let message = match path.strip_prefix("/works/10.5555/later-")? {
        "citing" => json!({
            "DOI": "10.5555/later-citing", "published": {"date-parts": [[2020, 3, 5]]},
            "reference": [{"key": "one", "DOI": "10.5555/later-withdrawn", "doi-asserted-by": "publisher"}],
        }),
        "withdrawn" => json!({
            "DOI": "10.5555/later-withdrawn", "published": {"date-parts": [[2015]]},
            "updated-by": [{
                "type": "retraction", "source": "retraction-watch", "DOI": "10.5555/later-notice",
                "updated": {"date-parts": [[2018, 1, 2]]},
            }],
        }),
        _ => return None,
    };
    Some(json!({ "message": message }).to_string())
}

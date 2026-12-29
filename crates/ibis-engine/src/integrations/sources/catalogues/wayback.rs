use super::*;
use ibis_core::citable::PublicUrl;
use jiff::civil::{Date, DateTime};
use url::Position;

pub(super) const SOURCE: Catalogue =
    Catalogue::service(ID, OnlineService::Wayback, &["archive.org", "web.archive.org"]);

/// The original and capture date are part of the replay URL. Never infer
/// them from a page's metadata or from the date we ran a check.
pub(crate) struct Capture {
    pub original: Url,
    pub snapshot: Url,
    pub date: Date,
}

impl Capture {
    pub(super) fn parse(mut snapshot: Url) -> Option<Self> {
        if snapshot.host_str() != Some("web.archive.org") || snapshot.port().is_some() {
            return None;
        }
        // The query belongs to the embedded URL. Keep its escapes and literal pluses.
        let (stamp, target) = snapshot[Position::BeforePath..]
            .strip_prefix("/web/")?
            .split_once('/')?;
        if stamp.len() != 14 || !stamp.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let date = DateTime::strptime("%Y%m%d%H%M%S", stamp).ok()?.date();
        if date.year() <= 0 || &stamp[12..] > "59" {
            return None;
        }
        let original = http::link(PublicUrl::new(target)?.as_str()).ok()?;
        snapshot.set_scheme("https").ok()?;
        Some(Self {
            original,
            snapshot,
            date,
        })
    }

    pub(super) fn for_page(value: &str, page: &str) -> Option<Self> {
        let capture = Self::parse(http::link(value).ok()?)?;
        (capture.original.as_str() == page).then_some(capture)
    }
}

/// Wayback's closest snapshot of `url`, if it has one.
pub(crate) fn closest(http: &Http, url: &Url) -> Result<Option<Capture>, EngineError> {
    let mut available = http.endpoint("https://archive.org/wayback/available")?;
    available.query_pairs_mut().append_pair("url", url.as_str());
    let reply = metadata(http, &available, JSON)?;
    let snapshots = reply["archived_snapshots"].as_object().ok_or_else(service)?;
    let Some(found) = snapshots.get("closest") else {
        return Ok(None);
    };
    if found["available"] == false {
        return Ok(None);
    }
    if found["available"] != true || !found["status"].is_null() && found["status"] != "200" {
        return Err(service());
    }
    let capture = Capture::for_page(found["url"].as_str().ok_or_else(service)?, url.as_str()).ok_or_else(service)?;
    if let Some(stamp) = found.get("timestamp")
        && stamp.as_str() != capture.snapshot.path().split('/').nth(2)
    {
        return Err(service());
    }
    Ok(Some(capture))
}

/// A snapshot request may have reached Wayback even when its reply was lost.
#[allow(dead_code, reason = "an ability may be removed")]
pub(crate) enum Publication {
    Saved(Capture),
    Requested,
    Unknown,
}

#[allow(dead_code, reason = "an ability may be removed")]
pub(crate) fn publish(http: &Http, url: &Url) -> Result<Publication, EngineError> {
    let save = http.endpoint("https://web.archive.org/save/")?;
    let target = Url::parse(&format!("{save}{url}")).map_err(|_| input())?;
    match http.get(&target, "*/*") {
        Ok(response) => {
            let capture = ["content-location", "location"]
                .into_iter()
                .filter_map(|name| location(&response, name, &save))
                .find_map(|link| Capture::for_page(link.as_str(), url.as_str()));
            match (response.status().as_u16(), capture) {
                (200..=299 | 301 | 302 | 303 | 307 | 308, Some(capture)) => Ok(Publication::Saved(capture)),
                (202, None) => Ok(Publication::Requested),
                (400..=499, _) => Err(service()),
                _ => Ok(Publication::Unknown),
            }
        }
        // A lost answer is not evidence that Wayback did nothing.
        Err(error)
            if matches!(
                error.reason,
                Some(ErrorReason::OnlineService | ErrorReason::OnlineOffline)
            ) =>
        {
            Ok(Publication::Unknown)
        }
        Err(error) => Err(error),
    }
}

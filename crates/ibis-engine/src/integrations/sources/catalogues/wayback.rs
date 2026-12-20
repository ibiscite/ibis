use super::*;

pub(super) const SOURCE: Catalogue =
    Catalogue::service(ID, OnlineService::Wayback, &["archive.org", "web.archive.org"]);

/// Wayback's closest snapshot of `url`, if it has one.
pub(super) fn closest(http: &Http, url: &Url) -> Result<Option<String>, EngineError> {
    let mut available = http.endpoint("https://archive.org/wayback/available")?;
    available.query_pairs_mut().append_pair("url", url.as_str());
    project(&metadata(http, &available, JSON)?)
}

fn project(available: &Value) -> Result<Option<String>, EngineError> {
    let snapshots = available["archived_snapshots"].as_object().ok_or_else(service)?;
    snapshots
        .get("closest")
        .filter(|found| found["available"] == true)
        .map(|found| found["url"].as_str().and_then(snapshot_url).ok_or_else(service))
        .transpose()
}

/// The capture day of a Wayback snapshot URL, as YYYY-MM-DD.
pub(super) fn snapshot_date(snapshot: &str) -> Option<String> {
    let stamp = snapshot.split("/web/").nth(1)?.get(..8)?;
    stamp
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| format!("{}-{}-{}", &stamp[..4], &stamp[4..6], &stamp[6..8]))
}

pub(crate) fn archive(engine: &Engine, request: ArchiveRequest, cancel: &Cancellation) -> Answer<ArchiveResult> {
    let http = &engine.online_http(cancel)?;
    http.require(OnlineService::Wayback)?;
    let settings = engine.online_permission(cancel)?;
    let url = http.link(&request.url)?;
    if let Some(snapshot) = closest(http, &url)? {
        return archive_result(settings, &url, ArchiveStatus::Existing, Some(snapshot));
    }
    if !request.save {
        return archive_result(settings, &url, ArchiveStatus::NoSnapshot, None);
    }
    cancel.check()?;
    let save = http.endpoint("https://web.archive.org/save/")?;
    let target = Url::parse(&format!("{save}{url}")).map_err(|_| input())?;
    let response = http.get(&target, "*/*")?;
    let snapshot = ["content-location", "location"]
        .into_iter()
        .find_map(|name| location(&response, name, &save).and_then(|url| snapshot_url(url.as_str())));
    match (response.status().as_u16(), snapshot) {
        (200..=299 | 301 | 302 | 303 | 307 | 308, Some(snapshot)) => {
            archive_result(settings, &url, ArchiveStatus::Saved, Some(snapshot))
        }
        (202, None) => archive_result(settings, &url, ArchiveStatus::Requested, None),
        _ => Err(service()),
    }
}

fn snapshot_url(value: &str) -> Option<String> {
    let mut url = http::link(value).ok()?;
    if url.host_str() != Some("web.archive.org") || url.port().is_some() {
        return None;
    }
    let (timestamp, target) = url.path().strip_prefix("/web/")?.split_once('/')?;
    if timestamp.len() != 14 || !timestamp.bytes().all(|byte| byte.is_ascii_digit()) || target.is_empty() {
        return None;
    }
    url.set_scheme("https").ok()?;
    Some(url.into())
}

fn archive_result(
    settings: &std::path::Path,
    url: &Url,
    status: ArchiveStatus,
    snapshot_url: Option<String>,
) -> Answer<ArchiveResult> {
    let snapshot_date = snapshot_url.as_deref().and_then(snapshot_date);
    if let Some(snapshot) = &snapshot_url {
        status::update(settings, |kept| {
            let entry = kept.links.entry(url.to_string()).or_default();
            entry.snapshot_url = Some(snapshot.clone());
            entry.snapshot_date.clone_from(&snapshot_date);
        });
    }
    let text = snapshot_url.as_ref().map_or_else(
        || match status {
            ArchiveStatus::Requested => "Wayback accepted the request. A snapshot URL is not available yet.".into(),
            _ => "No snapshot found in Wayback.".into(),
        },
        |snapshot| format!("{snapshot} ({})", snapshot_date.as_deref().unwrap_or_default()),
    );
    answer(
        ArchiveResult {
            status,
            snapshot_url,
            snapshot_date,
        },
        text,
        matches!(status, ArchiveStatus::NoSnapshot | ArchiveStatus::Requested),
    )
}

//! A free PDF the person asked Ibis to save beside their library.
use super::http::{Http, REDIRECTS};
use super::{location, service};
use crate::Cancellation;
use ibis_core::contract::EngineError;
use std::io::Read;
use std::path::Path;

/// The largest PDF saved, well above nearly every article or book.
const MAX_PDF: u64 = 512 * 1024 * 1024;

/// The PDF at `url` in a new hidden file in `dir`, following a few
/// redirects, each to a public host. Refused when what comes back is not a
/// PDF, such as a publisher's sign-in page.
pub(crate) fn pdf(
    http: &Http,
    url: &str,
    dir: &Path,
    cancel: &Cancellation,
) -> Result<tempfile::NamedTempFile, EngineError> {
    let mut url = http.link(url)?;
    for _ in 0..=REDIRECTS {
        cancel.check()?;
        let response = http.download(&url)?;
        if response.status().is_redirection() {
            let next = location(&response, "location", &url).ok_or_else(service)?;
            url = http.link(next.as_str())?;
            continue;
        }
        if !response.status().is_success() {
            return Err(service());
        }
        return save(response, dir);
    }
    Err(service())
}

fn save(mut response: ureq::http::Response<ureq::Body>, dir: &Path) -> Result<tempfile::NamedTempFile, EngineError> {
    let mut file = tempfile::Builder::new()
        .prefix(".ibis-")
        .suffix(".part")
        .tempfile_in(dir)
        .map_err(|_| service())?;
    let mut body = response.body_mut().with_config().limit(MAX_PDF).reader();
    let mut head = [0u8; 1024];
    let mut read = 0;
    while read < head.len() {
        match body.read(&mut head[read..]).map_err(|_| service())? {
            0 => break,
            more => read += more,
        }
    }
    // A PDF starts with `%PDF-`, after at most some bytes of junk readers allow.
    if !head[..read].windows(5).any(|window| window == b"%PDF-") {
        return Err(service());
    }
    std::io::Write::write_all(file.as_file_mut(), &head[..read]).map_err(|_| service())?;
    std::io::copy(&mut body, file.as_file_mut()).map_err(|_| service())?;
    file.as_file().sync_all().map_err(|_| service())?;
    Ok(file)
}

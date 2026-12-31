//! A free PDF the person asked Ibis to save or check once.
use super::http::{Http, REDIRECTS};
use super::{location, service};
use crate::Cancellation;
use ibis_core::contract::EngineError;
use ibis_sources::pdf::{MARK_WITHIN, MAX_FILE_BYTES, has_mark};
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
    let file = save(http, response(http, url, cancel)?, dir);
    file.map_err(|error| http.stopped().unwrap_or(error))
}

fn response(http: &Http, url: &str, cancel: &Cancellation) -> Result<ureq::http::Response<ureq::Body>, EngineError> {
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
        return Ok(response);
    }
    Err(service())
}

/// Keep the one-off check in memory, bounded by the PDF child's input limit.
pub(crate) fn snapshot(http: &Http, url: &str, cancel: &Cancellation) -> Result<Vec<u8>, EngineError> {
    let mut response = response(http, url, cancel)?;
    let mut body = http.allowed(response.body_mut().with_config().limit(MAX_FILE_BYTES).reader());
    let mut bytes = Vec::new();
    let mut chunk = [0; 32 * 1024];
    loop {
        cancel.check()?;
        let n = body
            .read(&mut chunk)
            .map_err(|_| http.stopped().unwrap_or_else(service))?;
        if n == 0 {
            return has_mark(&bytes).then_some(bytes).ok_or_else(service);
        }
        bytes.extend_from_slice(&chunk[..n]);
        if bytes.len() >= MARK_WITHIN && bytes.len() - n < MARK_WITHIN && !has_mark(&bytes) {
            return Err(service());
        }
    }
}

fn save(
    http: &Http,
    mut response: ureq::http::Response<ureq::Body>,
    dir: &Path,
) -> Result<tempfile::NamedTempFile, EngineError> {
    let mut file = tempfile::Builder::new()
        .prefix(".ibis-")
        .suffix(".part")
        .tempfile_in(dir)
        .map_err(|_| service())?;
    let mut body = http.allowed(response.body_mut().with_config().limit(MAX_PDF).reader());
    let mut head = [0u8; MARK_WITHIN];
    let mut read = 0;
    while read < head.len() {
        match body.read(&mut head[read..]).map_err(|_| service())? {
            0 => break,
            more => read += more,
        }
    }
    if !has_mark(&head[..read]) {
        return Err(service());
    }
    std::io::Write::write_all(file.as_file_mut(), &head[..read]).map_err(|_| service())?;
    std::io::copy(&mut body, file.as_file_mut()).map_err(|_| service())?;
    file.as_file().sync_all().map_err(|_| service())?;
    Ok(file)
}

//! A Zenodo draft from a pack: Ibis creates the record and uploads its
//! files with the person's own token, then hands over the draft's page. Only
//! the person publishes it, on Zenodo, so nothing goes public from here. The
//! token needs only Zenodo's `deposit:write` scope, which cannot publish.

use super::http::{Http, json};
use crate::Cancellation;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use serde_json::{Value, json};
use std::path::PathBuf;
use url::Url;

const API: &str = "https://zenodo.org/api/deposit/depositions";
const SANDBOX_API: &str = "https://sandbox.zenodo.org/api/deposit/depositions";
/// Zenodo takes at most this many files in one record.
pub(crate) const MAX_FILES: usize = 100;

/// The draft Zenodo made, to open and publish there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Draft {
    pub(crate) id: u64,
    pub(crate) link: String,
}

/// Create a draft titled `title`, with `description` as its HTML summary,
/// and upload `files` (name, local file) to it.
pub(crate) fn draft(
    http: &Http,
    token: &str,
    sandbox: bool,
    title: &str,
    description: &str,
    files: &[(String, PathBuf)],
    cancel: &Cancellation,
) -> Result<Draft, EngineError> {
    let token = token.trim();
    if token.is_empty() || token.len() > 1024 || !token.chars().all(|c| c.is_ascii_graphic()) {
        return Err(sign_in());
    }
    if files.len() > MAX_FILES {
        return Err(EngineError::new(ErrorCode::ResourceLimit));
    }
    let api = Url::parse(if sandbox { SANDBOX_API } else { API }).map_err(|_| refused())?;
    cancel.check()?;
    let metadata = json!({"metadata": {
        "title": title,
        "upload_type": "other",
        "description": description,
    }});
    let created = answer(http.send("POST", &api, token, "application/json", metadata.to_string())?)?;
    let id = created.get("id").and_then(Value::as_u64).ok_or_else(refused)?;
    let page = same_host(&api, created.pointer("/links/html"))?;
    let bucket = same_host(&api, created.pointer("/links/bucket"))?;
    for (name, path) in files {
        cancel.check()?;
        let mut target = bucket.clone();
        target
            .path_segments_mut()
            .map_err(|_| refused())?
            .pop_if_empty()
            .push(name);
        let file = std::fs::File::open(path).map_err(|_| EngineError::new(ErrorCode::Internal))?;
        answer(http.send("PUT", &target, token, "application/octet-stream", file)?)?;
    }
    Ok(Draft { id, link: page.into() })
}

/// A link Zenodo returned, refused unless it is on the API's own host, so
/// the token never goes anywhere else.
fn same_host(api: &Url, value: Option<&Value>) -> Result<Url, EngineError> {
    let url = value
        .and_then(Value::as_str)
        .and_then(|value| Url::parse(value).ok())
        .ok_or_else(refused)?;
    if url.scheme() == "https" && url.host_str() == api.host_str() && url.port() == api.port() {
        Ok(url)
    } else {
        Err(refused())
    }
}

fn answer(response: ureq::http::Response<ureq::Body>) -> Result<Value, EngineError> {
    match response.status().as_u16() {
        200..=299 => Ok(json(response).unwrap_or(Value::Null)),
        401 | 403 => Err(sign_in()),
        413 => Err(EngineError::new(ErrorCode::ResourceLimit)),
        429 => Err(EngineError::because(
            ErrorCode::SourceUnavailable,
            ErrorReason::OnlineLimited,
        )),
        _ => Err(refused()),
    }
}

fn sign_in() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::UploadSignIn)
}

fn refused() -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineService)
}

//! A Zenodo draft from a pack: Ibis creates the record and uploads its
//! files with the person's own token, then hands over the draft's page. Only
//! the person publishes it, on Zenodo, so nothing goes public from here. The
//! token needs only Zenodo's `deposit:write` scope, which cannot publish.

use super::http::json;
use crate::{Cancellation, Engine};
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
    pub(crate) complete: bool,
    pub(crate) link: String,
}

/// Create a draft titled `title`, with `description` as its HTML summary,
/// and upload `files` (name, local file) to it.
pub(crate) fn draft(
    engine: &Engine,
    token: &str,
    sandbox: bool,
    title: &str,
    description: &str,
    files: &[(String, PathBuf)],
    cancel: &Cancellation,
) -> Result<Draft, EngineError> {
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
    let http = engine.online_http(cancel)?;
    let created = answer(http.send("POST", &api, token, "application/json", metadata.to_string())?)?;
    let id = created.get("id").and_then(Value::as_u64).ok_or_else(refused)?;
    // Construct the page from the numeric receipt. Never surface response text,
    // credentials, or a service-supplied query in an upload report.
    let link = api.join(&format!("/uploads/{id}")).map_err(|_| refused())?.into();
    let complete = (|| -> Result<(), EngineError> {
        let bucket = same_host(&api, created.pointer("/links/bucket"))?;
        for (name, path) in files {
            let mut target = bucket.clone();
            target
                .path_segments_mut()
                .map_err(|_| refused())?
                .pop_if_empty()
                .push(name);
            let file = std::fs::File::open(path).map_err(|_| EngineError::new(ErrorCode::Internal))?;
            engine.check_online_actions(cancel)?;
            answer(http.send("PUT", &target, token, "application/octet-stream", file)?)?;
        }
        Ok(())
    })()
    .is_ok();
    Ok(Draft { complete, link })
}

/// A link Zenodo returned, refused unless it is on the API's own host, so
/// the token never goes anywhere else.
fn same_host(api: &Url, value: Option<&Value>) -> Result<Url, EngineError> {
    let url = value
        .and_then(Value::as_str)
        .and_then(|value| Url::parse(value).ok())
        .ok_or_else(refused)?;
    if url.origin() == api.origin()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url
            .path()
            .strip_prefix("/api/files/")
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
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

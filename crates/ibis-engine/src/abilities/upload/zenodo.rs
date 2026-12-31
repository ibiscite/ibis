//! A Zenodo draft from a pack: Ibis creates the record and uploads its
//! files with the person's own token, then hands over the draft's page. Only
//! the person publishes it, on Zenodo, so nothing goes public from here. The
//! token needs only Zenodo's `deposit:write` scope, which cannot publish.

use crate::abilities::sending::{Files, Sending, Sent};
use crate::online::http::json;
use crate::service::share::READING_LIST;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use serde_json::{Value, json};
use std::io::{Read, Seek};
use url::Url;

pub(super) const API: &str = "https://zenodo.org/api/deposit/depositions";
pub(super) const SANDBOX_API: &str = "https://sandbox.zenodo.org/api/deposit/depositions";
/// Zenodo takes at most this many files in one record.
pub(super) const MAX_FILES: usize = 100;

/// Create a draft at `api` and upload `files` to it. The reading list is also
/// the draft's description.
pub(super) fn draft(sending: &Sending, api: &str, mut files: Files) -> Result<Sent, EngineError> {
    let &Sending {
        engine,
        permit,
        token,
        title,
        cancel,
    } = sending;
    if files.len() > MAX_FILES {
        return Err(EngineError::new(ErrorCode::ResourceLimit));
    }
    let mut description = String::new();
    if let Some((_, list)) = files.iter_mut().find(|(name, _)| name == READING_LIST) {
        let mut text = String::new();
        list.read_to_string(&mut text)
            .and_then(|_| list.rewind())
            .map_err(|_| ErrorCode::Internal)?;
        if let Some((_, body)) = text.split_once("<ol>")
            && let Some((items, _)) = body.split_once("</ol>")
        {
            description = format!("<ol>{items}</ol>");
        }
    }
    let api = Url::parse(api).map_err(|_| refused())?;
    cancel.check()?;
    permit.check().map_err(|_| refused())?;
    let metadata = json!({"metadata": {
        "title": title,
        "upload_type": "other",
        "description": description,
    }});
    let http = engine.online_http(cancel)?;
    let metadata = metadata.to_string();
    let created = answer(http.send(
        "POST",
        &api,
        token,
        "application/json",
        metadata.as_bytes(),
        metadata.len() as u64,
    )?)?;
    let id = created.get("id").and_then(Value::as_u64).ok_or_else(refused)?;
    // Construct the page from the numeric receipt. Never surface response text,
    // credentials, or a service-supplied query in an upload report.
    let link = api.join(&format!("/uploads/{id}")).map_err(|_| refused())?.into();
    let all = files.len();
    let mut unconfirmed: Vec<String> = files.iter().map(|(name, _)| name.clone()).collect();
    // What went wrong here is told by what stays unconfirmed.
    let _ = (|| -> Result<(), EngineError> {
        let bucket = same_host(&api, created.pointer("/links/bucket"))?;
        for (name, file) in files {
            let mut target = bucket.clone();
            target
                .path_segments_mut()
                .map_err(|_| refused())?
                .pop_if_empty()
                .push(&name);
            engine.check_online_actions(cancel)?;
            permit.check().map_err(|_| refused())?;
            let size = file.metadata().map_err(|_| ErrorCode::Internal)?.len();
            let receipt = answer(http.send("PUT", &target, token, "application/octet-stream", file, size)?)?;
            if receipt["key"] == name.as_str() && receipt["size"] == size {
                unconfirmed.retain(|waiting| *waiting != name);
            }
        }
        Ok(())
    })();
    let complete = unconfirmed.is_empty();
    let none = unconfirmed.len() == all;
    Ok(Sent {
        complete,
        unconfirmed,
        message: if complete {
            "upload-made-draft"
        } else if http.stopped().is_none() {
            "upload-partial"
        } else if none {
            "upload-stopped-empty"
        } else {
            "upload-stopped"
        },
        link,
    })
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
    EngineError::because(ErrorCode::BadInput, ErrorReason::TokenRefused)
}

fn refused() -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineService)
}

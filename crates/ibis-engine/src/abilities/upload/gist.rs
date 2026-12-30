//! A secret GitHub Gist from a pack's text files: the reading lists and the
//! reference files, never attached files. A secret Gist is unlisted, not
//! private: anyone with its link can read it. The token needs only the
//! `gist` scope (or a fine-grained token's Gists write permission).

use crate::abilities::sending::{Files, Sending, Sent};
use crate::online::http::json;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use serde_json::{Map, Value, json};
use std::io::Read;
use url::Url;

/// The page that lists a person's own Gists.
pub(super) const GISTS: &str = "https://gist.github.com/";
const API: &str = "https://api.github.com/gists";
/// GitHub truncates a Gist file past this through its API.
pub(super) const MAX_FILES: usize = 300;
pub(super) const MAX_FILE_BYTES: usize = 1024 * 1024;

/// Create a secret Gist of the text `files`, and give its page.
pub(super) fn create(sending: &Sending, files: Files) -> Result<Sent, EngineError> {
    let &Sending {
        engine,
        permit,
        token,
        title,
        cancel,
    } = sending;
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(EngineError::new(ErrorCode::ResourceLimit));
    }
    let mut contents = Map::new();
    for (name, mut file) in files {
        let mut text = String::new();
        file.read_to_string(&mut text).map_err(|_| ErrorCode::BadInput)?;
        if text.len() > MAX_FILE_BYTES {
            return Err(EngineError::new(ErrorCode::ResourceLimit));
        }
        contents.insert(name, json!({ "content": text }));
    }
    let names: Vec<String> = contents.keys().cloned().collect();
    let sizes: Vec<(String, usize)> = contents
        .iter()
        .map(|(name, file)| (name.clone(), file["content"].as_str().map_or(0, str::len)))
        .collect();
    let body = json!({"description": title, "public": false, "files": contents}).to_string();
    cancel.check()?;
    permit.check().map_err(|_| refused())?;
    let api = Url::parse(API).map_err(|_| refused())?;
    let http = engine.online_http(cancel)?;
    let sent = http.send(
        "POST",
        &api,
        token,
        "application/json",
        body.as_bytes(),
        body.len() as u64,
    );
    let response = match sent {
        Err(_) if http.stopped().is_some() => {
            return Ok(Sent {
                complete: false,
                unconfirmed: names,
                message: "upload-gist-stopped",
                link: GISTS.to_owned(),
            });
        }
        sent => sent?,
    };
    let created: Value = match response.status().as_u16() {
        // The Gist exists by now, whatever is wrong with the answer.
        200..=299 => json(response).map_err(|_| refused())?,
        401 | 403 | 404 => return Err(sign_in()),
        413 | 422 => return Err(EngineError::new(ErrorCode::ResourceLimit)),
        429 => {
            return Err(EngineError::because(
                ErrorCode::SourceUnavailable,
                ErrorReason::OnlineLimited,
            ));
        }
        _ => return Err(refused()),
    };
    let public = created.get("public").and_then(Value::as_bool).ok_or_else(refused)?;
    let page = created
        .get("html_url")
        .and_then(Value::as_str)
        .and_then(|page| Url::parse(page).ok())
        .filter(|page| {
            page.scheme() == "https"
                && page.host_str() == Some("gist.github.com")
                && page.port().is_none()
                && page.username().is_empty()
                && page.password().is_none()
                && page.query().is_none()
                && page.fragment().is_none()
                && !page.path().contains(token)
                && page
                    .path()
                    .trim_start_matches('/')
                    .split_once('/')
                    .is_some_and(|(owner, id)| {
                        !owner.is_empty()
                            && owner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                            && !id.is_empty()
                            && id.bytes().all(|b| b.is_ascii_hexdigit())
                    })
        })
        .map(String::from);
    if public {
        // Said even without a page to open: every minute counts.
        return Ok(Sent {
            complete: false,
            unconfirmed: Vec::new(),
            message: "upload-gist-public",
            link: page.unwrap_or_else(|| GISTS.to_owned()),
        });
    }
    let confirmed = |(name, size): &(String, usize)| created["files"][name]["size"] == *size;
    let unconfirmed: Vec<String> = sizes
        .into_iter()
        .filter(|file| !confirmed(file))
        .map(|(name, _)| name)
        .collect();
    let complete = unconfirmed.is_empty();
    Ok(Sent {
        complete,
        message: if complete {
            "upload-made-gist"
        } else {
            "upload-gist-partial"
        },
        unconfirmed,
        link: page.ok_or_else(refused)?,
    })
}

fn sign_in() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::TokenRefused)
}

fn refused() -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineService)
}

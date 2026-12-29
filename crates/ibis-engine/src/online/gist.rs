//! A secret GitHub Gist from a pack's text files: the reading lists and the
//! reference files, never attached files. A secret Gist is unlisted, not
//! private: anyone with its link can read it. The token needs only the
//! `gist` scope (or a fine-grained token's Gists write permission).

use super::http::{Http, json};
use crate::Cancellation;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use serde_json::{Map, Value, json};
use url::Url;

const API: &str = "https://api.github.com/gists";
/// GitHub truncates a Gist file past this through its API.
pub(crate) const MAX_FILE_BYTES: usize = 1024 * 1024;

/// Create a secret Gist described as `description` holding `files`
/// (name, text), and give its page.
pub(crate) fn create(
    http: &Http,
    token: &str,
    description: &str,
    files: &[(String, String)],
    cancel: &Cancellation,
) -> Result<String, EngineError> {
    let token = token.trim();
    if !crate::service::accounts::valid_token(token) {
        return Err(sign_in());
    }
    if files.is_empty() || files.len() > 300 || files.iter().any(|(_, text)| text.len() > MAX_FILE_BYTES) {
        return Err(EngineError::new(ErrorCode::ResourceLimit));
    }
    let mut contents = Map::new();
    for (name, text) in files {
        contents.insert(name.clone(), json!({ "content": text }));
    }
    let body = json!({"description": description, "public": false, "files": contents});
    cancel.check()?;
    let api = Url::parse(API).map_err(|_| refused())?;
    let response = http.send("POST", &api, token, "application/json", body.to_string())?;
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
    if created.get("public") != Some(&Value::Bool(false)) {
        return Err(refused());
    }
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
        .ok_or_else(refused)?;
    Ok(page.into())
}

fn sign_in() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::UploadSignIn)
}

fn refused() -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineService)
}

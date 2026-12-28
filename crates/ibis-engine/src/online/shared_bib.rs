//! The text of a shared `.bib` at a web address the person chose.
use super::http::{Http, REDIRECTS};
use super::{input, limited, location, service};
use crate::Cancellation;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use std::io::Read;

/// The largest bibliography fetched: tens of thousands of references.
const MAX_BIB: u64 = 16 * 1024 * 1024;

/// The text at `address`, following a few redirects, each to a public
/// `https` address. More than the cap is refused, never cut short.
pub(crate) fn text(http: &Http, address: &str, cancel: &Cancellation) -> Result<String, EngineError> {
    let secure = |address: &str| {
        http.link(address)
            .and_then(|url| (url.scheme() == "https").then_some(url).ok_or_else(input))
    };
    let mut url = secure(address)?;
    for _ in 0..=REDIRECTS {
        cancel.check()?;
        let mut response = http.bibliography(&url)?;
        let status = response.status();
        if status.is_redirection() {
            let next = location(&response, "location", &url).ok_or_else(service)?;
            url = secure(next.as_str()).map_err(|error| {
                if error.code == ErrorCode::BadInput {
                    service()
                } else {
                    error
                }
            })?;
            continue;
        }
        return match status.as_u16() {
            200..=299 => capped(
                response.body_mut().with_config().limit(MAX_BIB + 2).reader(),
                MAX_BIB,
                cancel,
            ),
            401 | 403 | 404 | 410 => Err(EngineError::because(
                ErrorCode::NotFound,
                ErrorReason::SharedBibNotFound,
            )),
            429 => Err(limited()),
            _ => Err(service()),
        };
    }
    Err(service())
}

fn capped(body: impl Read, most: u64, cancel: &Cancellation) -> Result<String, EngineError> {
    let mut body = body.take(most + 1);
    let mut bytes = Vec::new();
    let mut chunk = vec![0; 64 * 1024];
    loop {
        cancel.check()?;
        match body.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => bytes.extend_from_slice(&chunk[..read]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err(service()),
        }
    }
    if bytes.len() as u64 > most {
        return Err(ErrorCode::ResourceLimit.into());
    }
    String::from_utf8(bytes).map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownFormat))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_over_the_cap_is_refused_and_never_cut_short() {
        let cancel = Cancellation::default();
        assert_eq!(capped(&b"12345"[..], 5, &cancel).unwrap(), "12345");
        assert_eq!(
            capped(&b"123456"[..], 5, &cancel).unwrap_err().code,
            ErrorCode::ResourceLimit
        );
        assert_eq!(
            capped(&b"\xff\xfe"[..], 5, &cancel).unwrap_err().reason,
            Some(ErrorReason::UnknownFormat)
        );
    }
}

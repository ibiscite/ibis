//! Shared local API transport, presence checks and response validation.
//! Sending requests is left to a transport; this module never touches the network.

use thiserror::Error;

use ibis_core::zotero::Library;

/// A response from Zotero. Header names are matched without regard to case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    fn major(&self) -> Option<u32> {
        self.header("X-Zotero-Version")?.split('.').next()?.parse().ok()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim())
    }
}

/// Sends one GET request to the local API. `path` starts after `/api/`, for
/// example `users/0/items?limit=1`.
pub trait Transport {
    fn get(&mut self, path: &str) -> Result<Response, TransportError>;
}

/// Why a request could not be completed. Never carries payloads or
/// operating system messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TransportError {
    #[error("Zotero is not running, or it is not accepting connections")]
    Unreachable,
    #[error("Zotero did not answer in time")]
    TimedOut,
    #[error("Zotero's answer could not be read")]
    Malformed,
    #[error("Zotero's answer was too large")]
    TooLarge,
}

/// Why a library could not be read. Messages are fixed text for users and
/// diagnostics; they never include library content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum LiveError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error(
        "Zotero refused the connection. In Zotero, open Settings > Advanced and turn on \
         \"Allow other applications on this computer to communicate with Zotero\""
    )]
    NotAllowed,
    #[error("this Zotero group library was not found; check that you are still a member")]
    GroupNotFound,
    #[error("Zotero answered with an unexpected status ({0})")]
    Status(u16),
    #[error("Ibis requires Zotero 10 or newer")]
    TooOld,
    #[error("this Zotero API version is not supported")]
    UnsupportedVersion,
    #[error("Zotero's answer was incomplete")]
    Incomplete,
    #[error("the library kept changing while it was read; Ibis will try again")]
    Changing,
    #[error("reading Zotero exceeded the work limit")]
    Limit,
    #[error("reading Zotero was canceled")]
    Cancelled,
}

/// Whether Zotero is there to read from, found without reading any library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// Zotero is open and lets other applications read it.
    Available,
    /// Zotero is open, but "Allow other applications on this computer to
    /// communicate with Zotero" is off.
    AccessOff,
    /// Zotero answered but needs updating before its library can be read.
    TooOld,
    /// Nothing answered as Zotero.
    Absent,
}

/// Ask Zotero's local API root, which answers with fixed text and reads no
/// library.
pub fn presence(transport: &mut impl Transport) -> Presence {
    match transport.get("") {
        Ok(response) if matches!(response.major(), Some(1..=9)) => Presence::TooOld,
        Ok(response) if response.status == 200 => Presence::Available,
        Ok(response) if response.status == 403 => Presence::AccessOff,
        _ => Presence::Absent,
    }
}

pub(crate) fn request(transport: &mut impl Transport, library: Library, path: &str) -> Result<Response, LiveError> {
    checked(transport.get(path)?, matches!(library, Library::Group(_)))
}

pub(super) fn checked(response: Response, group: bool) -> Result<Response, LiveError> {
    let major = response.major();
    if matches!(major, Some(1..=9)) {
        return Err(LiveError::TooOld);
    }
    match response.status {
        200 => {}
        403 => return Err(LiveError::NotAllowed),
        404 if group => return Err(LiveError::GroupNotFound),
        status => return Err(LiveError::Status(status)),
    }
    // Zotero updates itself, so a newer one is read for as long as it speaks this version of its API.
    if !matches!(major, Some(10..)) || response.header("Zotero-API-Version") != Some("3") {
        return Err(LiveError::UnsupportedVersion);
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    /// A scripted Zotero: answers requests in order and records them.
    #[derive(Default)]
    struct Fake {
        answers: VecDeque<Result<Response, TransportError>>,
        asked: Vec<String>,
    }

    impl Fake {
        fn answer(mut self, response: Response) -> Self {
            self.answers.push_back(Ok(response));
            self
        }
        fn fail(mut self, error: TransportError) -> Self {
            self.answers.push_back(Err(error));
            self
        }
    }

    impl Transport for Fake {
        fn get(&mut self, path: &str) -> Result<Response, TransportError> {
            self.asked.push(path.to_string());
            self.answers.pop_front().unwrap_or(Err(TransportError::Unreachable))
        }
    }

    #[test]
    fn presence_is_read_from_the_api_root_without_reading_a_library() {
        let answer = |status| Response {
            status,
            ..Response::default()
        };
        let mut open = Fake::default().answer(answer(200));
        assert_eq!(presence(&mut open), Presence::Available);
        assert_eq!(open.asked, [""]);
        assert_eq!(presence(&mut Fake::default().answer(answer(403))), Presence::AccessOff);
        assert_eq!(presence(&mut Fake::default().answer(answer(404))), Presence::Absent);
        assert_eq!(
            presence(&mut Fake::default().fail(TransportError::Unreachable)),
            Presence::Absent
        );
    }

    #[test]
    fn a_newer_zotero_is_read_while_its_api_stays_the_same() {
        let ask = |zotero: &str, api: &str| {
            let response = Response {
                status: 200,
                headers: vec![
                    ("Zotero-API-Version".into(), api.into()),
                    ("X-Zotero-Version".into(), zotero.into()),
                ],
                ..Response::default()
            };
            request(&mut Fake::default().answer(response), Library::User, "users/0/items").map(|_| ())
        };
        for zotero in ["10.0.11", "11.0", "12.1"] {
            assert_eq!(ask(zotero, "3"), Ok(()), "{zotero}");
            assert_eq!(ask(zotero, "4"), Err(LiveError::UnsupportedVersion), "{zotero}");
        }
        assert_eq!(ask("9.0.4", "3"), Err(LiveError::TooOld));
        assert_eq!(ask("unknown", "3"), Err(LiveError::UnsupportedVersion));
    }

    #[test]
    fn refused_missing_and_foreign_answers_are_explained() {
        let response = |status, version: &str| Response {
            status,
            headers: vec![
                ("Zotero-API-Version".into(), version.into()),
                ("X-Zotero-Version".into(), "10.0".into()),
            ],
            ..Response::default()
        };
        let ask = |response, library| request(&mut Fake::default().answer(response), library, "users/0/items");
        assert_eq!(ask(response(200, "3"), Library::User).map(|_| ()), Ok(()));
        assert_eq!(ask(response(403, "3"), Library::User), Err(LiveError::NotAllowed));
        assert_eq!(
            ask(response(404, "3"), Library::Group(5)),
            Err(LiveError::GroupNotFound)
        );
        assert_eq!(ask(response(404, "3"), Library::User), Err(LiveError::Status(404)));
        assert_eq!(ask(response(302, "3"), Library::User), Err(LiveError::Status(302)));
        assert_eq!(
            ask(response(200, "2"), Library::User),
            Err(LiveError::UnsupportedVersion)
        );
        assert_eq!(
            ask(
                Response {
                    status: 200,
                    ..Response::default()
                },
                Library::User
            ),
            Err(LiveError::UnsupportedVersion)
        );
        assert_eq!(
            request(
                &mut Fake::default().fail(TransportError::Unreachable),
                Library::User,
                ""
            ),
            Err(LiveError::Transport(TransportError::Unreachable))
        );
        assert!(LiveError::NotAllowed.to_string().contains("Allow other applications"));
    }
}

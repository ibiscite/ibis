//! The one network connection Ibis makes: to Zotero on this computer.
//!
//! Requests go to `127.0.0.1` only, whatever address they name: the client
//! looks nothing up and has no proxy and no TLS. They carry no browser
//! `Origin` and no browser User-Agent (Zotero refuses browser-like requests),
//! follow no redirects and give up quickly. The rules of the conversation are
//! in [`api`].
//!
//! Whatever listens on the port is believed to be Zotero, as with any client
//! of Zotero's local API; requests carry nothing secret, and answers are
//! checked for `Zotero-API-Version: 3` and bounded in size and time.

use std::io::Read;
use std::net::Ipv4Addr;
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{NextTimeout, TcpConnector};

use api::{Response, Transport, TransportError};

pub mod api;
pub mod bbt;
pub mod closed;
pub mod discovery;
pub mod fulltext;
pub mod libraries;
/// Open an item's PDF in Zotero rather than the item, when it has one.
pub mod open;

#[derive(Clone, PartialEq, Eq)]
pub struct CollectionData {
    pub name: String,
    pub parent: Option<String>,
}

/// A valid Zotero key: eight capital letters and digits.
pub(crate) fn valid_key(key: &str) -> bool {
    key.len() == 8 && key.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// Zotero's local API port.
pub const DEFAULT_PORT: u16 = 23119;
/// Largest answer accepted: one page of items is far smaller.
pub const MAX_RESPONSE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const IO_TIMEOUT: Duration = Duration::from_secs(15);
/// The whole answer must arrive within this time, however it trickles in.
const DEADLINE: Duration = Duration::from_secs(60);

/// A Zotero PDF highlight's regular parent, with only the text the picker needs.
pub struct Highlight {
    pub parent_key: String,
    pub page_label: Option<String>,
    pub excerpt: String,
    pub modified: SystemTime,
}

impl Highlight {
    fn new(parent_key: &str, page_label: Option<&str>, text: &str, modified: i64) -> Option<Self> {
        if !valid_key(parent_key) {
            return None;
        }
        let text = text.trim_start();
        let excerpt = match text.char_indices().nth(280) {
            Some((end, next)) => {
                let prefix = &text[..end];
                if next.is_whitespace() || prefix.ends_with(char::is_whitespace) {
                    prefix
                } else {
                    prefix
                        .rsplit_once(char::is_whitespace)
                        .map_or(prefix, |(whole, _)| whole)
                }
            }
            None => text,
        }
        .trim_end();
        Some(Self {
            parent_key: parent_key.to_owned(),
            page_label: page_label
                .map(str::trim)
                .filter(|label| !label.is_empty() && label.len() <= 255)
                .map(str::to_owned),
            excerpt: (!excerpt.is_empty()).then(|| excerpt.to_owned())?,
            modified: SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(modified.try_into().ok()?))?,
        })
    }
}

/// Annotations one item lists at most; the rest are left out.
pub const MAX_ANNOTATIONS: usize = 2000;
/// Longest annotation text or comment kept, in bytes; a longer one is skipped.
const MAX_ANNOTATION_BYTES: usize = 16 * 1024;
/// The most lines drawn for one annotation on one page.
const MAX_ANNOTATION_RECTS: usize = 500;

/// A highlight or underline in Zotero's reading order.
#[derive(Clone, PartialEq, Eq)]
pub struct HighlightText {
    /// Creation time in UTC seconds. An edit does not make a mark new.
    pub added: Option<i64>,
    pub kind: AnnotationKind,
    pub attachment: String,
    pub key: String,
    pub text: String,
    pub comment: String,
    pub page_label: Option<String>,
    /// False if a field exceeded its byte limit.
    pub whole: bool,
}

impl HighlightText {
    fn new(
        attachment: &str,
        key: &str,
        kind: Option<AnnotationKind>,
        text: Option<&str>,
        comment: Option<&str>,
        label: &str,
        added: Option<&str>,
    ) -> Option<Self> {
        let kind = kind.filter(|kind| matches!(kind, AnnotationKind::Highlight | AnnotationKind::Underline))?;
        // SQLite can omit oversized fields before copying them into a row.
        let text = text.filter(|s| s.len() <= MAX_ANNOTATION_BYTES);
        let comment = comment.filter(|s| s.len() <= MAX_ANNOTATION_BYTES);
        let label = label.trim();
        let whole = text.is_some() && comment.is_some() && label.len() <= 255;
        if whole && text == Some("") && comment == Some("") {
            return None;
        }
        Some(Self {
            added: added
                .filter(|raw| (19..=32).contains(&raw.len()))
                .and_then(ibis_core::contract::added_date)
                .and_then(|utc| live::timestamp(&utc)),
            kind,
            attachment: attachment.to_owned(),
            key: key.to_owned(),
            text: text.unwrap_or_default().to_owned(),
            comment: comment.unwrap_or_default().to_owned(),
            page_label: (!label.is_empty() && label.len() <= 255).then(|| label.to_owned()),
            whole,
        })
    }
}

/// What a reader annotation is. Images and ink drawings hold no words and are
/// left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationKind {
    Highlight,
    Underline,
    /// A sticky note: only a comment.
    Note,
    /// Text typed on the page: only a comment.
    Text,
}

impl AnnotationKind {
    /// Zotero's name in the local API.
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "highlight" => Self::Highlight,
            "underline" => Self::Underline,
            "note" => Self::Note,
            "text" => Self::Text,
            _ => return None,
        })
    }

    /// Zotero's number in its database.
    fn from_number(number: i64) -> Option<Self> {
        Some(match number {
            1 => Self::Highlight,
            2 => Self::Note,
            5 => Self::Underline,
            6 => Self::Text,
            _ => return None,
        })
    }
}

/// Where Zotero drew an annotation on one page: left, bottom, right and top in
/// thousandths of a point, in the PDF's own unrotated coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnotationPlace {
    pub page: u32,
    pub rects: Vec<[i32; 4]>,
}

/// Zotero's `annotationPosition`. A highlight can go on to the next page.
/// Anything else in it, such as ink paths, says nothing about marked words.
fn places(position: &str) -> Vec<AnnotationPlace> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Position {
        page_index: u32,
        #[serde(default)]
        rects: Vec<[f64; 4]>,
        #[serde(default)]
        next_page_rects: Vec<[f64; 4]>,
    }
    if position.len() > MAX_ANNOTATION_BYTES {
        return Vec::new();
    }
    let Ok(position) = serde_json::from_str::<Position>(position) else {
        return Vec::new();
    };
    let place = |after: u32, rects: Vec<[f64; 4]>| {
        let rects: Vec<_> = rects
            .into_iter()
            .take(MAX_ANNOTATION_RECTS)
            .filter(|rect| rect.iter().all(|side| side.abs() <= 100_000.))
            .map(|rect| rect.map(|side| (side * 1000.).round() as i32))
            .collect();
        let page = position.page_index.checked_add(after)?;
        (!rects.is_empty()).then_some(AnnotationPlace { page, rects })
    };
    [place(1, position.rects), place(2, position.next_page_rects)]
        .into_iter()
        .flatten()
        .collect()
}

/// One Zotero reader annotation on an item's attachment, in reading order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemAnnotation {
    pub key: String,
    /// The attachment it is on.
    pub attachment: String,
    pub kind: AnnotationKind,
    /// The marked words; empty for a note or typed text.
    pub text: String,
    /// The reader's own comment.
    pub comment: String,
    /// The printed page label Zotero shows, when it knows one.
    pub page_label: Option<String>,
    /// The colour, as `#rrggbb`.
    pub color: Option<String>,
    /// Empty when Zotero doesn't say, or for a note that marks no words.
    pub places: Vec<AnnotationPlace>,
}

impl ItemAnnotation {
    #[expect(clippy::too_many_arguments, reason = "one per column Zotero keeps")]
    fn new(
        key: &str,
        attachment: &str,
        kind: AnnotationKind,
        text: Option<&str>,
        comment: Option<&str>,
        page_label: Option<&str>,
        color: Option<&str>,
        position: Option<&str>,
    ) -> Option<Self> {
        let (text, comment) = (text.unwrap_or_default().trim(), comment.unwrap_or_default().trim());
        if !valid_key(key)
            || !valid_key(attachment)
            || text.len() > MAX_ANNOTATION_BYTES
            || comment.len() > MAX_ANNOTATION_BYTES
            || text.is_empty() && comment.is_empty()
        {
            return None;
        }
        Some(Self {
            key: key.to_owned(),
            attachment: attachment.to_owned(),
            kind,
            text: text.to_owned(),
            comment: comment.to_owned(),
            page_label: page_label
                .map(str::trim)
                .filter(|label| !label.is_empty() && label.len() <= 255 && !label.chars().any(char::is_control))
                .map(str::to_owned),
            color: color
                .filter(|color| {
                    color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|b| b.is_ascii_hexdigit())
                })
                .map(str::to_ascii_lowercase),
            places: match kind {
                AnnotationKind::Highlight | AnnotationKind::Underline => position.map(places).unwrap_or_default(),
                AnnotationKind::Note | AnnotationKind::Text => Vec::new(),
            },
        })
    }
}

/// Zotero's local API on this computer.
#[derive(Debug, Clone, Copy)]
pub struct LocalZotero {
    port: u16,
    deadline: Duration,
    until: Option<std::time::Instant>,
    bytes_left: Option<u64>,
}

impl Default for LocalZotero {
    fn default() -> Self {
        Self::on_port(DEFAULT_PORT)
    }
}

impl LocalZotero {
    /// Another port on this computer, for tests.
    pub fn on_port(port: u16) -> Self {
        LocalZotero {
            port,
            deadline: DEADLINE,
            until: None,
            bytes_left: None,
        }
    }

    /// Every request must also end by `end`.
    pub fn until(mut self, end: std::time::Instant) -> Self {
        self.until = Some(end);
        self
    }

    /// Shorten the response deadline for an optional read.
    pub fn with_deadline(mut self, deadline: Duration) -> Self {
        self.deadline = deadline.min(DEADLINE);
        self
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.bytes_left == Some(0)
    }

    /// Limit the bytes read across the bodies of all responses.
    pub(crate) fn with_byte_budget(mut self, bytes: u64) -> Self {
        self.bytes_left = Some(bytes);
        self
    }
}

impl Transport for LocalZotero {
    fn get(&mut self, path: &str) -> Result<Response, TransportError> {
        if self.bytes_left == Some(0) {
            return Err(TransportError::TooLarge);
        }
        // The path is ours, but never let it change the request's shape.
        if !path.bytes().all(|b| b.is_ascii_graphic()) || path.starts_with('/') {
            return Err(TransportError::Malformed);
        }
        let remaining = self.until.map_or(self.deadline, |end| {
            end.saturating_duration_since(std::time::Instant::now())
                .min(self.deadline)
        });
        if remaining.is_zero() {
            return Err(TransportError::TimedOut);
        }
        let request = AGENT
            .get(format!("http://127.0.0.1:{}/api/{path}", self.port))
            .header("Zotero-API-Version", "3")
            .config()
            .timeout_global(Some(remaining))
            .build();
        read_response(request.call()?, self.bytes_left.as_mut())
    }
}

/// The client for Zotero's port. Each request is its own connection.
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .max_idle_connections(0)
        .max_response_header_size(MAX_HEADER_BYTES)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_per_read(Some(IO_TIMEOUT))
        .timeout_per_write(Some(IO_TIMEOUT))
        .user_agent(concat!("Ibis/", env!("CARGO_PKG_VERSION")))
        .accept("application/json")
        .accept_encoding("identity")
        .build();
    ureq::Agent::with_parts(config, TcpConnector::default(), Loopback)
});

/// Every address is this computer.
#[derive(Debug)]
struct Loopback;

impl Resolver for Loopback {
    fn resolve(&self, uri: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let port = uri.port_u16().ok_or(ureq::Error::HostNotFound)?;
        let mut addresses = self.empty();
        addresses.push((Ipv4Addr::LOCALHOST, port).into());
        Ok(addresses)
    }
}

impl From<ureq::Error> for TransportError {
    fn from(error: ureq::Error) -> Self {
        use std::io::ErrorKind;
        match error {
            // A refused connection can also time out (Windows retries it), so
            // both mean Zotero is not there.
            ureq::Error::Timeout(ureq::Timeout::Connect) => Self::Unreachable,
            ureq::Error::Timeout(_) => Self::TimedOut,
            ureq::Error::LargeResponseHeader(..) | ureq::Error::BodyExceedsLimit(_) => Self::TooLarge,
            ureq::Error::Io(error) => match error.kind() {
                ErrorKind::TimedOut | ErrorKind::WouldBlock => Self::TimedOut,
                ErrorKind::InvalidData | ErrorKind::UnexpectedEof => Self::Malformed,
                _ => Self::Unreachable,
            },
            _ => Self::Malformed,
        }
    }
}

/// Read a whole answer, within `bytes_left` when several share a budget.
fn read_response(
    response: ureq::http::Response<ureq::Body>,
    bytes_left: Option<&mut u64>,
) -> Result<Response, TransportError> {
    let (head, body) = response.into_parts();
    let limit = bytes_left
        .as_deref()
        .copied()
        .unwrap_or(MAX_RESPONSE_BYTES)
        .min(MAX_RESPONSE_BYTES);
    let mut bytes = Vec::new();
    let read = if body.content_length().is_some_and(|length| length > limit) {
        Err(TransportError::TooLarge)
    } else {
        match body.into_reader().take(limit + 1).read_to_end(&mut bytes) {
            Ok(read) if read as u64 > limit => Err(TransportError::TooLarge),
            Ok(_) => Ok(()),
            Err(error) => Err(ureq::Error::from(error).into()),
        }
    };
    if let Some(left) = bytes_left {
        *left = match read {
            Err(TransportError::TooLarge) => 0,
            _ => left.saturating_sub(bytes.len() as u64),
        };
    }
    read?;
    Ok(Response {
        status: head.status.as_u16(),
        headers: head
            .headers
            .iter()
            .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_owned())))
            .collect(),
        body: bytes,
    })
}

pub(crate) mod live;

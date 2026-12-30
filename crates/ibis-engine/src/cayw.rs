//! Requests to the editor endpoint, a Better BibTeX Cite as You Write
//! compatible address on `127.0.0.1`.
//!
//! The parser is the security boundary: bytes that any program on
//! the computer can send come in, and a typed request or a fixed refusal comes
//! out. Nothing from a request is ever echoed. A browser cannot be told apart
//! by `Origin` alone, because a page's `<img src>` sends none, so a page is kept
//! out four ways: the token in the path, which it cannot read; the headers
//! browsers add to anything they send; `Host`, which DNS rebinding cannot forge;
//! and answers with no CORS headers.

use crate::logbook::{Change, Document, Edit, Permit, State, Step, Text};
use crate::write::{Proposals, WriteError};
use ibis_core::contract::picker::DeliveryId;
use ibis_core::contract::{CitationForm, Fingerprint, OutputSpec};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

/// A one-way service gets a permit just like a file gets an order. Neither
/// LyXServer nor a CAYW GET gives us a document spot to read or remove.
/// The picker has reserved this delivery, including any references it owes.
/// Keep its identity and the exact payload's print, never the text or URL.
pub(crate) fn hand_over(
    settings: &Path,
    delivery: &DeliveryId,
    service: &str,
    bytes: &[u8],
    send: impl FnOnce(&Permit) -> State,
) -> Result<State, WriteError> {
    let step = Step {
        document: Document::Upload {
            service: service.into(),
        },
        mark: Fingerprint::of_bytes(String::from(delivery.clone()).as_bytes()),
        edits: vec![Edit {
            spot: service.into(),
            before: None,
            after: Some(Text {
                print: Fingerprint::of_bytes(bytes),
                text: None,
                around: None,
                bytes: None,
            }),
            at: None,
            needs: vec![],
        }],
        relies: vec![],
        created: None,
        staged: None,
    };
    let change = Change::by_person("send-citation", service.into(), vec![step])?;
    // Keep recovery from settling this step while its one send is in flight.
    let files = Proposals::beside(settings).lock()?;
    let book = files.logbook();
    let id = book.begin(change)?;
    let permit = book.start(&id, 0)?;
    let state = send(&permit);
    // Once the receiver could have the bytes, a recording failure must
    // consume the attempt too. Recovery will see Started or the last line.
    Ok(if book.ended(&permit, state.clone()).is_ok() {
        state
    } else {
        State::Unknown
    })
}

/// A request head is small; anything larger is not from an editor.
pub const MAX_HEAD_BYTES: usize = 8 * 1024;
const MAX_HEADERS: usize = 32;
pub(crate) const PATH: &str = "better-bibtex/cayw";

/// Why a request was refused. Fixed text: nothing a client sent is repeated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Malformed,
    /// Sent by a browser, or addressed through another host name.
    Browser,
    /// No token, or the wrong one.
    Token,
    NotFound,
    Method,
    TooLarge,
    Format,
    Option,
    Busy,
    Unavailable,
}

impl Refusal {
    pub const fn status(self) -> (u16, &'static str) {
        match self {
            Self::Malformed | Self::Format | Self::Option => (400, "Bad Request"),
            Self::Browser | Self::Token => (403, "Forbidden"),
            Self::NotFound => (404, "Not Found"),
            Self::Method => (405, "Method Not Allowed"),
            Self::TooLarge => (431, "Request Header Fields Too Large"),
            Self::Busy => (409, "Conflict"),
            Self::Unavailable => (503, "Service Unavailable"),
        }
    }
    pub const fn message(self) -> &'static str {
        match self {
            Self::Malformed => "This is not a request Ibis can read.",
            Self::Browser => "Ibis does not answer web pages.",
            Self::Token => "Use the address shown in Ibis Settings.",
            Self::NotFound => "Ibis has nothing at this address.",
            Self::Method => "Ibis only answers GET here.",
            Self::TooLarge => "This request is too large.",
            Self::Format => "Ibis cannot write this format.",
            Self::Option => "Ibis does not support this option.",
            Self::Busy => "Ibis is already waiting for a citation.",
            Self::Unavailable => "Open Ibis to choose a citation.",
        }
    }
}

/// What a citation is written as; formatted output uses the person's style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaywOutput {
    Key(OutputSpec),
    Style,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaywPick {
    pub output: CaywOutput,
    pub form: CitationForm,
    /// Also put the citation on the clipboard.
    pub clipboard: bool,
    pub has_context: bool,
    pub csl: Option<String>,
}

impl CaywPick {
    pub fn spec(&self, style: &str) -> OutputSpec {
        match &self.output {
            CaywOutput::Key(spec) => spec.clone(),
            CaywOutput::Style => OutputSpec::Csl {
                style: style.to_owned(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaywRequest {
    Probe,
    Pick(CaywPick),
}

/// The end of a request head in what has arrived so far.
pub fn head_end(bytes: &[u8]) -> Option<usize> {
    bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|end| end + 4)
}

/// Compare without stopping at the first difference.
fn same(given: &[u8], token: &[u8]) -> bool {
    given.len() == token.len() && given.iter().zip(token).fold(0, |differ, (a, b)| differ | (a ^ b)) == 0
}

pub fn parse(head: &[u8], port: u16, token: &str) -> Result<CaywRequest, Refusal> {
    if head.len() > MAX_HEAD_BYTES {
        return Err(Refusal::TooLarge);
    }
    let head = std::str::from_utf8(head).map_err(|_| Refusal::Malformed)?;
    let head = head.strip_suffix("\r\n\r\n").ok_or(Refusal::Malformed)?;
    let mut lines = head.split("\r\n");
    let start = lines.next().ok_or(Refusal::Malformed)?;
    let mut request = start.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (request.next(), request.next(), request.next(), request.next())
    else {
        return Err(Refusal::Malformed);
    };
    if !matches!(version, "HTTP/1.1" | "HTTP/1.0") {
        return Err(Refusal::Malformed);
    }
    check_headers(lines, port)?;
    if method != "GET" {
        return Err(Refusal::Method);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let path = path.strip_prefix('/').ok_or(Refusal::Malformed)?;
    let (given, rest) = path.split_once('/').unwrap_or((path, ""));
    // The token is checked before the path, so a wrong one learns nothing else.
    if path == PATH || !same(given.as_bytes(), token.as_bytes()) {
        return Err(Refusal::Token);
    }
    if rest != PATH {
        return Err(Refusal::NotFound);
    }
    options(query)
}

/// Each line a client sends, refusing anything a browser adds or that could
/// frame a second request. No proxy, cookie or body has a place here.
fn check_headers<'a>(lines: impl Iterator<Item = &'a str>, port: u16) -> Result<(), Refusal> {
    let mut host = None;
    for (count, line) in lines.enumerate() {
        if count >= MAX_HEADERS {
            return Err(Refusal::TooLarge);
        }
        let (name, value) = line.split_once(':').ok_or(Refusal::Malformed)?;
        if name.is_empty()
            || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || value.bytes().any(|byte| byte.is_ascii_control() && byte != b'\t')
        {
            return Err(Refusal::Malformed);
        }
        let name = name.to_ascii_lowercase();
        let value = value.trim();
        match name.as_str() {
            "origin" | "referer" | "cookie" | "access-control-request-method" | "access-control-request-headers" => {
                return Err(Refusal::Browser);
            }
            _ if name.starts_with("sec-") => return Err(Refusal::Browser),
            "transfer-encoding" | "upgrade" => return Err(Refusal::Malformed),
            "content-length" if value != "0" => return Err(Refusal::Malformed),
            "host" if host.replace(value).is_some() => return Err(Refusal::Malformed),
            _ => {}
        }
    }
    // Under DNS rebinding the browser names the attacker's host, so anything
    // but this computer's own names is a web page.
    let host = host.ok_or(Refusal::Browser)?;
    // Exactly one of this computer's own names and this port, compared as bytes:
    // no slicing can split a character, and `+23124` or `023124` is not 23124.
    let port = port.to_string();
    let named = |name: &str| {
        host.len() == name.len() + 1 + port.len()
            && host.as_bytes()[..name.len()].eq_ignore_ascii_case(name.as_bytes())
            && host.as_bytes()[name.len()] == b':'
            && &host.as_bytes()[name.len() + 1..] == port.as_bytes()
    };
    if named("127.0.0.1") || named("localhost") {
        Ok(())
    } else {
        Err(Refusal::Browser)
    }
}

fn decode(text: &str) -> Result<String, Refusal> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        match byte {
            b'%' => {
                let [high, low, tail @ ..] = rest else {
                    return Err(Refusal::Malformed);
                };
                let digit = |byte: u8| char::from(byte).to_digit(16).ok_or(Refusal::Malformed);
                bytes.push((digit(*high)? * 16 + digit(*low)?) as u8);
                rest = tail;
            }
            b'+' => bytes.push(b' '),
            byte => bytes.push(byte),
        }
    }
    let text = String::from_utf8(bytes).map_err(|_| Refusal::Malformed)?;
    if text.chars().any(char::is_control) {
        return Err(Refusal::Malformed);
    }
    Ok(text)
}

fn truthy(value: &str) -> Result<bool, Refusal> {
    match value {
        "" | "1" | "true" | "yes" => Ok(true),
        "0" | "false" | "no" => Ok(false),
        _ => Err(Refusal::Option),
    }
}

fn options(query: &str) -> Result<CaywRequest, Refusal> {
    let mut has_context = false;
    let mut csl = None;
    let mut format = None;
    let mut command = None;
    let mut brackets = false;
    let mut clipboard = false;
    let mut probe = false;
    let mut seen: Vec<String> = vec![];
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let (name, value) = (decode(name)?, decode(value)?);
        if seen.contains(&name) {
            return Err(Refusal::Option);
        }
        match name.as_str() {
            "document" | "bibliography" => {
                if !std::path::Path::new(&value).is_absolute() {
                    return Err(Refusal::Option);
                }
                has_context = true;
            }
            "csl" if !value.is_empty() => csl = Some(value),
            "format" => format = Some(value),
            "command" => command = Some(value),
            "brackets" => brackets = truthy(&value)?,
            "clipboard" => clipboard = truthy(&value)?,
            "probe" => probe = truthy(&value)?,
            // Window behaviour with no meaning for a picker that is already a
            // window of its own.
            "minimize" | "texstudio" | "select" | "application" => {}
            // Asking for this and being given something else would be a lie.
            _ => return Err(Refusal::Option),
        }
        seen.push(name);
    }
    if probe {
        return Ok(CaywRequest::Probe);
    }
    let (output, form) = output(format.as_deref().unwrap_or("pandoc"), command.as_deref(), brackets)?;
    Ok(CaywRequest::Pick(CaywPick {
        output,
        form,
        clipboard,
        has_context,
        csl,
    }))
}

fn key(syntax: &str, command: Option<&str>) -> CaywOutput {
    CaywOutput::Key(OutputSpec::Key {
        syntax: syntax.into(),
        command: command.map(str::to_owned),
    })
}

/// One row per format. A command the syntax cannot write is
/// refused rather than swapped for one it can.
fn output(format: &str, command: Option<&str>, brackets: bool) -> Result<(CaywOutput, CitationForm), Refusal> {
    use CitationForm::{BibliographyOnly, Narrative, Normal};
    let no_command = |result: (CaywOutput, CitationForm)| match command {
        None | Some("") => Ok(result),
        Some(_) => Err(Refusal::Format),
    };
    match format {
        "pandoc" => no_command((key("pandoc", (!brackets).then_some("bare")), Normal)),
        "biblatex" => match command {
            None | Some("" | "autocite") => Ok((key("biblatex", Some("autocite")), Normal)),
            Some(command @ ("parencite" | "textcite")) => Ok((key("biblatex", Some(command)), Normal)),
            Some("cite") => Ok((key("latex", Some("cite")), Normal)),
            Some(_) => Err(Refusal::Format),
        },
        "natbib" => match command {
            None | Some("" | "cite") => Ok((key("latex", Some("cite")), Normal)),
            Some("citep") => Ok((key("natbib", None), Normal)),
            Some("citet") => Ok((key("natbib", None), Narrative)),
            Some(_) => Err(Refusal::Format),
        },
        "latex" | "cite" => no_command((key("latex", Some("cite")), Normal)),
        "citep" => no_command((key("natbib", None), Normal)),
        "citet" => no_command((key("natbib", None), Narrative)),
        "typst" => no_command((key("typst", None), Normal)),
        "mmd" => no_command((key("multi-markdown", None), Normal)),
        "asciidoctor-bibtex" => no_command((key("ascii-doc", None), Normal)),
        "jupyter" => no_command((key("jupyter", None), Normal)),
        "json" => no_command((key("cayw-json", None), Normal)),
        "scannable-cite" => no_command((key("scannable-cite", None), Normal)),
        "formatted-citation" => no_command((CaywOutput::Style, Normal)),
        "formatted-bibliography" => no_command((CaywOutput::Style, BibliographyOnly)),
        _ => Err(Refusal::Format),
    }
}

/// One whole response. It carries no CORS header, so a page that reaches this
/// far still cannot read it, and it is never cached or sniffed as a script.
pub fn response(status: (u16, &str), body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {} {}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{body}",
        status.0,
        status.1,
        body.len()
    )
    .into_bytes()
}

/// The final byte proves only that we handed off the answer. The client
/// inserts it later, without a return channel for the resulting document.
pub(crate) fn reply(
    settings: &Path,
    delivery: &DeliveryId,
    bytes: &[u8],
    until: Instant,
    live: impl Fn() -> bool,
    write: impl FnMut(&[u8], Duration) -> io::Result<usize>,
) -> bool {
    let mut sent = false;
    let recorded = hand_over(settings, delivery, "Cite as You Write", bytes, |permit| {
        if !live() || Instant::now() >= until {
            return State::NotDone;
        }
        sent = write_by(bytes, until, || live() && permit.check().is_ok(), write);
        State::Unknown
    });
    sent && recorded.is_ok()
}

pub(crate) fn write_by(
    mut bytes: &[u8],
    until: Instant,
    live: impl Fn() -> bool,
    mut write: impl FnMut(&[u8], Duration) -> io::Result<usize>,
) -> bool {
    while !bytes.is_empty() && live() {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        match write(bytes, left) {
            Ok(0) | Err(_) => return false,
            Ok(n) => bytes = &bytes[n..],
        }
    }
    bytes.is_empty()
}

#[cfg(test)]
pub(crate) mod invented {
    use super::*;
    use crate::logbook::Logbook;
    use ibis_core::contract::write::{WriteLookup, WriteStatus, WriteTarget};
    use std::fs;

    pub fn claim(settings: &Path) -> DeliveryId {
        let id = DeliveryId::try_from("e".repeat(32)).unwrap();
        let book = Logbook::beside(settings);
        assert!(book.claim(&id, WriteTarget::Document).unwrap());
        book.sending(&id, Some(Fingerprint::of_bytes(b"draft"))).unwrap();
        id
    }

    pub fn check(settings: &Path, id: &DeliveryId, state: State) {
        let files = Proposals::beside(settings);
        for _ in 0..2 {
            let lock = files.lock().unwrap();
            let book = lock.logbook();
            assert!(!book.is_open());
            assert!(!book.claim(id, WriteTarget::Document).unwrap());
            let lookup = WriteLookup {
                operation: id.clone().into(),
            };
            let outcome = book.lookup(&lookup).unwrap().unwrap();
            assert_eq!(outcome.status, WriteStatus::Unknown);
            assert_eq!(outcome.undo, None);
            let ids: Vec<Fingerprint> = fs::read_dir(book.dir())
                .unwrap()
                .filter_map(|entry| serde_json::from_value(entry.ok()?.file_name().to_str()?.into()).ok())
                .collect();
            let [change] = ids.as_slice() else {
                panic!("expected exactly one change")
            };
            let record = book.record(change).unwrap();
            assert_eq!(record.states, [vec![state.clone()]]);
            let step = &record.change.steps[0];
            assert_eq!(step.mark, Fingerprint::of_bytes(lookup.operation.as_bytes()));
            assert!(step.edits[0].after.as_ref().unwrap().text.is_none());
            assert!(!record.undoable());
            assert!(book.undo(&lock, change, &Default::default()).is_err());
        }
    }

    /// Stop without unwinding, inside the receiver, after accepting the bytes.
    pub fn interrupted(send: impl FnOnce(&Path, &DeliveryId)) {
        const CHILD: &str = "IBIS_TEST_INTERRUPTED_HANDOFF";
        if let Some(folder) = std::env::var_os(CHILD) {
            let dir = Path::new(&folder);
            assert!(dir.join(".ibis-test-profile").is_file());
            let settings = dir.join("settings.json");
            send(&settings, &claim(&settings));
            panic!("the receiver never got the citation");
        }
        let home = crate::test_support::TestHome::new().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env(CHILD, home.config_dir())
            .env("IBIS_CONFIG_DIR", home.config_dir())
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(73), "{result:?}");
        let settings = home.config_dir().join("settings.json");
        assert!(Logbook::beside(&settings).is_open());
        check(
            &settings,
            &DeliveryId::try_from("e".repeat(32)).unwrap(),
            State::Unknown,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cayw_stopped_after_the_client_accepted_the_response() {
        invented::interrupted(|settings, delivery| {
            let bytes = response((200, "OK"), "[@reed]");
            reply(
                settings,
                delivery,
                &bytes,
                Instant::now() + Duration::from_secs(5),
                || true,
                |answer, _| {
                    assert_eq!(answer, bytes);
                    std::process::exit(73)
                },
            );
        });
    }

    #[test]
    fn cayw_cannot_replay_or_undo_an_edit_in_a_clients_buffer() {
        for lost in [true, false] {
            let home = crate::test_support::TestHome::new().unwrap();
            let settings = home.config_dir().join("settings.json");
            let delivery = invented::claim(&settings);
            let bytes = response((200, "OK"), "[@reed]");
            let mut buffer = Vec::new();
            let sent = reply(
                &settings,
                &delivery,
                &bytes,
                Instant::now() + Duration::from_secs(5),
                || true,
                |rest, _| {
                    let n = rest.len().min(17);
                    buffer.extend_from_slice(&rest[..n]);
                    if lost && n == rest.len() {
                        return Err(io::ErrorKind::ConnectionReset.into());
                    }
                    Ok(n)
                },
            );
            assert_eq!(sent, !lost);
            assert_eq!(buffer, bytes);
            buffer.extend_from_slice(b" edited");
            invented::check(&settings, &delivery, State::Unknown);
            assert!(buffer.ends_with(b"[@reed] edited"));
        }
    }

    const PORT: u16 = 23_124;
    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn head(target: &str, headers: &[&str]) -> Vec<u8> {
        let mut text = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\n");
        for header in headers {
            text.push_str(header);
            text.push_str("\r\n");
        }
        text.push_str("\r\n");
        text.into_bytes()
    }
    fn cayw(query: &str) -> String {
        format!("/{TOKEN}/better-bibtex/cayw{query}")
    }
    fn request(query: &str) -> Result<CaywRequest, Refusal> {
        parse(&head(&cayw(query), &[]), PORT, TOKEN)
    }
    fn pick(query: &str) -> CaywPick {
        match request(query) {
            Ok(CaywRequest::Pick(pick)) => pick,
            other => panic!("{query}: {other:?}"),
        }
    }

    #[test]
    fn explicit_context_is_detected_and_ambiguous_or_relative_paths_are_refused() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let document = directory.path().join("chapter.qmd");
        let bibliography = directory.path().join("refs.bib");
        let encode = |path: &std::path::Path| {
            path.to_string_lossy()
                .bytes()
                .map(|byte| format!("%{byte:02X}"))
                .collect::<String>()
        };
        let picked = pick(&format!(
            "?document={}&bibliography={}&csl=apa",
            encode(&document),
            encode(&bibliography)
        ));
        assert!(picked.has_context);
        let probe = format!("?probe=true&document={}", encode(&document));
        assert_eq!(request(&probe), Ok(CaywRequest::Probe));
        assert_eq!(request("?probe=true&bibliography=refs.bib"), Err(Refusal::Option));
        assert_eq!(picked.csl.as_deref(), Some("apa"));
        for query in ["?document=chapter.md", "?document=%2Fa.md&document=%2Fb.md", "?csl="] {
            assert_eq!(request(query), Err(Refusal::Option));
        }
    }

    #[test]
    fn a_format_or_option_ibis_cannot_honour_is_refused_not_replaced() {
        for query in [
            "?format=eta",
            "?format=translate",
            "?format=playground",
            "?format=biblatex&command=footcite",
            "?format=biblatex&command=fullcite%7Binjected%7D",
            "?format=natbib&command=citealt",
            "?format=typst&command=cite",
        ] {
            assert_eq!(request(query), Err(Refusal::Format), "{query}");
        }
        for query in [
            "?selected=true",
            "?page=p.",
            "?brackets=maybe",
            "?format=pandoc&format=typst",
            "?clipboard=2",
        ] {
            assert_eq!(request(query), Err(Refusal::Option), "{query}");
        }
    }

    #[test]
    fn anything_a_browser_adds_is_refused_even_with_the_token() {
        for header in [
            "Origin: https://invented.example",
            "origin: null",
            "Referer: https://invented.example/page",
            "Cookie: a=b",
            "Sec-Fetch-Site: cross-site",
            "Sec-Fetch-Mode: no-cors",
            "sec-fetch-dest: image",
            "Sec-CH-UA: invented",
            "Access-Control-Request-Method: GET",
        ] {
            assert_eq!(
                parse(&head(&cayw("?format=pandoc"), &[header]), PORT, TOKEN),
                Err(Refusal::Browser),
                "{header}"
            );
        }
    }
}

//! The Word add-in's loopback-only HTTPS origin. One request per connection.
use crate::{Backend, Defaults, Failure};
use clap::{Arg, ArgAction, ArgMatches, Command};
use ibis_core::contract::{EngineError, ErrorCode, ExitCode};
use ibis_engine::{Cancellation, Engine, Method, protocol};
use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::pem::PemObject};
use serde_json::json;
use std::{
    io::{self, BufRead, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

#[cfg(any(target_os = "macos", windows, test))]
mod certificate;

const PORT: u16 = 37477;
const CERT: &str = "localhost.pem";
const KEY: &str = "localhost-key.pem";
const HEADER_LIMIT: usize = 8192;

pub(super) fn command() -> Command {
    Command::new("word")
        .about("Serve the Ibis task pane for desktop Word")
        .subcommand_required(true)
        .subcommand(
            Command::new("setup")
                .about("Create the localhost certificate and sideload manifest")
                .arg(
                    Arg::new("trust")
                        .long("trust")
                        .action(ArgAction::SetTrue)
                        .help("Trust the certificate for this user"),
                ),
        )
        .subcommand(
            Command::new("serve")
                .about("Serve the task pane over HTTPS on 127.0.0.1:37477")
                .arg(
                    Arg::new("file")
                        .long("file")
                        .value_name("PATH")
                        .value_parser(clap::value_parser!(PathBuf))
                        .action(ArgAction::Append)
                        .help("Open a local library file; repeat for several"),
                )
                .arg(
                    Arg::new("test-certificate")
                        .long("test-certificate")
                        .hide(true)
                        .value_parser(clap::value_parser!(PathBuf))
                        .value_name("CERTIFICATE_DIRECTORY")
                        .help("Use a test certificate from this directory"),
                ),
        )
}

pub(super) fn run(
    engine: &Engine,
    matches: &ArgMatches,
    args: &ArgMatches,
    defaults: Defaults,
    output: &mut impl Write,
) -> Result<ExitCode, Failure> {
    let (name, action) = args.subcommand().ok_or(EngineError::new(ErrorCode::Usage))?;
    let supported = cfg!(any(target_os = "macos", windows));
    let test_certificate = (name == "serve")
        .then(|| action.get_one::<PathBuf>("test-certificate"))
        .flatten();
    if !supported && test_certificate.is_none() {
        return Err(Failure::new(
            ErrorCode::Usage,
            "The Word task pane needs desktop Word on Mac or Windows.",
        ));
    }
    let config = || {
        ibis_engine::identity::config_dir()
            .map(|root| root.join(ibis_engine::settings::Channel::Stable.profile()).join("word"))
            .ok_or_else(|| unavailable("Ibis could not find its settings folder."))
    };
    if name == "setup" {
        #[cfg(any(target_os = "macos", windows))]
        certificate::setup(&config()?, action.get_flag("trust"), output)?;
        return Ok(ExitCode::Ok);
    }
    let directory = match test_certificate {
        Some(directory) => directory.clone(),
        None => config()?,
    };
    let tls = tls(&directory)
        .map_err(|_| unavailable("Ibis could not load its Word certificate and key. Run ibis word setup first."))?;
    if matches.get_flag("zotero")
        || !crate::source_values::<u64>(matches, "zotero-group").is_empty()
        || !crate::source_values::<String>(matches, "source").is_empty()
        || !crate::source_values::<String>(matches, "zotero-profile").is_empty()
    {
        return Err(Failure::new(
            ErrorCode::Usage,
            "Use local library files with ibis word serve.",
        ));
    }
    let mut files = crate::source_values::<PathBuf>(matches, "file");
    files.extend(action.get_many::<PathBuf>("file").into_iter().flatten().cloned());
    if matches.get_flag("app-libraries")
        || (files.is_empty() && defaults == Defaults::App && test_certificate.is_none())
    {
        let app = crate::bounded(crate::app_libraries::load)
            .ok_or_else(|| unavailable("Ibis could not read the app's library settings."))??;
        if files.is_empty() && app.files.is_empty() {
            return Err(unavailable(
                "Choose a local library file with ibis word serve --file PATH.",
            ));
        }
        files.extend(app.files);
    }
    let cancel = Cancellation::default();
    for file in files {
        engine
            .open_file_id(&file, &cancel)
            .map_err(|error| Failure::explained(error, "Ibis could not open a Word library file."))?;
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT))
        .map_err(|_| unavailable("Ibis could not open localhost port 37477."))?;
    writeln!(
        output,
        "Ibis for Word is serving https://localhost:{PORT}/taskpane.html"
    )
    .and_then(|()| output.flush())
    .map_err(|_| unavailable("Ibis could not write to the terminal."))?;
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| listen(&listener, engine, &tls));
        }
        listen(&listener, engine, &tls);
    });
    Ok(ExitCode::Ok)
}

fn unavailable(message: &str) -> Failure {
    Failure::new(ErrorCode::SourceUnavailable, message)
}

fn tls(directory: &Path) -> io::Result<Arc<ServerConfig>> {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    let certificate = CertificateDer::from_pem_file(directory.join(CERT)).map_err(io::Error::other)?;
    let key = PrivateKeyDer::from_pem_file(directory.join(KEY)).map_err(io::Error::other)?;
    let config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)
        .map_err(io::Error::other)?;
    Ok(Arc::new(config))
}

fn listen(listener: &TcpListener, engine: &Engine, tls: &Arc<ServerConfig>) {
    while let Ok((socket, _)) = listener.accept() {
        let _ = connection(socket, PORT, engine, tls);
    }
}

/// A fixed per-connection read deadline also covers clients that send bytes slowly.
struct Socket {
    stream: TcpStream,
    deadline: Instant,
}

impl Read for Socket {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(remaining))?;
        self.stream.read(bytes)
    }
}

impl Write for Socket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

fn connection(socket: TcpStream, port: u16, engine: &Engine, tls: &Arc<ServerConfig>) -> io::Result<()> {
    use std::io::BufReader;
    socket.set_write_timeout(Some(Duration::from_secs(3)))?;
    let socket = Socket {
        stream: socket,
        deadline: Instant::now() + Duration::from_secs(5),
    };
    let tls = ServerConnection::new(Arc::clone(tls)).map_err(io::Error::other)?;
    let mut stream = BufReader::new(StreamOwned::new(tls, socket));
    let response = response(&mut stream, port, engine);
    let output = stream.get_mut();
    match response {
        Ok(Some((kind, body))) => send(output, "200 OK", kind, &body)?,
        Ok(None) => return Ok(()),
        Err(refused) => {
            eprintln!("ibis word refused {}", refused.kind);
            send(
                output,
                refused.status,
                "application/json",
                &serde_json::to_vec(&json!({"ok":false,"error":refused.kind}))?,
            )?;
        }
    }
    output.conn.send_close_notify();
    output.flush()
}

fn send(output: &mut impl Write, status: &str, kind: &str, body: &[u8]) -> io::Result<()> {
    write!(
        output,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
        Connection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
        Cross-Origin-Resource-Policy: same-origin\r\nReferrer-Policy: no-referrer\r\n\
        Content-Security-Policy: default-src 'self'; script-src 'self' https://appsforoffice.microsoft.com; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'\r\n\r\n",
        body.len()
    )?;
    output.write_all(body)
}

struct Refusal {
    status: &'static str,
    kind: &'static str,
}

fn refuse(status: &'static str, kind: &'static str) -> Refusal {
    Refusal { status, kind }
}

const BAD: &str = "400 Bad Request";
const FORBIDDEN: &str = "403 Forbidden";
type Response = (&'static str, std::borrow::Cow<'static, [u8]>);

fn response(reader: &mut impl io::BufRead, port: u16, engine: &Engine) -> Result<Option<Response>, Refusal> {
    let mut head = Vec::new();
    let mut slots = [httparse::EMPTY_HEADER; 64];
    let mut request = httparse::Request::new(&mut slots);
    let mut limited = reader.take(HEADER_LIMIT as u64);
    while !head.ends_with(b"\r\n\r\n") {
        let read = limited
            .read_until(b'\n', &mut head)
            .map_err(|_| refuse(BAD, "transport"))?;
        if read == 0 {
            return if head.is_empty() {
                Ok(None)
            } else {
                Err(refuse(BAD, "headers"))
            };
        }
    }
    if !request.parse(&head).is_ok_and(|result| result.is_complete()) {
        return Err(refuse(BAD, "headers"));
    }
    let only = |name: &str| {
        let mut values = request
            .headers
            .iter()
            .filter(|header| header.name.eq_ignore_ascii_case(name));
        let value = values.next()?.value;
        values.next().is_none().then_some(value)
    };
    let localhost = format!("localhost:{port}");
    let loopback = format!("127.0.0.1:{port}");
    if !only("host").is_some_and(|host| host == localhost.as_bytes() || host == loopback.as_bytes()) {
        return Err(refuse(FORBIDDEN, "host"));
    }
    match (request.method, request.path) {
        (Some("GET"), Some(path)) if path != "/rpc" => {
            // Word can include host information in the pane URL.
            let path = path.split_once('?').map_or(path, |(path, _)| path);
            return asset(path)
                .map(|(kind, bytes)| Some((kind, bytes.into())))
                .ok_or_else(|| refuse("404 Not Found", "path"));
        }
        (Some("POST"), Some("/rpc")) => {}
        _ => return Err(refuse("405 Method Not Allowed", "method")),
    }
    if only("origin") != Some(format!("https://{localhost}").as_bytes()) {
        return Err(refuse(FORBIDDEN, "origin"));
    }
    if !only("content-type").is_some_and(|kind| kind.eq_ignore_ascii_case(b"application/json")) {
        return Err(refuse("415 Unsupported Media Type", "content-type"));
    }
    if request
        .headers
        .iter()
        .any(|header| header.name.eq_ignore_ascii_case("transfer-encoding"))
    {
        return Err(refuse(BAD, "framing"));
    }
    let length = only("content-length")
        .filter(|value| !value.is_empty() && value.iter().all(u8::is_ascii_digit))
        .ok_or_else(|| refuse(BAD, "framing"))?;
    let length = std::str::from_utf8(length)
        .ok()
        .and_then(|len| len.parse::<usize>().ok())
        .filter(|&len| len <= protocol::MAX_REQUEST_BYTES)
        .ok_or_else(|| refuse("413 Content Too Large", "size"))?;
    let mut body = vec![0; length];
    reader.read_exact(&mut body).map_err(|_| refuse(BAD, "transport"))?;
    let call = protocol::parse_json(&body).map_err(|_| refuse(BAD, "json"))?;
    if !matches!(
        call.get("method").and_then(serde_json::Value::as_str),
        Some("fields" | "clues" | "search" | "styles")
    ) {
        return Err(refuse(FORBIDDEN, "rpc-method"));
    }
    let reply = Backend::Local(engine)
        .reply(Method::Call, &call, &Cancellation::default())
        .map_err(|_| refuse(BAD, "engine-request"))?;
    let encoded = serde_json::to_vec(&json!({"ok":true,"data":reply.data}))
        .map_err(|_| refuse("500 Internal Server Error", "reply"))?;
    Ok(Some(("application/json", encoded.into())))
}

fn asset(path: &str) -> Option<(&'static str, &'static [u8])> {
    Some(match path {
        "/" | "/taskpane.html" => (
            "text/html; charset=utf-8",
            include_bytes!("../../../plugins/word/taskpane.html"),
        ),
        "/taskpane.css" => (
            "text/css; charset=utf-8",
            include_bytes!("../../../plugins/word/taskpane.css"),
        ),
        "/ibis-mark.svg" => ("image/svg+xml", include_bytes!("../../../brand/exports/ibis-mark.svg")),
        "/ibis-mark-on-dark.svg" => (
            "image/svg+xml",
            include_bytes!("../../../brand/exports/ibis-mark-on-dark.svg"),
        ),
        "/taskpane.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/taskpane.mjs"),
        ),
        "/office.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/office.mjs"),
        ),
        "/client.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/client.mjs"),
        ),
        "/vendor/web-components.min.js" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/web-components.min.js"),
        ),
        "/vendor/fluent-themes.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/fluent-themes.mjs"),
        ),
        "/vendor/LICENSE-fluent-web-components.txt" => (
            "text/plain; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/LICENSE-fluent-web-components.txt"),
        ),
        "/vendor/NOTICE-fluent-web-components.txt" => (
            "text/plain; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/NOTICE-fluent-web-components.txt"),
        ),
        "/vendor/LICENSE-fluent-tokens.txt" => (
            "text/plain; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/LICENSE-fluent-tokens.txt"),
        ),
        "/vendor/LICENSE-fluent-system-icons.txt" => (
            "text/plain; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/LICENSE-fluent-system-icons.txt"),
        ),
        "/favicon-16.png" => ("image/png", include_bytes!("../../../brand/exports/png/favicon-16.png")),
        "/favicon-32.png" => ("image/png", include_bytes!("../../../brand/exports/png/favicon-32.png")),
        "/favicon-64.png" => ("image/png", include_bytes!("../../../brand/exports/png/favicon-64.png")),
        "/favicon-80.png" => ("image/png", include_bytes!("../../../brand/exports/png/favicon-80.png")),
        _ => return None,
    })
}

#[cfg(test)]
mod tests;

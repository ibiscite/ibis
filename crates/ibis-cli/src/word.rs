//! Ibis in desktop Word: one-step setup (a localhost certificate this account
//! trusts, and the add-in installed in Word), its status, its removal, and the
//! pane's loopback-only HTTPS origin. One request per connection.
//!
//! The pane reads the libraries the app chose, Zotero included, through the
//! warm engine the picker shares; it holds the engine only while Word uses it.
use crate::{Backend, Defaults, Failure};
use clap::{Arg, ArgAction, ArgMatches, Command};
use ibis_core::contract::{EngineError, ErrorCode, ExitCode};
use ibis_engine::{Cancellation, Engine, Method, protocol};
use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::pem::PemObject};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

#[cfg(any(target_os = "macos", windows, test))]
mod certificate;
#[cfg(any(target_os = "macos", windows))]
mod desktop;
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
mod document;
#[cfg(any(target_os = "macos", windows))]
mod install;

const PORT: u16 = 37477;
const CERT: &str = "localhost.pem";
const KEY: &str = "localhost-key.pem";
const HEADER_LIMIT: usize = 8192;
/// The engine is let go after this long without a pane request, so the warm
/// engine can stop when nothing else uses it.
const IDLE: Duration = Duration::from_secs(120);
/// A server the app starts waits this long for an older one to let go of the port.
const BIND_WAIT: Duration = Duration::from_secs(15);

pub(super) fn command(libraries: [&Arg; 4]) -> Command {
    Command::new("word")
        .about("Cite in desktop Word with the Ibis pane")
        .subcommand_required(true)
        .subcommand(
            Command::new("setup")
                .about("Set up the Ibis pane in Word: a localhost certificate this account trusts, and the add-in"),
        )
        .subcommand(Command::new("status").about("Show whether the Ibis pane is set up in Word and running"))
        .subcommand(Command::new("remove").about("Remove the Ibis pane from Word, with its certificate"))
        .subcommand(
            Command::new("insert")
                .about("Insert a live citation at the cursor in the front Word document")
                .args(libraries.map(Arg::clone))
                .arg(
                    Arg::new("key")
                        .value_name("KEY")
                        .num_args(1..)
                        .required_unless_present("with-app")
                        .help("Citation keys of the references to cite"),
                )
                .arg(style(
                    "CSL style ID or Ibis format for a document that has none yet, default APA",
                ))
                .arg(
                    Arg::new("with-app")
                        .long("with-app")
                        .hide(true)
                        .action(ArgAction::SetTrue)
                        .conflicts_with("key")
                        .help("Started by the picker: read its citation from standard input"),
                ),
        )
        .subcommand(
            Command::new("bibliography")
                .about("Insert the bibliography at the cursor in the front Word document")
                .args(libraries.map(Arg::clone))
                .arg(style(
                    "CSL style ID or Ibis format for a document that has none yet, default APA",
                )),
        )
        .subcommand(
            Command::new("refresh")
                .about("Update every citation and the bibliography in the front Word document")
                .args(libraries.map(Arg::clone))
                .arg(style("Change the document's style to this CSL style ID or Ibis format")),
        )
        .subcommand(
            Command::new("serve")
                .about("Serve the Ibis pane on 127.0.0.1:37477; the Ibis app runs this for you")
                .args(libraries.map(Arg::clone))
                .arg(
                    Arg::new("with-app")
                        .long("with-app")
                        .hide(true)
                        .action(ArgAction::SetTrue)
                        .help("Started by the app: wait for the port, and stop when standard input closes"),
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

fn style(help: &'static str) -> Arg {
    Arg::new("style").long("style").value_name("STYLE").help(help)
}

/// Where setup keeps the certificate, its key and the manifest.
fn folder() -> Result<PathBuf, Failure> {
    ibis_engine::identity::config_dir()
        .map(|root| root.join(ibis_engine::settings::Channel::Stable.profile()).join("word"))
        .ok_or_else(|| unavailable("Ibis could not find its settings folder."))
}

pub(super) fn run(
    engine: &Engine,
    matches: &ArgMatches,
    args: &ArgMatches,
    defaults: Defaults,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<ExitCode, Failure> {
    let (name, action) = args.subcommand().ok_or(EngineError::new(ErrorCode::Usage))?;
    let test_certificate = (name == "serve")
        .then(|| action.get_one::<PathBuf>("test-certificate"))
        .flatten();
    if !cfg!(any(target_os = "macos", windows)) && test_certificate.is_none() {
        return Err(Failure::new(
            ErrorCode::Usage,
            "The Word pane needs desktop Word on Mac or Windows.",
        ));
    }
    #[cfg(any(target_os = "macos", windows))]
    let json = matches.get_flag("json");
    match name {
        #[cfg(any(target_os = "macos", windows))]
        "setup" => {
            let status = install::setup(&folder()?)?;
            report(&status, json, output)?;
            Ok(ExitCode::Ok)
        }
        #[cfg(any(target_os = "macos", windows))]
        "status" => {
            report(&install::status(&folder()?), json, output)?;
            Ok(ExitCode::Ok)
        }
        #[cfg(any(target_os = "macos", windows))]
        "remove" => {
            let status = install::remove(&folder()?)?;
            report(&status, json, output)?;
            Ok(ExitCode::Ok)
        }
        #[cfg(any(target_os = "macos", windows))]
        "insert" | "bibliography" | "refresh" => edit(engine, matches, args, defaults, json, input, output),
        "serve" => {
            let directory = match test_certificate {
                Some(directory) => directory.clone(),
                None => folder()?,
            };
            serve(
                engine,
                matches,
                action.get_flag("with-app"),
                defaults,
                &directory,
                input,
                output,
            )
        }
        _ => Err(EngineError::new(ErrorCode::Usage).into()),
    }
}

/// Edits the front Word document: a citation or bibliography at the cursor,
/// or every field brought up to date. The picker runs `insert --with-app`
/// with the citation it formatted, and pastes text when nothing was written.
#[cfg(any(target_os = "macos", windows))]
fn edit(
    engine: &Engine,
    matches: &ArgMatches,
    args: &ArgMatches,
    defaults: Defaults,
    json: bool,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<ExitCode, Failure> {
    use document::{Command, Outcome};
    let (name, action) = args.subcommand().ok_or(EngineError::new(ErrorCode::Usage))?;
    use ibis_engine::{FieldCite, FieldsResult, request::ItemSelector};
    let mut style = action.get_one::<String>("style").cloned();
    let with_app = name == "insert" && action.get_flag("with-app");
    let command = match name {
        "insert" if with_app => {
            let mut text = String::new();
            input
                .read_to_string(&mut text)
                .map_err(|_| EngineError::new(ErrorCode::Usage))?;
            let citation: ibis_core::contract::picker::PickerWordCitation =
                serde_json::from_str(&text).map_err(|_| EngineError::new(ErrorCode::Usage))?;
            style = Some(citation.style);
            Command::Insert(
                citation
                    .references
                    .into_iter()
                    .map(|reference| FieldCite {
                        item: ItemSelector::Id(reference.item),
                        locator: reference.locator,
                        prefix: reference.prefix,
                        suffix: reference.suffix,
                        suppress_author: reference.suppress_author,
                    })
                    .collect(),
            )
        }
        "insert" => Command::Insert(
            action
                .get_many::<String>("key")
                .into_iter()
                .flatten()
                .map(|key| FieldCite {
                    item: ItemSelector::Key(key.clone()),
                    locator: None,
                    prefix: String::new(),
                    suffix: String::new(),
                    suppress_author: false,
                })
                .collect(),
        ),
        "bibliography" => Command::Bibliography,
        _ => Command::Refresh,
    };
    // An Ibis format id, as the picker sends it, names its CSL style.
    let style = style.map(
        |style| match ibis_engine::outputs::find(&style).map(|format| &format.output) {
            Some(ibis_core::contract::OutputSpec::Csl { style }) => style.clone(),
            _ => style,
        },
    );
    let restyle = name == "refresh" && style.is_some();
    // A new document takes APA, as the help says; one with a style keeps it.
    let style = style.or_else(|| (name != "refresh").then(|| "apa".to_owned()));
    let libraries = Libraries::new(engine, matches, defaults);
    let mut fields = |request: &ibis_engine::FieldsRequest| {
        let data = libraries
            .call(&json!({ "method": "fields", "params": request }))
            .map_err(|_| document::Problem::Engine)?;
        serde_json::from_value::<FieldsResult>(data).map_err(|_| document::Problem::Engine)
    };
    let outcome = desktop::Word::front()
        .and_then(|mut word| document::run(&mut word, command, style.as_deref(), restyle, &mut fields))
        .map_err(|problem| unavailable(&problem.sentence()))?;
    let written = if json || with_app {
        serde_json::to_string(&outcome)
            .map_err(|_| EngineError::new(ErrorCode::Internal))
            .map(|line| writeln!(output, "{line}"))?
    } else {
        match outcome {
            Outcome::Written { kept, changed, .. } => {
                let done = match name {
                    "insert" => "Inserted the citation.",
                    "bibliography" => "Inserted the bibliography.",
                    _ => "Updated the document.",
                };
                writeln!(output, "{done}").and_then(|()| {
                    if kept + changed == 0 {
                        return Ok(());
                    }
                    writeln!(
                        output,
                        "Left {} field(s) as they were: edited by hand or changed meanwhile.",
                        kept + changed
                    )
                })
            }
        }
    };
    written
        .and_then(|()| output.flush())
        .map_err(|_| unavailable("Ibis could not write to the terminal."))?;
    Ok(ExitCode::Ok)
}

/// What setup has done on this computer. The app's Settings row reads it as
/// JSON; people read it as lines.
#[derive(serde::Serialize, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Status {
    /// Desktop Word is on this computer.
    pub word: bool,
    /// The certificate and key exist and load.
    pub certificate: bool,
    /// This account trusts the certificate.
    pub trusted: bool,
    /// Word lists the add-in.
    pub add_in: bool,
    /// Something answers on the pane's port.
    pub serving: bool,
}

impl Status {
    #[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
    fn ready(self) -> bool {
        self.certificate && self.trusted && self.add_in
    }
}

#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
fn report(status: &Status, json: bool, output: &mut impl Write) -> Result<(), Failure> {
    let written = if json {
        let mut value = serde_json::to_value(status).map_err(|_| EngineError::new(ErrorCode::Internal))?;
        value["ready"] = status.ready().into();
        writeln!(output, "{value}")
    } else {
        let yes = |done: bool| if done { "yes" } else { "no" };
        writeln!(
            output,
            "Word on this computer: {}\nCertificate: {}\nTrusted by this account: {}\nAdd-in in Word: {}\nPane server running: {}",
            yes(status.word),
            yes(status.certificate),
            yes(status.trusted),
            yes(status.add_in),
            yes(status.serving),
        )
        .and_then(|()| match (status.ready(), status.word) {
            (true, _) => writeln!(
                output,
                "Restart Word if it is open, then find Ibis under Add-ins on the Home tab."
            ),
            (false, false) => writeln!(output, "Install Word, open it once, then run ibis word setup."),
            (false, true) => writeln!(output, "Run ibis word setup to finish."),
        })
    };
    written
        .and_then(|()| output.flush())
        .map_err(|_| unavailable("Ibis could not write to the terminal."))
}

/// Whether something already answers on the pane's port.
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
fn serving() -> bool {
    TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, PORT)),
        Duration::from_millis(300),
    )
    .is_ok()
}

/// The libraries the pane searches and cites from: the ones named on the
/// command line, or the app's, through the warm engine when there is one.
/// They are reopened when the app's library choice changes, and let go after
/// a quiet spell so the warm engine can stop.
pub(crate) struct Libraries<'a> {
    engine: &'a Engine,
    matches: Option<&'a ArgMatches>,
    defaults: Defaults,
    open: Mutex<Option<Opened<'a>>>,
}

struct Opened<'a> {
    backend: Backend<'a>,
    settings: Vec<Option<SystemTime>>,
    used: Instant,
}

/// When the app's settings files last changed, so a new library choice reopens.
fn settings_stamp() -> Vec<Option<SystemTime>> {
    let Some(root) = ibis_engine::identity::config_dir() else {
        return Vec::new();
    };
    [
        ibis_engine::settings::Channel::Stable,
        ibis_engine::settings::Channel::Nightly,
    ]
    .iter()
    .map(|channel| {
        std::fs::metadata(root.join(channel.profile()).join("settings.json"))
            .and_then(|file| file.modified())
            .ok()
    })
    .collect()
}

impl<'a> Libraries<'a> {
    /// Only what `engine` already holds: for tests.
    #[cfg(test)]
    pub(crate) fn local(engine: &'a Engine) -> Self {
        Self {
            engine,
            matches: None,
            defaults: Defaults::None,
            open: Mutex::new(None),
        }
    }

    fn new(engine: &'a Engine, matches: &'a ArgMatches, defaults: Defaults) -> Self {
        Self {
            engine,
            matches: Some(matches),
            defaults,
            open: Mutex::new(None),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Opened<'a>>> {
        self.open.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn opened(&self) -> Result<Opened<'a>, Failure> {
        let settings = settings_stamp();
        let backend = Backend::new(self.engine, self.defaults == Defaults::App);
        if let Some(matches) = self.matches {
            crate::open_libraries(&backend, matches, "word", self.defaults)?;
        }
        Ok(Opened {
            backend,
            settings,
            used: Instant::now(),
        })
    }

    /// Open now, so a library that cannot be read is reported at startup.
    fn prepare(&self) -> Result<(), Failure> {
        let opened = self.opened()?;
        *self.lock() = Some(opened);
        Ok(())
    }

    /// Let the warm engine go after a quiet spell. Libraries opened in this
    /// process stay, since they belong to its own engine.
    fn release_idle(&self) {
        let mut open = self.lock();
        if open
            .as_ref()
            .is_some_and(|opened| matches!(opened.backend, Backend::Remote(_)) && opened.used.elapsed() >= IDLE)
        {
            *open = None;
        }
    }

    fn call(&self, call: &Value) -> Result<Value, Refusal> {
        let mut open = self.lock();
        // The same call again once, on a fresh connection, when the warm engine
        // was replaced or stopped between requests.
        for attempt in 0..2 {
            let stale = open
                .as_ref()
                .is_none_or(|opened| self.matches.is_some() && opened.settings != settings_stamp());
            if stale || attempt > 0 {
                *open = None;
                *open = Some(
                    self.opened()
                        .map_err(|_| refuse("503 Service Unavailable", "library"))?,
                );
            }
            let Some(opened) = open.as_mut() else {
                return Err(refuse("503 Service Unavailable", "library"));
            };
            opened.used = Instant::now();
            match opened.backend.reply(Method::Call, call, &Cancellation::default()) {
                Ok(reply) => {
                    return serde_json::to_value(reply.data).map_err(|_| refuse("500 Internal Server Error", "reply"));
                }
                Err(error) if error.code == ErrorCode::SourceUnavailable && attempt == 0 => {}
                Err(error) => {
                    eprintln!("ibis word: the engine refused a request ({:?})", error.code);
                    return Err(refuse(BAD, "engine-request"));
                }
            }
        }
        Err(refuse("503 Service Unavailable", "engine"))
    }
}

fn serve(
    engine: &Engine,
    matches: &ArgMatches,
    with_app: bool,
    defaults: Defaults,
    directory: &Path,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<ExitCode, Failure> {
    let tls = match tls(directory) {
        Ok(tls) => tls,
        // The app starts the server whether or not Word is set up.
        Err(_) if with_app => return Ok(ExitCode::Ok),
        Err(_) => {
            return Err(unavailable(
                "Ibis could not load its Word certificate and key. Run ibis word setup first.",
            ));
        }
    };
    let libraries = Libraries::new(engine, matches, defaults);
    if let Err(failure) = libraries.prepare() {
        // The app's server keeps running: the pane says what to choose.
        if !with_app {
            return Err(failure);
        }
    }
    let deadline = Instant::now() + if with_app { BIND_WAIT } else { Duration::ZERO };
    let listener = loop {
        match TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)) {
            Ok(listener) => break listener,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(250)),
            // Another server already serves the pane.
            Err(_) if with_app => return Ok(ExitCode::Ok),
            Err(_) => {
                return Err(unavailable(
                    "Ibis could not open localhost port 37477. Is the Ibis app serving Word already?",
                ));
            }
        }
    };
    if !with_app {
        writeln!(
            output,
            "Ibis for Word is serving https://localhost:{PORT}/taskpane.html"
        )
        .and_then(|()| output.flush())
        .map_err(|_| unavailable("Ibis could not write to the terminal."))?;
    }
    std::thread::scope(|scope| {
        scope.spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(15));
                libraries.release_idle();
            }
        });
        for _ in 0..4 {
            scope.spawn(|| listen(&listener, &libraries, &tls));
        }
        if with_app {
            // The app holds this pipe open while it runs; the server stops with
            // it. The caller already holds standard input's lock, so this reads
            // the reader it was given rather than locking it again.
            let _ = io::copy(input, &mut io::sink());
            std::process::exit(0);
        }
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

fn listen(listener: &TcpListener, libraries: &Libraries<'_>, tls: &Arc<ServerConfig>) {
    while let Ok((socket, _)) = listener.accept() {
        let _ = connection(socket, PORT, libraries, tls);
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

fn connection(socket: TcpStream, port: u16, libraries: &Libraries<'_>, tls: &Arc<ServerConfig>) -> io::Result<()> {
    use std::io::BufReader;
    socket.set_write_timeout(Some(Duration::from_secs(3)))?;
    let socket = Socket {
        stream: socket,
        deadline: Instant::now() + Duration::from_secs(5),
    };
    let tls = ServerConnection::new(Arc::clone(tls)).map_err(io::Error::other)?;
    let mut stream = BufReader::new(StreamOwned::new(tls, socket));
    let response = response(&mut stream, port, libraries);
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
    // Word's Add-ins list and ribbon load the manifest's PNG icons from
    // another origin and keep a copy; with same-origin or no-store they fall
    // back to a generic icon. The icons are public brand marks.
    let (cache, resource) = if kind == "image/png" {
        ("max-age=86400", "cross-origin")
    } else {
        ("no-store", "same-origin")
    };
    write!(
        output,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
        Connection: close\r\nCache-Control: {cache}\r\nX-Content-Type-Options: nosniff\r\n\
        Cross-Origin-Resource-Policy: {resource}\r\nReferrer-Policy: no-referrer\r\n\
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

fn response(reader: &mut impl io::BufRead, port: u16, libraries: &Libraries<'_>) -> Result<Option<Response>, Refusal> {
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
    let data = libraries.call(&call)?;
    let encoded = serde_json::to_vec(&json!({"ok":true,"data":data}))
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

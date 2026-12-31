//! The Docs sidebar runs in the browser. Only the app's private stdin can
//! approve a pairing. The browser gets neither the notice id nor a vote.
//!
//! A browser may refuse to let Google's page reach this computer. The bridge
//! is a small window of our own that the sidebar opens then: it repeats the
//! sidebar's requests, and says which address each came from. It holds no key
//! and gets no right that the sidebar lacks.
use super::*;
mod addon;
use ibis_engine::{FieldsRequest, FieldsResult, google_docs};

const HTTP_PORT: u16 = 37478;

pub(crate) fn command() -> Command {
    let help = crate::cli("google-docs-service", &[]);
    Command::new("gdocs")
        .about(help.clone())
        .subcommand_required(true)
        .subcommand(
            Command::new("files")
                .about(crate::cli("google-docs-files", &[]))
                .arg(
                    Arg::new("folder")
                        .required(true)
                        .value_parser(clap::value_parser!(PathBuf))
                        .help(crate::cli("google-docs-folder-help", &[])),
                )
                .arg(
                    Arg::new("language")
                        .long("language")
                        .help(crate::cli("google-docs-language-help", &[])),
                ),
        )
        .subcommand(
            Command::new("serve")
                .about(help)
                .arg(Arg::new("language").long("language").hide(true)),
        )
}

use google_docs::{Pairing, sidebar};

const BRIDGE: &str = "http://127.0.0.1:37478";
const BRIDGE_SCRIPT: &str = include_str!("gdocs/bridge.js");
/// The picker inside Google's sidebar, in the sidebar's own look.
const FRAME: &str = r#"<!doctype html><meta charset="utf-8"><title>Ibis</title><style>
:root { color-scheme: light; background: #fff; color: #1f1f1f; font: 14px/20px "Google Sans Text", "Google Sans", Roboto, Arial, sans-serif;
  --ibis-accent: #0b57d0; --ibis-on-accent: #fff; --ibis-quiet: #444746; --ibis-line: #c4c7c5; --ibis-raised: #f0f4f9;
  --ibis-chosen: #d3e3fd; --ibis-corner: 8px; --ibis-button-corner: 20px; --ibis-height: 100% }
html, body { height: 100% } body { margin: 0; padding: 2px; box-sizing: border-box; display: flex; flex-direction: column }
main { flex: 1; min-height: 0 } main[hidden] { display: none }
[role=alert]:not(:empty) { margin-block: 8px; padding: 10px 12px; border-radius: 8px; background: #fce8e6 }
</style><main></main><div role="alert"></div><script src="/scene.js"></script>"#;
const INSTALL_SCRIPT: &str = include_str!("gdocs/install.js");

pub(crate) fn run(
    engine: &Engine,
    matches: &ArgMatches,
    args: &ArgMatches,
    defaults: Defaults,
    input: &mut impl BufRead,
    output: &mut (impl Write + Send),
) -> Result<ExitCode, Failure> {
    let (name, action) = args.subcommand().ok_or(EngineError::new(ErrorCode::Usage))?;
    if let Some(tag) = action.get_one::<String>("language") {
        ibis_engine::catalogue::use_language(ibis_core::contract::Language::negotiate([tag.as_str()]));
    }
    let fail = || {
        Failure::new(
            ErrorCode::SourceUnavailable,
            crate::cli("google-docs-start-failed", &[]),
        )
    };
    if name == "files" {
        let folder = action
            .get_one::<PathBuf>("folder")
            .ok_or(EngineError::new(ErrorCode::Usage))?;
        let write = |_| {
            Failure::new(
                ErrorCode::SourceUnavailable,
                crate::cli("google-docs-files-failed", &[]),
            )
        };
        std::fs::create_dir_all(folder).map_err(write)?;
        for (name, text) in addon::files(ibis_engine::catalogue::language()) {
            std::fs::write(folder.join(name), text).map_err(write)?;
            writeln!(output, "{}", folder.join(name).display()).map_err(write)?;
        }
        return Ok(ExitCode::Ok);
    }
    let pairing = Pairing::new(super::settings_file().ok_or_else(fail)?);
    // Nothing listens for a person who does not use Google Docs.
    if !pairing.turned_on() {
        return Ok(ExitCode::Ok);
    }
    // The integration test must never send its pairing request to a
    // different running copy. Let the OS reserve a port for this pipe.
    let isolated = ibis_os::paths::test_profile() && std::env::var_os("IBIS_TEST_DOCS").is_some();
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, if isolated { 0 } else { HTTP_PORT })).map_err(|_| fail())?;
    if isolated {
        let port = listener.local_addr().map_err(|_| fail())?.port();
        writeln!(output, "{port}")
            .and_then(|()| output.flush())
            .map_err(|_| fail())?;
    }
    let libraries = Libraries::new(engine, matches, defaults);
    let output = Mutex::new(output);
    std::thread::scope(|scope| {
        // Keep the engine warm only while a sidebar is using it.
        scope.spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(15));
                if !pairing.turned_on() {
                    std::process::exit(0);
                }
                libraries.release_idle();
            }
        });
        for _ in 0..(8 + picker::MOST) {
            scope.spawn(|| {
                loop {
                    let _ = connection(super::accept(&listener), &pairing, &output, &libraries);
                }
            });
        }
        for line in input.lines().map_while(Result::ok) {
            if let Ok(answer) = serde_json::from_str(&line) {
                pairing.answer(answer);
            }
        }
        // The app holds the pipe open for exactly its own lifetime. Turned on
        // and never connected, Google Docs is off again after it.
        pairing.leave();
        std::process::exit(0)
    })
}

/// The sidebar forgets a key answered with 401, so a settings file that
/// cannot be read now is never one.
fn unreadable<E>(_: E) -> Refusal {
    refuse("503 Service Unavailable", "unavailable")
}

fn denied() -> Refusal {
    refuse(FORBIDDEN, "pairing")
}

/// What the person has to allow in Ibis's own notice first: the answer says
/// what the library holds. Any other formatting uses only what the document
/// already carries. The answer is made first, so the notice names the works in
/// it, and it goes out only after a yes.
fn fields(
    request: &FieldsRequest,
    pairing: &Pairing,
    show: impl FnOnce(&google_docs::PairingNotice) -> bool,
    answer: impl Fn(&FieldsRequest) -> Result<FieldsResult, Problem>,
) -> Result<FieldsResult, Refusal> {
    let answer = |request: &_| answer(request).map_err(|_| refuse(BAD, "engine-request"));
    if !request.needs_library() {
        return answer(request);
    }
    if !request.current_library || request.fields.iter().any(|field| field.set.is_some()) {
        return Err(refuse(FORBIDDEN, "library-method"));
    }
    let sent = answer(request)?;
    let works = match &sent {
        FieldsResult::Refreshed(refreshed) => refreshed.from_library.clone(),
        FieldsResult::Refused(_) => {
            // The document alone can be the reason. Then it says nothing of the library.
            let alone = FieldsRequest {
                current_library: false,
                ..request.clone()
            };
            if answer(&alone)? == sent {
                return Ok(sent);
            }
            Vec::new()
        }
    };
    pairing.update(&works, show).map_err(|error| match error {
        google_docs::ConsentError::Pending => refuse("409 Conflict", "pending"),
        _ => refuse("409 Conflict", "refused"),
    })?;
    Ok(sent)
}

/// The next step of a change. The engine asks the library only through
/// [`fields`], so a script gets nothing here that it can't get there.
fn edit(
    call: &Value,
    pairing: &Pairing,
    show: impl Fn(&google_docs::PairingNotice) -> bool,
    libraries: &Libraries<'_>,
) -> Result<Value, Refusal> {
    let message: document::Message =
        serde_json::from_value(call["params"].clone()).map_err(|_| refuse(BAD, "engine-request"))?;
    if matches!(&message, document::Message::Review(_)) {
        return Err(refuse(FORBIDDEN, "rpc-method"));
    }
    if let document::Message::Start(start) = &message {
        use document::Command::*;
        if start.app != ibis_engine::FieldsApp::GoogleDocs {
            return Err(refuse(FORBIDDEN, "rpc-method"));
        }
        // Decide before even asking the script to project an insertion.
        // Refresh from the library still requires a fresh yes in fields().
        let allowed = match &start.command {
            None
            | Some(Refresh | RefreshFromLibrary | InsertResolved(_) | Bibliography | Transfer { .. } | Undo | Unlink) => {
                true
            }
            Some(Revise(_, set)) => !set.needs_library(),
            Some(Correct(change)) => !change.cites.iter().any(|cite| cite.needs_library()),
            Some(Insert(_) | Link(_) | UndoOffered(_)) => false,
        };
        if !allowed {
            return Err(refuse(FORBIDDEN, "library-method"));
        }
    }
    let mut refused = None;
    let answer = libraries.exchanges.turn(message, &mut |request, options| {
        fields(request, pairing, &show, |request| {
            libraries.fields(request, options, &mut |_, _| ())
        })
        .map_err(|why| {
            refused = Some(why);
            Problem::Engine
        })
    });
    if let Some(why) = refused {
        return Err(why);
    }
    let answer = answer.ok_or_else(|| refuse(BAD, "engine-request"))?;
    serde_json::to_value(answer).map_err(|_| refuse(BAD, "reply"))
}

enum Reply {
    Data(Value),
    Page(&'static str, String),
    Picker(String),
    Changes(picker::Changes, String, Vec<u8>),
}

/// The sidebar that asks: by its own address, or as our bridge names it.
fn asking<'a>(request: &httparse::Request<'_, 'a>) -> Option<&'a str> {
    let origin = std::str::from_utf8(only(request, "origin")?).ok()?;
    let from = if origin == BRIDGE {
        std::str::from_utf8(only(request, "x-ibis-sidebar")?).ok()?
    } else {
        origin
    };
    sidebar(from).then_some(from)
}

fn page(body: &str) -> String {
    let language = ibis_engine::catalogue::language();
    format!(
        "<!doctype html><html lang=\"{}\" dir=\"auto\"><meta charset=\"utf-8\"><title>Ibis</title>\
        <style>:root {{ color-scheme: light dark; font: 100%/1.5 system-ui, sans-serif }}\
        body {{ max-width: 40rem; margin: 2rem auto; padding: 0 1rem }} li {{ margin-block: 1rem }}\
        button {{ font: inherit; padding: .4rem .8rem }}</style>{body}",
        language.tag(),
    )
}

fn word(id: &str) -> String {
    ibis_engine::catalogue::say(ibis_engine::catalogue::language(), id, &[])
        .replace('&', "&amp;")
        .replace('<', "&lt;")
}

fn bridge() -> String {
    page(&format!(
        "<p>{}</p><p id=\"alone\" hidden>{}</p><main hidden></main><div role=\"alert\"></div><script src=\"/scene.js\"></script><script src=\"/bridge.js\"></script>",
        word("google-docs-bridge-open"),
        word("google-docs-bridge-alone"),
    ))
}

/// How a document gets the sidebar: three files to paste into its script.
fn install() -> String {
    let step = |id: &str, file: Option<&str>| {
        let copy = file.map_or(String::new(), |file| {
            format!(
                r#"<div class="file"><button data-file="/files/{file}">{}</button>
                   <span role="status" hidden>{}</span>
                   <span role="alert" hidden>{} <a download="{file}" href="/files/{file}">{}</a></span></div>"#,
                ibis_engine::catalogue::say(
                    ibis_engine::catalogue::language(),
                    "google-docs-install-copy",
                    &[("file", file)]
                ),
                word("google-docs-install-copied"),
                word("google-docs-copy-failed"),
                word("google-docs-download-file"),
            )
        });
        format!("<li>{}{copy}</li>", word(id))
    };
    page(&format!(
        r#"<meta name="viewport" content="width=device-width,initial-scale=1"><style>{}</style>
        <header><span aria-hidden="true">{}</span><h1>{}</h1></header>
        <p>{}</p><aside>{}</aside><ol>{}{}{}{}{}{}</ol><footer>{}</footer><script src="/install.js"></script>"#,
        include_str!("gdocs/install.css"),
        addon::MARK,
        word("google-docs-install"),
        word("google-docs-install-line"),
        word("google-docs-install-shared"),
        step("google-docs-install-open", None),
        step("google-docs-install-code", Some("Code.gs")),
        step("google-docs-install-sidebar", Some("sidebar.html")),
        step("google-docs-install-manifest", Some("appsscript.json")),
        step("google-docs-install-allow", None),
        step("google-docs-install-connect", None),
        word("google-docs-install-again"),
    ))
}

/// Pages of our own, which any browser on this computer may read. None holds
/// anything of the person's.
fn own_page(path: &str) -> Option<(&'static str, String)> {
    const HTML: &str = "text/html; charset=utf-8";
    const SCRIPT: &str = "text/javascript; charset=utf-8";
    Some(match path {
        "/scene.js" => (SCRIPT, addon::scene(ibis_engine::catalogue::language())),
        "/bridge" => (HTML, bridge()),
        "/install" => (HTML, install()),
        "/bridge.js" => (SCRIPT, BRIDGE_SCRIPT.to_owned()),
        "/install.js" => (SCRIPT, INSTALL_SCRIPT.to_owned()),
        _ => {
            let name = path.strip_prefix("/files/")?;
            let (_, text) = addon::files(ibis_engine::catalogue::language())
                .into_iter()
                .find(|(file, _)| *file == name)?;
            ("text/plain; charset=utf-8", text)
        }
    })
}

fn handle(
    port: u16,
    reader: &mut impl BufRead,
    asked: &mut Option<String>,
    pairing: &Pairing,
    output: &Mutex<impl Write>,
    libraries: &Libraries<'_>,
) -> Result<Reply, Refusal> {
    let head = read_head(reader)?.ok_or_else(|| refuse(BAD, "headers"))?;
    let mut slots = [httparse::EMPTY_HEADER; 64];
    let mut request = httparse::Request::new(&mut slots);
    if !request.parse(&head).is_ok_and(|result| result.is_complete()) {
        return Err(refuse(BAD, "headers"));
    }
    if only(&request, "host") != Some(format!("127.0.0.1:{port}").as_bytes()) {
        return Err(refuse(FORBIDDEN, "host"));
    }
    if request.method == Some("GET") && request.path == Some("/scene") {
        return Ok(Reply::Picker(FRAME.to_owned()));
    }
    if request.method == Some("GET") {
        let (kind, text) = request
            .path
            .and_then(own_page)
            .ok_or_else(|| refuse("404 Not Found", "path"))?;
        return Ok(Reply::Page(kind, text));
    }
    let origin = asking(&request).ok_or_else(|| refuse(FORBIDDEN, "origin"))?;
    // Only our frame can ask for a drawing. Neither CORS nor the bridge
    // exposes this endpoint to the document's editable Apps Script.
    if request.path == Some("/scene") {
        if request.method != Some("POST") || only(&request, "origin") != Some(BRIDGE.as_bytes()) {
            return Err(refuse(FORBIDDEN, "origin"));
        }
        let grant = only(&request, "authorization").ok_or_else(denied)?;
        let call = json_body(reader, &request, protocol::MAX_REQUEST_BYTES)?;
        if !pairing.accepts(origin, Some(grant)).map_err(unreadable)? {
            return Err(refuse("401 Unauthorized", "token"));
        }
        let params = &call["params"];
        return match call["method"].as_str() {
            Some("changes") => Ok(Reply::Changes(
                libraries.shells.follow(params)?,
                origin.to_owned(),
                grant.to_vec(),
            )),
            Some("picker") if params["frame"]["params"]["app"].is_null() => {
                pane_call(libraries, &call).map(Reply::Data)
            }
            _ => Err(refuse(FORBIDDEN, "rpc-method")),
        };
    }
    *asked = Some(origin.to_owned());
    let show = |notice: &google_docs::PairingNotice| {
        output
            .lock()
            .is_ok_and(|mut pipe| writeln!(pipe, "{}", json!(notice)).and_then(|()| pipe.flush()).is_ok())
    };
    match (request.method, request.path) {
        (Some("OPTIONS"), Some("/pair" | "/hello" | "/rpc"))
            if only(&request, "access-control-request-method") == Some(b"POST") =>
        {
            Ok(Reply::Data(Value::Null))
        }
        (Some("POST"), Some("/pair")) => {
            let body = json_body(reader, &request, protocol::MAX_REQUEST_BYTES)?;
            let code = body["code"].as_str().ok_or_else(denied)?;
            let token =
                pairing
                    .pair(origin, code, show, || libraries.shells.revoke())
                    .map_err(|error| match error {
                        google_docs::ConsentError::Pending => refuse("409 Conflict", "pending"),
                        google_docs::ConsentError::Denied => denied(),
                        google_docs::ConsentError::Unsaved => unreadable(()),
                    })?;
            Ok(Reply::Data(json!({ "token": token })))
        }
        // The sidebar asks first whether this is the Ibis it connected to.
        (Some("POST"), Some("/hello")) => {
            let body = json_body(reader, &request, protocol::MAX_REQUEST_BYTES)?;
            let greeting = pairing
                .greet(origin, body["nonce"].as_str().unwrap_or_default())
                .map_err(unreadable)?
                .ok_or_else(|| refuse("401 Unauthorized", "token"))?;
            Ok(Reply::Data(json!(greeting)))
        }
        (Some("POST"), Some("/rpc")) => {
            let authorization = only(&request, "authorization");
            if !pairing.accepts(origin, authorization).map_err(unreadable)? {
                return Err(refuse("401 Unauthorized", "token"));
            }
            let call = json_body(reader, &request, super::MAX_DOCUMENT_BYTES)?;
            // Reading the body can outlive a grant. Recheck before dispatch.
            if !pairing.accepts(origin, authorization).map_err(unreadable)? {
                return Err(refuse("401 Unauthorized", "token"));
            }
            // The document's script asks, and everyone who can edit the document can
            // change that script. So nothing here searches or reads the library.
            match call["method"].as_str() {
                Some("disconnect") => {
                    // A newer grant may have replaced this one while the body arrived.
                    if !pairing
                        .disconnect(origin, authorization, || libraries.shells.revoke())
                        .map_err(unreadable)?
                    {
                        return Err(refuse("401 Unauthorized", "token"));
                    }
                    return Ok(Reply::Data(Value::Null));
                }
                Some("field-review" | "styles" | "placement") => {}
                Some("fields") if call["params"]["app"] == "google-docs" => {
                    let request =
                        serde_json::from_value(call["params"].clone()).map_err(|_| refuse(BAD, "engine-request"))?;
                    let answer = fields(&request, pairing, show, |request| {
                        libraries.fields(request, None, &mut |_, _| ())
                    })?;
                    return Ok(Reply::Data(json!(answer)));
                }
                Some("edit") => return edit(&call, pairing, show, libraries).map(Reply::Data),
                _ => return Err(refuse(FORBIDDEN, "rpc-method")),
            }
            pane_call(libraries, &call).map(Reply::Data)
        }
        _ => Err(refuse("405 Method Not Allowed", "method")),
    }
}

fn connection(
    stream: TcpStream,
    pairing: &Pairing,
    output: &Mutex<impl Write>,
    libraries: &Libraries<'_>,
) -> io::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let port = stream.local_addr()?.port();
    let mut socket = io::BufReader::new(Socket {
        stream,
        deadline: Instant::now() + Duration::from_secs(5),
    });
    let mut asked = None;
    let reply = handle(port, &mut socket, &mut asked, pairing, output, libraries);
    // The browser reads an answer only where it names the page that asked.
    let cors = asked.as_ref().map_or(String::new(), |origin| {
        format!("Access-Control-Allow-Origin: {origin}\r\nVary: Origin\r\n")
    });
    let ancestors = if matches!(reply, Ok(Reply::Picker(_))) {
        "https://docs.google.com https://script.google.com https://*.googleusercontent.com"
    } else {
        "'none'"
    };
    let (status, kind, bytes) = match reply {
        Ok(Reply::Picker(text)) => ("200 OK", "text/html; charset=utf-8", text.into_bytes()),
        Ok(Reply::Changes(changes, origin, grant)) => {
            return picker::stream(
                socket.get_mut(),
                changes,
                "Cross-Origin-Resource-Policy: same-origin\r\n",
                || pairing.accepts(&origin, Some(&grant)).unwrap_or(false),
            );
        }
        Ok(Reply::Page(kind, text)) => ("200 OK", kind, text.into_bytes()),
        Ok(Reply::Data(data)) => (
            "200 OK",
            "application/json",
            serde_json::to_vec(&json!({"ok":true, "data":data}))?,
        ),
        Err(error) => (
            error.status,
            "application/json",
            serde_json::to_vec(&json!({"ok":false,"error":error.kind}))?,
        ),
    };
    let writer = socket.get_mut();
    write!(
        writer,
        "HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\n\
        Content-Type: {kind}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\n\
        Content-Security-Policy: default-src 'none'; script-src 'self'; connect-src 'self'; style-src 'unsafe-inline'; frame-ancestors {ancestors}; base-uri 'none'\r\n\
        {cors}Access-Control-Allow-Methods: POST\r\nAccess-Control-Allow-Headers: Content-Type, Authorization\r\n\r\n",
        bytes.len()
    )?;
    writer.write_all(&bytes)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const ORIGIN: &str = "https://invented-script.googleusercontent.com";

    /// A pairing with its own empty settings file.
    fn fresh() -> (tempfile::TempDir, Pairing) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.json");
        std::fs::write(&path, r#"{"schema_version":2,"google_docs":{}}"#).unwrap();
        let pairing = Pairing::new(path);
        assert!(pairing.turned_on());
        (folder, pairing)
    }

    fn request(path: &str, extra: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:37478\r\nOrigin: {ORIGIN}\r\n\
            Content-Type: application/json\r\n{extra}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    fn send_request(raw: &str, pairing: &Pairing, output: &Mutex<Vec<u8>>) -> Result<Value, &'static str> {
        let engine = Engine::new().unwrap().without_file_watches();
        handle(
            HTTP_PORT,
            &mut raw.as_bytes(),
            &mut None,
            pairing,
            output,
            &Libraries::local(&engine),
        )
        .map(|reply| match reply {
            Reply::Data(data) => data,
            Reply::Page(kind, _) => json!(kind),
            Reply::Picker(_) | Reply::Changes(..) => panic!("unexpected frame"),
        })
        .map_err(|e| e.kind)
    }

    #[test]
    fn exact_host_origin_and_preflight() {
        let raw = format!(
            "OPTIONS /rpc HTTP/1.1\r\nHost: 127.0.0.1:37478\r\nOrigin: {ORIGIN}\r\nAccess-Control-Request-Method: POST\r\n\r\n"
        );
        let send = |s: &str| send_request(s, &fresh().1, &Mutex::default());
        assert_eq!(send(&raw), Ok(Value::Null));
        assert_eq!(send(&raw.replace("127.0.0.1", "localhost")), Err("host"));
        for other in [
            "null",
            "https://other.googleusercontent.com",
            "https://ibiscite.org",
            "",
        ] {
            assert_eq!(send(&raw.replace(ORIGIN, other)), Err("origin"));
        }
        // Our own window repeats a sidebar's request, and says whose it is.
        assert_eq!(send(&raw.replace(ORIGIN, BRIDGE)), Err("origin"));
        for (from, answer) in [
            (ORIGIN, Ok(Value::Null)),
            (BRIDGE, Err("origin")),
            ("https://ibiscite.org", Err("origin")),
        ] {
            assert_eq!(
                send(&raw.replace(ORIGIN, &format!("{BRIDGE}\r\nX-Ibis-Sidebar: {from}"))),
                answer
            );
        }
        assert_eq!(
            send(&raw.replace(ORIGIN, &format!("https://ibiscite.org\r\nX-Ibis-Sidebar: {ORIGIN}"))),
            Err("origin")
        );
        let page = "GET /bridge HTTP/1.1\r\nHost: 127.0.0.1:37478\r\n\r\n";
        assert_eq!(send(page), Ok(json!("text/html; charset=utf-8")));
        for (path, answer) in [
            ("/install", Ok(json!("text/html; charset=utf-8"))),
            ("/files/Code.gs", Ok(json!("text/plain; charset=utf-8"))),
            ("/files/../settings.json", Err("path")),
            ("/rpc", Err("path")),
        ] {
            assert_eq!(send(&page.replace("/bridge", path)), answer, "{path}");
        }
        assert_eq!(send(&page.replace("127.0.0.1", "ibis.example")), Err("host"));
        assert_eq!(
            send(&raw.replace(ORIGIN, &format!("{ORIGIN}\r\nOrigin: {ORIGIN}"))),
            Err("origin")
        );
    }

    /// The header of a sidebar with this key, once Ibis has greeted it.
    fn pass(pairing: &Pairing, paired: &Value) -> String {
        let pass = pairing.pass_for(ORIGIN, paired["token"].as_str().unwrap());
        format!("Authorization: {pass}\r\n")
    }

    fn answer(pairing: &Pairing, allow: bool) -> Result<Value, &'static str> {
        let output = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| send_request(&request("/pair", "", r#"{"code":"4821"}"#), pairing, &output));
            let until = Instant::now() + Duration::from_secs(5);
            let notice: Value = loop {
                if let Ok(notice) = serde_json::from_slice(&output.lock().unwrap()) {
                    break notice;
                }
                assert!(Instant::now() < until);
                std::thread::sleep(Duration::from_millis(2));
            };
            assert!(notice["detail"].as_str().unwrap().contains("4821"));
            assert!(notice["title"].is_string());
            assert!(notice.get("token").is_none());
            pairing.answer(google_docs::Answer {
                id: "unrelated".into(),
                allow: true,
            });
            pairing.answer(google_docs::Answer {
                id: notice["id"].as_str().unwrap().into(),
                allow,
            });
            worker.join().unwrap()
        })
    }

    #[test]
    fn only_native_consent_issues_a_token_and_pairing_again_replaces_it() {
        let (_folder, pairing) = fresh();
        assert_eq!(answer(&pairing, false), Err("pairing"));
        let send = |token: &str| {
            let call = json!({"method":"fields","params":{"app":"google-docs","style":"apa","fields":[]}});
            send_request(&request("/rpc", token, &call.to_string()), &pairing, &Mutex::default())
        };
        assert_eq!(send(""), Err("token"));
        assert_eq!(send("Authorization: Bearer invented\r\n"), Err("token"));
        let token = answer(&pairing, true).unwrap();
        let header = pass(&pairing, &token);
        assert_eq!(send(&header).unwrap()["outcome"], "refreshed");
        let styles = send_request(
            &request("/rpc", &header, r#"{"method":"styles","params":{"limit":100}}"#),
            &pairing,
            &Mutex::default(),
        )
        .unwrap();
        let offered = styles["styles"].as_array().unwrap();
        assert!(offered.iter().any(|style| style["id"] == "chicago-author-date"));
        assert!(offered.iter().any(|style| style["format"] == "note"));
        assert_eq!(send(&header.repeat(2)), Err("token"));
        assert_eq!(answer(&pairing, false), Err("pairing"));
        assert!(send(&header).is_ok());
        let rotated = answer(&pairing, true).unwrap();
        assert_ne!(rotated, token);
        assert_eq!(send(&header), Err("token"));
        let disconnect = |bearer: &str| {
            send_request(
                &request("/rpc", bearer, r#"{"method":"disconnect"}"#),
                &pairing,
                &Mutex::default(),
            )
        };
        assert_eq!(disconnect(&header), Err("token"));
        let current = pass(&pairing, &rotated);
        assert_eq!(disconnect(&current), Ok(Value::Null));
        assert_eq!(send(&current), Err("token"));
    }

    #[test]
    fn size_and_framing_are_checked_before_allocating() {
        let raw = request("/pair", "", "{}");
        let send = |s: &str| send_request(s, &fresh().1, &Mutex::default());
        let too_big = format!("Length: {}", super::super::MAX_DOCUMENT_BYTES + 1);
        assert_eq!(send(&raw.replace("Length: 2", &too_big)), Err("size"));
        assert_eq!(
            send(&request("/pair", "Transfer-Encoding: chunked\r\n", "{}")),
            Err("framing")
        );
        assert_eq!(send(&request("/pair", "Content-Length: 2\r\n", "{}")), Err("framing"));
    }

    #[test]
    fn the_script_can_neither_search_nor_read_the_library() {
        let (_folder, pairing) = fresh();
        let token = answer(&pairing, true).unwrap();
        let header = pass(&pairing, &token);
        let send = |call: Value| {
            send_request(
                &request("/rpc", &header, &call.to_string()),
                &pairing,
                &Mutex::default(),
            )
        };
        for footnote in [false, true] {
            let steps = send(json!({"method":"placement", "params":{
                "at":{"selection":"caret","paragraph":{"text":"A"},"preceding":"A","outline":[]},
                "insert":{"kind":"citation","code":"invented","footnote":footnote}
            }}))
            .unwrap();
            assert_eq!(
                steps["steps"][0]["step"],
                if footnote { "insert-field" } else { "insert-text" }
            );
        }
        for method in [
            "picker",
            "pick",
            "changes",
            "search",
            "read",
            "lookup",
            "desktop-citation",
            "settings/change",
            "system/maintenance",
            "call",
            "project/append",
            "unknown",
        ] {
            assert_eq!(send(json!({"method":method,"params":{}})), Err("rpc-method"));
        }
        let cite = json!({"item":{"by":"key","value":"invented"}});
        let field = json!({"id":"1","code":"invented","text":"(Vale, 2024)"});
        let start = |app: &str, command: Value| json!({"method":"edit","params":{"start":{"app":app,"look":{"style":"apa"},"command":command}}});
        let edit = |command| send(start("google-docs", command));
        assert_eq!(send(start("word", json!("refresh"))), Err("rpc-method"));
        assert_eq!(edit(json!({"insert":[cite]})), Err("library-method"));
        let correction = json!({"cites":[{"cite":cite}]});
        for set in [json!({"citation":[cite]}), json!({"correct":correction})] {
            let call = json!({"method":"fields","params":{"app":"google-docs","style":"apa",
                "fields":[{"id":"1","set":set}]}});
            assert_eq!(send(call), Err("library-method"));
            assert_eq!(edit(json!({"revise":[field,set]})), Err("library-method"));
        }
        assert_eq!(
            edit(
                json!({"correct":{"asked":{"id":"1","document":"tab","code":"invented","text":"(Vale, 2024)"},
            "cites":correction["cites"],"unsorted":false}})
            ),
            Err("library-method")
        );
        assert_eq!(edit(json!("refresh-from-library")).unwrap()["step"]["do"], "read");
    }

    #[test]
    fn current_details_need_a_yes_in_ibis_each_time() {
        let (_folder, pairing) = fresh();
        let request = |call| serde_json::from_value::<FieldsRequest>(call).unwrap();
        let result = |answer| serde_json::from_value::<FieldsResult>(answer).unwrap();
        let call = request(json!({"app":"google-docs","style":"apa","current_library":true,"fields":[{"id":"1"}]}));
        let answer = json!({"outcome":"refreshed","prefs":"","notes":false,"bibliography_heading":"",
            "edits":[],"kept":[],"from_library":["Tides 1","Tides 2","Tides 3","Tides 4","Tides 5","Tides 6","Tides 7"]});
        for allow in [false, true, false] {
            let asked = |notice: &google_docs::PairingNotice| {
                assert!(notice.detail.contains("7 works"), "{}", notice.detail);
                assert!(notice.detail.contains("\nTides 5\n") && !notice.detail.contains("Tides 6"));
                assert!(notice.detail.ends_with("2 more"), "{}", notice.detail);
                pairing.answer(google_docs::Answer {
                    id: notice.id.clone(),
                    allow,
                });
                true
            };
            let sent = fields(&call, &pairing, asked, |_| Ok(result(answer.clone())));
            assert_eq!(sent.ok(), allow.then(|| result(answer.clone())));
        }
        let plain = request(json!({"app":"google-docs","style":"apa","fields":[{"id":"1"}]}));
        assert!(fields(&plain, &pairing, |_| panic!("asked"), |_| Ok(result(answer.clone()))).is_ok());
        // Neither an answer without works nor a refusal the library caused
        // tells the script anything before a yes.
        let mut none = answer.clone();
        none.as_object_mut().unwrap().remove("from_library");
        let none = result(none);
        let refused = |field: &str| result(json!({"outcome":"refused","reason":"unreadable-field","detail":field}));
        let no = |notice: &google_docs::PairingNotice| {
            pairing.answer(google_docs::Answer {
                id: notice.id.clone(),
                allow: false,
            });
            true
        };
        assert!(fields(&call, &pairing, no, |_| Ok(none.clone())).is_err());
        let differs = |call: &FieldsRequest| {
            Ok(if call.current_library {
                refused("1")
            } else {
                none.clone()
            })
        };
        assert!(fields(&call, &pairing, no, differs).is_err());
        assert!(fields(&call, &pairing, |_| panic!("asked"), |_| Ok(refused("1"))).is_ok());
    }
}

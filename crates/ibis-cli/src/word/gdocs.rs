//! The Docs sidebar runs in Chrome. Only the app's private stdin can
//! approve a pairing. The browser gets neither the notice id nor a vote.
use super::*;
use ibis_core::contract::picker::DeliveryAck;
use ibis_engine::{ShellMethod, google_docs};
use std::sync::mpsc;

const HTTP_PORT: u16 = 37478;

pub(crate) fn command(libraries: [&Arg; 4]) -> Command {
    let help = crate::cli("google-docs-service", &[]);
    Command::new("gdocs")
        .about(help.clone())
        .subcommand_required(true)
        .subcommand(
            Command::new("words").hide(true).arg(
                Arg::new("language")
                    .long("language")
                    .help(crate::cli("google-docs-language-help", &[])),
            ),
        )
        .subcommand(
            Command::new("serve")
                .about(help)
                .args(libraries.map(Arg::clone))
                .arg(
                    Arg::new("origin")
                        .long("origin")
                        .value_name("HTTPS_ORIGIN")
                        .help(crate::cli("google-docs-origin-help", &[])),
                )
                .arg(Arg::new("language").long("language").hide(true)),
        )
}

// A deployment pins exactly one origin. This checks configuration only.
// Never match a request by suffix or reflect a supplied origin.
fn deployment(value: &str) -> bool {
    value == "https://ibiscite.org"
        || value
            .strip_prefix("https://")
            .and_then(|s| s.strip_suffix(".googleusercontent.com"))
            .is_some_and(|host| {
                !host.is_empty()
                    && host.len() <= 63
                    && host
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
}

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
    if name == "words" {
        let pane = ibis_engine::picker::google_docs_words(ibis_engine::catalogue::language());
        serde_json::to_writer(output, &pane).map_err(|_| fail())?;
        return Ok(ExitCode::Ok);
    }
    let origin = action
        .get_one::<String>("origin")
        .cloned()
        .or_else(|| std::env::var("IBIS_GOOGLE_DOCS_ORIGIN").ok())
        .filter(|s| deployment(s))
        .ok_or_else(fail)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, HTTP_PORT)).map_err(|_| fail())?;
    let libraries = Libraries::new(engine, matches, defaults);
    let pairing = Pairing::default();
    let output = Mutex::new(output);
    std::thread::scope(|scope| {
        // Keep the engine warm only while a sidebar is using it.
        scope.spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(15));
                libraries.release_idle();
            }
        });
        for _ in 0..(4 + picker::MOST) {
            scope.spawn(|| {
                while let Ok((stream, _)) = listener.accept() {
                    let _ = connection(stream, &origin, &pairing, &output, &libraries);
                }
            });
        }
        for line in input.lines().map_while(Result::ok) {
            if let Ok(answer) = serde_json::from_str::<Value>(&line) {
                pairing.answer(&answer);
            }
        }
        // The app holds the pipe open for exactly its own lifetime.
        std::process::exit(0)
    })
}

#[derive(Default)]
struct Pairing {
    pending: Mutex<Option<(String, mpsc::Sender<bool>)>>,
    token: Mutex<Option<String>>,
}

fn denied() -> Refusal {
    refuse(FORBIDDEN, "pairing")
}

impl Pairing {
    fn answer(&self, answer: &Value) {
        if let Ok(pending) = self.pending.lock()
            && let Some((id, reply)) = pending.as_ref()
            && answer["id"].as_str() == Some(id)
        {
            let _ = reply.send(answer["allow"] == true);
        }
    }

    fn pair(&self, origin: &str, output: &Mutex<impl Write>) -> Result<Value, Refusal> {
        let notice = google_docs::pairing_notice(origin).ok_or_else(denied)?;
        let (tx, rx) = mpsc::channel();
        {
            let mut pending = self.pending.lock().map_err(|_| denied())?;
            if pending.is_some() {
                return Err(refuse("409 Conflict", "pending"));
            }
            *pending = Some((notice.id.clone(), tx));
        }
        let sent = output
            .lock()
            .is_ok_and(|mut pipe| writeln!(pipe, "{}", json!(notice)).and_then(|()| pipe.flush()).is_ok());
        let allowed = sent && rx.recv_timeout(Duration::from_secs(60)) == Ok(true);
        let mut pending = self.pending.lock().map_err(|_| denied())?;
        *pending = None;
        if !allowed {
            return Err(denied());
        }
        let token = google_docs::random_key().ok_or_else(denied)?;
        *self.token.lock().map_err(|_| denied())? = Some(token.clone());
        Ok(json!({ "token": token }))
    }

    fn accepts(&self, header: Option<&[u8]>) -> bool {
        self.token.lock().is_ok_and(|saved| {
            saved
                .as_ref()
                .is_some_and(|token| header == Some(format!("Bearer {token}").as_bytes()))
        })
    }
}

// A picker is itself a protocol. Only let this sidebar open the app's
// library and use its citation controls. No file, editor, or project target.
fn picker_turn(params: &Value) -> bool {
    if params.as_object().is_none_or(|p| {
        p.keys()
            .any(|k| !matches!(k.as_str(), "session" | "frame" | "acknowledge"))
    }) {
        return false;
    }
    let frame = match (params.get("frame"), params.get("acknowledge")) {
        (None, Some(ack)) => return *ack == json!(DeliveryAck::Held),
        (Some(frame), None) => frame,
        _ => return false,
    };
    let p = &frame["params"];
    match frame["method"].as_str().and_then(ShellMethod::parse) {
        Some(ShellMethod::Open) => {
            p["presentation"] == json!({"word_pane":true})
                && [
                    "file",
                    "editor",
                    "app",
                    "app_run",
                    "site",
                    "identity",
                    "history_document",
                ]
                .iter()
                .all(|k| p[*k].is_null())
                && p["resume"] != true
        }
        Some(ShellMethod::Deliver) => p["intent"]["action"] == "return",
        Some(ShellMethod::DeliveryReceipt) => {
            p["attempted_paste"] == false
                && p["target_label"].is_null()
                && p["word_refused"] != true
                && p["word_automation_denied"] != true
                && serde_json::from_value(p["effect"].clone())
                    .is_ok_and(|effect| ibis_engine::picker::connection::held_effect(true, effect))
        }
        Some(ShellMethod::Act) => match p["intent"].as_str() {
            Some("enter") => p["run_action"] == false,
            Some(
                "type" | "add" | "toggle-highlighted" | "move" | "highlight" | "clear-search" | "start-over"
                | "preview" | "use-format" | "details" | "remove",
            ) => true,
            _ => false,
        },
        _ => false,
    }
}

fn handle(
    reader: &mut impl BufRead,
    origin: &str,
    pairing: &Pairing,
    output: &Mutex<impl Write>,
    libraries: &Libraries<'_>,
    changes: &mut Option<(picker::Changes, Vec<u8>)>,
) -> Result<Value, Refusal> {
    let head = read_head(reader)?.ok_or_else(|| refuse(BAD, "headers"))?;
    let mut slots = [httparse::EMPTY_HEADER; 64];
    let mut request = httparse::Request::new(&mut slots);
    if !request.parse(&head).is_ok_and(|result| result.is_complete()) {
        return Err(refuse(BAD, "headers"));
    }
    if only(&request, "host") != Some(format!("127.0.0.1:{HTTP_PORT}").as_bytes()) {
        return Err(refuse(FORBIDDEN, "host"));
    }
    if only(&request, "origin") != Some(origin.as_bytes()) {
        return Err(refuse(FORBIDDEN, "origin"));
    }
    match (request.method, request.path) {
        (Some("GET"), Some("/ping")) => Ok(json!("pong")),
        (Some("OPTIONS"), Some("/pair" | "/rpc"))
            if only(&request, "access-control-request-method") == Some(b"POST") =>
        {
            Ok(Value::Null)
        }
        (Some("POST"), Some("/pair")) => {
            if json_body(reader, &request)? != json!({}) {
                return Err(denied());
            }
            let paired = pairing.pair(origin, output)?;
            libraries.shells.revoke();
            Ok(paired)
        }
        (Some("POST"), Some("/rpc")) => {
            if !pairing.accepts(only(&request, "authorization")) {
                return Err(refuse("401 Unauthorized", "token"));
            }
            let call = json_body(reader, &request)?;
            // Of the Word pane's methods the sidebar needs only styles and
            // its own fields. Pairing does not grant PDF or lookup access.
            match call["method"].as_str() {
                Some("changes") => {
                    let bearer = only(&request, "authorization").ok_or_else(denied)?;
                    *changes = Some((libraries.shells.follow(&call["params"])?, bearer.to_vec()));
                    return Ok(Value::Null);
                }
                Some("picker") if !picker_turn(&call["params"]) => return Err(refuse(FORBIDDEN, "picker-method")),
                Some("styles") => {
                    let mut page = pane_call(libraries, &call)?;
                    let styles = page["styles"].as_array_mut().ok_or_else(denied)?;
                    styles.retain(|style| ibis_engine::FieldsApp::GoogleDocs.can_place(style["format"] == "note"));
                    return Ok(page);
                }
                Some("picker") => {}
                Some("fields") if call["params"]["app"] == "google-docs" => {}
                _ => return Err(refuse(FORBIDDEN, "rpc-method")),
            }
            pane_call(libraries, &call)
        }
        _ => Err(refuse("405 Method Not Allowed", "method")),
    }
}

fn connection(
    stream: TcpStream,
    origin: &str,
    pairing: &Pairing,
    output: &Mutex<impl Write>,
    libraries: &Libraries<'_>,
) -> io::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut socket = io::BufReader::new(Socket {
        stream,
        deadline: Instant::now() + Duration::from_secs(5),
    });
    let mut changes = None;
    let (status, body) = match handle(&mut socket, origin, pairing, output, libraries, &mut changes) {
        Ok(data) => ("200 OK", json!({"ok":true, "data":data})),
        Err(error) => (error.status, json!({"ok":false,"error":error.kind})),
    };
    if let Some((events, bearer)) = changes {
        let cors = format!("Access-Control-Allow-Origin: {origin}\r\nVary: Origin\r\n");
        return picker::stream(socket.get_mut(), events, &cors, || pairing.accepts(Some(&bearer)));
    }
    let bytes = serde_json::to_vec(&body)?;
    let writer = socket.get_mut();
    write!(
        writer,
        "HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\n\
        Content-Type: application/json\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\n\
        Access-Control-Allow-Origin: {origin}\r\nVary: Origin\r\n\
        Access-Control-Allow-Methods: POST, GET\r\nAccess-Control-Allow-Headers: Content-Type, Authorization\r\n\r\n",
        bytes.len()
    )?;
    writer.write_all(&bytes)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const ORIGIN: &str = "https://invented-script.googleusercontent.com";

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
            &mut raw.as_bytes(),
            ORIGIN,
            pairing,
            output,
            &Libraries::local(&engine),
            &mut None,
        )
        .map_err(|e| e.kind)
    }

    #[test]
    fn the_sidebar_has_every_label_in_each_language() {
        let page = include_str!("../../../../plugins/google-docs/sidebar.html");
        let script = include_str!("../../../../plugins/google-docs/sidebar.mjs");
        for language in ibis_core::contract::Language::ALL {
            let pane = ibis_engine::picker::google_docs_words(language);
            for (source, marker) in [(page, "data-word=\""), (script, "words.")] {
                for rest in source.split(marker).skip(1) {
                    let key = rest.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap();
                    assert!(pane.words.contains_key(key), "{language:?}: {key}");
                }
            }
        }
    }

    #[test]
    fn exact_host_origin_and_preflight() {
        assert!(deployment(ORIGIN));
        for invalid in [
            "null",
            "*",
            "https://*.googleusercontent.com",
            "https://ibiscite.org:42",
            "https://ibiscite.org/",
        ] {
            assert!(!deployment(invalid));
        }
        let raw = format!(
            "OPTIONS /rpc HTTP/1.1\r\nHost: 127.0.0.1:37478\r\nOrigin: {ORIGIN}\r\nAccess-Control-Request-Method: POST\r\n\r\n"
        );
        let send = |s: &str| send_request(s, &Pairing::default(), &Mutex::default());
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
        assert_eq!(
            send(&raw.replace(ORIGIN, &format!("{ORIGIN}\r\nOrigin: {ORIGIN}"))),
            Err("origin")
        );
    }

    fn answer(pairing: &Pairing, allow: bool) -> Result<Value, &'static str> {
        let output = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| send_request(&request("/pair", "", "{}"), pairing, &output));
            let until = Instant::now() + Duration::from_secs(5);
            let notice: Value = loop {
                if let Ok(notice) = serde_json::from_slice(&output.lock().unwrap()) {
                    break notice;
                }
                assert!(Instant::now() < until);
                std::thread::sleep(Duration::from_millis(2));
            };
            assert_eq!(notice["origin"], ORIGIN);
            assert!(notice["title"].is_string());
            assert!(notice.get("token").is_none());
            pairing.answer(&json!({"id":"unrelated","allow":true}));
            pairing.answer(&json!({"id":notice["id"],"allow":allow}));
            worker.join().unwrap()
        })
    }

    #[test]
    fn only_native_consent_issues_a_token_and_pairing_again_revokes_it() {
        let pairing = Pairing::default();
        assert_eq!(answer(&pairing, false), Err("pairing"));
        let send = |token: &str| {
            let call = json!({"method":"fields","params":{"app":"google-docs","style":"apa","fields":[]}});
            send_request(&request("/rpc", token, &call.to_string()), &pairing, &Mutex::default())
        };
        assert_eq!(send(""), Err("token"));
        assert_eq!(send("Authorization: Bearer invented\r\n"), Err("token"));
        let token = answer(&pairing, true).unwrap();
        let header = format!("Authorization: Bearer {}\r\n", token["token"].as_str().unwrap());
        assert_eq!(send(&header).unwrap()["outcome"], "refreshed");
        let styles = send_request(
            &request("/rpc", &header, r#"{"method":"styles","params":{"limit":100}}"#),
            &pairing,
            &Mutex::default(),
        )
        .unwrap();
        let offered = styles["styles"].as_array().unwrap();
        assert!(offered.iter().any(|style| style["id"] == "chicago-author-date"));
        assert!(!offered.iter().any(|style| style["format"] == "note"));
        assert_eq!(send(&header.repeat(2)), Err("token"));
        assert_ne!(answer(&pairing, true).unwrap(), token);
        assert_eq!(send(&header), Err("token"));
    }

    #[test]
    fn size_and_framing_are_checked_before_allocating() {
        let raw = request("/pair", "", "{}");
        let send = |s: &str| send_request(s, &Pairing::default(), &Mutex::default());
        let too_big = format!("Length: {}", protocol::MAX_REQUEST_BYTES + 1);
        assert_eq!(send(&raw.replace("Length: 2", &too_big)), Err("size"));
        assert_eq!(
            send(&request("/pair", "Transfer-Encoding: chunked\r\n", "{}")),
            Err("framing")
        );
        assert_eq!(send(&request("/pair", "Content-Length: 2\r\n", "{}")), Err("framing"));
    }

    #[test]
    fn only_read_methods_and_the_citation_picker_are_exposed() {
        let pairing = Pairing::default();
        *pairing.token.lock().unwrap() = Some("invented".into());
        let send = |call: Value| {
            send_request(
                &request("/rpc", "Authorization: Bearer invented\r\n", &call.to_string()),
                &pairing,
                &Mutex::default(),
            )
        };
        for method in [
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
        for frame in [
            json!({"method":"settings/change"}),
            json!({"method":"picker/act","params":{"intent":"confirm-lookup"}}),
            json!({"method":"library/open","params":{"presentation":{"word_pane":true},"file":"invented.bib"}}),
            json!({"method":"library/open","params":{"presentation":{"word_pane":true},"resume":true}}),
            json!({"method":"picker/deliver","params":{"intent":{"action":"copy"}}}),
            json!({"method":"picker/delivery-receipt","params":{"effect":{"outcome":"paste-sent"},"attempted_paste":true}}),
        ] {
            assert_eq!(
                send(json!({"method":"picker","params":{"frame":frame}})),
                Err("picker-method")
            );
        }
        for (effect, allowed) in [
            (json!({"outcome":"write-failed"}), true),
            (json!({"outcome":"unknown","uncertainty":"word-field"}), true),
            (json!({"outcome":"word-inserted"}), true),
            (json!({"outcome":"paste-sent"}), false),
            (json!({"outcome":"copied"}), false),
        ] {
            assert_eq!(
                picker_turn(&json!({"frame":{"method":"picker/delivery-receipt","params":{
                    "effect": effect, "attempted_paste": false
                }}})),
                allowed
            );
        }
        assert!(!picker_turn(&json!({"acknowledge":"written"})));
        assert!(!picker_turn(&json!({"acknowledge":"held","editor":true})));
        assert!(!picker_turn(&json!({"acknowledge":"held","libraryChanged":1})));
        assert!(picker_turn(&json!({"acknowledge":"held"})));
        assert!(!picker_turn(&json!({"libraryChanged":1})));
        assert!(picker_turn(
            &json!({"frame":{"method":"library/open","params":{"presentation":{"word_pane":true}}}})
        ));
        assert!(picker_turn(
            &json!({"frame":{"method":"picker/act","params":{"intent":"type","query":"Lanterns"}}})
        ));
    }
}

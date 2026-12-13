#![allow(clippy::unwrap_used)]

use super::*;
use rustls::{ClientConfig, ClientConnection, RootCertStore, pki_types::CertificateDer};
use std::fmt::Write as _;

#[test]
fn word_pane_serves_the_manifest_icons_and_refusal_marks() {
    let manifest = include_str!("../../../../plugins/word/manifest.xml");
    for host in ["Document", "Presentation", "Workbook"] {
        assert!(manifest.contains(&format!("<Host Name=\"{host}\"/>")));
        assert!(manifest.contains(&format!("<Host xsi:type=\"{host}\">")));
    }
    for size in [16u32, 32, 48, 64, 80] {
        let path = format!("/icon-{size}.png");
        assert!(manifest.contains(&format!("https://localhost:37477{path}\"")));
        let (content_type, bytes) = asset(&path).unwrap();
        assert_eq!(content_type, "image/png");
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(bytes[16..20], size.to_be_bytes());
        assert_eq!(bytes[20..24], size.to_be_bytes());
    }
    for path in ["/ibis-mark.svg", "/ibis-mark-on-dark.svg"] {
        assert_eq!(asset(path).unwrap().0, "image/svg+xml");
    }
    assert!(manifest.contains("<ExtendedOverrides Url=\"https://localhost:37477/shortcuts.json\"/>"));
    let shortcuts = serde_json::from_slice::<serde_json::Value>(asset("/shortcuts.json").unwrap().1).unwrap();
    assert_eq!(shortcuts["shortcuts"][0]["action"], shortcuts["actions"][0]["id"]);
    assert!(asset("/tokens.css").is_none());
    assert!(asset("/favicon.svg").is_none());
}

#[test]
fn only_the_manifest_icons_may_be_shown_and_kept_by_another_origin() {
    let head = |kind: &str| {
        let mut sent = Vec::new();
        send(&mut sent, "200 OK", kind, b"").unwrap();
        String::from_utf8(sent).unwrap()
    };
    let icon = head("image/png");
    assert!(icon.contains("Cross-Origin-Resource-Policy: cross-origin\r\n"));
    assert!(icon.contains("Cache-Control: max-age=86400\r\n"));
    for kind in ["text/html; charset=utf-8", "application/json", "image/svg+xml"] {
        let other = head(kind);
        assert!(
            other.contains("Cross-Origin-Resource-Policy: same-origin\r\n"),
            "{kind}"
        );
        assert!(other.contains("Cache-Control: no-store\r\n"), "{kind}");
    }
}

#[test]
fn word_serves_fluent_modules_and_licences_from_the_pane_origin() {
    let engine = Engine::new().unwrap().without_file_watches();
    let assets = [
        ("web-components.min.js", "text/javascript; charset=utf-8"),
        ("fluent-themes.mjs", "text/javascript; charset=utf-8"),
        ("LICENSE-fluent-web-components.txt", "text/plain; charset=utf-8"),
        ("NOTICE-fluent-web-components.txt", "text/plain; charset=utf-8"),
        ("LICENSE-fluent-tokens.txt", "text/plain; charset=utf-8"),
        ("LICENSE-fluent-system-icons.txt", "text/plain; charset=utf-8"),
    ];
    for (name, expected_type) in assets {
        let request = format!("GET /vendor/{name} HTTP/1.1\r\nHost: localhost:{PORT}\r\n\r\n");
        let (content_type, body) = response(&mut request.as_bytes(), PORT, &Libraries::local(&engine))
            .ok()
            .flatten()
            .unwrap();
        assert_eq!(content_type, expected_type, "{name}");
        assert!(!body.is_empty(), "{name}");
    }
}

#[test]
fn word_https_checks_requests_before_calling_the_engine() {
    let directory = tempfile::tempdir().unwrap();
    let (cert, key) = certificate::generate().unwrap();
    std::fs::write(directory.path().join(CERT), &cert).unwrap();
    std::fs::write(directory.path().join(KEY), key).unwrap();
    let server = tls(directory.path()).unwrap();
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(cert.as_bytes()).unwrap())
        .unwrap();
    let client = Arc::new(
        ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    );
    let engine = Engine::new().unwrap().without_file_watches();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let port = address.port();
    let host = format!("localhost:{port}");
    let origin = format!("https://{host}");
    let good = r#"{"method":"fields","params":{"app":"word","style":"apa","fields":[]}}"#;
    // A method that writes files stays out of the pane's reach.
    let outside = r#"{"method":"pack","params":{"items":[]}}"#;
    let lookup = r#"{"method":"lookup","params":{"identifier":"10.5555/invented"}}"#;
    let setup = [
        (
            "POST",
            "example.test",
            Some(origin.as_str()),
            "application/json",
            good,
            good.len(),
            "403 Forbidden",
            "host",
        ),
        (
            "POST",
            &host,
            Some("https://example.test"),
            "application/json",
            good,
            good.len(),
            "403 Forbidden",
            "origin",
        ),
        (
            "POST",
            &host,
            None,
            "application/json",
            good,
            good.len(),
            "403 Forbidden",
            "origin",
        ),
        (
            "PUT",
            &host,
            Some(&origin),
            "application/json",
            good,
            good.len(),
            "405 Method Not Allowed",
            "method",
        ),
        (
            "POST",
            &host,
            Some(&origin),
            "application/json",
            outside,
            outside.len(),
            "403 Forbidden",
            "rpc-method",
        ),
        (
            "POST",
            &host,
            Some(&origin),
            "application/json",
            lookup,
            lookup.len(),
            "400 Bad Request",
            "online-off",
        ),
        (
            "POST",
            &host,
            Some(&origin),
            "text/plain",
            good,
            good.len(),
            "415 Unsupported Media Type",
            "content-type",
        ),
        (
            "POST",
            &host,
            Some(&origin),
            "application/json",
            "",
            protocol::MAX_REQUEST_BYTES + 1,
            "413 Content Too Large",
            "size",
        ),
        (
            "POST",
            &host,
            Some(&origin),
            "application/json",
            good,
            good.len(),
            "200 OK",
            "refreshed",
        ),
    ];
    let libraries = Libraries::local(&engine);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in &setup {
                let socket = listener.accept().unwrap().0;
                connection(socket, port, &libraries, &server).unwrap();
            }
        });
        for (method, host, origin, content_type, body, length, status, outcome) in &setup {
            let mut request = format!(
                "{method} /rpc HTTP/1.1\r\nHost: {host}\r\nContent-Length: {length}\r\nContent-Type: {content_type}\r\n"
            );
            if let Some(origin) = origin {
                write!(request, "Origin: {origin}\r\n").unwrap();
            }
            write!(request, "\r\n{body}").unwrap();
            let socket = TcpStream::connect(address).unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let tls = ClientConnection::new(Arc::clone(&client), "localhost".try_into().unwrap()).unwrap();
            let mut stream = StreamOwned::new(tls, socket);
            stream.write_all(request.as_bytes()).unwrap();
            stream.flush().unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            assert!(response.starts_with(&format!("HTTP/1.1 {status}\r\n")), "{response}");
            let (_, body) = response.split_once("\r\n\r\n").unwrap();
            let reply = serde_json::from_str::<serde_json::Value>(body).unwrap();
            if *status == "200 OK" {
                assert_eq!(reply["ok"], true);
                assert_eq!(reply["data"]["outcome"], *outcome);
            } else {
                assert_eq!(reply, json!({"ok":false,"error":outcome}));
            }
        }
    });
}

#[test]
fn setup_renews_a_certificate_that_ends_within_a_month() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(CERT);
    for (days, ending) in [(730, false), (40, false), (10, true), (-5, true)] {
        std::fs::write(&path, certificate::generate_for(days).unwrap().0).unwrap();
        assert_eq!(certificate::ending(&path), ending, "{days} days");
    }
    std::fs::write(&path, "not a certificate").unwrap();
    assert!(!certificate::ending(&path));
}

#[test]
fn the_settings_row_names_what_keeps_the_pane_from_working() {
    let ready = Status {
        word: true,
        certificate: true,
        trusted: true,
        add_in: true,
        serving: true,
        ..Status::default()
    };
    assert_eq!(ready.state(), "ready");
    assert_eq!(
        Status {
            serving: false,
            ..ready
        }
        .state(),
        "stopped"
    );
    assert_eq!(
        Status {
            port_busy: true,
            ..ready
        }
        .state(),
        "port-busy"
    );
    assert_eq!(Status { renew: true, ..ready }.state(), "expired");
    assert_eq!(
        Status {
            outdated: true,
            ..ready
        }
        .state(),
        "outdated"
    );
    assert_eq!(
        Status {
            trusted: false,
            ..ready
        }
        .state(),
        "needed"
    );
    assert_eq!(Status::default().state(), "no-word");
}

#[test]
fn status_tells_an_ibis_pane_server_from_another_program_on_its_port() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("word");
    assert!(!ibis_serves(&directory));
    let serving = serve_lock(&directory).unwrap();
    serving.try_lock().unwrap();
    assert!(ibis_serves(&directory));
    drop(serving);
    assert!(!ibis_serves(&directory));
}

#[test]
fn the_pane_is_served_every_word_it_reads() {
    let engine = Engine::new().unwrap().without_file_watches();
    let request = format!("GET /words.mjs?_host_Info=Word HTTP/1.1\r\nHost: localhost:{PORT}\r\n\r\n");
    let (content_type, module) = response(&mut request.as_bytes(), PORT, &Libraries::local(&engine))
        .ok()
        .flatten()
        .unwrap();
    assert_eq!(content_type, "text/javascript; charset=utf-8");
    let module = String::from_utf8(module.into_owned()).unwrap();
    assert!(module.starts_with(&format!(
        "export const server = \"{}\";\nexport const language = \"en-US\";\nexport const direction = \"ltr\";\n",
        server_id()
    )));
    assert!(module.contains("\"citeAgain\":\"Search for \u{2068}{title}\u{2069}\""));
    // The picker's own words for its rows.
    assert!(module.contains("export const picker = {"));
    assert!(module.contains("\"best\":\"Best matches\""));
    // A counted word, with its forms and the language whose rules chose them.
    assert!(module.contains(
        "\"copied\":{\"forms\":{\"one\":\"Copied {count} work as \u{2068}{format}\u{2069}.\",\"other\":\"Copied {count} works as \u{2068}{format}\u{2069}.\"},\"rules\":\"en-US\"}"
    ));
    let pane = ibis_engine::picker::word_pane_words(ibis_core::contract::Language::English);
    let script = include_str!("../../../../plugins/word/taskpane.mjs");
    let page = include_str!("../../../../plugins/word/taskpane.html");
    // Names the script reads as `served.name`, `fill("name"` or `parts("name"`,
    // and the page as `data-word="name"`, `data-label` or `data-tip`.
    let mut read = Vec::new();
    for (text, opening, closing) in [
        (script, "served.", None),
        (script, "fill(\"", Some('"')),
        (script, "parts(\"", Some('"')),
        (page, "data-word=\"", Some('"')),
        (page, "data-label=\"", Some('"')),
        (page, "data-tip=\"", Some('"')),
    ] {
        for (at, _) in text.match_indices(opening) {
            let rest = &text[at + opening.len()..];
            let end = closing.map_or_else(
                || rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len()),
                |close| rest.find(close).unwrap_or(rest.len()),
            );
            read.push(&rest[..end]);
        }
    }
    // `words.name` too, unless the script's own table defines it.
    let table = &script[script.find("const words = {").unwrap()..];
    let table = &table[..table.find("\n};").unwrap()];
    let own: Vec<_> = table
        .lines()
        .filter_map(|line| {
            line.strip_prefix("  ")?
                .split_once(':')
                .map(|(name, _)| name.trim_matches('"'))
        })
        .collect();
    for (at, _) in script.match_indices("words.") {
        // Not the module's own path, `./words.mjs`.
        if script[..at].ends_with('/') {
            continue;
        }
        let rest = &script[at + "words.".len()..];
        let name = &rest[..rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len())];
        if !own.contains(&name) {
            read.push(name);
        }
    }
    let missing: Vec<_> = read
        .into_iter()
        .filter(|name| !pane.words.contains_key(*name))
        .collect();
    assert_eq!(missing, Vec::<&str>::new());
}

#[test]
fn a_pane_from_an_earlier_server_is_told_to_reload() {
    let engine = Engine::new().unwrap().without_file_watches();
    let libraries = Libraries::local(&engine);
    let body = r#"{"method":"fields","params":{"app":"word","style":"apa","fields":[]}}"#;
    let call = |server: &str| {
        let request = format!(
            "POST /rpc HTTP/1.1\r\nHost: localhost:{PORT}\r\nOrigin: https://localhost:{PORT}\r\n\
            Content-Type: application/json\r\nX-Ibis-Server: {server}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        response(&mut request.as_bytes(), PORT, &libraries).map(|_| ())
    };
    assert!(call(server_id()).is_ok());
    assert!(call("1-1").is_err_and(|refused| refused.kind == "restarted" && refused.status == "409 Conflict"));
}

#[test]
fn the_add_in_version_changes_with_its_content() {
    let manifest = include_str!("../../../../plugins/word/manifest.xml");
    let version = |text: &str| {
        text.split_once("<Version>")
            .unwrap()
            .1
            .split_once("</Version>")
            .unwrap()
            .0
            .to_owned()
    };
    let shown = certificate::versioned(manifest);
    let release = version(manifest);
    let release = release.rsplit_once('.').unwrap().0;
    assert!(version(&shown).starts_with(&format!("{release}.")));
    assert_eq!(certificate::versioned(manifest), shown);
    let moved = certificate::versioned(&manifest.replace("localhost:37477", "localhost:37478"));
    assert_ne!(version(&moved), version(&shown));
    assert_eq!(
        shown.replace(&version(&shown), "x"),
        manifest.replace(&version(manifest), "x")
    );
}

#[test]
fn desktop_citation_round_trip_with_a_fake_pane() {
    let engine = Engine::new().unwrap().without_file_watches();
    let libraries = Libraries::local(&engine);
    let rpc = |params: Value| {
        let body = json!({"method":"desktop-citation","params":params}).to_string();
        let request = format!(
            "POST /rpc HTTP/1.1\r\nHost: localhost:{PORT}\r\nOrigin: https://localhost:{PORT}\r\n\
             Content-Type: application/json\r\nX-Ibis-Server: {}\r\nContent-Length: {}\r\n\r\n{body}",
            server_id(),
            body.len()
        );
        let (_, data) = response(&mut request.as_bytes(), PORT, &libraries)
            .ok()
            .flatten()
            .unwrap();
        serde_json::from_slice::<Value>(&data).unwrap()["data"].take()
    };
    let citation = json!({"style":"apa","references":[{
        "item":{"library":"invented","key":"vale"},"locator":{"term":"page","value":"7"},
        "prefix":"see","suffix":"","suppress_author":false
    }]});
    for (front, outcome) in [(true, "written"), (false, "refused"), (true, "unconfirmed")] {
        let mut input = Vec::new();
        protocol::write_frame(&mut input, &citation).unwrap();
        protocol::write_frame(&mut input, &json!(front)).unwrap();
        let mut output = Vec::new();
        std::thread::scope(|scope| {
            scope.spawn(|| libraries.handoff.serve(&mut input.as_slice(), &mut output).unwrap());
            let deadline = Instant::now() + Duration::from_secs(2);
            let id = loop {
                let id = rpc(json!({"action":"poll"}));
                if !id.is_null() {
                    break id;
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            };
            assert!(rpc(json!({"action":"take","id":0})).is_null());
            assert_eq!(rpc(json!({"action":"take","id":id})), citation);
            assert!(rpc(json!({"action":"take","id":id})).is_null());
            assert_eq!(rpc(json!({"action":"ready","id":id})), front);
            rpc(json!({"action":"finish","id":id,"outcome":outcome}));
        });
        let mut replies = output.as_slice();
        assert_eq!(protocol::read_frame(&mut replies).unwrap(), Some(json!("ready")));
        assert_eq!(protocol::read_frame(&mut replies).unwrap(), Some(json!(outcome)));
        assert!(rpc(json!({"action":"poll"})).is_null());
    }
}

#[test]
fn a_missing_word_pane_cannot_collect_a_citation_after_fallback() {
    let handoff = handoff::Handoff::default();
    let mut input = Vec::new();
    protocol::write_frame(&mut input, &json!({"style":"apa","references":[]})).unwrap();
    let mut output = Vec::new();
    handoff.serve(&mut input.as_slice(), &mut output).unwrap();
    assert_eq!(
        protocol::read_frame(&mut output.as_slice()).unwrap(),
        Some(json!("refused"))
    );
    assert!(handoff.call(&json!({"action":"poll"})).is_null());
    assert!(handoff.call(&json!({"action":"take","id":1})).is_null());
}

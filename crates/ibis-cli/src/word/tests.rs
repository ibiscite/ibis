#![allow(clippy::unwrap_used)]

use super::*;
use rustls::{ClientConfig, ClientConnection, RootCertStore, pki_types::CertificateDer};
use std::fmt::Write as _;

#[test]
fn word_pane_serves_the_manifest_icons_and_refusal_marks() {
    let manifest = include_str!("../../../../plugins/word/manifest.xml");
    for size in [16u32, 32, 64, 80] {
        let path = format!("/favicon-{size}.png");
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
    let outside = r#"{"method":"libraries"}"#;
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

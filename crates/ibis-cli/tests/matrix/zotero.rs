//! A stand-in for Zotero's local API and Better BibTeX's JSON-RPC, serving
//! invented items. Dropping it closes its port, as quitting Zotero does; hold
//! the port with [`hold_closed`] at once so no real Zotero can answer.
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

pub struct Zotero {
    pub port: u16,
    /// Zotero's "Allow other applications" setting turned off.
    pub sharing_off: Arc<AtomicBool>,
    /// Requests no Zotero or Better BibTeX would answer, which fail the matrix.
    pub unexpected: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Zotero {
    /// `items` are Zotero item data; `bbt` maps item keys to Better BibTeX
    /// keys, or is `None` when Better BibTeX is not installed.
    pub fn start(items: Vec<Value>, bbt: Option<Value>) -> Self {
        Self::start_on(0, items, bbt).unwrap()
    }

    /// On `port`, or `None` when something else holds it.
    pub fn start_on(port: u16, items: Vec<Value>, bbt: Option<Value>) -> Option<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port)).ok()?;
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let sharing_off = Arc::new(AtomicBool::new(false));
        let unexpected = Arc::new(Mutex::new(Vec::new()));
        let (stopping, off, odd) = (stop.clone(), sharing_off.clone(), unexpected.clone());
        let worker = std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                let Ok((stream, _)) = listener.accept() else {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                // A stalled client cannot keep the stand-in from stopping.
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(2)));
                if let Some(request) = answer(stream, &items, bbt.as_ref(), off.load(Ordering::Relaxed)) {
                    odd.lock().unwrap().push(request);
                }
            }
        });
        Some(Self {
            port,
            sharing_off,
            unexpected,
            stop,
            worker: Some(worker),
        })
    }
}

/// Answer one request as Zotero would; returns a request it would not answer.
fn answer(stream: std::net::TcpStream, items: &[Value], bbt: Option<&Value>, sharing_off: bool) -> Option<String> {
    let mut reader = BufReader::new(stream);
    let (mut head, mut line) = (String::new(), String::new());
    while reader.read_line(&mut line).unwrap_or(0) > 2 {
        head.push_str(&line);
        line.clear();
    }
    let length = head
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .strip_prefix("content-length:")
                .map(|n| n.trim().parse().unwrap_or(0))
        })
        .unwrap_or(0);
    let mut body = vec![0; length];
    let _ = reader.read_exact(&mut body);
    let request = head.lines().next().unwrap_or_default().to_owned();
    let path = request.split(' ').nth(1).unwrap_or_default();
    let mut unexpected = None;
    let (status, reply) = if request == "POST /better-bibtex/json-rpc HTTP/1.1" {
        let call: Value = serde_json::from_slice(&body).unwrap_or_default();
        match (bbt, call["method"].as_str()) {
            (None, _) => ("404 Not Found", json!("No endpoint found")),
            (Some(_), Some("user.groups")) => (
                "200 OK",
                json!({"jsonrpc":"2.0","id":call["id"],"result":[{"id":1,"name":"My Library"}]}),
            ),
            (Some(keys), Some("item.citationkey")) => {
                let result: serde_json::Map<_, _> = call["params"][0]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|name| (name.to_owned(), keys.get(name).cloned().unwrap_or(Value::Null)))
                    .collect();
                ("200 OK", json!({"jsonrpc":"2.0","id":call["id"],"result":result}))
            }
            (Some(_), method) => {
                unexpected = Some(format!("Better BibTeX method {method:?}"));
                (
                    "200 OK",
                    json!({"jsonrpc":"2.0","id":call["id"],"error":{"code":-32601,"message":"Method not found"}}),
                )
            }
        }
    } else if !request.starts_with("GET /api/users/0/items") && !path.starts_with("/api/users/0/collections?") {
        unexpected = Some(request.clone());
        ("404 Not Found", json!("Not found"))
    } else if sharing_off {
        ("403 Forbidden", json!("Local API is not enabled"))
    } else if path.starts_with("/api/users/0/collections?") {
        ("200 OK", json!([]))
    } else if path.starts_with("/api/users/0/items/top?") && path.contains("format=versions") {
        let versions: serde_json::Map<_, _> = items
            .iter()
            .map(|item| (item["key"].as_str().unwrap_or_default().to_owned(), json!(1)))
            .collect();
        ("200 OK", versions.into())
    } else if path.starts_with("/api/users/0/items/top?") && path.contains("format=json") {
        let listed: Vec<Value> = items
            .iter()
            .map(|item| {
                let mut data = item.clone();
                data["version"] = json!(1);
                data["dateModified"] = json!("2026-10-26T12:00:00Z");
                json!({"key":item["key"],"version":1,"library":{"type":"user","id":0},"data":data})
            })
            .collect();
        ("200 OK", Value::Array(listed))
    } else if path.contains("/children") {
        ("200 OK", json!([]))
    } else if path.ends_with("/fulltext") {
        ("404 Not Found", json!("Not found"))
    } else {
        unexpected = Some(request.clone());
        ("404 Not Found", json!("Not found"))
    };
    let reply = reply.to_string();
    let _ = write!(
        reader.get_mut(),
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\nZotero-API-Version: 3\r\n\
         X-Zotero-Version: 10.0.6\r\nZotero-Server-ID: invented-matrix\r\nLast-Modified-Version: 1\r\n\
         Total-Results: {}\r\n\r\n{reply}",
        reply.len(),
        if path.starts_with("/api/users/0/collections?") {
            0
        } else {
            items.len()
        }
    );
    // Let the client hang up first, so the closed connection's wait does not
    // keep Zotero's port from being held closed next.
    let _ = reader
        .get_ref()
        .set_read_timeout(Some(std::time::Duration::from_millis(500)));
    let _ = reader.read_to_end(&mut Vec::new());
    unexpected
}

/// Zotero closed: its own port held without listening, so connections are
/// refused as when Zotero is not running and no real Zotero can take it.
/// `None` when something else holds the port.
pub fn hold_closed() -> Option<socket2::Socket> {
    let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).ok()?;
    socket
        .bind(&std::net::SocketAddr::from(([127, 0, 0, 1], 23119)).into())
        .ok()?;
    Some(socket)
}

impl Drop for Zotero {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// An invented journal article; Zotero's item keys use only its own alphabet.
pub fn zotero_item(key: &str, citation_key: &str, title: &str) -> Value {
    json!({"key":key,"itemType":"journalArticle","title":title,"date":"2024","citationKey":citation_key,
        "publicationTitle":"Journal of Invented Studies","DOI":"10.0000/invented.lantern",
        "creators":[{"creatorType":"author","firstName":"Ada","lastName":"Vale"},
                    {"creatorType":"author","firstName":"Åse","lastName":"Øster"}]})
}

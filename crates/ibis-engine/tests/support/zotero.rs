#![cfg(test)]
use serde_json::json;
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
#[path = "zotero_app.rs"]
#[allow(dead_code)]
pub mod app;

pub struct Server {
    pub port: u16,
    #[allow(dead_code)]
    pub major: Arc<AtomicU64>,
    #[allow(dead_code)] // The desktop's Zotero recovery scenarios change and pause the server.
    pub instance: Arc<AtomicU64>,
    #[allow(dead_code)]
    pub pause: Arc<AtomicBool>,
    #[allow(dead_code)]
    pub pause_children: Arc<AtomicBool>,
    #[allow(dead_code)]
    pub pause_fulltext: Arc<AtomicBool>,
    #[allow(dead_code)]
    pub paused: Arc<AtomicBool>,
    #[allow(dead_code)] // This fixture is also shared by desktop-only membership tests.
    pub empty_group: Arc<AtomicBool>,
    /// Zotero's "Allow other applications" setting, on by default.
    #[allow(dead_code)]
    pub sharing_off: Arc<AtomicBool>,
    #[allow(dead_code)] // The engine's cache recovery scenario interrupts the transport.
    pub malformed_response: Arc<AtomicBool>,
    #[allow(dead_code)] // Used by the desktop's mixed-library recovery scenario.
    pub group_warning: Arc<AtomicBool>,
    #[allow(dead_code)]
    pub title: Arc<Mutex<String>>,
    /// A second item, `SYNTH567`, once someone adds it in Zotero: at the
    /// `version` it names, or 2.
    #[allow(dead_code)]
    pub added: Arc<Mutex<Option<serde_json::Value>>>,
    /// With `added`: `SYNTH234` was deleted in Zotero.
    #[allow(dead_code)]
    pub gone: Arc<AtomicBool>,
    /// The request line of every request answered, in order.
    #[allow(dead_code)]
    pub requests: Arc<Mutex<Vec<String>>>,
    #[allow(dead_code)] // Shared desktop scenarios do not replace attachment data.
    pub attachment: Arc<Mutex<serde_json::Value>>,
    #[allow(dead_code)] // Only sharing tests supply a stored attachment's path.
    pub attachment_file_url: Arc<Mutex<Option<String>>>,
    #[allow(dead_code)]
    pub highlight: Arc<Mutex<Option<serde_json::Value>>>,
    #[allow(dead_code)]
    pub group_highlight: Arc<Mutex<Option<serde_json::Value>>>,
    #[allow(dead_code)]
    pub fulltext: Arc<Mutex<serde_json::Value>>,
    /// Better BibTeX's answer to `item.export`; `None` is Zotero without
    /// Better BibTeX, which answers 404.
    #[allow(dead_code)]
    pub better_bibtex_export: Arc<Mutex<Option<String>>>,
    /// Better BibTeX's picker answer for the items selected in Zotero's
    /// window; `None` is Zotero without Better BibTeX, which answers 404.
    #[allow(dead_code)]
    pub better_bibtex_selection: Arc<Mutex<Option<serde_json::Value>>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Server {
    pub fn new() -> Self {
        Self::with_pdfs(0)
    }

    /// A book and one copy of the attachment per reference, or the usual fixture at zero.
    pub fn with_pdfs(count: usize) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let major = Arc::new(AtomicU64::new(10));
        let release = major.clone();
        let instance = Arc::new(AtomicU64::new(1));
        let pause = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let pause_children = Arc::new(AtomicBool::new(false));
        let wait_children = pause_children.clone();
        let pause_fulltext = Arc::new(AtomicBool::new(false));
        let wait_text = pause_fulltext.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let empty_group = Arc::new(AtomicBool::new(false));
        let empty = empty_group.clone();
        let sharing_off = Arc::new(AtomicBool::new(false));
        let off = sharing_off.clone();
        let malformed_response = Arc::new(AtomicBool::new(false));
        let malformed = malformed_response.clone();
        let group_warning = Arc::new(AtomicBool::new(false));
        let warn_group = group_warning.clone();
        let title = Arc::new(Mutex::new("Invented atlas".to_owned()));
        let item_title = title.clone();
        let added = Arc::new(Mutex::new(None::<serde_json::Value>));
        let added_item = added.clone();
        let gone = Arc::new(AtomicBool::new(false));
        let deleted = gone.clone();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let requested = requests.clone();
        let attachment = Arc::new(Mutex::new(
            json!({"key":"PDFA0001","version":1,"data":{"key":"PDFA0001","version":1,"dateModified":"2026-11-15T12:00:00Z","itemType":"attachment","parentItem":"SYNTH234","title":"Invented atlas PDF","contentType":"application/pdf","linkMode":"imported_file"}}),
        ));
        let attachment_data = attachment.clone();
        let attachment_file_url = Arc::new(Mutex::new(None::<String>));
        let file_url = attachment_file_url.clone();
        let highlight = Arc::new(Mutex::new(None::<serde_json::Value>));
        let newest_highlight = highlight.clone();
        let group_highlight = Arc::new(Mutex::new(None::<serde_json::Value>));
        let newest_group_highlight = group_highlight.clone();
        let better_bibtex_export = Arc::new(Mutex::new(None::<String>));
        let bbt_export = better_bibtex_export.clone();
        let better_bibtex_selection = Arc::new(Mutex::new(None::<serde_json::Value>));
        let bbt_selection = better_bibtex_selection.clone();
        let fulltext = Arc::new(Mutex::new(
            json!({"content":"Invented page one about maps.\u{c}Invented page two holds a brass lantern.\u{c}Invented page three.","indexedPages":3,"totalPages":3}),
        ));
        let fulltext_data = fulltext.clone();
        let (id, wait, seen, stopping) = (instance.clone(), pause.clone(), paused.clone(), stop.clone());
        let worker = thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut request = vec![];
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).unwrap_or(0) == 0 {
                        break;
                    }
                    request.push(byte[0]);
                }
                let request = String::from_utf8(request).unwrap();
                app::assert_known(&request);
                requested
                    .lock()
                    .unwrap()
                    .push(request.lines().next().unwrap_or_default().to_owned());
                if malformed.load(Ordering::Relaxed) {
                    let _ = stream.write_all(b"Invented malformed response\r\n");
                    continue;
                }
                if request.starts_with("POST /better-bibtex/json-rpc ") {
                    let length = request
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|n| n.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    let mut sent = vec![0; length];
                    let _ = stream.read_exact(&mut sent);
                    let call: serde_json::Value = serde_json::from_slice(&sent).unwrap_or_default();
                    requested
                        .lock()
                        .unwrap()
                        .push(format!("better-bibtex {}", call["method"].as_str().unwrap_or_default()));
                    let (status, body) = match &*bbt_export.lock().unwrap() {
                        Some(text) => ("200 OK", json!({"jsonrpc":"2.0","id":1,"result":text}).to_string()),
                        None => ("404 Not Found", "No endpoint found".to_owned()),
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    continue;
                }
                if request.starts_with("GET /better-bibtex/cayw?") {
                    let (status, body) = match &*bbt_selection.lock().unwrap() {
                        Some(picks) => ("200 OK", picks.to_string()),
                        None => ("404 Not Found", "No endpoint found".to_owned()),
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    continue;
                }
                let inventory = request.contains("format=versions");
                let collections = request.contains("/collections?");
                // Group 99 does not exist.
                let missing = request.contains("groups/99/");
                let empty = request.contains("groups/7/") && empty.load(Ordering::Relaxed);
                let child_inventory =
                    request.contains("/items?itemType=attachment&") || request.contains("/items?itemType=note&");
                let waiting = || {
                    // Whether Zotero is there at all is no payload.
                    !inventory && !request.starts_with("GET /api/ ") && wait.load(Ordering::Relaxed)
                        || child_inventory && wait_children.load(Ordering::Relaxed)
                };
                if waiting() {
                    seen.store(true, Ordering::SeqCst);
                    while waiting() && !stopping.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(1));
                    }
                }
                // SYNTH234 has a file Zotero indexed in three pages and a link.
                let children = request.contains("/items/SYNTH234/children?");
                let fulltext =
                    request.contains("/items/PDFA0001/fulltext") || count > 0 && request.contains("/fulltext ");
                let major = release.load(Ordering::Relaxed);
                if request.contains("/items/PDFA0001/file/view/url ")
                    || count > 0 && request.contains("/file/view/url ")
                {
                    let url = file_url.lock().unwrap();
                    let status = if url.is_some() { "200 OK" } else { "404 Not Found" };
                    let key = request.split("/items/").nth(1).unwrap().split('/').next().unwrap();
                    let body = url.as_deref().unwrap_or_default().replace("PDFA0001", key);
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\nZotero-API-Version: 3\r\nX-Zotero-Version: {major}.0.6\r\n\r\n{body}",
                        body.len()
                    );
                    continue;
                }
                let no_text = request.contains("/fulltext") && !fulltext;
                let second = added_item.lock().unwrap().clone().map(|mut item| {
                    item["key"] = json!("SYNTH567");
                    item["version"] = json!(item["version"].as_u64().unwrap_or(2));
                    item["dateModified"] = json!("2026-10-27T12:00:00Z");
                    item
                });
                let newest = second.as_ref().map_or(1, |item| item["version"].as_u64().unwrap());
                let mut body = if collections {
                    json!([])
                } else if request.contains("/users/0/groups?") {
                    json!([{"id":7,"data":{"name":"Invented readers"}}])
                } else if request.contains("itemType=annotation") {
                    let highlight = if request.contains("/groups/7/") {
                        &newest_group_highlight
                    } else {
                        &newest_highlight
                    };
                    let rows: Vec<_> = highlight
                        .lock()
                        .unwrap()
                        .iter()
                        .filter(|_| request.contains("start=0"))
                        .flat_map(|data| data.as_array().map_or(std::slice::from_ref(data), Vec::as_slice))
                        .map(|data| {
                            let key = data["key"].as_str().unwrap_or("ANNO0001");
                            json!({"key":key,"data":data})
                        })
                        .collect();
                    json!(rows)
                } else if request
                    .lines()
                    .next()
                    .is_some_and(|line| line.contains("/items/PDFA0001 "))
                {
                    attachment_data.lock().unwrap().clone()
                } else if children {
                    json!([
                        *attachment_data.lock().unwrap(),
                        {"key":"LINK0001","data":{"key":"LINK0001","itemType":"attachment","parentItem":"SYNTH234","title":"Invented atlas page","contentType":"text/html","linkMode":"linked_url"}}
                    ])
                } else if count > 0 && request.contains("itemType=attachment") {
                    let file = attachment_data.lock().unwrap();
                    let copy = |i| {
                        let mut row = file.clone();
                        row["key"] = json!(format!("PDF{i:05}"));
                        row["data"]["key"] = row["key"].clone();
                        row["data"]["parentItem"] = json!(format!("REF{i:05}"));
                        row
                    };
                    serde_json::Value::Array((0..count).map(copy).collect())
                } else if request.contains("itemType=attachment") {
                    json!([*attachment_data.lock().unwrap()])
                } else if request.contains("itemType=note") {
                    json!([{"key":"NOTE0001","data":{"itemType":"note","parentItem":"SYNTH234","note":"<p>Onyx stylus inventory.</p>"}}])
                } else if fulltext {
                    fulltext_data.lock().unwrap().clone()
                } else if count > 0 && inventory {
                    json!(
                        (0..count)
                            .map(|i| (format!("REF{i:05}"), 1))
                            .collect::<std::collections::BTreeMap<_, _>>()
                    )
                } else if count > 0 && request.contains("itemKey=") {
                    let keys = request.split("itemKey=").nth(1).unwrap().split('&').next().unwrap();
                    let book = |key: &str| {
                        json!({"key":key,"version":1,"data":{
                        "key":key,"version":1,"itemType":"book","title":format!("Atlas {key}"),"citationKey":key,
                        "creators":[],"dateModified":"2026-10-26T12:00:00Z"}})
                    };
                    serde_json::Value::Array(keys.split(',').map(book).collect())
                } else if empty && inventory {
                    json!({})
                } else if empty {
                    json!([])
                } else if inventory && second.is_some() && deleted.load(Ordering::Relaxed) {
                    json!({"SYNTH567":newest})
                } else if inventory && second.is_some() {
                    json!({"SYNTH234":1,"SYNTH567":newest})
                } else if inventory {
                    json!({"SYNTH234":1})
                } else if let Some(second) = second.clone().filter(|_| request.contains("SYNTH567")) {
                    let mut items = vec![json!({"key":"SYNTH567","version":newest,"data":second})];
                    if request.contains("SYNTH234") {
                        items.insert(0, json!({"key":"SYNTH234","version":1,"data":json!({"key":"SYNTH234","version":1,"itemType":"book","title":*item_title.lock().unwrap(),"date":"2026","citationKey":"Synthetic2026","creators":[],"dateModified":"2026-10-26T12:00:00Z"})}));
                    }
                    json!(items)
                } else {
                    json!([{"key":"SYNTH234","version":1,"data":{"key":"SYNTH234","version":1,"itemType":"book","title":*item_title.lock().unwrap(),"date":"2026","citationKey":"Synthetic2026","creators":[],"dateModified":"2026-10-26T12:00:00Z"}}])
                };
                if !inventory
                    && !collections
                    && !children
                    && !fulltext
                    && request.contains("groups/7/")
                    && warn_group.load(Ordering::Relaxed)
                {
                    body[0]["data"]["inventedField"] = json!("invented value");
                }
                let total = match &body {
                    serde_json::Value::Object(versions) if inventory && (second.is_some() || count > 0) => {
                        versions.len()
                    }
                    serde_json::Value::Array(items) => items.len(),
                    _ => usize::from(!empty),
                };
                let body = serde_json::to_vec(&body).unwrap();
                let id = id.load(Ordering::Relaxed);
                let status = if off.load(Ordering::Relaxed) {
                    "403 Forbidden"
                } else if missing || no_text {
                    "404 Not Found"
                } else {
                    "200 OK"
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\nZotero-API-Version: 3\r\nX-Zotero-Version: {major}.0.6\r\nZotero-Server-ID: invented-{id}\r\nLast-Modified-Version: {newest}\r\nTotal-Results: {total}\r\n\r\n",
                    body.len()
                );
                if fulltext && wait_text.load(Ordering::Acquire) {
                    // Keep serving library reopens while the PDF response is pending.
                    let wait = wait_text.clone();
                    let stop = stopping.clone();
                    thread::spawn(move || {
                        while wait.load(Ordering::Acquire) && !stop.load(Ordering::Relaxed) {
                            thread::sleep(Duration::from_millis(1));
                        }
                        let _ = stream.write_all(&body);
                    });
                } else {
                    let _ = stream.write_all(&body);
                }
            }
        });
        Self {
            port,
            major,
            instance,
            pause,
            pause_children,
            pause_fulltext,
            paused,
            empty_group,
            sharing_off,
            malformed_response,
            group_warning,
            title,
            added,
            gone,
            requests,
            attachment,
            attachment_file_url,
            highlight,
            group_highlight,
            fulltext,
            better_bibtex_export,
            better_bibtex_selection,
            stop,
            worker: Some(worker),
        }
    }
    #[allow(dead_code)]
    pub fn wait_for_payload(&self) {
        let start = Instant::now();
        while !self.paused.load(Ordering::SeqCst) {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(1));
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.worker.take().unwrap().join().unwrap();
    }
}

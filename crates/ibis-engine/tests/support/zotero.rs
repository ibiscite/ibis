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
pub struct Server {
    pub port: u16,
    #[allow(dead_code)] // The desktop's Zotero recovery scenarios change and pause the server.
    pub instance: Arc<AtomicU64>,
    #[allow(dead_code)]
    pub pause: Arc<AtomicBool>,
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
    #[allow(dead_code)] // Shared desktop scenarios do not replace attachment data.
    pub attachment: Arc<Mutex<serde_json::Value>>,
    #[allow(dead_code)]
    pub fulltext: Arc<Mutex<serde_json::Value>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Server {
    pub fn new() -> Self {
        Self::with_item(json!({"itemType":"book","date":"2026","citationKey":"Synthetic2026","creators":[]}))
    }

    pub fn with_item(mut item: serde_json::Value) -> Self {
        item["key"] = json!("SYNTH234");
        item["version"] = json!(1);
        item["dateModified"] = json!("2026-10-26T12:00:00Z");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let instance = Arc::new(AtomicU64::new(1));
        let pause = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let empty_group = Arc::new(AtomicBool::new(false));
        let empty = empty_group.clone();
        let sharing_off = Arc::new(AtomicBool::new(false));
        let off = sharing_off.clone();
        let malformed_response = Arc::new(AtomicBool::new(false));
        let malformed = malformed_response.clone();
        let group_warning = Arc::new(AtomicBool::new(false));
        let warn_group = group_warning.clone();
        let title = Arc::new(Mutex::new(
            item["title"].as_str().unwrap_or("Invented atlas").to_owned(),
        ));
        let item_title = title.clone();
        let attachment = Arc::new(Mutex::new(
            json!({"key":"PDFA0001","version":1,"data":{"key":"PDFA0001","version":1,"dateModified":"2026-11-15T12:00:00Z","itemType":"attachment","parentItem":"SYNTH234","title":"Invented atlas PDF","contentType":"application/pdf","linkMode":"imported_file"}}),
        ));
        let attachment_data = attachment.clone();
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
                if malformed.load(Ordering::Relaxed) {
                    let _ = stream.write_all(b"Invented malformed response\r\n");
                    continue;
                }
                let inventory = request.contains("format=versions");
                // Group 99 does not exist.
                let missing = request.contains("groups/99/");
                let empty = request.contains("groups/7/") && empty.load(Ordering::Relaxed);
                if !inventory && wait.load(Ordering::Relaxed) {
                    seen.store(true, Ordering::SeqCst);
                    while wait.load(Ordering::Relaxed) && !stopping.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(1));
                    }
                }
                // SYNTH234 has a file Zotero indexed in three pages and a link.
                let children = request.contains("/items/SYNTH234/children?");
                let fulltext = request.contains("/items/PDFA0001/fulltext");
                let no_text = request.contains("/fulltext") && !fulltext;
                let mut body = if children {
                    json!([
                        *attachment_data.lock().unwrap(),
                        {"key":"LINK0001","data":{"key":"LINK0001","itemType":"attachment","parentItem":"SYNTH234","title":"Invented atlas page","contentType":"text/html","linkMode":"linked_url"}}
                    ])
                } else if fulltext {
                    fulltext_data.lock().unwrap().clone()
                } else if empty && inventory {
                    json!({})
                } else if empty {
                    json!([])
                } else if inventory {
                    json!({"SYNTH234":1})
                } else {
                    let mut item = item.clone();
                    item["title"] = json!(*item_title.lock().unwrap());
                    json!([{"key":"SYNTH234","version":1,"data":item}])
                };
                if !inventory
                    && !children
                    && !fulltext
                    && request.contains("groups/7/")
                    && warn_group.load(Ordering::Relaxed)
                {
                    body[0]["data"]["inventedField"] = json!("invented value");
                }
                let body = serde_json::to_vec(&body).unwrap();
                let id = id.load(Ordering::Relaxed);
                let status = if off.load(Ordering::Relaxed) {
                    "403 Forbidden"
                } else if missing || no_text {
                    "404 Not Found"
                } else {
                    "200 OK"
                };
                let total = usize::from(!empty);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\nZotero-API-Version: 3\r\nX-Zotero-Version: 10.0.6\r\nZotero-Server-ID: invented-{id}\r\nLast-Modified-Version: 1\r\nTotal-Results: {total}\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        });
        Self {
            port,
            instance,
            pause,
            paused,
            empty_group,
            sharing_off,
            malformed_response,
            group_warning,
            title,
            attachment,
            fulltext,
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

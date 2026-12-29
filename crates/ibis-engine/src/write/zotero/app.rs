//! One journey through everything Ibis asks of the Zotero app, on the app's
//! recorded answers in every test run and on the app itself before a release:
//! `scripts/dev.sh check real`. The two cannot drift apart: only the app
//! writes the recording, and an answer that changed fails the check.

use super::tests::real;
use super::*;
use crate::service::sources::zotero_fixture::app::{Exchange, recorded};
use crate::write::{Destination, NewWork};
use crate::{Engine, Method};
use discovery::{Discovery, DiscoveryRoots, Platform, discover};
use ibis_sources::zotero_source::{LocalZotero, ZoteroMode, ZoteroSource, discovery};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

const PDF: &[u8] = include_bytes!("../../../../../fixtures/shared-sources/storage/SFIXPDF2/paper-tide-clock.pdf");

/// Between Ibis and Zotero: passes each question on and writes the answer
/// down, or, with no Zotero, gives the answer written down for it.
struct Between {
    port: u16,
    said: Arc<Mutex<Vec<Exchange>>>,
}

impl Between {
    fn new(zotero: Option<u16>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let said = Arc::new(Mutex::new(vec![]));
        let state = Arc::new(Mutex::new((0, Masks { port, values: vec![] })));
        let writing = said.clone();
        // Serves until the test process ends. A connection may wait before it asks.
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (state, writing) = (state.clone(), writing.clone());
                std::thread::spawn(move || {
                    let mut stream = stream.unwrap();
                    let asked = Message::read(&mut stream);
                    if asked.first.is_empty() {
                        return;
                    }
                    let (writes, masks) = &mut *state.lock().unwrap();
                    let one = match zotero {
                        Some(zotero) => masks.pass_on(zotero, asked),
                        None => replayed(*writes, &asked),
                    };
                    *writes += usize::from(one.writes());
                    let answer = one.written(port);
                    // Read when the journey stops halfway.
                    let start: String = one.answer.to_string().chars().take(200).collect();
                    eprintln!("{} {} {start}", one.ask, one.status);
                    // Before the answer, so it is there once Ibis goes on.
                    writing.lock().unwrap().push(one);
                    let _ = stream.write_all(answer.as_bytes());
                });
            }
        });
        Self { port, said }
    }
}

impl Exchange {
    fn writes(&self) -> bool {
        !self.ask.starts_with("GET ")
    }

    /// The status and what the answer is made of, without the order of a list
    /// or what a person typed: the journey itself looks at what Ibis read.
    fn shape(&self) -> (u16, BTreeSet<String>) {
        fn fields(value: &Value, place: &str, found: &mut BTreeSet<String>) {
            let kind = match value {
                Value::Object(object) => {
                    for (name, value) in object {
                        let name = if valid_key(name) { "KEY" } else { name };
                        fields(value, &format!("{place}.{name}"), found);
                    }
                    return;
                }
                Value::Array(list) => {
                    return list
                        .iter()
                        .for_each(|value| fields(value, &format!("{place}[]"), found));
                }
                Value::Null => "nothing",
                Value::Bool(_) => "yes or no",
                Value::Number(_) => "number",
                Value::String(_) => "text",
            };
            found.insert(format!("{place}: {kind}"));
        }
        let mut found = self.headers.iter().map(|(name, _)| name.clone()).collect();
        fields(&self.answer, "", &mut found);
        (self.status, found)
    }

    fn written(&self, port: u16) -> String {
        let body = match &self.answer {
            Value::Null => String::new(),
            Value::String(text) => text.clone(),
            json => json.to_string(),
        };
        let body = body.replace("{zotero}", &format!("http://127.0.0.1:{port}"));
        let headers: String = self
            .headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}\r\n"))
            .collect();
        format!(
            "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",
            self.status,
            body.len()
        )
    }
}

/// Ibis reads in the background as well, so how often and when it asks is not
/// the same each time. What Zotero answers depends only on the writes before.
type Recording = BTreeMap<(usize, String, String), Exchange>;

fn by_writes(said: &[Exchange]) -> Recording {
    let mut writes = 0;
    let mut kept = Recording::new();
    for one in said {
        // Zotero reads a PDF in its own time: the last answer is the settled one.
        kept.insert((writes, one.ask.clone(), one.sent.clone()), one.clone());
        writes += usize::from(one.writes());
    }
    kept
}

/// The answer recorded for this question after as many writes, or the nearest.
fn replayed(writes: usize, asked: &Message) -> Exchange {
    static RECORDING: OnceLock<Recording> = OnceLock::new();
    let (ask, sent) = (asked.ask(), asked.sent());
    let recording = RECORDING.get_or_init(|| by_writes(recorded()));
    let same = recording.iter().filter(|((_, a, s), _)| (a, s) == (&ask, &sent));
    match same.min_by_key(|((at, ..), _)| (at.abs_diff(writes), *at)) {
        Some((_, one)) => one.clone(),
        None => {
            // Seen beside the failure of whatever Ibis was doing.
            eprintln!(
                "No real Zotero has answered `{ask}` with `{sent}` yet. Ask one: \
                 `scripts/dev.sh check real --record`."
            );
            Exchange {
                ask,
                sent,
                status: 599,
                headers: vec![],
                answer: Value::Null,
            }
        }
    }
}

struct Message {
    first: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Message {
    fn read(stream: &mut TcpStream) -> Self {
        let (mut head, mut byte) = (vec![], [0]);
        while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
            head.push(byte[0]);
        }
        let head = String::from_utf8(head).unwrap();
        let mut lines = head.lines();
        let first = lines.next().unwrap_or_default().to_owned();
        let headers: Vec<_> = lines
            .filter_map(|line| line.split_once(": "))
            .map(|(name, value)| (name.to_lowercase(), value.to_owned()))
            .collect();
        let mut message = Self {
            first,
            headers,
            body: vec![],
        };
        if let Some(length) = message.header("content-length") {
            message.body = vec![0; length.parse().unwrap()];
            stream.read_exact(&mut message.body).unwrap();
        } else if message.first.starts_with("HTTP/") {
            stream.read_to_end(&mut message.body).unwrap();
        }
        message
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, value)| &**value)
    }

    fn ask(&self) -> String {
        self.first.trim_end_matches(" HTTP/1.1").to_owned()
    }

    /// The headers that decide what Zotero does, and the body.
    fn sent(&self) -> String {
        const DECIDE: [&str; 4] = [
            "if-unmodified-since-version",
            "if-none-match",
            "content-type",
            "zotero-server-id",
        ];
        let headers = DECIDE
            .iter()
            .filter_map(|name| Some(format!("{name}: {}", self.header(name)?)));
        let mut said: Vec<_> = headers.collect();
        if self.header("zotero-api-key").is_some() {
            said.push("zotero-api-key".into());
        }
        if self.body.starts_with(b"%PDF") {
            said.push(format!("{} bytes of PDF", self.body.len()));
        } else if !self.body.is_empty() {
            let time = regex::Regex::new(r"mtime=\d+").unwrap();
            let text = str::from_utf8(&self.body).unwrap();
            said.push(time.replace(text, "mtime=1767323045000").into_owned());
        }
        said.join("\n")
    }
}

/// What the app makes up anew each time, and the fixed value in its place.
struct Masks {
    port: u16,
    values: Vec<(String, &'static str)>,
}

impl Masks {
    fn pass_on(&mut self, zotero: u16, asked: Message) -> Exchange {
        let (ask, sent) = (asked.ask(), asked.sent());
        let real = |text: &str| {
            self.values
                .iter()
                .fold(text.to_owned(), |text, (real, fixed)| text.replace(fixed, real))
        };
        let mut head = format!(
            "{}\r\nHost: 127.0.0.1:{zotero}\r\nConnection: close\r\n",
            real(&asked.first)
        );
        for (name, value) in &asked.headers {
            if !matches!(&**name, "host" | "connection") {
                head += &format!("{name}: {}\r\n", real(value));
            }
        }
        // Only a form names something that is masked: its length may change.
        let body = match asked.header("content-type") {
            Some("application/x-www-form-urlencoded") => real(str::from_utf8(&asked.body).unwrap()).into_bytes(),
            _ => asked.body,
        };
        let head = regex::Regex::new(r"content-length: \d+")
            .unwrap()
            .replace(&head, format!("content-length: {}", body.len()))
            .into_owned();
        let mut stream = TcpStream::connect(("127.0.0.1", zotero)).unwrap();
        stream.write_all(&[head.as_bytes(), b"\r\n", &body].concat()).unwrap();
        let answer = Message::read(&mut stream);
        let status = answer.first.split(' ').nth(1).unwrap().parse().unwrap();
        self.learn(answer.header("zotero-server-id"), "InventedServer");
        let text = String::from_utf8(answer.body.clone()).unwrap();
        let json: Option<Value> = serde_json::from_str(&text).ok();
        self.learn(json.as_ref().and_then(|json| json["uploadKey"].as_str()), "UPLOAD1");
        let fixed = |text: &str| {
            let text = self
                .values
                .iter()
                .fold(text.to_owned(), |text, (real, fixed)| text.replace(real, fixed));
            let mut text = text;
            for (made_up, instead) in [
                (r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", "2026-01-02T03:04:05Z".to_owned()),
                (r#""mtime":\d+"#, r#""mtime":1767323045000"#.to_owned()),
                (
                    &format!(r"http://(localhost|127\.0\.0\.1):({zotero}|{})", self.port),
                    "{zotero}".to_owned(),
                ),
                (r"file://[^ ]*/storage/", "file:///invented/storage/".to_owned()),
                (r"^10(\.\d+)+$", "10.0.0".to_owned()),
            ] {
                text = regex::Regex::new(made_up)
                    .unwrap()
                    .replace_all(&text, instead)
                    .into_owned();
            }
            text
        };
        let headers = [
            "zotero-api-version",
            "x-zotero-version",
            "zotero-server-id",
            "last-modified-version",
            "total-results",
        ];
        Exchange {
            ask,
            sent,
            status,
            headers: headers
                .iter()
                .filter_map(|name| Some(((*name).to_owned(), fixed(answer.header(name)?))))
                .collect(),
            answer: match json {
                Some(json) => serde_json::from_str(&fixed(&json.to_string())).unwrap(),
                None if text.is_empty() => Value::Null,
                None => fixed(&text).into(),
            },
        }
    }

    fn learn(&mut self, real: Option<&str>, fixed: &'static str) {
        if let Some(real) = real {
            self.values.retain(|(_, known)| *known != fixed);
            self.values.push((real.to_owned(), fixed));
        }
    }
}

/// Everything Ibis does with an open Zotero, one after the other.
fn journey(engine: &Engine, settings: &Path, root: &str, indexed: impl Fn(&str)) {
    let cancel = Cancellation::default();
    let ask = |method, request: Value| engine.dispatch(method, &request, &cancel).unwrap().data;
    ask(Method::Libraries, json!({"action":"zotero-groups"}));
    ask(
        Method::Libraries,
        json!({"action":"open-zotero","libraries":["user",{"group":7}]}),
    );
    let destination = engine.zotero_destination(settings, None).unwrap();
    let Destination::Zotero { route, zotero, .. } = &destination else {
        panic!("Zotero is the library")
    };

    // Save a paper with its PDF.
    let paper = json!({"type":"article-journal","title":"Tide clocks of an invented harbour","DOI":"10.5555/tide-clock",
        "author":[{"family":"Vale","given":"Mira"}],"issued":{"date-parts":[[2024,3]]},"container-title":"Invented Waters",
        "volume":"4","page":"1-9","PMID":"1234567"});
    let work = |fields: &Value, pdf: bool| NewWork {
        fields: fields.as_object().unwrap().clone(),
        key: Some("vale2024tide".into()),
        apart: false,
        pdfs: pdf
            .then(|| Pdf {
                title: "Vale 2024.pdf".into(),
                bytes: PDF.to_vec(),
            })
            .into_iter()
            .collect(),
    };
    let saved = engine
        .add_works(settings, &destination, |_| Ok(vec![work(&paper, true)]), &cancel)
        .unwrap();
    assert_eq!((saved.added, saved.without_pdf), (1, 0), "{:?}", saved.stopped);
    let item = saved.items.into_iter().next().unwrap();

    // The same paper is there now.
    let again = engine.add_works(settings, &destination, |_| Ok(vec![work(&paper, false)]), &cancel);
    assert_eq!(again.err().unwrap().kind, WriteProblem::AlreadyInLibrary);

    // Read it as the picker and the PDF window do.
    let reference = json!({"by":"id","value":item});
    let shown = ask(Method::Show, json!({"item":reference}));
    assert!(
        shown.to_string().contains("Tide clocks of an invented harbour"),
        "{shown}"
    );
    let file = saved_pdf(root, &item.key);
    indexed(&file);
    let outline = ask(Method::Outline, json!({"item":reference}));
    let pdf = outline["attachments"][0]["id"].as_str().unwrap().to_owned();
    let words = ask(Method::Read, json!({"attachment":pdf}));
    assert!(words.to_string().contains("tide"), "{words}");
    // A highlight, as Zotero's own reader makes one.
    let highlight = r##"[{"key":"HNGHT234","version":0,"itemType":"annotation","parentItem":"PDF","annotationType":"highlight",
        "annotationText":"Invented tides","annotationComment":"Key claim","annotationColor":"#ffd400","annotationPageLabel":"12",
        "annotationSortIndex":"00000|000100|00100","annotationPosition":"{\"pageIndex\":0,\"rects\":[[10,20,110,32]]}"}]"##;
    let client = connect(settings, root, route, *zotero).unwrap();
    let version = client.library_version(*zotero).unwrap();
    let made = client
        .headers(agent().post(format!("{root}users/0/items")), true)
        .header(VERSION, version.to_string())
        .header("Content-Type", "application/json");
    let made: Value = read_json(made.send(highlight.replace("PDF", &file).as_bytes()).unwrap()).unwrap();
    assert!(made["successful"]["0"].is_object(), "{made}");
    let highlights = ask(Method::Highlights, json!({"item":reference}));
    assert_eq!(highlights["highlights"][0]["text"], "Invented tides", "{highlights}");
    // The newest one, for the picker's suggestion.
    let (reading, port) = engine.zotero_reading().unwrap();
    let newest = reading
        .newest_highlight(LocalZotero::on_port(port), Arc::new(|| false))
        .unwrap();
    assert_eq!(newest.unwrap().1.excerpt, "Invented tides");
    // Whose Zotero it is, when Ibis has not found its folder.
    let mut source = ZoteroSource::default();
    source.use_discovery(&Discovery::default());
    let read = source
        .refresh(&mut LocalZotero::on_port(port), false, &|| false)
        .unwrap();
    assert_eq!(read.len(), 1);

    // A collection of what a document cites.
    engine.reload_libraries(None, &cancel).unwrap();
    let read = Fingerprint::of_bytes(b"invented document");
    let cited = [Citation {
        label: "vale2024tide",
        resolved: Some((&item, &read, &item)),
    }];
    let collect = |confirm: Option<&Fingerprint>| {
        engine
            .cited_collection(&item.library, "Invented thesis", &cited, confirm, &cancel)
            .unwrap()
    };
    let offered = collect(None).confirm.unwrap();
    assert_eq!(
        collect(Some(&offered)).receipt.unwrap().added,
        std::slice::from_ref(&item.key)
    );

    // Undo moves the collection to the trash, and it can be made again.
    engine.undo_collection(&offered).unwrap().unwrap();
    assert!(engine.undo_collection(&offered).unwrap().is_none());
    let offered = collect(None).confirm.unwrap();
    let held = collect(Some(&offered)).receipt.unwrap();
    // One that holds something else by now is the person's own.
    let mut other = work(&json!({"type":"book","title":"Invented shoals"}), false);
    other.key = None;
    let other = engine
        .add_works(settings, &destination, |_| Ok(vec![other]), &cancel)
        .unwrap();
    let other = &other.items[0].key;
    let version = client.library_version(*zotero).unwrap();
    let found: Value = read_json(client.get(&format!("users/0/items/{other}")).unwrap()).unwrap();
    // Someone else files it, just as they made the highlight above.
    let filed = json!([{"key":other,"version":found["version"],"collections":[held.key]}]);
    let response = client
        .headers(agent().post(format!("{root}users/0/items")), true)
        .header(VERSION, version.to_string())
        .header("Content-Type", "application/json")
        .send(filed.to_string().as_bytes())
        .unwrap();
    let result: Value = read_json(response).unwrap();
    assert_eq!(written_key(&result, 0), Some(other.as_str()));
    assert_eq!(
        engine.undo_collection(&offered).unwrap_err().kind(),
        WriteProblem::Changed
    );
    assert_eq!(collect(None).receipt.unwrap().key, held.key);

    // Undo takes back what nobody touched since, and leaves the rest.
    let book = json!({"type":"book","title":"Invented atlas","author":[{"family":"Fen","given":"Rui"}]});
    let mut second = work(&book, true);
    second.key = None;
    let second = engine
        .add_works(settings, &destination, |_| Ok(vec![second]), &cancel)
        .unwrap();
    engine.undo_named(settings, second.undo.as_ref(), &cancel).unwrap();
    assert!(
        engine.undo_named(settings, saved.undo.as_ref(), &cancel).is_err(),
        "it is in a collection since"
    );
}

/// The key of the PDF under `item`.
fn saved_pdf(root: &str, item: &str) -> String {
    let children: Value = read_json(
        agent()
            .get(format!("{root}users/0/items/{item}/children?limit=2"))
            .call()
            .unwrap(),
    )
    .unwrap();
    children[0]["key"].as_str().unwrap().to_owned()
}

/// A write of the check's own, not one of Ibis's.
fn by_hand(zotero: u16, to: impl Fn(&str) -> ureq::RequestBuilder<ureq::typestate::WithBody>, what: &Value) -> Value {
    let library = format!("http://127.0.0.1:{zotero}/api/users/0/");
    let now = agent().get(format!("{library}items?limit=1")).call().unwrap();
    let mut answer = to(&library)
        .header(SERVER, header(&now, SERVER).unwrap())
        .header(VERSION, header(&now, "Last-Modified-Version").unwrap())
        .header("Zotero-API-Key", "a".repeat(32))
        .header("Content-Type", "application/json")
        .send(what.to_string().as_bytes())
        .unwrap();
    let text = answer.body_mut().read_to_string().unwrap();
    assert!(answer.status().is_success(), "{} {text}", answer.status());
    serde_json::from_str(&text).unwrap_or_default()
}

/// Every type of reference Zotero has, with all of its fields filled in, is the
/// same to Ibis from the open Zotero and from its file.
fn the_same_open_and_closed(zotero: u16) {
    let ask = |what: String| -> Vec<String> {
        let list = agent().get(format!("http://127.0.0.1:{zotero}/api/{what}")).call();
        let list: Vec<Value> = serde_json::from_value(read_json(list.unwrap()).unwrap()).unwrap();
        let name = |one: &Value| {
            ["itemType", "field", "creatorType"]
                .iter()
                .find_map(|name| one[*name].as_str().map(str::to_owned))
        };
        list.iter().filter_map(name).collect()
    };
    let shelf = by_hand(
        zotero,
        |library| agent().post(format!("{library}collections")),
        &json!([{"name":"Invented shelf"}]),
    );
    let shelf = &shelf["success"]["0"];
    let mut works = vec![];
    for kind in ask("itemTypes".into()) {
        if matches!(&*kind, "annotation" | "attachment" | "note") {
            continue;
        }
        let creators = ask(format!("itemTypeCreatorTypes?itemType={kind}"));
        for messy in [false, true] {
            let mut work = json!({"itemType":kind,"collections":[shelf],"tags":[{"tag":"invented"},{"tag":format!("tag of {kind}")}]});
            for field in ask(format!("itemTypeFields?itemType={kind}")) {
                work[&field] = match (&*field, messy) {
                    ("url", _) => "https://example.org/a?b=c&d=%20e".into(),
                    ("DOI", _) => format!("10.5555/{kind}").into(),
                    ("ISBN", _) => "978-0-00-000042-2".into(),
                    ("accessDate", _) => "2026-01-02T03:04:05Z".into(),
                    ("date", false) => "2024-03-05".into(),
                    ("date", true) => "Spring 1999?".into(),
                    ("language", false) => "en-GB".into(),
                    ("extra", _) => "An invented note\nPMID: 1234567\nOriginal Date: 1950\ntex.ids: other-key\nEditor: Moss || Tariq\nVolume: 77".into(),
                    ("citationKey", _) => format!("{kind}{messy}").into(),
                    (_, false) => format!("Invented {field}").into(),
                    (_, true) => format!("  <i>{field}</i>: “Ünal” & co.\t{{12}}–13 ").into(),
                };
            }
            work["creators"] = creators
                .iter()
                .enumerate()
                .flat_map(|(at, role)| {
                    [
                        json!({"creatorType":role,"firstName":format!("Mira {at}"),"lastName":"van der Vale"}),
                        json!({"creatorType":role,"name":format!("Invented Society {at}")}),
                    ]
                })
                .collect();
            works.push(work);
        }
    }
    for some in works.chunks(50) {
        let made = by_hand(zotero, |library| agent().post(format!("{library}items")), &some.into());
        assert_eq!(made["failed"], json!({}), "{made}");
    }
    let home = std::env::var_os("IBIS_REAL_ZOTERO_HOME").unwrap().into();
    let found = discover(&DiscoveryRoots::new(Platform::Linux, home, None));
    // Nothing answers on the second port, as when Zotero is closed.
    let [open, closed] = [(zotero, ZoteroMode::Live), (9, ZoteroMode::Closed)].map(|(port, mode)| {
        let mut source = ZoteroSource::default();
        let read = source
            .refresh_discovered(port, Ok(&found), true, Arc::new(|| false), &mut || Ok(()))
            .unwrap();
        assert_eq!(source.mode(), Some(mode));
        let objects = read[0].snapshot.objects().iter();
        objects
            .map(|one| (one.object.id().key.clone(), serde_json::to_value(&one.object).unwrap()))
            .collect::<BTreeMap<_, _>>()
    });
    assert!(open.len() > works.len());
    let other: Vec<_> = open
        .keys()
        .chain(closed.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|key| open.get(*key) != closed.get(*key))
        .map(|key| (open.get(key), closed.get(key)))
        .collect();
    assert!(
        other.is_empty(),
        "{} differ, open first: {:#?}",
        other.len(),
        other.first()
    );
}

#[test]
fn ibis_reads_and_writes_what_the_zotero_app_answers() {
    let zotero: Option<u16> = std::env::var("IBIS_REAL_ZOTERO").ok().map(|port| port.parse().unwrap());
    let between = Between::new(zotero);
    let root = root(between.port);
    real(&root);
    let dir = crate::test_support::scratch().unwrap();
    let settings = dir.path().join("settings.json");
    let engine = Engine::with_zotero_port(between.port)
        .unwrap()
        .without_file_watches()
        .with_online_settings(settings.clone());
    journey(&engine, &settings, &root, |file| {
        // Zotero reads a new PDF's text on its own, seconds later or not until the next one.
        let Some(zotero) = zotero else { return };
        let text = json!({"content":"Paper tide clock: move the second gear.","indexedPages":1,"totalPages":1});
        by_hand(
            zotero,
            |library| agent().put(format!("{library}items/{file}/fulltext")),
            &text,
        );
    });
    let Some(zotero) = zotero else { return };
    let said = by_writes(&between.said.lock().unwrap());
    if std::env::var_os("IBIS_RECORD").is_some() {
        let rows: Vec<_> = said.values().map(|one| serde_json::to_string(one).unwrap()).collect();
        let place = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/zotero/app.json");
        std::fs::write(place, format!("[\n{}\n]\n", rows.join(",\n"))).unwrap();
        return;
    }
    the_same_open_and_closed(zotero);
    let known = by_writes(recorded());
    let other: Vec<_> = said
        .iter()
        .filter(|(when, one)| known.get(*when).is_some_and(|known| known.shape() != one.shape()))
        .collect();
    assert!(
        other.is_empty(),
        "this Zotero answers otherwise than the recorded one: {other:#?}"
    );
}

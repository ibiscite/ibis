use super::*;
use crate::cayw::CaywOutput;
use std::sync::Mutex as StdMutex;

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

type Then = Box<dyn FnOnce(&Pending) + Send>;

struct Fake {
    pending: Pending,
    changes: AtomicUsize,
    ready: AtomicBool,
    /// Whether a picker is there to show a request.
    shown: AtomicBool,
    /// Runs as a request begins or ends, as a picker would see it.
    then: StdMutex<Option<Then>>,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            pending: Pending::default(),
            changes: AtomicUsize::new(0),
            ready: AtomicBool::new(false),
            shown: AtomicBool::new(true),
            then: StdMutex::new(None),
        }
    }
}

impl Host for Fake {
    fn pending(&self) -> &Pending {
        &self.pending
    }
    fn ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }
    fn output(&self, pick: &CaywPick) -> Result<OutputSpec, Refusal> {
        Ok(pick.spec("apa"))
    }
    fn changed(&self) -> bool {
        self.changes.fetch_add(1, Ordering::SeqCst);
        if let Some(then) = self.then.lock().ok().and_then(|mut then| then.take()) {
            then(&self.pending);
        }
        self.shown.load(Ordering::SeqCst)
    }
}

fn server(fake: Fake) -> (Listening<Fake>, u16, Arc<Fake>) {
    let host = Arc::new(fake);
    // Port 0 picks a free one for this test; the listener is what is tested.
    let listening = listen(0, TOKEN.into(), Arc::clone(&host)).unwrap_or_else(|error| panic!("{error}"));
    let port = listening.port();
    (listening, port, host)
}

fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap_or_else(|error| panic!("{error}"));
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap_or_else(|error| panic!("{error}"));
    stream
}

fn send(stream: &mut TcpStream, port: u16, target: &str, headers: &str) {
    let text = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{headers}\r\n");
    stream
        .write_all(text.as_bytes())
        .unwrap_or_else(|error| panic!("{error}"));
}

fn answer(stream: &mut TcpStream) -> String {
    let mut text = String::new();
    let _ = stream.read_to_string(&mut text);
    text
}

fn cayw(query: &str) -> String {
    format!("/{TOKEN}/better-bibtex/cayw{query}")
}

fn wait_for(what: impl Fn() -> bool) {
    let started = Instant::now();
    while !what() {
        assert!(started.elapsed() < Duration::from_secs(20), "timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_probe_answers_without_opening_the_picker() {
    let (_listening, port, host) = server(Fake::default());
    host.ready.store(true, Ordering::SeqCst);
    let mut stream = connect(port);
    send(&mut stream, port, &cayw("?probe=true"), "");
    let text = answer(&mut stream);
    assert!(
        text.starts_with("HTTP/1.1 200 OK\r\n") && text.ends_with("\r\n\r\nready"),
        "{text}"
    );
    assert_eq!(host.changes.load(Ordering::SeqCst), 0);

    host.ready.store(false, Ordering::SeqCst);
    let mut stream = connect(port);
    send(&mut stream, port, &cayw("?probe=true"), "");
    assert!(answer(&mut stream).ends_with("\r\n\r\nNo"));
}

#[test]
fn a_pick_opens_the_picker_and_returns_what_the_person_chose() {
    let fake = Fake::default();
    *fake.then.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Box::new(|pending: &Pending| {
        let request = pending.current().unwrap_or_else(|| panic!("a request"));
        // Better BibTeX's default Pandoc, by its one name in the engine's list.
        assert_eq!(request.label, "Pandoc without brackets");
        assert!(pending.answer(request.id, "@taylor2026"));
    }));
    let (_listening, port, host) = server(fake);
    let mut stream = connect(port);
    send(&mut stream, port, &cayw("?format=pandoc"), "");
    let text = answer(&mut stream);
    assert!(text.ends_with("\r\n\r\n@taylor2026"), "{text}");
    assert!(text.contains("Content-Type: text/plain; charset=utf-8"), "{text}");
    wait_for(|| host.pending.current().is_none());
}

#[test]
fn with_no_picker_to_show_it_a_pick_is_refused_at_once() {
    let fake = Fake::default();
    fake.shown.store(false, Ordering::SeqCst);
    let (_listening, port, host) = server(fake);
    let mut stream = connect(port);
    send(&mut stream, port, &cayw("?format=pandoc"), "");
    let text = answer(&mut stream);
    assert!(text.starts_with("HTTP/1.1 503 "), "{text}");
    assert_eq!(host.pending.current(), None);
}

#[test]
fn a_second_request_is_refused_and_the_first_still_gets_its_answer() {
    let (_listening, port, host) = server(Fake::default());
    let mut first = connect(port);
    send(&mut first, port, &cayw("?format=typst"), "");
    wait_for(|| host.pending.current().is_some());
    let mut second = connect(port);
    send(&mut second, port, &cayw("?format=pandoc"), "");
    assert!(answer(&mut second).starts_with("HTTP/1.1 409 Conflict"));

    let request = host.pending.current().unwrap_or_else(|| panic!("a request"));
    assert_eq!(request.label, "Typst", "the second changed nothing");
    assert!(host.pending.answer(request.id, "@a"));
    assert!(answer(&mut first).ends_with("@a"));
}

#[test]
fn a_client_that_gives_up_ends_its_request_and_a_late_answer_counts_for_nothing() {
    let (_listening, port, host) = server(Fake::default());
    let mut stream = connect(port);
    send(&mut stream, port, &cayw("?format=pandoc"), "");
    wait_for(|| host.pending.current().is_some());
    let id = host.pending.current().map(|request| request.id).unwrap_or_default();
    drop(stream);
    wait_for(|| host.pending.current().is_none());
    assert!(!host.pending.answer(id, "@late"));
}

#[test]
fn closing_the_endpoint_ends_the_waiting_request_with_no_citation() {
    let (listening, port, host) = server(Fake::default());
    let mut stream = connect(port);
    send(&mut stream, port, &cayw("?format=pandoc"), "");
    wait_for(|| host.pending.current().is_some());
    drop(listening);
    let text = answer(&mut stream);
    assert!(
        text.starts_with("HTTP/1.1 200 OK") && text.ends_with("\r\n\r\n"),
        "{text}"
    );
    assert_eq!(host.pending.current(), None);
}

#[test]
fn refusals_arrive_as_fixed_text_and_open_nothing() {
    let (_listening, port, host) = server(Fake::default());
    for (target, headers, status) in [
        ("/better-bibtex/cayw?format=pandoc".to_owned(), "", "403"),
        (cayw("?format=eta"), "", "400"),
        (cayw("?format=pandoc"), "Origin: https://invented.example\r\n", "403"),
        (cayw("?format=pandoc"), "Sec-Fetch-Mode: no-cors\r\n", "403"),
        (format!("/{TOKEN}/nothing"), "", "404"),
    ] {
        let mut stream = connect(port);
        send(&mut stream, port, &target, headers);
        let text = answer(&mut stream);
        assert!(text.starts_with(&format!("HTTP/1.1 {status} ")), "{target}: {text}");
        assert!(!text.contains("invented.example") && !text.contains(TOKEN), "{text}");
        assert!(!text.to_ascii_lowercase().contains("access-control"), "{text}");
    }
    assert_eq!(host.changes.load(Ordering::SeqCst), 0);
    assert_eq!(host.pending.current(), None);
}

#[test]
fn an_oversized_client_is_dropped() {
    let (_listening, port, host) = server(Fake::default());
    let mut large = connect(port);
    let filler = vec![b'a'; cayw::MAX_HEAD_BYTES + 2048];
    let _ = large.write_all(&filler);
    assert!(answer(&mut large).starts_with("HTTP/1.1 431"));
    assert_eq!(host.changes.load(Ordering::SeqCst), 0);
}

#[test]
fn the_port_is_refused_to_others_and_freed_when_closed() {
    let (listening, port, _host) = server(Fake::default());
    assert!(
        TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_err(),
        "a busy port is reported, not shared"
    );
    drop(listening);
    // Free at once, so the next endpoint opens rather than finding it taken.
    assert!(TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok());
}

#[test]
fn a_formatted_request_takes_the_persons_style_and_its_one_name() -> Result<(), Refusal> {
    let pending = Pending::default();
    let pick = CaywPick {
        document: None,
        bibliography: None,
        csl: None,
        output: CaywOutput::Style,
        form: CitationForm::Normal,
        clipboard: false,
    };
    pending.begin(&pick, pick.spec("ieee"), &AtomicBool::new(false))?;
    let request = pending.current().ok_or(Refusal::Malformed)?;
    assert_eq!(request.output, OutputSpec::Csl { style: "ieee".into() });
    assert_eq!((request.format.as_str(), request.label.as_str()), ("ieee", "IEEE"));
    Ok(())
}

#[test]
fn an_output_outside_the_engines_list_is_refused() {
    let pick = CaywPick {
        document: None,
        bibliography: None,
        csl: None,
        output: CaywOutput::Style,
        form: CitationForm::Normal,
        clipboard: false,
    };
    let begun = Pending::default().begin(&pick, pick.spec("invented-style"), &AtomicBool::new(false));
    assert_eq!(begun.err(), Some(Refusal::Format));
}

#[test]
fn each_new_address_holds_a_new_token_and_only_a_usable_one_opens() {
    let (first, second) = (new_endpoint(), new_endpoint());
    assert!(first.as_ref().is_some_and(usable));
    assert_ne!(first, second);
    let zotero = EditorEndpoint {
        port: ZOTERO_PORT,
        token: TOKEN.into(),
    };
    assert!(!usable(&zotero));
    assert!(!usable(&EditorEndpoint {
        port: DEFAULT_PORT,
        token: "short".into()
    }));
}

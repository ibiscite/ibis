use super::*;
use crate::Method;
use serde_json::json;
use std::io::{BufRead, Read, Write};
use std::sync::{Arc, Mutex, Weak};
use ureq::unversioned::transport::{Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, Transport};

mod catalogues;
mod later_citations;
mod new_works;
mod shared_bib;
mod web_legal;
mod wikidata;

#[derive(Debug)]
pub(crate) struct Request {
    pub(crate) line: String,
    pub(crate) headers: String,
    body: Vec<u8>,
}

pub(crate) struct Server {
    url: Url,
    pub(crate) requests: Arc<Mutex<Vec<Request>>>,
}

// Exercise ureq's HTTP framing, headers and response readers without TCP,
// a polling server thread or a race between the last response and shutdown.
#[derive(Debug, Clone)]
struct Fixture {
    requests: Weak<Mutex<Vec<Request>>>,
    switch_off: Option<std::path::PathBuf>,
}

#[derive(Debug)]
struct Exchange {
    switch_off: Option<std::path::PathBuf>,
    requests: Arc<Mutex<Vec<Request>>>,
    buffers: LazyBuffers,
    sent: Vec<u8>,
}

impl<In: Transport> Connector<In> for Fixture {
    type Out = Exchange;
    fn connect(&self, details: &ConnectionDetails, previous: Option<In>) -> Result<Option<Exchange>, ureq::Error> {
        assert!(previous.is_none());
        assert_eq!(details.uri.host(), Some("127.0.0.1"));
        Ok(Some(Exchange {
            switch_off: self.switch_off.clone(),
            requests: self.requests.upgrade().ok_or(ureq::Error::ConnectionFailed)?,
            buffers: LazyBuffers::new(4 << 20, 8192),
            sent: Vec::new(),
        }))
    }
}

impl Transport for Exchange {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, _: NextTimeout) -> Result<(), ureq::Error> {
        self.sent.extend_from_slice(&self.buffers.output()[..amount]);
        Ok(())
    }

    fn await_input(&mut self, _: NextTimeout) -> Result<bool, ureq::Error> {
        if self.sent.is_empty() {
            return Ok(false);
        }
        let mut reply = Vec::new();
        let request = serve(&self.sent, &mut reply);
        self.requests.lock().unwrap().push(request);
        if let Some(path) = self.switch_off.take() {
            std::fs::write(path, r#"{"online_actions":false}"#).unwrap();
        }
        self.sent.clear();
        self.buffers.input_append_buf()[..reply.len()].copy_from_slice(&reply);
        self.buffers.input_appended(reply.len());
        Ok(true)
    }

    fn is_open(&mut self) -> bool {
        true
    }
}

impl Server {
    pub(crate) fn new() -> Self {
        Self {
            url: Url::parse("http://127.0.0.1:41119/").unwrap(),
            requests: Arc::default(),
        }
    }

    pub(crate) fn http(&self) -> Http {
        Http::fixture(self.url.clone(), self.connector())
    }

    fn connector(&self) -> Fixture {
        Fixture {
            requests: Arc::downgrade(&self.requests),
            switch_off: None,
        }
    }

    fn engine(&self, folder: &std::path::Path, enabled: bool) -> Engine {
        let settings = folder.join("settings.json");
        if enabled {
            std::fs::write(
                &settings,
                r#"{"online_actions":true,"unpaywall_email":"reader@example.org","online_services":["crossref","pubmed","arxiv","open-library","openalex","wayback","websites","unpaywall","orcid"]}"#,
            )
            .unwrap();
        } else {
            std::fs::write(&settings, r#"{"online_actions":false}"#).unwrap();
        }
        let mut engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_documents_in_process()
            .with_online_settings(settings);
        engine.online_test_http = Some(Arc::new(self.http()));
        engine
    }

    fn url(&self, path: &str) -> String {
        self.url.join(path).unwrap().into()
    }
}

/// `record` as Zotero would store it from Ibis and read it back.
fn through_zotero(record: &Value) -> (Value, Value) {
    let fields = crate::online::lookup_snapshot(record).unwrap();
    let [object] = fields.objects() else {
        panic!("one record")
    };
    let arxiv = ibis_core::identifier::of_record(object.object.as_record().unwrap())
        .into_iter()
        .find(|id| id.kind == "arxiv");
    let item = crate::online::zotero_item(
        &ibis_core::citable::CitableFields::new(record.as_object().unwrap().clone()),
        arxiv.as_ref().map(|id| id.value.as_str()),
    );
    let mut stored = item.clone();
    stored["key"] = json!("FAKE2345");
    stored
        .as_object_mut()
        .unwrap()
        .retain(|name, value| value.is_string() || name == "creators");
    let read = ibis_sources::zotero::map_item(
        ibis_core::contract::LibraryId::new("zotero").unwrap(),
        &serde_json::from_value(stored).unwrap(),
    )
    .unwrap();
    (item, serde_json::to_value(read.record.csl).unwrap())
}

fn serve(mut read: &[u8], socket: &mut Vec<u8>) -> Request {
    let mut line = String::new();
    assert_ne!(read.read_line(&mut line).unwrap(), 0);
    let mut headers = String::new();
    let mut length = 0;
    loop {
        let mut header = String::new();
        assert_ne!(read.read_line(&mut header).unwrap(), 0);
        if header == "\r\n" {
            break;
        }
        let lower = header.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        headers.push_str(&lower);
    }
    let mut body = vec![0; length];
    read.read_exact(&mut body).unwrap();
    let target = line.split_whitespace().nth(1).unwrap();
    let path = target.split('?').next().unwrap();
    let request = Request {
        line: line.clone(),
        headers: headers.clone(),
        body,
    };
    if path == "/works" && target.contains("filter=award.number%3AAB-420&rows=100&") {
        send_reply(socket, "200 OK", "", &" ".repeat(http::MAX_BODY as usize + 1));
        return request;
    }
    if let Some(reply) = catalogues::reply(path, target) {
        send_reply(socket, "200 OK", "", reply);
        return request;
    }
    if let Some(reply) = wikidata::reply(path, target) {
        send_reply(socket, "200 OK", "", &reply);
        return request;
    }
    if let Some((status, reply)) = new_works::reply(path, target) {
        send_reply(socket, status, "", &reply);
        return request;
    }
    if let Some(reply) = later_citations::reply(path) {
        send_reply(socket, "200 OK", "", &reply);
        return request;
    }
    if let Some((status, extra, reply)) = shared_bib::reply(path) {
        send_reply(socket, status, extra, reply);
        return request;
    }
    if let Some((status, extra, reply)) = web_legal::reply(path, target) {
        send_reply(socket, status, extra, reply);
        return request;
    }
    let (status, extra, reply) = match path {
        "/10.5555/statute" => (
            "200 OK",
            "",
            r#"{"type":"journal-article","title":["Reading 12 U.S.C. § 345"],"author":[{"family":"Fen","given":"Rui"}],"issued":{"date-parts":[[2025]]},"DOI":"10.5555/statute"}"#,
        ),

        "/lab/paused" => ("503 Service Unavailable", "Retry-After: 120\r\n", ""),
        "/10.5555/other-registry" => ("302 Found", "Location: https://registry.example/private\r\n", ""),
        "/works/https://doi.org/10.5555/other-registry" => (
            "200 OK",
            "",
            r#"{"id":"https://openalex.org/W84","doi":"https://doi.org/10.5555/other-registry","title":"Dune Maps","type":"book"}"#,
        ),

        "/repos/invented/busy" | "/repos/invented/unreleased" => {
            ("200 OK", "", r#"{"name":"Dune","created_at":"2008-01-02"}"#)
        }
        "/repos/invented/busy/releases/latest" => ("429 Too Many Requests", "", ""),
        "/repos/invented/limited" => ("403 Forbidden", "", ""),
        "/invented/full/HEAD/CITATION.cff" => ("429 Too Many Requests", "", ""),

        "/w/api.php" if target.contains("ids=Q98000") => ("429 Too Many Requests", "", ""),
        "/10.5555/law" => (
            "200 OK",
            "",
            r#"{"type":"journal-article","title":["Reading Vale v. Dune"],"author":[{"family":"Fen","given":"Rui"}],"issued":{"date-parts":[[2025]]},"DOI":"10.5555/law"}"#,
        ),

        "/gists" if headers.contains("authorization: bearer lost-gist") => return request,
        "/api/deposit/depositions" if headers.contains("authorization: bearer partial-token") => (
            "201 Created",
            "",
            r#"{"id":78,"links":{"bucket":"https://sandbox.zenodo.org/api/files/bucket-78"}}"#,
        ),
        upload if upload.starts_with("/api/files/bucket-78/") => ("403 Forbidden", "", "{}"),
        "/api/deposit/depositions" if headers.contains("authorization: bearer invented-token") => (
            "201 Created",
            "",
            r#"{"id":77,"links":{"html":"https://zenodo.org/deposit/77","bucket":"https://zenodo.org/api/files/bucket-77"}}"#,
        ),
        "/api/deposit/depositions" => ("403 Forbidden", "", r#"{"status":403}"#),
        "/gists" if headers.contains("authorization: bearer wrong-audience") => (
            "201 Created",
            "",
            r#"{"html_url":"https://gist.github.com/invented/abc","public":true}"#,
        ),
        "/gists" if headers.contains("authorization: bearer leaked") => (
            "201 Created",
            "",
            r#"{"html_url":"https://leaked@gist.github.com/invented/abc?token=leaked","public":false}"#,
        ),
        "/gists" if headers.contains("authorization: bearer invented-gist-token") => (
            "201 Created",
            "",
            r#"{"id":"abc","html_url":"https://gist.github.com/invented/abc","public":false}"#,
        ),
        "/gists" => ("401 Unauthorized", "", r#"{"message":"Bad credentials"}"#),
        upload if upload.starts_with("/api/files/bucket-77/") => ("201 Created", "", r#"{"size":1}"#),
        "/10.5555/alias" => (
            "302 Found",
            "Location: https://api.datacite.org/10.5555/lanterns\r\n",
            "",
        ),
        "/api/records/1234566" => ("302 Found", "Location: /api/records/1234567\r\n", ""),
        "/10.5281/zenodo.1234566" => (
            "200 OK",
            "",
            r#"{"type":"software","title":"Lantern Kit","DOI":"10.5281/ZENODO.1234566"}"#,
        ),
        "/10.5555/unsafe" => ("302 Found", "Location: https://api.openalex.org/works/W42\r\n", ""),
        "/10.5555/again" => ("302 Found", "Location: https://api.crossref.org/10.5555/alias\r\n", ""),
        "/pypi/lantern-tower/json" => ("200 OK", "", &*Box::leak(" ".repeat(3 << 20).into_boxed_str())),
        "/rss/project/lantern-tower/releases.xml" => (
            "200 OK",
            "",
            "<rss><channel><title>Updates</title><item><title>2.0rc1</title></item><item><title>1.9</title></item></channel></rss>",
        ),
        "/pypi/lantern-tower/1.9/json" => ("200 OK", "", r#"{"info":{"name":"lantern-tower","version":"1.9"}}"#),
        "/pypi/lantern-kit/json" => ("200 OK", "", r#"{"info":{"name":"lantern-kit"}}"#),
        "/glowplot" => ("200 OK", "", r#"{"Package":"glowplot"}"#),
        "/@invented%2Flamp/latest" => ("200 OK", "", r#"{"name":"@invented/lamp"}"#),
        "/invented/lantern/HEAD/CITATION.cff" => ("200 OK", "", "title: Lantern Kit\n"),
        "/api/records/1234567" => ("200 OK", "", r#"{"metadata":{"title":"Lantern Kit"}}"#),
        "/10.5555/lanterns" => (
            "200 OK",
            "",
            r#"{"type":"journal-article","title":["The invented lantern trial"],"author":[{"family":"Fen","given":"Rui"}],"issued":{"date-parts":[[2025]]},"container-title":"Invented Signals","volume":"3","page":"1-9","DOI":"10.5555/lanterns"}"#,
        ),
        "/10.5555/group" => (
            "200 OK",
            "",
            r#"{"type":"journal-article","title":"Invented harbour","author":[{"literal":"Lantern and Beacon Group"}],"issued":{"date-parts":[[2025]]},"DOI":"10.5555/group"}"#,
        ),
        "/10.5555/family" => (
            "200 OK",
            "",
            r#"{"type":"journal-article","title":"Invented beacon study","author":[{"family":"Fen"}],"issued":{"date-parts":[[2025]]},"DOI":"10.5555/family"}"#,
        ),
        "/10.5555/beacon" => (
            "200 OK",
            "",
            r#"{"type":"journal-article","title":["Invented beacon study"],"author":[{"family":"Fen","given":"Rui"}],"issued":{"date-parts":[[2025]]},"container-title":"Invented Signals","volume":"3","page":"1-9","DOI":"10.5555/beacon"}"#,
        ),
        "/10.5555/range" => (
            "200 OK",
            "",
            r#"{"type":"journal-article","title":["Invented range"],"author":[{"family":"Fen","given":"Rui"}],"issued":{"date-parts":[[2025]]},"container-title":"Invented Signals","volume":"3","issue":"2","page":"345-358","DOI":"10.5555/range"}"#,
        ),
        "/10.5555/paused" => ("503 Service Unavailable", "", ""),
        "/api/query" if target.contains("2601.00003") => (
            "200 OK",
            "",
            r#"<feed><entry><id>https://arxiv.org/abs/2601.00003v3</id><title>Invented tides</title><author><name>Bo Vale</name></author></entry></feed>"#,
        ),
        "/api/query" if target.contains("2601.00005v2") => ("503 Service Unavailable", "", ""),
        "/api/query" if target.contains("2601.00005") => (
            "200 OK",
            "",
            r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><id>http://arxiv.org/abs/2601.00005v5</id><title>Invented tides</title><author><name>Bo Vale</name></author><published>2026-01-05T12:00:00Z</published></entry></feed>"#,
        ),
        "/api/query" if target.contains("2601.00001") => (
            "200 OK",
            "",
            r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><id>http://arxiv.org/abs/2601.00001v1</id><title>The invented beacon trial</title><author><name>Rui Fen</name></author><published>2026-01-05T12:00:00Z</published></entry></feed>"#,
        ),
        "/api/query" => (
            "200 OK",
            "",
            r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><id>http://arxiv.org/abs/9999.12345v2</id><title>Invented preprint</title><author><name>Bo Vale</name></author><published>2026-02-03T12:00:00Z</published></entry></feed>"#,
        ),
        "/api/books" if target.contains("ISBN%3A9780000000422") => (
            "200 OK",
            "",
            r#"{"ISBN:9780000000422":{"title":"Invented Lantern Atlas","authors":[{"name":"Rui Fen"}],"publishers":[{"name":"Invented Press"}],"publish_date":"2025"}}"#,
        ),
        "/works/W42" => (
            "200 OK",
            "",
            r#"{"id":"https://openalex.org/W42","title":"Invented open lanterns","type":"article","publication_date":"2026-04-02","primary_location":{"source":{"display_name":"Invented Lights","type":"journal"}},"authorships":[{"author":{"display_name":"Bo Vale"}}]}"#,
        ),
        "/works/https://doi.org/10.5555/lanterns" => (
            "200 OK",
            "",
            r#"{"id":"https://openalex.org/W1","doi":"https://doi.org/10.5555/lanterns","referenced_works":["https://openalex.org/W2","https://openalex.org/W2","invalid"]}"#,
        ),
        "/works" if target.contains("filter=referenced_works%3AW1") => (
            "200 OK",
            "",
            r#"{"meta":{"count":1},"results":[{"id":"https://openalex.org/W3"}]}"#,
        ),
        "/" if target.contains("has+mirrors") => (
            "200 OK",
            "",
            r#"{"results":[{"id":"https://openalex.org/W1","title":"Invented mirrors"},{"id":"https://openalex.org/W2","title":"Invented mirrors"}]}"#,
        ),
        "/" if target.contains("has+zzqxv") => ("200 OK", "", r#"{"results":[]}"#),
        "/" => (
            "200 OK",
            "",
            r#"{"results":[{"id":"https://openalex.org/W42","doi":"https://doi.org/10.5555/open-lanterns","title":"Invented open lanterns","type":"article","publication_date":"2026-04-02","cited_by_count":9,"primary_location":{"source":{"display_name":"Invented Lights","type":"journal"}},"best_oa_location":{"pdf_url":"https://example.invalid/lanterns.pdf"},"authorships":[{"author":{"display_name":"Bo Vale"}}]},{"id":"https://openalex.org/W43","title":"Invented open lanterns","type":"article","publication_date":"2019-01-02","cited_by_count":3,"primary_location":{"source":{"display_name":"Invented Lights","type":"journal"}},"authorships":[{"author":{"display_name":"Rui Fen"}}]},{"id":"https://openalex.org/W44","title":"Unrelated tides","cited_by_count":90000,"authorships":[{"author":{"display_name":"Mira Moss"}}]}]}"#,
        ),
        "/works" if target.contains("search=Invented+mirrors") => (
            "200 OK",
            "",
            r#"{"results":[{"id":"https://openalex.org/W1","title":"Invented mirrors","authorships":[{"author":{"display_name":"Rui Fen"}}]},{"id":"https://openalex.org/W2","title":"Invented mirrors","authorships":[{"author":{"display_name":"Rui Fen"}}]}]}"#,
        ),
        "/works" if target.contains("search=") => (
            "200 OK",
            "",
            r#"{"results":[{"id":"https://openalex.org/W42","doi":"https://doi.org/10.5555/open-lanterns","title":"Invented open lanterns","type":"article","publication_date":"2026-04-02","primary_location":{"source":{"display_name":"Invented Lights","type":"journal"}},"best_oa_location":{"pdf_url":"https://example.invalid/lanterns.pdf"},"authorships":[{"author":{"display_name":"Bo Vale"}}]}]}"#,
        ),
        "/api/books" if target.contains("ISBN%3A9780000000439") => ("503 Service Unavailable", "", ""),
        "/works" if target.contains("isbn%3A9780000000439") => ("200 OK", "", r#"{"message":{"items":[]}}"#),
        "/works" if target.contains("isbn%3A9780000000422") => (
            "200 OK",
            "",
            r#"{"message":{"items":[{"type":"book-chapter","title":["Invented first chapter"],"ISBN":["9780000000422"]},{"type":"monograph","title":["Invented Lantern Atlas"],"ISBN":["9780000000422"],"author":[{"family":"Fen"}],"issued":{"date-parts":[[2025]]}}]}}"#,
        ),
        "/lit/ctxp/v1/pubmed/" if target.contains("id=7654321") => ("503 Unavailable", "", ""),
        "/lit/ctxp/v1/pubmed/" if target.contains("id=4321123") => (
            "200 OK",
            "",
            r#"{"type":"article-journal","title":"Invented lantern use","PMID":"4321123","DOI":"10.5555/lantern-use","issued":{"date-parts":[[2025]]},"author":[{"family":"Vale","given":"Bo"}]}"#,
        ),
        // Like NCBI: a bare `application/json` is refused, a wildcard is served.
        "/lit/ctxp/v1/pubmed/" if headers.contains("accept: application/json, */*") => (
            "200 OK",
            "",
            r#"{"type":"article-journal","title":"Invented lantern use","PMID":"1234567","issued":{"date-parts":[[2025]]},"author":[{"family":"Vale","given":"Bo"}]}"#,
        ),
        "/lit/ctxp/v1/pubmed/" => ("406 Not Acceptable", "", ""),
        "/entrez/eutils/esummary.fcgi" => (
            "200 OK",
            "",
            r#"{"result":{"uids":["7654321"],"7654321":{"uid":"7654321","title":"Invented beacon study","pubdate":"2025 Jan 2","fulljournalname":"Invented Signals","authors":[{"name":"Vale A","authtype":"Author"},{"name":"de Fen WF Jr","authtype":"Author"}]}}}"#,
        ),
        "/works/10.5555/lanterns" => (
            "200 OK",
            "",
            r#"{"message":{"updated-by":[{"type":"retraction","DOI":"10.5555/notice"},{"type":"retraction","DOI":"10.5555/lanterns"},{"type":"correction","DOI":"10.5555/change"},{"type":"expression_of_concern"}]}}"#,
        ),
        "/works/10.5555/notice" => (
            "200 OK",
            "",
            r#"{"message":{"update-to":[{"type":"retraction","updated":{"DOI":"10.5555/lanterns"}}]}}"#,
        ),
        "/works/10.5555/rate" | "/10.5555/busy" => ("429 Too Many Requests", "", ""),
        "/works" if target.contains("query.bibliographic=Invented+shore") => (
            "200 OK",
            "",
            r#"{"message":{"items":[{"DOI":"10.5555/beacon","title":["Invented shore"],"issued":{"date-parts":[[2025]]}}]}}"#,
        ),
        "/works" if target.contains("query.bibliographic=Invented+marsh") => (
            "200 OK",
            "",
            r#"{"message":{"items":[{"DOI":"10.5555/beacon","title":["Invented marsh"],"issued":{"date-parts":[[2025]]},"author":[{"family":"Moss"}]}]}}"#,
        ),
        "/works" if target.contains("query.bibliographic=Invented+pause") => {
            ("429 Too Many Requests", "Retry-After: 120\r\n", "")
        }
        "/works" if target.contains("query.bibliographic=Invented+twins") => (
            "200 OK",
            "",
            r#"{"message":{"items":[
                {"DOI":"10.5555/moss","title":["Invented twins"],"issued":{"date-parts":[[2025]]},"author":[{"family":"Fen"},{"family":"Moss"}],"container-title":["Signal Studies"]},
                {"DOI":"10.5555/vale","title":["Invented twins"],"issued":{"date-parts":[[2025]]},"author":[{"family":"Fen"},{"family":"Vale"}],"container-title":["Lantern Studies"]},
                {"DOI":"10.5555/MOSS","title":["Invented twins"],"issued":{"date-parts":[[2025]]}}]}}"#,
        ),
        "/works" if target.contains("query.bibliographic=Invented+beacon") => (
            "200 OK",
            "",
            r#"{"message":{"items":[{"DOI":"10.5555/beacon","title":["Invented Beacon Study"],"author":[{"family":"Fen","given":"Rui"}],"issued":{"date-parts":[[2025]]}},{"DOI":"10.5555/other","title":["Invented beacon study"],"issued":{"date-parts":[[2019]]}}]}}"#,
        ),
        "/works" if target.contains("query.bibliographic=") => ("200 OK", "", r#"{"message":{"items":[]}}"#),
        "/api/handles/10.5555/lanterns" => ("200 OK", "", r#"{"responseCode":1}"#),
        "/v3.0/expanded-search/" if target.contains("10.5555%2Flanterns") => (
            "200 OK",
            "",
            r#"{"expanded-result":[{"orcid-id":"0000-0000-0000-0000","given-names":"Rui Lan","family-names":"Fen"}],"num-found":1}"#,
        ),
        "/v3.0/expanded-search/" => ("200 OK", "", r#"{"expanded-result":null,"num-found":0}"#),
        "/v2/10.5555/lanterns" if target.contains("email=reader%40example.org") => (
            "200 OK",
            "",
            r#"{
                "is_oa":true,
                "oa_status":"green",
                "best_oa_location":{"url":"https://example.invalid/lanterns","url_for_pdf":null,"license":"cc-by-nc","version":"publishedVersion"},
                "oa_locations":[
                    {"url":"https://example.invalid/lanterns","url_for_pdf":null},
                    {"url":"https://example.invalid/repository/lanterns","url_for_pdf":"https://example.invalid/lanterns.pdf","license":"cc-by","version":"acceptedVersion"},
                    {"url_for_pdf":"https://example.invalid/other.pdf"}
                ]
            }"#,
        ),
        "/v2/10.5555/gated" => (
            "200 OK",
            "",
            r#"{"is_oa":true,"oa_status":"bronze","best_oa_location":{"url":"https://example.invalid/gated","url_for_pdf":"https://example.invalid/gated.pdf","version":"publishedVersion"}}"#,
        ),
        "/lanterns.pdf" => (
            "200 OK",
            "Content-Type: application/pdf\r\n",
            "%PDF-1.4\ninvented lanterns\n%%EOF\n",
        ),
        "/gated.pdf" => ("200 OK", "Content-Type: text/html\r\n", "<html>Sign in to read</html>"),
        "/works/10.5555/okay" => ("200 OK", "", r#"{"message":{"type":"journal-article"}}"#),
        "/redirect" => ("302 Found", "Location: /alive\r\n", ""),
        "/alive" | "/get-only" if line.starts_with("GET ") => ("200 OK", "", ""),
        "/alive" => ("204 No Content", "", ""),
        "/get-only" => ("405 Method Not Allowed", "", ""),
        "/denied" => ("403 Forbidden", "", ""),
        "/wayback/available" if target.contains("missing") => (
            "200 OK",
            "",
            r#"{"archived_snapshots":{"closest":{"available":true,"url":"http://web.archive.org/web/20250102030405/https://example.invalid/missing"}}}"#,
        ),
        "/wayback/available" if target.contains("invalid-day") => (
            "200 OK",
            "",
            r#"{"archived_snapshots":{"closest":{"available":true,"url":"https://web.archive.org/web/20250229030405/https://example.invalid/invalid-day"}}}"#,
        ),
        "/wayback/available" if target.contains("existing") => (
            "200 OK",
            "",
            r#"{"archived_snapshots":{"closest":{"available":true,"status":"200","timestamp":"20250102030405","url":"http://web.archive.org/web/20250102030405/https://example.invalid/existing"}}}"#,
        ),
        "/wayback/available" => ("200 OK", "", r#"{"archived_snapshots":{}}"#),
        "/save/https://example.invalid/unsafe" => (
            "302 Found",
            "Location: https://invented@web.archive.org/web/20250102030405/https://example.invalid/unsafe\r\n",
            "",
        ),
        "/save/https://example.invalid/lost" => return request,
        "/save/https://example.invalid/pending" => ("202 Accepted", "", ""),
        path if path.starts_with("/save/") => (
            "302 Found",
            "Content-Location: https://web.archive.org/web/20250102030405/https://example.invalid/new\r\n",
            "",
        ),
        _ => ("404 Not Found", "", ""),
    };
    // The client never reads a response body for HEAD.
    let reply = if line.starts_with("HEAD ") { "" } else { reply };
    send_reply(socket, status, extra, reply);
    request
}

fn send_reply(socket: &mut Vec<u8>, status: &str, extra: &str, reply: &str) {
    write!(
        socket,
        "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{reply}",
        reply.len()
    )
    .unwrap();
}

#[test]
fn an_isbn_returns_the_book_with_the_exact_isbn() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let result = dispatch(&engine, Method::Lookup, json!({"identifier":"ISBN 978-0-0000-0042-2"}));
    assert_eq!(result["record"]["title"], "Invented Lantern Atlas");
    assert_eq!(result["record"]["ISBN"], "9780000000422");
    assert_eq!(
        server.requests.lock().unwrap()[0].line,
        "GET /api/books?bibkeys=ISBN%3A9780000000422&jscmd=data&format=json HTTP/1.1\r\n"
    );
}

#[test]
fn a_book_service_that_did_not_answer_is_not_a_missing_book() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let request = json!({"identifier":"9780000000439"});
    let error = engine
        .dispatch(Method::Lookup, &request, &Cancellation::default())
        .unwrap_err();
    assert_eq!(error.reason, Some(ErrorReason::OnlineService));
}

#[test]
fn a_zenodo_doi_for_all_versions_keeps_its_own_record() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let result = dispatch(&engine, Method::Lookup, json!({"identifier":"10.5281/zenodo.1234566"}));
    assert_eq!(result["record"]["DOI"], "10.5281/zenodo.1234566");
    assert_eq!(result["record"]["title"], "Lantern Kit");
}

#[test]
fn return_saves_and_cites_the_reviewed_addition_and_offers_undo() {
    use crate::picker::{PickerOpening, PickerSession, read_format};
    use ibis_core::contract::{Language, picker::*};

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    std::fs::write(&path, "").unwrap();
    let owner = crate::settings::Owner::open(folder.path().join("settings.json"));
    let scope = read_format(&owner, None, None).unwrap();
    let mut session = PickerSession::default();
    let opening = PickerOpening::default();
    session.open(&engine, opening, scope, Vec::new(), Language::English, None);
    let mut act = |intent| session.act(&engine, intent).unwrap();
    let shown = act(PickerIntent::AddReference {
        sends: None,
        text: "10.5555/lanterns".into(),
    });
    assert!(shown.screen.empty.is_none());
    assert!(matches!(shown.screen.enter_action, Some(PickerEnterAction::Deliver)));
    let review = act(PickerIntent::LookupBibtex {
        path: path.to_string_lossy().into_owned(),
    });
    assert!(matches!(
        review.screen.enter_action,
        Some(PickerEnterAction::ConfirmAddition)
    ));
    assert!(review.screen.empty.is_none());
    let addition = review.screen.addition.as_ref().unwrap().review.as_ref().unwrap();
    assert!(!addition.save_label.is_empty());
    assert!(std::fs::read_to_string(&path).unwrap().is_empty());

    // Clicking a reference is about that reference, not about the addition beside it.
    let clicked = act(PickerIntent::Enter {
        press: None,
        shown: None,
        variant: Default::default(),
        copy: false,
        seen: None,
        clicked: review.highlight.clone(),
        page: None,
        run_action: true,
    });
    assert!(clicked.screen.addition.is_some());

    let saved = act(PickerIntent::Enter {
        press: None,
        shown: Some(clicked.revision),
        variant: Default::default(),
        copy: false,
        seen: review.highlight,
        clicked: None,
        page: None,
        run_action: true,
    });
    assert_eq!(
        saved.deliver.unwrap().ticket,
        saved.screen.preview.as_ref().unwrap().ticket
    );
    assert!(saved.screen.addition.is_none());
    assert!(matches!(saved.screen.enter_action, Some(PickerEnterAction::Deliver)));
    assert_eq!(saved.screen.notice.unwrap().command, Some(PickerActionId::UndoLookup));
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("invented lantern trial")
    );
    act(PickerIntent::Online {
        command: PickerActionId::UndoLookup,
        sends: None,
    });
    assert!(std::fs::read_to_string(&path).unwrap().is_empty());
}

/// A looked-up paper in front of an open `.bib`: one card, one Return, one Undo.
#[test]
fn a_new_paper_is_saved_and_cited_by_one_return_as_the_card_showed_it() {
    use crate::citations::SessionId;
    use crate::picker::{PickerOpening, PickerSession, read_format};
    use ibis_core::contract::{Language, LibraryKind, picker::*};

    for (format, cited) in [("apa", "(Fen, 2025)"), ("pandoc", "[@fen2025invented]")] {
        let server = Server::new();
        let folder = tempfile::tempdir().unwrap();
        let engine = server.engine(folder.path(), true);
        let path = folder.path().join("invented.bib");
        let before = "@book{elsewhere, title={Invented Place}}\n";
        std::fs::write(&path, before).unwrap();
        engine.open_file(&path, &Cancellation::default()).unwrap();
        let owner = crate::settings::Owner::open(folder.path().join("settings.json"));
        let opening = || {
            let mut opening = PickerOpening::default();
            opening.library = Some(PickerLibrary {
                name: "Invented references".into(),
                kind: LibraryKind::File,
                condition: PickerLibraryCondition::Ready,
                file: Some(path.to_string_lossy().into_owned()),
            });
            opening
        };
        let mut scope = read_format(&owner, None, None).unwrap();
        scope.format = Some(format.into());
        let mut session = PickerSession::default();
        session.open(&engine, opening(), scope.clone(), Vec::new(), Language::English, None);
        let enter = |shown: &PickerState, clicked: Option<ItemRef>| PickerIntent::Enter {
            press: None,
            shown: Some(shown.revision),
            variant: Default::default(),
            copy: false,
            seen: shown.highlight.clone(),
            run_action: clicked.is_none(),
            clicked,
            page: None,
        };
        let look_up = || PickerIntent::AddReference {
            sends: None,
            text: "10.5555/lanterns".into(),
        };
        let shown = session.act(&engine, look_up()).unwrap();
        let screen = &shown.screen;
        let addition = screen.addition.as_ref().unwrap();
        let review = addition.review.as_ref().unwrap();
        assert!(matches!(screen.enter_action, Some(PickerEnterAction::ConfirmAddition)));
        assert_eq!(review.cite_label.as_deref(), Some("Save and Copy"), "{format}");
        let on_shelf = screen.preview.as_ref().map(|preview| preview.text.as_str());
        let to_come = screen.shown_preview.as_ref().map(|shown| shown.text.as_str());
        assert_eq!(on_shelf.or(to_come), Some(cited));
        // The other place stays on offer; the reviewed one is on screen.
        let places: Vec<_> = addition.destinations.iter().map(|action| action.id).collect();
        assert_eq!(places, [PickerActionId::AddLookupZotero]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

        // A key that no file has yet can't leave the picker any other way.
        if format == "pandoc" {
            assert!(screen.preview.is_none());
            let clicked = session.act(&engine, enter(&shown, shown.highlight.clone())).unwrap();
            assert!(clicked.deliver.is_none());
            let drag = PickerDragRequest {
                item: None,
                revision: clicked.revision,
            };
            assert!(session.drag(&engine, drag).is_err());
        }

        // Cancel goes back to the result, which can be cited without saving it.
        let cancelled = session.act(&engine, PickerIntent::CancelLookupPreview).unwrap();
        assert!(cancelled.screen.addition.unwrap().review.is_none());
        assert_eq!(cancelled.screen.preview.unwrap().text, "(Fen, 2025)");
        // A Return on the card that arrives after Cancel neither saves nor cites.
        assert!(session.act(&engine, enter(&shown, None)).unwrap().deliver.is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

        let shown = session.act(&engine, look_up()).unwrap();
        let saved = session.act(&engine, enter(&shown, None)).unwrap();
        let preview = saved.screen.preview.as_ref().unwrap();
        assert_eq!(preview.text, cited);
        let delivery = saved.deliver.as_ref().unwrap();
        assert_eq!(delivery.ticket, preview.ticket);
        let item = saved.highlight.as_ref().unwrap();
        assert_eq!(item.library, ibis_sources::library_id(&path.canonicalize().unwrap()));
        let prepared = engine
            .citations()
            .prepared(SessionId::PICKER, &delivery.ticket, &delivery.content_hash)
            .unwrap();
        assert_eq!(prepared.items(), std::slice::from_ref(item));
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.starts_with(before) && after.contains("fen2025invented"));
        // A second press on the card's screen does nothing more.
        assert!(session.act(&engine, enter(&shown, None)).unwrap().deliver.is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), after);

        // The picker closed with the delivery, which is recorded first. The next opening offers Undo.
        session.delivered();
        session.delivered();
        session.act(&engine, PickerIntent::Type { query: "".into() }).unwrap();
        let next = session.open(&engine, opening(), scope, Vec::new(), Language::English, None);
        assert_eq!(next.screen.notice.unwrap().command, Some(PickerActionId::UndoLookup));
        let undo = PickerIntent::Online {
            command: PickerActionId::UndoLookup,
            sends: None,
        };
        // The paper leaves the library, and no earlier step puts it back in the citation.
        let words = PickerIntent::Type {
            query: "fen 2025".into(),
        };
        session.act(&engine, words).unwrap();
        let add = PickerIntent::Add {
            shown: None,
            details: None,
        };
        let staged = session.act(&engine, add).unwrap();
        assert!(staged.citation[0].added);
        let remove = PickerIntent::Remove {
            item: staged.citation[0].row.id.clone(),
            occurrence: None,
        };
        assert!(session.act(&engine, remove).unwrap().can_undo);
        session.act(&engine, undo).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        let state = session.act(&engine, PickerIntent::Undo).unwrap();
        assert!(state.citation.iter().all(|entry| !entry.added));
    }
}

/// Text from another app, or Add Reference: what leaves shows first, and one press sends it.
fn press_lookup(state: &ibis_core::contract::picker::PickerState) -> ibis_core::contract::picker::PickerIntent {
    let action = state
        .screen
        .actions
        .iter()
        .find(|action| action.id == ibis_core::contract::picker::PickerActionId::LookupOnline)
        .unwrap();
    *action.intent.clone().unwrap()
}

#[test]
fn text_from_elsewhere_waits_for_a_picker_press_even_for_identifiers() {
    use ibis_core::contract::picker::*;

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    std::fs::write(&path, "@book{mirrors, title={Invented mirrors of the quay}}\n").unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let open = || over_a_file(&path, |_| {}, &engine);
    let asked = || std::mem::take(&mut *server.requests.lock().unwrap());
    let look_up = |text: &str| PickerIntent::LookupText { text: text.into() };
    // A paper here matches too: it shows, and the message holds the line and the button.
    let mut session = open();
    let shown = session.act(&engine, look_up("Invented mirrors")).unwrap();
    assert!(shown.highlight.is_some() && shown.screen.empty.is_none());
    let notice = shown.screen.notice.as_ref().unwrap();
    assert_eq!(
        crate::catalogue::unmarked(&notice.text),
        "Looking it up online sends “Invented mirrors” to OpenAlex."
    );
    assert_eq!(notice.command, Some(PickerActionId::LookupOnline));
    assert!(asked().is_empty());
    let found = session.act(&engine, press_lookup(&shown)).unwrap();
    assert_eq!(found.screen.sections[0].rows[0].title, "Invented mirrors");
    assert!(!asked().is_empty());

    // Nothing here matches. Only the footer says what leaves.
    let mut session = open();
    let private = "zzqxv herons in:Secret";
    let shown = session.act(&engine, look_up(private)).unwrap();
    assert!(shown.screen.notice.is_none());
    let detail = crate::catalogue::unmarked(&shown.screen.lookup_line.unwrap());
    assert_eq!(detail, "Sends only “zzqxv herons” to OpenAlex.");
    assert!(asked().is_empty());
    // Another request from outside cannot press the button.
    let repeated = session.act(&engine, look_up(private)).unwrap();
    assert!(asked().is_empty());
    session.act(&engine, press_lookup(&repeated)).unwrap();
    let sent = asked();
    assert!(!sent.is_empty() && !format!("{sent:?}").contains("Secret"), "{sent:?}");

    // Addresses and identifiers wait too. An entry is read here.
    let page = "https://example.org/a?token=quiet#my-note";
    let shown = session.act(&engine, look_up(page)).unwrap();
    let detail = crate::catalogue::unmarked(shown.screen.lookup_line.as_ref().unwrap());
    assert!(
        detail == "Sends only “https://example.org/a?token=quiet” to example.org.",
        "{detail}"
    );
    assert!(asked().is_empty());
    let identifier = "10.5555/lanterns";
    session.act(&engine, look_up(identifier)).unwrap();
    assert!(asked().is_empty());
    session.act(&engine, look_up(identifier)).unwrap();
    assert!(asked().is_empty());
    session.act(&engine, press_lookup(&shown)).unwrap();
    assert!(asked().is_empty(), "a press on the old address cannot send the DOI");
    let waiting = session
        .act(
            &engine,
            PickerIntent::Online {
                command: PickerActionId::LookupOnline,
                sends: None,
            },
        )
        .unwrap();
    assert!(asked().is_empty(), "an outside identifier waits for its own disclosure");
    let doi = session.act(&engine, press_lookup(&waiting)).unwrap();
    assert!(doi.screen.addition.is_some() && !asked().is_empty());
    let entry = session
        .act(&engine, look_up("@book{atlas, title={Invented Atlas}}"))
        .unwrap();
    assert!(entry.screen.addition.is_some() && asked().is_empty());
}

#[test]
fn the_lookup_row_sends_only_on_its_own_screen() {
    use ibis_core::contract::picker::*;

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    std::fs::write(&path, "@book{mirrors, title={Invented mirrors}}\n").unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let mut picker = over_a_file(&path, |_| {}, &engine);
    let words = |query: &str| PickerIntent::Type { query: query.into() };
    let press = |state: &PickerState, clicked| PickerIntent::Enter {
        press: None,
        shown: Some(state.revision),
        seen: state.highlight.clone(),
        variant: Default::default(),
        copy: false,
        clicked,
        page: None,
        run_action: true,
    };
    let before = picker.act(&engine, words("mirrors zzqxv")).unwrap();
    let current = picker.act(&engine, words("mirrors zzqyy")).unwrap();
    assert!(current.screen.lookup_line.is_some());
    picker.act(&engine, press(&before, None)).unwrap();
    let paper = picker
        .act(
            &engine,
            PickerIntent::Move {
                step: -1,
                shown: Some(current.revision),
            },
        )
        .unwrap();
    assert!(paper.screen.preview.is_some() && paper.screen.lookup_line.is_none());
    let marked = picker.act(&engine, press(&paper, current.highlight)).unwrap();
    assert!(marked.screen.lookup_line.is_some());
    assert!(server.requests.lock().unwrap().is_empty());
    let result = picker.act(&engine, press(&marked, None)).unwrap();
    assert!(result.deliver.is_none());
    let sent = std::mem::take(&mut *server.requests.lock().unwrap());
    assert!(format!("{sent:?}").contains("zzqyy") && !format!("{sent:?}").contains("zzqxv"));
    picker.act(&engine, press(&marked, None)).unwrap();
    assert!(server.requests.lock().unwrap().is_empty());

    std::fs::write(
        folder.path().join("settings.json"),
        r#"{"online_actions":true,"online_services":["pubmed"]}"#,
    )
    .unwrap();
    let unavailable = picker.act(&engine, words("mirrors zzqxv")).unwrap();
    assert!(unavailable.screen.lookup_line.is_none());
    assert!(
        unavailable
            .screen
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .all(|row| row.command != Some(PickerActionId::LookupOnline))
    );
}

/// Asking again counts only when the screen showed the line for that very text.
#[test]
fn a_lookup_goes_only_after_its_own_line_was_on_screen() {
    use ibis_core::contract::picker::*;

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    std::fs::write(&path, "@book{mirrors, title={Invented mirrors of the quay}}\n").unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let asked = || !std::mem::take(&mut *server.requests.lock().unwrap()).is_empty();
    let look_up = |text: &str| PickerIntent::AddReference {
        sends: None,
        text: text.into(),
    };
    let press = |state: &PickerState| PickerIntent::AddReference {
        text: state.query.clone(),
        sends: state.screen.lookup_sends.clone(),
    };
    let says = |state: &PickerState, text: &str| {
        let notice = state.screen.notice.as_ref();
        notice.is_some_and(|notice| {
            crate::catalogue::unmarked(&notice.text).ends_with(&format!("sends “{text}” to OpenAlex."))
        })
    };

    // The library is still opening, and that is what the message says.
    let loading = |opening: &mut crate::picker::PickerOpening| {
        opening.library.as_mut().unwrap().condition = PickerLibraryCondition::Loading;
    };
    let mut session = over_a_file(&path, loading, &engine);
    for _ in 0..2 {
        let state = session.act(&engine, look_up("Invented mirrors")).unwrap();
        assert!(!says(&state, "Invented mirrors"));
        assert!(!asked());
    }

    // A library that couldn't be read again has a message too. The line stands before it.
    let failed = |opening: &mut crate::picker::PickerOpening| {
        let cause = PickerProblemKind::LibraryRefreshFailed;
        opening.problem = Some(PickerStatus {
            kind: cause.kind(),
            cause,
            subject: None,
            text: "Zotero closed".into(),
            fix: None,
            item: None,
            occurrence: None,
        });
    };
    let mut session = over_a_file(&path, failed, &engine);
    let state = session.act(&engine, look_up("Invented mirrors")).unwrap();
    assert!(says(&state, "Invented mirrors"));
    let state = session.act(&engine, PickerIntent::DismissOnlineResult).unwrap();
    assert_eq!(state.screen.notice.unwrap().text, "Zotero closed");
    session.act(&engine, look_up("Invented mirrors")).unwrap();
    assert!(!asked(), "the line was put away");

    // A command of that name stands where the card would. Add Reference shows the line first.
    let mut session = over_a_file(&path, |_| {}, &engine);
    let state = session
        .act(
            &engine,
            PickerIntent::Type {
                query: "settings".into(),
            },
        )
        .unwrap();
    assert!(state.screen.empty.is_none());
    assert!(matches!(state.screen.enter_action, Some(PickerEnterAction::RunPalette)));
    let state = session.act(&engine, look_up("settings")).unwrap();
    let line = state.screen.lookup_line.as_ref().unwrap();
    assert!(
        crate::catalogue::unmarked(line) == "Sends only “settings” to OpenAlex.",
        "{line}"
    );
    assert!(!asked());
    session.act(&engine, press(&state)).unwrap();
    assert!(asked());

    // The text grew before the picker drew it: a press on the older card sends nothing yet.
    let mut session = over_a_file(&path, |_| {}, &engine);
    let mut typed = |text: &str| session.act(&engine, PickerIntent::Type { query: text.into() }).unwrap();
    let lookup = |state: PickerState| {
        let mut actions = state.screen.actions.into_iter();
        actions
            .find(|action| action.id == PickerActionId::LookupOnline)
            .unwrap()
    };
    let older = typed("zzqxv herons");
    let text = "zzqxv herons nesting";
    typed(text);
    let add = PickerIntent::AddReference {
        text: text.into(),
        sends: older.screen.lookup_sends.clone(),
    };
    let state = session.act(&engine, add).unwrap();
    assert!(!asked());
    assert_eq!(state.screen.lookup_sends, crate::online::sent(text));
    let state = session.act(&engine, *lookup(older).intent.unwrap()).unwrap();
    assert!(!asked());
    let now = lookup(state);
    session.act(&engine, *now.intent.unwrap()).unwrap();
    assert!(asked());

    // Commands covers the search. A key for the lookup sends neither, not even an identifier.
    let mut session = over_a_file(&path, |_| {}, &engine);
    let doi = PickerIntent::Type {
        query: "10.5555/lanterns".into(),
    };
    let shown = session.act(&engine, doi).unwrap();
    session
        .act(&engine, PickerIntent::OpenPalette { target: None })
        .unwrap();
    for sends in [None, crate::online::sent(&shown.query)] {
        let key = PickerIntent::Online {
            command: PickerActionId::LookupOnline,
            sends,
        };
        session.act(&engine, key).unwrap();
        assert!(!asked());
    }

    // What went out once is forgotten when the search changes: it shows again first.
    let mut session = over_a_file(&path, |_| {}, &engine);
    let state = session.act(&engine, look_up("zzqxv herons")).unwrap();
    session.act(&engine, press(&state)).unwrap();
    assert!(asked());
    session
        .act(&engine, PickerIntent::Type { query: "quay".into() })
        .unwrap();
    session.act(&engine, look_up("zzqxv herons")).unwrap();
    assert!(!asked());

    // Another text typed in Commands is not what the line was about.
    let mut session = over_a_file(&path, |_| {}, &engine);
    session.act(&engine, look_up("Invented mirrors")).unwrap();
    session
        .act(&engine, PickerIntent::OpenPalette { target: None })
        .unwrap();
    let other = "mirrors of the quay";
    session
        .act(&engine, PickerIntent::Type { query: other.into() })
        .unwrap();
    let state = session.act(&engine, look_up(other)).unwrap();
    assert!(says(&state, "mirrors quay") && !asked());
    session.act(&engine, press(&state)).unwrap();
    assert!(asked());
}

/// A picker over the .bib file at `path`, its opening changed by `change`.
fn over_a_file(
    path: &std::path::Path,
    change: impl Fn(&mut crate::picker::PickerOpening),
    engine: &Engine,
) -> crate::picker::PickerSession {
    use ibis_core::contract::{Language, LibraryKind, picker::*};

    let mut opening = crate::picker::PickerOpening::default();
    opening.library = Some(PickerLibrary {
        name: "Invented references".into(),
        kind: LibraryKind::File,
        condition: PickerLibraryCondition::Ready,
        file: Some(path.to_string_lossy().into_owned()),
    });
    change(&mut opening);
    let owner = crate::settings::Owner::open(path.with_file_name("settings.json"));
    let scope = crate::picker::read_format(&owner, None, None).unwrap();
    let mut session = crate::picker::PickerSession::default();
    session.open(engine, opening, scope, Vec::new(), Language::English, None);
    session
}

/// The file changed under the card: nothing is written or cited until the new card is seen.
#[test]
fn a_card_that_is_out_of_date_is_shown_again_before_anything_is_saved() {
    use crate::picker::{PickerOpening, PickerSession, read_format};
    use ibis_core::contract::{Language, LibraryKind, picker::*};

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    std::fs::write(&path, "@book{elsewhere, title={Invented Place}}\n").unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let owner = crate::settings::Owner::open(folder.path().join("settings.json"));
    let mut opening = PickerOpening::default();
    opening.library = Some(PickerLibrary {
        name: "Invented references".into(),
        kind: LibraryKind::File,
        condition: PickerLibraryCondition::Ready,
        file: Some(path.to_string_lossy().into_owned()),
    });
    let mut scope = read_format(&owner, None, None).unwrap();
    scope.format = Some("pandoc".into());
    let mut session = PickerSession::default();
    session.open(&engine, opening, scope, Vec::new(), Language::English, None);
    let shown = session
        .act(
            &engine,
            PickerIntent::AddReference {
                sends: None,
                text: "10.5555/lanterns".into(),
            },
        )
        .unwrap();
    let taken = "@book{elsewhere, title={Invented Place}}\n@book{fen2025invented, title={Another}}\n";
    std::fs::write(&path, taken).unwrap();
    let enter = |shown: &PickerState| PickerIntent::Enter {
        press: None,
        shown: Some(shown.revision),
        variant: Default::default(),
        copy: false,
        seen: shown.highlight.clone(),
        clicked: None,
        page: None,
        run_action: true,
    };
    let again = session.act(&engine, enter(&shown)).unwrap();
    assert!(again.deliver.is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), taken);
    let new_key = again.screen.shown_preview.as_ref().unwrap().text.clone();
    assert_ne!(new_key, "[@fen2025invented]");
    let saved = session.act(&engine, enter(&again)).unwrap();
    assert!(saved.deliver.is_some());
    assert_eq!(saved.screen.preview.unwrap().text, new_key);
}

#[test]
fn a_lookup_result_uses_the_regular_citation_ticket_and_can_supply_word_fields() {
    use crate::citations::SessionId;
    use crate::picker::{PickerOpening, read_format, session::PickerSession};
    use ibis_core::contract::{Language, LibraryKind, picker::*};

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    let before = "@book{elsewhere, title={Invented Place}}\n";
    std::fs::write(&path, before).unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let owner = crate::settings::Owner::open(folder.path().join("settings.json"));
    let mut opening = PickerOpening::default();
    opening.library = Some(PickerLibrary {
        name: "Invented references".into(),
        kind: LibraryKind::File,
        condition: PickerLibraryCondition::Ready,
        file: Some(path.to_string_lossy().into_owned()),
    });
    let mut session = PickerSession::default();
    let scope = read_format(&owner, None, None).unwrap();
    session.open(&engine, opening, scope, Vec::new(), Language::English, None);
    session
        .act(
            &engine,
            PickerIntent::Type {
                query: "10.5555/lanterns".into(),
            },
        )
        .unwrap();
    let shown = session
        .act(
            &engine,
            PickerIntent::Online {
                command: PickerActionId::LookupOnline,
                sends: None,
            },
        )
        .unwrap();
    // A work the person doesn't have says so before they think of adding it.
    assert_eq!(
        shown.screen.sections[0].title.as_deref(),
        Some("Not in your libraries yet")
    );
    let review = shown.screen.addition.unwrap().review.unwrap();
    let preview = shown.screen.preview.unwrap();
    assert_eq!(preview.text, "(Fen, 2025)");
    let checked = engine
        .citations()
        .commit(SessionId::PICKER, &preview.ticket, &preview.content_hash)
        .unwrap();
    let guard = checked.check(&engine).unwrap();
    assert_eq!(guard.content().text, "(Fen, 2025)");
    assert!(guard.content().html.is_none(), "a plain citation goes as plain text");
    drop(guard);
    let word = checked.citation().word_citation().unwrap();
    let fields = dispatch(
        &engine,
        Method::Fields,
        json!({
            "app": "word", "style": word.style,
            "fields": [{"id":"one", "set":{"resolved-citation":word.references}}]
        }),
    );
    assert_eq!(fields["outcome"], "refreshed", "{fields}");
    assert_eq!(fields["edits"][0]["text"], preview.text);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    assert!(review.contents.contains("invented lantern trial"));
    let saved = session
        .act(
            &engine,
            PickerIntent::ConfirmLookup {
                confirm: review.confirm,
            },
        )
        .unwrap();
    assert_eq!(saved.screen.notice.unwrap().command, Some(PickerActionId::UndoLookup));
    let saved_item = saved.highlight.unwrap();
    assert_eq!(
        saved_item.library,
        ibis_sources::library_id(&path.canonicalize().unwrap())
    );
    assert_eq!(saved.screen.preview.unwrap().text, "(Fen, 2025)");
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("invented lantern trial")
    );
    // Looked up again, the work is already held: the result says where, and offers it to cite, not to add.
    let again = session
        .act(
            &engine,
            PickerIntent::AddReference {
                sends: None,
                text: "10.5555/lanterns".into(),
            },
        )
        .unwrap();
    assert_eq!(
        again.screen.sections[0].title.as_deref(),
        Some("Already in \u{2068}Invented references\u{2069}")
    );
    assert_eq!(again.screen.sections[0].rows[0].id, saved_item);
    let duplicate = again.screen.addition.unwrap();
    assert_eq!(duplicate.existing, Some(saved_item));
    assert!(duplicate.destinations.is_empty() && duplicate.review.is_none());
    session
        .act(
            &engine,
            PickerIntent::Online {
                command: PickerActionId::UndoLookup,
                sends: None,
            },
        )
        .unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

fn dispatch(engine: &Engine, method: Method, params: Value) -> Value {
    engine.dispatch(method, &params, &Cancellation::default()).unwrap().data
}

#[test]
fn every_online_action_refuses_before_contacting_a_server_when_online_actions_are_off() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    // Additions and their undo stay on this computer, so none is here.
    for (method, params) in [
        (Method::Lookup, json!({"identifier":"10.5555/lanterns"})),
        (Method::Lookup, json!({"identifier":"pypi:lantern-kit"})),
        (Method::Lookup, json!({"identifier":"github:invented/lantern"})),
        (Method::Lookup, json!({"identifier":"zenodo:1234567"})),
        (
            Method::RetractionCheck,
            json!({"target":{"scope":"one","value":"10.5555/lanterns"}}),
        ),
        (
            Method::DeadLinkCheck,
            json!({"target":{"scope":"one","value":server.url("alive")}}),
        ),
        (
            Method::ArchiveLink,
            json!({"url":"https://example.invalid/new","save":true}),
        ),
        (
            Method::OpenAccess,
            json!({"target":{"scope":"one","value":"10.5555/lanterns"}}),
        ),
        (Method::SuggestNames, json!({"target":{"scope":"library"}})),
        (
            Method::NewWorks,
            json!({"document":folder.path().join("draft.md"),"since":"2026-01-31"}),
        ),
    ] {
        let error = engine.dispatch(method, &params, &Cancellation::default()).unwrap_err();
        assert_eq!(error.reason, Some(ErrorReason::OnlineActionsOff), "{method:?}");
    }
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn add_reference_imports_structured_text_without_enabling_online_actions() {
    use ibis_core::contract::picker::PickerIntent;

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let path = folder.path().join("invented.bib");
    std::fs::write(&path, "").unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let mut picker = over_a_file(&path, |_| {}, &engine);
    for text in [
        "@book{atlas,title={Invented Atlas}}",
        "TY  - JOUR\r\nTI  - Invented Atlas\r\nAU  - Vale, Ada\r\nER  -",
    ] {
        let state = picker
            .act(
                &engine,
                PickerIntent::AddReference {
                    sends: None,
                    text: text.into(),
                },
            )
            .unwrap();
        assert!(state.screen.addition.unwrap().citation.contains("Invented Atlas"));
        assert!(state.screen.lookup_line.is_none());
        assert!(!engine.online_actions_enabled());
    }
    let words = PickerIntent::AddReference {
        sends: None,
        text: "Invented Atlas".into(),
    };
    let asked = picker.act(&engine, words).unwrap();
    assert_eq!(
        asked.screen.notice.unwrap().command,
        Some(ibis_core::contract::picker::PickerActionId::EnableOnlineLookup)
    );
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn a_pasted_reference_or_cff_file_is_looked_up_while_online_actions_is_off() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let cff = folder.path().join("CITATION.cff");
    std::fs::write(&cff, "title: Lantern Kit\nversion: 1\n").unwrap();
    for params in [
        json!({ "cff": cff }),
        json!({ "identifier": "@book{vale2024, title={Invented Lanterns}, author={Vale, Ann}, year={2024}}" }),
    ] {
        let found = dispatch(&engine, Method::Lookup, params);
        assert!(
            found["citation"].as_str().is_some_and(|text| text.contains("Lantern")),
            "{found}"
        );
    }
    // A path sent as text opens nothing.
    assert!(
        engine
            .dispatch(Method::Lookup, &json!({ "identifier": cff }), &Cancellation::default())
            .is_err()
    );
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn a_service_switched_off_is_never_contacted_while_online_actions_is_on() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    std::fs::write(
        folder.path().join("settings.json"),
        r#"{"online_actions":true,"online_services":["unpaywall"]}"#,
    )
    .unwrap();
    for (method, params) in [
        (Method::Lookup, json!({"identifier":"10.5555/lanterns"})),
        (Method::Lookup, json!({"identifier":"Invented lanterns at dusk"})),
        (
            Method::RetractionCheck,
            json!({"target":{"scope":"one","value":"10.5555/lanterns"}}),
        ),
        (
            Method::DeadLinkCheck,
            json!({"target":{"scope":"one","value":server.url("alive")}}),
        ),
        (Method::ArchiveLink, json!({"url":"https://example.invalid/new"})),
        (
            Method::Lookup,
            json!({"identifier":"https://web.archive.org/web/20240229010203/https://atlas.example/10.5555/a+b"}),
        ),
        (Method::SuggestNames, json!({"target":{"scope":"library"}})),
        (
            Method::NewWorks,
            json!({"document":folder.path().join("draft.md"),"since":"2026-01-31"}),
        ),
    ] {
        let error = engine.dispatch(method, &params, &Cancellation::default()).unwrap_err();
        assert_eq!(error.reason, Some(ErrorReason::OnlineServiceOff), "{method:?}");
    }
    // Unpaywall is on but has no email: the email is what is missing.
    let error = engine
        .dispatch(
            Method::OpenAccess,
            &json!({"target":{"scope":"one","value":"10.5555/lanterns"}}),
            &Cancellation::default(),
        )
        .unwrap_err();
    assert_eq!(error.reason, Some(ErrorReason::UnpaywallEmailMissing));
    // Identifier checks still run here, without going online.
    let path = folder.path().join("invented.bib");
    std::fs::write(
        &path,
        "@article{gone2024, title={Gone}, year={2024}, doi={10.5555/gone}}\n",
    )
    .unwrap();
    let review = dispatch(
        &engine,
        Method::CheckIdentifiers,
        json!({"target":{"scope":"bib","path":path}}),
    );
    assert_eq!(review["online"], false);
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn lookup_returns_a_citation_and_only_sends_the_identifier_then_can_add_locally() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    let before = "% Invented library\r\n@book{elsewhere, title={Another lantern}}\r\n";
    std::fs::write(&path, before).unwrap();
    let doi = dispatch(
        &engine,
        Method::Lookup,
        json!({"identifier":"https://doi.org/10.5555/lanterns?discard=invented"}),
    );
    assert!(doi["citation"].as_str().unwrap().contains("The invented lantern trial"));
    assert_eq!(doi["record"]["id"], "10.5555/lanterns");
    let pmid = dispatch(&engine, Method::Lookup, json!({"identifier":"pmid:1234567"}));
    assert_eq!(pmid["record"]["id"], "pmid:1234567");
    let arxiv = dispatch(&engine, Method::Lookup, json!({"identifier":"arxiv:9999.12345"}));
    assert_eq!(arxiv["record"]["id"], "10.48550/arxiv.9999.12345");
    let add = json!({"destination":{"kind":"bibtex","path":path},"record":doi["record"]});
    let added = confirm(&server, &engine, add.clone());
    let after = std::fs::read_to_string(&path).unwrap();
    assert!(after.starts_with(before));
    assert!(after.contains(&format!("@article{{{},\r\n", added["key"].as_str().unwrap())));
    let existing = dispatch(&engine, Method::AddLookup, add);
    assert_eq!(existing["destination"], "existing");
    assert_eq!(existing["record"]["citation_keys"][0]["value"], added["key"]);
    // Adding asked Crossref about the DOI, and search flags the retraction.
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let hits = dispatch(&engine, Method::Search, json!({"query":"invented lantern trial"}));
    assert_eq!(hits["hits"][0]["updates"][0]["kind"], "retracted");
    dispatch(&engine, Method::UndoLookup, json!({"undo":added["undo"]}));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    // Zotero takes additions through its desktop API, which needs Zotero open.
    let refused = engine
        .dispatch(
            Method::AddLookup,
            &json!({"destination":{"kind":"zotero"},"record":doi["record"]}),
            &Cancellation::default(),
        )
        .unwrap_err();
    assert_eq!(refused.refusal, Some(crate::write::WriteProblem::NoTarget));
    let (item, read) = through_zotero(&doi["record"]);
    assert_eq!(item["itemType"], "journalArticle");
    assert_eq!(item["creators"][0]["lastName"], "Fen");
    assert!(item.get("attachments").is_none());
    assert_eq!(read["type"], "article-journal");

    let requests = server.requests.lock().unwrap();
    assert_eq!(requests[0].line, "GET /10.5555/lanterns HTTP/1.1\r\n");
    assert!(
        requests[0]
            .headers
            .contains("accept: application/vnd.citationstyles.csl+json")
    );
    assert_eq!(
        requests[1].line,
        "GET /lit/ctxp/v1/pubmed/?id=1234567&format=csl HTTP/1.1\r\n"
    );
    for request in &requests[..3] {
        assert!(request.headers.contains("user-agent: ibis\r\n"));
        assert!(!request.headers.contains("referer:"));
        assert!(!request.headers.contains("cookie:"));
        assert!(request.body.is_empty());
    }
    assert_eq!(requests[2].line, "GET /api/query?id_list=9999.12345 HTTP/1.1\r\n");
    // The fourth is the BibTeX addition's Crossref check; the refused Zotero addition sent none.
    assert_eq!(
        requests.len(),
        4,
        "{:?}",
        requests.iter().map(|request| &request.line).collect::<Vec<_>>()
    );
    assert_eq!(requests[3].line, "GET /works/10.5555/lanterns HTTP/1.1\r\n");
}

#[test]
fn an_arxiv_lookup_becomes_a_zotero_preprint() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let looked_up = dispatch(&engine, Method::Lookup, json!({"identifier":"arxiv:9999.12345"}));
    let (preprint, read) = through_zotero(&looked_up["record"]);
    assert_eq!(preprint["itemType"], "preprint");
    assert_eq!(preprint["archiveID"], "arXiv:9999.12345");
    assert_eq!(preprint["repository"], "arXiv");
    assert_eq!(preprint["DOI"], "10.48550/arxiv.9999.12345");
    assert!(preprint.get("publisher").is_none());
    assert_eq!(read["DOI"], "10.48550/arxiv.9999.12345");
}

fn confirm(server: &Server, engine: &Engine, mut request: Value) -> Value {
    let add = |request: &Value| {
        engine
            .dispatch(Method::AddLookup, request, &Cancellation::default())
            .unwrap_or_else(|error| {
                let requests = server.requests.lock().unwrap();
                let lines = requests.iter().map(|request| request.line.trim()).collect::<Vec<_>>();
                panic!("{error:?} after HTTP requests {lines:?}")
            })
            .data
    };
    let result = add(&request);
    assert_eq!(result["destination"], "preview");
    request["confirm"] = result["preview"]["changes"]["confirm"].clone();
    add(&request)
}

#[test]
fn pasted_formats_share_the_local_lookup_path() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let preprint = "@misc{third,title={The invented beacon trial},eprint={2601.00001v3},archivePrefix={arXiv}}";
    let result = dispatch(&engine, Method::Lookup, json!({"identifier":preprint}));
    assert_eq!(result["record"]["number"], "arXiv:2601.00001v3");
    assert_eq!(result["record"]["DOI"], "10.48550/arxiv.2601.00001");
    for text in [
        "@article{lantern, title={Invented lantern designs}, author={Fen, Rui}, year={2026}, doi={10.5555/lantern}}",
        "TY  - JOUR\nTI  - Invented lantern designs\nAU  - Fen, Rui\nPY  - 2026\nDO  - 10.5555/lantern\nER  -",
        r#"{"type":"article-journal","title":"Invented lantern designs","DOI":"10.5555/lantern"}"#,
        r#"[{"id":"lantern","type":"article-journal","title":"Invented lantern designs","DOI":"10.5555/lantern"}]"#,
    ] {
        let found = dispatch(&engine, Method::Lookup, json!({"identifier":text}));
        assert_eq!(found["record"]["title"], "Invented lantern designs", "{text}");
        assert_eq!(found["record"]["DOI"], "10.5555/lantern", "{text}");
    }
    assert!(
        engine
            .dispatch(
                Method::Lookup,
                &json!({"identifier":"@article{broken"}),
                &Cancellation::default()
            )
            .is_err()
    );
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn a_publisher_link_and_title_send_only_the_doi_or_submitted_text() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let found = dispatch(
        &engine,
        Method::Lookup,
        json!({
            "identifier":"https://publisher.invalid/article/pdf/10.5555/LANTERNS?session=invented",
        }),
    );
    assert_eq!(found["record"]["DOI"], "10.5555/lanterns");
    let pubmed = dispatch(
        &engine,
        Method::Lookup,
        json!({"identifier":"https://pubmed.ncbi.nlm.nih.gov/1234567/"}),
    );
    assert_eq!(pubmed["record"]["PMID"], "1234567");
    let free = dispatch(&engine, Method::Lookup, json!({"identifier":"Invented open lanterns"}));
    let free = &free["choices"][0];
    assert_eq!(free["record"]["title"], "Invented open lanterns");
    assert_eq!(free["open_pdf"], "https://example.invalid/lanterns.pdf");
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].line, "GET /10.5555/lanterns HTTP/1.1\r\n");
    assert!(requests[2].line.starts_with("GET /?oql=get+works+where+"));
    assert!(!requests[2].line.contains("mailto"));
    assert!(!requests[2].line.contains("api_key"));
}

#[test]
fn a_lookup_never_sends_the_persons_own_places() {
    let sent = super::outgoing(r#"a:"Mira Vale" moving in:"Secret Project" #mine lib:work -y:2019 y:2018 has:pdf"#);
    assert_eq!(sent, "Mira Vale moving 2018");
    for (typed, sent) in [
        (r#"moving in:"Secret Pro"#, "moving"),
        (r#"moving lib:“My wo"#, "moving"),
        (r#""moving in:Secret k:mine"#, "moving"),
        ("moving k:vale2018mine", "moving"),
        ("moving IN:Secret; collection:Secret", "moving"),
        ("t:moving has:secret type:my/own sort:mine y:20x", "moving"),
    ] {
        assert_eq!(super::outgoing(typed), sent, "{typed}");
    }
    for whole in [
        "10.5555/in:x",
        "https://example.org/a?in:b",
        "Two  spaces: a title",
        "Vale, M. (2018). A title. In: Proceedings, 3-4.",
        "TY  - JOUR\nTI  - moving in:motion\nER  -",
        "@book{a,\n  title = {moving in:motion},\n}",
    ] {
        assert_eq!(super::outgoing(whole), whole);
    }
}

#[test]
fn a_lookup_sends_no_collection_tag_or_key_from_any_door() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    for text in [
        r#"Invented open lanterns in:"Secret" lib:Secret #Secret k:Secret"#,
        r#"Invented open lanterns in:"Secret pla"#,
    ] {
        dispatch(&engine, Method::Lookup, json!({"identifier":text}));
    }
    // What is left after the filters still passes the check for private paths.
    for path in [
        r#"a:"drafts/Ada plan.xlsx" in:Secret"#,
        "lanterns lib:Secret drafts/Ada.pptx",
    ] {
        let refused = engine.dispatch(Method::Lookup, &json!({"identifier":path}), &Cancellation::default());
        assert!(refused.is_err(), "{path}");
    }
    let list = json!({"identifier":"[1] Invented lanterns\n[2] Open lanterns\nin:Secret"});
    let refused = engine.dispatch(Method::Lookup, &list, &Cancellation::default());
    assert!(refused.is_err());
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    for request in requests.iter() {
        assert!(
            ["Invented", "open", "lanterns"]
                .iter()
                .all(|word| request.line.contains(&format!("title+has+{word}%29"))),
            "{}",
            request.line
        );
        assert!(!request.line.contains("Secret"), "{}", request.line);
    }
}

#[test]
fn an_openalex_work_id_or_link_looks_up_that_work_not_a_search() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    for identifier in ["W42", "https://openalex.org/W42"] {
        let found = dispatch(&engine, Method::Lookup, json!({ "identifier": identifier }));
        assert_eq!(found["record"]["title"], "Invented open lanterns");
        assert_eq!(found["record"]["id"], "https://openalex.org/W42");
    }
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(
        requests
            .iter()
            .all(|request| request.line.starts_with("GET /works/W42?select="))
    );
}

#[test]
fn related_works_require_an_explicit_direction_and_an_allowed_service() {
    let home = tempfile::tempdir().unwrap();
    let settings = home.path().join("settings.json");
    std::fs::write(&settings, r#"{"online_actions":false}"#).unwrap();
    let engine = Engine::new().unwrap().with_online_settings(settings.clone());
    let params = json!({"identifier":"W42","related":"references"});
    assert!(
        engine
            .dispatch(Method::Lookup, &params, &Cancellation::default())
            .is_err()
    );
    std::fs::write(&settings, r#"{"online_actions":true,"online_services":["crossref"]}"#).unwrap();
    let failure = engine
        .dispatch(Method::Lookup, &params, &Cancellation::default())
        .err()
        .unwrap();
    assert_eq!(failure.reason, Some(ErrorReason::OnlineServiceOff));
    let private = json!({"identifier":"private title","related":"references"});
    let failure = engine
        .dispatch(Method::Lookup, &private, &Cancellation::default())
        .err()
        .unwrap();
    assert_eq!(failure.code, ErrorCode::BadInput);
}

#[test]
fn a_changed_bibtex_preview_requires_confirmation_again_and_undo_checks_its_bytes() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    let original =
        "@book{fen2024Atlas,\r\n\ttitle={An Atlas of Lights},\r\n\tauthor={Fen, Rui},\r\n\tyear={2024}\r\n}\r\n";
    std::fs::write(&path, original).unwrap();
    let mut add = json!({
        "destination":{"kind":"bibtex","path":path},
        "record":{"type":"book","title":"Invented Signals","author":[{"family":"Vale"}],"issued":{"date-parts":[[2025]]}}
    });
    let preview = dispatch(&engine, Method::AddLookup, add.clone());
    let expected = preview["preview"]["contents"].as_str().unwrap();
    assert!(expected.contains("@book{vale2025Invented,\r\n\ttitle={Invented Signals},\r\n"));
    assert!(expected.contains("\tyear={2025}\r\n}\r\n"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    add["confirm"] = preview["preview"]["changes"]["confirm"].clone();
    let edited = format!("% Invented edit\r\n{original}");
    std::fs::write(&path, &edited).unwrap();
    let stale = dispatch(&engine, Method::AddLookup, add.clone());
    assert_eq!(stale["destination"], "preview");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    add["confirm"] = stale["preview"]["changes"]["confirm"].clone();
    let added = dispatch(&engine, Method::AddLookup, add);
    assert_eq!(added["key"], "vale2025Invented");
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(saved, format!("{edited}{expected}"));
    std::fs::write(&path, saved.replacen("Invented Signals", "Invented Beacons", 1)).unwrap();
    assert!(
        engine
            .dispatch(
                Method::UndoLookup,
                &json!({"undo":added["undo"]}),
                &Cancellation::default()
            )
            .is_err()
    );
}

#[test]
fn a_dropped_pdf_gets_a_name_of_its_own_and_undo_leaves_it() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let path = folder.path().join("invented.bib");
    let pdf = folder.path().join("dropped.pdf");
    let bytes = b"%PDF-1.7\ninvented\n";
    std::fs::write(&path, "").unwrap();
    std::fs::write(&pdf, bytes).unwrap();
    let add = json!({
        "record": {"type":"book","title":"Invented lanterns","author":[{"family":"Vale","given":"Ada"}]},
        "destination": {"kind":"bibtex","path":path},
        "pdf": pdf,
    });
    let copies = || {
        let files = std::fs::read_dir(folder.path().join("PDFs")).unwrap();
        let mut names: Vec<_> = files
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };

    // Another entry names it since, in a way Undo need not understand.
    let added = confirm(&server, &engine, add.clone());
    assert_eq!(added["attachment_saved"], true);
    let first = copies();
    let also = format!("\n@book{{other, title={{Other}}, file={{PDFs/}} # {{{}}}}}\n", first[0]);
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str(&also);
    std::fs::write(&path, text).unwrap();
    let undone = dispatch(&engine, Method::UndoLookup, json!({"undo": added["undo"]}));
    assert_eq!(undone["pdf"], format!("PDFs/{}", first[0]));
    assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), also.trim());
    assert_eq!(copies(), first);
    // Once more: the copy that stayed may be that entry's, so this gets its own.
    let added = confirm(&server, &engine, add.clone());
    let both = copies();
    assert!(both.len() == 2 && both.contains(&first[0]), "{both:?}");
    dispatch(&engine, Method::UndoLookup, json!({"undo": added["undo"]}));

    // That entry's file is missing now: a new PDF never takes its place.
    std::fs::remove_file(folder.path().join("PDFs").join(&first[0])).unwrap();
    confirm(&server, &engine, add.clone());
    let second = copies();
    assert!(second.len() == 2 && !second.contains(&first[0]), "{second:?}");

    // The work is there already, so nothing is added, and the answer says so.
    let again = engine
        .dispatch(Method::AddLookup, &add, &Cancellation::default())
        .unwrap();
    assert!(again.text.unwrap().ends_with("The PDF was not added."));
    assert_eq!(copies(), second);
}

/// Another save may name the PDF by the time this one fails, so it stays, and
/// the yes in the preview is for the PDF shown there.
#[test]
fn a_save_without_a_backup_leaves_nothing_and_another_pdf_is_asked_about_again() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let path = folder.path().join("invented.bib");
    let pdf = folder.path().join("dropped.pdf");
    std::fs::write(&path, "").unwrap();
    std::fs::write(&pdf, b"%PDF-1.7\ninvented\n").unwrap();
    let mut add = json!({
        "record": {"type":"book","title":"Invented lanterns","author":[{"family":"Vale","given":"Ada"}]},
        "destination": {"kind":"bibtex","path":path},
        "pdf": pdf,
    });
    let save = |request: &Value| engine.dispatch(Method::AddLookup, request, &Cancellation::default());
    add["confirm"] = save(&add).unwrap().data["preview"]["changes"]["confirm"].clone();
    std::fs::write(&pdf, b"%PDF-1.7\nanother\n").unwrap();
    let asked = save(&add).unwrap().data;
    assert_eq!(asked["destination"], "preview");
    assert!(!folder.path().join("PDFs").exists());

    // No backup can be written, which shows before anything is saved.
    add["confirm"] = asked["preview"]["changes"]["confirm"].clone();
    std::fs::write(folder.path().join("library-backups"), "").unwrap();
    let refused = save(&add).unwrap_err();
    assert_eq!(refused.refusal, Some(crate::write::WriteProblem::BackupFailed));
    assert!(refused.detail.is_none());
    let said = crate::catalogue::message(&refused.recovery_info().message, crate::catalogue::Audience::App);
    assert!(said.contains("backup"), "{said}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
    let files = || std::fs::read_dir(folder.path().join("PDFs")).unwrap().count();
    assert!(!folder.path().join("PDFs").exists());

    std::fs::remove_file(folder.path().join("library-backups")).unwrap();
    assert_eq!(save(&add).unwrap().data["attachment_saved"], true);
    assert_eq!(files(), 1);
}

/// A link with the right name leads to a file Ibis did not put there.
#[cfg(unix)]
#[test]
fn a_link_in_the_folder_is_never_taken_for_the_pdf() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let path = folder.path().join("invented.bib");
    let pdf = folder.path().join("dropped.pdf");
    std::fs::write(&path, "").unwrap();
    std::fs::write(&pdf, b"%PDF-1.7\ninvented\n").unwrap();
    let add = json!({
        "record": {"type":"book","title":"Invented lanterns","author":[{"family":"Vale","given":"Ada"}]},
        "destination": {"kind":"bibtex","path":path},
        "pdf": pdf,
    });
    let added = confirm(&server, &engine, add.clone());
    let undone = dispatch(&engine, Method::UndoLookup, json!({"undo": added["undo"]}));
    let copy = folder.path().join(undone["pdf"].as_str().unwrap());
    std::fs::remove_file(&copy).unwrap();
    std::os::unix::fs::symlink(&pdf, &copy).unwrap();
    confirm(&server, &engine, add);
    let real = std::fs::read_dir(folder.path().join("PDFs")).unwrap();
    let real = real.filter(|file| file.as_ref().unwrap().file_type().unwrap().is_file());
    assert_eq!(real.count(), 1, "the entry names a PDF of its own");
}

/// A dropped PDF of a reference the library has says that it was left out,
/// unless that reference has it already.
#[cfg(unix)]
#[test]
fn a_dropped_pdf_of_a_known_reference_says_it_was_left_out() {
    use crate::picker::{PickerOpening, PickerSession, read_format};
    use ibis_core::contract::{Language, picker::*};
    use std::os::unix::fs::PermissionsExt;

    for attached in [false, true] {
        let server = Server::new();
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().canonicalize().unwrap();
        let program = home.join("invented-ibis");
        let info = ibis_sources::pdf::Stated {
            title: Some("Invented lantern designs".into()),
            doi: Some("10.5555/lantern".into()),
            ..Default::default()
        };
        let said = ibis_sources::pdf::Said {
            pages: 1,
            info,
            xmp: Default::default(),
            text: vec![],
        };
        let answer = serde_json::to_string(&ibis_sources::pdf::Answer::Details(Box::new(said))).unwrap();
        std::fs::write(&program, format!("#!/bin/sh\ncat >/dev/null\necho '{answer}'\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let engine = server.engine(&home, false);
        let engine = engine.with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
        let pdf = home.join("dropped.pdf");
        std::fs::write(&pdf, b"%PDF-1.7\ninvented\n").unwrap();
        let path = home.join("invented.bib");
        let file = if attached { ", file={dropped.pdf}" } else { "" };
        let entry = format!("@article{{fen, title={{Invented lantern designs}}, doi={{10.5555/lantern}}{file}}}\n");
        std::fs::write(&path, entry).unwrap();
        engine.open_file(&path, &Cancellation::default()).unwrap();
        let owner = crate::settings::Owner::open(home.join("settings.json"));
        let scope = read_format(&owner, None, None).unwrap();
        let mut session = PickerSession::default();
        session.open(
            &engine,
            PickerOpening::default(),
            scope,
            Vec::new(),
            Language::English,
            None,
        );
        let dropped = PickerIntent::LookupPdf {
            path: pdf.to_string_lossy().into_owned(),
        };
        let shown = session.act(&engine, dropped).unwrap();
        let said = json!(shown.screen).to_string().contains("The PDF wasn’t added to it");
        assert_eq!(said, !attached, "{}", json!(shown.screen));
    }
}

#[test]
fn undo_preserves_a_later_append_after_an_unterminated_comment() {
    let folder = tempfile::tempdir().unwrap();
    let server = Server::new();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    let before = "% Invented commentary without a final newline";
    std::fs::write(&path, before).unwrap();
    let added = confirm(
        &server,
        &engine,
        json!({
            "destination":{"kind":"bibtex","path":path},
            "record":{"type":"book","title":"Invented notes"}
        }),
    );
    let later = "@book{later, title={Invented late work}}\n";
    let saved = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{saved}{later}")).unwrap();
    dispatch(&engine, Method::UndoLookup, json!({"undo":added["undo"]}));
    assert_eq!(std::fs::read_to_string(path).unwrap(), format!("{before}\n{later}"));
}

#[test]
fn checks_local_batches_and_archives_only_on_request() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let document = folder.path().canonicalize().unwrap().join("invented.md");
    std::fs::write(
        &document,
        format!(
            "(doi:10.5555/lanterns) 10.5555/notice. [Lamp]({}) https://example.invalid/missing {} <{}>",
            server.url("redirect"),
            server.url("get-only"),
            server.url("denied")
        ),
    )
    .unwrap();
    let params = json!({"target":{"scope":"manuscript","document":document}});
    let checks = dispatch(&engine, Method::RetractionCheck, params.clone());
    assert_eq!(checks["checks"][0]["updates"][0]["kind"], "retracted");
    assert_eq!(checks["checks"][0]["updates"][1]["kind"], "corrected");
    assert_eq!(checks["checks"][0]["updates"][2]["kind"], "concern");
    assert_eq!(checks["checks"][0]["updates"].as_array().unwrap().len(), 3);
    assert_eq!(checks["checks"][1]["updates"][0]["is_notice"], true);

    let checks = dispatch(&engine, Method::DeadLinkCheck, params);
    let checks = checks["checks"].as_array().unwrap();
    // Search uses the check just made, including the verified capture.
    let library = folder.path().join("invented.bib");
    std::fs::write(
        &library,
        "@misc{gone, title={Invented gone page}, url={https://example.invalid/missing}}\n",
    )
    .unwrap();
    engine.open_file_id(&library, &Cancellation::default()).unwrap();
    let hits = dispatch(&engine, Method::Search, json!({"query":"invented gone page"}));
    assert_eq!(hits["hits"][0]["dead_link"], true);
    assert_eq!(checks[0]["status"], "could-not-check");
    assert_eq!(checks[1]["status"], "alive");
    assert_eq!(checks[2]["status"], "redirected");
    assert_eq!(checks[2]["final_url"], server.url("alive"));
    assert_eq!(checks[3]["status"], "dead");
    assert_eq!(checks[3]["snapshot_date"], "2025-01-02");
    assert!(checks[1].get("snapshot_url").is_none());

    let existing = dispatch(
        &engine,
        Method::ArchiveLink,
        json!({"url":"https://example.invalid/existing", "save":true}),
    );
    assert_eq!(
        existing["snapshot_url"],
        "https://web.archive.org/web/20250102030405/https://example.invalid/existing"
    );
    assert_eq!(existing["snapshot_date"], "2025-01-02");
    let missing = dispatch(
        &engine,
        Method::ArchiveLink,
        json!({"url":"https://example.invalid/new"}),
    );
    assert_eq!(missing["status"], "no-snapshot");
    assert!(
        !server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|request| request.line.contains("/save/"))
    );

    let saved = dispatch(
        &engine,
        Method::ArchiveLink,
        json!({"url":"https://example.invalid/new", "save":true}),
    );
    assert_eq!(saved["status"], "saved");
    assert_eq!(
        saved["snapshot_url"],
        "https://web.archive.org/web/20250102030405/https://example.invalid/new"
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.line.contains("/save/"))
            .count(),
        1
    );
}

#[test]
fn wayback_never_attributes_another_page_or_an_impossible_capture_to_a_link() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    for path in ["existing?edition=2", "invalid-day"] {
        let url = format!("https://example.invalid/{path}");
        let result = engine.dispatch(
            Method::ArchiveLink,
            &json!({"url":url,"save":true}),
            &Cancellation::default(),
        );
        assert!(result.is_err(), "{url}");
        assert!(engine.online_status().unwrap().links.is_empty());
    }
    // Asked for, and answered with nothing usable or not at all: a copy may be public.
    for path in ["wrong-save", "unsafe", "lost"] {
        let url = format!("https://example.invalid/{path}");
        let unknown = dispatch(&engine, Method::ArchiveLink, json!({"url":url,"save":true}));
        assert_eq!(unknown["status"], "unknown", "{url}");
        assert!(unknown["snapshot_url"].is_null());
        assert!(engine.online_status().unwrap().links.is_empty());
    }
    let pending = dispatch(
        &engine,
        Method::ArchiveLink,
        json!({"url":"https://example.invalid/pending","save":true}),
    );
    assert_eq!(pending["status"], "requested");
    assert!(engine.online_status().unwrap().links.is_empty());
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.iter().filter(|r| r.line.contains("/save/")).count(), 4);
}

#[test]
fn a_wayback_check_never_sends_private_hostnames() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    for url in ["https://invented.home.arpa/draft", "https://invented.local/draft"] {
        let reply = engine.dispatch(Method::ArchiveLink, &json!({"url":url}), &Cancellation::default());
        assert_eq!(reply.unwrap_err().reason, Some(ErrorReason::OnlineInput));
    }
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn refuses_local_links_and_stops_sending_dois_when_crossref_rate_limits() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let document = folder.path().canonicalize().unwrap().join("invented.md");
    std::fs::write(&document, "10.5555/rate 10.5555/z").unwrap();
    let checks = dispatch(
        &engine,
        Method::RetractionCheck,
        json!({"target":{"scope":"manuscript","document":document}}),
    );
    assert_eq!(checks["checks"][0]["status"], "could-not-check");
    assert_eq!(checks["checks"][1]["status"], "could-not-check");
    let checks = dispatch(
        &engine,
        Method::DeadLinkCheck,
        json!({"target":{"scope":"one","value":"http://127.0.0.1:23119/connector/saveItems"}}),
    );
    assert_eq!(checks["checks"][0]["status"], "invalid-url");
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn the_picker_palette_keeps_the_online_input_and_result_until_search_resumes() {
    use ibis_core::contract::picker::{PickerActionId, PickerIntent, PickerLibrary, PickerLibraryCondition};
    use ibis_core::contract::{Language, LibraryKind};
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let mut picker = crate::picker::PickerSession::default();
    let file = folder.path().join("invented.bib");
    std::fs::write(&file, "@book{coast, title={Invented Coast}}").unwrap();
    engine.open_file_id(&file, &Cancellation::default()).unwrap();
    let mut opening = crate::picker::PickerOpening::default();
    opening.library = Some(PickerLibrary {
        name: "Invented Library".into(),
        kind: LibraryKind::File,
        condition: PickerLibraryCondition::Ready,
        file: None,
    });
    picker.open(
        &engine,
        opening,
        crate::picker::read_format(
            &crate::settings::Owner::open(folder.path().join("settings.json")),
            None,
            None,
        )
        .unwrap(),
        Vec::new(),
        Language::English,
        None,
    );
    let state = picker
        .act(
            &engine,
            PickerIntent::Type {
                query: "10.5555/lanterns".into(),
            },
        )
        .unwrap();
    assert!(
        state
            .screen
            .actions
            .iter()
            .any(|action| action.id == PickerActionId::LookupOnline && action.enabled)
    );
    picker.act(&engine, PickerIntent::OpenPalette { target: None }).unwrap();
    let state = picker
        .act(&engine, PickerIntent::Type { query: "lookup".into() })
        .unwrap();
    let command = if crate::keys::available(PickerActionId::AddReference, crate::SYSTEM) {
        PickerActionId::AddReference
    } else {
        PickerActionId::LookupOnline
    };
    assert_eq!(state.palette.unwrap().action, Some(command));
    assert!(server.requests.lock().unwrap().is_empty());
    let mut state = picker
        .act(
            &engine,
            serde_json::from_value(serde_json::json!({"intent":"enter","run_action":true})).unwrap(),
        )
        .unwrap();
    assert_eq!(state.query, "10.5555/lanterns");
    assert!(state.palette.is_none());
    if command == PickerActionId::AddReference {
        assert_eq!(
            state.effect,
            Some(ibis_core::contract::picker::PickerEffect::Run { action: command })
        );
        state = picker
            .act(
                &engine,
                PickerIntent::AddReference {
                    sends: None,
                    text: state.query,
                },
            )
            .unwrap();
    } else {
        assert!(state.effect.is_none());
    }
    assert!(
        state
            .screen
            .addition
            .unwrap()
            .destinations
            .iter()
            .any(|action| action.id == PickerActionId::AddLookupZotero)
    );
    assert_eq!(state.screen.preview.unwrap().text, "(Fen, 2025)");
    picker.act(&engine, PickerIntent::OpenPalette { target: None }).unwrap();
    let state = picker
        .act(
            &engine,
            PickerIntent::Type {
                query: "save to zotero".into(),
            },
        )
        .unwrap();
    assert_eq!(state.palette.unwrap().action, Some(PickerActionId::AddLookupZotero));
    assert!(state.screen.notice.is_none());
    picker.act(&engine, PickerIntent::ClosePalette).unwrap();
    let state = picker
        .act(
            &engine,
            PickerIntent::Type {
                query: "lantern".into(),
            },
        )
        .unwrap();
    assert!(state.screen.notice.is_none());
    assert!(
        !state
            .screen
            .actions
            .iter()
            .any(|action| action.id == PickerActionId::AddLookupZotero)
    );
    if command == PickerActionId::AddReference {
        picker.act(&engine, PickerIntent::OpenPalette { target: None }).unwrap();
        picker
            .act(&engine, PickerIntent::Type { query: "lookup".into() })
            .unwrap();
        let state = picker
            .act(
                &engine,
                serde_json::from_value(json!({"intent":"enter","run_action":true})).unwrap(),
            )
            .unwrap();
        assert!(state.effect.is_none());
        assert_eq!(state.screen.lookup_sends, crate::online::sent("lantern"));
    }
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn a_pubmed_exporter_failure_can_use_the_same_pmid_with_ncbi_summary() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let found = dispatch(&engine, Method::Lookup, json!({"identifier":"pmid:7654321"}));
    assert!(found["citation"].as_str().unwrap().contains("Invented beacon study"));
    assert_eq!(found["record"]["issued"]["date-parts"], json!([[2025, 1, 2]]));
    assert_eq!(
        found["record"]["author"],
        json!([{"family":"Vale","given":"A"},{"family":"de Fen","given":"WF","suffix":"Jr"}])
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[1].line,
        "GET /entrez/eutils/esummary.fcgi?db=pubmed&id=7654321&retmode=json HTTP/1.1\r\n"
    );
}

#[test]
fn verified_ai_additions_wait_for_explicit_review_before_becoming_citable() {
    use crate::write::{AddReference, Proposals, Status, WriteProblem, review_state};
    use ibis_core::contract::Language;
    use ibis_core::contract::system_actions::AiAdditionDecision;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path().join("settings.json");
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    std::fs::write(&path, "% Invented bibliography\n").unwrap();
    let cancel = Cancellation::default();
    engine.open_file(&path, &cancel).unwrap();
    let add = |identifier: &str, fields| {
        engine.add_from_ai(
            &settings,
            Some("codex"),
            "Invented app",
            AddReference::Library {
                library: None,
                identifier: Some(identifier.into()),
                fields,
            },
            &cancel,
        )
    };
    for id in ["10.5555/lanterns", "arxiv:2601.00001", "9780000000422", "pmid:1234567"] {
        let before = std::fs::read(&path).unwrap();
        let pending = add(id, serde_json::Map::new()).unwrap_or_else(|error| panic!("{id}: {error:?}"));
        assert_eq!(pending.status, Status::Pending);
        assert!(pending.unverified.is_none() && pending.receipt.is_none());
        let confirmation = review_state(&settings, Language::English, 0)
            .unwrap()
            .confirmations
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(confirmation.id, pending.id);
        assert!(confirmation.explanation.contains(pending.title()));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        engine
            .review_ai_addition(&settings, AiAdditionDecision::Add { id: confirmation.id }, &cancel)
            .unwrap();
        let receipt = Proposals::beside(&settings).get(&pending.id).unwrap();
        assert_eq!(receipt.status, Status::Applied);
        assert!(
            engine
                .snapshot()
                .unwrap()
                .has_key(receipt.receipt.as_ref().unwrap().bibtex_key().unwrap())
        );
    }
    let before = std::fs::read_to_string(&path).unwrap();
    assert_eq!(before.matches("Added by AI").count(), 4);
    let state = review_state(&settings, Language::default(), 0).unwrap();
    assert_eq!(state.count, 4);
    assert!(state.confirmations.is_empty());
    assert_eq!(
        add("doi:10.5555/LANTERNS", serde_json::Map::new())
            .unwrap_err()
            .problem(),
        &WriteProblem::AlreadyInLibrary.problem()
    );

    engine
        .review_ai_addition(&settings, state.keep_all.unwrap(), &cancel)
        .unwrap();
    assert_eq!(review_state(&settings, Language::default(), 0).unwrap().count, 0);
    let mismatch = add(
        "10.5555/lanterns",
        json!({"type":"book","title":"A totally different invented work"})
            .as_object()
            .unwrap()
            .clone(),
    )
    .unwrap();
    assert_eq!(mismatch.status, Status::Pending);
    let store = Proposals::beside(&settings);
    assert_eq!(
        store.get(&mismatch.id).unwrap().unverified,
        Some(crate::write::Unverified::ConflictingTitle)
    );
    engine
        .review_ai_addition(&settings, AiAdditionDecision::DontAdd { id: mismatch.id }, &cancel)
        .unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn identifier_and_name_reviews_suggest_changes_without_writing_them() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    let bib = "@article{fen2025, title={The invented lantern trial}, author={Fen, R.}, year={2025}, doi={doi:10.5555/lanterns}, isbn={9780000000423}}\n\
        @article{vale2025, title={Invented beacon study}, author={Vale, Ada}, year={2025}, isbn={978-0-000-00042-2 (hardcover); 9780000000422 [pbk.]}}\n\
        @article{gone2024, title={Gone}, year={2024}, doi={10.5555/gone}}\n\
        @article{caps2025, title={Capitals}, year={2025}, doi={10.5555/LANTERNS}}\n\
        @article{link2025, title={Linked}, year={2025}, doi={https://doi.org/10.5555/LANTERNS.}}\n";
    std::fs::write(&path, bib).unwrap();
    let target = json!({"target":{"scope":"bib","path":path}});

    let mut check = target.clone();
    check["search_titles"] = json!(true);
    let review = dispatch(&engine, Method::CheckIdentifiers, check);
    let problems: Vec<_> = review["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|issue| (issue["record"].as_str().unwrap(), issue["problem"].as_str().unwrap()))
        .collect();
    assert_eq!(problems, [("fen2025", "invalid-isbn"), ("gone2024", "doi-not-found")]);
    let found = review["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|change| change["entry"]["key"] == "vale2025")
        .unwrap();
    assert_eq!(found["fields"]["DOI"], "10.5555/beacon");
    let tidied = review["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|change| change["entry"]["key"] == "fen2025")
        .unwrap();
    assert_eq!(tidied["fields"]["DOI"], "10.5555/lanterns");
    assert_eq!(tidied["entry"]["change"], "changed");
    crate::test_support::snapshot(
        &tidied["entry"]["fields"][0],
        json!({
            "field":"DOI","before":"doi:10.5555/lanterns","after":"10.5555/lanterns",
            "comparison":"doi:10.5555/lanterns \u{2192} 10.5555/lanterns"
        }),
    );
    // Capitals alone are no change; a tidied DOI keeps the publisher's capitals.
    let suggested: Vec<_> = review["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| {
            (
                change["entry"]["key"].as_str().unwrap(),
                change["fields"]["DOI"].as_str().unwrap(),
            )
        })
        .collect();
    assert!(!suggested.iter().any(|(key, _)| *key == "caps2025"), "{suggested:?}");
    assert!(suggested.contains(&("link2025", "10.5555/LANTERNS")), "{suggested:?}");
    assert_eq!(review["not_checked"], 0);
    assert!(
        review["diff"]
            .as_str()
            .unwrap()
            .contains("-  DOI: doi:10.5555/lanterns\n+  DOI: 10.5555/lanterns\n")
    );

    let names = dispatch(&engine, Method::SuggestNames, target);
    assert_eq!(names["changes"][0]["fields"]["author"][0]["given"], "Rui Lan");
    // The review shows names as a person reads them, not as JSON.
    assert_eq!(names["changes"][0]["entry"]["fields"][0]["after"], "Fen, Rui Lan");
    assert!(names["diff"].as_str().unwrap().contains("+  author: Fen, Rui Lan\n"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), bib);

    let free = dispatch(
        &engine,
        Method::OpenAccess,
        json!({"target":{"scope":"one","value":"10.5555/lanterns"}}),
    );
    let location = &free["checks"][0]["open_access"];
    assert_eq!(location["pdf_url"], "https://example.invalid/lanterns.pdf");
    assert_eq!(location["url"], "https://example.invalid/repository/lanterns");
    assert_eq!(location["license"], "cc-by");
    assert_eq!(location["version"], "acceptedVersion");
    // A second check is answered from the kept status.
    let before = server.requests.lock().unwrap().len();
    dispatch(
        &engine,
        Method::OpenAccess,
        json!({"target":{"scope":"one","value":"10.5555/lanterns"}}),
    );
    assert_eq!(server.requests.lock().unwrap().len(), before);
}

#[test]
fn a_lookup_says_whether_it_was_offline_or_rate_limited() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let lookup = |engine: &Engine, identifier| {
        engine
            .dispatch(
                Method::Lookup,
                &json!({ "identifier": identifier }),
                &Cancellation::default(),
            )
            .unwrap_err()
            .reason
    };
    for limited in ["doi:10.5555/busy", "github:invented/limited", "github:invented/full"] {
        assert_eq!(lookup(&engine, limited), Some(ErrorReason::OnlineLimited), "{limited}");
    }

    // A disconnected fixture fails before transmitting the request.
    let gone = Server::new();
    let offline = gone.engine(folder.path(), true);
    drop(gone);
    assert_eq!(
        lookup(&offline, "doi:10.5555/unknown"),
        Some(ErrorReason::OnlineOffline)
    );
}

#[test]
fn a_failed_picker_lookup_offers_to_try_again_or_the_setting_that_is_off() {
    use ibis_core::contract::Language;
    use ibis_core::contract::picker::{PickerActionId, PickerIntent};
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let notice = |engine: &Engine, query: &str| {
        let mut picker = crate::picker::PickerSession::default();
        let format = crate::picker::read_format(
            &crate::settings::Owner::open(folder.path().join("settings.json")),
            None,
            None,
        )
        .unwrap();
        let opening = crate::picker::PickerOpening::default();
        picker.open(engine, opening, format, Vec::new(), Language::English, None);
        picker.act(engine, PickerIntent::Type { query: query.into() }).unwrap();
        let command = PickerActionId::LookupOnline;
        picker
            .act(engine, PickerIntent::Online { command, sends: None })
            .unwrap()
            .screen
            .notice
            .unwrap()
    };
    let busy = notice(&engine, "10.5555/busy");
    assert_eq!(busy.command, Some(PickerActionId::LookupOnline));
    assert!(busy.text.contains("slow down"), "{}", busy.text);

    std::fs::write(
        folder.path().join("settings.json"),
        r#"{"online_actions":true,"online_services":["pubmed"]}"#,
    )
    .unwrap();
    let off = notice(&engine, "10.5555/busy");
    assert_eq!(off.command, Some(PickerActionId::Settings));
    assert!(server.requests.lock().unwrap().len() == 1);
}

#[test]
fn checking_one_copied_citation_stays_local_with_online_actions_enabled() {
    use crate::system_actions::{Spotlight, perform};
    use ibis_core::contract::Language;
    use ibis_core::contract::system_actions::*;

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    let library = "@book{lantern, title={Invented Lanterns}, author={Vale, Ada}, year={2026}, doi={10.98765/invented}}";
    std::fs::write(&path, library).unwrap();
    let check = |text: &str| {
        let request = SystemActionRequest {
            language: Language::English,
            file: Some(path.to_string_lossy().into_owned()),
            action: SystemAction::CheckCopiedCitation { text: text.into() },
        };
        let result = perform(
            request,
            &folder.path().join("settings.json"),
            || Ok(engine.clone()),
            &mut Spotlight::default(),
        )
        .unwrap();
        let SystemActionResult::CitationReview { review } = result else {
            panic!("expected a review")
        };
        assert!(review.library.is_none());
        assert!(
            review
                .rows
                .iter()
                .all(|row| row.identifier.is_none() && row.fix.is_empty())
        );
        review
    };
    let found = check("[@lantern]");
    assert_eq!(found.rows.len(), 1);
    assert!(matches!(found.rows[0].status, CitationReviewStatus::InLibrary));
    let wrong = check("Vale, A. (2020). Invented Lanterns. doi:10.98765/invented");
    assert_eq!(wrong.rows[0].detail, "Year differs");
    let missing = check("10.5555/beacon");
    assert_eq!(missing.rows[0].label, "Not found");
    assert!(missing.report.ends_with("Looked in: \u{2068}the library\u{2069}"));
    let several = check("[@lantern; @missing]");
    assert!(several.rows.is_empty() && several.report.contains("Copy just one citation"));
    assert!(check(" ").rows.is_empty());
    assert!(server.requests.lock().unwrap().is_empty());
    assert_eq!(std::fs::read_to_string(path).unwrap(), library);
}

#[test]
fn an_online_check_for_shortcuts_sends_nothing_of_a_library_that_is_off() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let whole = server.engine(folder.path(), true);
    let (on, off) = (folder.path().join("on.bib"), folder.path().join("off.bib"));
    std::fs::write(&on, "@book{shore, title={Invented shore}}\n").unwrap();
    std::fs::write(&off, "@book{secret, title={Hidden title}, doi={10.5555/beacon}}\n").unwrap();
    let cancel = Cancellation::default();
    let granted = whole.open_file_id(&on, &cancel).unwrap();
    whole.open_file_id(&off, &cancel).unwrap();
    let sent = |engine: &Engine| {
        let request = crate::VerifyRequest {
            text: "See [@secret] and [@shore].".into(),
            online: true,
            search: true,
            related: None,
        };
        engine.verify(&request, &cancel).unwrap();
        let mut requests = server.requests.lock().unwrap();
        std::mem::take(&mut *requests)
            .into_iter()
            .map(|request| format!("{}{}", request.line, String::from_utf8_lossy(&request.body)))
            .collect::<String>()
    };
    let on = crate::settings::LibrarySetting::Bibtex(on);
    let engine = whole.open_granted(&on, &[granted].into(), None, &cancel).unwrap();
    let requests = sent(&engine);
    assert!(
        !requests.contains("beacon") && !requests.contains("Hidden"),
        "{requests}"
    );
    // The app's own check asks about the DOI the library has, so the test would see it.
    assert!(sent(&whole).contains("beacon"));
}

#[test]
fn a_shortcut_without_a_library_looks_up_only_the_identifier_it_was_given() {
    use crate::system_actions::{Spotlight, perform};
    use ibis_core::contract::Language;
    use ibis_core::contract::system_actions::*;

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path().join("settings.json");
    let engine = server.engine(folder.path(), true);
    let library = folder.path().join("off.bib");
    std::fs::write(&library, "@book{secret, title={Hidden title}, doi={10.5555/beacon}}\n").unwrap();
    crate::settings::Owner::open(settings.clone())
        .change(|saved| {
            saved.portable.library = Some(crate::settings::LibrarySetting::Bibtex(library.clone()));
            // Spotlight may show its titles, which gives a shortcut nothing.
            saved.device.spotlight_libraries = [ibis_sources::named_library_id(&library)].into();
            Ok::<_, crate::settings::SettingsError>(())
        })
        .unwrap();
    let request = SystemActionRequest {
        language: Language::English,
        file: Some(library.to_string_lossy().into_owned()),
        action: SystemAction::Lookup {
            identifier: "10.5555/beacon".into(),
        },
    };
    let Ok(SystemActionResult::Text { text }) =
        perform(request, &settings, || Ok(engine.clone()), &mut Spotlight::default())
    else {
        panic!("expected the reference found online")
    };
    assert!(
        text.contains("Invented beacon study") && !text.contains("Hidden"),
        "{text}"
    );
    let requests = server.requests.lock().unwrap();
    assert!(!requests.is_empty());
    assert!(requests.iter().all(|request| !request.line.contains("Hidden")));
}

#[test]
fn citation_review_adds_one_verified_work_and_updates_all_occurrences() {
    use crate::system_actions::{Spotlight, change_reference, perform};
    use ibis_core::contract::Language;
    use ibis_core::contract::system_actions::*;

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path().join("settings.json");
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    std::fs::write(&path, "% Invented bibliography\n").unwrap();
    let file = Some(path.to_string_lossy().into_owned());
    let language = Language::English;
    let text = "Fen, R. (2020). Invented beacon study. doi:10.5555/beacon\n10.5555/beacon";
    let call = |action| {
        let request = SystemActionRequest {
            language,
            file: file.clone(),
            action,
        };
        let SystemActionResult::CitationReview { review } =
            perform(request, &settings, || Ok(engine.clone()), &mut Spotlight::default()).unwrap()
        else {
            panic!("expected citation review")
        };
        review
    };
    let review = call(SystemAction::VerifyCitations { text: text.into() });
    assert_eq!(review.rows.len(), 2);
    assert!(review.rows.iter().all(|row| row.identifier.is_some()));
    let review = call(SystemAction::FixCitation {
        index: 0,
        review: Box::new(review),
        text: text.into(),
    });
    let add = |review| {
        let request = SystemReferenceChange::AddVerifiedCitation {
            index: 1,
            language,
            file: file.clone(),
            review: Box::new(review),
        };
        change_reference(request, &settings, || Ok(engine.clone()))
    };
    let updated = add(review).unwrap().review.unwrap();
    assert_eq!(updated.copy.text, text.replace("2020", "2025"));
    assert_eq!(updated.rows[0].label, "Fixed");
    assert_eq!(updated.rows[1].label, "Added");
    assert!(updated.rows.iter().all(|row| row.identifier.is_none()));
    assert!(add(updated).is_err());
    assert_eq!(
        std::fs::read_to_string(path).unwrap().matches("10.5555/beacon").count(),
        1
    );
}

#[test]
fn verification_related_works_are_explicit_bounded_and_attributed() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let doi = "10.5555/lanterns";
    for denied in [
        json!({"text":doi, "related":"references"}),
        json!({"text":"10.5555/lanterns\n10.5555/other","online":true,"related":"cited-by"}),
    ] {
        assert!(
            engine
                .dispatch(Method::Verify, &denied, &Cancellation::default())
                .is_err()
        );
    }
    assert!(server.requests.lock().unwrap().is_empty());
    let ordinary = dispatch(&engine, Method::Verify, json!({"text":doi, "online":true}));
    assert!(ordinary.get("related").is_none());
    assert_eq!(server.requests.lock().unwrap().len(), 2);
    for (direction, work) in [("references", "W2"), ("cited-by", "W3")] {
        let result = dispatch(
            &engine,
            Method::Verify,
            json!({"text":doi,"online":true,"related":direction}),
        );
        assert_eq!(
            result["related"],
            json!({"source":"openalex","doi":doi,"direction":direction,
            "works":[format!("https://openalex.org/{work}")],"truncated":false})
        );
    }
}

#[test]
fn verification_uses_journals_and_coauthors_and_keeps_ties_for_review() {
    use crate::service::verification::{VerificationSource, VerificationStatus};
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let text = "Fen, R., & Moss, T. (2025). Invented twins.\n\
                Fen, R. (2025). Invented twins. *Lantern Studies*, 7(2), 15.\n\
                Fen, R. (2025). Invented twins.\n\
                Fen, R. (2025). Invented mirrors.";
    let result = engine
        .verify(
            &crate::VerifyRequest {
                text: text.into(),
                online: true,
                search: true,
                related: None,
            },
            &Cancellation::default(),
        )
        .unwrap()
        .value;
    let rows = &result.citations;
    assert_eq!(rows[0].doi.as_deref(), Some("10.5555/moss"));
    assert_eq!(rows[1].doi.as_deref(), Some("10.5555/vale"));
    for (row, source, candidates) in [
        (&rows[2], VerificationSource::Crossref, ["10.5555/moss", "10.5555/vale"]),
        (
            &rows[3],
            VerificationSource::Openalex,
            ["https://openalex.org/W1", "https://openalex.org/W2"],
        ),
    ] {
        assert_eq!(row.status, VerificationStatus::Ambiguous);
        assert_eq!(row.source, Some(source));
        assert_eq!(row.candidates, candidates);
    }
    let review = result.picker_review(ibis_core::contract::Language::default(), None, text.into());
    for (index, candidate) in [(2, "10.5555/moss"), (3, "openalex.org/W2")] {
        let row = &review.rows[index];
        assert!(row.fix.is_empty() && row.identifier.is_none());
        assert!(row.detail.contains(candidate) && review.report.contains(candidate));
    }
}

#[test]
fn verification_respects_provider_backoff_across_requests_and_still_uses_other_services() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let cancel = Cancellation::default();
    let mut request = crate::VerifyRequest {
        text: "Fen, R. (2025). Invented pause.".into(),
        online: true,
        search: true,
        related: None,
    };
    assert!(server.requests.lock().unwrap().is_empty());
    engine.verify(&request, &cancel).unwrap();
    request.text = "Vale, B. (2026). Invented open lanterns.".into();
    let result = engine.verify(&request, &cancel).unwrap().value;
    assert_eq!(result.citations[0].doi.as_deref(), Some("10.5555/open-lanterns"));
    let requests = server.requests.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.line.contains("query.bibliographic="))
            .count(),
        1
    );
    assert!(!requests.iter().any(|r| r.line.contains("/works/10.")));
}

#[test]
fn verification_has_room_for_a_bibliography_and_reports_the_cutoff() {
    use crate::service::verification::VerificationProblem;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let text = (0..26).map(|i| format!("10.5555/unknown{i}\n")).collect();
    let request = crate::VerifyRequest {
        text,
        online: true,
        search: false,
        related: None,
    };
    let rows = engine
        .verify(&request, &Cancellation::default())
        .unwrap()
        .value
        .citations;
    assert_eq!(server.requests.lock().unwrap().len(), 25);
    assert_eq!(rows[25].problems, [VerificationProblem::LimitReached]);
}

#[test]
fn a_check_of_identifiers_says_which_titles_it_held_back_and_which_failed() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("refs.bib");
    std::fs::write(
        &path,
        "@book{a, year=2024, title={drafts/Ada/private.pdf}}\n@book{b, year=2024, title={Invented pause}}",
    )
    .unwrap();
    let target = json!({"target":{"scope":"bib","path":path},"search_titles":true});
    let reply = engine
        .dispatch(Method::CheckIdentifiers, &target, &Cancellation::default())
        .unwrap();
    assert_eq!(
        (&reply.data["held_back"], &reply.data["not_checked"]),
        (&json!(1), &json!(1))
    );
    let last = reply.text.unwrap().lines().last().unwrap().to_owned();
    assert!(
        last.starts_with("One work ") && last.contains("One title wasn’t sent"),
        "{last}"
    );
}

#[test]
fn a_title_that_looks_like_a_path_is_not_sent_and_says_why() {
    use crate::service::verification::{VerificationProblem as Problem, VerificationStatus as Status};
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let request = crate::VerifyRequest {
        text: r"Moss, T. (2024). thesis\Ada\private.".into(),
        online: true,
        search: true,
        related: None,
    };
    let rows = engine
        .verify(&request, &Cancellation::default())
        .unwrap()
        .value
        .citations;
    assert_eq!(rows[0].problems, [Problem::LooksLikePath]);
    assert_eq!(rows[0].status, Status::NotChecked);
    assert!(rows[0].checked.is_empty());
    // The author and year around it hide none.
    let spaced = crate::VerifyRequest {
        text: "Moss, T. (2024). my drafts/secret plan.pdf.\nMoss, T. (2023). drafts/Ada/private.pdf.\nMoss, T. (2022). drafts/Ada/private.pdf tomorrow. Invented Press.".into(),
        ..request
    };
    let rows = engine.verify(&spaced, &Cancellation::default()).unwrap().value;
    assert_eq!(rows.citations.len(), 3);
    for row in rows.citations {
        assert_eq!(row.problems, [Problem::LooksLikePath], "{}", row.citation);
    }
    // Nor does any other question put to a catalogue.
    let http = engine.online_http(&Cancellation::default()).unwrap();
    let mut url = http.endpoint("https://api.crossref.org/works").unwrap();
    url.query_pairs_mut().append_pair("query.title", r"thesis\Ada\private");
    assert_eq!(http.get(&url, "*/*").unwrap_err(), super::path());
    assert!(server.requests.lock().unwrap().is_empty());
}

/// A search always has a first hit, and an unrelated one is no answer.
#[test]
fn an_unknown_identifier_or_title_is_never_answered_with_another_work() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let look_up = |text: &str| {
        let answer = engine.dispatch(Method::Lookup, &json!({"identifier": text}), &Cancellation::default());
        answer
            .map(|answer| answer.data["record"].clone())
            .map_err(|error| error.reason)
    };
    for text in ["gem:lanterns", "pypi:../lanterns", "Lanterns:open"] {
        assert_eq!(look_up(text), Err(Some(ErrorReason::OnlineUnknownPrefix)), "{text}");
    }
    assert!(server.requests.lock().unwrap().is_empty());
    assert_eq!(
        look_up("Lanterns: a study of tides"),
        Err(Some(ErrorReason::OnlineNotFound))
    );
    let offered = json!({"identifier": "Lanterns: open"});
    let offered = dispatch(&engine, Method::Lookup, offered);
    assert_eq!(offered["choices"][0]["record"]["title"], "Invented open lanterns");

    // A package whose full answer is too long is asked about by version.
    assert_eq!(look_up("pypi:lantern-tower").unwrap()["version"], "1.9");
    assert_eq!(look_up("pypi:lantern-tower==1.9").unwrap()["version"], "1.9");
}

/// A real paper is never called missing while an identifier it gives was not
/// asked about, and the version asked for is the one that answers.
#[test]
fn every_identifier_of_a_reference_is_asked_about_before_it_is_not_found() {
    use crate::service::verification::{
        VerificationProblem as Problem, VerificationSource as Source, VerificationStatus as Status,
    };
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let request = crate::VerifyRequest {
        text: "Vale, B. (2026). Invented preprint. arXiv:9999.12345\n\
               Vale, B. (2026). Invented preprint. CoRR, abs/9999.12345v2.\n\
               Fen, R. (2025). Invented Lantern Atlas. Invented Press. ISBN 978-0-0000-0042-2.\n\
               Moss, T. (2024). An invented lamp that never was. PMCID: PMC12345."
            .into(),
        online: true,
        search: true,
        related: None,
    };
    let rows = engine
        .verify(&request, &Cancellation::default())
        .unwrap()
        .value
        .citations;
    let found: Vec<_> = rows.iter().map(|row| (row.status, row.source)).collect();
    assert_eq!(
        found,
        [
            (Status::FoundOnline, Some(Source::Arxiv)),
            (Status::FoundOnline, Some(Source::Arxiv)),
            (Status::FoundOnline, Some(Source::OpenLibrary)),
            (Status::NotChecked, None),
        ]
    );
    assert_eq!(rows[0].doi.as_deref(), Some("10.48550/arxiv.9999.12345"));
    assert_eq!(rows[3].problems, [Problem::IdentifierNotTried]);

    let look_up = |text: &str| engine.dispatch(Method::Lookup, &json!({"identifier": text}), &Cancellation::default());
    let asked = look_up("arXiv:9999.12345v2").unwrap().data["record"].clone();
    assert_eq!(asked["number"], "arXiv:9999.12345v2");
    let (stored, _) = through_zotero(&asked);
    assert_eq!(stored["archiveID"], "arXiv:9999.12345v2");
    assert_eq!(look_up("arXiv:9999.12345v1").unwrap_err().code, ErrorCode::NotFound);

    // The library knows it by the same number, whatever the version.
    let path = folder.path().join("invented.bib");
    let entry = "@misc{vale, author={Vale, Bo}, title={Invented preprint}, year={2026}, eprint={9999.12345}, \
                 archivePrefix={arXiv}}\n";
    std::fs::write(&path, entry).unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let rows = engine
        .verify(&request, &Cancellation::default())
        .unwrap()
        .value
        .citations;
    assert!(
        rows[..2].iter().all(|row| row.status == Status::FoundInLibrary),
        "{rows:?}"
    );
}

#[test]
fn verify_searches_titles_only_when_asked_and_flags_retractions() {
    use crate::service::verification::{VerificationProblem as Problem, VerificationSource as Source};
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let cancel = Cancellation::default();
    let text = "Fen, R. (2025). The invented lantern trial. doi:10.5555/lanterns\n\
                Vale, B. (2026). Invented open lanterns.\n\
                Fen, R. (2025). Invented beacon study.\n\
                Moss, T. (2024). An invented lamp that never was.";
    let verify = |search| {
        let request = crate::VerifyRequest {
            text: text.into(),
            online: true,
            search,
            related: None,
        };
        engine.verify(&request, &cancel).unwrap().value.citations
    };

    let rows = verify(false);
    assert_eq!(
        rows[0].status,
        crate::service::verification::VerificationStatus::FoundOnline
    );
    assert_eq!(rows[0].source, Some(Source::Doi));
    assert_eq!(rows[0].retraction, Some(RetractionStatus::UpdatesListed));
    assert!(rows[0].problems.contains(&Problem::Retracted));
    assert!(rows[0].problems.contains(&Problem::ExpressionOfConcern));
    // No library is open and titles are not searched, so nothing could hold these.
    assert!(
        rows[1..]
            .iter()
            .all(|row| row.status == crate::service::verification::VerificationStatus::NotChecked)
    );
    assert!(rows[0].retraction_checked.is_some());
    assert_eq!(rows[0].checked, [Source::Doi]);
    assert!(rows[1].checked.is_empty());
    let sent = |needle: &str| {
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|request| request.line.contains(needle))
            .count()
    };
    assert_eq!(sent("query.bibliographic="), 0);
    assert_eq!(sent("search="), 0);

    let rows = verify(true);
    // Crossref has no work with this title, so OpenAlex is asked.
    assert_eq!(rows[1].source, Some(Source::Openalex));
    assert_eq!(rows[1].doi.as_deref(), Some("10.5555/open-lanterns"));
    assert_eq!(rows[1].retraction, Some(RetractionStatus::NoCrossrefRecord));
    assert!(rows[1].problems.is_empty());
    // Two works share the title; the cited year picks one.
    assert_eq!(rows[2].source, Some(Source::Crossref));
    assert_eq!(rows[2].doi.as_deref(), Some("10.5555/beacon"));
    // A title neither service holds stays not found, never guessed.
    assert_eq!(
        rows[3].status,
        crate::service::verification::VerificationStatus::NotFound
    );
    assert_eq!(rows[3].doi, None);
    assert!(rows[3].problems.is_empty());
    assert_eq!(rows[3].checked, [Source::Crossref, Source::Openalex]);
    assert_eq!(sent("query.bibliographic="), 3);
    // The retraction found earlier is kept, so it is not asked again.
    assert_eq!(sent("/works/10.5555/lanterns "), 1);
}

#[test]
fn verification_system_proxy_bypasses_only_named_hosts_and_never_retries_a_denial_directly() {
    // Isolate the process environment from other test clients.
    if std::env::var_os("IBIS_PROXY_FIXTURE").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "online::tests::verification_system_proxy_bypasses_only_named_hosts_and_never_retries_a_denial_directly"])
            .env("IBIS_PROXY_FIXTURE", "1")
            .env("ALL_PROXY","http://127.0.0.1:3128")
            .env("NO_PROXY","127.0.0.1")
            .status().unwrap();
        assert!(status.success());
        return;
    }
    let server = Server::new();
    let agent = super::http::make_agent(
        super::http::system_proxy(),
        ureq::unversioned::transport::ConnectProxyConnector::default().chain(server.connector()),
        server.url.port(),
    );
    assert!(server.requests.lock().unwrap().is_empty());
    assert!(agent.get("http://lanterns.invalid/atlas").call().is_err());
    assert_eq!(agent.get(server.url("/alive")).call().unwrap().status(), 200);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].line.starts_with("CONNECT lanterns.invalid:80 "));
    assert!(requests[1].line.starts_with("GET /alive "));
}

#[test]
fn words_offer_the_works_that_fit_in_one_question_and_never_just_one() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let look_up = |text: &str| engine.dispatch(Method::Lookup, &json!({"identifier":text}), &Cancellation::default());
    let asked = || std::mem::take(&mut *server.requests.lock().unwrap());

    // An author's name counts like a word of the title, and a slip is forgiven.
    let found = look_up("Invented open lantrens Fen").unwrap();
    let choices = found.data["choices"].as_array().unwrap();
    let ids: Vec<_> = choices
        .iter()
        .map(|choice| choice["record"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["https://openalex.org/W43", "10.5555/open-lanterns"]);
    // None of them is the answer, so a script or an AI app can take none for it.
    for answer in ["id", "record", "citation", "open_pdf"] {
        assert!(found.data.get(answer).is_none(), "{answer}");
    }
    let text = crate::catalogue::unmarked(&found.text.unwrap());
    assert!(
        text.contains("1. Invented open lanterns (Fen, 2019) https://openalex.org/W43"),
        "{text}"
    );
    assert!(
        text.contains("2. Invented open lanterns (Vale, 2026) 10.5555/open-lanterns"),
        "{text}"
    );
    assert_eq!(asked().len(), 1);

    // A work that shares nothing with the words is no answer, however often it is cited.
    let missed = look_up("zzqxv blorpt").unwrap_err();
    assert_eq!(missed.reason, Some(ErrorReason::OnlineNotFound));
    // One of two words may be misspelt, which takes a second question. No third.
    assert_eq!(asked().len(), 2);

    // An identifier names one work: nothing to choose.
    let named = look_up("W42").unwrap();
    assert!(named.data.get("choices").is_none());
}

#[test]
fn a_work_found_by_words_is_cited_or_saved_only_once_chosen() {
    use ibis_core::contract::picker::*;

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    let before = "@book{atlas, title={Quiet atlas}, author={Moss, Mira}, year={2020}}\n";
    std::fs::write(&path, before).unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let mut session = over_a_file(&path, |_| {}, &engine);
    let mut act = |intent: Value| session.act(&engine, serde_json::from_value(intent).unwrap()).unwrap();
    let enter = |state: &PickerState| json!({"intent":"enter","run_action":true,"shown":state.revision});

    let typed = act(json!({"intent":"type","query":"Invented open lanterns"}));
    let found = act(enter(&typed));
    let section = &found.screen.sections[0];
    assert_eq!(section.title.as_deref(), Some("Found online. Choose the one you mean."));
    let years: Vec<_> = section.rows.iter().map(|row| row.year.as_deref().unwrap()).collect();
    assert_eq!(years, ["2026", "2019"]);
    // Nothing says that one of them is the work: no citation to insert, nothing to save.
    assert!(found.screen.enter_action.is_none() && found.screen.preview.is_none() && found.screen.addition.is_none());
    // A second press of the same Return was made before the list was there.
    let queued = act(enter(&typed));
    assert!(queued.deliver.is_none() && queued.screen.addition.is_none());

    // Return chooses the marked one. It shows what saving writes, and writes nothing yet.
    let second = act(json!({"intent":"move","step":1,"shown":queued.revision}));
    let chosen = act(enter(&second));
    assert!(chosen.deliver.is_none());
    let review = chosen.screen.addition.unwrap().review.unwrap();
    assert!(
        review.contents.contains("2019") && review.contents.contains("Fen"),
        "{}",
        review.contents
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

    // Not that one: the list is back, and a click chooses as well.
    let back = act(json!({"intent":"cancel-lookup-preview"}));
    assert_eq!(back.screen.sections[0].rows.len(), 2);
    assert!(back.screen.addition.is_none());
    let first = &back.screen.sections[0].rows[0].id;
    let clicked = act(json!({"intent":"enter","run_action":false,"shown":back.revision,"clicked":first}));
    assert!(clicked.deliver.is_none());
    let review = clicked.screen.addition.unwrap().review.unwrap();
    assert!(review.contents.contains("Vale"), "{}", review.contents);
    let saved = act(json!({"intent":"confirm-lookup","confirm":review.confirm}));
    assert!(saved.screen.preview.is_some());
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("Invented open lanterns")
    );
}

/// Shift+Return, the row's button, copying and dragging on a work nobody chose. One of
/// the two found is in the library already, where it looks like any other reference.
#[test]
fn no_way_of_using_a_row_takes_a_work_nobody_chose() {
    use ibis_core::contract::picker::*;

    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    let held = "@article{vale2026, title={Invented open lanterns}, author={Vale, Bo}, year={2026}, doi={10.5555/open-lanterns}}\n";
    std::fs::write(
        &path,
        format!("@book{{atlas, title={{Quiet atlas}}, year={{2020}}}}\n{held}"),
    )
    .unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let before = std::fs::read_to_string(&path).unwrap();

    for at in [0, 1] {
        for way in [
            "add",
            "toggle",
            "copy-citation",
            "copy-entry",
            "copy-bibtex",
            "reference-list",
        ] {
            let mut session = over_a_file(&path, |_| {}, &engine);
            let mut act = |intent: Value| session.act(&engine, serde_json::from_value(intent).unwrap());
            act(json!({"intent":"lookup-text","text":"Invented open lanterns"})).unwrap();
            let press = json!({"intent":"online","command":"lookup-online","sends":crate::online::sent("Invented open lanterns")});
            let mut found = act(press).unwrap();
            let rows = &found.screen.sections[0].rows;
            assert_eq!(rows.len(), 2, "{way}");
            let (item, year) = (rows[at].id.clone(), rows[at].year.clone());
            if at > 0 {
                found = act(json!({"intent":"move","step":1,"shown":found.revision})).unwrap();
            }
            assert_eq!(found.highlight.as_ref(), Some(&item));
            let used = match way {
                "add" => json!({"intent":"add","shown":found.revision}),
                "toggle" => json!({"intent":"toggle","item":item}),
                "reference-list" => {
                    json!({"intent":"enter","run_action":true,"shown":found.revision,"variant":"reference-list"})
                }
                copy => json!({"intent":"row-action","item":item,"action":copy}),
            };
            let chosen = act(used).unwrap_or_else(|error| panic!("{way}: {error:?}"));
            // It chose the work and did nothing else with it.
            assert!(chosen.effect.is_none() && chosen.deliver.is_none(), "{way}");
            assert!(chosen.citation.iter().all(|entry| !entry.added), "{way}");
            assert_eq!(chosen.screen.sections[0].rows.len(), 1, "{way}");
            assert_eq!(chosen.screen.sections[0].rows[0].year, year, "{way}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), before, "{way}");
        }

        let mut session = over_a_file(&path, |_| {}, &engine);
        let mut act = |intent: Value| session.act(&engine, serde_json::from_value(intent).unwrap()).unwrap();
        act(json!({"intent":"lookup-text","text":"Invented open lanterns"}));
        let found = act(
            json!({"intent":"online","command":"lookup-online","sends":crate::online::sent("Invented open lanterns")}),
        );
        let item = found.screen.sections[0].rows[at].id.clone();
        for item in [Some(item), None] {
            let request = PickerDragRequest {
                revision: found.revision,
                item,
            };
            assert!(session.drag(&engine, request).is_err());
        }
    }
}

#[test]
fn upload_reviews_bind_text_and_attachments_to_one_native_account_and_never_retry() {
    use crate::home::Words;
    use crate::service::PackReview;
    use ibis_core::contract::Language;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let pdf = folder.path().join("fen.pdf");
    std::fs::write(&pdf, b"%PDF-1.7\ninvented\n").unwrap();
    let library = folder.path().join("refs.bib");
    std::fs::write(
        &library,
        "@article{fen2026lanterns, author={Fen, Rui}, title={Invented lanterns}, year={2026}, file={fen.pdf}}",
    )
    .unwrap();
    let engine = server.engine(folder.path(), true);
    dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));
    let request = serde_json::from_value(json!({
        "items": [{"by": "key", "value": "fen2026lanterns"}], "pdfs": true,
    }))
    .unwrap();
    let words = Words(Language::English);
    let cancel = Cancellation::default();
    let prepare = |slot: usize, token: &str| {
        let mut pack = PackReview::default();
        engine.share_with_review(&request, &cancel, Some(&mut pack)).unwrap();
        let read = |account: ibis_os::secrets::Account<'_>| {
            Ok((crate::service::accounts::UPLOADS[slot].store == account).then(|| token.to_owned()))
        };
        let rows = pack.upload.review(true, words, &cancel, read).unwrap();
        assert!(!serde_json::to_string(&rows).unwrap().contains(token));
        // Accounts nobody added are not offered.
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert!(row.review.contains("Reading list.html") && row.review.contains("Key ID"));
        let account = crate::service::accounts::UPLOADS[slot];
        assert_eq!(row.destination, words.get(account.label));
        assert!(row.review.contains(&crate::service::accounts::key_id(token)));
        assert_eq!(row.review.contains(".pdf"), slot != 2);
        assert!(row.review.lines().any(|line| line == "Reading list"), "{}", row.review);
        if slot == 2 {
            assert!(row.review.contains("PDF"));
        }
        (pack.upload, row.confirmation.clone().unwrap())
    };
    let send = |slot, token: &str| {
        let (plan, id) = prepare(slot, token);
        plan.send(&engine, &id, Words(Language::Spanish), &cancel, |_| {
            Ok(Some(token.to_owned()))
        })
    };

    let mut blocked = crate::service::UploadPlan::default();
    let offline = blocked
        .review(false, words, &cancel, |_| panic!("offline review read a key"))
        .unwrap();
    assert!(offline.iter().all(|offer| offer.confirmation.is_none()));
    for (error, reason) in [
        (ibis_os::secrets::SecretError::Locked, "reason-store-locked"),
        (ibis_os::secrets::SecretError::Denied, "reason-store-denied"),
    ] {
        let rows = blocked
            .review(true, words, &cancel, |_| {
                Err(crate::service::accounts::store_error(error))
            })
            .unwrap();
        // One password store is locked once, not once for each account.
        assert_eq!(rows.len(), 1);
        assert!(rows[0].confirmation.is_none() && rows[0].review == words.get(reason));
    }
    let nobody = blocked.review(true, words, &cancel, |_| Ok(None)).unwrap();
    assert_eq!(nobody.len(), 1);
    assert_eq!(nobody[0].review, words.get("home-upload-setup"));
    let (plan, id) = prepare(0, "invented-token");
    assert!(
        plan.send(&engine, &id, words, &cancel, |_| Ok(Some("changed".into())))
            .is_err()
    );
    let (plan, id) = prepare(1, "sandbox-token");
    let off = server.engine(folder.path(), false);
    assert_eq!(
        plan.send(&off, &id, words, &cancel, |_| panic!("offline read"))
            .err()
            .unwrap()
            .reason,
        Some(ErrorReason::OnlineActionsOff)
    );
    server.engine(folder.path(), true);
    assert!(server.requests.lock().unwrap().is_empty());
    for slot in [0, 2] {
        assert_eq!(
            send(slot, "stale-token").err().unwrap().reason,
            Some(ErrorReason::UploadSignIn)
        );
    }
    let draft = send(0, "invented-token").unwrap();
    assert_eq!(draft.link, "https://zenodo.org/uploads/77");
    let partial = send(1, "partial-token").unwrap();
    assert_eq!(partial.link, "https://sandbox.zenodo.org/uploads/78");
    assert_eq!(partial.message, Words(Language::Spanish).get("home-upload-partial"));
    let unknown = send(2, "lost-gist").unwrap();
    assert_eq!(unknown.link, "https://gist.github.com/");
    assert_eq!(unknown.message, Words(Language::Spanish).get("home-upload-unknown"));
    let gist = send(2, "invented-gist-token").unwrap();
    assert_eq!(gist.link, "https://gist.github.com/invented/abc");

    let (plan, id) = prepare(0, "invented-token");
    std::fs::write(&pdf, b"%PDF-1.7\nreplaced after review\n").unwrap();
    assert!(
        plan.send(&engine, &id, words, &cancel, |_| Ok(Some("invented-token".into())))
            .is_err()
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.iter().filter(|r| r.line.starts_with("POST ")).count(), 6);
    assert!(!requests.iter().any(|r| r.line.contains("publish")));
    let created = requests
        .iter()
        .find(|r| r.line.starts_with("POST /api/deposit") && r.headers.contains("invented-token"))
        .unwrap();
    let metadata: Value = serde_json::from_slice(&created.body).unwrap();
    assert_eq!(metadata["metadata"]["title"], "Reading list");
    assert!(
        metadata["metadata"]["description"]
            .as_str()
            .unwrap()
            .starts_with("<ol>")
    );
    let uploads: Vec<_> = requests
        .iter()
        .filter(|r| r.line.starts_with("PUT /api/files/bucket-77/"))
        .collect();
    assert_eq!(uploads.len(), draft.files.len());
    assert!(
        uploads
            .iter()
            .all(|r| r.headers.contains("authorization: bearer invented-token"))
    );
    assert_eq!(
        uploads
            .iter()
            .find(|r| r.line.contains("Fen%202026%20-%20Invented%20lanterns.pdf"))
            .unwrap()
            .body,
        b"%PDF-1.7\ninvented\n"
    );
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.line.starts_with("PUT /api/files/bucket-78/"))
            .count(),
        1
    );
    let sent: Value = serde_json::from_slice(&requests.last().unwrap().body).unwrap();
    assert_eq!(sent["public"], false);
    assert_eq!(sent["description"], "Reading list");
    let files = sent["files"].as_object().unwrap();
    assert!(
        files
            .values()
            .all(|file| !file["content"].as_str().unwrap().contains("Attachments")),
        "A text-only Gist must not promise an Attachments folder"
    );
    assert!(
        files["References.bib"]["content"]
            .as_str()
            .unwrap()
            .contains("fen2026lanterns")
    );
    assert_eq!(files.len(), gist.files.len());
    assert!(files.keys().all(|n| !n.ends_with(".pdf")));
}

/// A request only shows the pack. The yes belongs to what a person was shown,
/// covers those files and that account, and is spent once.
#[test]
fn an_upload_from_a_command_needs_the_review_a_person_answered() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let pdf = folder.path().join("fen MY PRIVATE NOTES.pdf");
    std::fs::write(&pdf, b"%PDF-1.7\ninvented\n").unwrap();
    let library = folder.path().join("refs.bib");
    std::fs::write(
        &library,
        "@article{fen2026lanterns, author={Fen, Rui}, title={Invented lanterns}, year={2026}, \
         url={https://files.example.org/draft.pdf?token=invented}, file={fen MY PRIVATE NOTES.pdf}}",
    )
    .unwrap();
    let engine = server.engine(folder.path(), true);
    dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));
    let cancel = Cancellation::default();
    let params =
        |to: &str| json!({"pack": {"items": [{"by": "key", "value": "fen2026lanterns"}], "pdfs": true}, "to": to});
    let review = |to: &str, token: Option<&str>| {
        let request = serde_json::from_value(params(to)).unwrap();
        engine
            .review_upload_with(&request, &cancel, |_| Ok(token.map(str::to_owned)))
            .unwrap()
    };
    let with = |token: &'static str| move |_: ibis_os::secrets::Account<'_>| Ok(Some(token.to_owned()));
    let sent = || server.requests.lock().unwrap().len();

    let mut confirmed = params("zenodo");
    confirmed["confirm"] = json!("invented");
    assert!(engine.dispatch(Method::Upload, &confirmed, &cancel).is_err());

    let none = review("gist", None);
    assert!(!none.preview.ready && !none.preview.message.is_empty());
    assert!(none.send_with(&engine, &cancel, with("invented-token")).is_err());

    let shown = review("zenodo", Some("invented-token")).preview;
    assert!(shown.ready);
    // The person sees which of their files goes, and the link that opens one.
    assert!(shown.message.contains("fen MY PRIVATE NOTES.pdf"), "{}", shown.message);
    assert!(!shown.message.contains(&*folder.path().to_string_lossy()));
    assert!(shown.message.contains("draft.pdf?token=invented"), "{}", shown.message);
    assert!(shown.message.contains("the draft’s description"), "{}", shown.message);
    let gist = review("gist", Some("invented-token")).preview;
    assert!(!gist.message.contains("PRIVATE NOTES") && gist.files.iter().all(|file| !file.path.ends_with(".pdf")));

    // Whatever way a link is written, the list that goes out opens it, so the look names it.
    let entry = std::fs::read_to_string(&library).unwrap();
    for link in ["HTTPS://files.example.org/a?key=vale", "files.example.org/a?key=vale"] {
        std::fs::write(
            &library,
            entry.replace("https://files.example.org/draft.pdf?token=invented", link),
        )
        .unwrap();
        dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));
        for to in ["zenodo", "gist"] {
            let shown = review(to, Some("invented-token")).preview;
            assert!(
                shown.message.contains("https://files.example.org/a?key=vale"),
                "{}",
                shown.message
            );
        }
    }
    std::fs::write(&library, entry).unwrap();
    dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));

    // Another account or another file is another question.
    let other = review("zenodo", Some("invented-token"));
    assert!(other.send_with(&engine, &cancel, with("other-token")).is_err());
    let replaced = review("zenodo", Some("invented-token"));
    std::fs::write(&pdf, b"%PDF-1.7\nreplaced after the look\n").unwrap();
    assert!(replaced.send_with(&engine, &cancel, with("invented-token")).is_err());
    assert_eq!(sent(), 0);

    let asked = review("zenodo", Some("invented-token"));
    let list = asked
        .preview
        .files
        .iter()
        .find(|file| file.path.ends_with("Reading list.html"));
    let shown_size = list.unwrap().bytes;
    let done = asked.send_with(&engine, &cancel, with("invented-token")).unwrap();
    let requests = server.requests.lock().unwrap();
    let list = requests
        .iter()
        .find(|request| request.line.contains("Reading%20list.html"));
    assert_eq!(list.unwrap().body.len() as u64, shown_size);
    drop(requests);
    assert_eq!(done.state, crate::service::UploadState::Complete);
    assert_eq!(done.link, "https://zenodo.org/uploads/77");
    let partial = review("zenodo-sandbox", Some("partial-token"))
        .send_with(&engine, &cancel, with("partial-token"))
        .unwrap();
    assert_eq!(partial.state, crate::service::UploadState::Partial);
    assert_eq!(partial.link, "https://sandbox.zenodo.org/uploads/78");
    let unknown = review("gist", Some("lost-gist"))
        .send_with(&engine, &cancel, with("lost-gist"))
        .unwrap();
    assert_eq!(unknown.state, crate::service::UploadState::Unknown);
    // The files and sizes shown for a Gist are those it receives, no attachment among them.
    let gist = review("gist", Some("invented-gist-token"));
    let shown: std::collections::BTreeMap<_, _> =
        gist.preview.files.iter().map(|f| (f.path.clone(), f.bytes)).collect();
    gist.send_with(&engine, &cancel, with("invented-gist-token")).unwrap();
    let body: Value = serde_json::from_slice(&server.requests.lock().unwrap().last().unwrap().body).unwrap();
    let received: std::collections::BTreeMap<_, _> = body["files"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, file)| (name.clone(), file["content"].as_str().unwrap().len() as u64))
        .collect();
    assert_eq!(shown, received);
}

/// Whatever happens to an upload, nothing Ibis says holds the token, and a
/// file changed after the yes stays here.
#[test]
fn no_answer_about_an_upload_holds_its_token() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let pdf = folder.path().join("fen.pdf");
    let shown = b"%PDF-1.7\ninvented one\n";
    std::fs::write(&pdf, shown).unwrap();
    let library = folder.path().join("refs.bib");
    let entry = "@article{fen2026lanterns, author={Fen, Rui}, title={Invented lanterns}, file={fen.pdf}}";
    std::fs::write(&library, entry).unwrap();
    let engine = server.engine(folder.path(), true);
    dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));
    let cancel = Cancellation::default();
    let attempt = |engine: &Engine, to: &str, token: &str, change: bool| {
        let params = json!({"pack": {"items": [{"by": "key", "value": "fen2026lanterns"}], "pdfs": true}, "to": to});
        let request = serde_json::from_value(params).unwrap();
        let review = engine
            .review_upload_with(&request, &cancel, |_| Ok(Some(token.to_owned())))
            .unwrap();
        let mut said = format!("{:?} {}", review.preview, json!(review.preview));
        if change {
            // The same file, length and time: only what it holds gives it away.
            let modified = std::fs::metadata(&pdf).unwrap().modified().unwrap();
            std::fs::write(&pdf, b"%PDF-1.7\ninvented two\n").unwrap();
            let file = std::fs::File::options().write(true).open(&pdf).unwrap();
            file.set_modified(modified).unwrap();
        }
        match review.send_with(engine, &cancel, |_| Ok(Some(token.to_owned()))) {
            Ok(sent) => said.push_str(&format!("{sent:?}")),
            Err(error) => said.push_str(&format!("{error:?} {}", json!(error))),
        }
        assert!(!said.contains(token), "{said}");
    };
    for (to, token) in [
        ("zenodo", "invented-token"),
        ("zenodo", "stale-token"),
        ("zenodo-sandbox", "partial-token"),
        ("gist", "lost-gist"),
        ("gist", "stale-token"),
        ("gist", "invented-gist-token"),
    ] {
        attempt(&engine, to, token, false);
        attempt(&engine.for_ai_app(), to, token, false);
    }
    let sent = server.requests.lock().unwrap().len();
    assert!(sent > 0);
    attempt(&engine, "zenodo", "invented-token", true);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), sent);
    assert!(
        !requests
            .iter()
            .any(|request| request.body.windows(12).any(|part| part == b"invented two"))
    );
}

/// `\nocite{*}` means the bibliography the document names, never the rest of
/// what happens to be open.
#[test]
fn citing_everything_sends_only_the_documents_own_bibliography() {
    let server = Server::new();
    let folder = crate::test_support::scratch().unwrap();
    let engine = server.engine(folder.path(), true);
    let open = |name: &str, key: &str| {
        let path = folder.path().join(name);
        std::fs::write(
            &path,
            format!(
                "@misc{{{key}, title={{Invented {key}}}, url={{https://{key}.example.org/}}}}\n\
                 @misc{{{key}too, title={{Invented {key} too}}, url={{https://{key}too.example.org/}}}}"
            ),
        )
        .unwrap();
        dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":path}));
    };
    open("private.bib", "private");
    open("paper.bib", "paper");
    let cited = |text: &str| {
        let draft = folder.path().join("draft.tex");
        std::fs::write(&draft, text).unwrap();
        let document = engine.online_manuscript(&draft, &Cancellation::default()).unwrap();
        let mut keys: Vec<_> = document.items.iter().map(|item| item.key.clone()).collect();
        keys.sort();
        (keys, document.cites_more)
    };
    assert_eq!(
        cited(r"\cite{private}\nocite{*}"),
        (vec!["record:private".to_owned()], true)
    );
    assert_eq!(
        cited(r"\cite{paper}\nocite{*}\bibliography{paper}"),
        (vec!["record:paper".to_owned(), "record:papertoo".to_owned()], false)
    );
    // Works that nobody looked at are never an all-clear.
    crate::resting::wake();
    let draft = folder.path().canonicalize().unwrap().join("draft.tex");
    std::fs::write(&draft, r"\nocite{*}").unwrap();
    let target = json!({"target":{"scope":"manuscript","document":draft}});
    let reply = engine
        .dispatch(Method::DeadLinkCheck, &target, &Cancellation::default())
        .unwrap();
    let text = reply.text.unwrap();
    assert!(text.contains(r"\nocite{*}"), "{text}");
}

#[test]
fn gist_never_confirms_a_public_or_credential_bearing_reply() {
    let server = Server::new();
    let http = Http::local(server.url.clone());
    for token in ["wrong-audience", "leaked"] {
        assert!(
            gist::create(
                &http,
                token,
                "Lantern",
                &[("list.txt".into(), "Fen".into())],
                &Cancellation::default()
            )
            .is_err()
        );
    }
}

#[test]
fn free_pdfs_are_saved_beside_the_library_attached_and_removed_by_undo_while_unchanged() {
    use crate::request::BibRequest;
    use crate::write::bibtools::BibResult;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let bib = "@article{lee2026,\n  title = {Lantern Use},\n  author = {Lee, Ana},\n  year = 2026,\n  doi = {10.5555/lanterns},\n}\n\n\
        @article{fen2023,\n  title = {Gated},\n  author = {Fen, Tavi},\n  year = 2023,\n  doi = {10.5555/gated},\n}\n\n\
        @article{kai2021,\n  title = {Kept},\n  author = {Kai, Rho},\n  year = 2021,\n  doi = {10.5555/kept},\n  file = {papers/kai.pdf},\n}\n\n\
        @article{own2020,\n  title = {Lantern Use},\n  author = {Lee, Ana},\n  year = 2026,\n  doi = {10.5555/lanterns},\n  bdsk-file-1 = {aW52ZW50ZWQ=},\n}\n\n\
        @article{part2020,\n  title = {Lantern Use},\n  author = {Lee, Ana},\n  year = 2026,\n  doi = {10.5555/lanterns},\n  crossref = {kai2021},\n}\n";
    let path = folder.path().canonicalize().unwrap().join("refs.bib");
    std::fs::write(&path, bib).unwrap();
    std::fs::create_dir(folder.path().join("papers")).unwrap();
    std::fs::write(folder.path().join("papers/kai.pdf"), "%PDF-1.4 kept").unwrap();
    let fix = |apply| BibRequest::Fix {
        path: path.clone(),
        keys: None,
        documents: Vec::new(),
        journals: false,
        capitals: false,
        sort: false,
        files: false,
        pdfs: true,
        set: Vec::new(),
        apply,
    };
    let cancel = Cancellation::default();
    let Ok(BibResult::Preview(preview)) = engine.bib(&fix(None), &cancel) else {
        panic!("no preview");
    };
    let saved_as = "papers/Lee 2026 - Lantern Use.pdf";
    assert_eq!(
        preview
            .free_pdfs
            .iter()
            .map(|pdf| (pdf.key.as_str(), pdf.to.as_str()))
            .collect::<Vec<_>>(),
        [("fen2023", "papers/Fen 2023 - Gated.pdf"), ("lee2026", saved_as)]
    );
    assert!(
        preview.changes.diff.contains(&format!("+  file = {{{saved_as}}},\n")),
        "{}",
        preview.changes.diff
    );
    assert!(!folder.path().join(saved_as).exists());

    let Ok(BibResult::Applied(applied)) = engine.bib(&fix(Some(preview.changes.confirm.clone())), &cancel) else {
        panic!("not applied");
    };
    // The site that sent a web page in place of the PDF is named, and its entry left as it was.
    assert_eq!(applied.not_saved, ["fen2023"]);
    let saved = folder.path().join(saved_as);
    assert_eq!(
        std::fs::read_to_string(&saved).unwrap(),
        "%PDF-1.4\ninvented lanterns\n%%EOF\n"
    );
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(written.contains(&format!("file = {{{saved_as}}}")));
    assert!(!written.contains("Gated.pdf"));
    assert!(!folder.path().join("papers/Fen 2023 - Gated.pdf").exists());

    // Undo leaves the PDF, which the person may have written in, and says where.
    let undo = |token| {
        engine.bib(
            &BibRequest::Undo {
                path: path.clone(),
                token,
            },
            &cancel,
        )
    };
    let token = applied.undo.unwrap();
    std::fs::write(&saved, "%PDF-1.4 annotated").unwrap();
    assert_eq!(
        undo(token),
        Ok(BibResult::Undone {
            pdfs: vec![saved_as.into()]
        })
    );
    assert_eq!(std::fs::read(&saved).unwrap(), b"%PDF-1.4 annotated");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), bib);
    assert!(folder.path().join("papers/kai.pdf").exists());
}

#[test]
fn an_addition_to_no_named_library_goes_to_the_one_open_library_that_takes_additions() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let open = |name: &str| {
        let path = folder.path().join(name);
        std::fs::write(
            &path,
            "@book{fen2024atlas,\n  title = {An Atlas of Lights},\n  year = {2024}\n}\n",
        )
        .unwrap();
        dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":path}));
        path
    };
    let made = open("My References.bib");
    let add = json!({
        "destination":{"kind":"library"},
        "record":{"type":"book","title":"Invented Signals","author":[{"family":"Vale"}],"issued":{"date-parts":[[2025]]}}
    });
    let preview = dispatch(&engine, Method::AddLookup, add.clone());
    let place = preview["preview"]["changes"]["file"].as_str().unwrap();
    assert_eq!(
        // Windows keeps its temporary folder in the home folder, which is shown as `~`.
        crate::settings::resolve_path(place, std::env::home_dir().as_deref()),
        ibis_sources::plain_disk(&made.canonicalize().unwrap())
    );
    let mut confirmed = add.clone();
    confirmed["confirm"] = preview["preview"]["changes"]["confirm"].clone();
    let added = dispatch(&engine, Method::AddLookup, confirmed);
    assert!(
        std::fs::read_to_string(&made)
            .unwrap()
            .contains("title = {Invented Signals}")
    );
    dispatch(&engine, Method::UndoLookup, json!({"undo":added["undo"]}));
    assert!(!std::fs::read_to_string(&made).unwrap().contains("Invented Signals"));
    // With two that could take it, Ibis does not guess.
    open("Other.bib");
    let error = engine
        .dispatch(Method::AddLookup, &add, &Cancellation::default())
        .unwrap_err();
    assert_eq!(error.refusal, Some(ibis_core::contract::write::WriteProblem::NoTarget));
}

#[test]
fn a_pasted_reference_becomes_the_one_work_it_names_or_nothing() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let lookup = |text: &str| engine.dispatch(Method::Lookup, &json!({ "identifier": text }), &Cancellation::default());
    let sent = |needle: &str| {
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|request| request.line.contains(needle))
            .count()
    };

    // Copied from a numbered list in a PDF: the line break and number go,
    // and the DOI it gives is looked up, not searched.
    let pasted =
        "[3] Fen, R. (2025). The invented lantern trial.\nInvented Signals, 3, 1-9. https://doi.org/10.5555/lanterns";
    assert!(super::lookup_input::accepts_text(pasted));
    let found = lookup(pasted).unwrap().data;
    assert_eq!(found["record"]["title"], "The invented lantern trial");
    assert_eq!(sent("search="), 0);
    assert_eq!(sent("query.bibliographic="), 0);

    // A DOI that belongs to another work is a typo: nothing is offered.
    let wrong = lookup("Moss, T. (2024). An invented lamp. doi:10.5555/lanterns").unwrap_err();
    assert_eq!(wrong.reason, Some(ErrorReason::OnlineNotFound));

    // No DOI: the one work with its title, author and year.
    let found = lookup("Fen, R. (2025). Invented beacon study. Invented Signals, 3, 1-9.")
        .unwrap()
        .data;
    assert_eq!(found["record"]["DOI"], "10.5555/beacon");
    assert_eq!(found["record"]["title"], "Invented beacon study");

    // A reference no service holds is not found, never the first search hit.
    let missing = lookup("Moss, T. (2024). An invented lamp that never was.").unwrap_err();
    assert_eq!(missing.reason, Some(ErrorReason::OnlineNotFound));

    // A plain title is still a search, and so is one that only has a year.
    let found = lookup("Invented open lanterns").unwrap().data;
    assert_eq!(found["choices"][0]["record"]["title"], "Invented open lanterns");
    let found = lookup("Lanterns (2024). Invented open").unwrap().data;
    assert_eq!(found["choices"][0]["record"]["title"], "Invented open lanterns");

    // Several references are never folded into the first one.
    let list = "1. Fen, R. (2025). The invented lantern trial. doi:10.5555/lanterns\n\
                2. Fen, R. (2025). Invented beacon study. doi:10.5555/beacon";
    assert_eq!(lookup(list).unwrap_err().reason, Some(ErrorReason::OnlineInput));

    // With Crossref off, OpenAlex's own record of the one matching work serves.
    std::fs::write(
        folder.path().join("settings.json"),
        r#"{"online_actions":true,"online_services":["openalex"]}"#,
    )
    .unwrap();
    let found = lookup("Vale, B. (2026). Invented open lanterns.").unwrap().data;
    assert_eq!(found["record"]["title"], "Invented open lanterns");
    assert_eq!(found["record"]["DOI"], "10.5555/open-lanterns");
}

#[test]
fn only_one_redirect_to_a_doi_registry_is_allowed() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let lookup = |suffix: &str| {
        engine.dispatch(
            Method::Lookup,
            &json!({"identifier":format!("10.5555/{suffix}")}),
            &Cancellation::default(),
        )
    };
    assert_eq!(lookup("alias").unwrap().data["record"]["DOI"], "10.5555/lanterns");
    assert_eq!(
        lookup("unsafe").unwrap_err().reason,
        Some(ErrorReason::OnlineDoiRegistry)
    );
    assert_eq!(lookup("again").unwrap_err().reason, Some(ErrorReason::OnlineService));
    let sent = server.requests.lock().unwrap();
    let paths: Vec<_> = sent.iter().map(|r| r.line.split_whitespace().nth(1).unwrap()).collect();
    assert_eq!(
        paths,
        [
            "/10.5555/alias",
            "/10.5555/lanterns",
            "/10.5555/unsafe",
            "/works/https://doi.org/10.5555/unsafe",
            "/10.5555/again",
            "/10.5555/alias"
        ]
    );
}

#[test]
fn explicitly_named_packages_use_only_their_own_registry() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    std::fs::write(
        folder.path().join("settings.json"),
        r#"{"online_actions":true,"online_services":[]}"#,
    )
    .unwrap();
    for (identifier, id) in [
        ("PyPI:lantern-kit", "pypi:lantern-kit"),
        ("cran:glowplot", "cran:glowplot"),
        ("npm:@invented/lamp", "npm:@invented/lamp"),
        ("github:invented/lantern", "github:invented/lantern"),
        ("https://github.com/invented/lantern.git", "github:invented/lantern"),
        ("zenodo:1234567", "zenodo:1234567"),
        ("https://zenodo.org/records/1234567", "zenodo:1234567"),
        ("10.5281/zenodo.1234567", "zenodo:1234567"),
    ] {
        let result = dispatch(&engine, Method::Lookup, json!({"identifier":identifier}));
        assert_eq!(result["record"]["id"], id);
    }
    assert_eq!(server.requests.lock().unwrap().len(), 8);
}

#[test]
fn catalogue_switches_and_hosts_have_one_owner() {
    crate::resting::wake();
    assert!(services().eq(OnlineService::ALL.map(|service| (service, service.id()))));
    let mut hosts = BTreeSet::new();
    for source in CATALOGUES {
        for host in source.hosts {
            assert!(hosts.insert(host), "duplicate catalogue host {host}");
        }
    }
}

#[test]
fn cancelled_lookup_cannot_send_another_request() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let cancel = Cancellation::default();
    let http = engine.online_http(&cancel).unwrap();
    cancel.cancel();
    assert_eq!(
        lookup_openalex::having(&http, &["Lanterns"]).err().unwrap().code,
        ErrorCode::Cancelled
    );
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn legal_terms_in_titles_allow_lookup() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let lookup = |text: &str| engine.dispatch(Method::Lookup, &json!({"identifier":text}), &Cancellation::default());
    for (title, doi) in [
        ("Reading Vale v. Dune", "10.5555/law"),
        ("Reading 12 U.S.C. § 345", "10.5555/statute"),
    ] {
        let exact = format!("Fen, R. (2025). {title}. https://doi.org/{doi}");
        assert_eq!(lookup(&exact).unwrap().data["record"]["DOI"], doi);

        // Neither registry record includes the journal, volume or pages.
        let reference = format!("Fen, R. (2025). {title}. Invented Signals, 3, 1-9. https://doi.org/{doi}");
        let offered = lookup(&reference).unwrap().data;
        assert!(offered["record"].is_null());
        assert_eq!(offered["choices"].as_array().unwrap().len(), 1);
        assert_eq!(offered["choices"][0]["record"]["DOI"], doi);
    }

    for title in ["Open lanterns under § 230", "Invented open lanterns v. mirrors"] {
        lookup(title).unwrap();
    }
}

#[test]
fn github_release_errors_are_not_missing_releases() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let lookup = |id: &str| engine.dispatch(Method::Lookup, &json!({"identifier":id}), &Cancellation::default());
    assert_eq!(
        lookup("github:invented/unreleased").unwrap().data["record"]["issued"]["date-parts"][0][0],
        2008
    );
    assert_eq!(
        lookup("github:invented/busy").unwrap_err().reason,
        Some(ErrorReason::OnlineLimited)
    );
}

#[test]
fn off_list_registry_uses_only_the_doi_at_openalex() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let lookup = || {
        engine.dispatch(
            Method::Lookup,
            &json!({"identifier":"10.5555/other-registry"}),
            &Cancellation::default(),
        )
    };
    assert_eq!(lookup().unwrap().data["record"]["title"], "Dune Maps");
    std::fs::write(
        folder.path().join("settings.json"),
        r#"{"online_actions":true,"online_services":["crossref"]}"#,
    )
    .unwrap();
    assert_eq!(lookup().unwrap_err().reason, Some(ErrorReason::OnlineDoiRegistry));
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(
        requests[1]
            .line
            .starts_with("GET /works/https://doi.org/10.5555/other-registry ")
    );
}

fn sent_to_zotero(record: serde_json::Value) -> serde_json::Value {
    crate::online::zotero_item(
        &ibis_core::citable::CitableFields::new(record.as_object().unwrap().clone()),
        None,
    )
}

#[test]
fn zotero_keeps_name_parts() {
    let item = sent_to_zotero(json!({"type":"book","author":[
        {"family":"Vale","non-dropping-particle":"de la","given":"Ana Lee","suffix":"Jr."},
        {"family":"林","given":"明","dropping-particle":"van"},
        {"family":"<i>Vale</i>","given":"<span class=\"nocase\">X</span>","suffix":"Jr."}
    ]}));
    assert_eq!(item["creators"][0]["lastName"], "de la Vale");
    assert_eq!(item["creators"][0]["firstName"], "Ana Lee, Jr.");
    assert_eq!(item["creators"][1]["firstName"], "明 van");
    assert_eq!(item["creators"][2]["firstName"], "X, Jr.");
    assert_eq!(item["creators"][2]["lastName"], "Vale");
}

#[test]
fn zotero_keeps_item_kinds() {
    for (kind, expected) in [
        ("software", "computerProgram"),
        ("dataset", "dataset"),
        ("patent", "patent"),
        ("speech", "presentation"),
        ("map", "map"),
        ("graphic", "artwork"),
        ("interview", "interview"),
        ("entry-encyclopedia", "encyclopediaArticle"),
    ] {
        let item = sent_to_zotero(json!({"type":kind,"version":"1.2","publisher":"Reed","container-title":"Atlas"}));
        assert_eq!(item["itemType"], expected);
        if kind == "software" {
            assert_eq!(item["versionNumber"], "1.2");
            assert_eq!(item["company"], "Reed");
        }
        if kind == "entry-encyclopedia" {
            assert_eq!(item["encyclopediaTitle"], "Atlas");
        }
    }
}

#[test]
fn zotero_keeps_date_ranges_and_qualifiers() {
    let open = sent_to_zotero(json!({"type":"book","issued":{"date-parts":[[1990],[]]}}));
    assert_eq!(open["date"], "1990");
    for (issued, expected) in [
        (json!({"date-parts":[[1990],[1992]]}), "1990/1992"),
        (
            json!({"date-parts":[[1990,3],[1992,4]],"circa":true}),
            "ca. 1990-03/1992-04",
        ),
        (json!({"date-parts":[[1990]],"season":2}), "Summer 1990"),
        (
            json!({"date-parts":[[1990]],"season":"Early Spring"}),
            "Early Spring 1990",
        ),
    ] {
        let (item, read) = through_zotero(&json!({"type":"book","id":"atlas","title":"Atlas","issued":issued}));
        assert_eq!(item["date"], expected);
        if expected.contains('/') {
            assert_eq!(read["issued"], issued);
        } else {
            assert!(read["issued"]["season"].is_string(), "{read}");
        }
    }
}

fn large_review(path: &std::path::Path) -> Value {
    let bib = (0..205)
        .map(|i| format!("@article{{x{i:03},title={{Study {i}}},author={{Fen, R.}},doi={{10.5555/x{i:03}}}}}\n"))
        .collect::<String>();
    std::fs::write(path, bib).unwrap();
    json!({"target":{"scope":"bib","path":path}})
}

#[test]
fn free_copy_quote_consent_is_specific_and_never_available_to_ai() {
    use ibis_core::contract::Language;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let cancel = Cancellation::default();
    let check = |engine: &Engine, doi: &str, quote: &str, token: Option<&str>| {
        engine.check_free_copy(doi, quote, token, Some(Language::English), &cancel)
    };
    let doi = "10.5555/lanterns";
    let words = "private invented wording";
    let preview = check(&engine, doi, words, None).unwrap();
    assert!(preview.message.contains(doi) && preview.message.contains("reader@example.org"));
    assert!(!preview.message.contains(words));
    let FreeCopyOutcome::Preview { confirm } = preview.outcome else {
        panic!()
    };
    let yes = Some(confirm.as_str());
    assert!(check(&engine.for_ai_app(), doi, words, yes).is_err());
    assert!(check(&engine, "not a DOI", words, yes).is_err());
    assert!(check(&engine, doi, "  ", yes).is_err());
    assert!(check(&engine, doi, &"a".repeat(1025), yes).is_err());
    for (doi, quote) in [(doi, "changed"), ("10.5555/other", words)] {
        assert!(matches!(
            check(&engine, doi, quote, yes).unwrap().outcome,
            FreeCopyOutcome::Preview { .. }
        ));
    }
    let path = folder.path().join("settings.json");
    let settings = std::fs::read_to_string(&path).unwrap();
    let mut pinned = unpaywall_ready(&engine, &cancel).unwrap().http;
    pinned.pin_unpaywall_email().unwrap();
    std::fs::write(&path, settings.replace("reader@", "another@")).unwrap();
    assert!(
        pinned
            .download(&Url::parse("https://example.invalid/lanterns.pdf").unwrap())
            .is_err()
    );
    assert_eq!(
        lookup_unpaywall::check(&pinned, doi.into()).status,
        OpenAccessStatus::CouldNotCheck
    );
    assert!(matches!(
        check(&engine, doi, words, yes).unwrap().outcome,
        FreeCopyOutcome::Preview { .. }
    ));
    std::fs::write(
        &path,
        r#"{"online_actions":true,"online_services":["crossref"],"unpaywall_email":"reader@example.org"}"#,
    )
    .unwrap();
    assert!(check(&engine, doi, words, yes).is_err());
    cancel.cancel();
    assert!(check(&engine, doi, words, yes).is_err());
    assert!(server.requests.lock().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn free_copy_quote_uses_only_the_doi_and_discards_the_pdf() {
    use ibis_core::contract::Language;
    use std::os::unix::fs::PermissionsExt;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("invented-ibis");
    let words = "private silver lighthouse";
    let read = json!({"read": {"pages": 2, "labels": ["35", "36"], "text": ["A private silver", "lighthouse stood."]}});
    std::fs::write(
        &program,
        format!("#!/bin/sh\ngrep -q 'invented lanterns' || exit 1\nprintf '%s' '{read}'\n"),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let engine = server
        .engine(folder.path(), true)
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    let check = |doi: &str, token: Option<&str>| {
        engine
            .check_free_copy(doi, words, token, Some(Language::English), &Cancellation::default())
            .unwrap()
    };
    for (doi, expected) in [
        (
            "10.5555/lanterns",
            FreeCopyOutcome::Found {
                pages: Some("35–36".into()),
            },
        ),
        ("10.5555/gated", FreeCopyOutcome::Unchecked),
        ("10.5555/missing", FreeCopyOutcome::NoCopy),
    ] {
        let FreeCopyOutcome::Preview { confirm } = check(doi, None).outcome else {
            panic!()
        };
        let answer = check(doi, Some(confirm.as_str()));
        assert_eq!(answer.outcome, expected);
        assert!(!json!(answer).to_string().contains("private"));
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2);
    }
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert!(
        requests[0]
            .line
            .contains("/v2/10.5555/lanterns?email=reader%40example.org")
    );
    assert!(requests[1].line.starts_with("GET /lanterns.pdf "));
    for request in requests.iter() {
        assert!(request.body.is_empty());
        assert!(!format!("{request:?}").to_lowercase().contains("private"));
    }
}

#[test]
fn free_copy_limit_counts_only_new_requests() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let target = large_review(&folder.path().join("large.bib"));
    let first = dispatch(&engine, Method::OpenAccess, target.clone());
    assert_eq!(server.requests.lock().unwrap().len(), 200);
    let second = dispatch(&engine, Method::OpenAccess, target);
    assert_eq!(server.requests.lock().unwrap().len(), 205);
    assert_eq!(first["not_checked"], 5);
    assert_eq!(second["not_checked"], 0);
    assert_eq!(second["checks"].as_array().unwrap().len(), 205);
}

#[test]
fn large_reviews_reach_the_last_work_on_retry() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let target = large_review(&folder.path().join("large.bib"));
    for method in [Method::CheckIdentifiers, Method::SuggestNames] {
        assert_eq!(dispatch(&engine, method, target.clone())["not_checked"], 5);
        server.requests.lock().unwrap().clear();
        dispatch(&engine, method, target.clone());
        assert!(
            server
                .requests
                .lock()
                .unwrap()
                .iter()
                .any(|request| request.line.contains("x204"))
        );
    }
}

#[test]
fn an_orcid_person_must_fit_only_one_author() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("authors.bib");
    for other in ["R.", "Rui Lan"] {
        std::fs::write(
            &path,
            format!(
                "@article{{fen,title={{Invented Atlas}},author={{Fen, R. and Fen, {other}}},doi={{10.5555/lanterns}}}}"
            ),
        )
        .unwrap();
        let names = dispatch(
            &engine,
            Method::SuggestNames,
            json!({"target":{"scope":"bib","path":path}}),
        );
        assert_eq!(names["changes"], json!([]));
    }
}

/// What a check says of `text`, and every request it sent, in order.
fn checked_online(text: &str) -> (Vec<crate::verification::VerifiedCitation>, Vec<String>, String) {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let request = crate::VerifyRequest {
        text: text.into(),
        online: true,
        search: false,
        related: None,
    };
    let checked = server
        .engine(folder.path(), true)
        .verify(&request, &Cancellation::default())
        .unwrap()
        .value;
    let said = checked.report(ibis_core::contract::Language::default());
    let sent = server.requests.lock().unwrap();
    let sent = sent
        .iter()
        .map(|request| request.line.split_whitespace().nth(1).unwrap().to_owned())
        .collect();
    (checked.citations, sent, said)
}

/// PubMed copies a reference with its DOI, PMID and PMCID on one line.
#[test]
fn one_identifier_of_each_kind_on_a_line_is_one_work() {
    use crate::service::verification::VerificationStatus as Status;
    let copied = "Vale B, Moss T. Invented lantern use. Inv Signals. 2025 Jan;1(2):3-4. \
                  doi: 10.5555/lanterns. PMID: 1234567; PMCID: PMC12345.";
    let (rows, sent, _) = checked_online(copied);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].status, Status::FoundOnline);
    assert_eq!(sent, ["/10.5555/lanterns", "/works/10.5555/lanterns"]);

    // Two DOIs are two works.
    let (rows, sent, _) = checked_online("Compare 10.5555/lanterns and 10.5555/beacon, PMID: 1234567.");
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert_eq!(
        sent,
        [
            "/10.5555/lanterns",
            "/10.5555/beacon",
            "/lit/ctxp/v1/pubmed/?id=1234567&format=csl",
            "/works/10.5555/lanterns",
            "/works/10.5555/beacon"
        ]
    );
}

#[test]
fn a_service_that_failed_is_remembered_when_another_answers_with_other_work() {
    use crate::service::verification::{VerificationProblem as Problem, VerificationStatus as Status};
    let (rows, sent, _) =
        checked_online("Vale, B. (2025). An invented lamp. https://doi.org/10.5555/paused PMID:1234567");
    assert_eq!(rows[0].status, Status::NotChecked, "{rows:?}");
    assert_eq!(rows[0].problems, [Problem::TitleMismatch, Problem::OnlineUnavailable]);
    assert_eq!(sent, ["/10.5555/paused", "/lit/ctxp/v1/pubmed/?id=1234567&format=csl"]);
}

#[test]
fn a_wrong_identifier_is_shown_beside_the_work_the_next_one_finds() {
    use crate::service::verification::{
        VerificationProblem as Problem, VerificationSource as Source, VerificationStatus as Status,
    };
    let text = "Vale, B. (2025). Invented lantern use. https://doi.org/10.5555/beacon PMID:1234567";
    let (rows, sent, _) = checked_online(text);
    assert_eq!(
        (rows[0].status, rows[0].source),
        (Status::FoundOnline, Some(Source::Pubmed)),
        "{rows:?}"
    );
    assert_eq!(rows[0].problems, [Problem::DoiMismatch]);
    assert_eq!(sent, ["/10.5555/beacon", "/lit/ctxp/v1/pubmed/?id=1234567&format=csl"]);

    let text = "Vale, B. (2026). Invented tides. PMID:1234567 arXiv:2601.00005";
    let (rows, sent, _) = checked_online(text);
    assert_eq!(rows[0].source, Some(Source::Arxiv), "{rows:?}");
    assert_eq!(rows[0].problems, [Problem::IdentifierMismatch]);
    assert_eq!(
        sent,
        [
            "/lit/ctxp/v1/pubmed/?id=1234567&format=csl",
            "/api/query?id_list=2601.00005",
            "/works/10.48550/arxiv.2601.00005"
        ]
    );

    // Alone, it finds nothing.
    let (rows, ..) = checked_online("Vale, B. (2025). An invented lamp. https://doi.org/10.5555/beacon");
    assert_eq!(rows[0].status, Status::NotFound);
}

#[test]
fn a_version_arxiv_did_not_answer_for_is_never_said_to_be_found() {
    use crate::service::verification::{VerificationProblem as Problem, VerificationStatus as Status};
    let text = "Vale, B. (2026). Invented tides. arXiv:2601.00005v2\narXiv:2601.00005v2";
    let (rows, sent, said) = checked_online(text);
    for row in &rows {
        assert_eq!(row.status, Status::FoundOnline, "{row:?}");
        assert_eq!(row.problems, [Problem::VersionNotChecked]);
        assert_eq!(row.online_identifier.as_deref(), Some("arxiv:2601.00005"));
    }
    assert!(
        said.contains("arXiv:2601.00005\u{2069}") || said.ends_with("arXiv:2601.00005"),
        "{said}"
    );
    // Two rows ask once. The last is Crossref, about retractions.
    assert_eq!(
        sent,
        [
            "/api/query?id_list=2601.00005v2",
            "/api/query?id_list=2601.00005",
            "/works/10.48550/arxiv.2601.00005"
        ]
    );
}

/// The line before a lookup names every identifier the lookup may ask about.
#[test]
fn a_pasted_reference_shows_each_identifier_it_may_send() {
    let shown = |text: &str| super::lookup_input::leaves(text).map(|(query, _)| query);
    let text = "Vale, B. (2025). Invented lantern use. https://doi.org/10.5555/beacon PMID:1234567";
    assert_eq!(shown(text).as_deref(), Some("10.5555/beacon, 1234567"));
    assert_eq!(shown("arXiv:2601.00005v2").as_deref(), Some("2601.00005v2"));
    // Refused, so nothing is said to leave.
    assert_eq!(shown("gem:lamp"), None);
}

#[test]
fn a_pasted_reference_with_a_wrong_doi_is_found_by_its_next_identifier() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let look_up = |text: &str| engine.dispatch(Method::Lookup, &json!({"identifier": text}), &Cancellation::default());
    let found = look_up("Vale, B. (2025). Invented lantern use. https://doi.org/10.5555/beacon PMID:1234567").unwrap();
    assert_eq!(found.data["record"]["title"], "Invented lantern use");
    let error = look_up("Vale, B. (2025). An invented lamp. https://doi.org/10.5555/paused PMID:1234567").unwrap_err();
    assert_eq!(error.code, ErrorCode::SourceUnavailable);
    let sent: Vec<_> = (server.requests.lock().unwrap().iter())
        .map(|request| request.line.split_whitespace().nth(1).unwrap().to_owned())
        .collect();
    assert_eq!(
        sent,
        [
            "/10.5555/beacon",
            "/lit/ctxp/v1/pubmed/?id=1234567&format=csl",
            "/10.5555/paused",
            "/lit/ctxp/v1/pubmed/?id=1234567&format=csl"
        ]
    );
}

#[test]
fn a_matching_pmid_with_its_own_doi_requires_a_choice() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let text = "Vale, B. (2025). Invented lantern use. https://doi.org/10.5555/beacon PMID:4321123";
    let found = dispatch(&engine, Method::Lookup, json!({"identifier":text}));
    assert!(found["record"].is_null());
    assert_eq!(found["choices"][0]["record"]["DOI"], "10.5555/lantern-use");
    let wrong = text.replace("Vale, B.", "Moss, B.");
    let error = engine
        .dispatch(Method::Lookup, &json!({"identifier":wrong}), &Cancellation::default())
        .unwrap_err();
    assert_eq!(error.reason, Some(ErrorReason::OnlineNotFound));
}

#[test]
fn chosen_verification_sends_the_doi_alone() {
    let (_, requests, _) =
        checked_online("Fen, R. (2025). Invented beacon study. https://press.example/10.5555/beacon?token=quiet#memo");
    assert_eq!(requests, ["/10.5555/beacon", "/works/10.5555/beacon"]);
}

#[test]
fn verification_sends_only_the_doi_in_a_protocol_relative_address() {
    for link in [
        "localhost/?doi=10.5555/beacon&token=quiet",
        "localhost/view?doi=10.5555/beacon&token=quiet",
        "localhost/#10.5555/beacon?token=quiet",
        "10.0.0.1/10.5555/beacon?token=quiet",
        "127.0.0.1/#ref=10.5555/beacon?token=quiet",
    ] {
        let (_, sent, _) = checked_online(&format!("Fen, R. (2025). Invented beacon study. {link}"));
        assert!(sent.is_empty(), "{sent:?}");
    }
    for link in [
        "//press.example/10.5555/beacon?token=quiet#memo",
        "[paper](//press.example/10.5555/beacon?token=quiet)",
        r#"href="//press.example/10.5555/beacon?token=quiet""#,
        "URL:press.example/10.5555/beacon?token=quiet",
    ] {
        let (_, sent, _) = checked_online(&format!("Fen, R. (2025). Invented beacon study. {link}"));
        assert_eq!(sent, ["/10.5555/beacon", "/works/10.5555/beacon"], "{link}");
    }
}

#[test]
fn a_page_prefix_cannot_hide_conflicting_pages() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let lookup = |pages: &str| {
        let text = format!("Fen, R. (2025). Invented beacon study. Invented Signals, 3, {pages}. doi:10.5555/beacon");
        engine.dispatch(Method::Lookup, &json!({"identifier":text}), &Cancellation::default())
    };
    for pages in ["pp. 14–19", "p. 14"] {
        assert_eq!(lookup(pages).unwrap_err().reason, Some(ErrorReason::OnlineNotFound));
    }
    assert_eq!(lookup("pp. 1–9").unwrap().data["record"]["DOI"], "10.5555/beacon");
    let unclear = lookup("article no. 19").unwrap().data;
    assert!(unclear["record"].is_null());
    assert_eq!(unclear["choices"][0]["record"]["DOI"], "10.5555/beacon");
}

#[test]
fn a_pasted_publication_keeps_labels_and_abbreviations() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let short = "Fen, R. (2025). Invented range. Invented Signals, vol. 3, no. 2, pp. 345-58. doi:10.5555/range";
    let result = dispatch(&engine, Method::Lookup, json!({"identifier": short}));
    assert_eq!(result["record"]["DOI"], "10.5555/range");
    let first = short.replace("pp. 345-58", "p. 345");
    let result = dispatch(&engine, Method::Lookup, json!({"identifier": first}));
    assert!(result["record"].is_null());
    assert_eq!(result["choices"][0]["record"]["DOI"], "10.5555/range");
    let lookup = |details: &str| {
        let text = format!("Fen, R. (2025). Invented beacon study. {details}. doi:10.5555/beacon");
        engine.dispatch(Method::Lookup, &json!({"identifier":text}), &Cancellation::default())
    };
    for bad in [
        "Invented Signals, vol. 3, pp. 14-19",
        "Invented Signals, vol. 3, no. 2, pp. 14-19",
        "Inv. Signals, 3, 14-19",
    ] {
        assert_eq!(
            lookup(bad).unwrap_err().reason,
            Some(ErrorReason::OnlineNotFound),
            "{bad}"
        );
    }
    for unclear in [
        "Inv. Signals, 3, 1-9",
        "The Invented Signals, 3, 1-9",
        "Invented Signals, vol. 4, 3, 1–9",
        "Invented Signals 3 (2025) 1–9",
        "Invented Signals, 3(2–3), 14-19",
        "Invented Signals 3:14-19",
        "In A. Vale (Ed.), Invented Handbook (pp. 1-9)",
    ] {
        let data = lookup(unclear).unwrap().data;
        assert!(data["record"].is_null(), "{unclear}");
        assert_eq!(data["choices"][0]["record"]["DOI"], "10.5555/beacon");
    }
}

#[test]
fn verification_does_not_confirm_an_earlier_draft_by_its_work_doi() {
    use crate::service::verification::VerificationStatus;
    let text = "Fen, R. (2026). The invented beacon trial. doi:10.48550/arxiv.2601.00001 arXiv:2601.00001v3";
    let (rows, sent, _) = checked_online(text);
    assert_eq!(sent, ["/api/query?id_list=2601.00001v3"]);
    assert_ne!(rows[0].status, VerificationStatus::FoundOnline);
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let path = folder.path().join("draft.bib");
    std::fs::write(
        &path,
        "@article{first,title={The invented beacon trial},doi={10.48550/arxiv.2601.00001},number={arXiv:2601.00001v1}}",
    )
    .unwrap();
    let cancel = Cancellation::default();
    engine.open_file(&path, &cancel).unwrap();
    let request = crate::VerifyRequest {
        text: text.into(),
        online: false,
        search: false,
        related: None,
    };
    let row = &engine.verify(&request, &cancel).unwrap().value.citations[0];
    assert_ne!(row.status, VerificationStatus::FoundInLibrary);
    assert!(row.key.is_none());
    let path = folder.path().join("preprints.bib");
    std::fs::write(
        &path,
        "@misc{third,title={The invented beacon trial},eprint={2601.00001v3},archivePrefix={arXiv}}",
    )
    .unwrap();
    engine.open_file(&path, &cancel).unwrap();
    let row = &engine.verify(&request, &cancel).unwrap().value.citations[0];
    assert_eq!(row.status, VerificationStatus::FoundInLibrary);
    assert_eq!(row.key.as_deref(), Some("third"));
}

#[test]
fn a_pasted_journal_doi_is_not_replaced_by_a_versioned_preprint() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let text = "Fen, R. (2025). Invented beacon study. doi:10.5555/beacon arXiv:2601.00001v3";
    assert_eq!(lookup_input::leaves(text).unwrap().0, "10.5555/beacon");
    let result = dispatch(&engine, Method::Lookup, json!({"identifier":text}));
    assert_eq!(result["record"]["DOI"], "10.5555/beacon");
    let sent = server.requests.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].line.starts_with("GET /10.5555/beacon "));
}

#[test]
fn a_pasted_arxiv_version_takes_precedence_over_the_work_doi() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let text = "Fen, R. (2026). The invented beacon trial. doi:10.48550/arxiv.2601.00001 arXiv:2601.00001v3";
    assert_eq!(lookup_input::leaves(text).unwrap().0, "2601.00001v3");
    let result = engine.dispatch(Method::Lookup, &json!({"identifier":text}), &Cancellation::default());
    assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
    let sent = std::mem::take(&mut *server.requests.lock().unwrap());
    assert_eq!(sent.len(), 1);
    assert!(sent[0].line.starts_with("GET /api/query?id_list=2601.00001v3 "));
    let exact = "Vale, B. (2026). Invented preprint. doi:10.48550/arxiv.9999.12345 arXiv:9999.12345v2";
    let result = dispatch(&engine, Method::Lookup, json!({"identifier":exact}));
    assert_eq!(result["record"]["number"], "arXiv:9999.12345v2");
}

#[test]
fn chosen_author_must_be_present_in_a_search() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let request = crate::VerifyRequest {
        text: "Moss, T. (2025). Invented shore.".into(),
        online: true,
        search: true,
        related: None,
    };
    let checked = engine.verify(&request, &Cancellation::default()).unwrap();
    assert!(checked.value.citations[0].doi.is_none());
}

#[test]
fn chosen_reference_must_match_the_final_record() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    for text in [
        "Moss, T. (2025). Invented marsh.",
        "Fen, T. (2025). Invented beacon study. doi:10.5555/beacon",
        "Fen, R. (2025). Invented beacon study. Other Journal, 3. doi:10.5555/beacon",
        "Fen, R. (2025). Invented beacon study. Invented Signals, 3, 10-12. doi:10.5555/beacon",
        "Fen, R. (2025). Invented beacon study. Invented Signals, 3(2), 10-12. doi:10.5555/beacon",
        "Fen, R. (2023). Invented beacon study. doi:10.5555/beacon",
        "Moss, T. (2025). Invented beacon study.",
    ] {
        let error = engine
            .dispatch(Method::Lookup, &json!({"identifier":text}), &Cancellation::default())
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }
}

#[test]
fn chosen_publisher_path_waits_and_shows_the_address() {
    use ibis_core::contract::picker::*;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    std::fs::write(&path, "@book{atlas,title={Quiet atlas}}").unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let mut session = over_a_file(&path, |_| {}, &engine);
    let link = "https://press.example/10.5555/lamp/privatepass";
    let shown = session
        .act(&engine, PickerIntent::LookupText { text: link.into() })
        .unwrap();
    assert!(server.requests.lock().unwrap().is_empty());
    assert!(shown.screen.lookup_line.unwrap().contains(link));
}

#[test]
fn chosen_identifiers_only_never_searches_titles() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("refs.bib");
    std::fs::write(
        &path,
        "@book{a,year=2024,title={Quiet draft}}\n@book{b,doi={10.5555/lanterns},title={Invented lamps}}",
    )
    .unwrap();
    let target = json!({"target":{"scope":"bib","path":path}});
    dispatch(&engine, Method::CheckIdentifiers, target);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].line.contains("10.5555/lanterns"));
}

#[cfg(unix)]
#[test]
fn chosen_pdf_must_have_the_title_of_a_printed_identifier() {
    use std::os::unix::fs::PermissionsExt;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().canonicalize().unwrap();
    let program = home.join("invented-ibis");
    let engine = server
        .engine(&home, true)
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program.clone()));
    let pdf = home.join("Invented beacon study.pdf");
    std::fs::write(&pdf, b"%PDF-1.7\ninvented\n").unwrap();
    for title in [Some("灯台の研究"), None, Some("Invented beacon study")] {
        let said = ibis_sources::pdf::Said {
            pages: 1,
            info: ibis_sources::pdf::Stated {
                title: title.map(String::from),
                ..Default::default()
            },
            xmp: Default::default(),
            text: vec!["https://press.example/10.5555/beacon?token=quiet#memo".into()],
        };
        let answer = serde_json::to_string(&ibis_sources::pdf::Answer::Details(Box::new(said))).unwrap();
        std::fs::write(&program, format!("#!/bin/sh\ncat >/dev/null\necho '{answer}'\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let result = dispatch(&engine, Method::Lookup, json!({"pdf":pdf}));
        let record = &result["record"];
        assert_eq!(record["title"], title.unwrap_or("Invented beacon study"));
        assert_eq!(record["DOI"].is_string(), title == Some("Invented beacon study"));
    }
    assert!(
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .all(|r| !r.line.contains("quiet"))
    );
}

#[cfg(unix)]
#[test]
fn pdf_versions_exclude_the_only_held_draft_even_when_printed() {
    use ibis_sources::pdf;
    use std::os::unix::fs::PermissionsExt;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().canonicalize().unwrap();
    let program = home.join("invented-ibis");
    let engine = server
        .engine(&home, true)
        .with_pdf_reader(pdf::PdfReader::new(program.clone()));
    let path = home.join("invented.pdf");
    std::fs::write(&path, b"%PDF-1.7\ninvented\n").unwrap();
    let bib = home.join("draft.bib");
    std::fs::write(
        &bib,
        "@article{first,title={Invented preprint},doi={10.48550/arxiv.9999.12345},number={arXiv:9999.12345v1}}",
    )
    .unwrap();
    let cancel = Cancellation::default();
    engine.open_file(&bib, &cancel).unwrap();
    let number = "arXiv:9999.12345v2";
    for (metadata, title) in [
        (Some(number), "Invented preprint"),
        (None, "Invented preprint"),
        (None, "Other paper"),
        (Some("10.48550/arxiv.9999.12345"), "Invented preprint"),
        (Some("arXiv:9999.12345"), "Invented preprint"),
        (Some("10.48550/arxiv.9999.12345"), "Other paper"),
    ] {
        let mut said = pdf::Said {
            pages: 1,
            info: pdf::Stated {
                title: Some(title.into()),
                ..Default::default()
            },
            xmp: Default::default(),
            text: Vec::new(),
        };
        if let Some(id) = metadata {
            said.info.identifiers.push(id.into());
        }
        if metadata != Some(number) {
            said.text.push(number.into());
        }
        let details = pdf::checked_details(said.clone()).unwrap();
        let paper = crate::service::reading::Said::new(Some(&details));
        assert!(
            engine
                .pdf_owners(&path, || None, Some(&paper), &cancel)
                .unwrap()
                .all
                .is_empty()
        );
        let answer = serde_json::to_string(&pdf::Answer::Details(Box::new(said))).unwrap();
        std::fs::write(&program, format!("#!/bin/sh\ncat >/dev/null\necho '{answer}'\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let result = dispatch(&engine, Method::Lookup, json!({"pdf":path}));
        assert_eq!(result["record"]["title"], title);
        assert_eq!(
            result["record"]["number"].as_str(),
            (title == "Invented preprint").then_some(number)
        );
        let sent = std::mem::take(&mut *server.requests.lock().unwrap());
        assert_eq!(sent.len(), 1);
        assert!(sent[0].line.starts_with("GET /api/query?id_list=9999.12345v2 "));
    }
}

#[test]
fn chosen_arxiv_version_stays_in_the_picker() {
    use ibis_core::contract::picker::*;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    std::fs::write(
        &path,
        "@article{earlier,title={Earlier draft},doi={10.48550/arxiv.9999.12345},number={arXiv:9999.12345v1}}",
    )
    .unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let mut session = over_a_file(&path, |_| {}, &engine);
    let shown = session
        .act(
            &engine,
            PickerIntent::LookupText {
                text: "arxiv:9999.12345v2".into(),
            },
        )
        .unwrap();
    assert!(server.requests.lock().unwrap().is_empty());
    let shown = session.act(&engine, press_lookup(&shown)).unwrap();
    let section = &shown.screen.sections[0];
    assert_eq!(section.rows[0].title, "Invented preprint");
    assert!(section.title.as_ref().unwrap().contains("version"));
    let addition = shown.screen.addition.unwrap();
    assert!(addition.existing.is_none());
    assert!(addition.review.is_some());
    let enter = serde_json::from_value(json!({"intent":"enter","run_action":true,"shown":shown.revision})).unwrap();
    let saved = session.act(&engine, enter).unwrap();
    assert!(saved.deliver.is_some());
    let bib = std::fs::read_to_string(&path).unwrap();
    assert!(bib.contains("9999.12345v1") && bib.contains("9999.12345v2"), "{bib}");
    assert!(saved.screen.preview.unwrap().text.contains("Vale"));
}

#[test]
fn chosen_doi_discloses_the_redirect_fallback() {
    use ibis_core::contract::Language;
    let line = say_sent(Language::English, "picker-online-sends", "10.5555/other-registry", &[]).unwrap();
    assert!(line.contains("Crossref") && line.contains("OpenAlex"), "{line}");
    for (text, hosts) in [
        (
            "github:invented/lantern",
            ["api.github.com", "raw.githubusercontent.com"],
        ),
        ("https://youtu.be/lantern#memo", ["youtu.be", "www.youtube.com"]),
        ("zenodo:1234566", ["zenodo.org", "OpenAlex"]),
        ("arxiv:9999.12345", ["arXiv", "OpenAlex"]),
    ] {
        let line = say_sent(Language::English, "picker-online-sends", text, &[]).unwrap();
        assert!(hosts.iter().all(|host| line.contains(host)), "{line}");
    }
}

#[test]
fn chosen_permissions_are_checked_again_before_sending() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let cancel = Cancellation::default();
    let http = engine.online_http(&cancel).unwrap();
    let settings = folder.path().join("settings.json");
    let url = http.endpoint("https://doi.org/10.5555/beacon").unwrap();
    std::fs::write(&settings, r#"{"online_actions":true,"online_services":["openalex"]}"#).unwrap();
    assert!(http.get(&url, CSL).is_err());
    std::fs::write(&settings, r#"{"online_actions":false}"#).unwrap();
    assert!(http.page(&url, CSL).is_err());
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn chosen_email_is_read_again_for_a_batch() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let cancel = Cancellation::default();
    let ready = unpaywall_ready(&engine, &cancel).unwrap();
    std::fs::write(
        folder.path().join("settings.json"),
        r#"{"online_actions":true,"online_services":["unpaywall"],"unpaywall_email":"next@example.org"}"#,
    )
    .unwrap();
    open_access_checks(&engine, ready, vec!["10.5555/lanterns".into()], &cancel).unwrap();
    let requests = server.requests.lock().unwrap();
    assert!(requests[0].line.contains("next%40example.org"), "{requests:?}");
}

#[test]
fn chosen_consent_is_for_the_host_as_well_as_the_text() {
    use ibis_core::contract::picker::*;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let path = folder.path().join("invented.bib");
    std::fs::write(&path, "@book{atlas,title={Quiet atlas}}").unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let mut session = over_a_file(&path, |_| {}, &engine);
    let ask = |text: &str| PickerIntent::LookupText { text: text.into() };
    let first = session.act(&engine, ask("pypi:lamp")).unwrap();
    let action = first
        .screen
        .actions
        .iter()
        .find(|a| a.id == PickerActionId::EnableOnlineLookup)
        .unwrap();
    let old = action.intent.as_deref().unwrap().clone();
    let next = session.act(&engine, ask("npm:lamp")).unwrap();
    // The connection enables online actions before passing an accepted press to the session.
    std::fs::write(folder.path().join("settings.json"), r#"{"online_actions":true}"#).unwrap();
    let after = session.act(&engine, old).unwrap();
    assert_eq!(after.screen.notice.unwrap().text, next.screen.notice.unwrap().text);
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn chosen_offline_mid_request_stops_even_a_registry_redirect() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let mut engine = server.engine(folder.path(), true);
    let mut fixture = server.connector();
    fixture.switch_off = Some(folder.path().join("settings.json"));
    engine.online_test_http = Some(Arc::new(Http::fixture(server.url.clone(), fixture)));
    let result = engine.dispatch(
        Method::Lookup,
        &json!({"identifier":"10.5555/alias"}),
        &Cancellation::default(),
    );
    assert_eq!(result.unwrap_err().reason, Some(ErrorReason::OnlineActionsOff));
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn switching_off_during_a_link_check_stops_the_redirect() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let mut engine = server.engine(folder.path(), true);
    let mut fixture = server.connector();
    fixture.switch_off = Some(folder.path().join("settings.json"));
    engine.online_test_http = Some(Arc::new(Http::fixture(server.url.clone(), fixture)));
    let result = dispatch(
        &engine,
        Method::DeadLinkCheck,
        json!({"target":{"scope":"one","value":server.url("redirect")}}),
    );
    assert_eq!(result["checks"][0]["status"], "could-not-check");
    let sent = server.requests.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].line.starts_with("HEAD /redirect "));
}

#[test]
fn review_online_close_references_still_offer_the_paper() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let mut missing = Vec::new();
    for (text, doi, ask) in [
        (
            "Fén, Ruí (2025). Invented beacon study. doi:10.5555/beacon",
            "10.5555/beacon",
            false,
        ),
        (
            "Fen (2025). Invented beacon study. doi:10.5555/beacon",
            "10.5555/beacon",
            false,
        ),
        ("Fen et al. (2025). Invented beacon study.", "10.5555/beacon", false),
        ("Fen, R. et al. (2025). Invented beacon study.", "10.5555/beacon", false),
        (
            "Lantern and Beacon Group (2025). Invented harbour. doi:10.5555/group",
            "10.5555/group",
            false,
        ),
        (
            "Fen, R. (2025). Invented beacon study. doi:10.5555/family",
            "10.5555/family",
            true,
        ),
        (
            "Fen, R. (2025). Invented beacon study: A survey.",
            "10.5555/beacon",
            true,
        ),
        (
            "Fen, R. (2024). Invented beacon study. doi:10.5555/beacon",
            "10.5555/beacon",
            true,
        ),
        ("Fen, R. (2024). Invented beacon study.", "10.5555/beacon", true),
        (
            "Fen, R. (2025). Invented beacon study. Invented Signals, 3(2), 1-9. doi:10.5555/beacon",
            "10.5555/beacon",
            true,
        ),
    ] {
        let found = engine.dispatch(Method::Lookup, &json!({"identifier": text}), &Cancellation::default());
        if !found.is_ok_and(|answer| {
            let data = answer.data;
            (!ask && data["record"]["DOI"] == doi)
                || (data["record"].is_null() && data["choices"][0]["record"]["DOI"] == doi)
        }) {
            missing.push(text);
        }
    }
    assert!(missing.is_empty(), "{missing:#?}");
}

#[test]
fn review_online_wrong_pages_cannot_be_added_with_yes() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let mut taken = Vec::new();
    for text in [
        "Fen, Rui (2025). Invented beacon study. Invented Signals, 3, 14-19. doi:10.5555/beacon",
        "Fen, R. (2025). Invented beacon study. Invented Signals, 3, 14-19. https://press.example/10.5555/beacon",
        "Fen et al. (2025). Invented beacon study. Invented Signals, 3, 14-19.",
    ] {
        if engine
            .dispatch(Method::Lookup, &json!({"identifier":text}), &Cancellation::default())
            .is_ok_and(|answer| !answer.data["record"].is_null())
        {
            taken.push(text);
        }
    }
    assert!(taken.is_empty(), "{taken:#?}");
}

#[test]
fn review_online_an_old_lookup_button_does_not_send_a_new_identifier() {
    use ibis_core::contract::picker::*;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    std::fs::write(&path, "@book{atlas,title={Quiet atlas}}").unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    let mut session = over_a_file(&path, |_| {}, &engine);
    let type_text = |query: &str| PickerIntent::Type { query: query.into() };
    let old = session.act(&engine, type_text("pypi:lamp")).unwrap();
    let enter = serde_json::from_value(json!({"intent":"enter","run_action":true,"shown":old.revision})).unwrap();
    let new = session.act(&engine, type_text("npm:lamp")).unwrap();
    session.act(&engine, enter).unwrap();
    assert!(server.requests.lock().unwrap().is_empty());
    session.act(&engine, press_lookup(&old)).unwrap();
    assert!(server.requests.lock().unwrap().is_empty());
    session.act(&engine, press_lookup(&new)).unwrap();
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn a_pdf_without_a_version_suggests_each_possible_arxiv_owner() {
    use crate::service::reading::{Because, Said};
    use ibis_sources::pdf;
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    let details = pdf::checked_details(pdf::Said {
        pages: 1,
        info: pdf::Stated {
            title: Some("Invented tides".into()),
            doi: Some("10.48550/arxiv.2601.00003".into()),
            ..Default::default()
        },
        xmp: Default::default(),
        text: Vec::new(),
    })
    .unwrap();
    let said = Said::new(Some(&details));
    let cancel = Cancellation::default();
    let path = folder.path().join("invented.pdf");
    std::fs::write(&path, b"%PDF-1.4\nInvented tides\n%%EOF\n").unwrap();
    for version in 1..=2 {
        let bib = folder.path().join(format!("draft-{version}.bib"));
        std::fs::write(&bib, format!("@article{{draft{version},title={{Invented tides}},doi={{10.48550/arxiv.2601.00003}},number={{arXiv:2601.00003v{version}}}}}")).unwrap();
        engine.open_file(&bib, &cancel).unwrap();
        let owners = engine.pdf_owners(&path, || None, Some(&said), &cancel).unwrap();
        assert_eq!(owners.all.len(), version);
        assert!(owners.all.iter().all(|owner| owner.because == Because::Identifier));
        assert!(owners.certain().is_none());
    }
}

#[test]
fn review_online_only_the_requested_preprint_is_held() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let mut wrong = Vec::new();
    for (asked, number, doi, expected) in [
        ("v3", "arXiv:2601.00003v3", "10.48550/arxiv.2601.00003", true),
        ("v3", "arXiv:2601.00003", "10.48550/arxiv.2601.00003", false),
        ("", "arXiv:2601.00003v1", "10.48550/arxiv.2601.00003", false),
        ("v3", "3", "10.5555/tides", false),
        ("", "3", "10.5555/tides", false),
    ] {
        let result = dispatch(
            &engine,
            Method::Lookup,
            json!({"identifier":format!("arXiv:2601.00003{asked}")}),
        );
        let library = lookup_snapshot(&json!({"id":"tides","type":"article-journal","title":"Invented tides",
                                               "number":number,"DOI":doi}))
        .unwrap();
        let (item, _) = crate::write::held(library.objects(), result["record"].as_object().unwrap());
        if item.is_some() != expected {
            wrong.push((asked, number, doi));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn review_online_notice_names_the_resolver_and_registry_hosts() {
    use ibis_core::contract::Language;
    for text in ["10.5555/alias", "Fen, R. (2025). Invented beacon study."] {
        let line = say_sent(Language::English, "picker-online-sends", text, &[]).unwrap();
        for host in ["doi.org", "data.crosscite.org"] {
            assert!(line.contains(host), "{line}");
        }
    }
}

#[test]
fn review_online_switching_off_stops_fallbacks_and_second_pages() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    for input in [
        "Invented mirrors",
        "pmid:7654321",
        "pypi:lantern-tower",
        "https://youtu.be/lantern#quiet",
        "10.5555/unsafe",
        "arxiv:2601.00005v2",
    ] {
        let mut engine = server.engine(folder.path(), true);
        let mut fixture = server.connector();
        fixture.switch_off = Some(folder.path().join("settings.json"));
        engine.online_test_http = Some(Arc::new(Http::fixture(server.url.clone(), fixture)));
        let _ = engine.dispatch(Method::Lookup, &json!({"identifier":input}), &Cancellation::default());
        let sent = std::mem::take(&mut *server.requests.lock().unwrap());
        assert_eq!(sent.len(), 1, "{input} {sent:?}");
        assert!(!sent[0].line.contains("quiet"));
    }
}

#[test]
fn university_library_free_copy_first_then_only_the_confirmed_destination_then_worldcat() {
    use crate::settings::{
        Owner, backup,
        native::{get_key, set_key},
    };
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let owner = Owner::open(folder.path().join("settings.json"));
    let set = |key, value| set_key(&owner, key, value);
    let decision = || get_key(&owner, "university_library").unwrap();
    let check = |engine: &Engine, doi| {
        dispatch(
            engine,
            Method::OpenAccess,
            json!({"target":{"scope":"one","value":doi}}),
        )
    };
    let closed = "10.5555/closed";
    assert!(set("university_domain", json!("reader@lantern.example")).is_err());
    set("university_domain", json!("notlantern.example")).unwrap();
    assert!(decision()["suggestion"].is_null());
    set("university_domain", json!("Lab.Lantern.Example")).unwrap();
    let offer = decision();
    assert_eq!(offer["confirmed"], false);
    assert!(offer["suggestion"].as_str().unwrap().contains("Lantern University"));
    assert!(server.requests.lock().unwrap().is_empty());
    let before = check(&engine, closed);
    let options = &before["other_copies"];
    assert!(options["note"].as_str().unwrap().contains("Lantern University"));
    assert_eq!(options["links"].as_array().unwrap().len(), 1);
    assert!(
        options["links"][0]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://search.worldcat.org/")
    );
    assert!(!before.to_string().contains("reader"));
    set("university_library", json!("off")).unwrap();
    let declined = check(&engine, closed);
    assert!(declined["other_copies"]["note"].is_null());
    assert!(!declined.to_string().contains("Lantern"));
    set("university_library", Value::Null).unwrap();
    set("university_library", offer["confirm"].clone()).unwrap();
    assert_eq!(decision()["confirmed"], true);
    let saved = owner.read();
    let exported = backup::export(saved.cites().unwrap(), "0.0.0").unwrap();
    assert!(!exported.contains("university") && !exported.contains("lantern.example"));
    assert!(check(&engine, "10.5555/lanterns")["other_copies"].is_null());
    let confirmed = check(&engine, closed);
    assert!(confirmed["other_copies"]["note"].is_null());
    let links = confirmed["other_copies"]["links"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    assert!(
        links[0]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://library.lantern.example/")
    );
    assert!(
        links[1]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://search.worldcat.org/")
    );
    assert!(!confirmed.to_string().contains("lab.lantern") && !confirmed.to_string().contains("reader"));
    assert!(check(&engine.for_ai_app(), closed)["other_copies"].is_null());
    set("online_services", json!([])).unwrap();
    let manual = engine
        .dispatch(
            Method::OpenAccess,
            &json!({"target":{"scope":"one","value":closed}}),
            &Cancellation::default(),
        )
        .unwrap();
    let text = manual.text.unwrap();
    assert!(text.contains("Unpaywall") && !text.contains("again later"), "{text}");
    let manual = manual.data;
    assert_eq!(manual["not_checked"], 1);
    assert_eq!(manual["other_copies"], confirmed["other_copies"]);
    set("university_domain", Value::Null).unwrap();
    assert!(set("university_library", offer["confirm"].clone()).is_err());
    assert_eq!(decision()["confirmed"], false);
    set("online_actions", json!(false)).unwrap();
    let input = json!({"target":{"scope":"one","value":closed}});
    assert!(
        engine
            .dispatch(Method::OpenAccess, &input, &Cancellation::default())
            .is_err()
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(
        requests
            .iter()
            .all(|request| request.line.starts_with("GET /v2/10.5555/"))
    );
}

/// A copy at the Wayback Machine is public, and an address can hold a key of its own.
#[test]
fn a_public_copy_is_requested_only_for_the_address_that_was_shown() {
    use ibis_core::contract::{
        Language,
        picker::{PickerActionId, PickerIntent},
    };
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let owner = crate::settings::Owner::open(folder.path().join("settings.json"));
    let mut picker = crate::picker::PickerSession::default();
    let format = crate::picker::read_format(&owner, None, None).unwrap();
    let opening = crate::picker::PickerOpening::default();
    picker.open(&engine, opening, format, Vec::new(), Language::English, None);
    let mut act = |intent| picker.act(&engine, intent).unwrap().screen.notice;
    let command = PickerActionId::SaveArchiveLink;
    let save = || PickerIntent::Online { command, sends: None };
    let saves = || {
        let requests = server.requests.lock().unwrap();
        requests
            .iter()
            .filter(|request| request.line.contains("/save/"))
            .count()
    };
    let (first, second) = ("https://example.invalid/new?key=vale", "https://example.invalid/new");
    for url in [first, second] {
        act(PickerIntent::Type { query: url.into() });
        let asked = act(save()).unwrap();
        assert!(asked.text.contains(url), "{}", asked.text);
        assert_eq!(asked.command, Some(command));
        assert_eq!(saves(), 0);
    }
    assert!(act(save()).is_some());
    assert_eq!(saves(), 1);
    // The next copy is asked about again.
    act(save());
    assert_eq!(saves(), 1);
}

#[test]
fn university_library_picker_shows_manual_links_and_preserves_the_unpaywall_setting() {
    use crate::settings::{
        Owner,
        native::{get_key, set_key},
    };
    use ibis_core::contract::{
        Language,
        picker::{PickerActionId, PickerIntent},
    };
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let owner = Owner::open(folder.path().join("settings.json"));
    let set = |key, value| set_key(&owner, key, value).unwrap();
    set("university_domain", json!("lantern.example"));
    set(
        "university_library",
        get_key(&owner, "university_library").unwrap()["confirm"].clone(),
    );
    let find = |query: &str| {
        let mut picker = crate::picker::PickerSession::default();
        let format = crate::picker::read_format(&owner, None, None).unwrap();
        picker.open(
            &engine,
            crate::picker::PickerOpening::default(),
            format,
            Vec::new(),
            Language::English,
            None,
        );
        picker.act(&engine, PickerIntent::Type { query: query.into() }).unwrap();
        let command = PickerActionId::FindFreeCopy;
        let result = picker
            .act(&engine, PickerIntent::Online { command, sends: None })
            .unwrap();
        assert!(result.effect.is_none());
        result.screen.notice.unwrap()
    };
    let manual = |reason: &str| {
        let notice = find("10.5555/closed");
        assert_eq!(notice.command, Some(PickerActionId::Settings));
        assert!(
            notice.text.contains("Unpaywall") && notice.text.contains(reason),
            "{}",
            notice.text
        );
        assert!(!notice.text.contains("https://"));
        let copies = notice.copies.unwrap();
        assert_eq!(copies.links.len(), 2);
        assert!(copies.links[0].url.starts_with("https://library.lantern.example/"));
        assert!(copies.links[1].url.starts_with("https://search.worldcat.org/"));
        assert!(copies.links.iter().all(|link| copies.copy_text.contains(&link.url)));
    };
    set("online_services", json!([]));
    manual("is off");
    set("unpaywall_email", Value::Null);
    set("online_services", json!(["unpaywall"]));
    manual("email");
    set("online_actions", json!(false));
    let offline = find("10.5555/closed");
    assert!(offline.copies.is_none());
    assert_eq!(offline.command, Some(PickerActionId::Settings));
    assert!(server.requests.lock().unwrap().is_empty());
    set("online_actions", json!(true));
    set("unpaywall_email", json!("reader@example.org"));
    let free = find("10.5555/lanterns");
    let links = free.copies.unwrap().links;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].url, "https://example.invalid/lanterns.pdf");
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn university_library_links_are_never_added_to_a_batch_even_with_one_doi() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let file = folder.path().join("invented.bib");
    std::fs::write(&file, "@book{coast, title={Invented Coast}, doi={10.5555/closed}}").unwrap();
    engine.open_file_id(&file, &Cancellation::default()).unwrap();
    for target in [json!({"scope":"bib","path":file}), json!({"scope":"library"})] {
        let result = engine
            .dispatch(Method::OpenAccess, &json!({"target":target}), &Cancellation::default())
            .unwrap();
        assert_eq!(result.data["checks"].as_array().unwrap().len(), 1);
        assert!(result.data.get("other_copies").is_none());
        assert!(!result.text.unwrap().contains("WorldCat"));
    }
}

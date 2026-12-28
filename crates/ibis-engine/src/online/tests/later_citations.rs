use super::*;

/// `later-citing` came out in 2020 and lists `later-withdrawn`, withdrawn in 2018.
pub(super) fn reply(path: &str) -> Option<String> {
    let message = match path.strip_prefix("/works/10.5555/later-")? {
        "citing" => json!({
            "DOI": "10.5555/later-citing", "published": {"date-parts": [[2020, 3, 5]]},
            "reference": [{"key": "one", "DOI": "10.5555/later-withdrawn", "doi-asserted-by": "publisher"}],
        }),
        "withdrawn" => json!({
            "DOI": "10.5555/later-withdrawn", "published": {"date-parts": [[2015]]},
            "updated-by": [{
                "type": "retraction", "source": "retraction-watch", "DOI": "10.5555/later-notice",
                "updated": {"date-parts": [[2018, 1, 2]]},
            }],
        }),
        _ => return None,
    };
    Some(json!({ "message": message }).to_string())
}

const CITING: &str = "/works/10.5555/later-citing";
const WITHDRAWN: &str = "/works/10.5555/later-withdrawn";

/// An engine with an invented library, and what checking `text` finds and asks.
struct Checks {
    server: Server,
    folder: tempfile::TempDir,
    engine: Engine,
}

impl Checks {
    fn new() -> Self {
        crate::resting::wake();
        let server = Server::new();
        let folder = tempfile::tempdir().unwrap();
        let engine = server.engine(folder.path(), true);
        let library = folder.path().join("invented.bib");
        std::fs::write(
            &library,
            "@article{vale2020, title={Invented tides}, doi={10.5555/later-citing}}\n\
             @article{fen2015, title={Invented lamps}, doi={10.5555/later-withdrawn}}\n\
             @book{moss2016, title={Invented moss}}\n",
        )
        .unwrap();
        engine.open_file_id(&library, &Cancellation::default()).unwrap();
        Self { server, folder, engine }
    }

    fn ask(&self, engine: &Engine, target: Value) -> (Value, Vec<String>) {
        self.server.requests.lock().unwrap().clear();
        let found = dispatch(engine, Method::RetractionCheck, json!({ "target": target }));
        let requests = self.server.requests.lock().unwrap();
        let asked = requests
            .iter()
            .map(|request| request.line.split(' ').nth(1).unwrap().to_owned());
        (found, asked.collect())
    }

    fn document(&self, engine: &Engine, text: &str) -> (Value, Vec<String>) {
        let document = self.folder.path().canonicalize().unwrap().join("invented.md");
        std::fs::write(&document, text).unwrap();
        self.ask(engine, json!({"scope":"manuscript","document":document}))
    }
}

fn later(direct: Option<bool>) -> Value {
    let mut later = json!([{
        "doi": "10.5555/later-citing", "published": "2020-03-05",
        "cites": "10.5555/later-withdrawn", "withdrawn": "2018-01-02",
    }]);
    if let Some(direct) = direct {
        later[0]["cited_directly"] = direct.into();
    }
    later
}

#[test]
fn a_later_citation_is_found_without_asking_about_any_other_work() {
    let checks = Checks::new();
    let check = |text: &str| checks.document(&checks.engine, text);

    // Nobody has asked about the withdrawn work, so nothing is claimed.
    let (found, asked) = check("See [@vale2020].");
    assert!(found.get("later_citations").is_none(), "{found}");
    assert_eq!(asked, [CITING]);

    let (found, asked) = check("See [@vale2020] and [@fen2015].");
    assert_eq!(found["later_citations"], later(Some(true)));
    assert_eq!(asked, [CITING, WITHDRAWN]);

    // The check just kept names it once the document cites it only through the paper.
    let (found, asked) = check("See [@vale2020].");
    assert_eq!(found["later_citations"], later(Some(false)));
    assert_eq!(asked, [CITING]);

    // A work without a known DOI may be the withdrawn one: a record without
    // one, a key no library has, or a reference written by hand.
    for text in [
        "See [@vale2020] and [@moss2016].",
        "See [@vale2020] and [@unknown].",
        "See 10.5555/later-citing.",
    ] {
        let (found, asked) = check(text);
        assert_eq!(found["later_citations"], later(None), "{text}");
        assert_eq!(asked, [CITING], "{text}");
    }
}

#[test]
fn a_later_citation_for_an_ai_app_rests_only_on_its_own_request() {
    let checks = Checks::new();
    let one = |doi: &str| json!({"scope":"one","value":doi});
    // The person checked the withdrawn work earlier.
    checks.ask(&checks.engine, one("10.5555/later-withdrawn"));
    let (found, _) = checks.ask(&checks.engine, one("10.5555/later-citing"));
    assert_eq!(found["later_citations"], later(None));

    let searching = checks.engine.for_ai_app();
    let shut_out = checks.engine.without_libraries().unwrap().for_ai_app();
    for app in [&searching, &shut_out] {
        let (found, _) = checks.ask(app, one("10.5555/later-citing"));
        assert!(found.get("later_citations").is_none(), "{found}");
    }
    let (found, _) = checks.document(&searching, "See [@vale2020].");
    assert!(found.get("later_citations").is_none(), "{found}");
    let (found, _) = checks.document(&searching, "See [@vale2020] and [@fen2015].");
    assert_eq!(found["later_citations"], later(Some(true)));

    // So does an engine the person let into some libraries only.
    let library = checks.folder.path().join("invented.bib");
    let granted = checks.engine.libraries().unwrap().libraries[0].id.clone();
    let library = crate::settings::LibrarySetting::Bibtex(library);
    let limited = checks
        .engine
        .open_granted(&library, &[granted].into(), None, &Cancellation::default())
        .unwrap();
    let (found, _) = checks.document(&limited, "See [@vale2020].");
    assert!(found.get("later_citations").is_none(), "{found}");
}

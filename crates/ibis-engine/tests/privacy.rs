//! PRIVACY.md names every service that Ibis can ask, and has a line for
//! every kind of request.

#![allow(clippy::unwrap_used)]
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The page names these services in words, not by address.
const IN_WORDS: &str = "
api.crossref.org = Crossref
api.datacite.org = DataCite
api.ncbi.nlm.nih.gov = NCBI
api.openalex.org = OpenAlex
appsforoffice.microsoft.com = loads the Office.js runtime from Microsoft
clinicaltrials.gov = ClinicalTrials.gov
data.crosscite.org = DataCite
doi.org = DOI
eutils.ncbi.nlm.nih.gov = E-utilities
export.arxiv.org = arXiv
github.com = GitHub
open.spotify.com = Spotify
openlibrary.org = Open Library
podcasts.apple.com = Apple Podcasts
sandbox.zenodo.org = Zenodo
vimeo.com = Vimeo
www.courtlistener.com = CourtListener
www.wikidata.org = Wikidata
www.youtube.com = YouTube
";

/// Ibis never asks these itself. It writes them, compares with them, or opens
/// them in the browser when the person says so.
const NEVER_ASKED: &str = "
arxiv.org gist.github.com openalex.org pmc.ncbi.nlm.nih.gov pubmed.ncbi.nlm.nih.gov retorque.re script.google.com
worldwide.espacenet.com www.isrctn.com www.npmjs.com www.rfc-editor.org www.zotero.org
idiscover.lib.cam.ac.uk libkey.io library-search.imperial.ac.uk library.stanford.edu
librarysearch.library.utoronto.ca princeton.alma.exlibrisgroup.com resolver.library.cornell.edu
search.library.berkeley.edu search.worldcat.org solo.bodleian.ox.ac.uk
";

/// Every place that asks something of the internet or of a program on this
/// computer: its file and function, the names it sends along, and the line of
/// the page's table that tells about it.
const REQUESTS: &str = "
App/NightlyUpdater.swift  () = Native Mac app updates
catalogues/arxiv.rs record (id_list) = Look up an identifier
catalogues/cran.rs read () = Look up software
catalogues/crossref.rs bibliographic (query.bibliographic rows select) = Verify citations
catalogues/crossref.rs by_grant (filter rows) = Find works by grant
catalogues/crossref.rs doi_record () = Look up an identifier
catalogues/crossref.rs isbn_record (filter rows) = Look up an identifier
catalogues/crossref.rs resolves () = Identifier checks
catalogues/crossref.rs updates () = Retraction and correction checks
catalogues/github.rs api () = Look up software
catalogues/github.rs read () = Look up software
catalogues/npm.rs read () = Look up software
catalogues/open-library.rs record (bibkeys format jscmd) = Look up an identifier
catalogues/openalex.rs by_doi () = Look up an identifier
catalogues/openalex.rs by_dois (filter per_page select) = Find new related works
catalogues/openalex.rs by_id (select) = Look up an identifier
catalogues/openalex.rs citing (filter page per_page sort) = Find new related works
catalogues/openalex.rs page (oql per_page select sort) = Look up a title or search phrase
catalogues/openalex.rs related_endpoint (filter per_page select) = Show what a work cites, or what cites it
catalogues/openalex.rs related_works (filter per_page select) = Show what a work cites, or what cites it
catalogues/openalex.rs works (per_page search select) = Verify citations
catalogues/orcid.rs names (q rows) = Author names
catalogues/pubmed.rs record (format id) = Look up an identifier
catalogues/pubmed.rs summary (db id retmode) = Look up an identifier
catalogues/pypi.rs latest () = Look up software
catalogues/pypi.rs read () = Look up software
catalogues/unpaywall.rs check () = Open access
catalogues/wayback.rs closest (url) = Wayback snapshots
catalogues/wayback.rs publish () = Wayback snapshots
catalogues/websites.rs metadata (format url) = Look up a web page or media URL
catalogues/websites.rs record () = Look up a web page or media URL
catalogues/wikidata.rs entities (action format ids props) = Look up an identifier
catalogues/zenodo.rs read () = Look up software
gdocs/bridge.js  () = Google Docs
gdocs/install.js  () = Google Docs
google-docs/frame.mjs post () = Google Docs
google-docs/sidebar.mjs send () = Google Docs
online/cases.rs ask () = Check the cases a document cites
online/download.rs response () = Check a quotation against a free copy
online/http.rs bibliography () = Shared bibliography
online/http.rs catalogue_get (Accept) = passes on
online/http.rs court_listener (Accept Authorization) = Check the cases a document cites
online/http.rs download (Accept) = passes on
online/http.rs make_agent () = passes on
online/http.rs page (Accept) = passes on
online/http.rs probe () = Link checks
online/http.rs send (Accept Authorization Content-Length Content-Type) = passes on
online/http.rs updates_agent () = passes on
online/http.rs zotero_web (Accept If-Modified-Since-Version Zotero-API-Key Zotero-API-Version) = zotero.org library
online/legal.rs federal_register () = Look up an identifier
online/medical.rs trial () = Look up an identifier
online/shared_bib.rs text () = Shared bibliography
online/software.rs endpoint () = passes on
service/zotero_web.rs get () = zotero.org library
service/zotero_web.rs write_key () = zotero.org library
src/online.rs catalogue_lookup () = Search a named catalogue
src/online.rs check_link () = Link checks
src/online.rs metadata () = passes on
src/updates.rs get () = Other app updates
src/word.rs serving () = Word pane
src/zotero_local.rs get (Zotero-API-Version) = Running Zotero
upload/gist.rs create () = Upload a pack
upload/zenodo.rs draft () = Upload a pack
word/session.mjs paneRequest () = Word pane
write/zotero.rs agent () = passes on
write/zotero.rs answered (Content-Type) = Add a looked-up reference
write/zotero.rs attach (Content-Type filename filesize mtime upload) = Add a looked-up reference
write/zotero.rs get (Accept) = Add a looked-up reference
write/zotero.rs patch (Content-Type) = Add a looked-up reference
write/zotero.rs post_form (Content-Type If-None-Match) = Add a looked-up reference
write/zotero.rs post_objects (Content-Type) = Add a looked-up reference
write/zotero.rs server_id () = Running Zotero
";

/// What code that sends a request looks like, in the engine and in the apps.
const ASKS: &str = r#"(?x) \bendpoint\((?:http|"|&format) | \bhttp\.(?:page|download|bibliography|probe|court_listener)\(
    | \bhttp\.(?:search|send|get)\( | \.send\(\s*"P | \.zotero_web\( | updates_agent\(
    | \bagent(?:\(\))?\s*\.(?:get|post|put|patch|delete|head|run)\( | Agent::config_builder | TcpStream::connect | UdpSocket
    | URLSession | HttpClient | SPUUpdater\( | requestUrl | urlopen | XMLHttpRequest | WebSocket\( | sendBeacon"#;

/// Sends what one of the other places hands it.
const PASSES_ON: &str = "passes on";

fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let (path, name) = (entry.path(), entry.file_name().into_string().unwrap().to_lowercase());
        if path.is_dir() {
            let skipped = [
                "target",
                "tests",
                "vendor",
                "node_modules",
                "bin",
                "obj",
                "contracttests",
            ];
            if !skipped.contains(&name.as_str()) && !name.starts_with('.') {
                sources(&path, found);
            }
        } else if ["rs", "swift", "cs", "js", "mjs", "ts"]
            .iter()
            .any(|end| name.ends_with(&format!(".{end}")))
            && !["test", ".g.cs", "build.rs"].iter().any(|part| name.contains(part))
            // Only tests, against the real Zotero.
            && !path.ends_with("zotero/app.rs")
        {
            found.push(path);
        }
    }
}

/// What a file does, without its comments and its own tests.
fn code(file: &Path) -> String {
    let text = std::fs::read_to_string(file).unwrap();
    let text = text.split("\n#[cfg(test)]\nmod ").next().unwrap();
    let code = text.lines().filter(|line| !line.trim_start().starts_with("//"));
    code.collect::<Vec<_>>().join("\n")
}

/// Is `host` on `words`, by its address or by the name in [`IN_WORDS`]?
fn named(host: &str, words: &str) -> bool {
    let plain = host.strip_prefix("www.").unwrap_or(host);
    let whole = regex::Regex::new(&format!(r"(?:^|[^a-z0-9.-]){}(?:$|[^a-z0-9-])", regex::escape(plain))).unwrap();
    let mut known = IN_WORDS.trim().lines().map(|line| line.split_once(" = ").unwrap());
    whole.is_match(words) || known.any(|(known, name)| known == host && words.contains(name))
}

/// A new address in the code needs a decision: say on the page what goes
/// there, or list it above as one that Ibis never asks.
#[test]
fn every_service_ibis_can_ask_is_named_on_the_privacy_page() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let page = std::fs::read_to_string(root.join("PRIVACY.md")).unwrap();
    let words = page.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut files = Vec::new();
    for folder in ["crates", "native", "plugins"] {
        sources(&root.join(folder), &mut files);
    }
    let full = regex::Regex::new(r#"https://([a-z0-9-]+(?:\.[a-z0-9-]+)+)"#).unwrap();
    let declared = regex::Regex::new(r"(?s)\bhosts: &\[(.*?)\]").unwrap();
    let quoted = regex::Regex::new(r#""([a-z0-9.-]+)""#).unwrap();
    let mut asked = BTreeMap::<String, BTreeSet<String>>::new();
    for file in files {
        let code = code(&file);
        let hosts = declared.captures_iter(&code).flat_map(|list| {
            let names = quoted.captures_iter(list.get(1).unwrap().as_str());
            names.map(|name| name[1].to_owned()).collect::<Vec<_>>()
        });
        for host in full.captures_iter(&code).map(|found| found[1].to_owned()).chain(hosts) {
            let place = file.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
            asked.entry(host).or_default().insert(place);
        }
    }
    assert!(
        asked.contains_key("api.zotero.org") && asked.contains_key("pypi.org"),
        "{asked:?}"
    );
    let in_words: BTreeMap<_, _> = IN_WORDS
        .trim()
        .lines()
        .map(|line| line.split_once(" = ").unwrap())
        .collect();
    let never: BTreeSet<_> = NEVER_ASKED.split_whitespace().collect();
    let example = |host: &str| {
        // Google's own frames show the sidebar, which asks Ibis.
        host.ends_with(".googleusercontent.com")
            || host.contains("invented")
            || ["example.org", ".example", ".invalid", ".test"]
                .iter()
                .any(|end| host.ends_with(end))
    };
    let silent: Vec<_> = asked
        .iter()
        .filter(|(host, _)| !named(host, &words) && !never.contains(host.as_str()) && !example(host))
        .collect();
    assert!(silent.is_empty(), "PRIVACY.md doesn't name {silent:#?}");
    let gone: Vec<_> = in_words
        .keys()
        .chain(&never)
        .filter(|host| !asked.contains_key(**host))
        .collect();
    assert!(gone.is_empty(), "no longer in the code: {gone:?}");
}

/// New code that sends a request, or sends more with one, needs a decision:
/// which line of the page tells people about it. Write that line first, then
/// name the place in [`REQUESTS`].
#[test]
fn every_kind_of_request_has_its_line_on_the_privacy_page() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let page = std::fs::read_to_string(root.join("PRIVACY.md")).unwrap();
    let lines: BTreeMap<_, _> = page
        .lines()
        .filter_map(|line| line.strip_prefix("| ")?.split_once(" | "))
        .collect();
    let mut files = Vec::new();
    for folder in ["crates", "native", "plugins"] {
        sources(&root.join(folder), &mut files);
    }
    let asks = regex::Regex::new(ASKS).unwrap();
    let in_a_page = regex::Regex::new(r"\bfetch\(").unwrap();
    let function = regex::Regex::new(r"(?m)^[\w \t()@]*?\b(?:fn|func|function|def) (\w+)").unwrap();
    let address = regex::Regex::new(r#""https://([a-z0-9-]+(?:\.[a-z0-9-]+)+)"#).unwrap();
    let sent =
        regex::Regex::new(r#"(?:append_pair\(\s*|header\(\s*|^\s*\(|\bHeader\(\s*)"([A-Za-z_.-]+)"\s*,"#).unwrap();
    let mut found = BTreeMap::new();
    for file in files {
        let code = code(&file);
        let script = file.extension().is_some_and(|end| end == "js" || end == "mjs");
        let starts: Vec<_> = function
            .captures_iter(&code)
            .map(|one| (one.get(0).unwrap().start(), one[1].to_owned()))
            .collect();
        let ends = starts.iter().skip(1).map(|(at, _)| *at).chain([code.len()]);
        let whole = [(0, String::new())];
        let first = starts.first().map_or(code.len(), |(at, _)| *at);
        let parts = whole.iter().zip([first]).chain(starts.iter().zip(ends));
        for ((from, name), to) in parts {
            let body = &code[*from..to];
            if !asks.is_match(body) && !(script && in_a_page.is_match(body)) {
                continue;
            }
            let along: BTreeSet<_> = body
                .lines()
                .flat_map(|line| {
                    sent.captures_iter(line)
                        .map(|one| one[1].to_owned())
                        .collect::<Vec<_>>()
                })
                .collect();
            let hosts: Vec<_> = address.captures_iter(body).map(|one| one[1].to_owned()).collect();
            let place: Vec<_> = file.iter().rev().take(2).map(|part| part.to_string_lossy()).collect();
            let along = along.into_iter().collect::<Vec<_>>().join(" ");
            found.insert(format!("{}/{} {name} ({along})", place[1], place[0]), hosts);
        }
    }
    let told: BTreeMap<_, _> = REQUESTS
        .trim()
        .lines()
        .map(|line| line.split_once(" = ").unwrap())
        .collect();
    let untold: Vec<_> = found
        .keys()
        .filter(|place| !told.contains_key(place.as_str()))
        .collect();
    assert!(untold.is_empty(), "say on PRIVACY.md what these send: {untold:#?}");
    let gone: Vec<_> = told.keys().filter(|place| !found.contains_key(**place)).collect();
    assert!(gone.is_empty(), "no longer in the code: {gone:#?}");
    for (place, line) in told.iter().filter(|(_, line)| **line != PASSES_ON) {
        let text = lines
            .get(line)
            .unwrap_or_else(|| panic!("PRIVACY.md has no line {line:?} for {place}"));
        let silent: Vec<_> = found[*place]
            .iter()
            .filter(|host| !named(host, text) && !NEVER_ASKED.contains(host.as_str()))
            .collect();
        assert!(
            silent.is_empty(),
            "the line {line:?} doesn't name {silent:?}, asked by {place}"
        );
    }
}

//! PRIVACY.md names every service that Ibis can ask.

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
        {
            found.push(path);
        }
    }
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
        let text = std::fs::read_to_string(&file).unwrap();
        let text = text.split("\n#[cfg(test)]\nmod ").next().unwrap();
        let code = text.lines().filter(|line| !line.trim_start().starts_with("//"));
        let code = code.collect::<Vec<_>>().join("\n");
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
    let named = |host: &str| {
        let plain = host.strip_prefix("www.").unwrap_or(host);
        let whole = regex::Regex::new(&format!(r"(?:^|[^a-z0-9.-]){}(?:$|[^a-z0-9-])", regex::escape(plain))).unwrap();
        whole.is_match(&words) || in_words.get(host).is_some_and(|name| words.contains(name))
    };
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
        .filter(|(host, _)| !named(host) && !never.contains(host.as_str()) && !example(host))
        .collect();
    assert!(silent.is_empty(), "PRIVACY.md doesn't name {silent:#?}");
    let gone: Vec<_> = in_words
        .keys()
        .chain(&never)
        .filter(|host| !asked.contains_key(**host))
        .collect();
    assert!(gone.is_empty(), "no longer in the code: {gone:?}");
}

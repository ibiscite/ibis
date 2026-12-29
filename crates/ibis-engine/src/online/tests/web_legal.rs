use super::*;

const HTML: &str = "Content-Type: text/html; charset=utf-8\r\n";
const JSON_HEADER: &str = "Content-Type: application/json\r\n";
const NEWS: &str = r##"<!doctype html>
<META PROPERTY=og:title content='Incorrect preview title'>
<meta name="citation_title" content="A tide &amp; its {banks}: x &lt; y">
<meta name=citation_publication_date content=2024/02/29>
<meta property=og:site_name content='The Invented Gazette'>
<meta name=citation_firstpage content=12><meta name=citation_lastpage content=15>
<link rel=alternate type=application/json+oembed href=https://unrelated.example/oembed>
<script type=application/ld+json>{"@graph":[
    {"@type":"WebPage","name":"An invented index"},
    {"@type":["Article","NewsArticle"],"url":"https://press.example/news","headline":"The afternoon tide",
    "articleSection":"Science","author":[{"@id":"#reporter"},{"@type":"Organization","name":"Maps and Currents Desk"}]},
    {"@id":"#reporter","@type":"Person","name":"林 若水","familyName":"林","givenName":"若水"},
    {"@type":"VideoObject","name":"An unrelated video","url":"https://press.example/video"}
]}</script>"##;

pub(super) fn reply(path: &str, target: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let html = |text| Some(("200 OK", HTML, text));
    let json = |text| Some(("200 OK", JSON_HEADER, text));
    match path {
        "/news" => html(NEWS),
        "/rfc/rfc999999.html" => html("<title>Invented Transport</title>"),
        "/web" | "/existing" | "/web/20240229010203/https://atlas.example/10.5555/a+b" => html(
            r#"<html><script>const example = '<meta name=citation_title content=Script>';</script>
            <!-- <meta name=citation_title content=Comment> -->
            <template><meta name=citation_title content=Template></template>
            <title>Hills &amp; valleys &#x3b4;</title><meta name=DC.Creator content='Atlas and Map Council'>"#,
        ),
        // Shaped like a Wikipedia article: `headline` holds a description.
        "/wiki/Lantern" => html(
            r#"<title>Lantern - Invented Wiki</title><meta property=og:title content='Lantern - Invented Wiki'>
            <script type=application/ld+json>{"@type":"Article","name":"Lantern",
            "headline":"enclosed lighting device","author":{"@type":"Organization","name":"Invented wiki editors"},
            "publisher":{"@type":"Organization","name":"Invented Wiki Foundation"}}</script>"#,
        ),
        "/blog" => html(
            r#"<meta name=DC.Title content='An invented field note'>
            <meta name=DC.Type content=BlogPost><meta property=og:site_name content='Mapmakers at Work'>"#,
        ),
        "/forum" => html(
            r#"<script type=application/ld+json>[{ "@type":"DiscussionForumPosting",
            "headline":"Where do the invented paths meet?","author":{"@type":"Person","name":"maptalker"},
            "datePublished":"2024-05-02T12:30:00-08:00","isPartOf":{"name":"Invented Mapping Forum"} }]</script>"#,
        ),
        "/watch" => html(
            r#"<meta itemprop=datePublished content=2020-08-07>
            <meta property=og:video:duration content=754><meta property=og:site_name content=YouTube>"#,
        ),
        "/oembed" if target.contains("youtube.com") => json(
            r#"{"title":"Video of an invented tide",
            "type":"video","author_name":"Invented Tide Channel","provider_name":"YouTube",
            "html":"<iframe src='https://unrelated.example/player'></iframe>"}"#,
        ),
        "/7462" => Some(("302 Found", "Location: /video/7462\r\n", "")),
        "/api/oembed.json" => json(
            r#"{"title":"An invented lantern workshop","author_name":"Lantern Guild",
            "provider_name":"Vimeo","duration":3723,"upload_date":"2023-06-09 02:00:00"}"#,
        ),
        "/episode/invented" => html(
            r#"<script type=application/ld+json>{"@type":"PodcastEpisode",
            "partOfSeries":{"@type":"PodcastSeries","name":"Invented Stars"},"duration":"PT12M34S",
            "datePublished":"2022-04-03"}</script><meta property=og:type content=music.song>"#,
        ),
        "/oembed" if target.contains("open.spotify.com") => {
            json(r#"{"type":"rich","title":"Mapping an invented star","provider_name":"Spotify"}"#)
        }
        "/us/podcast/invented/id74742" => html(
            r#"<script type=application/ld+json>[
            {"@type":"PodcastEpisode","name":"An invented tide in your ears","duration":"PT30M",
                "datePublished":"2024-02-29","partOfSeries":{"name":"Invented Tides"}},
            {"@type":"VideoObject","name":"The invented video edition"}]</script>"#,
        ),
        "/api/oembed" => json(
            r#"{"type":"rich","title":"An invented tide in your ears",
            "author_name":"Invented Tide Bureau","provider_name":"Apple Podcasts"}"#,
        ),
        _ => None,
    }
}

#[test]
fn a_web_lookup_reads_metadata_and_contacts_only_the_pasted_page() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let record = dispatch(
        &engine,
        Method::Lookup,
        json!({"identifier":"https://press.example/news"}),
    );
    assert_eq!(record["record"]["type"], "article-newspaper");
    assert_eq!(record["record"]["title"], "A tide & its {banks}: x < y");
    assert_eq!(record["record"]["container-title"], "The Invented Gazette");
    assert_eq!(record["record"]["section"], "Science");
    assert_eq!(record["record"]["issued"]["date-parts"], json!([[2024, 2, 29]]));
    assert_eq!(record["record"]["page"], "12-15");
    assert_eq!(
        record["record"]["author"],
        json!([{"family":"林","given":"若水"},{"literal":"Maps and Currents Desk"}])
    );
    assert_eq!(
        record["record"]["accessed"]["date-parts"][0].as_array().unwrap().len(),
        3
    );
    assert!(record["citation"].as_str().unwrap().contains("The Invented Gazette"));
    assert!(record["citation"].as_str().unwrap().contains("林"));

    let chicago = dispatch(
        &engine,
        Method::Lookup,
        json!({"identifier":"https://press.example/news", "style":"chicago-author-date"}),
    );
    assert!(chicago["citation"].as_str().unwrap().contains("The Invented Gazette"));
    let webpage = dispatch(
        &engine,
        Method::Lookup,
        json!({"identifier":"https://atlas.example/web#maps"}),
    );
    assert_eq!(webpage["record"]["type"], "webpage");
    assert_eq!(webpage["record"]["URL"], "https://atlas.example/web#maps");
    assert_eq!(webpage["record"]["title"], "Hills & valleys δ");
    assert!(
        webpage["citation"]
            .as_str()
            .unwrap()
            .contains("Atlas and Map Council. (n.d.).")
    );
    let www = dispatch(
        &engine,
        Method::Lookup,
        json!({"identifier":"www.atlas.example/web#maps"}),
    );
    assert_eq!(www["record"]["URL"], "https://www.atlas.example/web#maps");
    let wiki = dispatch(
        &engine,
        Method::Lookup,
        json!({"identifier":"https://atlas.example/wiki/Lantern"}),
    );
    assert_eq!(wiki["record"]["title"], "Lantern");
    assert_eq!(wiki["record"]["container-title"], "Invented Wiki Foundation");
    assert!(wiki["record"].get("publisher").is_none(), "{wiki}");
    for (path, kind, container) in [
        ("blog", "post-weblog", "Mapmakers at Work"),
        ("forum", "post", "Invented Mapping Forum"),
    ] {
        let result = dispatch(
            &engine,
            Method::Lookup,
            json!({"identifier":format!("https://atlas.example/{path}")}),
        );
        assert_eq!(result["record"]["type"], kind);
        assert_eq!(result["record"]["container-title"], container);
    }
    for url in [
        "http://127.0.0.1:23119/connector/saveItems",
        "http://127.0.0.1:23119/?doi=10.5555%2Flanterns",
        "https://atlas.example/redirect",
    ] {
        assert!(
            engine
                .dispatch(Method::Lookup, &json!({"identifier":url}), &Cancellation::default())
                .is_err()
        );
    }
    let requests = server.requests.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .map(|req| req.line.split_whitespace().nth(1).unwrap())
            .collect::<Vec<_>>(),
        [
            "/news",
            "/news",
            "/web",
            "/web",
            "/wiki/Lantern",
            "/blog",
            "/forum",
            "/redirect"
        ]
    );
    assert!(requests.iter().all(|req| {
        ["cookie:", "referer:"]
            .iter()
            .all(|header| !req.headers.contains(header))
    }));
}

#[test]
fn a_reference_with_only_a_public_resolver_is_not_sent_as_a_title_search() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let result = dispatch(&engine, Method::Lookup, json!({"identifier":"RFC 999999"}));
    assert_eq!(result["record"]["URL"], "https://www.rfc-editor.org/rfc/rfc999999.html");
    assert_eq!(result["record"]["title"], "Invented Transport");
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn web_citations_keep_verified_captures_without_requesting_an_archive_or_visiting_the_original() {
    crate::resting::wake();
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let url = "https://example.invalid/existing#map";
    let found = dispatch(&engine, Method::ArchiveLink, json!({"url":url}));
    let cite = |url: &str| dispatch(&engine, Method::Lookup, json!({"identifier":url}))["record"].clone();
    let live = cite(url);
    assert_eq!(live["URL"], url);
    assert_eq!(live["archive-url"], found["snapshot_url"]);
    assert_eq!(live["archive-date"]["date-parts"], json!([[2025, 1, 2]]));
    assert!(cite("https://example.invalid/existing?page=2")["archive-url"].is_null());

    let original = "https://atlas.example/10.5555/a+b?q=x%2By";
    let snapshot = format!("https://web.archive.org/web/20240229010203/{original}");
    let archived = cite(&format!("{snapshot}#section"));
    assert_eq!(archived["URL"], format!("{original}#section"));
    assert_eq!(archived["archive-url"], snapshot);
    assert_eq!(archived["archive-date"]["date-parts"], json!([[2024, 2, 29]]));
    assert!(archived["accessed"].is_object());
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert!(
        requests[3]
            .line
            .contains("/web/20240229010203/https://atlas.example/10.5555/a+b?q=x%2By ")
    );
}

#[test]
fn media_uses_its_providers_oembed_and_keeps_richer_page_metadata() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    for (url, endpoint, kind, title, container, duration, date) in [
        (
            "https://www.youtube.com/watch?v=invented",
            "/oembed",
            "motion_picture",
            "Video of an invented tide",
            "YouTube",
            "12:34",
            json!([[2020, 8, 7]]),
        ),
        (
            "https://vimeo.com/7462",
            "/api/oembed.json",
            "motion_picture",
            "An invented lantern workshop",
            "Vimeo",
            "1:02:03",
            json!([[2023, 6, 9]]),
        ),
        (
            "https://open.spotify.com/episode/invented",
            "/oembed",
            "broadcast",
            "Mapping an invented star",
            "Invented Stars",
            "12:34",
            json!([[2022, 4, 3]]),
        ),
        (
            "https://podcasts.apple.com/us/podcast/invented/id74742?i=742",
            "/api/oembed",
            "broadcast",
            "An invented tide in your ears",
            "Invented Tides",
            "30:00",
            json!([[2024, 2, 29]]),
        ),
    ] {
        let result = dispatch(&engine, Method::Lookup, json!({"identifier":url}));
        let record = &result["record"];
        for (key, expected) in [
            ("type", kind),
            ("title", title),
            ("container-title", container),
            ("dimensions", duration),
        ] {
            assert_eq!(record[key], expected, "{url}: {key}");
        }
        assert_eq!(record["issued"]["date-parts"], date);
        let mut requests = server.requests.lock().unwrap();
        let pair = std::mem::take(&mut *requests);
        assert_eq!(pair.len(), 2, "{pair:?}");
        let target = |index: usize| {
            server
                .url
                .join(pair[index].line.split_whitespace().nth(1).unwrap())
                .unwrap()
        };
        let page = Url::parse(url).unwrap();
        assert_eq!((target(0).path(), target(0).query()), (page.path(), page.query()));
        let embed = target(1);
        assert_eq!(embed.path(), endpoint);
        assert_eq!(embed.query_pairs().find(|(key, _)| key == "url").unwrap().1, url);
    }
}

const CASE: &str = "Vale v. Northwind, 123 F.3d 456 (9th Cir. 1999)";
const STATUTE: &str = "Invented Water Act, 12 U.S.C. § 345 (2019)";
const BILL: &str = "Invented Harbors Bill, H.R. 42, 118th Cong. (2023)";

#[test]
fn legal_citations_are_local_and_the_catalogue_formats_the_printed_fields() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), false);
    for (reference, kind, key, value, printed, legal_style) in [
        (
            CASE,
            "legal_case",
            "authority",
            "9th Cir.",
            "123 F.3d 456",
            "bluebook-law-review",
        ),
        (STATUTE, "legislation", "section", "345", "345", "bluebook-law-review"),
        (BILL, "bill", "number", "H.R. 42", "H.R. 42", "oscola"),
    ] {
        for style in ["apa", "chicago-author-date", legal_style] {
            let reply = dispatch(&engine, Method::Lookup, json!({"identifier":reference,"style":style}));
            assert_eq!(reply["record"]["type"], kind);
            assert_eq!(reply["record"][key], value);
            assert!(reply["record"]["jurisdiction"].as_str().unwrap().starts_with("us"));
            let citation = reply["citation"].as_str().unwrap();
            assert!(citation.contains(printed), "{style}: {citation}");
        }
    }
    for name in ["In re Vale Lantern Co.", "Ex parte Vale"] {
        let cited = format!("{name}, 123 F.3d 456 (9th Cir. 2020)");
        let reply = dispatch(&engine, Method::Lookup, json!({"identifier":cited}));
        assert_eq!(reply["record"]["type"], "legal_case");
        assert_eq!(reply["record"]["title"], name);
    }
    let refused = engine.dispatch(
        Method::Lookup,
        &json!({"identifier":"Vale v. Northwind, 123 F.3d 456"}),
        &Cancellation::default(),
    );
    assert_eq!(refused.unwrap_err().reason, Some(ErrorReason::OnlineInput));
    let law = dispatch(
        &engine,
        Method::Lookup,
        json!({
            "identifier":"Invented Lantern Act, Pub. L. No. 102-45, 105 Stat. 462 (1991)"
        }),
    );
    assert_eq!(law["record"]["number"], "102-45");
    let citation = law["citation"].as_str().unwrap();
    assert!(
        citation.contains("Pub. L. No. 102-45") && citation.contains("105 Stat. 462"),
        "{citation}"
    );
    for (reference, identifier) in [
        ("12 U.S.C. § 345 (2019)", "U.S.C."),
        ("H.R. 42, 118th Cong. (2023)", "H.R. 42"),
    ] {
        let reply = dispatch(&engine, Method::Lookup, json!({"identifier":reference}));
        let citation = reply["citation"].as_str().unwrap();
        assert_eq!(citation.matches(identifier).count(), 1, "{citation}");
        assert!(reply["record"]["title"].is_null());
    }
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn web_and_legal_additions_preserve_their_types_detect_duplicates_and_undo() {
    let server = Server::new();
    let folder = tempfile::tempdir().unwrap();
    let engine = server.engine(folder.path(), true);
    let path = folder.path().join("invented.bib");
    for (reference, kind, key, value) in [
        (CASE, "legal_case", "container-title", "F.3d"),
        ("12 U.S.C. § 345 (2019)", "legislation", "section", "345"),
        ("H.R. 42, 118th Cong. (2023)", "bill", "authority", "118th Cong."),
        ("https://press.example/news", "article-newspaper", "section", "Science"),
        (
            "https://open.spotify.com/episode/invented",
            "broadcast",
            "dimensions",
            "12:34",
        ),
    ] {
        let looked_up = dispatch(&engine, Method::Lookup, json!({"identifier":reference}));
        for before in [
            "@book{atlas, title={Invented Atlas}}\n",
            "@book{atlas, title={Invented Atlas}, date={2000}}\n",
        ] {
            std::fs::write(&path, before).unwrap();
            let request = json!({"record":looked_up["record"], "destination":{"kind":"bibtex","path":path}});
            let added = confirm(&server, &engine, request.clone());
            assert_eq!(added["record"]["csl"]["type"], kind, "{added}");
            assert_eq!(added["record"]["csl"][key], value, "{added}");
            let mut duplicate = request;
            if let Some(url) = duplicate["record"]["URL"].as_str() {
                duplicate["record"]["URL"] = json!(format!("{url}#notes"));
            }
            assert_eq!(
                dispatch(&engine, Method::AddLookup, duplicate)["destination"],
                "existing"
            );
            dispatch(&engine, Method::UndoLookup, json!({"undo":added["undo"]}));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        }
        let (_, read) = super::through_zotero(&looked_up["record"]);
        assert_eq!(read["type"], kind, "{read}");
        assert_eq!(read[key], value, "{read}");
    }
}
